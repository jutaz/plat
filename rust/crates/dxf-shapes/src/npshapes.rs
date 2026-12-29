//! Port of `ezdxf.npshapes` (NumpyPoints2d/3d, NumpyPath2d).
//!
//! The oracle stores vertices as float64 ndarrays.  With the Cython extension
//! `Matrix44.transform_array_inplace` and `np_support.has_clockwise_orientation`
//! are plain scalar IEEE loops (no BLAS), so they are reproduced bit-for-bit
//! here.  Rust never fuses `a * b + c`, matching the C build.
//!
//! `ezdxf.path.Path` is not ported: paths enter through their observable parts
//! (`control_vertices()`, `command_codes()`, `start`).

use dxf_math::bezier::Bezier;
use dxf_math::construct2d::MathError;
use dxf_math::constructions::GeoError;
use dxf_math::{Matrix44, Vec3};

pub type P2 = (f64, f64);

pub const CMD_LINE_TO: i8 = 1;
pub const CMD_CURVE3_TO: i8 = 2;
pub const CMD_CURVE4_TO: i8 = 3;
pub const CMD_MOVE_TO: i8 = 4;

const REL_TOL: f64 = 1e-9;
const ABS_TOL: f64 = 1e-12;

/// Python exception type names raised by the oracle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeError {
    EmptyShape,
    Index,
    Type,
    Value,
    ZeroDivision,
    Recursion,
    Assertion,
    Intersection,
}

impl ShapeError {
    pub fn name(self) -> &'static str {
        match self {
            ShapeError::EmptyShape => "EmptyShapeError",
            ShapeError::Index => "IndexError",
            ShapeError::Type => "TypeError",
            ShapeError::Value => "ValueError",
            ShapeError::ZeroDivision => "ZeroDivisionError",
            ShapeError::Recursion => "RecursionError",
            ShapeError::Assertion => "AssertionError",
            ShapeError::Intersection => "IntersectionError",
        }
    }
}

impl From<GeoError> for ShapeError {
    fn from(e: GeoError) -> Self {
        match e {
            GeoError::ZeroDivision => ShapeError::ZeroDivision,
            GeoError::Recursion => ShapeError::Recursion,
            GeoError::Assertion => ShapeError::Assertion,
            GeoError::Intersection => ShapeError::Intersection,
            _ => ShapeError::Value,
        }
    }
}

impl From<MathError> for ShapeError {
    fn from(e: MathError) -> Self {
        match e {
            MathError::ZeroDivision => ShapeError::ZeroDivision,
            MathError::Value => ShapeError::Value,
            MathError::Assertion => ShapeError::Assertion,
            MathError::Intersection => ShapeError::Intersection,
        }
    }
}

impl From<dxf_math::mat4::Mat4Error> for ShapeError {
    fn from(e: dxf_math::mat4::Mat4Error) -> Self {
        match e {
            dxf_math::mat4::Mat4Error::ValueError => ShapeError::Value,
            dxf_math::mat4::Mat4Error::IndexError => ShapeError::Index,
        }
    }
}

/// Cython `isclose` of `ezdxf.acc.vector` (no `a == b` shortcut).
pub fn isclose(a: f64, b: f64, rel_tol: f64, abs_tol: f64) -> bool {
    let diff = (b - a).abs();
    diff <= (rel_tol * b).abs() || diff <= (rel_tol * a).abs() || diff <= abs_tol
}

/// `Vec2.isclose(other)` with default tolerances.
pub fn v2_isclose(a: P2, b: P2) -> bool {
    isclose(a.0, b.0, REL_TOL, ABS_TOL) && isclose(a.1, b.1, REL_TOL, ABS_TOL)
}

/// `Vec2.isclose(other, abs_tol=..)`, default `rel_tol`.
pub fn v2_isclose_abs(a: P2, b: P2, abs_tol: f64) -> bool {
    isclose(a.0, b.0, REL_TOL, abs_tol) && isclose(a.1, b.1, REL_TOL, abs_tol)
}

fn matrix(values: &[f64]) -> Result<[f64; 16], ShapeError> {
    Ok(Matrix44::from_slice(values)?.as_array())
}

/// `Matrix44.transform_array_inplace(array, 2)` (Cython).
pub fn transform2_inplace(v: &mut [P2], m: &[f64]) -> Result<(), ShapeError> {
    let m = matrix(m)?;
    for p in v.iter_mut() {
        let (x, y) = *p;
        *p = (x * m[0] + y * m[4] + m[12], x * m[1] + y * m[5] + m[13]);
    }
    Ok(())
}

/// `Matrix44.transform_array_inplace(array, 3)` (Cython).
pub fn transform3_inplace(v: &mut [[f64; 3]], m: &[f64]) -> Result<(), ShapeError> {
    let m = matrix(m)?;
    for p in v.iter_mut() {
        let [x, y, z] = *p;
        *p = [
            x * m[0] + y * m[4] + z * m[8] + m[12],
            x * m[1] + y * m[5] + z * m[9] + m[13],
            x * m[2] + y * m[6] + z * m[10] + m[14],
        ];
    }
    Ok(())
}

pub fn extents2(v: &[P2]) -> Result<(P2, P2), ShapeError> {
    let first = *v.first().ok_or(ShapeError::EmptyShape)?;
    let (mut lo, mut hi) = (first, first);
    for &(x, y) in &v[1..] {
        lo = (if x < lo.0 { x } else { lo.0 }, if y < lo.1 { y } else { lo.1 });
        hi = (if x > hi.0 { x } else { hi.0 }, if y > hi.1 { y } else { hi.1 });
    }
    Ok((lo, hi))
}

pub fn extents3(v: &[[f64; 3]]) -> Result<([f64; 3], [f64; 3]), ShapeError> {
    let first = *v.first().ok_or(ShapeError::EmptyShape)?;
    let (mut lo, mut hi) = (first, first);
    for p in &v[1..] {
        for i in 0..3 {
            if p[i] < lo[i] {
                lo[i] = p[i];
            }
            if p[i] > hi[i] {
                hi[i] = p[i];
            }
        }
    }
    Ok((lo, hi))
}

fn validate_finite2(points: &[P2]) -> Result<(), ShapeError> {
    for p in points {
        if !p.0.is_finite() || !p.1.is_finite() {
            return Err(ShapeError::Value);
        }
    }
    Ok(())
}

fn validate_finite3(points: &[[f64; 3]]) -> Result<(), ShapeError> {
    for p in points {
        if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
            return Err(ShapeError::Value);
        }
    }
    Ok(())
}

/// `NumpyPoints2d`: only the observable array is kept.
#[derive(Debug, Clone, Default)]
pub struct Points2d {
    pub v: Vec<P2>,
}

impl Points2d {
    pub fn new(points: &[P2]) -> Result<Self, ShapeError> {
        validate_finite2(points)?;
        Ok(Points2d { v: points.to_vec() })
    }

    pub fn from_vec(v: Vec<P2>) -> Result<Self, ShapeError> {
        validate_finite2(&v)?;
        Ok(Points2d { v })
    }

    pub fn len(&self) -> usize {
        self.v.len()
    }

    pub fn is_empty(&self) -> bool {
        self.v.is_empty()
    }

    pub fn extents(&self) -> Result<(P2, P2), ShapeError> {
        extents2(&self.v)
    }

    pub fn transform_inplace(&mut self, m: &[f64]) -> Result<(), ShapeError> {
        if self.v.is_empty() {
            return Ok(());
        }
        transform2_inplace(&mut self.v, m)
    }
}

/// `NumpyPoints3d`.
#[derive(Debug, Clone, Default)]
pub struct Points3d {
    pub v: Vec<[f64; 3]>,
}

impl Points3d {
    pub fn new(points: &[[f64; 3]]) -> Result<Self, ShapeError> {
        validate_finite3(points)?;
        Ok(Points3d { v: points.to_vec() })
    }

    pub fn extents(&self) -> Result<([f64; 3], [f64; 3]), ShapeError> {
        extents3(&self.v)
    }

    pub fn transform_inplace(&mut self, m: &[f64]) -> Result<(), ShapeError> {
        if self.v.is_empty() {
            return Ok(());
        }
        transform3_inplace(&mut self.v, m)
    }
}

/// Element of `NumpyPath2d.commands()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd {
    Line(P2),
    Curve3 { end: P2, ctrl: P2 },
    Curve4 { end: P2, ctrl1: P2, ctrl2: P2 },
    Move(P2),
}

/// `NumpyPath2d`: control vertices + command codes.
#[derive(Debug, Clone, Default)]
pub struct Path2d {
    pub v: Vec<P2>,
    pub c: Vec<i8>,
}

impl Path2d {
    /// `NumpyPath2d(None)`.
    pub fn empty() -> Self {
        Path2d::default()
    }

    /// `NumpyPath2d(path)` from `path.control_vertices()`, `path.start`
    /// and `path.command_codes()`.
    pub fn from_path_parts(control_vertices: &[P2], start: P2, codes: &[i8]) -> Result<Self, ShapeError> {
        let v = if control_vertices.is_empty() {
            vec![start]
        } else {
            control_vertices.to_vec()
        };
        if v.is_empty() {
            return Ok(Path2d { v: vec![], c: codes.to_vec() });
        }
        validate_finite2(&v)?;
        Ok(Path2d { v, c: codes.to_vec() })
    }

    /// `NumpyPath2d.from_vertices(vertices, close)`; `is_close(first, last)`
    /// is the oracle's `vertices[0].isclose(vertices[-1])` (Vec2 or Vec3 semantics).
    pub fn from_vertices(
        vertices: &[P2],
        first_last_close: impl Fn() -> bool,
        close: bool,
    ) -> Result<Self, ShapeError> {
        validate_finite2(vertices)?;
        if vertices.is_empty() {
            return Ok(Path2d::empty());
        }
        let mut v = vertices.to_vec();
        if close && !first_last_close() {
            v.push(v[0]);
        }
        let n = v.len() - 1;
        Ok(Path2d { v, c: vec![CMD_LINE_TO; n] })
    }

    pub fn len(&self) -> usize {
        self.c.len()
    }

    pub fn is_empty(&self) -> bool {
        self.c.is_empty()
    }

    pub fn start(&self) -> Result<P2, ShapeError> {
        self.v.first().copied().ok_or(ShapeError::Index)
    }

    pub fn end(&self) -> Result<P2, ShapeError> {
        self.v.last().copied().ok_or(ShapeError::Index)
    }

    pub fn extents(&self) -> Result<(P2, P2), ShapeError> {
        extents2(&self.v)
    }

    pub fn transform_inplace(&mut self, m: &[f64]) -> Result<(), ShapeError> {
        if self.v.is_empty() {
            return Ok(());
        }
        transform2_inplace(&mut self.v, m)
    }

    pub fn commands(&self) -> Vec<PathCmd> {
        let v = &self.v;
        let mut index = 1;
        let mut out = vec![];
        for &cmd in &self.c {
            match cmd {
                CMD_LINE_TO => {
                    out.push(PathCmd::Line(v[index]));
                    index += 1;
                }
                CMD_CURVE3_TO => {
                    out.push(PathCmd::Curve3 { end: v[index + 1], ctrl: v[index] });
                    index += 2;
                }
                CMD_CURVE4_TO => {
                    out.push(PathCmd::Curve4 {
                        end: v[index + 2],
                        ctrl1: v[index],
                        ctrl2: v[index + 1],
                    });
                    index += 3;
                }
                CMD_MOVE_TO => {
                    out.push(PathCmd::Move(v[index]));
                    index += 1;
                }
                _ => {}
            }
        }
        out
    }

    pub fn has_sub_paths(&self) -> bool {
        self.c.contains(&CMD_MOVE_TO)
    }

    pub fn is_closed(&self) -> bool {
        if self.v.len() > 1 {
            return v2_isclose(self.v[0], self.v[self.v.len() - 1]);
        }
        false
    }

    pub fn has_lines(&self) -> bool {
        self.c.contains(&CMD_LINE_TO)
    }

    pub fn has_curves(&self) -> bool {
        self.c.contains(&CMD_CURVE3_TO) || self.c.contains(&CMD_CURVE4_TO)
    }

    /// Owned copies; the oracle returns numpy views (and `self` for single
    /// paths), see the module docs of the parity test.
    pub fn sub_paths(&self) -> Vec<Path2d> {
        if self.c.is_empty() {
            return vec![];
        }
        if !self.c.contains(&CMD_MOVE_TO) {
            return vec![self.clone()];
        }
        let mut subs: Vec<Path2d> = vec![];
        let (mut vtx_start, mut vtx_index) = (0usize, 0usize);
        let (mut cmd_start, mut cmd_index) = (0usize, 0usize);
        let mut append = |vtx_start: usize, vtx_index: usize, cmd_start: usize, cmd_index: usize| {
            subs.push(Path2d {
                v: self.v[vtx_start..vtx_index + 1].to_vec(),
                c: self.c[cmd_start..cmd_index].to_vec(),
            });
        };
        for &cmd in &self.c {
            match cmd {
                CMD_LINE_TO => vtx_index += 1,
                CMD_CURVE3_TO => vtx_index += 2,
                CMD_CURVE4_TO => vtx_index += 3,
                CMD_MOVE_TO => {
                    append(vtx_start, vtx_index, cmd_start, cmd_index);
                    vtx_index += 1;
                    vtx_start = vtx_index;
                    cmd_start = cmd_index + 1;
                }
                _ => {}
            }
            cmd_index += 1;
        }
        if *self.c.last().unwrap() != CMD_MOVE_TO {
            append(vtx_start, vtx_index, cmd_start, cmd_index);
        }
        subs
    }

    /// `np_support.has_clockwise_orientation` (Cython): note the summation
    /// order, it differs from `ezdxf.math.has_clockwise_orientation`.
    pub fn has_clockwise_orientation(&self) -> Result<bool, ShapeError> {
        if self.has_sub_paths() {
            return Err(ShapeError::Type);
        }
        clockwise_orientation(&self.v)
    }

    pub fn reverse(&mut self) {
        if self.c.is_empty() {
            return;
        }
        if *self.c.last().unwrap() == CMD_MOVE_TO {
            self.c.pop();
            self.v.pop();
        }
        self.c.reverse();
        self.v.reverse();
    }

    pub fn clockwise(&mut self) -> Result<(), ShapeError> {
        if !self.has_clockwise_orientation()? {
            self.reverse();
        }
        Ok(())
    }

    pub fn counter_clockwise(&mut self) -> Result<(), ShapeError> {
        if self.has_clockwise_orientation()? {
            self.reverse();
        }
        Ok(())
    }

    pub fn flattening(&self, distance: f64, segments: i64) -> Result<Vec<P2>, ShapeError> {
        if !distance.is_finite() || distance <= 0.0 {
            return Err(ShapeError::Value);
        }
        if segments < 1 {
            return Err(ShapeError::Value);
        }
        if self.c.is_empty() {
            return Ok(vec![]);
        }
        let v = &self.v;
        let v3 = |p: P2| Vec3::from_xyz(p.0, p.1, 0.0);
        let mut start = v[0];
        let mut out = vec![start];
        let mut index = 1;
        for &cmd in &self.c {
            let end;
            match cmd {
                CMD_LINE_TO | CMD_MOVE_TO => {
                    end = v[index];
                    index += 1;
                    out.push(end);
                }
                CMD_CURVE3_TO => {
                    let (ctrl, e) = (v[index], v[index + 1]);
                    index += 2;
                    end = e;
                    let b = Bezier::new(&[v3(start), v3(ctrl), v3(e)], 3)?;
                    let pts = b.flattening(distance, segments)?;
                    out.extend(pts.iter().skip(1).map(|p| (p.x, p.y)));
                }
                CMD_CURVE4_TO => {
                    let (c1, c2, e) = (v[index], v[index + 1], v[index + 2]);
                    index += 3;
                    end = e;
                    let b = Bezier::new(&[v3(start), v3(c1), v3(c2), v3(e)], 4)?;
                    let pts = b.flattening(distance, segments)?;
                    out.extend(pts.iter().skip(1).map(|p| (p.x, p.y)));
                }
                _ => return Err(ShapeError::Value),
            }
            start = end;
        }
        Ok(out)
    }

    /// `NumpyPath2d.extend`; `self` is left untouched on error.
    pub fn extend(&mut self, paths: &[Path2d]) -> Result<(), ShapeError> {
        let non_empty: Vec<Path2d> = paths.iter().filter(|p| !p.c.is_empty()).cloned().collect();
        if non_empty.is_empty() && self.c.is_empty() {
            return Ok(());
        }
        let (first, rest): (Path2d, Vec<Path2d>) = if self.c.is_empty() {
            (non_empty[0].clone(), non_empty[1..].to_vec())
        } else {
            (self.clone(), non_empty)
        };
        if first.c.is_empty() {
            return Ok(());
        }
        let mut vertices = first.v.clone();
        let mut commands = first.c.clone();
        let mut end = first.end()?;
        for next in &rest {
            if next.c.is_empty() {
                continue;
            }
            if !v2_isclose(end, next.start()?) {
                commands.push(CMD_MOVE_TO);
                vertices.extend_from_slice(&next.v);
            } else {
                if next.v.len() > 1 {
                    vertices.extend_from_slice(&next.v[1..]);
                }
            }
            end = next.end()?;
            commands.extend_from_slice(&next.c);
        }
        self.v = vertices;
        self.c = commands;
        Ok(())
    }

    pub fn concatenate(paths: &[Path2d]) -> Result<Path2d, ShapeError> {
        if paths.is_empty() {
            return Ok(Path2d::empty());
        }
        let mut first = paths[0].clone();
        first.extend(&paths[1..])?;
        Ok(first)
    }
}

/// Cython `_has_clockwise_orientation`; `ValueError` for < 3 vertices.
pub fn clockwise_orientation(v: &[P2]) -> Result<bool, ShapeError> {
    if v.len() < 3 {
        return Err(ShapeError::Value);
    }
    let last = v.len() - 1;
    let closed = isclose(v[0].0, v[last].0, REL_TOL, ABS_TOL)
        && isclose(v[0].1, v[last].1, REL_TOL, ABS_TOL);
    let origin_x = v[0].0;
    let origin_y = v[0].1;
    let mut x1 = 0.0;
    let mut y1 = 0.0;
    let mut s = 0.0;
    for index in 1..v.len() {
        let x2 = v[index].0 - origin_x;
        let y2 = v[index].1 - origin_y;
        s += (x2 - x1) * (y2 + y1);
        x1 = x2;
        y1 = y2;
    }
    if !closed {
        s += (0.0 - x1) * (0.0 + y1);
    }
    Ok(s > 0.0)
}

/// `single_paths()`.
pub fn single_paths(paths: &[Path2d]) -> Vec<Path2d> {
    paths.iter().flat_map(|p| p.sub_paths()).collect()
}

fn path_bbox2d(p: &Path2d) -> Result<Option<dxf_math::bbox::BBox>, ShapeError> {
    if p.v.is_empty() {
        return Ok(None);
    }
    let (lo, hi) = extents2(&p.v)?;
    let min = [lo.0, lo.1, 0.0];
    let max = [hi.0, hi.1, 0.0];
    let mut b = dxf_math::bbox::BBox::empty(2);
    b.extend(&[min, max])?;
    Ok(Some(b))
}

/// `orient_paths()`: outer paths CCW, holes CW.
pub fn orient_paths(paths: &[Path2d]) -> Result<Vec<Path2d>, ShapeError> {
    let subs: Vec<Path2d> = single_paths(paths);
    if subs.len() < 2 {
        return Ok(paths.to_vec());
    }

    #[derive(Clone)]
    struct BoxStruct {
        bbox: dxf_math::bbox::BBox,
        path: Path2d,
    }
    #[derive(Clone)]
    enum Node {
        Path(Path2d),
        List(Vec<Node>),
    }
    enum Raw {
        Box(BoxStruct),
        List(Vec<Raw>),
    }

    fn area(item: &BoxStruct) -> f64 {
        let s = item.bbox.size();
        s[0] * s[1]
    }

    fn separate(
        exterior: &dxf_math::bbox::BBox,
        candidates: Vec<BoxStruct>,
    ) -> Result<(Vec<BoxStruct>, Vec<BoxStruct>), ShapeError> {
        let mut holes: Vec<BoxStruct> = vec![];
        let mut outside: Vec<BoxStruct> = vec![];
        for c in candidates {
            let center = c.bbox.center();
            if exterior.inside(center)? {
                holes.push(c);
            } else {
                outside.push(c);
            }
        }
        Ok((holes, outside))
    }

    fn polygon_structure(mut outside: Vec<BoxStruct>) -> Result<Vec<Raw>, ShapeError> {
        let mut polygons: Vec<Raw> = vec![];
        while let Some(exterior) = outside.pop() {
            let (holes, rest) = separate(&exterior.bbox, outside)?;
            outside = rest;
            let mut polygon: Vec<Raw> = vec![Raw::Box(exterior)];
            if !holes.is_empty() {
                polygon.extend(polygon_structure(holes)?);
            }
            polygons.push(Raw::List(polygon));
        }
        Ok(polygons)
    }

    fn as_nested(raw: Vec<Raw>) -> Vec<Node> {
        raw.into_iter()
            .map(|r| match r {
                Raw::Box(b) => Node::Path(b.path),
                Raw::List(l) => Node::List(as_nested(l)),
            })
            .collect()
    }

    let mut boxed: Vec<BoxStruct> = Vec::new();
    for p in subs {
        if let Some(bbox) = path_bbox2d(&p)? {
            boxed.push(BoxStruct { bbox, path: p });
        }
    }
    boxed.sort_by(|a, b| match area(a).partial_cmp(&area(b)) {
        Some(o) => o,
        None => std::cmp::Ordering::Equal,
    });

    let polygons = as_nested(polygon_structure(boxed)?);

    fn deconstruct(
        nodes: &[Node],
        level: usize,
        ccw: &mut Vec<Path2d>,
        cw: &mut Vec<Path2d>,
    ) -> Result<(), ShapeError> {
        for n in nodes {
            match n {
                Node::List(l) => deconstruct(l, level + 1, ccw, cw)?,
                Node::Path(p) => {
                    let mut q = p.clone();
                    if level % 2 == 1 {
                        q.counter_clockwise()?;
                        ccw.push(q);
                    } else {
                        q.clockwise()?;
                        cw.push(q);
                    }
                }
            }
        }
        Ok(())
    }

    let mut ccw: Vec<Path2d> = vec![];
    let mut cw: Vec<Path2d> = vec![];
    deconstruct(&polygons, 0, &mut ccw, &mut cw)?;
    let mut out = ccw;
    out.extend(cw);
    Ok(out)
}
