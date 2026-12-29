//! Port of `ezdxf.math.eulerspiral.EulerSpiral` (without `bspline()`, which
//! needs the unported knot solver from `bspline.py`).

use crate::Vec3;
use crate::constructions::GeoError;

// CPython evaluates `t ** n` with C `pow`, which differs from both naive
// multiplication and Rust `powf` by 1 ulp on some inputs. Call libm `pow`
// directly for bit-exact parity. The exponent goes through `black_box`:
// LLVM folds a literal `pow(x, 2.0)` call into `x * x`.
#[cfg_attr(not(target_os = "windows"), link(name = "m"))]
extern "C" {
    fn pow(x: f64, y: f64) -> f64;
}

pub(crate) fn c_pow(x: f64, n: i64) -> f64 {
    // SAFETY: pure function.
    unsafe { pow(x, std::hint::black_box(n as f64)) }
}

/// Port of `EulerSpiral`. The coordinate cache is pure memoization and is
/// not modeled: recomputation is bit-identical.
#[derive(Debug, Clone)]
pub struct EulerSpiral {
    curvature: f64,
    powers: Vec<f64>,
}

impl EulerSpiral {
    pub fn new(curvature: f64) -> EulerSpiral {
        // Oracle `powers()`: iterative multiplication, not pow().
        let mut powers = vec![1.0, curvature];
        let mut next = curvature;
        for _ in 0..17 {
            next *= curvature;
            powers.push(next);
        }
        EulerSpiral { curvature, powers }
    }

    pub fn radius(&self, t: f64) -> f64 {
        if t > 0.0 {
            self.powers[2] / t
        } else {
            0.0
        }
    }

    pub fn tangent(&self, t: f64) -> Vec3 {
        Vec3::from_angle(c_pow(t, 2) / (2.0 * self.powers[2]), 1.0)
    }

    pub fn distance(&self, radius: f64) -> Result<f64, GeoError> {
        // Oracle: float division, zero radius raises ZeroDivisionError.
        if radius == 0.0 {
            return Err(GeoError::Value);
        }
        Ok(self.powers[2] / radius)
    }

    fn term(&self, t: f64, length_power: i64, curvature_power: usize, constant: f64) -> f64 {
        c_pow(t, length_power) / (constant * self.powers[curvature_power])
    }

    pub fn point(&self, t: f64) -> Vec3 {
        let y = self.term(t, 3, 2, 6.0)
            - self.term(t, 7, 6, 336.0)
            + self.term(t, 11, 10, 42240.0)
            - self.term(t, 15, 14, 9676800.0)
            + self.term(t, 19, 18, 3530096640.0);
        let x = t
            - self.term(t, 5, 4, 40.0)
            + self.term(t, 9, 8, 3456.0)
            - self.term(t, 13, 12, 599040.0)
            + self.term(t, 17, 16, 175472640.0);
        Vec3::from_xyz(x, y, 0.0)
    }

    pub fn approximate(&self, length: f64, segments: i64) -> Result<Vec<Vec3>, GeoError> {
        // Oracle `_params`: `length / segments` raises on zero segments;
        // negative counts yield no vertices via `range()`.
        if segments == 0 {
            return Err(GeoError::Value);
        }
        if segments < 0 {
            return Ok(vec![]);
        }
        let delta = length / segments as f64;
        Ok((0..=segments).map(|i| self.point(delta * i as f64)).collect())
    }

    pub fn circle_center(&self, t: f64) -> Vec3 {
        let p = self.point(t);
        let r = self.radius(t);
        let tan = self.tangent(t).normalize(r);
        p.add(Vec3::from_xyz(-tan.y, tan.x, tan.z))
    }
}

/// Mirrors `EulerSpiral.bspline`: fit points + length-scaled tangents
/// through global interpolation, knots scaled back to `length`.
/// Solved points diverge from LAPACK ~1e-12 like all interpolation.
pub fn euler_bspline(
    curvature: f64,
    length: f64,
    segments: i64,
    degree: i64,
    method: &str,
) -> Result<crate::bspline::BSpline, GeoError> {
    let e = EulerSpiral::new(curvature);
    let fit = e.approximate(length, segments)?;
    // Oracle `_params`: `delta * index` per index (NOT pinned linspace).
    let n = segments.max(0);
    let delta = length / segments as f64;
    let mut derivs = vec![];
    for i in 0..=n {
        let t = delta * i as f64;
        let tan = e.tangent(t);
        // Oracle: `.normalize(length)` raises on zero vectors.
        if tan.magnitude() == 0.0 {
            return Err(GeoError::Value);
        }
        derivs.push(tan.normalize(length));
    }
    let spline = crate::interpolate::global(&fit, degree, Some(derivs), method)?;
    // Oracle rebuild: same control points/order, knots scaled by length.
    let knots: Vec<f64> = spline.knot_list().into_iter().map(|v| v * length).collect();
    crate::bspline::BSpline::new(spline.control_points(), spline.order(), Some(knots), None)
}
