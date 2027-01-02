//! Port of `ezdxf.math.construct3d`.

use crate::construct::intersection_ray_ray_3d;
use crate::construct2d::{MathError, P2, TOLERANCE};
use crate::ocs::{Ocs, py_isclose};
use crate::vec3::Vec3;
use std::f64::consts::FRAC_PI_2;

pub const PLANE_EPSILON: f64 = 1e-9;
const DEGENERATE_TRIANGLE_TOLERANCE: f64 = 1e-12;
const COLLINEAR_DIRECTION_TOLERANCE: f64 = 1e-12;
const NORMAL_DIRECTION_TOLERANCE: f64 = 1e-9;

fn as_vec3(v: Vec3, _name: &str) -> Result<Vec3, MathError> {
    if v.x.is_finite() && v.y.is_finite() && v.z.is_finite() {
        Ok(v)
    } else {
        Err(MathError::Value)
    }
}

fn as_vec3_list(vertices: &[Vec3], name: &str) -> Result<Vec<Vec3>, MathError> {
    vertices.iter().map(|&v| as_vec3(v, name)).collect()
}

fn as_tolerance(abs_tol: f64) -> Result<f64, MathError> {
    if !abs_tol.is_finite() || abs_tol < 0.0 {
        return Err(MathError::Value);
    }
    Ok(abs_tol)
}

fn as_float(value: f64) -> Result<f64, MathError> {
    if value.is_finite() { Ok(value) } else { Err(MathError::Value) }
}

fn close3(a: Vec3, b: Vec3, abs_tol: f64) -> bool {
    // rel_tol 0.0 like Python isclose(rel_tol=0.0, abs_tol=...)
    let dx = (a.x - b.x).abs();
    let dy = (a.y - b.y).abs();
    let dz = (a.z - b.z).abs();
    dx <= abs_tol && dy <= abs_tol && dz <= abs_tol
}

fn is_null(v: Vec3) -> bool {
    v.is_null()
}

pub fn is_planar_face(face: &[Vec3], abs_tol: f64) -> Result<bool, MathError> {
    let tolerance = as_tolerance(abs_tol)?;
    let vertices = as_vec3_list(face, "vertex")?;
    if vertices.len() < 3 {
        return Ok(false);
    }
    if vertices.len() == 3 {
        return Ok(true);
    }
    let mut first_normal: Option<Vec3> = None;
    for index in 0..(vertices.len() - 2) {
        let a = vertices[index];
        let b = vertices[index + 1];
        let c = vertices[index + 2];
        let n = b.sub(a).cross(c.sub(b));
        if n.magnitude() == 0.0 {
            continue; // colinear edge
        }
        let normal = n.normalize(1.0);
        match first_normal {
            None => first_normal = Some(normal),
            Some(f) => {
                if !close3(f, normal, tolerance) {
                    return Ok(false);
                }
            }
        }
    }
    Ok(first_normal.is_some())
}

fn open_face(vertices: &[Vec3]) -> Vec<Vec3> {
    if vertices.len() > 3 && vertices[0] == vertices[vertices.len() - 1] {
        vertices[..vertices.len() - 1].to_vec()
    } else {
        vertices.to_vec()
    }
}

pub fn subdivide_face(face: &[Vec3], quads: bool) -> Result<Vec<Vec<Vec3>>, MathError> {
    let vertices = open_face(&as_vec3_list(face, "vertex")?);
    let len_face = vertices.len();
    if len_face < 3 {
        return Err(MathError::Value);
    }
    let mut sum = Vec3::from_xyz(0.0, 0.0, 0.0);
    for &v in &vertices {
        sum = sum.add(v);
    }
    let mid_pos = sum.div(len_face as f64);
    let subdiv_location: Vec<Vec3> = (0..len_face)
        .map(|i| vertices[i].lerp(vertices[(i + 1) % len_face], 0.5))
        .collect();
    let mut out = Vec::new();
    for (index, &vertex) in vertices.iter().enumerate() {
        if quads {
            let prev = subdiv_location[(index + len_face - 1) % len_face];
            out.push(vec![vertex, subdiv_location[index], mid_pos, prev]);
        } else {
            let prev = subdiv_location[(index + len_face - 1) % len_face];
            out.push(vec![prev, vertex, mid_pos]);
            out.push(vec![vertex, subdiv_location[index], mid_pos]);
        }
    }
    Ok(out)
}

pub fn subdivide_ngons(faces: &[Vec<Vec3>], max_vertex_count: i64) -> Result<Vec<Vec<Vec3>>, MathError> {
    if max_vertex_count < 3 {
        return Err(MathError::Value);
    }
    let mut out = Vec::new();
    for face in faces {
        let vertices = open_face(&as_vec3_list(face, "vertex")?);
        if (vertices.len() as i64) <= max_vertex_count {
            out.push(vertices);
        } else if is_convex_face(&vertices)? {
            let mut sum = Vec3::from_xyz(0.0, 0.0, 0.0);
            for &v in &vertices { sum = sum.add(v); }
            let mid_pos = sum.div(vertices.len() as f64);
            for index in 0..vertices.len() {
                let prev = vertices[(index + vertices.len() - 1) % vertices.len()];
                out.push(vec![prev, vertices[index], mid_pos]);
            }
        } else {
            // concave: earcut triangulation
            let tris = crate::earcut::earcut_3d(&vertices, &[])?;
            for tri in tris {
                out.push(tri.to_vec());
            }
        }
    }
    Ok(out)
}

fn is_convex_face(vertices: &[Vec3]) -> Result<bool, MathError> {
    let normal = match safe_normal_vector(vertices) {
        Ok(n) => n,
        Err(MathError::ZeroDivision) => return Err(MathError::Value), // "cannot subdivide a degenerate face"
        Err(e) => return Err(e),
    };
    let ocs = Ocs::try_new(normal).map_err(|_| MathError::Value)?;
    let projected: Vec<P2> = vertices.iter().map(|&v| {
        let p = ocs.from_wcs_checked(v).map_err(|_| MathError::Value)?;
        Ok((p.x, p.y))
    }).collect::<Result<_, MathError>>()?;
    crate::construct2d::is_convex_polygon_2d(&projected, false, 1e-6)
}

pub fn normal_vector_3p(a: Vec3, b: Vec3, c: Vec3) -> Result<Vec3, MathError> {
    let a = as_vec3(a, "a")?;
    let b = as_vec3(b, "b")?;
    let c = as_vec3(c, "c")?;
    let n = b.sub(a).cross(c.sub(a));
    let mag = n.magnitude();
    if mag == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    Ok(n.normalize(1.0))
}

pub fn safe_normal_vector(vertices: &[Vec3]) -> Result<Vec3, MathError> {
    let vertices = as_vec3_list(vertices, "vertex")?;
    if vertices.len() < 3 {
        return Err(MathError::Value);
    }
    // fast path
    let (a, b, c) = (vertices[0], vertices[1], vertices[2]);
    let n = b.sub(a).cross(c.sub(a));
    let mag = n.magnitude();
    if mag != 0.0 {
        return Ok(n.normalize(1.0));
    }
    best_fit_normal(&vertices)
}

fn best_fit_normal_vec3(mut vertices: Vec<Vec3>) -> Result<Vec3, MathError> {
    let origin = vertices[0];
    if origin != *vertices.last().unwrap() {
        vertices.push(origin);
    }
    let relative: Vec<(f64, f64, f64)> = vertices.iter().map(|p| (p.x - origin.x, p.y - origin.y, p.z - origin.z)).collect();
    accumulate_best_fit_normal(&relative)
}

fn accumulate_best_fit_normal(relative: &[(f64, f64, f64)]) -> Result<Vec3, MathError> {
    let mut coordinate_scale = 0.0f64;
    for &(rx, ry, rz) in relative {
        coordinate_scale = coordinate_scale.max(rx.abs()).max(ry.abs()).max(rz.abs());
    }
    let mut prev_x = 0.0;
    let mut prev_y = 0.0;
    let mut prev_z = 0.0;
    let mut nx = 0.0;
    let mut ny = 0.0;
    let mut nz = 0.0;
    for &(rx, ry, rz) in relative.iter().skip(1) {
        let (x, y, z) = if coordinate_scale > 0.0 {
            (rx / coordinate_scale, ry / coordinate_scale, rz / coordinate_scale)
        } else {
            (0.0, 0.0, 0.0)
        };
        nx += (prev_z + z) * (prev_y - y);
        ny += (prev_x + x) * (prev_z - z);
        nz += (prev_y + y) * (prev_x - x);
        prev_x = x; prev_y = y; prev_z = z;
    }
    let n = Vec3::from_xyz(nx, ny, nz);
    let mag = n.magnitude();
    if mag == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    Ok(n.normalize(1.0))
}

pub fn best_fit_normal(vertices: &[Vec3]) -> Result<Vec3, MathError> {
    let points = as_vec3_list(vertices, "vertex")?;
    if points.len() < 3 {
        return Err(MathError::Value);
    }
    // Python: for list input uses vec3/list path. We port list path.
    best_fit_normal_vec3(points)
}

pub fn distance_point_line_3d(point: Vec3, start: Vec3, end: Vec3) -> Result<f64, MathError> {
    let point = as_vec3(point, "point")?;
    let start = as_vec3(start, "start")?;
    let end = as_vec3(end, "end")?;
    let line = end.sub(start);
    let length = line.magnitude();
    if length == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    Ok(point.sub(start).cross(line).magnitude() / length)
}

pub fn intersection_line_line_3d(
    line1: &[Vec3],
    line2: &[Vec3],
    virtual_: bool,
    abs_tol: f64,
) -> Result<Option<Vec3>, MathError> {
    let tolerance = as_tolerance(abs_tol)?;
    if line1.len() != 2 || line2.len() != 2 {
        return Err(MathError::Value);
    }
    let p0 = as_vec3(line1[0], "point")?;
    let p1 = as_vec3(line1[1], "point")?;
    let q0 = as_vec3(line2[0], "point")?;
    let q1 = as_vec3(line2[1], "point")?;
    let res = intersection_ray_ray_3d([p0, p1], [q0, q1], tolerance)?;
    if res.len() != 1 {
        return Ok(None);
    }
    let point = res[0];
    if virtual_ {
        return Ok(Some(point));
    }
    // BoundingBox inside check: point must be within bbox of both segments
    let inside = |a: Vec3, b: Vec3, p: Vec3| {
        let (minx, maxx) = if a.x <= b.x { (a.x, b.x) } else { (b.x, a.x) };
        let (miny, maxy) = if a.y <= b.y { (a.y, b.y) } else { (b.y, a.y) };
        let (minz, maxz) = if a.z <= b.z { (a.z, b.z) } else { (b.z, a.z) };
        minx <= p.x && p.x <= maxx && miny <= p.y && p.y <= maxy && minz <= p.z && p.z <= maxz
    };
    if inside(p0, p1, point) && inside(q0, q1, point) {
        Ok(Some(point))
    } else {
        Ok(None)
    }
}

pub fn basic_transformation(move_vec: Vec3, scale: Vec3, z_rotation: f64) -> Result<crate::Matrix44, MathError> {
    let move_vec = as_vec3(move_vec, "move")?;
    let scale = as_vec3(scale, "scale")?;
    let rotation = as_float(z_rotation)?;
    let mut m = crate::Matrix44::scale(scale.x, Some(scale.y), Some(scale.z));
    if rotation != 0.0 {
        m = m.mul(crate::Matrix44::z_rotate(rotation));
    }
    if !is_null(move_vec) {
        m = m.mul(crate::Matrix44::translate(move_vec.x, move_vec.y, move_vec.z));
    }
    Ok(m)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaneLocationState {
    Coplanar = 0,
    Front = 1,
    Back = 2,
    Spanning = 3,
}

impl PlaneLocationState {
    pub fn from_i64(v: i64) -> Option<Self> {
        match v { 0 => Some(Self::Coplanar), 1 => Some(Self::Front), 2 => Some(Self::Back), 3 => Some(Self::Spanning), _ => None }
    }
    pub fn as_i64(self) -> i64 { self as i64 }
}

#[derive(Debug, Clone, Copy)]
pub struct Plane {
    normal: Vec3,
    distance: f64,
}

impl Plane {
    pub fn new(normal: Vec3, distance: f64) -> Result<Plane, MathError> {
        let n = as_vec3(normal, "normal")?;
        if n.magnitude() == 0.0 {
            return Err(MathError::Value);
        }
        let unit_normal = n.normalize(1.0);
        if !(unit_normal.x.is_finite() && unit_normal.y.is_finite() && unit_normal.z.is_finite()) {
            return Err(MathError::Value);
        }
        let distance = as_float(distance)?;
        Ok(Plane { normal: unit_normal, distance })
    }

    pub fn from_3p(a: Vec3, b: Vec3, c: Vec3) -> Result<Plane, MathError> {
        let a = as_vec3(a, "a")?;
        let b = as_vec3(b, "b")?;
        let c = as_vec3(c, "c")?;
        let cross = b.sub(a).cross(c.sub(a));
        if cross.magnitude() == 0.0 {
            return Err(MathError::Value);
        }
        if !(cross.x.is_finite() && cross.y.is_finite() && cross.z.is_finite()) {
            return Err(MathError::Value);
        }
        let n = cross.normalize(1.0);
        Plane::new(n, n.dot(a))
    }

    pub fn from_vector(vector: Vec3) -> Result<Plane, MathError> {
        let v = as_vec3(vector, "vector")?;
        let length = v.magnitude();
        if length == 0.0 {
            return Err(MathError::Value);
        }
        Plane::new(v.normalize(1.0), length)
    }

    pub fn normal(&self) -> Vec3 { self.normal }
    pub fn distance_from_origin(&self) -> f64 { self.distance }
    pub fn vector(&self) -> Vec3 { self.normal.mul(self.distance) }

    /// Python creates the copy by the constructor, which normalizes the normal vector again.
    pub fn copy(&self) -> Result<Plane, MathError> { Plane::new(self.normal, self.distance) }

    pub fn eq_plane(&self, other: &Plane) -> bool {
        self.vector() == other.vector()
    }

    pub fn signed_distance_to(&self, v: Vec3) -> Result<f64, MathError> {
        let vertex = as_vec3(v, "vertex")?;
        Ok(self.normal.dot(vertex) - self.distance)
    }

    pub fn distance_to(&self, v: Vec3) -> Result<f64, MathError> {
        Ok(self.signed_distance_to(v)?.abs())
    }

    pub fn is_coplanar_vertex(&self, v: Vec3, abs_tol: f64) -> Result<bool, MathError> {
        let tolerance = as_tolerance(abs_tol)?;
        Ok(self.distance_to(v)? < tolerance)
    }

    pub fn is_coplanar_plane(&self, p: &Plane, abs_tol: f64) -> Result<bool, MathError> {
        let tolerance = as_tolerance(abs_tol)?;
        let same_direction = close3(self.normal, p.normal, tolerance);
        if same_direction {
            return Ok((self.distance - p.distance).abs() <= tolerance);
        }
        let opposite_direction = close3(self.normal, p.normal.neg(), tolerance);
        if opposite_direction {
            return Ok((self.distance + p.distance).abs() <= tolerance);
        }
        Ok(false)
    }

    pub fn intersect_line(&self, start: Vec3, end: Vec3, coplanar: bool, abs_tol: f64) -> Result<Option<Vec3>, MathError> {
        let start = as_vec3(start, "start")?;
        let end = as_vec3(end, "end")?;
        let tolerance = as_tolerance(abs_tol)?;
        let state0 = self.vertex_location_state(start, tolerance)?;
        let state1 = self.vertex_location_state(end, tolerance)?;
        if state0 == state1 {
            return Ok(None);
        }
        if !coplanar && (state0 == PlaneLocationState::Coplanar || state1 == PlaneLocationState::Coplanar) {
            return Ok(None);
        }
        let n = self.normal;
        let denominator = n.dot(end.sub(start));
        if denominator == 0.0 {
            return Ok(None);
        }
        let weight = (self.distance - n.dot(start)) / denominator;
        Ok(Some(start.lerp(end, weight)))
    }

    pub fn intersect_ray(&self, origin: Vec3, direction: Vec3) -> Result<Option<Vec3>, MathError> {
        let origin = as_vec3(origin, "origin")?;
        let direction = as_vec3(direction, "direction")?;
        let n = self.normal;
        let denominator = n.dot(direction);
        if denominator == 0.0 {
            return Ok(None);
        }
        let weight = (self.distance - n.dot(origin)) / denominator;
        Ok(Some(origin.add(direction.mul(weight))))
    }

    pub fn vertex_location_state(&self, vertex: Vec3, abs_tol: f64) -> Result<PlaneLocationState, MathError> {
        let vertex = as_vec3(vertex, "vertex")?;
        let tolerance = as_tolerance(abs_tol)?;
        let distance = self.normal.dot(vertex) - self.distance;
        if distance < -tolerance {
            Ok(PlaneLocationState::Back)
        } else if distance > tolerance {
            Ok(PlaneLocationState::Front)
        } else {
            Ok(PlaneLocationState::Coplanar)
        }
    }
}

pub fn split_polygon_by_plane(
    polygon: &[Vec3],
    plane: &Plane,
    coplanar: bool,
    abs_tol: f64,
) -> Result<(Vec<Vec3>, Vec<Vec3>), MathError> {
    let tolerance = as_tolerance(abs_tol)?;
    let vertices = as_vec3_list(polygon, "vertex")?;
    if vertices.len() < 3 {
        return Err(MathError::Value);
    }
    let mut polygon_type: i64 = PlaneLocationState::Coplanar.as_i64();
    let mut vertex_types: Vec<PlaneLocationState> = Vec::with_capacity(vertices.len());
    let mut front_vertices: Vec<Vec3> = Vec::new();
    let mut back_vertices: Vec<Vec3> = Vec::new();
    let w = plane.distance_from_origin();
    let normal = plane.normal();

    for &vertex in &vertices {
        let vertex_type = plane.vertex_location_state(vertex, tolerance)?;
        polygon_type |= vertex_type.as_i64();
        vertex_types.push(vertex_type);
    }

    if polygon_type == PlaneLocationState::Coplanar.as_i64() {
        if coplanar {
            let polygon_normal = best_fit_normal(&vertices)?;
            if normal.dot(polygon_normal) > 0.0 {
                front_vertices = vertices.clone();
            } else {
                back_vertices = vertices.clone();
            }
        }
    } else if polygon_type == PlaneLocationState::Front.as_i64() {
        front_vertices = vertices.clone();
    } else if polygon_type == PlaneLocationState::Back.as_i64() {
        back_vertices = vertices.clone();
    } else {
        let len_vertices = vertices.len();
        for index in 0..len_vertices {
            let next_index = (index + 1) % len_vertices;
            let vertex_type = vertex_types[index];
            let next_vertex_type = vertex_types[next_index];
            let vertex = vertices[index];
            let next_vertex = vertices[next_index];
            if vertex_type != PlaneLocationState::Back {
                front_vertices.push(vertex);
            }
            if vertex_type != PlaneLocationState::Front {
                back_vertices.push(vertex);
            }
            if (vertex_type.as_i64() | next_vertex_type.as_i64()) == PlaneLocationState::Spanning.as_i64() {
                let interpolation_weight = (w - normal.dot(vertex)) / normal.dot(next_vertex.sub(vertex));
                let plane_intersection_point = vertex.lerp(next_vertex, interpolation_weight);
                front_vertices.push(plane_intersection_point);
                back_vertices.push(plane_intersection_point);
            }
        }
        if front_vertices.len() < 3 {
            front_vertices.clear();
        }
        if back_vertices.len() < 3 {
            back_vertices.clear();
        }
    }
    Ok((front_vertices, back_vertices))
}

fn polygon_plane(polygon: &[Vec3]) -> Result<Option<(Vec<Vec3>, Vec3, Plane)>, MathError> {
    let vertices = as_vec3_list(polygon, "vertex")?;
    if vertices.len() < 3 {
        return Err(MathError::Value);
    }
    let normal = match safe_normal_vector(&vertices) {
        Ok(n) => n,
        Err(MathError::ZeroDivision) => return Ok(None),
        Err(e) => return Err(e),
    };
    let plane = Plane::new(normal, normal.dot(vertices[0]))?;
    Ok(Some((vertices, normal, plane)))
}

pub fn intersection_line_polygon_3d(
    start: Vec3,
    end: Vec3,
    polygon: &[Vec3],
    coplanar: bool,
    boundary: bool,
    abs_tol: f64,
) -> Result<Option<Vec3>, MathError> {
    let start = as_vec3(start, "start")?;
    let end = as_vec3(end, "end")?;
    let tolerance = as_tolerance(abs_tol)?;
    let prepared = polygon_plane(polygon)?;
    let Some((vertices, normal, plane)) = prepared else { return Ok(None); };
    let ip = plane.intersect_line(start, end, coplanar, tolerance)?;
    let Some(ip) = ip else { return Ok(None); };
    is_intersection_point_inside_3d_polygon(ip, &vertices, normal, boundary, tolerance)
}

pub fn intersection_ray_polygon_3d(
    origin: Vec3,
    direction: Vec3,
    polygon: &[Vec3],
    boundary: bool,
    abs_tol: f64,
) -> Result<Option<Vec3>, MathError> {
    let origin = as_vec3(origin, "origin")?;
    let direction = as_vec3(direction, "direction")?;
    let tolerance = as_tolerance(abs_tol)?;
    let prepared = polygon_plane(polygon)?;
    let Some((vertices, normal, plane)) = prepared else { return Ok(None); };
    let ip = plane.intersect_ray(origin, direction)?;
    let Some(ip) = ip else { return Ok(None); };
    is_intersection_point_inside_3d_polygon(ip, &vertices, normal, boundary, tolerance)
}

fn is_intersection_point_inside_3d_polygon(
    ip: Vec3,
    vertices: &[Vec3],
    normal: Vec3,
    boundary: bool,
    abs_tol: f64,
) -> Result<Option<Vec3>, MathError> {
    let ocs = Ocs::try_new(normal).map_err(|_| MathError::Value)?;
    let mut ocs_vertices: Vec<P2> = Vec::with_capacity(vertices.len());
    for &v in vertices {
        let p = ocs.from_wcs_checked(v).map_err(|_| MathError::Value)?;
        ocs_vertices.push((p.x, p.y));
    }
    let ip_ocs = ocs.from_wcs_checked(ip).map_err(|_| MathError::Value)?;
    let state = crate::construct::is_point_in_polygon_2d((ip_ocs.x, ip_ocs.y), &ocs_vertices, abs_tol)?;
    if state > 0 || (boundary && state == 0) {
        Ok(Some(ip))
    } else {
        Ok(None)
    }
}

pub struct BarycentricCoordinates {
    a: Vec3,
    b: Vec3,
    c: Vec3,
    e1: Vec3,
    e2: Vec3,
    e3: Vec3,
    n: Vec3,
    denom: f64,
}

impl BarycentricCoordinates {
    pub fn new(a: Vec3, b: Vec3, c: Vec3) -> Result<Self, MathError> {
        let a = as_vec3(a, "a")?;
        let b = as_vec3(b, "b")?;
        let c = as_vec3(c, "c")?;
        let e1 = c.sub(b);
        let e2 = a.sub(c);
        let e3 = b.sub(a);
        let e1xe2 = e1.cross(e2);
        let magnitude = e1xe2.magnitude();
        let scale = e1.magnitude() * e2.magnitude();
        if magnitude <= DEGENERATE_TRIANGLE_TOLERANCE * scale {
            return Err(MathError::Value);
        }
        let n = e1xe2.normalize(1.0);
        let denom = e1xe2.dot(n);
        Ok(Self { a, b, c, e1, e2, e3, n, denom })
    }

    pub fn from_cartesian(&self, p: Vec3) -> Result<Vec3, MathError> {
        let p = as_vec3(p, "p")?;
        let n = self.n;
        let denom = self.denom;
        let d1 = p.sub(self.a);
        let d2 = p.sub(self.b);
        let d3 = p.sub(self.c);
        let b1 = self.e1.cross(d3).dot(n) / denom;
        let b2 = self.e2.cross(d1).dot(n) / denom;
        let b3 = self.e3.cross(d2).dot(n) / denom;
        Ok(Vec3::from_xyz(b1, b2, b3))
    }

    pub fn to_cartesian(&self, b: Vec3) -> Result<Vec3, MathError> {
        let b = as_vec3(b, "b")?;
        Ok(self.a.mul(b.x).add(self.b.mul(b.y)).add(self.c.mul(b.z)))
    }
}

pub fn linear_vertex_spacing(start: Vec3, end: Vec3, count: i64) -> Result<Vec<Vec3>, MathError> {
    let start = as_vec3(start, "start")?;
    let end = as_vec3(end, "end")?;
    if count <= 2 {
        return Ok(vec![start, end]);
    }
    let distance = end.sub(start);
    if is_null(distance) {
        return Ok(vec![start; count as usize]);
    }
    let mut out = Vec::with_capacity(count as usize);
    out.push(start);
    for index in 1..(count - 1) {
        out.push(start.lerp(end, index as f64 / (count - 1) as f64));
    }
    out.push(end);
    Ok(out)
}

pub fn has_matrix_3d_stretching(m: &crate::Matrix44) -> Result<bool, MathError> {
    let ux = m.transform_direction(1.0, 0.0, 0.0);
    let uy = m.transform_direction(0.0, 1.0, 0.0);
    let uz = m.transform_direction(0.0, 0.0, 1.0);
    let ux = Vec3::from_xyz(ux[0], ux[1], ux[2]);
    let uy = Vec3::from_xyz(uy[0], uy[1], uy[2]);
    let uz = Vec3::from_xyz(uz[0], uz[1], uz[2]);
    if !(ux.x.is_finite() && ux.y.is_finite() && ux.z.is_finite()
        && uy.x.is_finite() && uy.y.is_finite() && uy.z.is_finite()
        && uz.x.is_finite() && uz.y.is_finite() && uz.z.is_finite()) {
        return Err(MathError::Value);
    }
    let ux_mag_sqr = ux.magnitude_square();
    let uy_mag_sqr = uy.magnitude_square();
    let uz_mag_sqr = uz.magnitude_square();
    let is_different = |a: f64, b: f64| !py_isclose(a, b, 0.0);
    Ok(is_different(ux_mag_sqr, uy_mag_sqr) || is_different(ux_mag_sqr, uz_mag_sqr) || is_different(uy_mag_sqr, uz_mag_sqr))
}

pub fn spherical_envelope(points: &[Vec3]) -> Result<(Vec3, f64), MathError> {
    let vertices = as_vec3_list(points, "points")?;
    if vertices.is_empty() {
        return Err(MathError::Value);
    }
    // Python list path
    let origin = vertices[0];
    let count = vertices.len() as f64;
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut sz = 0.0;
    for p in &vertices {
        sx += p.x - origin.x;
        sy += p.y - origin.y;
        sz += p.z - origin.z;
    }
    let cx = sx / count;
    let cy = sy / count;
    let cz = sz / count;
    let mut max_sq = 0.0;
    for p in &vertices {
        let dx = p.x - origin.x - cx;
        let dy = p.y - origin.y - cy;
        let dz = p.z - origin.z - cz;
        let dist_sq = dx * dx + dy * dy + dz * dz;
        if dist_sq > max_sq { max_sq = dist_sq; }
    }
    Ok((Vec3::from_xyz(origin.x + cx, origin.y + cy, origin.z + cz), max_sq.sqrt()))
}

pub fn inscribe_circle_tangent_length(dir1: Vec3, dir2: Vec3, radius: f64) -> Result<f64, MathError> {
    let d1 = as_vec3(dir1, "dir1")?;
    let d2 = as_vec3(dir2, "dir2")?;
    let r = as_float(radius)?;
    let alpha = angle_between(d1, d2)?;
    let beta = FRAC_PI_2 - (alpha / 2.0);
    if py_isclose(beta.abs(), FRAC_PI_2, 0.0) {
        return Ok(0.0);
    }
    Ok((beta.tan() * r).abs())
}

pub fn angle_between(a: Vec3, b: Vec3) -> Result<f64, MathError> {
    let a = as_vec3(a, "a")?;
    let b = as_vec3(b, "b")?;
    if a.magnitude() == 0.0 || b.magnitude() == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    let cos = a.normalize(1.0).dot(b.normalize(1.0)).clamp(-1.0, 1.0);
    Ok(cos.acos())
}

pub fn bending_angle(dir1: Vec3, dir2: Vec3, normal: Vec3) -> Result<f64, MathError> {
    let d1 = as_vec3(dir1, "dir1")?;
    let d2 = as_vec3(dir2, "dir2")?;
    let n = as_vec3(normal, "normal")?;
    if d1.magnitude() == 0.0 || d2.magnitude() == 0.0 {
        return Err(MathError::Value);
    }
    if n.magnitude() == 0.0 {
        return Err(MathError::Value);
    }
    let angle = angle_between(d1, d2)?;
    let cross = d1.normalize(1.0).cross(d2.normalize(1.0));
    let cross_magnitude = cross.magnitude();
    if cross_magnitude <= COLLINEAR_DIRECTION_TOLERANCE {
        return Ok(angle);
    }
    let cross_unit = cross.div(cross_magnitude);
    let normal_unit = n.normalize(1.0);
    if close3(cross_unit, normal_unit, NORMAL_DIRECTION_TOLERANCE) {
        return Ok(angle);
    }
    if close3(cross_unit, normal_unit.neg(), NORMAL_DIRECTION_TOLERANCE) {
        return Ok(-angle);
    }
    Err(MathError::Value)
}

fn _signed_area_vec3(points: &[Vec3], i0: usize, i1: usize) -> f64 {
    let origin = points[0];
    let get = |v: Vec3, i: usize| match i { 0 => v.x, 1 => v.y, _ => v.z };
    let ox = get(origin, i0);
    let oy = get(origin, i1);
    let mut x1 = 0.0;
    let mut y1 = 0.0;
    let mut area2 = 0.0;
    for index in 1..points.len() {
        let point = points[index];
        let x2 = get(point, i0) - ox;
        let y2 = get(point, i1) - oy;
        area2 += x1 * y2 - y1 * x2;
        x1 = x2;
        y1 = y2;
    }
    area2
}

pub fn is_vertex_order_ccw_3d(vertices: &[Vec3], normal: Vec3) -> Result<bool, MathError> {
    let points = as_vec3_list(vertices, "vertex")?;
    if points.len() < 3 {
        return Err(MathError::Value);
    }
    let normal = as_vec3(normal, "normal")?;
    if normal.magnitude() == 0.0 {
        return Err(MathError::Value);
    }
    let abs_axis = [normal.x.abs(), normal.y.abs(), normal.z.abs()];
    let mut dom = 0usize;
    for i in 1..3 { if abs_axis[i] > abs_axis[dom] { dom = i; } }
    let (i0, i1) = match dom { 0 => (1usize, 2usize), 1 => (2, 0), _ => (0, 1) };
    let signed_area = _signed_area_vec3(&points, i0, i1);
    let ccw = signed_area > 0.0;
    let dom_axis = match dom { 0 => normal.x, 1 => normal.y, _ => normal.z };
    Ok(if ccw { dom_axis > 0.0 } else { dom_axis < 0.0 })
}

pub fn any_vertex_inside_face(vertices: &[Vec3]) -> Result<Vec3, MathError> {
    let vertices = as_vec3_list(vertices, "vertex")?;
    let tris = crate::earcut::earcut_3d(&vertices, &[])?;
    let tri = tris.into_iter().next().ok_or(MathError::Value)?;
    let a = tri[0];
    let b = tri[1];
    let c = tri[2];
    Ok(a.add(b).add(c).div(3.0))
}

pub fn front_faces_intersect_face_normal(
    faces: &[Vec<Vec3>],
    face: &[Vec3],
    abs_tol: f64,
) -> Result<i64, MathError> {
    let tolerance = as_tolerance(abs_tol)?;
    let face_vertices = as_vec3_list(face, "vertex")?;
    let face_normal = safe_normal_vector(&face_vertices)?;
    let origin = any_vertex_inside_face(&face_vertices)?;
    let detector_plane = Plane::new(face_normal, face_normal.dot(origin))?;

    let mut intersection_points: Vec<Vec3> = Vec::new();
    for other_face in faces {
        let other = match as_vec3_list(other_face, "vertex") {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        if other.len() < 3 { continue; }
        let mut in_front = false;
        for &v in &other {
            if detector_plane.signed_distance_to(v)? > tolerance { in_front = true; break; }
        }
        if !in_front { continue; }
        let ip = intersection_ray_polygon_3d(origin, face_normal, &other, true, tolerance)?;
        let Some(ip) = ip else { continue; };
        if detector_plane.signed_distance_to(ip)? > tolerance {
            let mut exists = false;
            for &p in &intersection_points {
                if close3(ip, p, tolerance) { exists = true; break; }
            }
            if !exists { intersection_points.push(ip); }
        }
    }
    Ok(intersection_points.len() as i64)
}

pub fn is_face_normal_pointing_outwards(
    faces: &[Vec<Vec3>],
    face: &[Vec3],
    abs_tol: f64,
) -> Result<bool, MathError> {
    let tolerance = as_tolerance(abs_tol)?;
    Ok(front_faces_intersect_face_normal(faces, face, tolerance)? % 2 == 0)
}


pub type Barycentric = BarycentricCoordinates;

pub fn is_axes_aligned_rectangle_2d(points: &[P2]) -> bool {
    let tol = TOLERANCE;
    if points.len() != 4 && points.len() != 5 {
        return false;
    }
    let mut vertices: Vec<P2> = Vec::with_capacity(points.len());
    for &p in points {
        if !p.0.is_finite() || !p.1.is_finite() {
            return false;
        }
        vertices.push(p);
    }
    let mut count = vertices.len();
    let dx = vertices[0].0 - vertices[vertices.len() - 1].0;
    let dy = vertices[0].1 - vertices[vertices.len() - 1].1;
    if (dx * dx + dy * dy).sqrt() <= tol {
        count -= 1;
    }
    if count != 4 {
        return false;
    }
    let (p0, p1, p2, p3) = (vertices[0], vertices[1], vertices[2], vertices[3]);
    let is_horizontal = |a: P2, b: P2| (a.1 - b.1).abs() <= tol;
    let is_vertical = |a: P2, b: P2| (a.0 - b.0).abs() <= tol;
    let is_rectangle = |p0: P2, p1: P2, p2: P2, p3: P2| {
        if !(is_horizontal(p0, p1)
            && is_vertical(p1, p2)
            && is_horizontal(p2, p3)
            && is_vertical(p3, p0))
        {
            return false;
        }
        let width = (p1.0 - p0.0).abs();
        let height = (p2.1 - p1.1).abs();
        width > tol && height > tol
    };
    is_rectangle(p0, p1, p2, p3) || is_rectangle(p1, p2, p3, p0)
}
