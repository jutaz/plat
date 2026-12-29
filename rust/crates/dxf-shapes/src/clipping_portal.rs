//! Port of `ezdxf.tools.clipping_portal` (ClippingRect, Convex/Concave/Inverted
//! clipping polygons, `find_best_clipping_shape`, `ClippingPortal`).
//!
//! `ClippingPortal.clip_polyline/clip_polygon` mutate the caller's
//! `NumpyPoints2d` in place and may return that very object, so point lists are
//! shared (`Pts`).  Paths are owned copies (see `Path2d::sub_paths`).

use crate::npshapes::{v2_isclose, v2_isclose_abs, Path2d, Points2d, ShapeError, P2};
use dxf_math::bbox::BBox;
use dxf_math::clipping::{
    clip_polyline_with, greiner_hormann_intersection, has_collinear_edge,
    make_inverted_polygon, CohenSutherland, ConvexClip,
};
use dxf_math::construct::{intersection_line_line_2d, is_point_in_polygon_2d};
use dxf_math::construct2d::{is_convex_polygon_2d, point_to_line_relation, TOLERANCE};
use dxf_math::construct3d::is_axes_aligned_rectangle_2d;
use dxf_math::Matrix44;
use std::cell::RefCell;
use std::rc::Rc;

const REMOVE_ALL_AREA: f64 = 1e-9;
const CONVEX_EPSILON: f64 = 1e-6;
const FLATTEN_SEGMENTS: i64 = 4;

pub type Pts = Rc<RefCell<Points2d>>;

pub fn pts(v: Vec<P2>) -> Pts {
    Rc::new(RefCell::new(Points2d { v }))
}

fn b3(p: P2) -> [f64; 3] {
    [p.0, p.1, 0.0]
}

/// `BoundingBox2d(points)`.
pub fn bbox_of(points: &[P2]) -> BBox {
    let v: Vec<[f64; 3]> = points.iter().map(|p| b3(*p)).collect();
    BBox::new(2, &v)
}

fn lerp(a: P2, b: P2) -> P2 {
    (a.0 + (b.0 - a.0) * 0.5, a.1 + (b.1 - a.1) * 0.5)
}

/// `polygon_line_intersections_2d` with the oracle's sort key: Cython
/// `Vec2.distance` is `hypot`, which orders ULP-apart duplicate intersections
/// differently than `sqrt(dx*dx + dy*dy)` (the `dxf-math` variant).
fn polygon_line_intersections_hypot(polygon: &[P2], line: (P2, P2), tol: f64) -> Vec<P2> {
    let (start, end) = line;
    let size = polygon.len();
    let mut out: Vec<P2> = vec![];
    for index in 0..size {
        let a = polygon[(index + size - 1) % size];
        let b = polygon[index];
        let Some(ip) = intersection_line_line_2d([a, b], [start, end], false, tol) else {
            continue;
        };
        if v2_isclose_abs(ip, a, tol) {
            let a_prev = polygon[(index + size - 2) % size];
            if point_to_line_relation(a_prev, start, end, tol) == point_to_line_relation(b, start, end, tol) {
                continue;
            }
        } else if v2_isclose_abs(ip, b, tol) {
            let b_next = polygon[(index + 1) % size];
            if point_to_line_relation(a, start, end, tol) == point_to_line_relation(b_next, start, end, tol) {
                continue;
            }
        }
        out.push(ip);
    }
    let key = |p: &P2| (p.0 - start.0).hypot(p.1 - start.1);
    out.sort_by(|a, b| key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// `ConcaveClippingPolygon2d` with an explicit polygon and bbox, so that the
/// closed polygon of `InvertedClippingPolygon2d` is kept as is.
struct Concave {
    poly: Vec<P2>,
    bbox: BBox,
}

impl Concave {
    fn is_inside(&self, point: P2) -> Result<bool, ShapeError> {
        if !self.bbox.inside(b3(point)).map_err(|_| ShapeError::Value)? {
            return Ok(false);
        }
        Ok(is_point_in_polygon_2d(point, &self.poly, TOLERANCE)? >= 0)
    }

    fn clip_line(&self, start: P2, end: P2) -> Result<Vec<(P2, P2)>, ShapeError> {
        let tol = TOLERANCE;
        if !self.bbox.has_overlap(&bbox_of(&[start, end])) {
            return Ok(vec![]);
        }
        let mut ips = polygon_line_intersections_hypot(&self.poly, (start, end), tol);
        let start_inside = is_point_in_polygon_2d(start, &self.poly, tol)? >= 0;
        if ips.is_empty() {
            if start_inside {
                return Ok(vec![(start, end)]);
            }
            return Ok(vec![]);
        }
        let end_inside = is_point_in_polygon_2d(end, &self.poly, tol)? >= 0;
        if end_inside && !v2_isclose_abs(*ips.last().unwrap(), end, tol) {
            ips.push(end);
        }
        if start_inside && !v2_isclose_abs(ips[0], start, tol) {
            ips.insert(0, start);
        }
        if ips.len() > 1 && v2_isclose_abs(ips[0], ips[1], tol) {
            ips.remove(0);
        }
        let n = ips.len();
        if n > 1 && v2_isclose_abs(ips[n - 1], ips[n - 2], tol) {
            ips.pop();
        }
        if has_collinear_edge(&self.poly, start, end).unwrap_or(false) {
            let mut segments = vec![];
            for w in ips.windows(2) {
                let (a, b) = (w[0], w[1]);
                if v2_isclose_abs(a, b, tol) {
                    continue;
                }
                if is_point_in_polygon_2d(lerp(a, b), &self.poly, tol)? >= 0 {
                    segments.push((a, b));
                }
            }
            return Ok(segments);
        }
        Ok(ips.chunks(2)
            .filter(|w| w.len() == 2)
            .map(|w| (w[0], w[1]))
            .collect())
    }

    fn clip_polyline(&self, polyline: &[P2]) -> Result<Vec<Vec<P2>>, ShapeError> {
        let mut segments: Vec<Vec<P2>> = vec![];
        for w in polyline.windows(2) {
            for (a, b) in self.clip_line(w[0], w[1])? {
                if let Some(last) = segments.last_mut() {
                    if v2_isclose_abs(*last.last().unwrap(), a, TOLERANCE) {
                        last.push(b);
                        continue;
                    }
                }
                segments.push(vec![a, b]);
            }
        }
        Ok(segments)
    }

    fn clip_polygon(&self, polygon: &[P2]) -> Result<Vec<Vec<P2>>, ShapeError> {
        let mut vertices = polygon.to_vec();
        if vertices.len() > 1 && v2_isclose_abs(vertices[0], vertices[vertices.len() - 1], TOLERANCE) {
            vertices.pop();
        }
        if vertices.len() < 3 {
            return Ok(vec![]);
        }
        if !self.bbox.has_intersection(&bbox_of(&vertices)) {
            return Ok(vec![]);
        }
        let result = greiner_hormann_intersection(&self.poly, &vertices, TOLERANCE)?;
        if !result.is_empty() {
            return Ok(result);
        }
        let mut is_outside = false;
        for v in &vertices {
            if is_point_in_polygon_2d(*v, &self.poly, TOLERANCE)? < 0 {
                is_outside = true;
                break;
            }
        }
        if is_outside {
            return Ok(vec![]);
        }
        Ok(vec![vertices])
    }
}

enum Clipper {
    Rect { cs: CohenSutherland, poly: ConvexClip, bbox: BBox },
    Convex(ConvexClip),
    Concave(Concave),
}

impl Clipper {
    fn is_inside(&self, p: P2) -> Result<bool, ShapeError> {
        match self {
            Clipper::Rect { bbox, .. } => bbox.inside(b3(p)).map_err(|_| ShapeError::Value),
            Clipper::Convex(c) => Ok(c.is_inside(p)?),
            Clipper::Concave(c) => c.is_inside(p),
        }
    }

    fn clip_line(&self, s: P2, e: P2) -> Result<Vec<(P2, P2)>, ShapeError> {
        match self {
            Clipper::Rect { cs, .. } => Ok(cs.clip_line(s, e)),
            Clipper::Convex(c) => Ok(c.clip_line(s, e)?),
            Clipper::Concave(c) => c.clip_line(s, e),
        }
    }

    fn clip_polyline(&self, v: &[P2]) -> Result<Vec<Vec<P2>>, ShapeError> {
        match self {
            Clipper::Rect { cs, .. } => Ok(clip_polyline_with(v, TOLERANCE, |s, e| cs.clip_line(s, e))),
            Clipper::Convex(c) => Ok(c.clip_polyline(v)?),
            Clipper::Concave(c) => c.clip_polyline(v),
        }
    }

    fn clip_polygon(&self, v: &[P2]) -> Result<Vec<Vec<P2>>, ShapeError> {
        match self {
            Clipper::Rect { poly, .. } => Ok(poly.clip_polygon(v)),
            Clipper::Convex(c) => Ok(c.clip_polygon(v)),
            Clipper::Concave(c) => c.clip_polygon(v),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Rect,
    Convex,
    Concave,
    Inverted,
}

pub struct ClippingShape {
    kind: Kind,
    bbox: BBox,
    clipper: Clipper,
    remove_all: bool,
}

fn require_data(bbox: BBox) -> Result<BBox, ShapeError> {
    if bbox.has_data() {
        Ok(bbox)
    } else {
        Err(ShapeError::Value)
    }
}

fn normalize_clip(mut clip: Vec<P2>) -> Result<Vec<P2>, ShapeError> {
    if clip.len() > 1 && v2_isclose_abs(clip[0], clip[clip.len() - 1], TOLERANCE) {
        clip.pop();
    }
    if clip.len() < 3 {
        return Err(ShapeError::Value);
    }
    Ok(clip)
}

impl ClippingShape {
    /// `ClippingRect(vertices)`.
    pub fn rect(vertices: &[P2]) -> Result<Self, ShapeError> {
        let bbox = require_data(bbox_of(vertices))?;
        let size = bbox.size();
        let remove_all = size[0] * size[1] < REMOVE_ALL_AREA;
        let lo = (bbox.min[0], bbox.min[1]);
        let hi = (bbox.max[0], bbox.max[1]);
        let poly = ConvexClip::new(vec![lo, (hi.0, lo.1), hi, (lo.0, hi.1)], false, 0.0)?;
        let cs = CohenSutherland { x_min: lo.0, x_max: hi.0, y_min: lo.1, y_max: hi.1 };
        Ok(ClippingShape {
            kind: Kind::Rect,
            bbox,
            clipper: Clipper::Rect { cs, poly, bbox },
            remove_all,
        })
    }

    /// `ConvexClippingPolygon(vertices)`.
    pub fn convex(vertices: &[P2]) -> Result<Self, ShapeError> {
        let clipper = ConvexClip::new(vertices.to_vec(), true, TOLERANCE)?;
        let bbox = require_data(bbox_of(vertices))?;
        Ok(ClippingShape { kind: Kind::Convex, bbox, clipper: Clipper::Convex(clipper), remove_all: false })
    }

    /// `ConcaveClippingPolygon(vertices)`.
    pub fn concave(vertices: &[P2]) -> Result<Self, ShapeError> {
        let poly = normalize_clip(vertices.to_vec())?;
        let inner = Concave { bbox: bbox_of(&poly), poly };
        let bbox = require_data(bbox_of(vertices))?;
        Ok(ClippingShape { kind: Kind::Concave, bbox, clipper: Clipper::Concave(inner), remove_all: false })
    }

    /// `InvertedClippingPolygon(vertices, outer_bounds)`.
    pub fn inverted(vertices: &[P2], outer: BBox) -> Result<Self, ShapeError> {
        let mut clip = vertices.to_vec();
        if clip.len() > 1 && !v2_isclose_abs(clip[0], clip[clip.len() - 1], TOLERANCE) {
            clip.push(clip[0]);
        }
        if clip.len() < 4 {
            return Err(ShapeError::Value);
        }
        let lo = (outer.min[0], outer.min[1]);
        let hi = (outer.max[0], outer.max[1]);
        let poly = make_inverted_polygon(&clip, lo, hi, TOLERANCE)?;
        let bbox = require_data(outer)?;
        Ok(ClippingShape {
            kind: Kind::Inverted,
            bbox,
            clipper: Clipper::Concave(Concave { poly, bbox: outer }),
            remove_all: false,
        })
    }

    /// `find_best_clipping_shape(polygon)`.
    pub fn best(polygon: &[P2]) -> Result<Self, ShapeError> {
        if polygon.is_empty() {
            return Err(ShapeError::Value);
        }
        if is_axes_aligned_rectangle_2d(polygon) {
            return Self::rect(polygon);
        }
        let convex = is_convex_polygon_2d(polygon, false, CONVEX_EPSILON).map_err(|e| match e {
            dxf_math::construct2d::MathError::ZeroDivision => ShapeError::ZeroDivision,
            dxf_math::construct2d::MathError::Value => ShapeError::Value,
            dxf_math::construct2d::MathError::Type => ShapeError::Type,
            dxf_math::construct2d::MathError::Assertion => ShapeError::Assertion,
        })?;
        if convex {
            return Self::convex(polygon);
        }
        Self::concave(polygon)
    }

    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            Kind::Rect => "ClippingRect",
            Kind::Convex => "ConvexClippingPolygon",
            Kind::Concave => "ConcaveClippingPolygon",
            Kind::Inverted => "InvertedClippingPolygon",
        }
    }

    pub fn bbox(&self) -> BBox {
        self.bbox
    }

    pub fn is_completely_inside(&self, other: &BBox) -> bool {
        self.kind == Kind::Rect && self.bbox.contains(other)
    }

    pub fn is_completely_outside(&self, other: &BBox) -> bool {
        !self.bbox.has_intersection(other)
    }

    pub fn clip_point(&self, point: P2) -> Result<Option<P2>, ShapeError> {
        if self.remove_all || !self.clipper.is_inside(point)? {
            return Ok(None);
        }
        Ok(Some(point))
    }

    pub fn clip_line(&self, start: P2, end: P2) -> Result<Vec<(P2, P2)>, ShapeError> {
        if self.remove_all {
            return Ok(vec![]);
        }
        self.clipper.clip_line(start, end)
    }

    /// Returns the very input object when it is completely inside.
    pub fn clip_polyline(&self, points: &Pts) -> Result<Vec<Pts>, ShapeError> {
        if self.remove_all {
            return Ok(vec![pts(vec![])]);
        }
        self.clip_points(points, false)
    }

    pub fn clip_polygon(&self, points: &Pts) -> Result<Vec<Pts>, ShapeError> {
        if self.remove_all {
            return Ok(vec![pts(vec![])]);
        }
        self.clip_points(points, true)
    }

    fn clip_points(&self, points: &Pts, polygon: bool) -> Result<Vec<Pts>, ShapeError> {
        let min_len = if polygon { 2 } else { 1 };
        if points.borrow().len() < min_len {
            return Ok(vec![]);
        }
        let (lo, hi) = points.borrow().extents()?;
        let pb = bbox_of(&[lo, hi]);
        if self.is_completely_outside(&pb) {
            return Ok(vec![]);
        }
        if self.is_completely_inside(&pb) {
            return Ok(vec![Rc::clone(points)]);
        }
        let v = points.borrow().v.clone();
        let parts = if polygon { self.clipper.clip_polygon(&v)? } else { self.clipper.clip_polyline(&v)? };
        Ok(parts.into_iter().filter(|p| !p.is_empty()).map(pts).collect())
    }

    pub fn clip_paths(&self, paths: &[Path2d], max_sagitta: f64) -> Result<Vec<Path2d>, ShapeError> {
        if self.remove_all {
            return Ok(vec![]);
        }
        let mut out = vec![];
        for path in paths {
            for sub in path.sub_paths() {
                let pb = bbox_of(&sub.v);
                if !pb.has_data() {
                    continue;
                }
                if self.is_completely_inside(&pb) {
                    out.push(sub);
                    continue;
                }
                if self.is_completely_outside(&pb) {
                    continue;
                }
                let polyline = sub.flattening(max_sagitta, FLATTEN_SEGMENTS)?;
                for part in self.clipper.clip_polyline(&polyline)? {
                    if !part.is_empty() {
                        out.push(Path2d::from_vertices(&part, || false, false));
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn clip_filled_paths(&self, paths: &[Path2d], max_sagitta: f64) -> Result<Vec<Path2d>, ShapeError> {
        if self.remove_all {
            return Ok(vec![]);
        }
        let mut out = vec![];
        for path in paths {
            for sub in path.sub_paths() {
                if sub.len() < 2 {
                    continue;
                }
                let pb = bbox_of(&sub.v);
                if self.is_completely_inside(&pb) {
                    out.push(sub);
                    continue;
                }
                if self.is_completely_outside(&pb) {
                    continue;
                }
                let polygon = sub.flattening(max_sagitta, FLATTEN_SEGMENTS)?;
                for part in self.clipper.clip_polygon(&polygon)? {
                    if part.is_empty() {
                        continue;
                    }
                    let closed = || v2_isclose(part[0], part[part.len() - 1]);
                    out.push(Path2d::from_vertices(&part, closed, true));
                }
            }
        }
        Ok(out)
    }
}

/// `Matrix44.__imul__` term order (left to right, no leading `0.0 +`).
fn mat_mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let a = dxf_math::Matrix44::from_slice(a).unwrap();
    let b = dxf_math::Matrix44::from_slice(b).unwrap();
    (a * b).as_array()
}

/// `Matrix44(values)`.
pub fn matrix44(values: &[f64]) -> Result<Matrix44, ShapeError> {
    Matrix44::from_slice(values).map_err(|_| ShapeError::Value)
}

#[derive(Default)]
pub struct ClippingPortal {
    stages: Vec<(ClippingShape, Option<Matrix44>)>,
}

impl ClippingPortal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        !self.stages.is_empty()
    }

    pub fn stack_depth(&self) -> usize {
        self.stages.len()
    }

    pub fn push(&mut self, shape: ClippingShape, transform: Option<Matrix44>) {
        self.stages.push((shape, transform));
    }

    pub fn pop(&mut self) {
        self.stages.pop();
    }

    /// `foreach_stage(command)`: top of the stack first, stops when `command` returns false.
    pub fn foreach_stage<F: FnMut(&ClippingShape, Option<&Matrix44>) -> bool>(&self, mut command: F) {
        for (shape, tf) in self.stages.iter().rev() {
            if !command(shape, tf.as_ref()) {
                return;
            }
        }
    }

    pub fn clip_point(&self, point: P2) -> Result<Option<P2>, ShapeError> {
        let mut result = point;
        for (shape, tf) in self.stages.iter().rev() {
            if let Some(m) = tf {
                let t = m.transform(result.0, result.1, 0.0);
                result = (t[0], t[1]);
            }
            match shape.clip_point(result)? {
                Some(r) => result = r,
                None => return Ok(None),
            }
        }
        Ok(Some(result))
    }

    pub fn clip_line(&self, start: P2, end: P2) -> Result<Vec<(P2, P2)>, ShapeError> {
        let mut result = vec![(start, end)];
        for (shape, tf) in self.stages.iter().rev() {
            let lines = std::mem::take(&mut result);
            for (mut s, mut e) in lines {
                if let Some(m) = tf {
                    let m = m.as_array();
                    let f = |p: P2| (p.0 * m[0] + p.1 * m[4] + m[12], p.0 * m[1] + p.1 * m[5] + m[13]);
                    s = f(s);
                    e = f(e);
                }
                result.extend(shape.clip_line(s, e)?);
            }
            if result.is_empty() {
                break;
            }
        }
        Ok(result)
    }

    fn clip_point_lists(&self, points: &Pts, polygon: bool) -> Result<Vec<Pts>, ShapeError> {
        let mut result = vec![Rc::clone(points)];
        for (shape, tf) in self.stages.iter().rev() {
            let items = std::mem::take(&mut result);
            for item in items {
                if let Some(m) = tf {
                    item.borrow_mut().transform_inplace(&m.as_array())?;
                }
                result.extend(if polygon { shape.clip_polygon(&item)? } else { shape.clip_polyline(&item)? });
            }
            if result.is_empty() {
                break;
            }
        }
        Ok(result)
    }

    pub fn clip_polyline(&self, points: &Pts) -> Result<Vec<Pts>, ShapeError> {
        self.clip_point_lists(points, false)
    }

    pub fn clip_polygon(&self, points: &Pts) -> Result<Vec<Pts>, ShapeError> {
        self.clip_point_lists(points, true)
    }

    fn clip_path_lists(&self, paths: Vec<Path2d>, max_sagitta: f64, filled: bool) -> Result<Vec<Path2d>, ShapeError> {
        let mut result = paths;
        for (shape, tf) in self.stages.iter().rev() {
            let mut items = std::mem::take(&mut result);
            if let Some(m) = tf {
                for p in items.iter_mut() {
                    p.transform_inplace(&m.as_array())?;
                }
            }
            result = if filled {
                shape.clip_filled_paths(&items, max_sagitta)?
            } else {
                shape.clip_paths(&items, max_sagitta)?
            };
            if result.is_empty() {
                break;
            }
        }
        Ok(result)
    }

    pub fn clip_paths(&self, paths: Vec<Path2d>, max_sagitta: f64) -> Result<Vec<Path2d>, ShapeError> {
        self.clip_path_lists(paths, max_sagitta, false)
    }

    pub fn clip_filled_paths(&self, paths: Vec<Path2d>, max_sagitta: f64) -> Result<Vec<Path2d>, ShapeError> {
        self.clip_path_lists(paths, max_sagitta, true)
    }

    /// `m @= transform` over the stages, top of the stack first.
    pub fn transform_matrix(&self, m: &Matrix44) -> [f64; 16] {
        let mut acc = m.as_array();
        for (_, tf) in self.stages.iter().rev() {
            if let Some(t) = tf {
                acc = mat_mul(&acc, &t.as_array());
            }
        }
        acc
    }
}
