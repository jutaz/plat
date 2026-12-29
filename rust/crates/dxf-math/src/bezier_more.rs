//! Remaining `ezdxf.math.curvetools` functions (Cython `Vec3` arithmetic).

use crate::bezier::Bezier;
use crate::linalg::cubic_equation;
use crate::Vec3;
use crate::constructions::GeoError;

#[derive(Debug, PartialEq, Eq)]
pub enum CurveError {
    ZeroDivision,
    Value,
}

pub fn quadratic_to_cubic_bezier(cp: [Vec3; 3]) -> [Vec3; 4] {
    let [start, control, end] = cp;
    let c1 = start.add((control - start).mul(2.0).div(3.0));
    let c2 = end.add((control - end).mul(2.0).div(3.0));
    [start, c1, c2, end]
}

pub fn have_bezier_curves_g1_continuity(b1: &[Vec3], b2: &[Vec3], g1_tol: f64) -> bool {
    let (e, s) = (b1[b1.len() - 1], b2[0]);
    if !e.isclose(s, 1e-9, 1e-12) {
        return false;
    }
    let tangent = |a: Vec3, b: Vec3| {
        let v = a - b;
        let m = v.magnitude();
        if m == 0.0 {
            None
        } else {
            Some(v.normalize(1.0))
        }
    };
    let (Some(te), Some(ts)) = (tangent(e, b1[b1.len() - 2]), tangent(b2[1], b2[0])) else {
        return false;
    };
    let d = te.dot(ts);
    crate::ocs::py_isclose(d, 1.0, g1_tol)
}

pub fn split_bezier(points: &[Vec3], t: f64) -> Result<(Vec<Vec3>, Vec<Vec3>), CurveError> {
    if points.len() < 2 || t < 0.0 || t > 1.0 {
        return Err(CurveError::Value);
    }
    let (mut left, mut right) = (vec![], vec![]);
    let mut cur = points.to_vec();
    loop {
        let n = cur.len() - 1;
        left.push(cur[0]);
        right.push(cur[n]);
        if n == 0 {
            break;
        }
        cur = (0..n).map(|i| cur[i].mul(1.0 - t).add(cur[i + 1].mul(t))).collect();
    }
    Ok((left, right))
}

pub fn quadratic_bezier_from_3p(p1: Vec3, p2: Vec3, p3: Vec3) -> Result<[Vec3; 3], CurveError> {
    let (s, b, e) = (p1, p2, p3);
    let d1 = (s - b).magnitude();
    let d2 = (e - b).magnitude();
    if d1 + d2 == 0.0 {
        return Err(CurveError::ZeroDivision);
    }
    let t = d1 / (d1 + d2);
    let mt = 1.0 - t;
    let mt2 = mt * mt;
    let u = mt2 / (t * t + mt2);
    let c = s.mul(u).add(e.mul(1.0 - u));
    let t2 = t * t;
    let ratio = ((t2 + mt2 - 1.0) / (t2 + mt2)).abs();
    if ratio == 0.0 {
        return Err(CurveError::ZeroDivision);
    }
    let a = b.add((b - c).div(ratio));
    Ok([s, a, e])
}

pub fn cubic_bezier_from_3p(p1: Vec3, p2: Vec3, p3: Vec3) -> Result<[Vec3; 4], CurveError> {
    quadratic_bezier_from_3p(p1, p2, p3).map(quadratic_to_cubic_bezier)
}

fn bezier4poly(a: f64, b: f64, c: f64, d: f64) -> [f64; 4] {
    let (a3, b3, c3) = (a * 3.0, b * 3.0, c * 3.0);
    [-a + b3 - c3 + d, a3 - b * 6.0 + c3, -a3 + b3, a]
}

pub fn intersection_ray_cubic_bezier_2d(p0: Vec3, p1: Vec3, cp: &[Vec3]) -> Result<Vec<(f64, f64)>, GeoError> {
    let a = p1.y - p0.y;
    let b = p0.x - p1.x;
    let c = p0.x * (p0.y - p1.y) + p0.y * (p1.x - p0.x);
    let bx = bezier4poly(cp[0].x, cp[1].x, cp[2].x, cp[3].x);
    let by = bezier4poly(cp[0].y, cp[1].y, cp[2].y, cp[3].y);
    let mut params: Vec<f64> = cubic_equation(
        a * bx[0] + b * by[0],
        a * bx[1] + b * by[1],
        a * bx[2] + b * by[2],
        a * bx[3] + b * by[3] + c,
    )?
    .into_iter()
    .filter(|v| (0.0..=1.0).contains(v))
    .collect();
    params.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let curve = Bezier::new(cp, 4).expect("cubic");
    Ok(params
        .into_iter()
        .map(|t| {
            let p = curve.point(t).expect("point");
            (p.x, p.y)
        })
        .collect())
}

const _MACHINE_EPSILON: f64 = 2.220446049250313e-16;

fn _evaluate_bezier(control_points: &[Vec3], t: f64) -> Vec3 {
    if t == 0.0 { return control_points[0]; }
    if t == 1.0 { return *control_points.last().unwrap(); }
    let origin = control_points[0];
    let mut work: Vec<Vec3> = control_points.iter().map(|p| *p - origin).collect();
    let degree = work.len() - 1;
    for level in 0..degree {
        for index in 0..(degree - level) {
            let start = work[index];
            let end = work[index + 1];
            work[index] = start + (end - start) * t;
        }
    }
    origin + work[0]
}

fn _adjacent_differences(values: &[f64]) -> Vec<f64> {
    (0..values.len()-1).map(|i| values[i+1] - values[i]).collect()
}

fn _cubic_derivative_coefficients(values: &[f64]) -> (f64,f64,f64) {
    let d = _adjacent_differences(values);
    (d[0] - 2.0*d[1] + d[2], 2.0*(d[1]-d[0]), d[0])
}

fn _quadratic_derivative_coefficients(values: &[f64]) -> (f64,f64) {
    let d = _adjacent_differences(values);
    (d[1]-d[0], d[0])
}

fn _valid_unit_interval_roots(roots: impl IntoIterator<Item=f64>) -> Vec<f64> {
    roots.into_iter().filter(|r| *r > 0.0 && *r < 1.0).collect()
}

fn _linear_roots(mut a: f64, mut b: f64, abs_tol: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs());
    if scale == 0.0 { return vec![]; }
    a /= scale; b /= scale;
    if a.abs() < abs_tol || a == 0.0 { return vec![]; }
    _valid_unit_interval_roots([ -b / a ])
}

fn _quadratic_roots(mut a: f64, mut b: f64, mut c: f64, abs_tol: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs()).max(c.abs());
    if scale == 0.0 { return vec![]; }
    a /= scale; b /= scale; c /= scale;
    if a.abs() < abs_tol || a == 0.0 {
        if b.abs() < abs_tol || b == 0.0 { return vec![]; }
        return _valid_unit_interval_roots([-c / b]);
    }
    let mut discriminant = b*b - 4.0*a*c;
    if discriminant < 0.0 {
        let roundoff = 8.0 * _MACHINE_EPSILON * ( (b*b).abs().max((4.0*a*c).abs()) );
        if discriminant >= -roundoff { discriminant = 0.0; } else { return vec![]; }
    }
    let sqrt_discriminant = discriminant.sqrt();
    if sqrt_discriminant == 0.0 {
        return _valid_unit_interval_roots([-b / (2.0*a)]);
    }
    let q = -0.5 * (b + sqrt_discriminant.copysign(b));
    _valid_unit_interval_roots([q/a, c/q])
}

fn as_tolerance(abs_tol: f64) -> Result<f64, &'static str> {
    if !abs_tol.is_finite() || abs_tol < 0.0 { return Err("ValueError"); }
    Ok(abs_tol)
}

fn check_finite_points(control_points: &[Vec3]) -> Result<(), &'static str> {
    for p in control_points {
        if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() { return Err("ValueError"); }
    }
    Ok(())
}

pub fn cubic_bezier_bbox_points(control_points: &[Vec3; 4], abs_tol: f64) -> Result<crate::bbox::BBox, &'static str> {
    let tol = as_tolerance(abs_tol)?;
    let cp = *control_points;
    check_finite_points(&cp)?;
    let mut roots: Vec<f64> = vec![];
    for axis in 0..3 {
        let values: Vec<f64> = cp.iter().map(|p| match axis { 0=>p.x, 1=>p.y, _=>p.z }).collect();
        let (a,b,c) = _cubic_derivative_coefficients(&values);
        roots.extend(_quadratic_roots(a,b,c,tol));
    }
    let mut pts: Vec<[f64;3]> = vec![[cp[0].x,cp[0].y,cp[0].z], [cp[3].x,cp[3].y,cp[3].z]];
    for t in roots {
        let p = _evaluate_bezier(&cp, t);
        pts.push([p.x,p.y,p.z]);
    }
    Ok(crate::bbox::BBox::new(3, &pts))
}

pub fn quadratic_bezier_bbox_points(control_points: &[Vec3; 3], abs_tol: f64) -> Result<crate::bbox::BBox, &'static str> {
    let tol = as_tolerance(abs_tol)?;
    let cp = *control_points;
    check_finite_points(&cp)?;
    let mut roots: Vec<f64> = vec![];
    for axis in 0..3 {
        let values: Vec<f64> = cp.iter().map(|p| match axis { 0=>p.x, 1=>p.y, _=>p.z }).collect();
        let (a,b) = _quadratic_derivative_coefficients(&values);
        roots.extend(_linear_roots(a,b,tol));
    }
    let mut pts: Vec<[f64;3]> = vec![[cp[0].x,cp[0].y,cp[0].z], [cp[2].x,cp[2].y,cp[2].z]];
    for t in roots {
        let p = _evaluate_bezier(&cp, t);
        pts.push([p.x,p.y,p.z]);
    }
    Ok(crate::bbox::BBox::new(3, &pts))
}

