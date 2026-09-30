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

fn close(a: P2, b: P2, abs_tol: f64) -> bool {
    (a.0 - b.0).abs() <= abs_tol && (a.1 - b.1).abs() <= abs_tol
}

fn lerp(a: P2, b: P2, f: f64) -> P2 {
    (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
}

fn dist(a: P2, b: P2) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Mirrors the convex clip-polygon constructor normalization.
fn normalize_clip(mut clip: Vec<P2>, abs_tol: f64) -> Result<Vec<P2>, GeoError> {
    if clip.len() > 1 && close(clip[0], clip[clip.len() - 1], abs_tol) {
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
pub fn has_collinear_edge(polygon: &[P2], start: P2, end: P2) -> bool {
    if polygon.is_empty() {
        return false;
    }
    let mut a = *polygon.last().unwrap();
    let mut rel_a = point_to_line_relation(a, start, end, TOLERANCE);
    for b in polygon.iter().copied() {
        let rel_b = point_to_line_relation(b, start, end, TOLERANCE);
        if rel_a == 0 && rel_b == 0 {
            return true;
        }
        a = b;
        rel_a = rel_b;
    }
    false
}

/// Mirrors `ConcaveClippingPolygon2d` (bbox-gated).
#[derive(Debug, Clone)]
pub struct ConcaveClip {
    poly: Vec<P2>,
    abs_tol: f64,
}

impl ConcaveClip {
    pub fn new(vertices: Vec<P2>, abs_tol: f64) -> Result<ConcaveClip, GeoError> {
        Ok(ConcaveClip { poly: normalize_clip(vertices, abs_tol)?, abs_tol })
    }

    fn bbox_of(points: &[P2]) -> (P2, P2) {
        let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
        for p in points {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        (lo, hi)
    }

    fn bbox_has_data(b: &(P2, P2)) -> bool {
        b.0.0.is_finite()
    }

    fn bbox_inside(b: &(P2, P2), p: P2) -> bool {
        b.0.0 <= p.0 && p.0 <= b.1.0 && b.0.1 <= p.1 && p.1 <= b.1.1
    }

    fn bbox_overlap(a: &(P2, P2), b: &(P2, P2)) -> bool {
        !(a.0.0 > b.1.0 || a.1.0 < b.0.0 || a.0.1 > b.1.1 || a.1.1 < b.0.1)
    }

    fn bbox_intersects(a: &(P2, P2), b: &(P2, P2)) -> bool {
        !(a.0.0 >= b.1.0 || a.1.0 <= b.0.0 || a.0.1 >= b.1.1 || a.1.1 <= b.0.1)
    }

    /// Mirrors `is_inside` (bbox gate + point-in-polygon).
    pub fn is_inside(&self, point: P2) -> bool {
        let bb = Self::bbox_of(&self.poly);
        if !Self::bbox_inside(&bb, point) {
            return false;
        }
        is_point_in_polygon_2d(point, &self.poly, self.abs_tol) >= 0
    }

    /// Mirrors `clip_line`.
    pub fn clip_line(&self, start: P2, end: P2) -> Vec<(P2, P2)> {
        let bb = Self::bbox_of(&self.poly);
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
        if has_collinear_edge(&self.poly, start, end) {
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
    // Oracle asserts non-empty bounds and >2 inner vertices.
    if !extmin.0.is_finite() {
        return Err(GeoError::Assertion);
    }
    let mut inner = inner.to_vec();
    if inner.is_empty() {
        return Err(GeoError::Assertion);
    }
    if close(inner[0], *inner.last().unwrap(), abs_tol) {
        inner.pop();
    }
    if inner.len() <= 2 {
        return Err(GeoError::Assertion);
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
