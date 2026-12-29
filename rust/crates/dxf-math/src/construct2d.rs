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
    Intersection,
}

impl MathError {
    pub fn name(self) -> &'static str {
        match self {
            MathError::ZeroDivision => "ZeroDivisionError",
            MathError::Value => "ValueError",
            MathError::Assertion => "AssertionError",
            MathError::Intersection => "IntersectionError",
        }
    }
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
    arc_angle_span_rad(start, end)
}

use crate::ocs::{py_isclose as isclose, py_mod as pymod};

pub fn enclosing_angles(angle: f64, start: f64, end: f64, ccw: bool, abs_tol: f64) -> bool {
    // mirror Python as_float/as_tolerance? skip type checks; assume finite
    let a = pymod(angle, std::f64::consts::TAU);
    let s = pymod(start, std::f64::consts::TAU);
    let e = pymod(end, std::f64::consts::TAU);
    let tol = abs_tol;
    if isclose(s, e, tol) {
        let delta = (a - s).abs();
        return delta.min(std::f64::consts::TAU - delta) <= tol;
    }
    let tau = std::f64::consts::TAU;
    let span = (e - s).rem_euclid(tau);
    let delta = (a - s).rem_euclid(tau);
    let inside = delta <= span
        || delta.min(tau - delta) <= tol
        || (delta - span).abs() <= tol;
    if ccw { inside } else { !inside }
}

pub fn is_point_on_line_2d(point: P2, start: P2, end: P2, ray: bool, abs_tol: f64) -> bool {
    let (px, py) = point;
    let (sx, sy) = start;
    let (ex, ey) = end;
    let (dx, dy, length) = (ex - sx, ey - sy, ((ex - sx).powi(2) + (ey - sy).powi(2)).sqrt());
    if length == 0.0 {
        return ((px - sx).powi(2) + (py - sy).powi(2)).sqrt() <= abs_tol;
    }
    let cross = dx * (py - sy) - dy * (px - sx);
    if cross.abs() > abs_tol * length {
        return false;
    }
    if ray {
        return true;
    }
    px >= sx.min(ex) - abs_tol && px <= sx.max(ex) + abs_tol
        && py >= sy.min(ey) - abs_tol && py <= sy.max(ey) + abs_tol
}

pub fn point_to_line_relation(point: P2, start: P2, end: P2, abs_tol: f64) -> Result<i64, MathError> {
    let (sx, sy) = start;
    let (ex, ey) = end;
    let dx = ex - sx;
    let dy = ey - sy;
    let length = dx.hypot(dy);
    if length == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    let (px, py) = point;
    let rel = dx * (py - sy) - dy * (px - sx);
    if rel.abs() <= abs_tol * length {
        Ok(0)
    } else if rel < 0.0 {
        Ok(1)
    } else {
        Ok(-1)
    }
}

pub fn is_point_left_of_line(point: P2, start: P2, end: P2, colinear: bool) -> Result<bool, MathError> {
    let rel = point_to_line_relation(point, start, end, TOLERANCE)?;
    if colinear {
        Ok(rel < 1)
    } else {
        Ok(rel < 0)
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
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let length = dx.hypot(dy);
    if length == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    Ok((dx * (point.1 - start.1) - dy * (point.0 - start.0)).abs() / length)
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
    let ox = vertices[0].0;
    let oy = vertices[0].1;
    let mut x1 = 0.0;
    let mut y1 = 0.0;
    let mut area2 = 0.0;
    for v in &vertices[1..] {
        let x2 = v.0 - ox;
        let y2 = v.1 - oy;
        area2 += x1 * y2 - y1 * x2;
        x1 = x2;
        y1 = y2;
    }
    area2.abs() * 0.5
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

fn as_tolerance(value: f64, _name: &str) -> Result<f64, MathError> {
    if !value.is_finite() {
        if value.is_nan() {
            return Err(MathError::Value);
        }
        return Err(MathError::Value);
    }
    if value < 0.0 {
        return Err(MathError::Value);
    }
    Ok(value)
}

fn as_vec2_polygon(polygon: &[P2]) -> Result<Vec<P2>, MathError> {
    let mut out = Vec::with_capacity(polygon.len());
    for &p in polygon {
        if !p.0.is_finite() || !p.1.is_finite() {
            return Err(MathError::Value);
        }
        out.push(p);
    }
    Ok(out)
}

pub fn is_convex_polygon_2d(polygon: &[P2], strict: bool, epsilon: f64) -> Result<bool, MathError> {
    let tolerance = as_tolerance(epsilon, "epsilon")?;
    let vertices = as_vec2_polygon(polygon)?;
    let mut filtered: Vec<P2> = Vec::new();
    if vertices.is_empty() {
        return Ok(false);
    }
    let mut previous = vertices[vertices.len() - 1];
    for &vertex in &vertices {
        if (vertex.0 - previous.0).hypot(vertex.1 - previous.1) > TOLERANCE {
            filtered.push(vertex);
        }
        previous = vertex;
    }
    let size = filtered.len();
    if size < 3 {
        return Ok(false);
    }

    // Translate to relative coordinates before scaling to preserve precision
    // for polygons far from the origin:
    let (ox, oy) = filtered[0];
    let mut coordinate_scale = 0.0f64;
    for &(x, y) in &filtered {
        let dx = (x - ox).abs();
        let dy = (y - oy).abs();
        if dx > coordinate_scale {
            coordinate_scale = dx;
        }
        if dy > coordinate_scale {
            coordinate_scale = dy;
        }
    }
    if coordinate_scale == 0.0 {
        return Ok(false);
    }

    let (mut px, mut py) = filtered[size - 1];
    let (mut cx, mut cy) = filtered[0];
    px = (px - ox) / coordinate_scale;
    py = (py - oy) / coordinate_scale;
    cx = (cx - ox) / coordinate_scale;
    cy = (cy - oy) / coordinate_scale;
    let mut global_sign = 0i32;
    for index in 0..size {
        let (nx, ny) = if index + 1 < size {
            let (x, y) = filtered[index + 1];
            ((x - ox) / coordinate_scale, (y - oy) / coordinate_scale)
        } else {
            let (x, y) = filtered[0];
            ((x - ox) / coordinate_scale, (y - oy) / coordinate_scale)
        };
        let e1x = cx - px;
        let e1y = cy - py;
        let e2x = nx - cx;
        let e2y = ny - cy;
        let lengths = e1x.hypot(e1y) * e2x.hypot(e2y);
        let normalized = if lengths > 0.0 {
            (e1x * e2y - e1y * e2x) / lengths
        } else {
            0.0
        };
        if normalized.abs() >= tolerance {
            if normalized != 0.0 {
                let current_sign = if normalized > 0.0 { 1 } else { -1 };
                if global_sign == 0 {
                    global_sign = current_sign;
                } else if global_sign != current_sign {
                    return Ok(false);
                }
            }
        } else if strict {
            return Ok(false);
        }
        px = cx;
        py = cy;
        cx = nx;
        cy = ny;
    }
    Ok(global_sign != 0)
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
