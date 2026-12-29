//! Port of the Sutherland–Hodgman-style clippers from
//! `ezdxf.math.clipping`: `ConvexClippingPolygon2d`, `ClippingRect2d`
//! (polygon path), `ConcaveClippingPolygon2d` line/polyline/polygon paths
//! (Greiner-Hormann polygon-polygon path stays out of scope),
//! `CohenSutherlandLineClipping2d`, `polygon_line_intersections_2d`,
//! `has_collinear_edge`, `find_closest_vertices` and
//! `make_inverted_clipping_polygon`.
//!
//! Vec2 points are `(f64, f64)` tuples (`P2`); results keep oracle order.

use crate::construct::is_point_in_polygon_2d;
use crate::construct2d::{point_to_line_relation, TOLERANCE};
use crate::constructions::GeoError;

pub type P2 = (f64, f64);
use crate::construct2d::MathError;

/// Mirrors Python `_isclose`: `a.isclose(b, rel_tol=0.0, abs_tol=abs_tol)`.
fn close(a: P2, b: P2, abs_tol: f64) -> bool {
    let c = |x: f64, y: f64| {
        let diff = (y - x).abs();
        diff <= abs_tol
    };
    c(a.0, b.0) && c(a.1, b.1)
}

fn lerp(a: P2, b: P2, f: f64) -> P2 {
    (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
}

fn dist(a: P2, b: P2) -> f64 {
    crate::constructions::py_hypot(&[a.0 - b.0, a.1 - b.1])
}

/// Mirrors the convex clip-polygon constructor normalization.
fn normalize_clip(mut clip: Vec<P2>, abs_tol: f64) -> Result<Vec<P2>, GeoError> {
    if clip.len() > 1
        && (clip[0].0 - clip[clip.len() - 1].0).abs() <= abs_tol
        && (clip[0].1 - clip[clip.len() - 1].1).abs() <= abs_tol
    {
        clip.pop();
    }
    if clip.len() < 3 {
        return Err(GeoError::Value);
    }
    Ok(clip)
}

fn normalize_clipping_polygon(vertices: &[P2], abs_tol: f64, _name: &str, ccw: Option<bool>) -> Result<(Vec<P2>, LocalSpace, Vec<P2>), GeoError> {
    for v in vertices {
        if !v.0.is_finite() || !v.1.is_finite() { return Err(GeoError::Value); }
    }
    let validated = vertices.to_vec();
    let clip = dedupe_consecutive(&validated, dedupe_tolerance(&validated));
    if clip.len() < 3 { return Err(GeoError::Value); }
    if zero_area(&clip) { return Err(GeoError::Value); }
    let mut clip = clip;
    let mut area2v = area2(&clip);
    if ccw == Some(true) && area2v < 0.0 {
        clip.reverse();
        area2v = -area2v;
    }
    let space = LocalSpace::from_points(&clip);
    let local: Vec<P2> = clip.iter().map(|v| space.to_local(*v)).collect();
    Ok((clip, space, local))
}

/// Mirrors `ConvexClippingPolygon2d` (stores CCW-wound polygon when asked).
#[derive(Debug, Clone)]
pub struct ConvexClip {
    pub poly: Vec<P2>,
    pub abs_tol: f64,
    pub space: LocalSpace,
    pub local_poly: Vec<P2>,
    pub edges: Vec<(f64, f64, f64, f64)>,
    pub boundary_tol: f64,
    pub local_topology_tol: f64,
}

impl ConvexClip {
    pub fn new(vertices: Vec<P2>, ccw_check: bool, abs_tol: f64) -> Result<Self, GeoError> {
        let (clip, space, local) = normalize_clipping_polygon(&vertices, abs_tol, "clipping polygon", if ccw_check { Some(true) } else { None })?;
        let boundary_tol = if abs_tol == TOLERANCE { 0.0 } else { abs_tol };
        let local_topology_tol = local_topology_tolerance(&local);
        let size = local.len();
        let mut edges = vec![];
        for index in 0..size {
            let start = local[(index + size - 1) % size];
            let end = local[index];
            let dx = end.0 - start.0;
            let dy = end.1 - start.1;
            let length = crate::constructions::py_hypot(&[dx, dy]);
            if length == 0.0 { continue; }
            edges.push((start.0, start.1, dx / length, dy / length));
        }
        Ok(Self { poly: clip, abs_tol, space, local_poly: local, edges, boundary_tol, local_topology_tol })
    }

    pub fn clip_line(&self, start: P2, end: P2) -> Result<Vec<(P2, P2)>, MathError> {
        for p in [start, end] { if !p.0.is_finite() || !p.1.is_finite() { return Err(MathError::Value); } }
        let p0 = start;
        let p1 = end;
        let local_start = self.space.to_local(p0);
        let local_end = self.space.to_local(p1);
        let line = LocalLine::from_points(local_start, local_end);
        if line.is_none() {
            if self.is_inside(p0)? { return Ok(vec![(p0, p1)]); }
            return Ok(vec![]);
        }
        let line = line.unwrap();
        let s_start = line.parameter(local_start);
        let s_end = line.parameter(local_end);
        let forward = s_start <= s_end;
        let mut low = if forward { s_start } else { s_end };
        let mut high = if forward { s_end } else { s_start };
        let tolerance = self.boundary_tol;
        for edge in &self.edges {
            let (ax, ay, edge_ux, edge_uy) = *edge;
            let nx = -edge_uy;
            let ny = edge_ux;
            let beta = nx * line.ux + ny * line.uy;
            let base_x = line.nx * line.c - ax;
            let base_y = line.ny * line.c - ay;
            let alpha = nx * base_x + ny * base_y;
            if beta.abs() <= 1e-10 {
                if alpha < -tolerance { return Ok(vec![]); }
                continue;
            }
            let constraint = (-tolerance - alpha) / beta;
            if beta > 0.0 {
                if constraint > low { low = constraint; }
            } else {
                if constraint < high { high = constraint; }
            }
            if low > high { return Ok(vec![]); }
        }
        let point_at = |parameter: f64| -> P2 {
            if parameter == s_start { return p0; }
            if parameter == s_end { return p1; }
            self.space.to_world(line.point(parameter))
        };
        let start_point = point_at(low);
        let end_point = point_at(high);
        if forward { Ok(vec![(start_point, end_point)]) } else { Ok(vec![(end_point, start_point)]) }
    }

    /// Mirrors `is_inside` (bbox gate + point-in-polygon).
    pub fn is_inside(&self, point: P2) -> Result<bool, MathError> {
        if !point.0.is_finite() || !point.1.is_finite() { return Err(MathError::Value); }
        let local_point = self.space.to_local(point);
        let tolerance = self.abs_tol;
        for edge in &self.edges {
            let (d, _, st) = edge_distances(*edge, local_point, local_point, tolerance);
            if d < -st { return Ok(false); }
        }
        Ok(true)
    }
    pub fn clip_polyline(&self, polyline: &[P2]) -> Result<Vec<Vec<P2>>, MathError> {
        for p in polyline { if !p.0.is_finite() || !p.1.is_finite() { return Err(MathError::Value); } }
        if polyline.len() < 2 { return Ok(vec![]); }
        let merge_tolerance = self.abs_tol.min(local_topology_tolerance(polyline));
        let mut result: Vec<P2> = vec![];
        let mut parts: Vec<Vec<P2>> = vec![];
        let mut next_start = polyline[0];
        for end in &polyline[1..] {
            let start_pt = next_start;
            next_start = *end;
            for (clip_start, clip_end) in self.clip_line(start_pt, *end)? {
                if !result.is_empty() {
                    if close(*result.last().unwrap(), clip_start, merge_tolerance) {
                        result.push(clip_end);
                        continue;
                    }
                    parts.push(std::mem::take(&mut result));
                }
                result = vec![clip_start, clip_end];
            }
        }
        if !result.is_empty() { parts.push(result); }
        Ok(parts)
    }

    pub fn clip_polygon(&self, polygon: &[P2]) -> Result<Vec<Vec<P2>>, MathError> {
        for p in polygon { if !p.0.is_finite() || !p.1.is_finite() { return Err(MathError::Value); } }
        let mut clipped: Vec<P2> = polygon.to_vec();
        let tol = self.boundary_tol;
        let topology_tol = self.abs_tol.min(self.local_topology_tol);
        for edge in &self.edges {
            if clipped.is_empty() { break; }
            let mut vertices = clipped.clone();
            if vertices.len() > 1 && v2_isclose(vertices[0], *vertices.last().unwrap(), 0.0, topology_tol) {
                vertices.pop();
            }
            if vertices.is_empty() { clipped = vec![]; break; }
            clipped = vec![];
            let local_vertices: Vec<P2> = vertices.iter().map(|v| self.space.to_local(*v)).collect();
            let mut edge_start = *vertices.last().unwrap();
            let mut local_start = *local_vertices.last().unwrap();
            for (edge_end, local_end) in vertices.iter().zip(local_vertices.iter()) {
                let (d0, d1, st) = edge_distances(*edge, local_start, *local_end, tol);
                let e0 = d0 + st;
                let e1 = d1 + st;
                let inside0 = e0 >= 0.0;
                let inside1 = e1 >= 0.0;
                if inside1 {
                    if !inside0 {
                        if let Some(ip) = intersection_from_distances(edge_start, *edge_end, e0, e1) {
                            clipped.push(ip);
                        }
                    }
                    clipped.push(*edge_end);
                } else if inside0 {
                    if let Some(ip) = intersection_from_distances(edge_start, *edge_end, e0, e1) {
                        clipped.push(ip);
                    }
                }
                edge_start = *edge_end;
                local_start = *local_end;
            }
        }
        if !clipped.is_empty() {
            clipped = dedupe_consecutive(&clipped, topology_tol);
        }
        if clipped.len() < 3 || zero_area(&clipped) {
            return Ok(vec![vec![]]);
        }
        Ok(vec![clipped])
    }
}

/// Mirrors `find_closest_vertices` (first minimum wins, `<` comparison).
pub fn find_closest_vertices(v0: &[P2], v1: &[P2]) -> (usize, usize) {
    let (mut best, mut bi, mut bj) = (f64::INFINITY, 0usize, 0usize);
    for (i, a) in v0.iter().enumerate() {
        for (j, b) in v1.iter().enumerate() {
            let d = dist(*a, *b);
            if d < best {
                best = d;
                bi = i;
                bj = j;
            }
        }
    }
    (bi, bj)
}

/// Mirrors `make_inverted_clipping_polygon`.
pub fn make_inverted_polygon(
    inner: &[P2],
    extmin: P2,
    extmax: P2,
    abs_tol: f64,
) -> Result<Vec<P2>, GeoError> {
    if !extmin.0.is_finite() || !extmin.1.is_finite() || !extmax.0.is_finite() || !extmax.1.is_finite() {
        return Err(GeoError::Value);
    }
    let mut inner = inner.to_vec();
    if inner.is_empty() {
        return Err(GeoError::Value);
    }
    let closing_tolerance = dedupe_tolerance(&inner);
    if inner.len() > 1 && close(inner[0], *inner.last().unwrap(), closing_tolerance) {
        inner.pop();
    }
    if inner.len() <= 2 {
        return Err(GeoError::Value);
    }
    if zero_area(&inner) {
        return Err(GeoError::Value);
    }
    if extmin.0 >= extmax.0 || extmin.1 >= extmax.1 {
        return Err(GeoError::Value);
    }
    // inner bounds validation
    for v in &inner {
        if (v.0 < extmin.0 && !((v.0 - extmin.0).abs() <= abs_tol))
            || (v.0 > extmax.0 && !((v.0 - extmax.0).abs() <= abs_tol))
            || (v.1 < extmin.1 && !((v.1 - extmin.1).abs() <= abs_tol))
            || (v.1 > extmax.1 && !((v.1 - extmax.1).abs() <= abs_tol)) {
            return Err(GeoError::Value);
        }
    }
    // Oracle: CCW rect vertices, then reversed to clockwise.
    let mut outer = vec![extmin, (extmax.0, extmin.1), extmax, (extmin.0, extmax.1)];
    outer.reverse();
    let (ci, co) = find_closest_vertices(&inner, &outer);
    let mut result = vec![];
    result.extend_from_slice(&inner[ci..]);
    result.extend_from_slice(&inner[..ci + 1]);
    result.extend_from_slice(&outer[co..]);
    result.extend_from_slice(&outer[..co + 1]);
    let first = result[0];
    result.push(first);
    Ok(result)
}

/// Re-exports of the Greiner-Hormann implementation (see `greiner`).
pub use crate::greiner::{gh_clip, gh_line_intersection, greiner_hormann_union, greiner_hormann_intersection, greiner_hormann_difference};

#[derive(Debug, Clone)]
pub struct ClippingRect2d {
    abs_tol: f64,
    boundary_tolerance: f64,
    bbox: crate::bbox::BBox,
    clipping_polygon: Option<ConvexClip>,
    line_clipper: CohenSutherland,
}

impl ClippingRect2d {
    pub fn new(bottom_left: P2, top_right: P2, abs_tol: f64) -> Result<Self, GeoError> {
        if !bottom_left.0.is_finite() || !bottom_left.1.is_finite() || !top_right.0.is_finite() || !top_right.1.is_finite() {
            return Err(GeoError::Value);
        }
        if !abs_tol.is_finite() || abs_tol < 0.0 { return Err(GeoError::Value); }
        let boundary_tolerance = if abs_tol == TOLERANCE { 0.0 } else { abs_tol };
        let min = (bottom_left.0.min(top_right.0), bottom_left.1.min(top_right.1));
        let max = (bottom_left.0.max(top_right.0), bottom_left.1.max(top_right.1));
        let bbox = crate::bbox::BBox::new(2, &[[min.0, min.1, 0.0], [max.0, max.1, 0.0]]);
        let mut clipping_polygon = None;
        if min.0 != max.0 && min.1 != max.1 {
            clipping_polygon = Some(ConvexClip::new(vec![min, (max.0, min.1), max, (min.0, max.1)], false, abs_tol)?);
        } else if boundary_tolerance > 0.0 {
            let extmin = (min.0 - boundary_tolerance, min.1 - boundary_tolerance);
            let extmax = (max.0 + boundary_tolerance, max.1 + boundary_tolerance);
            clipping_polygon = Some(ConvexClip::new(vec![extmin, (extmax.0, extmin.1), extmax, (extmin.0, extmax.1)], false, 0.0)?);
        }
        let line_clipper = CohenSutherland::new(min, max);
        Ok(Self { abs_tol, boundary_tolerance, bbox, clipping_polygon, line_clipper })
    }

    pub fn extmin(&self) -> P2 { (self.bbox.min[0], self.bbox.min[1]) }
    pub fn extmax(&self) -> P2 { (self.bbox.max[0], self.bbox.max[1]) }

    pub fn clip_polygon(&self, polygon: &[P2]) -> Result<Vec<Vec<P2>>, GeoError> {
        for p in polygon { if !p.0.is_finite() || !p.1.is_finite() { return Err(GeoError::Value); } }
        match &self.clipping_polygon {
            None => Ok(vec![vec![]]),
            Some(cp) => Ok(cp.clip_polygon(polygon)?),
        }
    }

    pub fn clip_polyline(&self, polyline: &[P2]) -> Result<Vec<Vec<P2>>, GeoError> {
        for p in polyline { if !p.0.is_finite() || !p.1.is_finite() { return Err(GeoError::Value); } }
        if polyline.len() < 2 { return Ok(vec![]); }
        let merge_tolerance = self.abs_tol.min(local_topology_tolerance(polyline));
        let mut result: Vec<P2> = vec![];
        let mut parts: Vec<Vec<P2>> = vec![];
        let mut next_start = polyline[0];
        for end in &polyline[1..] {
            let start_pt = next_start;
            next_start = *end;
            for (clip_start, clip_end) in self.clip_line(start_pt, *end)? {
                if !result.is_empty() {
                    if close(*result.last().unwrap(), clip_start, merge_tolerance) {
                        result.push(clip_end);
                        continue;
                    }
                    parts.push(std::mem::take(&mut result));
                }
                result = vec![clip_start, clip_end];
            }
        }
        if !result.is_empty() { parts.push(result); }
        Ok(parts)
    }

    fn clip_line_internal(&self, start: P2, end: P2) -> Result<Vec<(P2, P2)>, GeoError> {
        if self.boundary_tolerance > 0.0 && self.clipping_polygon.is_some() {
            if let Some(cp) = &self.clipping_polygon {
                return Ok(cp.clip_line(start, end)?);
            }
        }
        Ok(self.line_clipper.clip_line(start, end))
    }

    pub fn clip_line(&self, start: P2, end: P2) -> Result<Vec<(P2, P2)>, GeoError> {
        if !start.0.is_finite() || !start.1.is_finite() || !end.0.is_finite() || !end.1.is_finite() { return Err(GeoError::Value); }
        self.clip_line_internal(start, end)
    }

    pub fn is_inside(&self, point: P2) -> Result<bool, GeoError> {
        if !point.0.is_finite() || !point.1.is_finite() { return Err(GeoError::Value); }
        let extmin = self.extmin();
        let extmax = self.extmax();
        Ok(point.0 >= extmin.0 - self.abs_tol && point.0 <= extmax.0 + self.abs_tol && point.1 >= extmin.1 - self.abs_tol && point.1 <= extmax.1 + self.abs_tol)
    }

    pub fn has_intersection(&self, other: crate::bbox::BBox) -> bool {
        if self.boundary_tolerance == 0.0 {
            return self.bbox.has_intersection(&other);
        }
        let extmin = self.extmin();
        let extmax = self.extmax();
        let t = self.boundary_tolerance;
        let expanded = crate::bbox::BBox::new(2, &[[extmin.0 - t, extmin.1 - t, 0.0], [extmax.0 + t, extmax.1 + t, 0.0]]);
        expanded.has_intersection(&other)
    }
}

#[derive(Debug, Clone)]
pub struct InvertedClippingPolygon2d {
    inner: ConcaveClip,
}

impl InvertedClippingPolygon2d {
    pub fn new(inner_polygon: Vec<P2>, outer_bounds: (P2, P2), abs_tol: f64) -> Result<Self, GeoError> {
        if !abs_tol.is_finite() || abs_tol < 0.0 { return Err(GeoError::Value); }
        let clip = {
            let mut v = inner_polygon.clone();
            // validate points
            for p in &v { if !p.0.is_finite() || !p.1.is_finite() { return Err(GeoError::Value); } }
            // outer bounds validation
            let (extmin, extmax) = outer_bounds;
            if !extmin.0.is_finite() || !extmin.1.is_finite() || !extmax.0.is_finite() || !extmax.1.is_finite() { return Err(GeoError::Value); }
            if extmin.0 >= extmax.0 || extmin.1 >= extmax.1 { return Err(GeoError::Value); }
            make_inverted_polygon(&v, extmin, extmax, abs_tol)?
        };
        // Python: _clipping_polygon is the closed inverted polygon; local uses open_clip.
        let mut open_clip = clip.clone();
        if open_clip.len() > 1 && v2_isclose(open_clip[0], *open_clip.last().unwrap(), 0.0, dedupe_tolerance(&open_clip)) {
            open_clip.pop();
        }
        let space = LocalSpace::from_points(&clip);
        let local: Vec<P2> = open_clip.iter().map(|v| space.to_local(*v)).collect();
        let local_topology_tol = local_topology_tolerance(&local);
        let (extmin, extmax) = outer_bounds;
        let boundary_tolerance = if abs_tol == TOLERANCE { 0.0 } else { abs_tol };
        let inner = ConcaveClip { poly: clip, abs_tol, boundary_tolerance, space, local_poly: local, local_topology_tol, bbox_override: Some(((extmin.0, extmin.1),(extmax.0, extmax.1))) };
        Ok(Self { inner })
    }

    pub fn is_inside(&self, point: P2) -> Result<bool, MathError> { self.inner.is_inside(point) }
    pub fn clip_line(&self, start: P2, end: P2) -> Result<Vec<(P2, P2)>, MathError> { self.inner.clip_line(start, end) }
    pub fn clip_polyline(&self, polyline: &[P2]) -> Result<Vec<Vec<P2>>, MathError> { self.inner.clip_polyline(polyline) }
    pub fn clip_polygon(&self, polygon: &[P2]) -> Result<Vec<Vec<P2>>, GeoError> { self.inner.clip_polygon(polygon) }
}


// ================= Part 1 helpers =================

#[derive(Debug, Clone, Copy)]
pub struct LocalSpace { pub ox: f64, pub oy: f64 }

impl LocalSpace {
    pub fn from_points(points: &[P2]) -> Self {
        if points.is_empty() { return Self { ox: 0.0, oy: 0.0 }; }
        let mut min_x = points[0].0; let mut max_x = points[0].0;
        let mut min_y = points[0].1; let mut max_y = points[0].1;
        for p in &points[1..] {
            if p.0 < min_x { min_x = p.0; } else if p.0 > max_x { max_x = p.0; }
            if p.1 < min_y { min_y = p.1; } else if p.1 > max_y { max_y = p.1; }
        }
        let first = points[0];
        let ox = if min_x <= 0.0 && 0.0 <= max_x { 0.0 } else { first.0 };
        let oy = if min_y <= 0.0 && 0.0 <= max_y { 0.0 } else { first.1 };
        Self { ox, oy }
    }
    pub fn to_local(&self, p: P2) -> P2 { (p.0 - self.ox, p.1 - self.oy) }
    pub fn to_world(&self, p: P2) -> P2 { (p.0 + self.ox, p.1 + self.oy) }
}

#[derive(Debug, Clone, Copy)]
pub struct LocalLine { pub ux: f64, pub uy: f64, pub nx: f64, pub ny: f64, pub c: f64 }

impl LocalLine {
    pub fn from_points(start: P2, end: P2) -> Option<Self> {
        let dx = end.0 - start.0; let dy = end.1 - start.1;
        let length = crate::constructions::py_hypot(&[dx, dy]);
        if length == 0.0 { return None; }
        let ux = dx / length; let uy = dy / length;
        let nx = -uy; let ny = ux;
        let start_norm = start.0.abs().max(start.1.abs());
        let end_norm = end.0.abs().max(end.1.abs());
        let anchor = if start_norm <= end_norm { start } else { end };
        let c = nx * anchor.0 + ny * anchor.1;
        Some(Self { ux, uy, nx, ny, c })
    }
    pub fn parameter(&self, p: P2) -> f64 { self.ux * p.0 + self.uy * p.1 }
    pub fn point(&self, t: f64) -> P2 { (self.nx * self.c + self.ux * t, self.ny * self.c + self.uy * t) }
    pub fn signed_distance(&self, p: P2) -> f64 { self.nx * p.0 + self.ny * p.1 - self.c }
}

#[derive(Debug, Clone)]
pub struct LineFrame { pub space: LocalSpace, pub line: Option<LocalLine>, pub s_start: f64, pub s_end: f64 }

impl LineFrame {
    pub fn new(start: P2, end: P2, extra: &[P2]) -> Self {
        let space = if !extra.is_empty() { LocalSpace::from_points(extra) } else { LocalSpace::from_points(&[start, end]) };
        let ls = space.to_local(start); let le = space.to_local(end);
        let line = LocalLine::from_points(ls, le);
        let (s_start, s_end) = match line { Some(l) => (l.parameter(ls), l.parameter(le)), None => (0.0, 0.0) };
        Self { space, line, s_start, s_end }
    }
    pub fn signed_distance_local(&self, lp: P2) -> Result<f64, GeoError> {
        match self.line { Some(l) => Ok(l.signed_distance(lp)), None => Err(GeoError::ZeroDivision) }
    }
}

// ---------- missing helpers ----------
fn v2_isclose(a: P2, b: P2, rel_tol: f64, abs_tol: f64) -> bool {
    (a.0-b.0).abs() <= (rel_tol*a.0).abs().max((rel_tol*b.0).abs()) + abs_tol
        && (a.1-b.1).abs() <= (rel_tol*a.1).abs().max((rel_tol*b.1).abs()) + abs_tol
}

fn dedupe_consecutive(points: &[P2], abs_tol: f64) -> Vec<P2> {
    if points.is_empty() { return vec![]; }
    let mut result = vec![points[0]];
    for point in &points[1..] {
        if !v2_isclose(*result.last().unwrap(), *point, 0.0, abs_tol) {
            result.push(*point);
        }
    }
    if result.len() > 1 && v2_isclose(result[0], *result.last().unwrap(), 0.0, abs_tol) {
        result.pop();
    }
    result
}

fn dedupe_tolerance(points: &[P2]) -> f64 {
    if points.is_empty() { return 1e-10; }
    let mut min_x = points[0].0; let mut max_x = points[0].0;
    let mut min_y = points[0].1; let mut max_y = points[0].1;
    for p in &points[1..] {
        if p.0 < min_x { min_x = p.0; } else if p.0 > max_x { max_x = p.0; }
        if p.1 < min_y { min_y = p.1; } else if p.1 > max_y { max_y = p.1; }
    }
    let mut spans: Vec<f64> = vec![];
    if max_x - min_x > 0.0 { spans.push(max_x - min_x); }
    if max_y - min_y > 0.0 { spans.push(max_y - min_y); }
    if spans.is_empty() { return 1e-10; }
    spans.iter().cloned().fold(f64::INFINITY, f64::min) * 1e-10
}

fn area2(points: &[P2]) -> f64 {
    if points.len() < 3 { return 0.0; }
    let origin = points[0];
    let mut x1 = 0.0; let mut y1 = 0.0; let mut area2 = 0.0;
    for point in &points[1..] {
        let x2 = point.0 - origin.0;
        let y2 = point.1 - origin.1;
        area2 += x1 * y2 - y1 * x2;
        x1 = x2; y1 = y2;
    }
    area2
}

fn area_scale(points: &[P2]) -> f64 {
    if points.is_empty() { return 0.0; }
    let origin = points[0];
    let mut max_x: f64 = 0.0; let mut max_y: f64 = 0.0;
    for p in points {
        max_x = max_x.max((p.0 - origin.0).abs() as f64);
        max_y = max_y.max((p.1 - origin.1).abs() as f64);
    }
    max_x * max_y
}

fn zero_area(points: &[P2]) -> bool {
    if points.len() < 3 { return true; }
    let scale = area_scale(points);
    if scale == 0.0 { return true; }
    area2(points).abs() <= 8.0 * 2.220446049250313e-16 * points.len() as f64 * scale
}

pub(crate) fn local_topology_tolerance(points: &[P2]) -> f64 {
    if points.is_empty() { return 1e-10; }
    let mut min_x = points[0].0; let mut max_x = points[0].0;
    let mut min_y = points[0].1; let mut max_y = points[0].1;
    for p in &points[1..] {
        if p.0 < min_x { min_x = p.0; } else if p.0 > max_x { max_x = p.0; }
        if p.1 < min_y { min_y = p.1; } else if p.1 > max_y { max_y = p.1; }
    }
    let span = (max_x - min_x).max(max_y - min_y);
    if span > 0.0 { 1e-10 * span } else { 1e-10 }
}

fn edge_distances(edge: (f64,f64,f64,f64), p0: P2, p1: P2, tolerance: f64) -> (f64, f64, f64) {
    let (ax, ay, ux, uy) = edge;
    let rx0 = p0.0 - ax; let ry0 = p0.1 - ay;
    let rx1 = p1.0 - ax; let ry1 = p1.1 - ay;
    let d0 = ux * ry0 - uy * rx0;
    let d1 = ux * ry1 - uy * rx1;
    (d0, d1, tolerance)
}

fn inside_half_plane(distance: f64, tolerance: f64) -> bool {
    distance >= -tolerance
}

fn intersection_from_distances(p0: P2, p1: P2, d0: f64, d1: f64) -> Option<P2> {
    if d0.abs() <= d1.abs() {
        let denom = d0 - d1;
        if denom == 0.0 { return None; }
        // lerp_point
        let t = d0 / denom;
        if t <= 0.0 { return Some(p0); }
        if t >= 1.0 { return Some(p1); }
        if t <= 0.5 {
            return Some((lerp_scalar_clamped(p0.0, p1.0, t), lerp_scalar_clamped(p0.1, p1.1, t)));
        }
        let w = 1.0 - t;
        return Some((lerp_scalar_clamped(p1.0, p0.0, w), lerp_scalar_clamped(p1.1, p0.1, w)));
    } else {
        let denom = d1 - d0;
        if denom == 0.0 { return None; }
        let t = d1 / denom;
        if t <= 0.0 { return Some(p1); }
        if t >= 1.0 { return Some(p0); }
        if t <= 0.5 {
            return Some((lerp_scalar_clamped(p1.0, p0.0, t), lerp_scalar_clamped(p1.1, p0.1, t)));
        }
        let w = 1.0 - t;
        return Some((lerp_scalar_clamped(p0.0, p1.0, w), lerp_scalar_clamped(p0.1, p1.1, w)));
    }
}

fn lerp_scalar_clamped(a: f64, b: f64, t: f64) -> f64 {
    let t = t.min(1.0).max(0.0);
    let result = a + (b - a) * t;
    let (lower, upper) = if a <= b { (a, b) } else { (b, a) };
    result.min(upper).max(lower)
}

pub fn clip_polyline_with<F>(polyline: &[P2], abs_tol: f64, mut clip_line: F) -> Vec<Vec<P2>>
where F: FnMut(P2, P2) -> Vec<(P2, P2)>
{
    if polyline.len() < 2 { return vec![]; }
    let mut result: Vec<P2> = vec![];
    let mut parts: Vec<Vec<P2>> = vec![];
    let mut next_start = polyline[0];
    for end in &polyline[1..] {
        let start = next_start;
        next_start = *end;
        for (clip_start, clip_end) in clip_line(start, *end) {
            if !result.is_empty() {
                if close(*result.last().unwrap(), clip_start, abs_tol) {
                    result.push(clip_end);
                    continue;
                }
                parts.push(std::mem::take(&mut result));
            }
            result = vec![clip_start, clip_end];
        }
    }
    if !result.is_empty() { parts.push(result); }
    parts
}

#[derive(Debug, Clone)]
pub struct ConcaveClip {
    pub(crate) poly: Vec<P2>,
    pub(crate) abs_tol: f64,
    pub(crate) boundary_tolerance: f64,
    pub(crate) space: LocalSpace,
    pub(crate) local_poly: Vec<P2>,
    pub(crate) local_topology_tol: f64,
    pub(crate) bbox_override: Option<(P2, P2)>,
}
impl ConcaveClip {
    pub fn new(vertices: Vec<P2>, abs_tol: f64) -> Result<ConcaveClip, GeoError> {
        if !abs_tol.is_finite() || abs_tol < 0.0 { return Err(GeoError::Value); }
        let (clip, space, local) = normalize_clipping_polygon(&vertices, abs_tol, "clipping polygon", None)?;
        let local_topology_tol = local_topology_tolerance(&local);
        let boundary_tolerance = if abs_tol == TOLERANCE { 0.0 } else { abs_tol };
        Ok(ConcaveClip { poly: clip, abs_tol, boundary_tolerance, space, local_poly: local, local_topology_tol, bbox_override: None })
    }

    pub(crate) fn bb(&self) -> (P2, P2) {
        self.bbox_override.unwrap_or_else(|| Self::bbox_of(&self.poly))
    }

    pub(crate) fn bbox_of(points: &[P2]) -> (P2, P2) {
        let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
        for p in points {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        (lo, hi)
    }

    pub(crate) fn bbox_has_data(b: &(P2, P2)) -> bool {
        b.0.0.is_finite()
    }

    fn bbox_inside(b: &(P2, P2), p: P2) -> bool {
        b.0.0 <= p.0 && p.0 <= b.1.0 && b.0.1 <= p.1 && p.1 <= b.1.1
    }

    fn bbox_overlap(a: &(P2, P2), b: &(P2, P2)) -> bool {
        !(a.0.0 > b.1.0 || a.1.0 < b.0.0 || a.0.1 > b.1.1 || a.1.1 < b.0.1)
    }

    pub(crate) fn bbox_intersects(a: &(P2, P2), b: &(P2, P2)) -> bool {
        !(a.0.0 >= b.1.0 || a.1.0 <= b.0.0 || a.0.1 >= b.1.1 || a.1.1 <= b.0.1)
    }

    /// Mirrors `is_inside` (bbox gate + point-in-polygon).
    pub fn is_inside(&self, point: P2) -> Result<bool, MathError> {
        if !point.0.is_finite() || !point.1.is_finite() { return Err(MathError::Value); }
        let bb = self.bb();
        if !Self::bbox_contains(&bb, point, self.abs_tol) {
            return Ok(false);
        }
        Ok(self.is_inside_local(self.space.to_local(point))?)
    }

    fn bbox_contains(bb: &(P2,P2), p: P2, abs_tol: f64) -> bool {
        p.0 >= bb.0.0 - abs_tol && p.0 <= bb.1.0 + abs_tol && p.1 >= bb.0.1 - abs_tol && p.1 <= bb.1.1 + abs_tol
    }
    fn bbox_overlaps_tol(a: &(P2,P2), b: &(P2,P2), abs_tol: f64) -> bool {
        !(a.0.0 > b.1.0 + abs_tol || a.1.0 + abs_tol < b.0.0 || a.0.1 > b.1.1 + abs_tol || a.1.1 + abs_tol < b.0.1)
    }
    fn is_inside_local(&self, local_point: P2) -> Result<bool, MathError> {
        Ok(is_point_in_polygon_2d(local_point, &self.local_poly, self.abs_tol)? >= 0)
    }
    fn tolerant_line_segments(&self, p0: P2, p1: P2, local_start: P2, local_end: P2) -> Result<Vec<(P2,P2)>, MathError> {
        let line = LocalLine::from_points(local_start, local_end);
        let Some(line) = line else {
            if self.is_inside_local(local_start)? { return Ok(vec![(p0,p1)]); }
            return Ok(vec![]);
        };
        let s_start = line.parameter(local_start);
        let s_end = line.parameter(local_end);
        if !(s_start < s_end) {
            if self.is_inside_local(local_start)? { return Ok(vec![(p0,p1)]); }
            return Ok(vec![]);
        }
        let tolerance = self.abs_tol;
        let mut candidates = vec![s_start, s_end];
        let polygon = &self.local_poly;
        let size = polygon.len();
        let mut add_candidate = |value: f64| { if value > s_start && value < s_end { candidates.push(value); } };
        for &vertex in polygon {
            add_candidate(line.parameter(vertex));
            let distance = line.signed_distance(vertex);
            if distance.abs() <= tolerance {
                let offset_sq = tolerance * tolerance - distance * distance;
                let offset = offset_sq.max(0.0).sqrt();
                let center = line.parameter(vertex);
                add_candidate(center - offset);
                add_candidate(center + offset);
            }
        }
        for index in 0..size {
            let start = polygon[index];
            let end = polygon[(index + 1) % size];
            let edge_dx = end.0 - start.0;
            let edge_dy = end.1 - start.1;
            let edge_length = crate::constructions::py_hypot(&[edge_dx, edge_dy]);
            if edge_length == 0.0 { continue; }
            let edge_ux = edge_dx / edge_length;
            let edge_uy = edge_dy / edge_length;
            let edge_nx = -edge_uy;
            let edge_ny = edge_ux;
            let denominator = line.nx * edge_ux + line.ny * edge_uy;
            if denominator.abs() <= 1e-10 { continue; }
            for sign in [-1.0f64, 1.0f64] {
                let offset = tolerance * sign;
                let offset_x = start.0 + edge_nx * offset;
                let offset_y = start.1 + edge_ny * offset;
                let numerator = line.nx * offset_x + line.ny * offset_y;
                let along = (line.c - numerator) / denominator;
                if !(-tolerance <= along && along <= edge_length + tolerance) { continue; }
                let point_x = offset_x + edge_ux * along;
                let point_y = offset_y + edge_uy * along;
                add_candidate(line.parameter((point_x, point_y)));
            }
        }
        candidates.sort_by(|a, b| a.partial_cmp(b).unwrap_or_else(|| a.total_cmp(b)));
        let mut intervals: Vec<(f64,f64)> = vec![];
        let mut interval_start: Option<f64> = None;
        let mut interval_end = 0.0f64;
        for i in 0..(candidates.len().saturating_sub(1)) {
            let low = candidates[i];
            let high = candidates[i+1];
            if high <= low { continue; }
            let midpoint_s = low * 0.5 + high * 0.5;
            let midpoint = line.point(midpoint_s);
            if self.is_inside_local(midpoint)? {
                if interval_start.is_none() { interval_start = Some(low); }
                interval_end = high;
            } else if let Some(st) = interval_start {
                intervals.push((st, interval_end));
                interval_start = None;
            }
        }
        if let Some(st) = interval_start { intervals.push((st, interval_end)); }
        let mut segments = vec![];
        for (st, en) in intervals {
            let start_point = if st == s_start { p0 } else { self.space.to_world(line.point(st)) };
            let end_point = if en == s_end { p1 } else { self.space.to_world(line.point(en)) };
            segments.push((start_point, end_point));
        }
        Ok(segments)
    }

    /// Mirrors `clip_line`.
    pub fn clip_line(&self, start: P2, end: P2) -> Result<Vec<(P2, P2)>, MathError> {
        for p in [start,end] { if !p.0.is_finite() || !p.1.is_finite() { return Err(MathError::Value); } }
        let p0 = start; let p1 = end;
        let bb = self.bb();
        let line_box = Self::bbox_of(&[p0,p1]);
        if !Self::bbox_overlaps_tol(&bb, &line_box, self.abs_tol) { return Ok(vec![]); }
        if p0 == p1 { if self.is_inside(p0)? { return Ok(vec![(p0,p1)]); } return Ok(vec![]); }
        let local_start = self.space.to_local(p0);
        let local_end = self.space.to_local(p1);
        if local_start == local_end { if self.is_inside_local(local_start)? { return Ok(vec![(p0,p1)]); } return Ok(vec![]); }
        if self.boundary_tolerance > 0.0 { return self.tolerant_line_segments(p0,p1,local_start,local_end); }
        let local_intersections = polygon_line_intersections_validated(&self.local_poly, (local_start, local_end), self.abs_tol);
        let mut intersections: Vec<P2> = local_intersections.into_iter().map(|p| self.space.to_world(p)).collect();
        let start_inside = self.is_inside_local(local_start)?;
        if intersections.is_empty() { if start_inside { return Ok(vec![(p0, p1)]); } return Ok(vec![]); }
        let end_inside = self.is_inside_local(local_end)?;
        let topology_tolerance = self.local_topology_tol;
        if end_inside && !close(*intersections.last().unwrap(), p1, topology_tolerance) { intersections.push(p1); }
        if start_inside && !close(intersections[0], p0, topology_tolerance) { intersections.insert(0, p0); }
        if intersections.len() > 1 && close(intersections[0], intersections[1], topology_tolerance) { intersections.remove(0); }
        let n = intersections.len();
        if n > 1 && close(intersections[n - 1], intersections[n - 2], topology_tolerance) { intersections.pop(); }
        if has_collinear_edge_validated(&self.local_poly, local_start, local_end, topology_tolerance)? {
            let mut segments = vec![];
            for w in intersections.windows(2) {
                let (a, b) = (w[0], w[1]);
                if close(a, b, topology_tolerance) { continue; }
                let midpoint = lerp(a, b, 0.5);
                if self.is_inside(midpoint)? { segments.push((a, b)); }
            }
            return Ok(segments);
        }
        let mut segments = vec![];
        for w in intersections.chunks(2) { if w.len() == 2 { if close(w[0], w[1], topology_tolerance) { continue; } segments.push((w[0], w[1])); } }
        Ok(segments)
    }

    /// Mirrors `clip_polyline`.
    pub fn clip_polyline(&self, polyline: &[P2]) -> Result<Vec<Vec<P2>>, MathError> {
        for p in polyline { if !p.0.is_finite() || !p.1.is_finite() { return Err(MathError::Value); } }
        if polyline.len() < 2 { return Ok(vec![]); }
        let merge_tolerance = self.abs_tol.min(local_topology_tolerance(polyline));
        let mut result: Vec<P2> = vec![];
        let mut parts: Vec<Vec<P2>> = vec![];
        let mut next_start = polyline[0];
        for end in &polyline[1..] {
            let start_pt = next_start;
            next_start = *end;
            for (clip_start, clip_end) in self.clip_line(start_pt, *end)? {
                if !result.is_empty() {
                    if close(*result.last().unwrap(), clip_start, merge_tolerance) {
                        result.push(clip_end);
                        continue;
                    }
                    parts.push(std::mem::take(&mut result));
                }
                result = vec![clip_start, clip_end];
            }
        }
        if !result.is_empty() { parts.push(result); }
        Ok(parts)
    }

    pub fn clip_polygon(&self, polygon: &[P2]) -> Result<Vec<Vec<P2>>, GeoError> {
        for p in polygon { if !p.0.is_finite() || !p.1.is_finite() { return Err(GeoError::Value); } }
        let mut vertices = polygon.to_vec();
        let closing_tolerance = dedupe_tolerance(&vertices);
        if vertices.len() > 1 && close(vertices[0], *vertices.last().unwrap(), closing_tolerance) {
            vertices.pop();
        }
        if vertices.len() < 3 { return Ok(vec![]); }
        if zero_area(&vertices) { return Ok(vec![]); }
        let polygon_box = Self::bbox_of(&vertices);
        let bb = self.bb();
        if !Self::bbox_overlaps_tol(&bb, &polygon_box, self.abs_tol) { return Ok(vec![]); }
        let result = crate::greiner::gh_intersection_unchecked(&self.poly, &vertices)?;
        if result.is_empty() {
            let clip = &self.poly;
            let is_inside = {
                let mut all_inside = true;
                for &v in &vertices {
                    if !self.is_inside(v)? { all_inside = false; break; }
                }
                all_inside
            };
            let mut is_covering = true;
            for &v in clip {
                if crate::greiner::is_inside_polygon_points(v, &vertices)? < 0 { is_covering = false; break; }
            }
            let clip_area = area2(clip);
            let subject_area = area2(&vertices);
            let mut is_covering = is_covering;
            if is_inside && is_covering {
                is_covering = clip_area.abs() < subject_area.abs();
            }
            if is_covering {
                let mut clipped = clip.clone();
                if clipped.len() > 1 && clipped[0] == *clipped.last().unwrap() {
                    clipped.pop();
                }
                if (clip_area > 0.0) != (subject_area > 0.0) {
                    clipped.reverse();
                }
                return Ok(vec![clipped]);
            }
            if is_inside {
                return Ok(vec![vertices]);
            }
            return Ok(vec![]);
        }
        Ok(result)
    }
}


fn has_collinear_edge_validated(polygon: &[P2], start: P2, end: P2, abs_tol: f64) -> Result<bool, MathError> {
    if polygon.is_empty() { return Ok(false); }
    let frame = LineFrame::new(start, end, polygon);
    let Some(ref line) = frame.line else { return Err(MathError::ZeroDivision); };
    let mut a = *polygon.last().unwrap();
    let mut rel_a = relation_local_val(line, frame.space.to_local(a), abs_tol);
    for &b in polygon {
        let rel_b = relation_local_val(line, frame.space.to_local(b), abs_tol);
        if rel_a == 0 && rel_b == 0 { return Ok(true); }
        a = b;
        rel_a = rel_b;
    }
    Ok(false)
}

pub fn has_collinear_edge(polygon: &[P2], start: P2, end: P2) -> Result<bool, GeoError> {
    for p in polygon { if !p.0.is_finite() || !p.1.is_finite() { return Err(GeoError::Value); } }
    for p in [start,end] { if !p.0.is_finite() || !p.1.is_finite() { return Err(GeoError::Value); } }
    Ok(has_collinear_edge_validated(polygon, start, end, TOLERANCE)?)
}

/// Mirrors `ConcaveClippingPolygon2d` (bbox-gated).

pub fn polygon_line_intersections_validated(polygon: &[P2], line: (P2, P2), abs_tol: f64) -> Vec<P2> {
    let (start, end) = line;
    if start == end { return vec![]; }
    let size = polygon.len();
    if size < 3 { return vec![]; }
    let frame = LineFrame::new(start, end, polygon);
    let Some(ref local_line) = frame.line else { return vec![]; };
    let local_line = local_line.clone();
    let local_poly: Vec<P2> = polygon.iter().map(|p| frame.space.to_local(*p)).collect();
    // span
    let mut min_x = local_poly[0].0; let mut max_x = local_poly[0].0;
    let mut min_y = local_poly[0].1; let mut max_y = local_poly[0].1;
    for lp in &local_poly[1..] {
        if lp.0 < min_x { min_x = lp.0; } else if lp.0 > max_x { max_x = lp.0; }
        if lp.1 < min_y { min_y = lp.1; } else if lp.1 > max_y { max_y = lp.1; }
    }
    let span = (max_x - min_x).max(max_y - min_y);
    let topology_tol = if span > 0.0 { TOLERANCE * span } else { TOLERANCE };
    let s_min = frame.s_start.min(frame.s_end);
    let s_max = frame.s_start.max(frame.s_end);
    let mut intersections: Vec<(f64, P2)> = vec![];
    for index in 0..size {
        let local_a = local_poly[(index + size - 1) % size];
        let local_b = local_poly[index];
        let va = local_line.signed_distance(local_a);
        let vb = local_line.signed_distance(local_b);
        let edge_dx = local_b.0 - local_a.0;
        let edge_dy = local_b.1 - local_a.1;
        let edge_length = crate::constructions::py_hypot(&[edge_dx, edge_dy]);
        if edge_length == 0.0 { continue; }
        if (vb - va).abs() <= TOLERANCE * edge_length { continue; }
        let denominator = va - vb;
        if denominator == 0.0 { continue; }
        let us = va / denominator;
        if !(0.0 <= us && us <= 1.0) { continue; }
        let edge_nx = -edge_dy / edge_length;
        let edge_ny = edge_dx / edge_length;
        let edge_constant = edge_nx * local_a.0 + edge_ny * local_a.1;
        let determinant = local_line.nx * edge_ny - local_line.ny * edge_nx;
        if determinant == 0.0 { continue; }
        let ip_local = (
            (local_line.c * edge_ny - local_line.ny * edge_constant) / determinant,
            (local_line.nx * edge_constant - local_line.c * edge_nx) / determinant,
        );
        let line_parameter = local_line.parameter(ip_local);
        if !(s_min <= line_parameter && line_parameter <= s_max) { continue; }
        let ip = frame.space.to_world(ip_local);
        if us <= TOLERANCE {
            let a_prev_local = local_poly[(index + size - 2) % size];
            let rel_prev = relation_local_val(&local_line, a_prev_local, topology_tol);
            let rel_next = relation_local_val(&local_line, local_b, topology_tol);
            if rel_prev == rel_next { continue; }
        } else if us >= 1.0 - TOLERANCE {
            let b_next_local = local_poly[(index + 1) % size];
            let rel_prev = relation_local_val(&local_line, local_a, topology_tol);
            let rel_next = relation_local_val(&local_line, b_next_local, topology_tol);
            if rel_prev == rel_next { continue; }
        }
        intersections.push((line_parameter, ip));
    }
    intersections.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or_else(|| a.0.total_cmp(&b.0)));
    intersections.into_iter().map(|(_,p)| p).collect()
}

fn relation_local_val(line: &LocalLine, lp: P2, tol: f64) -> i32 {
    let v = line.signed_distance(lp);
    if v.abs() <= tol { 0 } else if v < 0.0 { 1 } else { -1 }
}

pub fn polygon_line_intersections(polygon: &[P2], line: (P2, P2), abs_tol: f64) -> Vec<P2> {
    let (start, end) = line;
    let size = polygon.len();
    let mut out = vec![];
    for index in 0..size {
        let a = polygon[(index + size - 1) % size];
        let b = polygon[index];
        let ip = match crate::construct::intersection_line_line_2d([a, b], [line.0, line.1], false, abs_tol) {
            Some(p) => p,
            None => continue,
        };
        if close(ip, a, abs_tol) {
            let a_prev = polygon[(index + size - 2) % size];
            let r1 = point_to_line_relation(a_prev, start, end, abs_tol);
            let r2 = point_to_line_relation(b, start, end, abs_tol);
            if r1 == r2 {
                continue;
            }
        } else if close(ip, b, abs_tol) {
            let b_next = polygon[(index + 1) % size];
            let r1 = point_to_line_relation(a, start, end, abs_tol);
            let r2 = point_to_line_relation(b_next, start, end, abs_tol);
            if r1 == r2 {
                continue;
            }
        }
        out.push(ip);
    }
    // Oracle: `sort(key=distance from start)` — stable sort.
    let mut keyed: Vec<(usize, P2)> = out.into_iter().enumerate().collect();
    keyed.sort_by(|(i, a), (j, b)| {
        dist(*a, start)
            .partial_cmp(&dist(*b, start))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| i.cmp(j))
    });
    keyed.into_iter().map(|(_, p)| p).collect()
}


fn lerp_scalar(a: f64, b: f64, t: f64) -> f64 {
    if t <= 0.0 { return a; }
    if t >= 1.0 { return b; }
    a + (b - a) * t
}

fn clamp_coordinate(value: f64, a: f64, b: f64) -> f64 {
    let (lower, upper) = if a <= b { (a, b) } else { (b, a) };
    value.min(upper).max(lower)
}

fn clip_intersection_coordinate(start: f64, end: f64, boundary: f64, other_start: f64, other_end: f64) -> Option<f64> {
    let (base_t, other_t, base_v, other_v) = if (boundary - start).abs() <= (boundary - end).abs() {
        (start, end, other_start, other_end)
    } else {
        (end, start, other_end, other_start)
    };
    let dt = other_t - base_t;
    if dt == 0.0 { return None; }
    let weight = (boundary - base_t) / dt;
    let result = lerp_scalar(base_v, other_v, weight);
    Some(clamp_coordinate(result, other_start, other_end))
}

#[derive(Debug, Clone, Copy)]
pub struct CohenSutherland {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

const LEFT: i64 = 1;
const RIGHT: i64 = 2;
const BOTTOM: i64 = 4;
const TOP: i64 = 8;

impl CohenSutherland {
    pub fn new(p0: P2, p1: P2) -> Self {
        Self {
            x_min: p0.0.min(p1.0),
            x_max: p0.0.max(p1.0),
            y_min: p0.1.min(p1.1),
            y_max: p0.1.max(p1.1),
        }
    }

    fn encode(&self, x: f64, y: f64) -> i64 {
        let mut code = 0;
        if x < self.x_min {
            code |= LEFT;
        } else if x > self.x_max {
            code |= RIGHT;
        }
        if y < self.y_min {
            code |= BOTTOM;
        } else if y > self.y_max {
            code |= TOP;
        }
        code
    }

    /// Mirrors `clip_line` (returns 0 or 1 segment).
    pub fn clip_line(&self, p0: P2, p1: P2) -> Vec<(P2, P2)> {
        let ((mut x0, mut y0), (mut x1, mut y1)) = (p0, p1);
        let (mut code0, mut code1) = (self.encode(x0, y0), self.encode(x1, y1));
        loop {
            if code0 | code1 == 0 {
                return vec![((x0, y0), (x1, y1))];
            }
            if code0 & code1 != 0 {
                return vec![];
            }
            // Oracle: `code1 if code1 > code0 else code0`.
            let code = if code1 > code0 { code1 } else { code0 };
            let (x, y);
            if code & (TOP | BOTTOM) != 0 {
                let yb = if code & TOP != 0 { self.y_max } else { self.y_min };
                let Some(xi) = clip_intersection_coordinate(y0, y1, yb, x0, x1) else { return vec![]; };
                x = xi;
                y = yb;
            } else {
                let xb = if code & RIGHT != 0 { self.x_max } else { self.x_min };
                let Some(yi) = clip_intersection_coordinate(x0, x1, xb, y0, y1) else { return vec![]; };
                x = xb;
                y = yi;
            }
            if code == code0 {
                x0 = x;
                y0 = y;
                code0 = self.encode(x0, y0);
            } else {
                x1 = x;
                y1 = y;
                code1 = self.encode(x1, y1);
            }
        }
    }
}

