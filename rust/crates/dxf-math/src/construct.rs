//! Port of `ezdxf.math._construct` (intersections, orientation, polygon test, mercator).

use crate::construct2d::{MathError, P2, TOLERANCE};
use crate::vec3::Vec3;

const REL_TOL: f64 = 1e-9;
const ABS_TOL: f64 = 1e-12;

fn isclose2(a: P2, b: P2) -> bool {
    crate::ocs::py_isclose(a.0, b.0, ABS_TOL) && crate::ocs::py_isclose(a.1, b.1, ABS_TOL)
}

pub fn has_clockwise_orientation(vertices: &[P2]) -> Result<bool, MathError> {
    if vertices.len() < 3 {
        return Err(MathError::Value);
    }
    let mut v = vertices.to_vec();
    let p1 = v[0];
    let p2 = v[v.len() - 1];
    // close polygon:
    if !isclose2(p1, p2) {
        v.push(p1);
    }

    // Translate all vertices by the first vertex to reduce the loss of
    // precision for polygons far from the origin:
    let (origin_x, origin_y) = p1;
    let mut s = 0.0;
    let mut x1 = 0.0;
    let mut y1 = 0.0;
    for index in 1..v.len() {
        let p2 = v[index];
        let x2 = p2.0 - origin_x;
        let y2 = p2.1 - origin_y;
        s += (x2 - x1) * (y2 + y1);
        x1 = x2;
        y1 = y2;
    }
    Ok(s > 0.0)
}

pub fn intersection_line_line_2d(line1: [P2; 2], line2: [P2; 2], virtual_: bool, abs_tol: f64) -> Option<P2> {
    let [(s1x, s1y), (s2x, s2y)] = line1;
    let [(c1x, c1y), (c2x, c2y)] = line2;
    let dx1 = s2x - s1x;
    let dy1 = s2y - s1y;
    let dx2 = c2x - c1x;
    let dy2 = c2y - c1y;
    let den = dy2 * dx1 - dx2 * dy1;
    if den == 0.0 || den.abs() <= (abs_tol * dx1.hypot(dy1) * dx2.hypot(dy2)) {
        return None;
    }
    let us = (dx2 * (s1y - c1y) - dy2 * (s1x - c1x)) / den;
    let point = (s1x + us * dx1, s1y + us * dy1);
    if virtual_ {
        return Some(point);
    }
    if (0.0..=1.0).contains(&us) {
        let uc = (dx1 * (s1y - c1y) - dy1 * (s1x - c1x)) / den;
        if (0.0..=1.0).contains(&uc) {
            return Some(point);
        }
    }
    None
}

fn determinant(v1: Vec3, v2: Vec3, v3: Vec3) -> f64 {
    let (e11, e12, e13) = (v1.x, v1.y, v1.z);
    let (e21, e22, e23) = (v2.x, v2.y, v2.z);
    let (e31, e32, e33) = (v3.x, v3.y, v3.z);
    e11 * e22 * e33 + e12 * e23 * e31 + e13 * e21 * e32 - e13 * e22 * e31 - e11 * e23 * e32 - e12 * e21 * e33
}

pub(crate) fn unit(v: Vec3) -> Result<Vec3, MathError> {
    let m = v.magnitude();
    if m == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    Ok(v.normalize(1.0))
}

pub fn intersection_ray_ray_3d(ray1: [Vec3; 2], ray2: [Vec3; 2], abs_tol: f64) -> Result<Vec<Vec3>, MathError> {
    let [o1, p1] = ray1;
    let [o2, p2] = ray2;
    let d1 = unit(p1.sub(o1))?;
    let d2 = unit(p2.sub(o2))?;
    let d1xd2 = d1.cross(d2);
    let denominator = d1xd2.magnitude_square();
    if denominator <= abs_tol {
        return Ok(vec![]);
    }
    let o2_o1 = o2.sub(o1);
    let det1 = determinant(o2_o1, d2, d1xd2);
    let det2 = determinant(o2_o1, d1, d1xd2);
    let p1 = o1.add(d1.mul(det1 / denominator));
    let p2 = o2.add(d2.mul(det2 / denominator));
    if abs_tol < 0.0 {
        return Err(MathError::Value);
    }
    if p1.isclose(p2, 1e-9, abs_tol) {
        Ok(vec![p1])
    } else {
        Ok(vec![p1, p2])
    }
}

fn as_tolerance(value: f64) -> Result<f64, MathError> {
    if !value.is_finite() {
        return Err(MathError::Value);
    }
    if value < 0.0 {
        return Err(MathError::Value);
    }
    Ok(value)
}

fn is_on_segment_fast(dx: f64, dy: f64, dxp: f64, dyp: f64, abs_tol: f64) -> bool {
    let len_sq = dx * dx + dy * dy;
    let tol_sq = abs_tol * abs_tol;
    if len_sq == 0.0 {
        return dxp * dxp + dyp * dyp <= tol_sq;
    }
    let proj = dxp * dx + dyp * dy;
    if proj <= 0.0 {
        return dxp * dxp + dyp * dyp <= tol_sq;
    }
    if proj >= len_sq {
        let dxp2 = dxp - dx;
        let dyp2 = dyp - dy;
        return dxp2 * dxp2 + dyp2 * dyp2 <= tol_sq;
    }
    let cross = dxp * dy - dyp * dx;
    cross.abs() <= abs_tol * len_sq.sqrt()
}

fn is_on_segment(x: f64, y: f64, x1: f64, y1: f64, x2: f64, y2: f64, abs_tol: f64) -> bool {
    if abs_tol < 0.0 {
        return false;
    }
    is_on_segment_fast(x2 - x1, y2 - y1, x - x1, y - y1, abs_tol)
}

fn ray_crosses_point(x: f64, y: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> bool {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let px = x - x1;
    let py = y - y1;
    let cross = dx * py - dy * px;
    cross != 0.0 && ((cross > 0.0) == (dy > 0.0))
}

pub fn is_point_in_polygon_2d(point: P2, polygon: &[P2], abs_tol: f64) -> Result<i64, MathError> {
    let tolerance = as_tolerance(abs_tol)?;
    if !point.0.is_finite() || !point.1.is_finite() {
        return Err(MathError::Value);
    }
    let mut vertices: Vec<P2> = Vec::with_capacity(polygon.len());
    for &p in polygon {
        if !p.0.is_finite() || !p.1.is_finite() {
            return Err(MathError::Value);
        }
        vertices.push(p);
    }
    let mut size = vertices.len();
    if size < 3 {
        return Ok(-1);
    }
    let first = vertices[0];
    let last_v = vertices[size - 1];
    if (last_v.0 - first.0).abs() <= tolerance && (last_v.1 - first.1).abs() <= tolerance {
        size -= 1;
    }
    if size < 3 {
        return Ok(-1);
    }

    let (x, y) = point;
    let mut inside = false;
    let (mut x1, mut y1) = vertices[size - 1];
    for i in 0..size {
        let (x2, y2) = vertices[i];
        if is_on_segment(x, y, x1, y1, x2, y2, tolerance) {
            return Ok(0);
        }
        if ((y1 <= y && y < y2) || (y2 <= y && y < y1)) && ray_crosses_point(x, y, x1, y1, x2, y2) {
            inside = !inside;
        }
        x1 = x2;
        y1 = y2;
    }
    if inside { Ok(1) } else { Ok(-1) }
}

const SEMI_MAJOR: f64 = 6378137.0;
const ECCENTRIC: f64 = 0.08181919092890624;
const PI_2: f64 = 1.5707963267948966;
const PI_4: f64 = 0.7853981633974483;

pub fn gps_to_world_mercator(longitude: f64, latitude: f64) -> Result<(f64, f64), MathError> {
    if !longitude.is_finite() || !latitude.is_finite() {
        return Err(MathError::Value);
    }
    if latitude <= -90.0 || latitude >= 90.0 {
        return Err(MathError::Value);
    }
    let lon = longitude.to_radians();
    let lat = latitude.to_radians();
    let a = SEMI_MAJOR;
    let e = ECCENTRIC;
    let e_sin_lat = lat.sin() * e;
    let c = ((1.0 - e_sin_lat) / (1.0 + e_sin_lat)).powf(e / 2.0);
    let y = a * ((PI_4 + lat / 2.0).tan() * c).ln();
    let x = a * lon;
    if !x.is_finite() || !y.is_finite() {
        return Err(MathError::Value);
    }
    Ok((x, y))
}

pub fn world_mercator_to_gps(x: f64, y: f64, tol: f64) -> Result<(f64, f64), MathError> {
    if !x.is_finite() || !y.is_finite() {
        return Err(MathError::Value);
    }
    if !tol.is_finite() || tol <= 0.0 {
        return Err(MathError::Value);
    }
    let a = SEMI_MAJOR;
    let e = ECCENTRIC;
    let e2 = e / 2.0;
    let pi2 = PI_2;
    let exponent = -y / a;
    if exponent > 709.782712893384 {
        return Err(MathError::Value);
    }
    let t = exponent.exp();
    let mut latitude_prev = pi2 - 2.0 * t.atan();
    let mut latitude = latitude_prev;
    let mut converged = false;
    for _ in 0..100 {
        let e_sin_lat = latitude_prev.sin() * e;
        latitude = pi2 - 2.0 * (t * ((1.0 - e_sin_lat) / (1.0 + e_sin_lat)).powf(e2)).atan();
        if (latitude - latitude_prev).abs() <= tol {
            converged = true;
            break;
        }
        latitude_prev = latitude;
    }
    if !converged {
        return Err(MathError::Value);
    }
    let longitude_deg = (x / a).to_degrees();
    let latitude_deg = latitude.to_degrees();
    if !(-90.0 < latitude_deg && latitude_deg < 90.0) {
        return Err(MathError::Value);
    }
    Ok((longitude_deg, latitude_deg))
}

pub const DEFAULT_TOL: f64 = TOLERANCE;
