//! Port of `ezdxf.tools.clipping_portal` (ClippingRect, ConvexClippingPolygon,
//! ConcaveClippingPolygon, InvertedClippingPolygon, `find_best_clipping_shape`,
//! `ClippingPortal`).
//!
//! `ClippingPortal.clip_polyline/clip_polygon` mutate the caller's
//! `NumpyPoints2d` in place and may return that very object, so point lists are
//! shared (`Pts`).  Paths are owned copies (see `Path2d::sub_paths`).

use crate::npshapes::{v2_isclose, Path2d, Points2d, ShapeError, P2};
use dxf_math::bbox::BBox;
use dxf_math::clipping::{ClippingRect2d, ConcaveClip, ConvexClip, InvertedClippingPolygon2d};
use dxf_math::construct2d::{is_convex_polygon_2d, TOLERANCE};
use dxf_math::construct3d::is_axes_aligned_rectangle_2d;
use dxf_math::Matrix44;
use std::cell::RefCell;
use std::rc::Rc;

const REMOVE_ALL_AREA: f64 = 1e-9;
const CONVEX_EPSILON: f64 = 1e-6;
const FLATTEN_SEGMENTS: i64 = 4;

pub type Pts = Rc<RefCell<Points2d>>;

pub fn pts(v: Vec<P2>) -> Result<Pts, ShapeError> {
    Ok(Rc::new(RefCell::new(Points2d::from_vec(v)?)))
}

fn b3(p: P2) -> [f64; 3] {
    [p.0, p.1, 0.0]
}

/// `BoundingBox2d(points)`.
pub fn bbox_of(points: &[P2]) -> BBox {
    let v: Vec<[f64; 3]> = points.iter().map(|p| b3(*p)).collect();
    BBox::new(2, &v)
}

enum Clipper {
    Rect(ClippingRect2d),
    Convex(ConvexClip),
    Concave(ConcaveClip),
    Inverted(InvertedClippingPolygon2d),
}

impl Clipper {
    fn is_inside(&self, p: P2) -> Result<bool, ShapeError> {
        Ok(match self {
            Clipper::Rect(c) => c.is_inside(p)?,
            Clipper::Convex(c) => c.is_inside(p)?,
            Clipper::Concave(c) => c.is_inside(p)?,
            Clipper::Inverted(c) => c.is_inside(p)?,
        })
    }

    fn clip_line(&self, s: P2, e: P2) -> Result<Vec<(P2, P2)>, ShapeError> {
        Ok(match self {
            Clipper::Rect(c) => c.clip_line(s, e)?,
            Clipper::Convex(c) => c.clip_line(s, e)?,
            Clipper::Concave(c) => c.clip_line(s, e)?,
            Clipper::Inverted(c) => c.clip_line(s, e)?,
        })
    }

    fn clip_polyline(&self, v: &[P2]) -> Result<Vec<Vec<P2>>, ShapeError> {
        Ok(match self {
            Clipper::Rect(c) => c.clip_polyline(v)?,
            Clipper::Convex(c) => c.clip_polyline(v)?,
            Clipper::Concave(c) => c.clip_polyline(v)?,
            Clipper::Inverted(c) => c.clip_polyline(v)?,
        })
    }

    fn clip_polygon(&self, v: &[P2]) -> Result<Vec<Vec<P2>>, ShapeError> {
        Ok(match self {
            Clipper::Rect(c) => c.clip_polygon(v)?,
            Clipper::Convex(c) => c.clip_polygon(v)?,
            Clipper::Concave(c) => c.clip_polygon(v)?,
            Clipper::Inverted(c) => c.clip_polygon(v)?,
        })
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

impl ClippingShape {
    /// `ClippingRect(vertices)`.
    pub fn rect(vertices: &[P2]) -> Result<Self, ShapeError> {
        let bbox = require_data(bbox_of(vertices))?;
        let size = bbox.size();
        let remove_all = size[0] * size[1] < REMOVE_ALL_AREA;
        let lo = (bbox.min[0], bbox.min[1]);
        let hi = (bbox.max[0], bbox.max[1]);
        let clipper = ClippingRect2d::new(lo, hi, 0.0)?;
        Ok(ClippingShape {
            kind: Kind::Rect,
            bbox,
            clipper: Clipper::Rect(clipper),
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
        let clipper = ConcaveClip::new(vertices.to_vec(), TOLERANCE)?;
        let bbox = require_data(bbox_of(vertices))?;
        Ok(ClippingShape { kind: Kind::Concave, bbox, clipper: Clipper::Concave(clipper), remove_all: false })
    }

    /// `InvertedClippingPolygon(vertices, outer_bounds)`.
    pub fn inverted(vertices: &[P2], outer: BBox) -> Result<Self, ShapeError> {
        let lo = (outer.min[0], outer.min[1]);
        let hi = (outer.max[0], outer.max[1]);
        let clipper = InvertedClippingPolygon2d::new(vertices.to_vec(), (lo, hi), TOLERANCE)?;
        let bbox = require_data(outer)?;
        Ok(ClippingShape {
            kind: Kind::Inverted,
            bbox,
            clipper: Clipper::Inverted(clipper),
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
        let convex = is_convex_polygon_2d(polygon, false, CONVEX_EPSILON).map_err(ShapeError::from)?;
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
            return Ok(vec![pts(vec![])?]);
        }
        self.clip_points(points, false)
    }

    pub fn clip_polygon(&self, points: &Pts) -> Result<Vec<Pts>, ShapeError> {
        if self.remove_all {
            return Ok(vec![pts(vec![])?]);
        }
        self.clip_points(points, true)
    }

    fn clip_points(&self, points: &Pts, polygon: bool) -> Result<Vec<Pts>, ShapeError> {
        let min_len = if polygon { 2 } else { 1 };
        if points.borrow().len() < min_len {
            return Ok(vec![]);
        }
        let v = points.borrow().v.clone();
        let (lo, hi) = points.borrow().extents()?;
        let pb = bbox_of(&[lo, hi]);
        if self.is_completely_outside(&pb) {
            return Ok(vec![]);
        }
        if self.is_completely_inside(&pb) {
            return Ok(vec![Rc::clone(points)]);
        }
        let parts = if polygon { self.clipper.clip_polygon(&v)? } else { self.clipper.clip_polyline(&v)? };
        let mut out = Vec::new();
        for p in parts.into_iter().filter(|p| !p.is_empty()) {
            out.push(pts(p)?);
        }
        Ok(out)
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
                        out.push(Path2d::from_vertices(&part, || false, false)?);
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
                    out.push(Path2d::from_vertices(&part, closed, true)?);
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
    pub fn foreach_stage<F>(&self, mut command: F) -> Result<(), ShapeError>
    where
        F: FnMut(&ClippingShape, Option<&Matrix44>) -> Result<bool, ShapeError>,
    {
        for (shape, tf) in self.stages.iter().rev() {
            if !command(shape, tf.as_ref())? {
                return Ok(());
            }
        }
        Ok(())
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
