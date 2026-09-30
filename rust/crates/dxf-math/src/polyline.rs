//! Port of `ezdxf.math.polyline`: `ConstructionPolyline`, `ApproxParamT`
//! (over explicit point lists — the curve callbacks stay Python-side),
//! and the 2D/3D polyline intersection search.
//!
//! The intersection result order is traversal order (not sorted); tests
//! sort before comparing, like upstream.

use crate::constructions::GeoError;
use crate::vec3::Vec3;
use std::collections::HashMap;

/// Mirrors `ConstructionPolyline` (immutable snapshot).
#[derive(Debug, Clone)]
pub struct Polyline {
    vertices: Vec<Vec3>,
    distances: Vec<f64>,
    rel_tol: f64,
}

impl Polyline {
    pub fn new(vertices: Vec<Vec3>, close: bool, rel_tol: f64) -> Polyline {
        let mut v = vertices;
        // Oracle: `close and len > 2 and not first.isclose(last)`.
        if close && v.len() > 2 && !v[0].isclose(*v.last().unwrap(), 1e-9, rel_tol) {
            let first = v[0];
            v.push(first);
        }
        let mut distances = vec![];
        let mut station = 0.0;
        let mut prev = Vec3::new();
        for (i, vertex) in v.iter().enumerate() {
            if i > 0 {
                // Oracle: `distant_vec.magnitude` (C sqrt).
                station += vertex.sub(prev).magnitude();
            }
            distances.push(station);
            prev = *vertex;
        }
        Polyline { vertices: v, distances, rel_tol }
    }

    pub fn len(&self) -> usize {
        self.vertices.len()
    }

    pub fn all_vertices(&self) -> Vec<Vec3> {
        self.vertices.clone()
    }

    pub fn length(&self) -> f64 {
        self.distances.last().copied().unwrap_or(0.0)
    }

    pub fn is_closed(&self) -> bool {
        self.vertices.len() > 2
            && self.vertices[0].isclose(*self.vertices.last().unwrap(), 1e-9, self.rel_tol)
    }

    pub fn data(&self, index: i64) -> Result<(f64, f64, Vec3), GeoError> {
        // Oracle: `vertices[index]` with Python semantics; empty raises
        // ValueError explicitly, index 0 returns zeros.
        if self.vertices.is_empty() {
            return Err(GeoError::Value);
        }
        if index == 0 {
            return Ok((0.0, 0.0, self.vertices[0]));
        }
        let i = py_idx(self.vertices.len(), index)?;
        let prev = *self.distances.get(py_idx(self.distances.len(), index - 1)?).ok_or(GeoError::Index)?;
        let cur = *self.distances.get(i).ok_or(GeoError::Index)?;
        Ok((cur, cur - prev, self.vertices[i]))
    }

    fn index_at(&self, distance: f64) -> usize {
        // Oracle: `bisect_left(distances, distance)`.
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

    pub fn index_at_public(&self, distance: f64) -> usize {
        if distance <= 0.0 {
            return 0;
        }
        if distance >= self.length() {
            return self.len().saturating_sub(1);
        }
        self.index_at(distance)
    }

    fn vertex_at_inner(&self, distance: f64) -> Result<Vec3, GeoError> {
        // Oracle: `divide` on an empty polyline calls `_vertex_at(0.0)`
        // which raises IndexError on `vertices[0]` (not ValueError).
        let index1 = self.index_at(distance);
        if index1 == 0 {
            return Ok(*self.vertices.get(0).ok_or(GeoError::Index)?);
        }
        let mut index0 = index1 - 1;
        let mut d0 = self.distances[index0];
        let d1 = self.distances[index1];
        // Oracle: skip coincident vertices backwards.
        while index0 > 0 && d0 == d1 {
            index0 -= 1;
            d0 = self.distances[index0];
        }
        if d0 == d1 {
            return Err(GeoError::Arithmetic);
        }
        // Oracle: bare `/` raises on zero span (already excluded above).
        let factor = (distance - d0) / (d1 - d0);
        Ok(self.vertices[index0].lerp(self.vertices[index1], factor))
    }

    pub fn vertex_at(&self, distance: f64) -> Result<Vec3, GeoError> {
        if !(0.0 <= distance) || distance > self.length() {
            // Oracle: `distance < 0 or distance > length` raises ValueError.
            // NaN fails the range check the same way.
            if distance.is_nan() || distance < 0.0 || distance > self.length() {
                return Err(GeoError::Value);
            }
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
        // Oracle: `np.linspace(0, length, count)` endpoint-pinned.
        Ok(crate::constructions::linspace(0.0, self.length(), count)
            .into_iter()
            .map(|d| self.vertex_at_inner(d))
            .collect::<Result<Vec<_>, _>>()?)
    }

    pub fn divide_by_length(&self, length: f64, force_last: bool) -> Result<Vec<Vec3>, GeoError> {
        if length <= 0.0 {
            return Err(GeoError::Value);
        }
        if self.vertices.len() < 2 {
            return Err(GeoError::Value);
        }
        let total = self.length();
        let mut out = vec![];
        let mut distance = 0.0;
        let mut vertex = Vec3::new();
        while distance <= total {
            vertex = self.vertex_at_inner(distance)?;
            out.push(vertex);
            distance += length;
        }
        if force_last && !vertex.isclose(*self.vertices.last().unwrap(), 1e-9, self.rel_tol) {
            out.push(*self.vertices.last().unwrap());
        }
        Ok(out)
    }
}

fn py_idx(len: usize, j: i64) -> Result<usize, GeoError> {
    if j < 0 {
        if len > 0 && j >= -(len as i64) {
            Ok((len as i64 + j) as usize)
        } else {
            Err(GeoError::Index)
        }
    } else if (j as usize) < len {
        Ok(j as usize)
    } else {
        Err(GeoError::Index)
    }
}

/// Mirrors `ApproxParamT` over explicit approximation points.
#[derive(Debug, Clone)]
pub struct ApproxParamT {
    poly: Polyline,
    max_t: f64,
    step: f64,
}

impl ApproxParamT {
    pub fn max_t_val(&self) -> f64 {
        self.max_t
    }

    pub fn step_val(&self) -> f64 {
        self.step
    }

    pub fn poly_len(&self) -> f64 {
        self.poly.length()
    }

    pub fn poly_count(&self) -> usize {
        self.poly.len()
    }

    pub fn new(points: Vec<Vec3>, max_t: f64, segments: i64) -> Result<ApproxParamT, GeoError> {
        // Oracle: `assert segments > 0` (AssertionError); linspace pinned.
        if segments <= 0 {
            return Err(GeoError::Assertion);
        }
        let _ = max_t / segments as f64;
        Ok(ApproxParamT {
            poly: Polyline::new(points, false, 1e-9),
            max_t,
            step: max_t / segments as f64,
        })
    }

    pub fn param_t(&self, distance: f64) -> Result<f64, GeoError> {
        if distance >= self.poly.length() {
            return Ok(self.max_t);
        }
        let i = self.poly.index_at_public(distance) as i64;
        let (station, d0, _) = self.poly.data(i)?;
        let mut t = self.step * i as f64;
        if d0 > 1e-12 {
            t -= self.step * (station - distance) / d0;
        }
        Ok(t.min(self.max_t))
    }

    pub fn distance(&self, t: f64) -> Result<f64, GeoError> {
        if t <= 0.0 {
            return Ok(0.0);
        }
        if t >= self.max_t {
            return Ok(self.poly.length());
        }
        // Oracle: `index = int(t / step) + 1` (truncation toward zero).
        let index = (t / self.step) as i64 + 1;
        let (station, d0, _) = self.poly.data(index)?;
        Ok(station - d0 * (self.step * index as f64 - t) / self.step)
    }
}

fn divide_int(a: i64, b: i64) -> (i64, i64, i64, i64) {
    let m = (a + b) / 2;
    (a, m, m, b)
}

/// Bounding-box overlap with the ported BBox (2D: z ignored by dim).
fn bbox_overlap_2d(p: &[(f64, f64)], q: &[(f64, f64)]) -> bool {
    let ext = |v: &[(f64, f64)]| {
        let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
        let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for &(x, y) in v {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        (x0, y0, x1, y1)
    };
    let (ax0, ay0, ax1, ay1) = ext(p);
    let (bx0, by0, bx1, by1) = ext(q);
    // Oracle: `has_overlap` (touching counts).
    !(ax0 > bx1 || ax1 < bx0 || ay0 > by1 || ay1 < by0)
}

fn bbox_overlap_3d(p: &[Vec3], q: &[Vec3]) -> bool {
    let ext = |v: &[Vec3]| {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in v {
            for (i, c) in [p.x, p.y, p.z].iter().enumerate() {
                lo[i] = lo[i].min(*c);
                hi[i] = hi[i].max(*c);
            }
        }
        (lo, hi)
    };
    let (a0, a1) = ext(p);
    let (b0, b1) = ext(q);
    !(0..3).any(|i| a0[i] > b1[i] || a1[i] < b0[i])
}

/// Shared divide-and-conquer intersection driver.
struct Inter2d<'a> {
    p1: &'a [(f64, f64)],
    p2: &'a [(f64, f64)],
    abs_tol: f64,
    cache: HashMap<(i64, i64, i64), (bool, Vec<(f64, f64)>)>,
    out: Vec<(f64, f64)>,
}

impl<'a> Inter2d<'a> {
    fn overlap(&mut self, s1: i64, e1: i64, s2: i64, e2: i64) -> bool {
        let (e1, e2) = (e1 + 1, e2 + 1);
        if e1 - s1 < 2 || e2 - s2 < 2 {
            return false;
        }
        // Oracle caches per (polyline, s, e); has_overlap short-circuits.
        let hit1 = self.cached_bb(1, s1, e1);
        let hit2 = self.cached_bb(2, s2, e2);
        bbox_overlap_2d(&hit1, &hit2)
    }

    fn cached_bb(&mut self, which: i64, s: i64, e: i64) -> Vec<(f64, f64)> {
        if let Some((_, v)) = self.cache.get(&(which, s, e)) {
            return v.clone();
        }
        let src = if which == 1 { self.p1 } else { self.p2 };
        let v: Vec<(f64, f64)> = src[s as usize..e as usize].to_vec();
        self.cache.insert((which, s, e), (true, v.clone()));
        v
    }

    fn intersect(&mut self, s1: i64, e1: i64, s2: i64, e2: i64) {
        if e1 - s1 == 1 && e2 - s2 == 1 {
            self.seg(s1, e1, s2, e2);
            return;
        }
        let (a, b, c, d) = divide_int(s1, e1);
        let (e, f, g, h) = divide_int(s2, e2);
        if self.overlap(a, b, e, f) {
            self.intersect(a, b, e, f);
        }
        if self.overlap(a, b, g, h) {
            self.intersect(a, b, g, h);
        }
        if self.overlap(c, d, e, f) {
            self.intersect(c, d, e, f);
        }
        if self.overlap(c, d, g, h) {
            self.intersect(c, d, g, h);
        }
    }

    fn seg(&mut self, s1: i64, e1: i64, s2: i64, e2: i64) {
        let r = crate::construct::intersection_line_line_2d(
            [self.p1[s1 as usize], self.p1[e1 as usize]],
            [self.p2[s2 as usize], self.p2[e2 as usize]],
            false,
            self.abs_tol,
        );
        if let Some(p) = r {
            // Oracle: dedup via isclose(abs_tol).
            if !self.out.iter().any(|q| (p.0 - q.0).abs() <= self.abs_tol && (p.1 - q.1).abs() <= self.abs_tol) {
                self.out.push(p);
            }
        }
    }
}

/// Mirrors `intersect_polylines_2d` (traversal order, deduped).
pub fn intersect_polylines_2d(p1: &[(f64, f64)], p2: &[(f64, f64)], abs_tol: f64) -> Vec<(f64, f64)> {
    if p1.len() < 2 || p2.len() < 2 {
        return vec![];
    }
    let mut it = Inter2d { p1, p2, abs_tol, cache: HashMap::new(), out: vec![] };
    it.intersect(0, p1.len() as i64 - 1, 0, p2.len() as i64 - 1);
    it.out
}

/// Mirrors `intersect_polylines_3d` (traversal order, deduped).
pub fn intersect_polylines_3d(p1: &[Vec3], p2: &[Vec3], abs_tol: f64) -> Vec<Vec3> {
    if p1.len() < 2 || p2.len() < 2 {
        return vec![];
    }
    let mut cache: HashMap<(i64, i64, i64), Vec<Vec3>> = HashMap::new();
    let mut out: Vec<Vec3> = vec![];
    fn overlap(
        p1: &[Vec3], p2: &[Vec3], cache: &mut HashMap<(i64, i64, i64), Vec<Vec3>>,
        s1: i64, e1: i64, s2: i64, e2: i64,
    ) -> bool {
        let (e1, e2) = (e1 + 1, e2 + 1);
        if e1 - s1 < 2 || e2 - s2 < 2 {
            return false;
        }
        let v1 = cache
            .entry((1, s1, e1))
            .or_insert_with(|| p1[s1 as usize..e1 as usize].to_vec())
            .clone();
        let v2 = cache
            .entry((2, s2, e2))
            .or_insert_with(|| p2[s2 as usize..e2 as usize].to_vec())
            .clone();
        bbox_overlap_3d(&v1, &v2)
    }
    fn seg(
        p1: &[Vec3], p2: &[Vec3], out: &mut Vec<Vec3>, abs_tol: f64,
        s1: i64, e1: i64, s2: i64, e2: i64,
    ) {
        let r = crate::construct3d::intersection_line_line_3d(
            [p1[s1 as usize], p1[e1 as usize]],
            [p2[s2 as usize], p2[e2 as usize]],
            false,
            abs_tol,
        );
        // Oracle: `intersection_line_line_3d` returns Option (errors as
        // None for degenerate input); dedup via isclose.
        if let Ok(Some(p)) = r {
            if !out.iter().any(|q: &Vec3| p.isclose(*q, 1e-9, abs_tol)) {
                out.push(p);
            }
        }
    }
    fn rec(
        p1: &[Vec3], p2: &[Vec3], cache: &mut HashMap<(i64, i64, i64), Vec<Vec3>>, out: &mut Vec<Vec3>,
        abs_tol: f64, s1: i64, e1: i64, s2: i64, e2: i64,
    ) {
        if e1 - s1 == 1 && e2 - s2 == 1 {
            seg(p1, p2, out, abs_tol, s1, e1, s2, e2);
            return;
        }
        let (a, b, c, d) = divide_int(s1, e1);
        let (e, f, g, h) = divide_int(s2, e2);
        if overlap(p1, p2, cache, a, b, e, f) {
            rec(p1, p2, cache, out, abs_tol, a, b, e, f);
        }
        if overlap(p1, p2, cache, a, b, g, h) {
            rec(p1, p2, cache, out, abs_tol, a, b, g, h);
        }
        if overlap(p1, p2, cache, c, d, e, f) {
            rec(p1, p2, cache, out, abs_tol, c, d, e, f);
        }
        if overlap(p1, p2, cache, c, d, g, h) {
            rec(p1, p2, cache, out, abs_tol, c, d, g, h);
        }
    }
    rec(p1, p2, &mut cache, &mut out, abs_tol, 0, p1.len() as i64 - 1, 0, p2.len() as i64 - 1);
    out
}
