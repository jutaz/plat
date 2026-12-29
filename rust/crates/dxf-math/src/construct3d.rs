//! Port of the pure-vector subset of `ezdxf.math.construct3d`.

use crate::construct::{intersection_ray_ray_3d, unit};
use crate::construct2d::{MathError, P2};
use crate::ocs::py_isclose;
use crate::vec3::Vec3;
use std::collections::HashSet;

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
    let line = end.sub(start);
    let length = line.magnitude();
    if length == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    Ok(point.sub(start).cross(line).magnitude() / length)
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
    for index in 1..count - 1 {
        out.push(start.lerp(end, index as f64 / (count - 1) as f64));
    }
    out.push(end);
    out
}

pub fn spherical_envelope(points: &[Vec3]) -> Result<(Vec3, f64), MathError> {
    if points.is_empty() {
        return Err(MathError::Value);
    }
    let origin = points[0];
    let count = points.len() as f64;
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut sz = 0.0;
    for p in points {
        sx += p.x - origin.x;
        sy += p.y - origin.y;
        sz += p.z - origin.z;
    }
    let cx = sx / count;
    let cy = sy / count;
    let cz = sz / count;
    let mut max_sq = 0.0;
    for p in points {
        let dx = p.x - origin.x - cx;
        let dy = p.y - origin.y - cy;
        let dz = p.z - origin.z - cz;
        let dist_sq = dx * dx + dy * dy + dz * dz;
        if dist_sq > max_sq {
            max_sq = dist_sq;
        }
    }
    Ok((Vec3::from_xyz(origin.x + cx, origin.y + cy, origin.z + cz), max_sq.sqrt()))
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
    if dir1.magnitude() == 0.0 || dir2.magnitude() == 0.0 {
        return Err(MathError::Value);
    }
    if normal.magnitude() == 0.0 {
        return Err(MathError::Value);
    }
    let angle = angle_between(dir1, dir2)?;
    let nn = dir1.cross(dir2);
    let cross_magnitude = nn.magnitude();
    if cross_magnitude <= 1e-12 {
        return Ok(angle);
    }
    let cross_unit = nn.normalize(1.0);
    let normal_unit = normal.normalize(1.0);
    if cross_unit.isclose(normal_unit, 0.0, 1e-12) {
        Ok(angle)
    } else if cross_unit.isclose(normal_unit.neg(), 0.0, 1e-12) {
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

/// `PlaneLocationState` codes: COPLANAR=0, FRONT=1, BACK=2, SPANNING=3.
pub const COPLANAR: i64 = 0;
pub const FRONT: i64 = 1;
pub const BACK: i64 = 2;

pub const PLANE_EPSILON: f64 = 1e-9;

/// Port of `ezdxf.math.construct3d.Plane`.
#[derive(Debug, Clone, Copy)]
pub struct Plane {
    normal: Vec3,
    distance: f64,
}

impl Plane {
    pub fn new(normal: Vec3, distance: f64) -> Result<Plane, MathError> {
        if normal.magnitude() == 0.0 {
            return Err(MathError::Value);
        }
        if !normal.x.is_finite() || !normal.y.is_finite() || !normal.z.is_finite() || !distance.is_finite() {
            return Err(MathError::Value);
        }
        Ok(Plane { normal: normal.normalize(1.0), distance })
    }

    pub fn from_3p(a: Vec3, b: Vec3, c: Vec3) -> Result<Plane, MathError> {
        // Oracle catches ZeroDivisionError and raises ValueError.
        let n = unit(b.sub(a).cross(c.sub(a))).map_err(|_| MathError::Value)?;
        Plane::new(n, n.dot(a))
    }

    pub fn from_vector(v: Vec3) -> Result<Plane, MathError> {
        // Oracle catches ZeroDivisionError and raises ValueError.
        if v.magnitude() == 0.0 {
            return Err(MathError::Value);
        }
        Ok(Plane { normal: v.normalize(1.0), distance: v.magnitude() })
    }

    pub fn normal(self) -> Vec3 {
        self.normal
    }

    pub fn distance_from_origin(self) -> f64 {
        self.distance
    }

    pub fn vector(self) -> Vec3 {
        self.normal.mul(self.distance)
    }

    pub fn eq_plane(self, other: Plane) -> bool {
        self.vector() == other.vector()
    }

    pub fn signed_distance_to(self, v: Vec3) -> f64 {
        self.normal.dot(v) - self.distance
    }

    pub fn distance_to(self, v: Vec3) -> f64 {
        self.signed_distance_to(v).abs()
    }

    pub fn is_coplanar_vertex(self, v: Vec3, abs_tol: f64) -> bool {
        self.distance_to(v) < abs_tol
    }

    pub fn is_coplanar_plane(self, other: Plane, abs_tol: f64) -> bool {
        let tol = abs_tol;
        let same = self.normal.isclose(other.normal, 0.0, tol);
        if same {
            return (self.distance - other.distance).abs() < tol;
        }
        let opp = self.normal.isclose(other.normal.mul(-1.0), 0.0, tol);
        if opp {
            return (self.distance + other.distance).abs() < tol;
        }
        false
    }

    pub fn vertex_location_state(self, v: Vec3, abs_tol: f64) -> i64 {
        let d = self.signed_distance_to(v);
        if d < -abs_tol {
            BACK
        } else if d > abs_tol {
            FRONT
        } else {
            COPLANAR
        }
    }

    pub fn intersect_line(self, start: Vec3, end: Vec3, coplanar: bool, abs_tol: f64) -> Option<Vec3> {
        let s0 = self.vertex_location_state(start, abs_tol);
        let s1 = self.vertex_location_state(end, abs_tol);
        if s0 == s1 {
            return None;
        }
        if !coplanar && (s0 == COPLANAR || s1 == COPLANAR) {
            return None;
        }
        let denom = self.normal.dot(end.sub(start));
        if denom == 0.0 {
            return None;
        }
        Some(start.lerp(end, (self.distance - self.normal.dot(start)) / denom))
    }

    pub fn intersect_ray(self, origin: Vec3, direction: Vec3) -> Option<Vec3> {
        // Oracle: ZeroDivisionError -> None.
        let denom = self.normal.dot(direction);
        if denom == 0.0 {
            return None;
        }
        Some(origin.add(direction.mul((self.distance - self.normal.dot(origin)) / denom)))
    }
}

pub fn split_polygon_by_plane(
    polygon: &[Vec3],
    plane: Plane,
    coplanar: bool,
    abs_tol: f64,
) -> Result<(Vec<Vec3>, Vec<Vec3>), MathError> {
    let mut poly_type = COPLANAR;
    let mut types = Vec::with_capacity(polygon.len());
    for v in polygon {
        let t = plane.vertex_location_state(*v, abs_tol);
        poly_type |= t;
        types.push(t);
    }
    let (mut front, mut back) = (vec![], vec![]);
    if poly_type == COPLANAR {
        if coplanar {
            let pn = best_fit_normal(polygon)?;
            if plane.normal.dot(pn) > 0.0 {
                front = polygon.to_vec();
            } else {
                back = polygon.to_vec();
            }
        }
    } else if poly_type == FRONT {
        front = polygon.to_vec();
    } else if poly_type == BACK {
        back = polygon.to_vec();
    } else {
        let n = polygon.len();
        for (i, v) in polygon.iter().enumerate() {
            let ni = (i + 1) % n;
            let (t, nt) = (types[i], types[ni]);
            if t != BACK {
                front.push(*v);
            }
            if t != FRONT {
                back.push(*v);
            }
            if t | nt == BACK | FRONT {
                let nv = polygon[ni];
                let w = (plane.distance - plane.normal.dot(*v)) / plane.normal.dot(nv.sub(*v));
                let ip = v.lerp(nv, w);
                front.push(ip);
                back.push(ip);
            }
        }
        if front.len() < 3 {
            front.clear();
        }
        if back.len() < 3 {
            back.clear();
        }
    }
    Ok((front, back))
}

fn inside_3d_polygon(ip: Vec3, vertices: &[Vec3], normal: Vec3, boundary: bool, abs_tol: f64) -> Option<Vec3> {
    use crate::construct::is_point_in_polygon_2d;
    use crate::ucs::checked_ocs;
    let ocs = checked_ocs(normal).ok()?;
    let poly: Vec<(f64, f64)> = vertices
        .iter()
        .map(|v| {
            let w = ocs.from_wcs(*v);
            (w.x, w.y)
        })
        .collect();
    let q = ocs.from_wcs(ip);
    let state = is_point_in_polygon_2d((q.x, q.y), &poly, abs_tol);
    if state > 0 || (boundary && state == 0) {
        Some(ip)
    } else {
        None
    }
}

pub fn intersection_line_polygon_3d(
    start: Vec3,
    end: Vec3,
    polygon: &[Vec3],
    coplanar: bool,
    boundary: bool,
    abs_tol: f64,
) -> Result<Option<Vec3>, MathError> {
    if polygon.len() < 3 {
        return Err(MathError::Value);
    }
    // Oracle catches ZeroDivisionError and returns None.
    let normal = match safe_normal_vector(polygon) {
        Ok(n) => n,
        Err(_) => return Ok(None),
    };
    let plane = Plane { normal, distance: normal.dot(polygon[0]) };
    match plane.intersect_line(start, end, coplanar, abs_tol) {
        None => Ok(None),
        Some(ip) => Ok(inside_3d_polygon(ip, polygon, normal, boundary, abs_tol)),
    }
}

pub fn intersection_ray_polygon_3d(
    origin: Vec3,
    direction: Vec3,
    polygon: &[Vec3],
    boundary: bool,
    abs_tol: f64,
) -> Result<Option<Vec3>, MathError> {
    if polygon.len() < 3 {
        return Err(MathError::Value);
    }
    let normal = match safe_normal_vector(polygon) {
        Ok(n) => n,
        Err(_) => return Ok(None),
    };
    let plane = Plane { normal, distance: normal.dot(polygon[0]) };
    match plane.intersect_ray(origin, direction) {
        None => Ok(None),
        Some(ip) => Ok(inside_3d_polygon(ip, polygon, normal, boundary, abs_tol)),
    }
}

/// Port of `ezdxf.math.construct3d.BarycentricCoordinates`.
#[derive(Debug, Clone, Copy)]
pub struct Barycentric {
    a: Vec3,
    b: Vec3,
    c: Vec3,
    e1: Vec3,
    e2: Vec3,
    e3: Vec3,
    n: Vec3,
    denom: f64,
}

impl Barycentric {
    pub fn new(a: Vec3, b: Vec3, c: Vec3) -> Result<Barycentric, MathError> {
        let (e1, e2, e3) = (c.sub(b), a.sub(c), b.sub(a));
        let cross = e1.cross(e2);
        // Oracle: degenerate triangle raises ValueError.
        if cross.magnitude() == 0.0 {
            return Err(MathError::Value);
        }
        let n = cross.normalize(1.0);
        let denom = cross.dot(n);
        if denom.abs() < 1e-9 {
            return Err(MathError::Value);
        }
        Ok(Barycentric { a, b, c, e1, e2, e3, n, denom })
    }

    pub fn from_cartesian(&self, p: Vec3) -> Vec3 {
        let b1 = self.e1.cross(p.sub(self.c)).dot(self.n) / self.denom;
        let b2 = self.e2.cross(p.sub(self.a)).dot(self.n) / self.denom;
        let b3 = self.e3.cross(p.sub(self.b)).dot(self.n) / self.denom;
        Vec3::from_xyz(b1, b2, b3)
    }

    pub fn to_cartesian(&self, b: Vec3) -> Vec3 {
        self.a.mul(b.x).add(self.b.mul(b.y)).add(self.c.mul(b.z))
    }
}

/// CPython `round(v, 6)`: format/parse is bit-identical (probed over
/// 200k values plus halfway cases like 2.675 and 1.5e-6).
fn round6(v: f64) -> f64 {
    format!("{:.6}", v).parse().unwrap_or(v)
}

fn round6_bits(p: Vec3) -> [u64; 3] {
    [round6(p.x).to_bits(), round6(p.y).to_bits(), round6(p.z).to_bits()]
}

/// Mirrors `any_vertex_inside_face` (first earcut triangle centroid).
pub fn any_vertex_inside_face(vertices: &[Vec3]) -> Result<Vec3, MathError> {
    let t = crate::earcut::earcut_3d(vertices, &[])?;
    // Oracle `next(it)` raises StopIteration on an empty triangulation;
    // that needs a degenerate-yet-normal-safe face, unreachable through
    // the callers (safe_normal_vector fails first).
    let tri = t.into_iter().next().ok_or(MathError::Value)?;
    let mut s = Vec3::new();
    for p in tri {
        s = s.add(p);
    }
    Ok(s.div(3.0))
}

/// Mirrors `front_faces_intersect_face_normal` (unique-hit count).
pub fn front_faces_intersect_face_normal(
    faces: &[Vec<Vec3>],
    face: &[Vec3],
    abs_tol: f64,
) -> Result<usize, MathError> {
    let face_normal = safe_normal_vector(face)?;
    let origin = any_vertex_inside_face(face)?;
    let detector = Plane::new(face_normal, face_normal.dot(origin))?;
    let mut hits: HashSet<[u64; 3]> = HashSet::new();
    for f in faces {
        if f.len() < 3 {
            continue;
        }
        if !f.iter().any(|v| detector.signed_distance_to(*v) > abs_tol) {
            continue;
        }
        if let Some(ip) = intersection_ray_polygon_3d(origin, face_normal, f, true, abs_tol)? {
            if detector.signed_distance_to(ip) > abs_tol {
                hits.insert(round6_bits(ip));
            }
        }
    }
    Ok(hits.len())
}

/// Mirrors `is_face_normal_pointing_outwards`.
pub fn is_face_normal_pointing_outwards(
    faces: &[Vec<Vec3>],
    face: &[Vec3],
    abs_tol: f64,
) -> Result<bool, MathError> {
    Ok(front_faces_intersect_face_normal(faces, face, abs_tol)? % 2 == 0)
}

#[cfg(test)]
mod face_round_tests {
    use super::round6;

    #[test]
    fn round6_matches_python_probes() {
        for (v, w) in [
            (2.675, 2.675),
            (-2.675, -2.675),
            (0.0000005, 0.0),
            (0.0000015, 0.000002),
            (123.4567895, 123.456789),
            (1000000000000000.5, 1000000000000000.5),
            (1.0, 1.0),
            (-0.0, 0.0),
        ] {
            assert_eq!(round6(v), w, "v={v}");
        }
        assert!(round6(f64::INFINITY).is_infinite());
        assert!(round6(f64::NAN).is_nan());
    }
}
