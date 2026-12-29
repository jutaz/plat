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
    let den = (c2y - c1y) * (s2x - s1x) - (c2x - c1x) * (s2y - s1y);
    if den.abs() <= abs_tol {
        return None;
    }
    let us = ((c2x - c1x) * (s1y - c1y) - (c2y - c1y) * (s1x - c1x)) / den;
    let point = (s1x + us * (s2x - s1x), s1y + us * (s2y - s1y));
    if virtual_ {
        return Some(point);
    }
    if (0.0..=1.0).contains(&us) {
        let uc = ((s2x - s1x) * (s1y - c1y) - (s2y - s1y) * (s1x - c1x)) / den;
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
    if p1.isclose(p2, 1e-9, abs_tol) {
        Ok(vec![p1])
    } else {
        Ok(vec![p1, p2])
    }
}

pub fn is_point_in_polygon_2d(point: P2, polygon: &[P2], abs_tol: f64) -> i64 {
    let mut polygon = polygon;
    if polygon.len() < 3 {
        return -1;
    }
    if isclose2(polygon[0], polygon[polygon.len() - 1]) {
        polygon = &polygon[..polygon.len() - 1];
    }
    if polygon.len() < 3 {
        return -1;
    }
    let (x, y) = point;
    let mut inside = false;
    let (mut x1, mut y1) = polygon[polygon.len() - 1];
    for &(x2, y2) in polygon {
        let (a, b) = if x2 < x1 { (x2, x1) } else { (x1, x2) };
        if a <= x && x <= b {
            let (c, d) = if y2 < y1 { (y2, y1) } else { (y1, y2) };
            if c <= y && y <= d && ((y2 - y1) * x - (x2 - x1) * y + (x2 * y1 - y2 * x1)).abs() <= abs_tol {
                return 0;
            }
        }
        if ((y1 <= y && y < y2) || (y2 <= y && y < y1)) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1 {
            inside = !inside;
        }
        x1 = x2;
        y1 = y2;
    }
    if inside {
        1
    } else {
        -1
    }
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
