//! Port of `ezdxf.math.construct2d` (pure-float subset) and `xround`.

use crate::ocs::arc_angle_span_rad;
use crate::vec3::Vec3;
use std::f64::consts::{PI, TAU};

pub const TOLERANCE: f64 = 1e-10;

pub type P2 = (f64, f64);

#[derive(Debug, PartialEq)]
pub enum MathError {
    ZeroDivision,
    Value,
    Assertion,
}

/// Python `round()` (half to even) for finite values.
pub fn py_round(v: f64) -> f64 {
    let r = v.round();
    if (v - v.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        return r - v.signum();
    }
    r
}

pub fn xround(value: f64, rounding: f64) -> f64 {
    if rounding == 0.0 {
        return py_round(value);
    }
    let factor = 1.0 / rounding;
    py_round(value * factor) / factor
}

/// `sign`: -1 for negative input, else +1 (0 -> +1).
pub fn sign(f: f64) -> f64 {
    if f < 0.0 {
        -1.0
    } else {
        1.0
    }
}

/// Python `divmod(a, b)` for floats and b > 0.
fn divmod(a: f64, b: f64) -> (f64, f64) {
    let m = a.rem_euclid(b);
    ((a - m) / b, m)
}

pub fn decdeg2dms(value: f64) -> (f64, f64, f64) {
    let (mnt, sec) = divmod(value * 3600.0, 60.0);
    let (deg, mnt) = divmod(mnt, 60.0);
    (deg, mnt, sec)
}

pub fn ellipse_param_span(start: f64, end: f64) -> f64 {
    crate::ellipse::param_span(start, end)
}

use crate::ocs::{py_isclose as isclose, py_mod as pymod};

pub fn enclosing_angles(angle: f64, start: f64, end: f64, ccw: bool, abs_tol: f64) -> bool {
    let s = pymod(start, std::f64::consts::TAU);
    let e = pymod(end, std::f64::consts::TAU);
    let a = pymod(angle, std::f64::consts::TAU);
    if isclose(s, e, abs_tol) {
        return isclose(s, a, abs_tol);
    }
    let span = (e - s).rem_euclid(std::f64::consts::TAU);
    let delta = (a - s).rem_euclid(std::f64::consts::TAU);
    let inside = delta <= span
        || (delta.min(std::f64::consts::TAU - delta)) <= abs_tol
        || (delta - span).abs() <= abs_tol;
    if ccw { inside } else { !inside }
}

pub fn is_point_on_line_2d(point: P2, start: P2, end: P2, ray: bool, abs_tol: f64) -> bool {
    let (px, py) = point;
    let (mut sx, mut sy) = start;
    let (mut ex, mut ey) = end;
    let on_line = ((ey - sy) * px - (ex - sx) * py + (ex * sy - ey * sx)).abs() <= abs_tol;
    if !on_line || ray {
        return on_line;
    }
    if sx > ex {
        std::mem::swap(&mut sx, &mut ex);
    }
    if !(sx - abs_tol <= px && px <= ex + abs_tol) {
        return false;
    }
    if sy > ey {
        std::mem::swap(&mut sy, &mut ey);
    }
    sy - abs_tol <= py && py <= ey + abs_tol
}

pub fn point_to_line_relation(point: P2, start: P2, end: P2, abs_tol: f64) -> i64 {
    let rel = (end.0 - start.0) * (point.1 - start.1) - (end.1 - start.1) * (point.0 - start.0);
    if rel.abs() <= abs_tol {
        0
    } else if rel < 0.0 {
        1
    } else {
        -1
    }
}

pub fn is_point_left_of_line(point: P2, start: P2, end: P2, colinear: bool) -> bool {
    let rel = point_to_line_relation(point, start, end, TOLERANCE);
    if colinear {
        rel < 1
    } else {
        rel < 0
    }
}

fn det(a: P2, b: P2) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn sub(a: P2, b: P2) -> P2 {
    (a.0 - b.0, a.1 - b.1)
}

fn vec2_isclose(a: P2, b: P2) -> bool {
    isclose(a.0, b.0, 1e-12) && isclose(a.1, b.1, 1e-12)
}

pub fn distance_point_line_2d(point: P2, start: P2, end: P2) -> Result<f64, MathError> {
    if vec2_isclose(start, end) {
        return Err(MathError::ZeroDivision);
    }
    let d = sub(end, start);
    Ok(det(sub(start, point), sub(end, point)).abs() / d.0.hypot(d.1))
}

pub fn circle_radius_3p(a: Vec3, b: Vec3, c: Vec3) -> Result<f64, MathError> {
    let ba = b.sub(a);
    let ca = c.sub(a);
    let cb = c.sub(b);
    let upper = ba.magnitude() * ca.magnitude() * cb.magnitude();
    let lower = ba.cross(ca).magnitude() * 2.0;
    if lower == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    Ok(upper / lower)
}

pub fn area(vertices: &[P2]) -> f64 {
    if vertices.len() < 3 {
        return 0.0;
    }
    let mut v = vertices.to_vec();
    if !vec2_isclose(v[0], v[v.len() - 1]) {
        v.push(v[0]);
    }
    let terms: Vec<f64> = v.windows(2).map(|w| w[0].0 * w[1].1 - w[0].1 * w[1].0).collect();
    pairwise_sum(&terms).abs() * 0.5
}

/// numpy's pairwise summation (`pairwise_sum` in `loops_utils.h.src`).
fn pairwise_sum(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        let mut res = 0.0;
        for x in a {
            res += x;
        }
        return res;
    }
    if n <= 128 {
        let mut r: [f64; 8] = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
        let mut i = 8;
        while i < n - (n % 8) {
            for (j, slot) in r.iter_mut().enumerate() {
                *slot += a[i + j];
            }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < n {
            res += a[i];
            i += 1;
        }
        return res;
    }
    let mut n2 = n / 2;
    n2 -= n2 % 8;
    pairwise_sum(&a[..n2]) + pairwise_sum(&a[n2..])
}

pub fn is_convex_polygon_2d(polygon: &[P2], strict: bool, epsilon: f64) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let mut global_sign = 0i32;
    let mut prev = polygon[polygon.len() - 1];
    let mut prev_prev = polygon[polygon.len() - 2];
    for &vertex in polygon {
        if vec2_isclose(vertex, prev) {
            continue;
        }
        let d = det(sub(prev, vertex), sub(prev_prev, prev));
        if d.abs() >= epsilon {
            let current = if d < 0.0 { -1 } else { 1 };
            if global_sign == 0 {
                global_sign = current;
            }
            if global_sign != current {
                return false;
            }
        } else if strict {
            return false;
        }
        prev_prev = prev;
        prev = vertex;
    }
    true
}

pub fn convex_hull_2d(points: &[P2]) -> Result<Vec<P2>, MathError> {
    let mut vertices: Vec<P2> = Vec::new();
    for p in points {
        if !vertices.iter().any(|q| q.0 == p.0 && q.1 == p.1) {
            vertices.push(*p);
        }
    }
    vertices.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.partial_cmp(&b.1).unwrap()));
    if vertices.len() < 3 {
        return Err(MathError::Value);
    }
    let cross = |o: P2, a: P2, b: P2| det(sub(a, o), sub(b, o));
    let n = vertices.len();
    let mut hull = vec![(0.0, 0.0); 2 * n];
    let mut k = 0usize;
    for v in &vertices {
        while k >= 2 && cross(hull[k - 2], hull[k - 1], *v) <= 0.0 {
            k -= 1;
        }
        hull[k] = *v;
        k += 1;
    }
    let t = k + 1;
    for i in (0..n - 1).rev() {
        while k >= t && cross(hull[k - 2], hull[k - 1], vertices[i]) <= 0.0 {
            k -= 1;
        }
        hull[k] = vertices[i];
        k += 1;
    }
    hull.truncate(k);
    Ok(hull)
}

pub fn closest_point(base: Vec3, points: &[Vec3]) -> Option<Vec3> {
    let mut best: Option<(f64, Vec3)> = None;
    for p in points {
        let d = base.distance(*p);
        if best.is_none_or(|(m, _)| d < m) {
            best = Some((d, *p));
        }
    }
    best.map(|(_, p)| p)
}

pub const RADIANS_180: f64 = PI;
