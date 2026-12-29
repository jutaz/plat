//! Port of `ezdxf.math.polyline`.

use crate::constructions::GeoError;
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

const REL_TOL_INTER: f64 = REL_TOL_DEFAULT;

fn bbox_2d(points: &[(f64,f64)]) -> (f64,f64,f64,f64) {
    let mut x0 = f64::INFINITY; let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY; let mut y1 = f64::NEG_INFINITY;
    for &(x,y) in points {
        x0 = x0.min(x); y0 = y0.min(y);
        x1 = x1.max(x); y1 = y1.max(y);
    }
    (x0,y0,x1,y1)
}

fn bboxes_overlap_2d(a:(f64,f64,f64,f64), b:(f64,f64,f64,f64), tol:f64) -> bool {
    !(a.2 + tol < b.0 || b.2 + tol < a.0 || a.3 + tol < b.1 || b.3 + tol < a.1)
}

fn bbox_3d(points: &[Vec3]) -> ([f64;3],[f64;3]) {
    let mut lo = [f64::INFINITY;3];
    let mut hi = [f64::NEG_INFINITY;3];
    for p in points {
        let c=[p.x,p.y,p.z];
        for i in 0..3 { lo[i]=lo[i].min(c[i]); hi[i]=hi[i].max(c[i]); }
    }
    (lo,hi)
}

fn bboxes_overlap_3d(a:([f64;3],[f64;3]), b:([f64;3],[f64;3]), tol:f64) -> bool {
    for i in 0..3 {
        if a.1[i] + tol < b.0[i] || b.1[i] + tol < a.0[i] {
            return false;
        }
    }
    true
}

fn max_segment_length_2d(p: &[(f64,f64)]) -> f64 {
    if p.len()<2 { return 0.0; }
    let mut prev = p[0];
    let mut mx = 0.0f64;
    for pt in &p[1..] {
        let dx = pt.0-prev.0; let dy=pt.1-prev.1;
        let l = dx.hypot(dy);
        if l > mx { mx = l; }
        prev = *pt;
    }
    mx
}
fn max_segment_length_3d(p: &[Vec3]) -> f64 {
    if p.len()<2 { return 0.0; }
    let mut prev = p[0];
    let mut mx = 0.0f64;
    for pt in &p[1..] {
        let l = pt.sub(prev).magnitude();
        if l > mx { mx = l; }
        prev = *pt;
    }
    mx
}

fn cell_coords_2d(point: (f64,f64), cell_size: f64) -> (i64,i64) {
    ((point.0 / cell_size).floor() as i64, (point.1 / cell_size).floor() as i64)
}
fn cell_coords_3d(point: Vec3, cell_size: f64) -> (i64,i64,i64) {
    ((point.x / cell_size).floor() as i64, (point.y / cell_size).floor() as i64, (point.z / cell_size).floor() as i64)
}

fn neighbor_cells_2d(cell: (i64,i64)) -> Vec<(i64,i64)> {
    let mut v=Vec::new();
    for dx in -1..=1 { for dy in -1..=1 { v.push((cell.0+dx, cell.1+dy)); } }
    v
}
fn neighbor_cells_3d(cell: (i64,i64,i64)) -> Vec<(i64,i64,i64)> {
    let mut v=Vec::new();
    for dx in -1..=1 { for dy in -1..=1 { for dz in -1..=1 { v.push((cell.0+dx, cell.1+dy, cell.2+dz)); } } }
    v
}

pub fn intersect_polylines_2d(p1: &[(f64,f64)], p2: &[(f64,f64)], abs_tol: f64) -> Vec<(f64,f64)> {
    if p1.len() < 2 || p2.len() < 2 { return vec![]; }
    let rel_tol = REL_TOL_INTER;
    let max_length = max_segment_length_2d(p1).max(max_segment_length_2d(p2));
    let grid_cell_size = abs_tol + rel_tol * max_length;

    // divide and conquer with bbox cache keyed by (which,start,end) storing merged bbox of point range
    // We'll implement recursively with closure capturing caches.
    let mut bbox_cache: HashMap<(i32,i64,i64), (f64,f64,f64,f64)> = HashMap::new();
    fn bbox_range_2d(
        cache: &mut HashMap<(i32,i64,i64),(f64,f64,f64,f64)>,
        pts: &[(f64,f64)],
        which: i32, start: i64, end: i64,
    ) -> (f64,f64,f64,f64) {
        let key = (which, start, end);
        if let Some(b) = cache.get(&key) { return *b; }
        let slice = &pts[start as usize..=end as usize];
        let b = if end - start == 1 {
            let a = pts[start as usize]; let c = pts[end as usize];
            let (mut x0,mut y0)=(a.0.min(c.0), a.1.min(c.1));
            let (mut x1,mut y1)=(a.0.max(c.0), a.1.max(c.1));
            (x0,y0,x1,y1)
        } else {
            let mid = (start+end)/2;
            let b1 = bbox_range_2d(cache, pts, which, start, mid);
            let b2 = bbox_range_2d(cache, pts, which, mid, end);
            (b1.0.min(b2.0), b1.1.min(b2.1), b1.2.max(b2.2), b1.3.max(b2.3))
        };
        // cache under correct polyline? We pass pts for which; but cache key includes which only, and pts differs. To avoid cross-polyline cache collision, store separate caches per polyline outside. Here we use one cache but key which distinguishes; pts param is the right one. Fine.
        cache.insert(key, b);
        b
    }

    let mut grid: HashMap<(i64,i64), Vec<(f64,f64)>> = HashMap::new();
    let mut out: Vec<(f64,f64)> = Vec::new();

    fn pair_tol_2d(l1: ((f64,f64),(f64,f64)), l2: ((f64,f64),(f64,f64)), abs_tol: f64, rel_tol: f64) -> f64 {
        let len1 = ((l1.1.0-l1.0.0).powi(2)+(l1.1.1-l1.0.1).powi(2)).sqrt();
        let len2 = ((l2.1.0-l2.0.0).powi(2)+(l2.1.1-l2.0.1).powi(2)).sqrt();
        abs_tol + rel_tol * len1.max(len2)
    }

    // We need recursive function with mutable borrows; use indices and pass slices.
    // Implement iterative recursion via a stack of (s1,e1,s2,e2).
    // But overlap uses bbox of polyline segment ranges. We'll do recursive helper with raw pointers? Use closures capturing &p1,&p2.
    // Rust borrow checker: define a recursive fn taking all needed &mut via a struct.
    struct Ctx<'a> {
        p1: &'a [(f64,f64)],
        p2: &'a [(f64,f64)],
        abs_tol: f64,
        rel_tol: f64,
        grid_cell_size: f64,
        cache1: HashMap<(i64,i64),(f64,f64,f64,f64)>,
        cache2: HashMap<(i64,i64),(f64,f64,f64,f64)>,
        grid: HashMap<(i64,i64), Vec<(f64,f64)>>,
        out: Vec<(f64,f64)>,
    }

    fn bbox_range_cached(cache: &mut HashMap<(i64,i64),(f64,f64,f64,f64)>, pts: &[(f64,f64)], start: i64, end: i64) -> (f64,f64,f64,f64) {
        let key = (start,end);
        if let Some(b) = cache.get(&key) { return *b; }
        let b = if end - start == 1 {
            let a = pts[start as usize]; let c = pts[end as usize];
            (a.0.min(c.0), a.1.min(c.1), a.0.max(c.0), a.1.max(c.1))
        } else {
            let mid = (start+end)/2;
            let b1 = bbox_range_cached(cache, pts, start, mid);
            let b2 = bbox_range_cached(cache, pts, mid, end);
            (b1.0.min(b2.0), b1.1.min(b2.1), b1.2.max(b2.2), b1.3.max(b2.3))
        };
        cache.insert(key, b);
        b
    }

    fn overlap(ctx: &mut Ctx, s1:i64,e1:i64,s2:i64,e2:i64) -> bool {
        if e1 <= s1 || e2 <= s2 { return false; }
        let box1 = bbox_range_cached(&mut ctx.cache1, ctx.p1, s1, e1);
        let box2 = bbox_range_cached(&mut ctx.cache2, ctx.p2, s2, e2);
        let diag1 = ((box1.2-box1.0).powi(2)+(box1.3-box1.1).powi(2)).sqrt();
        let diag2 = ((box2.2-box2.0).powi(2)+(box2.3-box2.1).powi(2)).sqrt();
        let tol = ctx.abs_tol + ctx.rel_tol * diag1.max(diag2);
        // bboxes overlap
        !(box1.2 + tol < box2.0 || box2.2 + tol < box1.0 || box1.3 + tol < box2.1 || box2.3 + tol < box1.1)
    }

    fn add_intersection(ctx: &mut Ctx, point: (f64,f64), tolerance: f64) {
        let cell_size = ctx.grid_cell_size;
        if cell_size <= 0.0 {
            if ctx.out.iter().any(|q| (point.0-q.0).abs()<=tolerance && (point.1-q.1).abs()<=tolerance) { // loose
                // keep simple: exact equality check
            }
            // fallback exact
            if ctx.out.iter().any(|q| q.0==point.0 && q.1==point.1) { return; }
            ctx.out.push(point);
            return;
        }
        let cell = cell_coords_2d(point, cell_size);
        let neighbors = neighbor_cells_2d(cell);
        for nb in &neighbors {
            if let Some(list) = ctx.grid.get(nb) {
                for other in list {
                    let d = ((point.0-other.0).powi(2)+(point.1-other.1).powi(2)).sqrt();
                    if d <= tolerance { return; }
                }
            }
        }
        ctx.out.push(point);
        ctx.grid.entry(cell).or_insert_with(Vec::new).push(point);
    }

    fn seg_intersect(ctx: &mut Ctx, s1:i64,e1:i64,s2:i64,e2:i64) {
        let a1 = ctx.p1[s1 as usize]; let b1 = ctx.p1[e1 as usize];
        let a2 = ctx.p2[s2 as usize]; let b2 = ctx.p2[e2 as usize];
        // zero-length skip
        if a1==b1 || a2==b2 { return; }
        // intersection_line_line_2d virtual
        let r = crate::construct::intersection_line_line_2d([a1,b1],[a2,b2], true, ctx.abs_tol);
        if let Some(p) = r {
            let tol = pair_tol_2d((a1,b1),(a2,b2), ctx.abs_tol, ctx.rel_tol);
            // point within segment checks
            let origin = a1;
            let local_p = (p.0-origin.0, p.1-origin.1);
            let local_a1 = (0.0,0.0);
            let local_b1 = (b1.0-origin.0, b1.1-origin.1);
            let local_a2 = (a2.0-origin.0, a2.1-origin.1);
            let local_b2 = (b2.0-origin.0, b2.1-origin.1);
            // _point_within_segment: distance from point to segment <= tol
            fn point_seg_dist(p:(f64,f64), s:(f64,f64), e:(f64,f64)) -> f64 {
                let seg = (e.0-s.0, e.1-s.1);
                let lsq = seg.0*seg.0+seg.1*seg.1;
                let off = (p.0-s.0, p.1-s.1);
                if lsq == 0.0 { return (off.0*off.0+off.1*off.1).sqrt(); }
                let factor = (off.0*seg.0+off.1*seg.1)/lsq;
                if factor <= 0.0 { return (off.0*off.0+off.1*off.1).sqrt(); }
                if factor >= 1.0 {
                    let d=(p.0-e.0,p.1-e.1); return (d.0*d.0+d.1*d.1).sqrt();
                }
                let proj=(seg.0*factor, seg.1*factor);
                let diff=(off.0-proj.0, off.1-proj.1);
                (diff.0*diff.0+diff.1*diff.1).sqrt()
            }
            if point_seg_dist(local_p, local_a1, local_b1) > tol { return; }
            if point_seg_dist(local_p, local_a2, local_b2) > tol { return; }
            add_intersection(ctx, p, tol);
        }
    }

    fn rec(ctx: &mut Ctx, s1:i64,e1:i64,s2:i64,e2:i64) {
        if e1 <= s1 || e2 <= s2 { return; }
        if e1 - s1 == 1 && e2 - s2 == 1 {
            seg_intersect(ctx, s1, e1, s2, e2);
            return;
        }
        let mid1 = (s1+e1)/2;
        let mid2 = (s2+e2)/2;
        if e1 - s1 == 1 {
            if overlap(ctx, s1, e1, s2, mid2) { rec(ctx, s1, e1, s2, mid2); }
            if overlap(ctx, s1, e1, mid2, e2) { rec(ctx, s1, e1, mid2, e2); }
        } else if e2 - s2 == 1 {
            if overlap(ctx, s1, mid1, s2, e2) { rec(ctx, s1, mid1, s2, e2); }
            if overlap(ctx, mid1, e1, s2, e2) { rec(ctx, mid1, e1, s2, e2); }
        } else {
            if overlap(ctx, s1, mid1, s2, mid2) { rec(ctx, s1, mid1, s2, mid2); }
            if overlap(ctx, s1, mid1, mid2, e2) { rec(ctx, s1, mid1, mid2, e2); }
            if overlap(ctx, mid1, e1, s2, mid2) { rec(ctx, mid1, e1, s2, mid2); }
            if overlap(ctx, mid1, e1, mid2, e2) { rec(ctx, mid1, e1, mid2, e2); }
        }
    }

    let mut ctx = Ctx {
        p1, p2, abs_tol, rel_tol: REL_TOL_INTER, grid_cell_size,
        cache1: HashMap::new(), cache2: HashMap::new(), grid: HashMap::new(), out: Vec::new(),
    };
    rec(&mut ctx, 0, p1.len() as i64 - 1, 0, p2.len() as i64 - 1);
    ctx.out
}

pub fn intersect_polylines_3d(p1: &[Vec3], p2: &[Vec3], abs_tol: f64) -> Vec<Vec3> {
    if p1.len() < 2 || p2.len() < 2 { return vec![]; }
    let rel_tol = REL_TOL_INTER;
    let max_length = max_segment_length_3d(p1).max(max_segment_length_3d(p2));
    let grid_cell_size = abs_tol + rel_tol * max_length;

    struct Ctx<'a> {
        p1: &'a [Vec3],
        p2: &'a [Vec3],
        abs_tol: f64,
        rel_tol: f64,
        grid_cell_size: f64,
        cache1: HashMap<(i64,i64), Vec<Vec3>>,
        cache2: HashMap<(i64,i64), Vec<Vec3>>,
        grid: HashMap<(i64,i64,i64), Vec<Vec3>>,
        out: Vec<Vec3>,
    }

    fn bbox_range_cached(cache: &mut HashMap<(i64,i64),Vec<Vec3>>, pts: &[Vec3], start:i64, end:i64) -> Vec<Vec3> {
        let key=(start,end);
        if let Some(v)=cache.get(&key) { return v.clone(); }
        let v = if end-start==1 {
            vec![pts[start as usize], pts[end as usize]]
        } else {
            let mid=(start+end)/2;
            let mut a=bbox_range_cached(cache,pts,start,mid);
            let b=bbox_range_cached(cache,pts,mid,end);
            a.extend(b);
            a
        };
        // store merged bbox? We need bbox not points. Rework: store bbox as (lo,hi). But cache type Vec<Vec3>. Let's instead store points slice for overlap bbox computation. Overlap needs bbox; compute from points. OK.
        cache.insert(key, v.clone());
        v
    }

    // We need bbox for overlap. Compute bbox from cached points.
    fn bbox_of(points: &[Vec3]) -> ([f64;3],[f64;3]) {
        let mut lo=[f64::INFINITY;3]; let mut hi=[f64::NEG_INFINITY;3];
        for p in points {
            let c=[p.x,p.y,p.z];
            for i in 0..3 { lo[i]=lo[i].min(c[i]); hi[i]=hi[i].max(c[i]); }
        }
        (lo,hi)
    }

    fn overlap(ctx: &mut Ctx, s1:i64,e1:i64,s2:i64,e2:i64) -> bool {
        if e1<=s1 || e2<=s2 { return false; }
        let pts1 = bbox_range_cached(&mut ctx.cache1, ctx.p1, s1, e1);
        let pts2 = bbox_range_cached(&mut ctx.cache2, ctx.p2, s2, e2);
        let b1 = bbox_of(&pts1);
        let b2 = bbox_of(&pts2);
        let diag1 = ((b1.1[0]-b1.0[0]).powi(2)+(b1.1[1]-b1.0[1]).powi(2)+(b1.1[2]-b1.0[2]).powi(2)).sqrt();
        let diag2 = ((b2.1[0]-b2.0[0]).powi(2)+(b2.1[1]-b2.0[1]).powi(2)+(b2.1[2]-b2.0[2]).powi(2)).sqrt();
        let tol = ctx.abs_tol + ctx.rel_tol * diag1.max(diag2);
        for i in 0..3 {
            if b1.1[i]+tol < b2.0[i] || b2.1[i]+tol < b1.0[i] { return false; }
        }
        true
    }

    fn pair_tol(l1: (Vec3,Vec3), l2: (Vec3,Vec3), abs_tol: f64, rel_tol: f64) -> f64 {
        let len1 = l1.1.sub(l1.0).magnitude();
        let len2 = l2.1.sub(l2.0).magnitude();
        abs_tol + rel_tol * len1.max(len2)
    }

    fn add_intersection(ctx: &mut Ctx, point: Vec3, tolerance: f64) {
        let cell_size = ctx.grid_cell_size;
        if cell_size <= 0.0 {
            if ctx.out.iter().any(|q| point.isclose(*q, 1e-9, ctx.abs_tol)) { return; }
            ctx.out.push(point);
            return;
        }
        let cell = cell_coords_3d(point, cell_size);
        let neighbors = neighbor_cells_3d(cell);
        for nb in &neighbors {
            if let Some(list) = ctx.grid.get(nb) {
                for other in list {
                    if point.distance(*other) <= tolerance { return; }
                }
            }
        }
        ctx.out.push(point);
        ctx.grid.entry(cell).or_insert_with(Vec::new).push(point);
    }

    fn seg_intersect(ctx: &mut Ctx, s1:i64,e1:i64,s2:i64,e2:i64) {
        let a1 = ctx.p1[s1 as usize]; let b1 = ctx.p1[e1 as usize];
        let a2 = ctx.p2[s2 as usize]; let b2 = ctx.p2[e2 as usize];
        if a1 == b1 || a2 == b2 { return; }
        let origin = a1;
        let local1 = (a1.sub(origin), b1.sub(origin));
        let local2 = (a2.sub(origin), b2.sub(origin));
        let r = crate::construct3d::intersection_line_line_3d(&[local1.0, local1.1], &[local2.0, local2.1], true, ctx.abs_tol);
        if let Ok(Some(p)) = r {
            let tol = pair_tol((a1,b1),(a2,b2), ctx.abs_tol, ctx.rel_tol);
            // point within segment checks
            fn point_seg_dist(point: Vec3, start: Vec3, end: Vec3) -> f64 {
                let segment = end.sub(start);
                let length_sq = segment.dot(segment);
                let offset = point.sub(start);
                if length_sq == 0.0 { return offset.magnitude(); }
                let factor = offset.dot(segment) / length_sq;
                if factor <= 0.0 { return offset.magnitude(); }
                if factor >= 1.0 { return point.distance(end); }
                (offset.sub(segment.mul(factor))).magnitude()
            }
            if point_seg_dist(p, local1.0, local1.1) > tol { return; }
            if point_seg_dist(p, local2.0, local2.1) > tol { return; }
            add_intersection(ctx, p.add(origin), tol);
        }
    }

    fn rec(ctx: &mut Ctx, s1:i64,e1:i64,s2:i64,e2:i64) {
        if e1<=s1 || e2<=s2 { return; }
        if e1-s1==1 && e2-s2==1 {
            seg_intersect(ctx, s1,e1,s2,e2);
            return;
        }
        let mid1=(s1+e1)/2;
        let mid2=(s2+e2)/2;
        if e1-s1==1 {
            if overlap(ctx, s1,e1,s2,mid2) { rec(ctx, s1,e1,s2,mid2); }
            if overlap(ctx, s1,e1,mid2,e2) { rec(ctx, s1,e1,mid2,e2); }
        } else if e2-s2==1 {
            if overlap(ctx, s1,mid1,s2,e2) { rec(ctx, s1,mid1,s2,e2); }
            if overlap(ctx, mid1,e1,s2,e2) { rec(ctx, mid1,e1,s2,e2); }
        } else {
            if overlap(ctx, s1,mid1,s2,mid2) { rec(ctx, s1,mid1,s2,mid2); }
            if overlap(ctx, s1,mid1,mid2,e2) { rec(ctx, s1,mid1,mid2,e2); }
            if overlap(ctx, mid1,e1,s2,mid2) { rec(ctx, mid1,e1,s2,mid2); }
            if overlap(ctx, mid1,e1,mid2,e2) { rec(ctx, mid1,e1,mid2,e2); }
        }
    }

    let mut ctx = Ctx {
        p1, p2, abs_tol, rel_tol: REL_TOL_INTER, grid_cell_size,
        cache1: HashMap::new(), cache2: HashMap::new(), grid: HashMap::new(), out: Vec::new(),
    };
    rec(&mut ctx, 0, p1.len() as i64 - 1, 0, p2.len() as i64 - 1);
    ctx.out
}
