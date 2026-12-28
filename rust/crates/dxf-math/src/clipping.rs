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

/// `Vec2.isclose(other, abs_tol=abs_tol)`: the default `rel_tol` (1e-9) applies too.
fn close(a: P2, b: P2, abs_tol: f64) -> bool {
    const REL_TOL: f64 = 1e-9;
    let c = |x: f64, y: f64| {
        let diff = (y - x).abs();
        diff <= (REL_TOL * y).abs() || diff <= (REL_TOL * x).abs() || diff <= abs_tol
    };
    c(a.0, b.0) && c(a.1, b.1)
}

fn lerp(a: P2, b: P2, f: f64) -> P2 {
    (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
}

fn dist(a: P2, b: P2) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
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

/// Mirrors `ConvexClippingPolygon2d` (stores CCW-wound polygon when asked).
#[derive(Debug, Clone)]
pub struct ConvexClip {
    poly: Vec<P2>,
    abs_tol: f64,
}

impl ConvexClip {
    pub fn new(vertices: Vec<P2>, ccw_check: bool, abs_tol: f64) -> Result<ConvexClip, GeoError> {
        let mut clip = normalize_clip(vertices, abs_tol)?;
        if ccw_check && crate::construct::has_clockwise_orientation(&clip).unwrap_or(false) {
            clip.reverse();
        }
        Ok(ConvexClip { poly: clip, abs_tol })
    }

    fn left_inside(&self, edge_start: P2, edge_end: P2, p: P2, strict: bool) -> bool {
        // Oracle: `>= 0.0` for lines, `> 0.0` for polygons.
        let v = (edge_end.0 - edge_start.0) * (p.1 - edge_start.1)
            - (edge_end.1 - edge_start.1) * (p.0 - edge_start.0);
        if strict {
            v > 0.0
        } else {
            v >= 0.0
        }
    }

    fn edge_ip(&self, edge_start: P2, edge_end: P2, clip_start: P2, clip_end: P2, default: P2) -> P2 {
        crate::construct::intersection_line_line_2d(
            [edge_start, edge_end],
            [clip_start, clip_end],
            true,
            self.abs_tol,
        )
        .unwrap_or(default)
    }

    /// Mirrors `clip_line` (Sutherland–Hodgman per edge, `>= 0` test).
    pub fn clip_line(&self, start: P2, end: P2) -> Vec<(P2, P2)> {
        let mut clip_start = *self.poly.last().unwrap();
        let (mut edge_start, mut edge_end) = (start, end);
        for clip_end in self.poly.iter().copied() {
            let ins = |p: P2| self.left_inside(clip_start, clip_end, p, false);
            if ins(edge_start) {
                if !ins(edge_end) {
                    edge_end = self.edge_ip(edge_start, edge_end, clip_start, clip_end, edge_end);
                }
            } else if ins(edge_end) {
                if !ins(edge_start) {
                    edge_start = self.edge_ip(edge_start, edge_end, clip_start, clip_end, edge_start);
                }
            } else {
                return vec![];
            }
            clip_start = clip_end;
        }
        vec![(edge_start, edge_end)]
    }

    /// Mirrors `clip_polygon` (strict `> 0` test, dedup of closed input).
    pub fn clip_polygon(&self, polygon: &[P2]) -> Vec<Vec<P2>> {
        let mut clip_start = *self.poly.last().unwrap();
        let mut clipped: Vec<P2> = polygon.to_vec();
        for clip_end in self.poly.iter().copied() {
            if clipped.is_empty() {
                break;
            }
            let mut vertices = clipped.clone();
            if vertices.len() > 1 && close(vertices[0], vertices[vertices.len() - 1], self.abs_tol) {
                vertices.pop();
            }
            clipped.clear();
            let mut edge_start = *vertices.last().unwrap();
            for edge_end in vertices {
                let ins = |p: P2| self.left_inside(clip_start, clip_end, p, true);
                if ins(edge_end) {
                    if !ins(edge_start) {
                        if let Some(ip) = crate::construct::intersection_line_line_2d(
                            [edge_start, edge_end],
                            [clip_start, clip_end],
                            true,
                            self.abs_tol,
                        ) {
                            clipped.push(ip);
                        }
                    }
                    clipped.push(edge_end);
                } else if ins(edge_start) {
                    if let Some(ip) = crate::construct::intersection_line_line_2d(
                        [edge_start, edge_end],
                        [clip_start, clip_end],
                        true,
                        self.abs_tol,
                    ) {
                        clipped.push(ip);
                    }
                }
                edge_start = edge_end;
            }
            clip_start = clip_end;
        }
        vec![clipped]
    }

    /// Mirrors `is_inside` (`is_point_in_polygon_2d >= 0`).
    pub fn is_inside(&self, point: P2) -> bool {
        is_point_in_polygon_2d(point, &self.poly, TOLERANCE) >= 0
    }

    /// Mirrors `clip_polyline` via the shared driver.
    pub fn clip_polyline(&self, polyline: &[P2]) -> Vec<Vec<P2>> {
        let tol = self.abs_tol;
        let poly = self.poly.clone();
        clip_polyline_with(polyline, tol, |s, e| {
            ConvexClip { poly: poly.clone(), abs_tol: tol }.clip_line(s, e)
        })
    }
}

/// Shared `_clip_polyline` driver over a line clipper.
pub fn clip_polyline_with(
    polyline: &[P2],
    abs_tol: f64,
    mut clip_line: impl FnMut(P2, P2) -> Vec<(P2, P2)>,
) -> Vec<Vec<P2>> {
    if polyline.len() < 2 {
        return vec![];
    }
    let mut result: Vec<P2> = vec![];
    let mut parts: Vec<Vec<P2>> = vec![];
    let mut next_start = polyline[0];
    for end in &polyline[1..] {
        let (start, end) = (next_start, *end);
        next_start = end;
        for (clip_start, clip_end) in clip_line(start, end) {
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
    if !result.is_empty() {
        parts.push(result);
    }
    parts
}

/// Mirrors Cohen–Sutherland line clipping.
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
            let (mut x, mut y) = (x0, y0);
            if code & TOP != 0 {
                x = x0 + (x1 - x0) * (self.y_max - y0) / (y1 - y0);
                y = self.y_max;
            } else if code & BOTTOM != 0 {
                x = x0 + (x1 - x0) * (self.y_min - y0) / (y1 - y0);
                y = self.y_min;
            } else if code & RIGHT != 0 {
                y = y0 + (y1 - y0) * (self.x_max - x0) / (x1 - x0);
                x = self.x_max;
            } else if code & LEFT != 0 {
                y = y0 + (y1 - y0) * (self.x_min - x0) / (x1 - x0);
                x = self.x_min;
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

/// Mirrors `polygon_line_intersections_2d` (ordered by distance from start).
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

/// Mirrors `has_collinear_edge`.
pub fn has_collinear_edge(polygon: &[P2], start: P2, end: P2) -> Result<bool, GeoError> {
    if start == end {
        return Err(GeoError::ZeroDivision);
    }
    if polygon.is_empty() {
        return Ok(false);
    }
    let mut a = *polygon.last().unwrap();
    let mut rel_a = point_to_line_relation(a, start, end, TOLERANCE);
    for b in polygon.iter().copied() {
        let rel_b = point_to_line_relation(b, start, end, TOLERANCE);
        if rel_a == 0 && rel_b == 0 {
            return Ok(true);
        }
        a = b;
        rel_a = rel_b;
    }
    Ok(false)
}

/// Mirrors `ConcaveClippingPolygon2d` (bbox-gated).
#[derive(Debug, Clone)]
pub struct ConcaveClip {
    pub(crate) poly: Vec<P2>,
    pub(crate) abs_tol: f64,
    pub(crate) bbox_override: Option<(P2, P2)>,
}

impl ConcaveClip {
    pub fn new(vertices: Vec<P2>, abs_tol: f64) -> Result<ConcaveClip, GeoError> {
        Ok(ConcaveClip { poly: normalize_clip(vertices, abs_tol)?, abs_tol, bbox_override: None })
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
    pub fn is_inside(&self, point: P2) -> bool {
        let bb = self.bb();
        if !Self::bbox_inside(&bb, point) {
            return false;
        }
        is_point_in_polygon_2d(point, &self.poly, self.abs_tol) >= 0
    }

    /// Mirrors `clip_line`.
    pub fn clip_line(&self, start: P2, end: P2) -> Vec<(P2, P2)> {
        let bb = self.bb();
        if !Self::bbox_overlap(&bb, &Self::bbox_of(&[start, end])) {
            return vec![];
        }
        let mut intersections = polygon_line_intersections(&self.poly, (start, end), TOLERANCE);
        let start_inside = is_point_in_polygon_2d(start, &self.poly, TOLERANCE) >= 0;
        if intersections.is_empty() {
            if start_inside {
                return vec![(start, end)];
            }
            return vec![];
        }
        let end_inside =
            is_point_in_polygon_2d(end, &self.poly, self.abs_tol) >= 0;
        if end_inside && !close(*intersections.last().unwrap(), end, self.abs_tol) {
            intersections.push(end);
        }
        if start_inside && !close(intersections[0], start, self.abs_tol) {
            intersections.insert(0, start);
        }
        if intersections.len() > 1
            && close(intersections[0], intersections[1], self.abs_tol)
        {
            intersections.remove(0);
        }
        if intersections.len() > 1 {
            let n = intersections.len();
            if close(intersections[n - 1], intersections[n - 2], self.abs_tol) {
                intersections.pop();
            }
        }
        if has_collinear_edge(&self.poly, start, end).unwrap_or(false) {
            let mut segments = vec![];
            for w in intersections.windows(2) {
                let (a, b) = (w[0], w[1]);
                if close(a, b, self.abs_tol) {
                    continue;
                }
                if is_point_in_polygon_2d(lerp(a, b, 0.5), &self.poly, self.abs_tol) >= 0 {
                    segments.push((a, b));
                }
            }
            return segments;
        }
        // Oracle: `take2` pairs (0,1) (2,3) ... — drops a trailing odd point.
        intersections
            .chunks(2)
            .filter_map(|w| if w.len() == 2 { Some((w[0], w[1])) } else { None })
            .collect()
    }

    /// Mirrors `clip_polyline` (segment stitching, not `_clip_polyline`).
    pub fn clip_polyline(&self, polyline: &[P2]) -> Vec<Vec<P2>> {
        let mut segments: Vec<Vec<P2>> = vec![];
        for w in polyline.windows(2) {
            for (a, b) in self.clip_line(w[0], w[1]) {
                if let Some(last) = segments.last_mut() {
                    if close(*last.last().unwrap(), a, self.abs_tol) {
                        last.push(b);
                        continue;
                    }
                }
                segments.push(vec![a, b]);
            }
        }
        segments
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
    if close(inner[0], *inner.last().unwrap(), abs_tol) {
        inner.pop();
    }
    if inner.len() <= 2 {
        return Err(GeoError::Value);
    }
    // bounds empty/degenerate check
    if extmin.0 >= extmax.0 || extmin.1 >= extmax.1 {
        return Err(GeoError::Value);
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

/// Greiner-Hormann `line_intersection` (excludes segment endpoints).
/// Returns `(point, us, uc)`; `None` when parallel or touching endpoints.
pub fn gh_line_intersection(s1: P2, s2: P2, c1: P2, c2: P2, tol: f64) -> Option<(P2, f64, f64)> {
    let den = (c2.1 - c1.1) * (s2.0 - s1.0) - (c2.0 - c1.0) * (s2.1 - s1.1);
    if den.abs() < tol {
        return None;
    }
    let us = ((c2.0 - c1.0) * (s1.1 - c1.1) - (c2.1 - c1.1) * (s1.0 - c1.0)) / den;
    let (lwr, upr) = (tol, 1.0 - tol);
    if !(lwr < us && us < upr) {
        return None;
    }
    let uc = ((s2.0 - s1.0) * (s1.1 - c1.1) - (s2.1 - s1.1) * (s1.0 - c1.0)) / den;
    if lwr < uc && uc < upr {
        return Some(((s1.0 + us * (s2.0 - s1.0), s1.1 + us * (s2.1 - s1.1)), us, uc));
    }
    None
}

#[derive(Debug, Clone)]
struct GhNode {
    vtx: P2,
    alpha: f64,
    intersect: bool,
    entry: bool,
    checked: bool,
    next: usize,
    prev: usize,
    neighbor: Option<usize>,
}

/// Arena-based doubly-linked circular vertex lists (index 0 of each
/// polygon is its `first`). Insertion order and traversal match the
/// oracle's linked-list walk exactly.
struct GhArena {
    nodes: Vec<GhNode>,
}

impl GhArena {
    fn add(&mut self, first: &mut Option<usize>, vtx: P2) -> usize {
        let id = self.nodes.len();
        self.nodes.push(GhNode {
            vtx,
            alpha: 0.0,
            intersect: false,
            entry: true,
            checked: false,
            next: id,
            prev: id,
            neighbor: None,
        });
        match *first {
            None => *first = Some(id),
            Some(f) => {
                let last = self.nodes[f].prev;
                self.nodes[id].next = f;
                self.nodes[id].prev = last;
                self.nodes[f].prev = id;
                self.nodes[last].next = id;
            }
        }
        id
    }

    fn next_non_intersect(&self, mut v: usize) -> usize {
        while self.nodes[v].intersect {
            v = self.nodes[v].next;
        }
        v
    }

    /// Oracle `GHPolygon.insert`: walk from `start` while
    /// `curr != end and curr.alpha < vertex.alpha`.
    fn insert_sorted(&mut self, vertex_id: usize, start: usize, end: usize) {
        let alpha = self.nodes[vertex_id].alpha;
        let mut curr = start;
        while curr != end && self.nodes[curr].alpha < alpha {
            curr = self.nodes[curr].next;
        }
        let prev = self.nodes[curr].prev;
        self.nodes[vertex_id].next = curr;
        self.nodes[vertex_id].prev = prev;
        self.nodes[prev].next = vertex_id;
        self.nodes[curr].prev = vertex_id;
    }

    fn iter_from(&self, first: usize) -> Vec<usize> {
        let mut out = vec![];
        let mut s = first;
        loop {
            out.push(s);
            s = self.nodes[s].next;
            if s == first {
                break;
            }
        }
        out
    }
}

/// Mirrors `GHPolygon` as an index into the shared arena.
#[derive(Debug, Clone, Copy)]
struct GhPoly {
    first: Option<usize>,
    max_x: f64,
}

impl GhPoly {
    fn points(&self, arena: &GhArena) -> Vec<P2> {
        match self.first {
            None => vec![],
            Some(f) => {
                let mut pts: Vec<P2> = arena.iter_from(f).iter().map(|id| arena.nodes[*id].vtx).collect();
                // Oracle closes the ring when ends are not close.
                if !pts.is_empty() && !(crate::ocs::py_isclose(pts[0].0, pts.last().unwrap().0, 1e-12) && crate::ocs::py_isclose(pts[0].1, pts.last().unwrap().1, 1e-12)) {
                    let first = pts[0];
                    pts.push(first);
                }
                pts
            }
        }
    }
}

fn gh_is_inside(vertex: P2, poly: &GhPoly, arena: &GhArena, abs_tol: f64) -> bool {
    is_point_in_polygon_2d(vertex, &poly.points(arena), abs_tol) >= 0
}

/// Greiner-Hormann boolean op over two polygons.
/// `s_entry`/`c_entry` select union/intersection/difference like the oracle.
pub(crate) fn gh_clip(p1: &[P2], p2: &[P2], s_entry: bool, c_entry: bool, abs_tol: f64) -> Vec<Vec<P2>> {
    let mut arena = GhArena { nodes: vec![] };
    let mut subj = GhPoly { first: None, max_x: 1e6 };
    let mut clip = GhPoly { first: None, max_x: 1e6 };
    for v in p1 {
        let id = arena.add(&mut subj.first, *v);
        subj.max_x = subj.max_x.max(v.0);
    }
    for v in p2 {
        let id = arena.add(&mut clip.first, *v);
        clip.max_x = clip.max_x.max(v.0);
    }
    let (Some(sf), Some(cf)) = (subj.first, clip.first) else {
        return vec![];
    };
    // Phase 1: find intersections.
    for sv in arena.iter_from(sf) {
        if arena.nodes[sv].intersect {
            continue;
        }
        for cv in arena.iter_from(cf) {
            if arena.nodes[cv].intersect {
                continue;
            }
            let sv_next = arena.next_non_intersect(arena.nodes[sv].next);
            let cv_next = arena.next_non_intersect(arena.nodes[cv].next);
            let r = gh_line_intersection(
                arena.nodes[sv].vtx,
                arena.nodes[sv_next].vtx,
                arena.nodes[cv].vtx,
                arena.nodes[cv_next].vtx,
                abs_tol,
            );
            let Some((ip, us, uc)) = r else {
                continue;
            };
            let sid = arena.nodes.len();
            arena.nodes.push(GhNode {
                vtx: ip,
                alpha: us,
                intersect: true,
                entry: false,
                checked: false,
                next: sid,
                prev: sid,
                neighbor: None,
            });
            let cid = arena.nodes.len();
            arena.nodes.push(GhNode {
                vtx: ip,
                alpha: uc,
                intersect: true,
                entry: false,
                checked: false,
                next: sid,
                prev: sid,
                neighbor: None,
            });
            arena.nodes[sid].neighbor = Some(cid);
            arena.nodes[cid].neighbor = Some(sid);
            arena.insert_sorted(sid, sv, sv_next);
            arena.insert_sorted(cid, cv, cv_next);
        }
    }
    // Phase 2: entry/exit flags.
    let mut se = s_entry ^ gh_is_inside(arena.nodes[sf].vtx, &clip, &arena, abs_tol);
    for sv in arena.iter_from(sf) {
        if arena.nodes[sv].intersect {
            arena.nodes[sv].entry = se;
            se = !se;
        }
    }
    let mut ce = c_entry ^ gh_is_inside(arena.nodes[cf].vtx, &subj, &arena, abs_tol);
    for cv in arena.iter_from(cf) {
        if arena.nodes[cv].intersect {
            arena.nodes[cv].entry = ce;
            ce = !ce;
        }
    }
    // Phase 3: walk clipped polygons.
    let mut out = vec![];
    loop {
        let start = arena.iter_from(sf).into_iter().find(|id| {
            let n = &arena.nodes[*id];
            n.intersect && !n.checked
        });
        let Some(mut current) = start else {
            break;
        };
        let mut clipped = vec![arena.nodes[current].vtx];
        loop {
            // set_checked with neighbor propagation.
            arena.nodes[current].checked = true;
            if let Some(nb) = arena.nodes[current].neighbor {
                if !arena.nodes[nb].checked {
                    arena.nodes[nb].checked = true;
                }
            }
            if arena.nodes[current].entry {
                loop {
                    current = arena.nodes[current].next;
                    clipped.push(arena.nodes[current].vtx);
                    if arena.nodes[current].intersect {
                        break;
                    }
                }
            } else {
                loop {
                    current = arena.nodes[current].prev;
                    clipped.push(arena.nodes[current].vtx);
                    if arena.nodes[current].intersect {
                        break;
                    }
                }
            }
            current = arena.nodes[current].neighbor.unwrap();
            if arena.nodes[current].checked {
                break;
            }
        }
        out.push(clipped);
    }
    out
}

/// Mirrors `greiner_hormann_union`.
pub fn greiner_hormann_union(p1: &[P2], p2: &[P2], abs_tol: f64) -> Vec<Vec<P2>> {
    gh_clip(p1, p2, false, false, abs_tol)
}

/// Mirrors `greiner_hormann_intersection`.
pub fn greiner_hormann_intersection(p1: &[P2], p2: &[P2], abs_tol: f64) -> Vec<Vec<P2>> {
    gh_clip(p1, p2, true, true, abs_tol)
}

/// Mirrors `greiner_hormann_difference` (p1 - p2).
pub fn greiner_hormann_difference(p1: &[P2], p2: &[P2], abs_tol: f64) -> Vec<Vec<P2>> {
    gh_clip(p1, p2, false, true, abs_tol)
}

// ================= Part 1 helpers =================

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

pub struct LocalLine { pub ux: f64, pub uy: f64, pub nx: f64, pub ny: f64, pub c: f64 }

impl LocalLine {
    pub fn from_points(start: P2, end: P2) -> Option<Self> {
        let dx = end.0 - start.0; let dy = end.1 - start.1;
        let length = (dx*dx + dy*dy).sqrt();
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
