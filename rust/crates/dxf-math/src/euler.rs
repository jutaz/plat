//! Port of `ezdxf.math.eulerspiral.EulerSpiral`.

use crate::Vec3;
use crate::constructions::GeoError;

#[cfg_attr(not(target_os = "windows"), link(name = "m"))]
extern "C" {
    fn pow(x: f64, y: f64) -> f64;
}

pub(crate) fn c_pow(x: f64, n: i64) -> f64 {
    unsafe { pow(x, std::hint::black_box(n as f64)) }
}


const SERIES_LIMIT: f64 = 6.5;
const MAX_SERIES_TERMS: usize = 400;
const MAX_ASYMPTOTIC_TERMS: usize = 512;

fn sqrt_pi_over_2() -> f64 {
    std::f64::consts::PI.sqrt() / 2.0
}

fn validate_curvature(curvature: f64) -> Result<f64, GeoError> {
    if !curvature.is_finite() || curvature <= 0.0 {
        return Err(GeoError::Value);
    }
    Ok(curvature)
}

fn validate_segments(segments: i64) -> Result<i64, GeoError> {
    if segments < 1 {
        return Err(GeoError::Value);
    }
    Ok(segments)
}

fn validate_degree(degree: i64) -> Result<i64, GeoError> {
    if degree < 1 || degree > 11 {
        return Err(GeoError::Value);
    }
    Ok(degree)
}

fn fresnel_series(q: f64) -> (f64, f64) {
    let q2 = q * q;
    let q4 = q2 * q2;
    let mut x_term = q;
    let mut y_term = q * q2 / 6.0;
    let mut x_sum = x_term;
    let mut y_sum = y_term;
    for k in 1..MAX_SERIES_TERMS {
        let kf = k as f64;
        let kint = k as i64;
        x_term *= -q4 * (4 * kint - 3) as f64 / (4.0 * (2 * kint) as f64 * (2 * kint - 1) as f64 * (4 * kint + 1) as f64);
        y_term *= -q4 * (4 * kint - 1) as f64 / (4.0 * (2 * kint + 1) as f64 * (2 * kint) as f64 * (4 * kint + 3) as f64);
        let next_x = x_sum + x_term;
        let next_y = y_sum + y_term;
        if next_x == x_sum && next_y == y_sum {
            break;
        }
        x_sum = next_x;
        y_sum = next_y;
    }
    (x_sum, y_sum)
}

fn fresnel_asymptotic(q: f64) -> Result<(f64, f64), GeoError> {
    let theta = 0.5 * q * q;
    // Python: `math.cos(inf)` is a ValueError.
    if theta.is_infinite() {
        return Err(GeoError::Value);
    }
    let cos_theta = theta.cos();
    let sin_theta = theta.sin();
    let mut coefficient_real = 0.0;
    let mut coefficient_imag = 1.0;
    let mut sum_real = 0.0;
    let mut sum_imag = 0.0;
    let mut q_power = 1.0 / q;
    let inv_q2 = q_power * q_power;
    let mut previous_magnitude = f64::INFINITY;
    for k in 0..MAX_ASYMPTOTIC_TERMS {
        let term_real = coefficient_real * q_power;
        let term_imag = coefficient_imag * q_power;
        let magnitude = term_real.abs().max(term_imag.abs());
        if k > 0 && magnitude >= previous_magnitude {
            break;
        }
        sum_real += term_real;
        sum_imag += term_imag;
        if magnitude <= 1e-17 {
            break;
        }
        previous_magnitude = magnitude;
        let factor = (2 * k as i64 + 1) as f64;
        let (nr, ni) = (factor * coefficient_imag, -factor * coefficient_real);
        coefficient_real = nr;
        coefficient_imag = ni;
        q_power *= inv_q2;
    }
    let tail_real = cos_theta * sum_real - sin_theta * sum_imag;
    let tail_imag = cos_theta * sum_imag + sin_theta * sum_real;
    let sp = sqrt_pi_over_2();
    Ok((sp - tail_real, sp - tail_imag))
}

fn point_positive(t: f64, curvature: f64) -> Result<Vec3, GeoError> {
    if t == 0.0 {
        return Ok(Vec3::from_xyz(0.0, 0.0, 0.0));
    }
    let q = t / curvature;
    if q < 0.1 {
        let q2 = q * q;
        let q4 = q2 * q2;
        let q8 = q4 * q4;
        let x_factor = 1.0 - q4 / 40.0 + q8 / 3456.0 - q8 * q4 / 599040.0;
        let mut y = (t * q) * q / 6.0;
        y *= 1.0 - q4 / 56.0 + q8 / 7040.0;
        return Ok(Vec3::from_xyz(t * x_factor, y, 0.0));
    }
    if q <= SERIES_LIMIT {
        let (x_dimless, y_dimless) = fresnel_series(q);
        return Ok(Vec3::from_xyz(t * (x_dimless / q), t * (y_dimless / q), 0.0));
    }
    let (x_dimless, y_dimless) = fresnel_asymptotic(q)?;
    Ok(Vec3::from_xyz(curvature * x_dimless, curvature * y_dimless, 0.0))
}

fn radius_fn(t: f64, curvature: f64) -> f64 {
    if t == 0.0 {
        return f64::INFINITY;
    }
    curvature * (curvature / t)
}

fn tangent_fn(t: f64, curvature: f64) -> Vec3 {
    let q = t / curvature;
    let angle = 0.5 * q * q;
    Vec3::from_angle(angle, 1.0)
}

#[derive(Debug, Clone)]
pub struct EulerSpiral {
    curvature: f64,
}

impl EulerSpiral {
    pub fn new(curvature: f64) -> Result<Self, GeoError> {
        let c = validate_curvature(curvature)?;
        Ok(EulerSpiral { curvature: c })
    }

    fn scale(&self) -> f64 {
        self.curvature
    }

    pub fn radius(&self, t: f64) -> Result<f64, GeoError> {
        // as_float checks nan/inf handled by caller? We'll check.
        if !t.is_finite() {
            return Err(GeoError::Value);
        }
        if t < 0.0 {
            return Err(GeoError::Value);
        }
        Ok(radius_fn(t, self.scale()))
    }

    pub fn tangent(&self, t: f64) -> Result<Vec3, GeoError> {
        if !t.is_finite() {
            return Err(GeoError::Value);
        }
        Ok(tangent_fn(t, self.scale()))
    }

    pub fn distance(&self, radius: f64) -> Result<f64, GeoError> {
        if !radius.is_finite() || radius <= 0.0 {
            return Err(GeoError::Value);
        }
        let curvature = self.scale();
        Ok(curvature * (curvature / radius))
    }

    pub fn point(&self, t: f64) -> Result<Vec3, GeoError> {
        if !t.is_finite() {
            return Err(GeoError::Value);
        }
        let curvature = self.scale();
        if t < 0.0 {
            return Ok(-point_positive(-t, curvature)?);
        }
        point_positive(t, curvature)
    }

    pub fn approximate(&self, length: f64, segments: i64) -> Result<Vec<Vec3>, GeoError> {
        if !length.is_finite() || length < 0.0 {
            return Err(GeoError::Value);
        }
        let segments = validate_segments(segments)?;
        let curvature = self.scale();
        let mut out = Vec::new();
        for index in 0..segments {
            let t = length * (index as f64 / segments as f64);
            out.push(point_positive(t, curvature)?);
        }
        out.push(point_positive(length, curvature)?);
        Ok(out)
    }

    pub fn circle_center(&self, t: f64) -> Result<Vec3, GeoError> {
        if !t.is_finite() || t <= 0.0 {
            return Err(GeoError::Value);
        }
        let curvature = self.scale();
        let point = point_positive(t, curvature)?;
        let r = radius_fn(t, curvature);
        let tan = tangent_fn(t, curvature);
        let ort = Vec3::from_xyz(-tan.y, tan.x, tan.z);
        Ok(point + ort * r)
    }

    pub fn bspline(
        &self,
        length: f64,
        segments: i64,
        degree: i64,
        method: &str,
    ) -> Result<crate::bspline::BSpline, GeoError> {
        // validate
        if !length.is_finite() || length <= 0.0 {
            return Err(GeoError::Value);
        }
        let segments = validate_segments(segments)?;
        let degree = validate_degree(degree)?;
        let curvature = self.scale();
        let mut fit_points: Vec<Vec3> = Vec::new();
        let mut derivatives: Vec<Vec3> = Vec::new();
        for index in 0..=segments {
            let t = length * (index as f64 / segments as f64);
            fit_points.push(point_positive(t, curvature)?);
            let tan = tangent_fn(t, curvature);
            derivatives.push(tan * length);
        }
        let spline = crate::bspline::global_bspline_interpolation(&fit_points, degree, Some(derivatives), method)?;
        let knots: Vec<f64> = spline.knot_list().into_iter().map(|v| v * length).collect();
        crate::bspline::BSpline::new(spline.control_points(), spline.order(), Some(knots), None)
    }
}

pub fn euler_bspline(
    curvature: f64,
    length: f64,
    segments: i64,
    degree: i64,
    method: &str,
) -> Result<crate::bspline::BSpline, GeoError> {
    let e = EulerSpiral::new(curvature)?;
    e.bspline(length, segments, degree, method)
}
