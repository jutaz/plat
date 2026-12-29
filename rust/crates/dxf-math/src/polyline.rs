//! Port of `ezdxf.math.polyline`.

use crate::constructions::GeoError;
use crate::vec2::Vec2;
use crate::vec3::Vec3;
use std::collections::HashMap;

const REL_TOL_DEFAULT: f64 = 1e-9;
const ABS_TOL_DEFAULT: f64 = 1e-12;

fn as_tolerance(v: f64) -> Result<f64, GeoError> {
    if !v.is_finite() || v < 0.0 {
        return Err(GeoError::Value);
    }
    Ok(v)
}

fn as_float(v: f64) -> Result<f64, GeoError> {
    if !v.is_finite() {
        return Err(GeoError::Value);
    }
    Ok(v)
}

fn is_finite_vec3(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn span_of_vertices(verts: &[Vec3]) -> f64 {
    if verts.is_empty() { return 0.0; }
    let first = verts[0];
    let mut xmin = first.x; let mut xmax = first.x;
    let mut ymin = first.y; let mut ymax = first.y;
    let mut zmin = first.z; let mut zmax = first.z;
    for vertex in &verts[1..] {
        if vertex.x < xmin { xmin = vertex.x; } else if vertex.x > xmax { xmax = vertex.x; }
        if vertex.y < ymin { ymin = vertex.y; } else if vertex.y > ymax { ymax = vertex.y; }
        if vertex.z < zmin { zmin = vertex.z; } else if vertex.z > zmax { zmax = vertex.z; }
    }
    (xmax - xmin).hypot(ymax - ymin).hypot(zmax - zmin)
}

fn points_close(first: Vec3, second: Vec3, rel_tol: f64, abs_tol: f64, scale: f64) -> bool {
    first.distance(second) <= abs_tol + rel_tol * scale
}

fn distances(verts: &[Vec3]) -> Vec<f64> {
    let mut current_station = 0.0f64;
    let mut compensation = 0.0f64;
    let mut out = Vec::new();
    let mut prev: Option<Vec3> = None;
    for vertex in verts {
        if prev.is_none() {
            out.push(0.0);
        } else {
            let p = prev.unwrap();
            let segment_length = vertex.sub(p).magnitude();
            let y = segment_length - compensation;
            let t = current_station + y;
            compensation = (t - current_station) - y;
            current_station = t;
            out.push(current_station);
        }
        prev = Some(*vertex);
    }
    out
}

fn isclose(a: f64, b: f64, rel_tol: f64, abs_tol: f64) -> bool {
    (a - b).abs() <= abs_tol + rel_tol * a.abs().max(b.abs())
}

#[derive(Debug, Clone)]
pub struct Polyline {
    vertices: Vec<Vec3>,
    distances: Vec<f64>,
    rel_tol: f64,
    abs_tol: f64,
    span: f64,
}

impl Polyline {
    pub fn new(vertices: Vec<Vec3>, close: bool, rel_tol: f64) -> Result<Polyline, GeoError> {
        Self::new_full(vertices, close, rel_tol, ABS_TOL_DEFAULT)
    }

    pub fn new_full(vertices: Vec<Vec3>, close: bool, rel_tol: f64, abs_tol: f64) -> Result<Polyline, GeoError> {
        let rel_tol = as_tolerance(rel_tol)?;
        let abs_tol = as_tolerance(abs_tol)?;
        for v in &vertices {
            if !is_finite_vec3(*v) { return Err(GeoError::Value); }
        }
        let mut v3list = vertices;
        let span = span_of_vertices(&v3list);
        if close && v3list.len() > 2 {
            let first = v3list[0];
            let last = *v3list.last().unwrap();
            if !points_close(first, last, rel_tol, abs_tol, span) {
                v3list.push(first);
            }
        }
        let dists = distances(&v3list);
        if !dists.is_empty() && !dists[dists.len() - 1].is_finite() {
            return Err(GeoError::Value);
        }
        Ok(Polyline { vertices: v3list, distances: dists, rel_tol, abs_tol, span })
    }

    pub fn len(&self) -> usize { self.vertices.len() }
    pub fn all_vertices(&self) -> Vec<Vec3> { self.vertices.clone() }
    pub fn length(&self) -> f64 { self.distances.last().copied().unwrap_or(0.0) }
    pub fn rel_tol(&self) -> f64 { self.rel_tol }
    pub fn abs_tol(&self) -> f64 { self.abs_tol }
    pub fn span(&self) -> f64 { self.span }

    pub fn is_closed(&self) -> bool {
        if self.vertices.len() > 2 {
            points_close(self.vertices[0], *self.vertices.last().unwrap(), self.rel_tol, self.abs_tol, self.span)
        } else {
            false
        }
    }

    pub fn data(&self, index: i64) -> Result<(f64, f64, Vec3), GeoError> {
        if self.vertices.is_empty() {
            return Err(GeoError::Value);
        }
        let n = self.vertices.len() as i64;
        let mut idx = index;
        if idx < 0 { idx += n; }
        if idx < 0 || idx >= n {
            return Err(GeoError::Index);
        }
        let i = idx as usize;
        if i == 0 {
            return Ok((0.0, 0.0, self.vertices[0]));
        }
        let prev_distance = self.distances[i - 1];
        let current_distance = self.distances[i];
        let vertex = self.vertices[i];
        Ok((current_distance, current_distance - prev_distance, vertex))
    }

    fn index_at(&self, distance: f64) -> usize {
        let mut lo = 0usize;
        let mut hi = self.distances.len();
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.distances[mid] < distance {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    pub fn index_at_public(&self, distance: f64) -> Result<usize, GeoError> {
        let distance = as_float(distance)?;
        if distance <= 0.0 {
            return Ok(0);
        }
        if distance >= self.length() {
            return Ok(self.len().saturating_sub(1));
        }
        Ok(self.index_at(distance))
    }

    fn vertex_at_inner(&self, distance: f64) -> Result<Vec3, GeoError> {
        let vertices = &self.vertices;
        let distances = &self.distances;
        let index1 = self.index_at(distance);
        if index1 <= 0 {
            return Ok(*vertices.get(0).ok_or(GeoError::Index)?);
        }
        if index1 >= vertices.len() {
            return Ok(*vertices.last().ok_or(GeoError::Index)?);
        }
        let index0 = index1 - 1;
        let distance1 = distances[index1];
        let distance0 = distances[index0];
        if distance0 == distance1 {
            return Ok(vertices[index1]);
        }
        let factor = (distance - distance0) / (distance1 - distance0);
        if factor <= 0.0 {
            return Ok(vertices[index0]);
        }
        if factor >= 1.0 {
            return Ok(vertices[index1]);
        }
        Ok(vertices[index0].lerp(vertices[index1], factor))
    }

    pub fn vertex_at(&self, distance: f64) -> Result<Vec3, GeoError> {
        let distance = as_float(distance)?;
        if distance < 0.0 || distance > self.length() {
            return Err(GeoError::Value);
        }
        if self.vertices.len() < 2 {
            return Err(GeoError::Value);
        }
        self.vertex_at_inner(distance)
    }

    pub fn divide(&self, count: i64) -> Result<Vec<Vec3>, GeoError> {
        if count < 2 {
            return Err(GeoError::Value);
        }
        if self.vertices.len() < 2 {
            return Err(GeoError::Value);
        }
        let length = self.length();
        let step = length / (count - 1) as f64;
        let mut out = Vec::new();
        for index in 0..(count - 1) {
            out.push(self.vertex_at_inner(step * index as f64)?);
        }
        out.push(*self.vertices.last().unwrap());
        Ok(out)
    }

    pub fn divide_by_length(&self, length: f64, force_last: bool) -> Result<Vec<Vec3>, GeoError> {
        let length = as_float(length)?;
        if length <= 0.0 {
            return Err(GeoError::Value);
        }
        if self.vertices.len() < 2 {
            return Err(GeoError::Value);
        }
        let total_length = self.length();
        let mut out = Vec::new();
        let mut last_station = 0.0f64;
        out.push(self.vertices[0]);
        let mut index = 1i64;
        loop {
            let distance = index as f64 * length;
            if isclose(distance, total_length, self.rel_tol, self.abs_tol) {
                out.push(*self.vertices.last().unwrap());
                return Ok(out);
            }
            if !(distance < total_length) {
                break;
            }
            last_station = distance;
            out.push(self.vertex_at_inner(distance)?);
            index += 1;
        }
        if force_last && !isclose(total_length - last_station, 0.0, self.rel_tol, self.abs_tol) {
            out.push(*self.vertices.last().unwrap());
        }
        Ok(out)
    }
}

#[derive(Debug, Clone)]
pub struct ApproxParamT {
    poly: Polyline,
    max_t: f64,
    step: f64,
}

impl ApproxParamT {
    pub fn max_t_val(&self) -> f64 { self.max_t }
    pub fn step_val(&self) -> f64 { self.step }
    pub fn poly_len(&self) -> f64 { self.poly.length() }
    pub fn poly_count(&self) -> usize { self.poly.len() }
    pub fn poly_abs_tol(&self) -> f64 { self.poly.abs_tol() }

    pub fn new(points: Vec<Vec3>, max_t: f64, segments: i64) -> Result<ApproxParamT, GeoError> {
        let max_t = as_float(max_t)?;
        if max_t <= 0.0 { return Err(GeoError::Value); }
        if segments < 1 { return Err(GeoError::Value); }
        Ok(ApproxParamT {
            poly: Polyline::new(points, false, REL_TOL_DEFAULT)?,
            max_t,
            step: max_t / segments as f64,
        })
    }

    pub fn param_t(&self, distance: f64) -> Result<f64, GeoError> {
        let distance = as_float(distance)?;
        let poly = &self.poly;
        if distance <= 0.0 { return Ok(0.0); }
        if distance >= poly.length() { return Ok(self.max_t); }
        let i = poly.index_at_public(distance)? as i64;
        let (station, d0, _) = poly.data(i)?;
        let mut t = self.step * i as f64;
        if d0 > poly.abs_tol() {
            t -= self.step * (station - distance) / d0;
        }
        Ok(t.min(self.max_t))
    }

    pub fn distance(&self, t: f64) -> Result<f64, GeoError> {
        let t = as_float(t)?;
        let poly = &self.poly;
        if t <= 0.0 { return Ok(0.0); }
        if t >= self.max_t { return Ok(poly.length()); }
        let step = self.step;
        let mut index = (t / step) as i64 + 1;
        if index > poly.len() as i64 - 1 {
            index = poly.len() as i64 - 1;
        }
        let (station, d0, _) = poly.data(index)?;
        let result = station - d0 * (step * index as f64 - t) / step;
        Ok(result.min(poly.length()).max(0.0))
    }
}

// ---------- intersections ----------

fn as_tol(v: f64) -> Result<f64, GeoError> {
    if !v.is_finite() || v < 0.0 {
        return Err(GeoError::Value);
    }
    Ok(v)
}

#[derive(Clone, Copy, Debug)]
struct BBox3D {
    minx: f64,
    miny: f64,
    minz: f64,
    maxx: f64,
    maxy: f64,
    maxz: f64,
}

fn merge_bbox(a: BBox3D, b: BBox3D) -> BBox3D {
    BBox3D {
        minx: a.minx.min(b.minx),
        miny: a.miny.min(b.miny),
        minz: a.minz.min(b.minz),
        maxx: a.maxx.max(b.maxx),
        maxy: a.maxy.max(b.maxy),
        maxz: a.maxz.max(b.maxz),
    }
}

fn hypot3(x: f64, y: f64, z: f64) -> f64 {
    crate::constructions::py_hypot(&[x, y, z])
}

fn bbox_diagonal(b: BBox3D) -> f64 {
    hypot3(b.maxx - b.minx, b.maxy - b.miny, b.maxz - b.minz)
}

fn bboxes_overlap(a: BBox3D, b: BBox3D, tolerance: f64) -> bool {
    !(a.maxx + tolerance < b.minx
        || b.maxx + tolerance < a.minx
        || a.maxy + tolerance < b.miny
        || b.maxy + tolerance < a.miny
        || a.maxz + tolerance < b.minz
        || b.maxz + tolerance < a.minz)
}

fn fkey(v: f64) -> u64 {
    if v == 0.0 {
        0.0f64.to_bits()
    } else {
        v.to_bits()
    }
}

fn cell_coord(v: f64, cell_size: f64) -> Result<f64, GeoError> {
    let q = (v / cell_size).floor();
    if q.is_nan() {
        return Err(GeoError::Value);
    }
    if q.is_infinite() {
        return Err(GeoError::Overflow);
    }
    if q == 0.0 {
        Ok(0.0)
    } else {
        Ok(q)
    }
}

#[derive(Clone, Copy, Debug)]
struct Cell2(f64, f64);
impl PartialEq for Cell2 {
    fn eq(&self, other: &Self) -> bool {
        fkey(self.0) == fkey(other.0) && fkey(self.1) == fkey(other.1)
    }
}
impl Eq for Cell2 {}
impl std::hash::Hash for Cell2 {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        fkey(self.0).hash(state);
        fkey(self.1).hash(state);
    }
}

#[derive(Clone, Copy, Debug)]
struct Cell3(f64, f64, f64);
impl PartialEq for Cell3 {
    fn eq(&self, other: &Self) -> bool {
        fkey(self.0) == fkey(other.0) && fkey(self.1) == fkey(other.1) && fkey(self.2) == fkey(other.2)
    }
}
impl Eq for Cell3 {}
impl std::hash::Hash for Cell3 {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        fkey(self.0).hash(state);
        fkey(self.1).hash(state);
        fkey(self.2).hash(state);
    }
}

fn neighbor_ok(q: f64, d: f64) -> bool {
    let n = q + d;
    n - q == d
}

trait PPoint: Copy + PartialEq {
    type Cell: std::hash::Hash + Eq + Copy;
    fn is_finite_pt(self) -> bool;
    fn sub_pt(self, other: Self) -> Self;
    fn add_pt(self, other: Self) -> Self;
    fn mul_pt(self, f: f64) -> Self;
    fn dot_pt(self, other: Self) -> f64;
    fn magnitude_pt(self) -> f64;
    fn distance_pt(self, other: Self) -> f64;
    fn point_box(self) -> BBox3D;
    fn cell(self, cell_size: f64) -> Result<Self::Cell, GeoError>;
    fn neighbors(cell: Self::Cell) -> Vec<Self::Cell>;
}

impl PPoint for (f64, f64) {
    type Cell = Cell2;
    fn is_finite_pt(self) -> bool {
        self.0.is_finite() && self.1.is_finite()
    }
    fn sub_pt(self, other: Self) -> Self {
        (self.0 - other.0, self.1 - other.1)
    }
    fn add_pt(self, other: Self) -> Self {
        (self.0 + other.0, self.1 + other.1)
    }
    fn mul_pt(self, f: f64) -> Self {
        (self.0 * f, self.1 * f)
    }
    fn dot_pt(self, other: Self) -> f64 {
        self.0 * other.0 + self.1 * other.1
    }
    fn magnitude_pt(self) -> f64 {
        Vec2::from_xy(self.0, self.1).magnitude()
    }
    fn distance_pt(self, other: Self) -> f64 {
        Vec2::from_xy(self.0 - other.0, self.1 - other.1).magnitude()
    }
    fn point_box(self) -> BBox3D {
        BBox3D {
            minx: self.0,
            miny: self.1,
            minz: 0.0,
            maxx: self.0,
            maxy: self.1,
            maxz: 0.0,
        }
    }
    fn cell(self, cell_size: f64) -> Result<Self::Cell, GeoError> {
        Ok(Cell2(cell_coord(self.0, cell_size)?, cell_coord(self.1, cell_size)?))
    }
    fn neighbors(cell: Self::Cell) -> Vec<Self::Cell> {
        let mut v = Vec::with_capacity(9);
        for dx in -1..=1 {
            let dx = dx as f64;
            if !neighbor_ok(cell.0, dx) {
                continue;
            }
            for dy in -1..=1 {
                let dy = dy as f64;
                if !neighbor_ok(cell.1, dy) {
                    continue;
                }
                v.push(Cell2(cell.0 + dx, cell.1 + dy));
            }
        }
        v
    }
}

impl PPoint for Vec3 {
    type Cell = Cell3;
    fn is_finite_pt(self) -> bool {
        is_finite_vec3(self)
    }
    fn sub_pt(self, other: Self) -> Self {
        self.sub(other)
    }
    fn add_pt(self, other: Self) -> Self {
        self.add(other)
    }
    fn mul_pt(self, f: f64) -> Self {
        self.mul(f)
    }
    fn dot_pt(self, other: Self) -> f64 {
        self.dot(other)
    }
    fn magnitude_pt(self) -> f64 {
        self.magnitude()
    }
    fn distance_pt(self, other: Self) -> f64 {
        self.distance(other)
    }
    fn point_box(self) -> BBox3D {
        BBox3D {
            minx: self.x,
            miny: self.y,
            minz: self.z,
            maxx: self.x,
            maxy: self.y,
            maxz: self.z,
        }
    }
    fn cell(self, cell_size: f64) -> Result<Self::Cell, GeoError> {
        Ok(Cell3(
            cell_coord(self.x, cell_size)?,
            cell_coord(self.y, cell_size)?,
            cell_coord(self.z, cell_size)?,
        ))
    }
    fn neighbors(cell: Self::Cell) -> Vec<Self::Cell> {
        let mut v = Vec::with_capacity(27);
        for dx in -1..=1 {
            let dx = dx as f64;
            if !neighbor_ok(cell.0, dx) {
                continue;
            }
            for dy in -1..=1 {
                let dy = dy as f64;
                if !neighbor_ok(cell.1, dy) {
                    continue;
                }
                for dz in -1..=1 {
                    let dz = dz as f64;
                    if !neighbor_ok(cell.2, dz) {
                        continue;
                    }
                    v.push(Cell3(cell.0 + dx, cell.1 + dy, cell.2 + dz));
                }
            }
        }
        v
    }
}

fn point_segment_distance<P: PPoint>(point: P, start: P, end: P) -> f64 {
    let seg = end.sub_pt(start);
    let length_sq = seg.dot_pt(seg);
    let offset = point.sub_pt(start);
    if length_sq == 0.0 {
        return offset.magnitude_pt();
    }
    let factor = offset.dot_pt(seg) / length_sq;
    if factor <= 0.0 {
        return offset.magnitude_pt();
    }
    if factor >= 1.0 {
        return point.distance_pt(end);
    }
    offset.sub_pt(seg.mul_pt(factor)).magnitude_pt()
}

fn point_within_segment<P: PPoint>(point: P, start: P, end: P, tolerance: f64) -> bool {
    point_segment_distance(point, start, end) <= tolerance
}

fn max_segment_length<P: PPoint>(points: &[P]) -> f64 {
    if points.len() < 2 {
        return 0.0;
    }
    let mut prev = points[0];
    let mut max_len = 0.0f64;
    for &point in &points[1..] {
        let len = point.sub_pt(prev).magnitude_pt();
        if len > max_len {
            max_len = len;
        }
        prev = point;
    }
    max_len
}

struct PolylineIntersection<P: PPoint> {
    p1: Vec<P>,
    p2: Vec<P>,
    rel_tol: f64,
    abs_tol: f64,
    intersections: Vec<P>,
    bbox_cache1: HashMap<(i64, i64), BBox3D>,
    bbox_cache2: HashMap<(i64, i64), BBox3D>,
    grid_cell_size: f64,
    grid: HashMap<P::Cell, Vec<P>>,
}

impl<P: PPoint> PolylineIntersection<P> {
    fn new(p1: Vec<P>, p2: Vec<P>, rel_tol: f64, abs_tol: f64) -> Self {
        Self {
            p1,
            p2,
            rel_tol,
            abs_tol,
            intersections: Vec::new(),
            bbox_cache1: HashMap::new(),
            bbox_cache2: HashMap::new(),
            grid_cell_size: 0.0,
            grid: HashMap::new(),
        }
    }


    fn bbox_range(&mut self, which: i32, start: i64, end: i64) -> BBox3D {
        let key = (start, end);
        if which == 1 {
            if let Some(&b) = self.bbox_cache1.get(&key) {
                return b;
            }
        } else if let Some(&b) = self.bbox_cache2.get(&key) {
            return b;
        }
        let b = if end - start == 1 {
            let (pa, pb) = if which == 1 {
                (self.p1[start as usize], self.p1[end as usize])
            } else {
                (self.p2[start as usize], self.p2[end as usize])
            };
            merge_bbox(pa.point_box(), pb.point_box())
        } else {
            let mid = (start + end) / 2;
            let b1 = self.bbox_range(which, start, mid);
            let b2 = self.bbox_range(which, mid, end);
            merge_bbox(b1, b2)
        };
        if which == 1 {
            self.bbox_cache1.insert(key, b);
        } else {
            self.bbox_cache2.insert(key, b);
        }
        b
    }

    fn overlap(&mut self, s1: i64, e1: i64, s2: i64, e2: i64) -> bool {
        if e1 <= s1 || e2 <= s2 {
            return false;
        }
        let box1 = self.bbox_range(1, s1, e1);
        let box2 = self.bbox_range(2, s2, e2);
        let tolerance = self.abs_tol + self.rel_tol * bbox_diagonal(box1).max(bbox_diagonal(box2));
        bboxes_overlap(box1, box2, tolerance)
    }

    fn pair_tolerance(&self, line1: (P, P), line2: (P, P)) -> f64 {
        let length1 = line1.1.sub_pt(line1.0).magnitude_pt();
        let length2 = line2.1.sub_pt(line2.0).magnitude_pt();
        self.abs_tol + self.rel_tol * length1.max(length2)
    }

    fn add_intersection(&mut self, point: P, tolerance: f64) -> Result<(), GeoError> {
        let cell_size = self.grid_cell_size;
        if cell_size <= 0.0 {
            if self.intersections.iter().any(|&other| point == other) {
                return Ok(());
            }
            self.intersections.push(point);
            return Ok(());
        }
        let cell = point.cell(cell_size)?;
        for neighbor in P::neighbors(cell) {
            if let Some(list) = self.grid.get(&neighbor) {
                for &other in list {
                    if point.distance_pt(other) <= tolerance {
                        return Ok(());
                    }
                }
            }
        }
        self.intersections.push(point);
        self.grid.entry(cell).or_insert_with(Vec::new).push(point);
        Ok(())
    }
}
fn line_intersection_2d(
    ctx: &mut PolylineIntersection<(f64, f64)>,
    s1: i64,
    e1: i64,
    s2: i64,
    e2: i64,
) -> Result<(), GeoError> {
    let line1 = (ctx.p1[s1 as usize], ctx.p1[e1 as usize]);
    let line2 = (ctx.p2[s2 as usize], ctx.p2[e2 as usize]);
    if line1.0 == line1.1 || line2.0 == line2.1 {
        return Ok(());
    }
    let origin = line1.0;
    let local1 = (line1.0.sub_pt(origin), line1.1.sub_pt(origin));
    let local2 = (line2.0.sub_pt(origin), line2.1.sub_pt(origin));
    let p = crate::construct::intersection_line_line_2d(
        [local1.0, local1.1],
        [local2.0, local2.1],
        true,
        ctx.abs_tol,
    );
    let Some(p) = p else {
        return Ok(());
    };
    let tolerance = ctx.pair_tolerance(line1, line2);
    if !point_within_segment(p, local1.0, local1.1, tolerance) {
        return Ok(());
    }
    if !point_within_segment(p, local2.0, local2.1, tolerance) {
        return Ok(());
    }
    ctx.add_intersection(p.add_pt(origin), tolerance)
}

fn line_intersection_3d(
    ctx: &mut PolylineIntersection<Vec3>,
    s1: i64,
    e1: i64,
    s2: i64,
    e2: i64,
) -> Result<(), GeoError> {
    let line1 = (ctx.p1[s1 as usize], ctx.p1[e1 as usize]);
    let line2 = (ctx.p2[s2 as usize], ctx.p2[e2 as usize]);
    if line1.0 == line1.1 || line2.0 == line2.1 {
        return Ok(());
    }
    let origin = line1.0;
    let local1 = (line1.0.sub_pt(origin), line1.1.sub_pt(origin));
    let local2 = (line2.0.sub_pt(origin), line2.1.sub_pt(origin));
    let p = crate::construct3d::intersection_line_line_3d(
        &[local1.0, local1.1],
        &[local2.0, local2.1],
        true,
        ctx.abs_tol,
    )
    .map_err(GeoError::from)?;
    let Some(p) = p else {
        return Ok(());
    };
    let tolerance = ctx.pair_tolerance(line1, line2);
    if !point_within_segment(p, local1.0, local1.1, tolerance) {
        return Ok(());
    }
    if !point_within_segment(p, local2.0, local2.1, tolerance) {
        return Ok(());
    }
    ctx.add_intersection(p.add_pt(origin), tolerance)
}

fn intersect_generic<P: PPoint>(
    ctx: &mut PolylineIntersection<P>,
    s1: i64,
    e1: i64,
    s2: i64,
    e2: i64,
    line_intersection: &impl Fn(&mut PolylineIntersection<P>, i64, i64, i64, i64) -> Result<(), GeoError>,
) -> Result<(), GeoError> {
    if e1 <= s1 || e2 <= s2 {
        return Ok(());
    }
    if e1 - s1 == 1 && e2 - s2 == 1 {
        return line_intersection(ctx, s1, e1, s2, e2);
    }
    let mid1 = (s1 + e1) / 2;
    let mid2 = (s2 + e2) / 2;
    if e1 - s1 == 1 {
        if ctx.overlap(s1, e1, s2, mid2) {
            intersect_generic(ctx, s1, e1, s2, mid2, line_intersection)?;
        }
        if ctx.overlap(s1, e1, mid2, e2) {
            intersect_generic(ctx, s1, e1, mid2, e2, line_intersection)?;
        }
    } else if e2 - s2 == 1 {
        if ctx.overlap(s1, mid1, s2, e2) {
            intersect_generic(ctx, s1, mid1, s2, e2, line_intersection)?;
        }
        if ctx.overlap(mid1, e1, s2, e2) {
            intersect_generic(ctx, mid1, e1, s2, e2, line_intersection)?;
        }
    } else {
        if ctx.overlap(s1, mid1, s2, mid2) {
            intersect_generic(ctx, s1, mid1, s2, mid2, line_intersection)?;
        }
        if ctx.overlap(s1, mid1, mid2, e2) {
            intersect_generic(ctx, s1, mid1, mid2, e2, line_intersection)?;
        }
        if ctx.overlap(mid1, e1, s2, mid2) {
            intersect_generic(ctx, mid1, e1, s2, mid2, line_intersection)?;
        }
        if ctx.overlap(mid1, e1, mid2, e2) {
            intersect_generic(ctx, mid1, e1, mid2, e2, line_intersection)?;
        }
    }
    Ok(())
}

fn validate_polyline<P: PPoint>(points: &[P]) -> Result<(), GeoError> {
    for &p in points {
        if !p.is_finite_pt() {
            return Err(GeoError::Value);
        }
    }
    Ok(())
}

pub fn intersect_polylines_2d(
    p1: &[(f64, f64)],
    p2: &[(f64, f64)],
    rel_tol: f64,
    abs_tol: f64,
) -> Result<Vec<(f64, f64)>, GeoError> {
    let rel_tol = as_tol(rel_tol)?;
    let abs_tol = as_tol(abs_tol)?;
    validate_polyline(p1)?;
    validate_polyline(p2)?;
    let mut ctx = PolylineIntersection::new(p1.to_vec(), p2.to_vec(), rel_tol, abs_tol);
    let l1 = ctx.p1.len() as i64;
    let l2 = ctx.p2.len() as i64;
    if l1 < 2 || l2 < 2 {
        return Ok(Vec::new());
    }
    let max_length = max_segment_length(&ctx.p1).max(max_segment_length(&ctx.p2));
    ctx.grid_cell_size = ctx.abs_tol + ctx.rel_tol * max_length;
    intersect_generic(&mut ctx, 0, l1 - 1, 0, l2 - 1, &line_intersection_2d)?;
    Ok(ctx.intersections)
}

pub fn intersect_polylines_3d(
    p1: &[Vec3],
    p2: &[Vec3],
    rel_tol: f64,
    abs_tol: f64,
) -> Result<Vec<Vec3>, GeoError> {
    let rel_tol = as_tol(rel_tol)?;
    let abs_tol = as_tol(abs_tol)?;
    validate_polyline(p1)?;
    validate_polyline(p2)?;
    let mut ctx = PolylineIntersection::new(p1.to_vec(), p2.to_vec(), rel_tol, abs_tol);
    let l1 = ctx.p1.len() as i64;
    let l2 = ctx.p2.len() as i64;
    if l1 < 2 || l2 < 2 {
        return Ok(Vec::new());
    }
    let max_length = max_segment_length(&ctx.p1).max(max_segment_length(&ctx.p2));
    ctx.grid_cell_size = ctx.abs_tol + ctx.rel_tol * max_length;
    intersect_generic(&mut ctx, 0, l1 - 1, 0, l2 - 1, &line_intersection_3d)?;
    Ok(ctx.intersections)
}
