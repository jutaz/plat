//! Port of the pure-vector subset of `ezdxf.math.construct3d`.

use crate::construct::{intersection_ray_ray_3d, unit};
use crate::construct2d::{MathError, P2};
use crate::ocs::py_isclose;
use crate::vec3::Vec3;

const PI2: f64 = std::f64::consts::FRAC_PI_2;

fn close3(a: Vec3, b: Vec3, abs_tol: f64) -> bool {
    a.isclose(b, 1e-9, abs_tol)
}

pub fn is_planar_face(face: &[Vec3], abs_tol: f64) -> bool {
    if face.len() < 3 {
        return false;
    }
    if face.len() == 3 {
        return true;
    }
    let mut first: Option<Vec3> = None;
    for w in face.windows(3) {
        let Ok(normal) = unit(w[1].sub(w[0]).cross(w[2].sub(w[1]))) else {
            continue;
        };
        match first {
            None => first = Some(normal),
            Some(f) => {
                if !close3(f, normal, abs_tol) {
                    return false;
                }
            }
        }
    }
    first.is_some()
}

pub fn normal_vector_3p(a: Vec3, b: Vec3, c: Vec3) -> Result<Vec3, MathError> {
    unit(b.sub(a).cross(c.sub(a)))
}

pub fn best_fit_normal(vertices: &[Vec3]) -> Result<Vec3, MathError> {
    if vertices.len() < 3 {
        return Err(MathError::Value);
    }
    let mut v = vertices.to_vec();
    let first = v[0];
    if !close3(first, v[v.len() - 1], 1e-12) {
        v.push(first);
    }
    let (mut px, mut py, mut pz) = (first.x, first.y, first.z);
    let (mut nx, mut ny, mut nz) = (0.0, 0.0, 0.0);
    for p in &v[1..] {
        nx += (pz + p.z) * (py - p.y);
        ny += (px + p.x) * (pz - p.z);
        nz += (py + p.y) * (px - p.x);
        px = p.x;
        py = p.y;
        pz = p.z;
    }
    unit(Vec3::from_xyz(nx, ny, nz))
}

pub fn safe_normal_vector(vertices: &[Vec3]) -> Result<Vec3, MathError> {
    if vertices.len() < 3 {
        return Err(MathError::Value);
    }
    normal_vector_3p(vertices[0], vertices[1], vertices[2]).or_else(|_| best_fit_normal(vertices))
}

pub fn distance_point_line_3d(point: Vec3, start: Vec3, end: Vec3) -> Result<f64, MathError> {
    if close3(start, end, 1e-12) {
        return Err(MathError::ZeroDivision);
    }
    let v1 = point.sub(start);
    let dir = end.sub(start);
    if dir.magnitude() == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    let v2 = dir.project(v1);
    let diff = v1.magnitude_square() - v2.magnitude_square();
    Ok(if diff <= 0.0 { 0.0 } else { diff.sqrt() })
}

pub fn intersection_line_line_3d(line1: [Vec3; 2], line2: [Vec3; 2], virtual_: bool, abs_tol: f64) -> Result<Option<Vec3>, MathError> {
    let res = intersection_ray_ray_3d(line1, line2, abs_tol)?;
    if res.len() != 1 {
        return Ok(None);
    }
    let p = res[0];
    if virtual_ {
        return Ok(Some(p));
    }
    let inside = |line: [Vec3; 2]| {
        let lo = Vec3::from_xyz(line[0].x.min(line[1].x), line[0].y.min(line[1].y), line[0].z.min(line[1].z));
        let hi = Vec3::from_xyz(line[0].x.max(line[1].x), line[0].y.max(line[1].y), line[0].z.max(line[1].z));
        lo.x <= p.x && p.x <= hi.x && lo.y <= p.y && p.y <= hi.y && lo.z <= p.z && p.z <= hi.z
    };
    Ok(if inside(line1) && inside(line2) { Some(p) } else { None })
}

pub fn linear_vertex_spacing(start: Vec3, end: Vec3, count: i64) -> Vec<Vec3> {
    if count <= 2 {
        return vec![start, end];
    }
    let distance = end.sub(start);
    if distance.is_null() {
        return vec![start; count as usize];
    }
    let mut out = vec![start];
    let step = distance.normalize(distance.magnitude() / (count - 1) as f64);
    let mut cur = start;
    for _ in 1..count - 1 {
        cur = cur.add(step);
        out.push(cur);
    }
    out.push(end);
    out
}

pub fn spherical_envelope(points: &[Vec3]) -> Result<(Vec3, f64), MathError> {
    if points.is_empty() {
        return Err(MathError::ZeroDivision);
    }
    let mut sum = Vec3::new();
    for p in points {
        sum = sum.add(*p);
    }
    let centroid = sum.div(points.len() as f64);
    let radius = points.iter().map(|p| centroid.distance(*p)).fold(f64::MIN, f64::max);
    Ok((centroid, radius))
}

pub fn angle_between(a: Vec3, b: Vec3) -> Result<f64, MathError> {
    let cos = unit(a)?.dot(unit(b)?).clamp(-1.0, 1.0);
    Ok(cos.acos())
}

pub fn inscribe_circle_tangent_length(dir1: Vec3, dir2: Vec3, radius: f64) -> Result<f64, MathError> {
    let alpha = angle_between(dir1, dir2)?;
    let beta = PI2 - alpha / 2.0;
    if py_isclose(beta.abs(), PI2, 0.0) {
        return Ok(0.0);
    }
    Ok((beta.tan() * radius).abs())
}

pub fn bending_angle(dir1: Vec3, dir2: Vec3, normal: Vec3) -> Result<f64, MathError> {
    let angle = angle_between(dir1, dir2)?;
    let nn = dir1.cross(dir2);
    if close3(nn, normal, 1e-12) || nn.is_null() {
        Ok(angle)
    } else if close3(nn, normal.neg(), 1e-12) {
        Ok(-angle)
    } else {
        Err(MathError::Value)
    }
}

pub fn is_axes_aligned_rectangle_2d(points: &[P2]) -> bool {
    let h = |a: P2, b: P2| py_isclose(a.1, b.1, 0.0);
    let v = |a: P2, b: P2| py_isclose(a.0, b.0, 0.0);
    let close = |a: P2, b: P2| py_isclose(a.0, b.0, 1e-12) && py_isclose(a.1, b.1, 1e-12);
    let mut count = points.len();
    if close(points[0], points[points.len() - 1]) {
        count -= 1;
    }
    if count != 4 {
        return false;
    }
    let (p0, p1, p2, p3) = (points[0], points[1], points[2], points[3]);
    (h(p0, p1) && v(p1, p2) && h(p2, p3) && v(p3, p0)) || (h(p1, p2) && v(p2, p3) && h(p3, p0) && v(p0, p1))
}
