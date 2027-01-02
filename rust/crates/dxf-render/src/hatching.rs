//! Mirrors `src/ezdxf/render/hatching.py` (upstream 5e3dc6c95).

use dxf_math::bezier::Bezier;
use dxf_math::constructions::fsum;
use dxf_math::ocs::Ocs;
use dxf_math::pyrandom::Mt19937;
use dxf_math::vec2::Vec2;
use dxf_math::Vec3;
use sha2::{Digest, Sha512};
use std::collections::HashMap;

pub const MIN_HATCH_LINE_DISTANCE: f64 = 1e-4;
const KEY_NDIGITS: usize = 4;
const SORT_NDIGITS: usize = 10;
const ABS_TOL: f64 = 1e-12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HatchError {
    HatchLineDirectionError,
    DenseHatchingLinesError,
    ZeroDivisionError,
    ValueError,
    OverflowError,
    AssertionError,
    DXFAttributeError,
    DXFValueError,
}

impl HatchError {
    pub fn name(self) -> &'static str {
        match self {
            Self::HatchLineDirectionError => "HatchLineDirectionError",
            Self::DenseHatchingLinesError => "DenseHatchingLinesError",
            Self::ZeroDivisionError => "ZeroDivisionError",
            Self::ValueError => "ValueError",
            Self::OverflowError => "OverflowError",
            Self::AssertionError => "AssertionError",
            Self::DXFAttributeError => "DXFAttributeError",
            Self::DXFValueError => "DXFValueError",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HatchEntityKind {
    Hatch,
    MPolygon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HatchPhase {
    Construction,
    Iteration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HatchEntityFailure {
    pub phase: HatchPhase,
    pub error: HatchError,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HatchEntityOutcome {
    pub segments: Vec<(Vec3, Vec3)>,
    pub failure: Option<HatchEntityFailure>,
}

impl HatchEntityOutcome {
    pub fn into_result(self) -> Result<Vec<(Vec3, Vec3)>, HatchError> {
        match self.failure {
            Some(f) => Err(f.error),
            None => Ok(self.segments),
        }
    }
}

#[derive(Debug, Clone)]
pub enum EdgeSpec {
    Line {
        start: Vec2,
        end: Vec2,
    },
    Arc {
        center: Vec2,
        radius: f64,
        start_deg: f64,
        end_deg: f64,
        ccw: bool,
    },
    Ellipse {
        center: Vec2,
        major_axis: Vec2,
        ratio: f64,
        start_deg: f64,
        end_deg: f64,
        ccw: bool,
    },
    Spline {
        control_points: Vec<Vec3>,
        degree: usize,
        knots: Vec<f64>,
        weights: Option<Vec<f64>>,
        fit_points: Vec<Vec3>,
        start_tangent: Option<Vec2>,
        end_tangent: Option<Vec2>,
    },
}

#[derive(Debug, Clone)]
pub enum BoundaryPathSpec {
    Polyline {
        points: Vec<Vec3>,
        closed: bool,
    },
    EdgePath {
        edges: Vec<EdgeSpec>,
    },
    Prebuilt(HPath),
}

#[derive(Debug, Clone)]
pub struct HatchEntitySpec<'a> {
    pub pattern_lines: &'a [PatternLine],
    pub elevation: f64,
    pub extrusion: Vec3,
    pub solid_fill: bool,
    pub has_pattern: bool,
    pub jiggle_origin: bool,
    pub handle: Option<&'a str>,
    pub entity_kind: HatchEntityKind,
    pub offset: Option<Vec2>,
    pub boundary_paths: &'a [BoundaryPathSpec],
    pub max_intersections: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntersectionType {
    None = 0,
    Regular = 1,
    Start = 2,
    End = 3,
    Collinear = 4,
}

const NONE_VEC2: Vec2 = Vec2 { x: f64::NAN, y: f64::NAN };

#[derive(Debug, Clone, Copy)]
pub struct Intersection {
    pub kind: IntersectionType,
    pub p0: Vec2,
    pub p1: Vec2,
}

impl Intersection {
    pub fn none() -> Self {
        Self { kind: IntersectionType::None, p0: NONE_VEC2, p1: NONE_VEC2 }
    }
    pub fn new(kind: IntersectionType, p0: Vec2, p1: Vec2) -> Self {
        Self { kind, p0, p1 }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub start: Vec2,
    pub end: Vec2,
    pub distance: f64,
}

fn isclose(a: Vec2, b: Vec2) -> bool {
    a.isclose(b, 1e-9, ABS_TOL)
}

pub fn isclose3_pub(a: Vec3, b: Vec3) -> bool {
    a.isclose(b, 1e-9, ABS_TOL)
}

fn side_of_line(distance: f64) -> i32 {
    if distance.abs() < 1e-12 {
        0
    } else if distance > 0.0 {
        1
    } else {
        -1
    }
}

fn round_n(x: f64, n: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{:.*}", n, x).parse().unwrap_or(x)
}

fn divmod(vx: f64, wx: f64) -> (f64, f64) {
    let mut m = vx % wx;
    let mut div = (vx - m) / wx;
    if m != 0.0 {
        if (wx < 0.0) != (m < 0.0) {
            m += wx;
            div -= 1.0;
        }
    } else {
        m = 0.0_f64.copysign(wx);
    }
    let floordiv = if div != 0.0 {
        let mut fd = div.floor();
        if div - fd > 0.5 {
            fd += 1.0;
        }
        fd
    } else {
        0.0_f64.copysign(vx / wx)
    };
    (floordiv, m)
}

fn py_min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

#[derive(Debug, Clone, Copy)]
pub struct HatchLine {
    pub origin: Vec2,
    pub direction: Vec2,
    pub distance: f64,
}

impl HatchLine {
    pub fn intersect_line(&self, a: Vec2, b: Vec2, dist_a: f64, dist_b: f64) -> Intersection {
        let side_a = side_of_line(dist_a - self.distance);
        let side_b = side_of_line(dist_b - self.distance);
        if side_a == 0 {
            if side_b == 0 {
                return Intersection::new(IntersectionType::Collinear, a, b);
            }
            return Intersection::new(IntersectionType::Start, a, NONE_VEC2);
        }
        if side_b == 0 {
            return Intersection::new(IntersectionType::End, b, NONE_VEC2);
        }
        if side_a != side_b {
            let factor = ((dist_a - self.distance) / (dist_a - dist_b)).abs();
            return Intersection::new(IntersectionType::Regular, a.lerp(b, factor), NONE_VEC2);
        }
        Intersection::none()
    }

    pub fn intersect_cubic_bezier_curve(
        &self,
        curve: &[Vec3; 4],
    ) -> Result<Vec<Intersection>, HatchError> {
        let p1 = self.origin + self.direction;
        let points = dxf_math::bezier_more::intersection_ray_cubic_bezier_2d(
            (self.origin.x, self.origin.y),
            (p1.x, p1.y),
            &[
                [curve[0].x, curve[0].y],
                [curve[1].x, curve[1].y],
                [curve[2].x, curve[2].y],
                [curve[3].x, curve[3].y],
            ],
        )
        .map_err(|e| match e.name() {
            "ZeroDivisionError" => HatchError::HatchLineDirectionError,
            "OverflowError" => HatchError::OverflowError,
            _ => HatchError::ValueError,
        })?;
        Ok(points
            .into_iter()
            .map(|p| {
                Intersection::new(
                    IntersectionType::Regular,
                    Vec2::from_xy(p[0], p[1]),
                    NONE_VEC2,
                )
            })
            .collect())
    }
}

pub type Seg = (Vec2, Vec2);

#[derive(Debug, Clone)]
pub struct PatternRenderer {
    pub origin: Vec2,
    pub direction: Vec2,
    pub pattern: Vec<f64>,
    pub pattern_length: f64,
}

impl PatternRenderer {
    pub fn new(hatch_line: &HatchLine, pattern: &[f64]) -> Result<Self, HatchError> {
        let abs: Vec<f64> = pattern.iter().map(|e| e.abs()).collect();
        let pattern_length = if abs.iter().any(|v| v.is_infinite()) {
            if abs.iter().any(|v| v.is_nan()) {
                fsum(&abs).map_err(|e| match e.name() { "OverflowError" => HatchError::OverflowError, _ => HatchError::ValueError })?
            } else {
                f64::INFINITY
            }
        } else {
            fsum(&abs).map_err(|e| match e.name() {
                "OverflowError" => HatchError::OverflowError,
                _ => HatchError::ValueError,
            })?
        };
        Ok(Self {
            origin: hatch_line.origin,
            direction: hatch_line.direction,
            pattern: pattern.to_vec(),
            pattern_length,
        })
    }

    fn sequence_origin(&self, index: f64) -> Vec2 {
        self.origin + self.direction * (self.pattern_length * index)
    }

    pub fn render(&self, start: Vec2, end: Vec2) -> Result<Vec<Seg>, HatchError> {
        let mut out = Vec::new();
        if isclose(start, end) {
            return Ok(out);
        }
        let length = self.pattern_length;
        if length < 1e-9 {
            out.push((start, end));
            return Ok(out);
        }
        let (mut start, mut end) = (start, end);
        let direction = self.direction;
        if direction.dot(end - start) < 0.0 {
            std::mem::swap(&mut start, &mut end);
        }
        let origin = self.origin;
        let s_dist = direction.dot(start - origin);
        let e_dist = direction.dot(end - origin);
        let (mut s_index, s_offset) = divmod(s_dist, length);
        let (e_index, e_offset) = divmod(e_dist, length);

        if s_index == e_index {
            self.render_offset_to_offset(s_index, s_offset, e_offset, &mut out);
            return Ok(out);
        }
        if s_offset > 0.0 {
            // Proven nonprogress: upstream Python would hang here when the integer
            // index cannot advance. Non-finite index is unbounded/nonprogressing.
            // This is a deliberate termination safeguard, not parity with a terminating
            // result.
            if !s_index.is_finite() {
                return Err(HatchError::OverflowError);
            }
            let next = s_index + 1.0;
            if !(next > s_index) {
                return Err(HatchError::OverflowError);
            }
            self.render_offset_to_offset(s_index, s_offset, length, &mut out);
            s_index = next;
        }
        if s_index < e_index && (!s_index.is_finite() || !e_index.is_finite()) {
            // Unbounded nonfinite iteration: upstream Python never returns.
            // Deliberate termination safeguard, not parity with a terminating result.
            return Err(HatchError::OverflowError);
        }
        while s_index < e_index {
            // Proven nonprogress: when +1.0 rounds to 0, upstream Python cannot make
            // progress and would hang. A representable advance larger than 1 (ties at
            // 2^53 magnitude) is real progress and terminates upstream. Deliberate
            // termination safeguard, not parity with a terminating result.
            let next = s_index + 1.0;
            if !(next > s_index) {
                return Err(HatchError::OverflowError);
            }
            self.render_full_pattern(s_index, &mut out);
            s_index = next;
        }
        if e_offset > 0.0 {
            self.render_offset_to_offset(s_index, 0.0, e_offset, &mut out);
        }
        Ok(out)
    }

    pub fn render_full_pattern(&self, index: f64, out: &mut Vec<Seg>) {
        let mut start_point = self.sequence_origin(index);
        for &dash in &self.pattern {
            if dash == 0.0 {
                out.push((start_point, start_point));
            } else {
                let end_point = start_point + self.direction * dash.abs();
                if dash > 0.0 {
                    out.push((start_point, end_point));
                }
                start_point = end_point;
            }
        }
    }

    pub fn render_offset_to_offset(&self, index: f64, s_offset: f64, e_offset: f64, out: &mut Vec<Seg>) {
        let origin = self.sequence_origin(index);
        let mut start_point = origin + self.direction * s_offset;
        let mut distance = 0.0;
        for &dash in &self.pattern {
            distance += dash.abs();
            if distance < s_offset {
                continue;
            }
            if dash == 0.0 {
                out.push((start_point, start_point));
            } else {
                let end_point = origin + self.direction * py_min(distance, e_offset);
                if dash > 0.0 {
                    out.push((start_point, end_point));
                }
                if distance >= e_offset {
                    return;
                }
                start_point = end_point;
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct HatchBaseLine {
    pub origin: Vec2,
    pub direction: Vec2,
    pub offset: Vec2,
    pub normal_distance: f64,
    pub line_pattern: Vec<f64>,
    end: Vec2,
}

impl HatchBaseLine {
    pub fn new(
        origin: Vec2,
        direction: Vec2,
        offset: Vec2,
        line_pattern: &[f64],
        min_hatch_line_distance: f64,
    ) -> Result<Self, HatchError> {
        let direction = direction.normalize(1.0).map_err(|_| HatchError::HatchLineDirectionError)?;
        let normal_distance = (direction.x * offset.y - direction.y * offset.x);
        if normal_distance.abs() < min_hatch_line_distance {
            return Err(HatchError::DenseHatchingLinesError);
        }
        let end = origin + direction;
        Ok(Self {
            origin,
            direction,
            offset,
            normal_distance,
            line_pattern: line_pattern.to_vec(),
            end,
        })
    }

    pub fn hatch_line(&self, distance: f64) -> HatchLine {
        let factor = distance / self.normal_distance;
        HatchLine {
            origin: self.origin + self.offset * factor,
            direction: self.direction,
            distance,
        }
    }

    pub fn signed_distance(&self, point: Vec2) -> f64 {
        {
            let a = self.origin - point;
            let b = self.end - point;
            a.x * b.y - a.y * b.x
        }
    }

    pub fn pattern_renderer(&self, distance: f64) -> Result<PatternRenderer, HatchError> {
        PatternRenderer::new(&self.hatch_line(distance), &self.line_pattern)
    }
}

fn round_key(distance: f64) -> f64 {
    round_n(distance, KEY_NDIGITS)
}

fn to_int_or_err(x: f64) -> Result<i64, HatchError> {
    if x.is_nan() {
        return Err(HatchError::ValueError);
    }
    if x.is_infinite() {
        return Err(HatchError::OverflowError);
    }
    // Python int() on a finite float
    Ok(x as i64)
}

fn py_max(values: &[f64]) -> f64 {
    // Python max() semantics: first wins unless a later value is strictly greater.
    // Comparisons with nan are false, so nan stays if it is the first element.
    let mut it = values.iter().copied();
    let Some(mut best) = it.next() else { return f64::NAN; };
    for v in it {
        if v > best {
            best = v;
        }
    }
    best
}

fn py_min_val(values: &[f64]) -> f64 {
    let mut it = values.iter().copied();
    let Some(mut best) = it.next() else { return f64::NAN; };
    for v in it {
        if v < best {
            best = v;
        }
    }
    best
}

pub fn hatch_line_distances(point_distances: &[f64], normal_distance: f64) -> Result<Vec<f64>, HatchError> {
    let mut out = Vec::new();
    for d in iter_hatch_line_distances(point_distances, normal_distance)? {
        out.push(d);
    }
    Ok(out)
}

pub fn iter_hatch_line_distances(
    point_distances: &[f64],
    normal_distance: f64,
) -> Result<impl Iterator<Item = f64> + '_, HatchError> {
    if normal_distance == 0.0 {
        return Err(HatchError::AssertionError);
    }
    let normal_factors: Vec<f64> = point_distances.iter().map(|d| d / normal_distance).collect();
    let max_line_number = to_int_or_err(py_max(&normal_factors).ceil())?;
    let min_line_number = to_int_or_err(py_min_val(&normal_factors).ceil())?;
    let nd = normal_distance;
    Ok((min_line_number..max_line_number).map(move |n| nd * (n as f64)))
}

pub type Hit = (Intersection, f64);

pub fn intersect_polygon(baseline: &HatchBaseLine, polygon: &[Vec2]) -> (Vec<Hit>, Result<(), HatchError>) {
    let mut out = Vec::new();
    let mut emit = |h: Hit| -> Result<(), HatchError> {
        out.push(h);
        Ok(())
    };
    let r = visit_intersect_polygon(baseline, polygon, &mut emit);
    (out, r)
}

pub fn visit_intersect_polygon(baseline: &HatchBaseLine, polygon: &[Vec2], emit: &mut dyn FnMut(Hit) -> Result<(), HatchError>) -> Result<(), HatchError> {
    let mut count = polygon.len();
    if count < 3 {
        return Ok(());
    }
    if isclose(polygon[0], polygon[count - 1]) {
        count -= 1;
        if count < 3 {
            return Ok(());
        }
    }
    let mut prev_point = polygon[count - 1];
    let mut dist_prev = baseline.signed_distance(prev_point);
    for &point in polygon.iter().take(count) {
        let dist_point = baseline.signed_distance(point);
        for hatch_line_distance in iter_hatch_line_distances(&[dist_prev, dist_point], baseline.normal_distance)? {
            let hatch_line = baseline.hatch_line(hatch_line_distance);
            let ip = hatch_line.intersect_line(prev_point, point, dist_prev, dist_point);
            if ip.kind != IntersectionType::None && ip.kind != IntersectionType::Collinear {
                emit((ip, hatch_line_distance))?;
            }
        }
        prev_point = point;
        dist_prev = dist_point;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
pub enum PathCmd {
    Move(Vec3),
    Line(Vec3),
    Curve3 { end: Vec3, ctrl: Vec3 },
    Curve4 { end: Vec3, ctrl1: Vec3, ctrl2: Vec3 },
}

impl PathCmd {
    fn end(&self) -> Vec3 {
        match *self {
            Self::Move(e) | Self::Line(e) => e,
            Self::Curve3 { end, .. } | Self::Curve4 { end, .. } => end,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HPath {
    pub start: Vec3,
    pub cmds: Vec<PathCmd>,
}

pub enum PathElement {
    Line(Vec2, Vec2),
    Cubic([Vec3; 4]),
}

fn v2(p: Vec3) -> Vec2 {
    Vec2::from_xy(p.x, p.y)
}

fn isclose3(a: Vec3, b: Vec3) -> bool {
    a.isclose(b, 1e-9, ABS_TOL)
}

/// Convert an ellipse edge (explicit hatch boundary edge inputs) into an `HPath`.
///
/// Mirrors Python `from_hatch_edge_path` ellipse handling:
/// angles are in degrees in ccw orientation; params come from `angle_to_param`.
/// Curves are reversed when the path end matches the curve end, as
/// `tools.add_bezier4p` does.
pub fn ellipse_edge_to_hpath(
    center: Vec2,
    major: Vec2,
    ratio: f64,
    start_angle: f64,
    end_angle: f64,
    _ccw: bool,
) -> Result<HPath, HatchError> {
    let start_param =
        dxf_math::ellipse::angle_to_param(ratio, start_angle.to_radians())
            .map_err(|_| HatchError::ZeroDivisionError)?;
    let end_param = if end_angle != 0.0 && (end_angle % 360.0).abs() < 1e-12 {
        std::f64::consts::TAU
    } else {
        dxf_math::ellipse::angle_to_param(ratio, end_angle.to_radians())
            .map_err(|_| HatchError::ZeroDivisionError)?
    };
    let center3 = Vec3::from_xyz(center.x, center.y, 0.0);
    let major3 = Vec3::from_xyz(major.x, major.y, 0.0);
    let extrusion = Vec3::from_xyz(0.0, 0.0, 1.0);
    let curves = dxf_math::bezier::cubic_bezier_from_ellipse(
        center3,
        major3,
        extrusion,
        ratio,
        start_param,
        end_param,
        1,
    )
    .map_err(|e| match e.name() {
        "OverflowError" => HatchError::OverflowError,
        "ZeroDivisionError" => HatchError::ZeroDivisionError,
        _ => HatchError::ValueError,
    })?;
    // Match Python from_hatch_edge_path() -> add_ellipse(): path.start is
    // ConstructionEllipse.start_point() (normalized-axis vertex). The bezier's
    // first control point can differ by a few ULPs.
    let eg = dxf_math::ellipse::EllipseGeom::new(
        center3,
        major3,
        extrusion,
        ratio,
        start_param,
        end_param,
        true,
    )
    .map_err(|e| match e.name() {
        "OverflowError" => HatchError::OverflowError,
        "ZeroDivisionError" => HatchError::ZeroDivisionError,
        _ => HatchError::ValueError,
    })?;
    let start = eg.start_point().map_err(|e| match e.name() {
        "ZeroDivisionError" => HatchError::ZeroDivisionError,
        _ => HatchError::ValueError,
    })?;
    if curves.is_empty() {
        // Degenerate ellipse edge (e.g. start_param ~= end_param). Python's
        // add_ellipse produces no commands and hatch_entity yields no segments.
        return Ok(HPath { start, cmds: Vec::new() });
    }
    let end = curves.last().unwrap()[3];
    let cmds: Vec<PathCmd> = if isclose3(start, end) {
        curves
            .iter()
            .rev()
            .map(|c| PathCmd::Curve4 {
                end: c[0],
                ctrl1: c[2],
                ctrl2: c[1],
            })
            .collect()
    } else {
        curves
            .iter()
            .map(|c| PathCmd::Curve4 {
                end: c[3],
                ctrl1: c[1],
                ctrl2: c[2],
            })
            .collect()
    };
    Ok(HPath { start, cmds })
}

fn quadratic_to_cubic(start: Vec3, control: Vec3, end: Vec3) -> Result<[Vec3; 4], HatchError> {
    dxf_math::bezier_more::quadratic_to_cubic_bezier(&[start, control, end])
        .map_err(|e| match e.name() { "OverflowError" => HatchError::OverflowError, _ => HatchError::ValueError })
}

pub fn path_elements(path: &HPath) -> Result<Vec<PathElement>, HatchError> {
    let mut out = Vec::new();
    if path.cmds.is_empty() {
        return Ok(out);
    }
    let mut start = path.start;
    let mut path_start = start;
    for cmd in &path.cmds {
        let end = cmd.end();
        match *cmd {
            PathCmd::Move(_) => {
                if !isclose3(path_start, start) {
                    out.push(PathElement::Line(v2(start), v2(path_start)));
                }
                path_start = end;
            }
            PathCmd::Line(_) => {
                if !isclose3(start, end) {
                    out.push(PathElement::Line(v2(start), v2(end)));
                }
            }
            PathCmd::Curve4 { ctrl1, ctrl2, .. } => out.push(PathElement::Cubic([start, ctrl1, ctrl2, end])),
            PathCmd::Curve3 { ctrl, .. } => out.push(PathElement::Cubic(quadratic_to_cubic(start, ctrl, end)?)),
        }
        start = end;
    }
    if !isclose3(path_start, start) {
        out.push(PathElement::Line(v2(start), v2(path_start)));
    }
    Ok(out)
}

pub fn intersect_path(baseline: &HatchBaseLine, path: &HPath) -> (Vec<Hit>, Result<(), HatchError>) {
    let mut out = Vec::new();
    let mut emit = |h: Hit| -> Result<(), HatchError> {
        out.push(h);
        Ok(())
    };
    let r = visit_intersect_path(baseline, path, &mut emit);
    (out, r)
}

pub fn visit_intersect_path(baseline: &HatchBaseLine, path: &HPath, emit: &mut dyn FnMut(Hit) -> Result<(), HatchError>) -> Result<(), HatchError> {
    for el in path_elements(path)? {
        match el {
            PathElement::Cubic(cp) => {
                let dists: Vec<f64> = cp.iter().map(|p| baseline.signed_distance(v2(*p))).collect();
                for d in iter_hatch_line_distances(&dists, baseline.normal_distance)? {
                    for ip in baseline.hatch_line(d).intersect_cubic_bezier_curve(&cp)? {
                        emit((ip, d))?;
                    }
                }
            }
            PathElement::Line(a, b) => {
                let dist_a = baseline.signed_distance(a);
                let dist_b = baseline.signed_distance(b);
                for d in iter_hatch_line_distances(&[dist_a, dist_b], baseline.normal_distance)? {
                    let ip = baseline.hatch_line(d).intersect_line(a, b, dist_a, dist_b);
                    if ip.kind != IntersectionType::None && ip.kind != IntersectionType::Collinear {
                        emit((ip, d))?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn line_segments(vertices: &mut [Intersection], distance: f64) -> Vec<Line> {
    let mut out = Vec::new();
    if vertices.len() < 2 {
        return out;
    }
    // process only REGULAR, START, END (filter COLLINEAR before sort)
    let mut intersections: Vec<Intersection> = vertices
        .iter()
        .copied()
        .filter(|p| p.kind != IntersectionType::None && p.kind != IntersectionType::Collinear)
        .collect();
    intersections.sort_by(|a, b| {
        let ka = Vec2::from_xy(round_n(a.p0.x, SORT_NDIGITS), round_n(a.p0.y, SORT_NDIGITS));
        let kb = Vec2::from_xy(round_n(b.p0.x, SORT_NDIGITS), round_n(b.p0.y, SORT_NDIGITS));
        match ka.x.partial_cmp(&kb.x).unwrap_or(std::cmp::Ordering::Equal) {
            std::cmp::Ordering::Equal => ka.y.partial_cmp(&kb.y).unwrap_or(std::cmp::Ordering::Equal),
            o => o,
        }
    });
    let mut inside = false;
    let mut prev_point: Option<Vec2> = None;
    for ip in intersections.iter() {
        let point = ip.p0;
        let Some(pp) = prev_point else {
            inside = true;
            prev_point = Some(point);
            continue;
        };
        if inside {
            out.push(Line { start: pp, end: point, distance });
        }
        inside = !inside;
        prev_point = Some(point);
    }
    out
}

fn hatch_geometry_collect<G, F>(
    baseline: &HatchBaseLine,
    geometries: &[G],
    mut visit: F,
    terminate: &mut Option<&mut dyn FnMut() -> bool>,
    mut max_intersections: i64,
    out: &mut Vec<Line>,
) -> Result<i64, HatchError>
where
    F: FnMut(&HatchBaseLine, &G, &mut (dyn FnMut(Hit) -> Result<(), HatchError>)) -> Result<(), HatchError>,
{
    let mut order: Vec<(f64, Vec<Intersection>)> = Vec::new();
    let mut index: HashMap<u64, usize> = HashMap::new();
    for geometry in geometries {
        if let Some(t) = terminate.as_deref_mut() {
            if t() {
                return Ok(max_intersections);
            }
        }
        let mut handle_hit = |(ip, distance): Hit| -> Result<(), HatchError> {
            if max_intersections <= 0 {
                return Err(HatchError::DenseHatchingLinesError);
            }
            max_intersections -= 1;
            let key = round_key(distance);
            let bits = (key + 0.0).to_bits();
            let slot = *index.entry(bits).or_insert_with(|| {
                order.push((key, Vec::new()));
                order.len() - 1
            });
            order[slot].1.push(ip);
            Ok(())
        };
        {
            let emit: &mut dyn FnMut(Hit) -> Result<(), HatchError> = &mut handle_hit;
            visit(baseline, geometry, emit)?;
        }
    }

    for (distance, vertices) in order.iter_mut() {
        if let Some(t) = terminate.as_deref_mut() {
            if t() {
                return Ok(max_intersections);
            }
        }
        let distance = *distance;
        let mut cur: Option<(Vec2, Vec2)> = None;
        for line in line_segments(vertices, distance) {
            match cur {
                None => cur = Some((line.start, line.end)),
                Some((s, e)) => {
                    if isclose(line.start, e) {
                        cur = Some((s, line.end));
                    } else {
                        out.push(Line { start: s, end: e, distance });
                        cur = Some((line.start, line.end));
                    }
                }
            }
        }
        if let Some((s, e)) = cur {
            out.push(Line { start: s, end: e, distance });
        }
    }
    Ok(max_intersections)
}

pub fn hatch_polygons(
    baseline: &HatchBaseLine,
    polygons: &[Vec<Vec2>],
    terminate: Option<&mut dyn FnMut() -> bool>,
    max_intersections: i64,
    out: &mut Vec<Line>,
) -> Result<i64, HatchError> {
    let mut term = terminate;
    hatch_geometry_collect(
        baseline,
        polygons,
        |b, poly, emit| visit_intersect_polygon(b, poly, emit),
        &mut term,
        max_intersections,
        out,
    )
}

pub fn hatch_paths(
    baseline: &HatchBaseLine,
    paths: &[HPath],
    terminate: Option<&mut dyn FnMut() -> bool>,
    max_intersections: i64,
    out: &mut Vec<Line>,
) -> Result<i64, HatchError> {
    let mut term = terminate;
    hatch_geometry_collect(
        baseline,
        paths,
        |b, path, emit| visit_intersect_path(b, path, emit),
        &mut term,
        max_intersections,
        out,
    )
}

// Old-style wrappers for existing callers
pub fn hatch_polygons_simple(baseline: &HatchBaseLine, polygons: &[Vec<Vec2>]) -> Vec<Line> {
    let mut out = Vec::new();
    let _ = hatch_polygons(baseline, polygons, None, i64::MAX, &mut out);
    out
}

pub fn hatch_paths_simple(baseline: &HatchBaseLine, paths: &[HPath]) -> Result<Vec<Line>, HatchError> {
    let mut out = Vec::new();
    hatch_paths(baseline, paths, None, i64::MAX, &mut out)?;
    Ok(out)
}

pub fn hatch_pattern_lines(
    baselines: &[HatchBaseLine],
    paths: &[HPath],
    terminate: Option<&mut dyn FnMut() -> bool>,
    max_intersections: i64,
) -> Result<Vec<Seg>, HatchError> {
    let mut out = Vec::new();
    hatch_pattern_lines_into(baselines, paths, terminate, max_intersections, &mut out)?;
    Ok(out)
}

pub fn hatch_pattern_lines_into(
    baselines: &[HatchBaseLine],
    paths: &[HPath],
    mut terminate: Option<&mut dyn FnMut() -> bool>,
    mut max_intersections: i64,
    out: &mut Vec<Seg>,
) -> Result<(), HatchError> {
    for baseline in baselines {
        let mut lines = Vec::new();
        let rem = hatch_geometry_collect(
            baseline,
            paths,
            |b, path, emit| visit_intersect_path(b, path, emit),
            &mut terminate,
            max_intersections,
            &mut lines,
        );
        match rem {
            Ok(rem) => {
                max_intersections = rem;
                for line in lines {
                    let renderer = baseline.pattern_renderer(line.distance)?;
                    out.extend(renderer.render(line.start, line.end)?);
                }
            }
            Err(e) => {
                // lines before error are in `lines`; render them? Python yields lines from
                // generator; if generator raises, already yielded lines were yielded.
                for line in lines {
                    let renderer = baseline.pattern_renderer(line.distance)?;
                    out.extend(renderer.render(line.start, line.end)?);
                }
                return Err(e);
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct PatternLine {
    pub angle: f64,
    pub base_point: Vec2,
    pub offset: Vec2,
    pub dash_length_items: Vec<f64>,
}

fn python_random_seed_words_from_text(text: &str) -> Vec<u32> {
    let mut data = text.as_bytes().to_vec();
    let mut hasher = Sha512::new();
    hasher.update(text.as_bytes());
    let digest = hasher.finalize();
    data.extend_from_slice(&digest);
    // big-endian integer -> 32-bit words, lowest first
    // take bytes as big-endian number, produce little-endian 32-bit words
    let mut words: Vec<u32> = Vec::new();
    // process from least significant byte (end of data) upward in 4-byte chunks
    let len = data.len();
    // number of 32-bit words
    let nwords = (len + 3) / 4;
    for i in 0..nwords {
        // word i is bits 32*i .. 32*i+31, lowest first
        // byte index from end: len-1 is least significant
        let mut w: u32 = 0;
        for j in 0..4 {
            let bitpos = i * 4 + j; // byte offset from least significant
            if bitpos < len {
                let byte = data[len - 1 - bitpos];
                w |= (byte as u32) << (8 * j);
            }
        }
        words.push(w);
    }
    // trim trailing zeros? Python int has no trailing zero words, but keep as is; seed_words handles.
    while words.len() > 1 && *words.last().unwrap() == 0 {
        words.pop();
    }
    if words.is_empty() { words.push(0); }
    words
}

fn jiggle_factor(seed_text: &str) -> f64 {
    let words = python_random_seed_words_from_text(seed_text);
    let mut rng = Mt19937::seed_words(&words);
    // Python random.random() uses getrandbits(53) / 2**53
    let a = rng.genrand_u32() >> 5; // 27 bits
    let b = rng.genrand_u32() >> 6; // 26 bits
    let val = ((a as f64) * 67108864.0 + (b as f64)) / 9007199254740992.0;
    val * 0.0007 + 0.0003
}

pub fn pattern_baselines_from_entity_partial(
    lines: &[PatternLine],
    min_hatch_line_distance: f64,
    jiggle_origin: bool,
    handle: Option<&str>,
) -> (Vec<HatchBaseLine>, Result<(), HatchError>) {
    if lines.is_empty() {
        return (Vec::new(), Ok(()));
    }
    let mut jiggle_offset = Vec2::from_xy(0.0, 0.0);
    if jiggle_origin {
        let seed = handle.unwrap_or("42");
        let seed = if seed.is_empty() { "42" } else { seed };
        let offsets: Vec<f64> = lines.iter().map(|l| l.offset.magnitude()).collect();
        if !offsets.is_empty() {
            let mean = offsets.iter().sum::<f64>() / offsets.len() as f64;
            let words = python_random_seed_words_from_text(seed);
            let mut rng = Mt19937::seed_words(&words);
            let r1 = {
                let a = rng.genrand_u32() >> 5;
                let b = rng.genrand_u32() >> 6;
                ((a as f64) * 67108864.0 + (b as f64)) / 9007199254740992.0
            };
            let r2 = {
                let a = rng.genrand_u32() >> 5;
                let b = rng.genrand_u32() >> 6;
                ((a as f64) * 67108864.0 + (b as f64)) / 9007199254740992.0
            };
            let x = (r1 * 0.0007 + 0.0003) * mean;
            let y = (r2 * 0.0007 + 0.0003) * mean;
            jiggle_offset = Vec2::from_xy(x, y);
        }
    }
    pattern_baselines_partial(lines, min_hatch_line_distance, jiggle_offset)
}

pub fn pattern_baselines_from_entity(
    lines: &[PatternLine],
    min_hatch_line_distance: f64,
    jiggle_origin: bool,
    handle: Option<&str>,
) -> Result<Vec<HatchBaseLine>, HatchError> {
    let (out, r) = pattern_baselines_from_entity_partial(lines, min_hatch_line_distance, jiggle_origin, handle);
    r.map(|_| out)
}

/// Old name kept for callers; uses explicit jiggle offset.
pub fn pattern_baselines_partial(
    lines: &[PatternLine],
    min_hatch_line_distance: f64,
    jiggle: Vec2,
) -> (Vec<HatchBaseLine>, Result<(), HatchError>) {
    let mut out = Vec::new();
    for l in lines {
        let r = l.angle.to_radians();
        let direction = Vec2::from_xy(r.cos(), r.sin());
        match HatchBaseLine::new(
            l.base_point + jiggle,
            direction,
            l.offset,
            &l.dash_length_items,
            min_hatch_line_distance,
        ) {
            Ok(b) => out.push(b),
            Err(e) => return (out, Err(e)),
        }
    }
    (out, Ok(()))
}

pub fn pattern_baselines(
    lines: &[PatternLine],
    min_hatch_line_distance: f64,
    jiggle: Vec2,
) -> Result<Vec<HatchBaseLine>, HatchError> {
    let (out, r) = pattern_baselines_partial(lines, min_hatch_line_distance, jiggle);
    r.map(|_| out)
}

fn arc_edge_to_hpath(
    center: Vec2,
    radius: f64,
    start_deg: f64,
    end_deg: f64,
    ccw: bool,
) -> Result<HPath, HatchError> {
    ellipse_edge_to_hpath(
        center,
        Vec2::from_xy(radius, 0.0),
        1.0,
        start_deg,
        end_deg,
        ccw,
    )
}

fn validate_boundary_specs(paths: &[BoundaryPathSpec]) -> Result<(), HatchError> {
    for path in paths {
        if let BoundaryPathSpec::EdgePath { edges } = path {
            for edge in edges {
                if let EdgeSpec::Ellipse { ratio, .. } = edge {
                    if *ratio > 1.0 {
                        // Upstream EdgePath.add_ellipse() rejects ratio > 1.0.
                        return Err(HatchError::DXFValueError);
                    }
                }
            }
        }
    }
    Ok(())
}

fn hpath_end(path: &HPath) -> Vec3 {
    path.cmds.last().map(|cmd| cmd.end()).unwrap_or(path.start)
}

fn hpath_is_closed(path: &HPath) -> bool {
    !path.cmds.is_empty() && path.start.distance(hpath_end(path)) <= ABS_TOL
}

fn hpath_close(path: &mut HPath) {
    if !hpath_is_closed(path) {
        let start = path.start;
        path.cmds.push(PathCmd::Line(start));
    }
}

fn hpath_reversed(path: &HPath) -> HPath {
    if path.cmds.is_empty() {
        return path.clone();
    }
    let mut prev_start = path.start;
    let mut reversed: Vec<PathCmd> = Vec::with_capacity(path.cmds.len());
    for cmd in &path.cmds {
        let rev = match *cmd {
            PathCmd::Move(_) => PathCmd::Move(prev_start),
            PathCmd::Line(_) => PathCmd::Line(prev_start),
            PathCmd::Curve3 { ctrl, .. } => PathCmd::Curve3 { end: prev_start, ctrl },
            PathCmd::Curve4 { ctrl1, ctrl2, .. } => PathCmd::Curve4 {
                end: prev_start,
                ctrl1: ctrl2,
                ctrl2: ctrl1,
            },
        };
        reversed.push(rev);
        prev_start = cmd.end();
    }
    reversed.reverse();
    HPath {
        start: hpath_end(path),
        cmds: reversed,
    }
}

fn hpath_append_path(dst: &mut HPath, src: &HPath) {
    if src.cmds.is_empty() {
        return;
    }
    if !dst.cmds.is_empty() {
        if hpath_end(dst).distance(src.start) > ABS_TOL {
            dst.cmds.push(PathCmd::Line(src.start));
        }
    } else {
        dst.start = src.start;
    }
    dst.cmds.extend(src.cmds.iter().cloned());
}

fn boundary_path_to_hpath(spec: &BoundaryPathSpec) -> Result<Vec<HPath>, HatchError> {
    match spec {
        BoundaryPathSpec::Prebuilt(p) => Ok(vec![p.clone()]),
        BoundaryPathSpec::Polyline { points, closed } => {
            if points.len() < 2 {
                return Ok(Vec::new());
            }
            let mut cmds: Vec<PathCmd> = points.iter().skip(1).copied().map(PathCmd::Line).collect();
            if *closed {
                let last = *points.last().unwrap();
                let first = points[0];
                if (last.x - first.x).abs() > 1e-12 || (last.y - first.y).abs() > 1e-12 {
                    cmds.push(PathCmd::Line(first));
                }
            }
            Ok(vec![HPath {
                start: points[0],
                cmds,
            }])
        }
        BoundaryPathSpec::EdgePath { edges } => {
            let mut loops: Vec<HPath> = Vec::new();
            let mut loop_path: Option<HPath> = None;
            for edge in edges {
                let next_segment = match edge {
                    EdgeSpec::Line { start: s2, end: e2 } => Some(HPath {
                        start: Vec3::from_xyz(s2.x, s2.y, 0.0),
                        cmds: vec![PathCmd::Line(Vec3::from_xyz(e2.x, e2.y, 0.0))],
                    }),
                    EdgeSpec::Arc {
                        center,
                        radius,
                        start_deg,
                        end_deg,
                        ccw,
                    } => {
                        if radius.abs() > ABS_TOL {
                            Some(arc_edge_to_hpath(*center, *radius, *start_deg, *end_deg, *ccw)?)
                        } else {
                            None
                        }
                    }
                    EdgeSpec::Ellipse {
                        center,
                        major_axis,
                        ratio,
                        start_deg,
                        end_deg,
                        ccw,
                    } => {
                        // Upstream from_hatch_edge_path() skips ellipse edges when
                        // the major axis is null.
                        if major_axis.is_null() {
                            None
                        } else {
                            Some(ellipse_edge_to_hpath(
                                *center,
                                *major_axis,
                                *ratio,
                                *start_deg,
                                *end_deg,
                                *ccw,
                            )?)
                        }
                    }
                    EdgeSpec::Spline {
                        control_points,
                        degree,
                        knots,
                        weights,
                        fit_points,
                        start_tangent,
                        end_tangent,
                    } => {
                        let spline = if !control_points.is_empty() {
                            dxf_math::bspline::BSpline::new(
                                control_points.clone(),
                                (*degree as i64) + 1,
                                Some(knots.clone()),
                                weights.clone(),
                            )
                            .map_err(|e| match e {
                                dxf_math::constructions::GeoError::DxfValue => {
                                    HatchError::DXFValueError
                                }
                                _ => HatchError::ValueError,
                            })?
                        } else if !fit_points.is_empty() {
                            let tangents = match (start_tangent.as_ref(), end_tangent.as_ref()) {
                                (Some(st), Some(et)) if !st.is_null() && !et.is_null() => {
                                    Some(vec![
                                        Vec3::from_xyz(st.x, st.y, 0.0),
                                        Vec3::from_xyz(et.x, et.y, 0.0),
                                    ])
                                }
                                _ => None,
                            };
                            dxf_math::bspline::fit_points_to_cad_cv(
                                fit_points,
                                tangents.as_deref(),
                            )
                            .map_err(|e| match e {
                                dxf_math::constructions::GeoError::DxfValue => {
                                    HatchError::DXFValueError
                                }
                                _ => HatchError::ValueError,
                            })?
                        } else {
                            continue;
                        };
                        let p0 = spline.point(0.0).map_err(|e| match e.name() {
                            "ZeroDivisionError" => HatchError::ZeroDivisionError,
                            "OverflowError" => HatchError::OverflowError,
                            _ => HatchError::ValueError,
                        })?;
                        let mut curves: Vec<Vec<Vec3>> = if spline.degree() == 3
                            && !spline.is_rational()
                            && spline.is_clamped()
                        {
                            spline
                                .bezier_decomposition()
                                .map_err(|_| HatchError::ValueError)?
                        } else {
                            spline
                                .cubic_bezier_approximation(4, None)
                                .map_err(|e| match e.name() {
                                    "ZeroDivisionError" => HatchError::ZeroDivisionError,
                                    "OverflowError" => HatchError::OverflowError,
                                    _ => HatchError::ValueError,
                                })?
                                .into_iter()
                                .map(|b| b.control_points())
                                .collect()
                        };
                        // Mirror Python add_bezier4p connection semantics on the
                        // fresh per-edge segment.
                        if !curves.is_empty() {
                            let last_end = curves.last().and_then(|cv| cv.last().copied());
                            if let Some(end_pt) = last_end {
                                if isclose3(p0, end_pt) {
                                    curves = curves
                                        .into_iter()
                                        .rev()
                                        .map(|mut cv| {
                                            cv.reverse();
                                            cv
                                        })
                                        .collect();
                                }
                            }
                        }
                        let mut segment = HPath {
                            start: p0,
                            cmds: Vec::new(),
                        };
                        let mut seg_cur: Option<Vec3> = Some(p0);
                        for curve in curves {
                            if curve.len() == 4 {
                                let s = curve[0];
                                let ctrl1 = curve[1];
                                let ctrl2 = curve[2];
                                let end = curve[3];
                                if let Some(c) = seg_cur {
                                    if !isclose3(c, s) {
                                        segment.cmds.push(PathCmd::Line(s));
                                    }
                                }
                                let linear = s.isclose(ctrl1, 1e-15, 0.0)
                                    && end.isclose(ctrl2, 1e-15, 0.0);
                                if linear {
                                    if !isclose3(s, end) {
                                        segment.cmds.push(PathCmd::Line(end));
                                    }
                                } else {
                                    segment.cmds.push(PathCmd::Curve4 { end, ctrl1, ctrl2 });
                                }
                                seg_cur = Some(end);
                            } else if curve.len() == 3 {
                                let s = curve[0];
                                let ctrl = curve[1];
                                let end = curve[2];
                                if let Some(c) = seg_cur {
                                    if !isclose3(c, s) {
                                        segment.cmds.push(PathCmd::Line(s));
                                    }
                                }
                                segment.cmds.push(PathCmd::Curve3 { end, ctrl });
                                seg_cur = Some(end);
                            } else if let Some(end) = curve.last().copied() {
                                if let Some(c) = seg_cur {
                                    if !isclose3(c, end) {
                                        segment.cmds.push(PathCmd::Line(end));
                                        seg_cur = Some(end);
                                    }
                                } else {
                                    segment.cmds.push(PathCmd::Line(end));
                                    seg_cur = Some(end);
                                }
                            }
                        }
                        Some(segment)
                    }
                };
                let Some(next_segment) = next_segment else {
                    continue;
                };
                if loop_path.is_none() {
                    loop_path = Some(next_segment);
                    continue;
                }
                let mut lp = loop_path.take().unwrap();
                let loop_start = lp.start;
                let loop_end = hpath_end(&lp);
                let next_start = next_segment.start;
                let next_end = hpath_end(&next_segment);
                if isclose3(loop_end, next_start) {
                    hpath_append_path(&mut lp, &next_segment);
                    loop_path = Some(lp);
                } else if isclose3(loop_end, next_end) {
                    let rev = hpath_reversed(&next_segment);
                    hpath_append_path(&mut lp, &rev);
                    loop_path = Some(lp);
                } else if isclose3(loop_start, next_end) {
                    let mut next = next_segment;
                    hpath_append_path(&mut next, &lp);
                    loop_path = Some(next);
                } else if isclose3(loop_start, next_start) {
                    let mut rev = hpath_reversed(&lp);
                    hpath_append_path(&mut rev, &next_segment);
                    loop_path = Some(rev);
                } else if hpath_is_closed(&lp) {
                    loops.push(lp);
                    loop_path = Some(next_segment);
                } else {
                    hpath_append_path(&mut lp, &next_segment);
                    loop_path = Some(lp);
                }
            }
            if let Some(mut lp) = loop_path {
                hpath_close(&mut lp);
                loops.push(lp);
            }
            Ok(loops)
        }
    }
}

fn boundary_paths_to_hpaths(paths: &[BoundaryPathSpec]) -> Result<Vec<HPath>, HatchError> {
    let mut out = Vec::new();
    for p in paths {
        out.extend(boundary_path_to_hpath(p)?);
    }
    Ok(out)
}

pub fn hatch_entity(spec: &HatchEntitySpec<'_>) -> HatchEntityOutcome {
    let offset = match spec.entity_kind {
        HatchEntityKind::Hatch => {
            if spec.offset.is_some() {
                return HatchEntityOutcome {
                    segments: Vec::new(),
                    failure: Some(HatchEntityFailure {
                        phase: HatchPhase::Construction,
                        error: HatchError::DXFAttributeError,
                    }),
                };
            }
            Vec2::new()
        }
        HatchEntityKind::MPolygon => spec.offset.unwrap_or_else(Vec2::new),
    };
    if let Err(e) = validate_boundary_specs(spec.boundary_paths) {
        return HatchEntityOutcome {
            segments: Vec::new(),
            failure: Some(HatchEntityFailure {
                phase: HatchPhase::Construction,
                error: e,
            }),
        };
    }
    if spec.solid_fill || (!spec.has_pattern && spec.pattern_lines.is_empty()) {
        return HatchEntityOutcome {
            segments: Vec::new(),
            failure: None,
        };
    }
    if spec.pattern_lines.is_empty() {
        return HatchEntityOutcome {
            segments: Vec::new(),
            failure: None,
        };
    }
    if !spec.extrusion.x.is_finite()
        || !spec.extrusion.y.is_finite()
        || !spec.extrusion.z.is_finite()
    {
        return HatchEntityOutcome {
            segments: Vec::new(),
            failure: Some(HatchEntityFailure {
                phase: HatchPhase::Iteration,
                error: HatchError::ValueError,
            }),
        };
    }
    let paths = match boundary_paths_to_hpaths(spec.boundary_paths) {
        Ok(p) => p,
        Err(e) => {
            return HatchEntityOutcome {
                segments: Vec::new(),
                failure: Some(HatchEntityFailure {
                    phase: HatchPhase::Iteration,
                    error: e,
                }),
            }
        }
    };
    let ocs = Ocs::new(spec.extrusion);
    let (baselines, bl_res) = pattern_baselines_from_entity_partial(
        spec.pattern_lines,
        MIN_HATCH_LINE_DISTANCE,
        spec.jiggle_origin,
        spec.handle,
    );
    let mut out = Vec::new();
    if let Err(e) = bl_res {
        let render_res = hatch_entity_lines_into(
            &baselines,
            &paths,
            &ocs,
            spec.elevation,
            offset,
            None,
            spec.max_intersections,
            &mut out,
        );
        let err = match render_res {
            Err(re) => re,
            Ok(()) => e,
        };
        return HatchEntityOutcome {
            segments: out,
            failure: Some(HatchEntityFailure {
                phase: HatchPhase::Iteration,
                error: err,
            }),
        };
    }
    let render_res = hatch_entity_lines_into(
        &baselines,
        &paths,
        &ocs,
        spec.elevation,
        offset,
        None,
        spec.max_intersections,
        &mut out,
    );
    match render_res {
        Ok(()) => HatchEntityOutcome {
            segments: out,
            failure: None,
        },
        Err(e) => HatchEntityOutcome {
            segments: out,
            failure: Some(HatchEntityFailure {
                phase: HatchPhase::Iteration,
                error: e,
            }),
        },
    }
}

pub fn hatch_entity_from_spec(
    pattern_lines: &[PatternLine],
    elevation: f64,
    extrusion: Vec3,
    solid_fill: bool,
    has_pattern: bool,
    jiggle_origin: bool,
    handle: Option<&str>,
    entity_kind: HatchEntityKind,
    offset: Option<Vec2>,
    paths: &[HPath],
    max_intersections: i64,
) -> Result<Vec<(Vec3, Vec3)>, HatchError> {
    let boundary_paths: Vec<BoundaryPathSpec> = paths
        .iter()
        .cloned()
        .map(BoundaryPathSpec::Prebuilt)
        .collect();
    hatch_entity(&HatchEntitySpec {
        pattern_lines,
        elevation,
        extrusion,
        solid_fill,
        has_pattern,
        jiggle_origin,
        handle,
        entity_kind,
        offset,
        boundary_paths: &boundary_paths,
        max_intersections,
    })
    .into_result()
}

pub fn hatch_entity_lines_simple(
    baselines: &[HatchBaseLine],
    paths: &[HPath],
    ocs: &Ocs,
    elevation: f64,
) -> Result<Vec<(Vec3, Vec3)>, HatchError> {
    hatch_entity_lines(baselines, paths, ocs, elevation, Vec2::from_xy(0.0,0.0), None, i64::MAX)
}

pub fn hatch_entity_lines(
    baselines: &[HatchBaseLine],
    paths: &[HPath],
    ocs: &Ocs,
    elevation: f64,
    offset: Vec2,
    terminate: Option<&mut dyn FnMut() -> bool>,
    max_intersections: i64,
) -> Result<Vec<(Vec3, Vec3)>, HatchError> {
    let mut out = Vec::new();
    hatch_entity_lines_into(baselines, paths, ocs, elevation, offset, terminate, max_intersections, &mut out)?;
    Ok(out)
}

pub fn hatch_entity_lines_into(
    baselines: &[HatchBaseLine],
    paths: &[HPath],
    ocs: &Ocs,
    elevation: f64,
    offset: Vec2,
    mut terminate: Option<&mut dyn FnMut() -> bool>,
    mut max_intersections: i64,
    out: &mut Vec<(Vec3, Vec3)>,
) -> Result<(), HatchError> {
    let apply_offset = offset.x != 0.0 || offset.y != 0.0;
    for baseline in baselines {
        let mut lines = Vec::new();
        let rem = hatch_geometry_collect(
            baseline,
            paths,
            |b, path, emit| visit_intersect_path(b, path, emit),
            &mut terminate,
            max_intersections,
            &mut lines,
        );
        match rem {
            Ok(rem) => {
                max_intersections = rem;
            }
            Err(e) => {
                // emit lines collected before error
                for line in lines {
                    let renderer = baseline.pattern_renderer(line.distance)?;
                    for (s, ept) in renderer.render(line.start, line.end)? {
                        let mut s = s;
                        let mut ept = ept;
                        if apply_offset { s = s + offset; ept = ept + offset; }
                        if ocs.transform {
                            let wa = ocs.to_wcs(Vec3::from_xyz(s.x, s.y, elevation));
                            let wb = ocs.to_wcs(Vec3::from_xyz(ept.x, ept.y, elevation));
                            if !wa.x.is_finite() || !wa.y.is_finite() || !wa.z.is_finite() || !wb.x.is_finite() || !wb.y.is_finite() || !wb.z.is_finite() {
                                return Err(HatchError::ValueError);
                            }
                            out.push((wa, wb));
                        } else {
                            out.push((Vec3::from_xyz(s.x, s.y, elevation), Vec3::from_xyz(ept.x, ept.y, elevation)));
                        }
                    }
                }
                return Err(e);
            }
        }
        for line in lines {
            let renderer = baseline.pattern_renderer(line.distance)?;
            for (s, ept) in renderer.render(line.start, line.end)? {
                let mut s = s;
                let mut ept = ept;
                if apply_offset { s = s + offset; ept = ept + offset; }
                if ocs.transform {
                    let wa = ocs.to_wcs(Vec3::from_xyz(s.x, s.y, elevation));
                    let wb = ocs.to_wcs(Vec3::from_xyz(ept.x, ept.y, elevation));
                    if !wa.x.is_finite() || !wa.y.is_finite() || !wa.z.is_finite() || !wb.x.is_finite() || !wb.y.is_finite() || !wb.z.is_finite() {
                        return Err(HatchError::ValueError);
                    }
                    out.push((wa, wb));
                } else {
                    out.push((Vec3::from_xyz(s.x, s.y, elevation), Vec3::from_xyz(ept.x, ept.y, elevation)));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square_path() -> HPath {
        HPath {
            start: Vec3::from_xyz(0.0, 0.0, 0.0),
            cmds: vec![
                PathCmd::Line(Vec3::from_xyz(2.0, 0.0, 0.0)),
                PathCmd::Line(Vec3::from_xyz(2.0, 2.0, 0.0)),
                PathCmd::Line(Vec3::from_xyz(0.0, 2.0, 0.0)),
                PathCmd::Line(Vec3::from_xyz(0.0, 0.0, 0.0)),
            ],
        }
    }

    fn base_pattern() -> Vec<PatternLine> {
        vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 1.0),
            dash_length_items: vec![0.5, -0.5],
        }]
    }

    #[test]
    fn hatch_rejects_offset_vector_even_if_nan() {
        let err = hatch_entity_from_spec(
            &base_pattern(),
            0.0,
            Vec3::from_xyz(0.0, 0.0, 1.0),
            false,
            true,
            false,
            Some("A1"),
            HatchEntityKind::Hatch,
            Some(Vec2::from_xy(f64::NAN, 0.0)),
            &[square_path()],
            i64::MAX,
        )
        .unwrap_err();
        assert_eq!(err, HatchError::DXFAttributeError);
    }

    #[test]
    fn mpolygon_accepts_offset_vector() {
        let out = hatch_entity_from_spec(
            &base_pattern(),
            0.0,
            Vec3::from_xyz(0.0, 0.0, 1.0),
            false,
            true,
            false,
            Some("A1"),
            HatchEntityKind::MPolygon,
            Some(Vec2::from_xy(10.0, 20.0)),
            &[square_path()],
            i64::MAX,
        )
        .unwrap();
        assert!(!out.is_empty());
        assert!(out[0].0.y > 19.0);
    }

    #[test]
    fn ellipse_edge_to_hpath_start_matches_ellipse_start_point() {
        // Python (from_hatch_edge_path -> add_ellipse) sets path.start to
        // ConstructionEllipse.start_point (normalized-axis vertex). The bezier's
        // first control point can differ by a few ULPs, which shifts the closing
        // line intersection. v5/cases_valid200_seed20251230.json.
        let center = Vec3::from_xyz(1.0, 2.0, 0.0);
        let major = Vec3::from_xyz(3.0, 1.0, 0.0);
        let extrusion = Vec3::from_xyz(0.0, 0.0, 1.0);
        let ratio = 0.75;
        let start_param =
            dxf_math::ellipse::angle_to_param(ratio, 30.0_f64.to_radians()).unwrap();
        let end_param =
            dxf_math::ellipse::angle_to_param(ratio, 270.0_f64.to_radians()).unwrap();
        let expected = dxf_math::ellipse::EllipseGeom::new(
            center,
            major,
            extrusion,
            ratio,
            start_param,
            end_param,
            true,
        )
        .unwrap()
        .start_point()
        .unwrap();
        let hp = ellipse_edge_to_hpath(
            Vec2::from_xy(1.0, 2.0),
            Vec2::from_xy(3.0, 1.0),
            0.75,
            30.0,
            270.0,
            true,
        )
        .unwrap();
        assert_eq!(hp.start.x.to_bits(), expected.x.to_bits(), "start x");
        assert_eq!(hp.start.y.to_bits(), expected.y.to_bits(), "start y");
    }

    #[test]
    fn ellipse_edge_full_ccw_matches_python_winding() {
        // hatch_entity:662 case - full ellipse edge, ccw=true.
        // Python add_bezier4p reverses when path.end == curve end (closed ellipse),
        // so the emitted path goes to y=-1 first, not y=+1.
        let hp = ellipse_edge_to_hpath(
            Vec2::from_xy(0.0, 0.0),
            Vec2::from_xy(2.0, 0.0),
            0.5,
            0.0,
            360.0,
            true,
        )
        .unwrap();
        assert_eq!(hp.cmds.len(), 4);
        let end0 = match hp.cmds[0] {
            PathCmd::Curve4 { end, .. } => end,
            _ => panic!("expected Curve4"),
        };
        assert!(end0.y < -0.9, "first curve should go to y=-1, got {end0:?}");
        let end_last = match hp.cmds[3] {
            PathCmd::Curve4 { end, .. } => end,
            _ => panic!("expected Curve4"),
        };
        assert!((end_last.x - 2.0).abs() < 1e-9);
        assert!(end_last.y.abs() < 1e-9);
    }

    #[test]
    fn dense_hatching_error_preserves_partial_output() {
        // two baselines: first completes, second exceeds max_intersections
        let lines = vec![
            PatternLine {
                angle: 0.0,
                base_point: Vec2::new(),
                offset: Vec2::from_xy(0.0, 1.0),
                dash_length_items: vec![0.5, -0.5],
            },
            PatternLine {
                angle: 90.0,
                base_point: Vec2::new(),
                offset: Vec2::from_xy(1.0, 0.0),
                dash_length_items: vec![0.5, -0.5],
            },
        ];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &lines,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("42"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::Prebuilt(square_path())],
            max_intersections: 6,
        });
        let failure = outcome.failure.expect("dense limit should fail");
        assert_eq!(failure.phase, HatchPhase::Iteration);
        assert_eq!(failure.error, HatchError::DenseHatchingLinesError);
        assert!(
            !outcome.segments.is_empty(),
            "partial output from completed baselines must be preserved"
        );
    }

    #[test]
    fn ellipse_edge_conversion_error_preserves_empty_iteration_contract() {
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &[PatternLine {
                angle: 0.0,
                base_point: Vec2::new(),
                offset: Vec2::from_xy(0.0, 0.5),
                dash_length_items: vec![0.2, -0.2],
            }],
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Ellipse {
                    center: Vec2::from_xy(0.0, 0.0),
                    major_axis: Vec2::from_xy(2.0, 0.0),
                    ratio: 0.0,
                    start_deg: 0.0,
                    end_deg: 360.0,
                    ccw: false,
                }],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect("ratio=0 ellipse must fail");
        assert_eq!(failure.phase, HatchPhase::Iteration);
        assert_eq!(failure.error, HatchError::ZeroDivisionError);
        assert!(outcome.segments.is_empty());
    }

    #[test]
    fn ellipse_edge_ratio_gt_one_is_construction_dxf_value_error() {
        // inv4 (ratio=2.0): upstream EdgePath.add_ellipse() rejects ratio>1.0
        // as DXFValueError before hatch_entity() runs.
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &base_pattern(),
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Ellipse {
                    center: Vec2::from_xy(0.0, 0.0),
                    major_axis: Vec2::from_xy(2.0, 0.0),
                    ratio: 2.0,
                    start_deg: 0.0,
                    end_deg: 360.0,
                    ccw: true,
                }],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect("ratio>1 must fail");
        assert_eq!(failure.phase, HatchPhase::Construction);
        assert_eq!(failure.error, HatchError::DXFValueError);
        assert!(outcome.segments.is_empty());
    }

    #[test]
    fn ellipse_edge_ratio_inf_is_construction_dxf_value_error() {
        // inv8 (ratio=+inf): same EdgePath.add_ellipse() ratio>1.0 check.
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &base_pattern(),
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Ellipse {
                    center: Vec2::from_xy(0.0, 0.0),
                    major_axis: Vec2::from_xy(2.0, 0.0),
                    ratio: f64::INFINITY,
                    start_deg: 0.0,
                    end_deg: 360.0,
                    ccw: true,
                }],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect("ratio=inf must fail");
        assert_eq!(failure.phase, HatchPhase::Construction);
        assert_eq!(failure.error, HatchError::DXFValueError);
        assert!(outcome.segments.is_empty());
    }

    #[test]
    fn ellipse_edge_null_major_axis_is_skipped() {
        // inv21: upstream from_hatch_edge_path() skips ellipse edges when
        // major axis is null; hatch_entity yields no segments.
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &base_pattern(),
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Ellipse {
                    center: Vec2::from_xy(0.0, 0.0),
                    major_axis: Vec2::from_xy(0.0, 0.0),
                    ratio: 0.5,
                    start_deg: 0.0,
                    end_deg: 360.0,
                    ccw: true,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none(), "null major axis must be skipped, not an error: {:?}", outcome.failure);
        assert!(outcome.segments.is_empty());
    }

    #[test]
    fn ellipse_edge_null_major_axis_skipped_in_mixed_edges() {
        // Mixed edge path: null-major ellipse is skipped but line edges remain.
        let lines_only = hatch_entity(&HatchEntitySpec {
            pattern_lines: &base_pattern(),
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![
                    EdgeSpec::Line { start: Vec2::from_xy(0.0, 0.0), end: Vec2::from_xy(2.0, 0.0) },
                    EdgeSpec::Line { start: Vec2::from_xy(2.0, 0.0), end: Vec2::from_xy(2.0, 2.0) },
                    EdgeSpec::Line { start: Vec2::from_xy(2.0, 2.0), end: Vec2::from_xy(0.0, 2.0) },
                    EdgeSpec::Line { start: Vec2::from_xy(0.0, 2.0), end: Vec2::from_xy(0.0, 0.0) },
                ],
            }],
            max_intersections: i64::MAX,
        });
        let mixed = hatch_entity(&HatchEntitySpec {
            pattern_lines: &base_pattern(),
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![
                    EdgeSpec::Ellipse {
                        center: Vec2::from_xy(0.0, 0.0),
                        major_axis: Vec2::from_xy(0.0, 0.0),
                        ratio: 0.5,
                        start_deg: 0.0,
                        end_deg: 360.0,
                        ccw: true,
                    },
                    EdgeSpec::Line { start: Vec2::from_xy(0.0, 0.0), end: Vec2::from_xy(2.0, 0.0) },
                    EdgeSpec::Line { start: Vec2::from_xy(2.0, 0.0), end: Vec2::from_xy(2.0, 2.0) },
                    EdgeSpec::Line { start: Vec2::from_xy(2.0, 2.0), end: Vec2::from_xy(0.0, 2.0) },
                    EdgeSpec::Line { start: Vec2::from_xy(0.0, 2.0), end: Vec2::from_xy(0.0, 0.0) },
                ],
            }],
            max_intersections: i64::MAX,
        });
        assert!(mixed.failure.is_none(), "mixed edge path must not fail: {:?}", mixed.failure);
        assert_eq!(mixed.segments, lines_only.segments);
    }

    #[test]
    fn ellipse_edge_ratio_one_is_not_rejected_by_ratio_check() {
        // Threshold: ratio==1.0 is valid for add_ellipse (not > 1.0).
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &base_pattern(),
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Ellipse {
                    center: Vec2::from_xy(0.0, 0.0),
                    major_axis: Vec2::from_xy(2.0, 0.0),
                    ratio: 1.0,
                    start_deg: 0.0,
                    end_deg: 360.0,
                    ccw: true,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none(), "ratio==1.0 must not trigger ratio>1 rejection: {:?}", outcome.failure);
    }



    #[test]
    fn unclamped_uniform_cubic_spline_hatch_matches_upstream() {
        // seed 20251230 valid_cubic_unclamped_uniform
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, 2.0, 0.0),
                        Vec3::from_xyz(3.0, 0.0, 0.0),
                    ],
                    degree: 3,
                    knots: vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0],
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
        assert_eq!(outcome.segments.len(), 43);
        assert!(isclose3_pub(outcome.segments[0].0, Vec3::from_xyz(-1.916666666666666, -10.0, 0.0)));
        assert!(isclose3_pub(outcome.segments[0].1, Vec3::from_xyz(-1.888888888888888, -10.0, 0.0)));
        let last = outcome.segments.last().unwrap();
        assert!(isclose3_pub(last.0, Vec3::from_xyz(1.6, 1.5, 0.0)));
        assert!(isclose3_pub(last.1, Vec3::from_xyz(1.8, 1.5, 0.0)));
    }

    #[test]
    fn unclamped_uniform_quadratic_spline_hatch_matches_upstream() {
        // seed 20251230 valid_quadratic_unclamped_uniform
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, 0.0, 0.0),
                    ],
                    degree: 2,
                    knots: vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0],
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
        assert_eq!(outcome.segments.len(), 42);
        assert!(isclose3_pub(outcome.segments[0].0, Vec3::from_xyz(-1.4166666666666667, -10.5, 0.0)));
        assert!(isclose3_pub(outcome.segments[0].1, Vec3::from_xyz(-1.4000000000000001, -10.5, 0.0)));
        let last = outcome.segments.last().unwrap();
        assert!(isclose3_pub(last.0, Vec3::from_xyz(1.2000000000000002, 1.0, 0.0)));
        assert!(isclose3_pub(last.1, Vec3::from_xyz(1.4000000000000001, 1.0, 0.0)));
    }

    #[test]
    fn unclamped_multispan_cubic_spline_hatch_matches_upstream() {
        // seed 20251230 valid_cubic_unclamped_multispan
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, -1.0, 0.0),
                        Vec3::from_xyz(3.0, 2.0, 0.0),
                        Vec3::from_xyz(4.0, 0.0, 0.0),
                    ],
                    degree: 3,
                    knots: vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0],
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
        assert_eq!(outcome.segments.len(), 421);
        assert!(isclose3_pub(outcome.segments[0].0, Vec3::from_xyz(-1.9858156028368787, -69.0, 0.0)));
        assert!(isclose3_pub(outcome.segments[0].1, Vec3::from_xyz(-1.9763593380614655, -69.0, 0.0)));
        let last = outcome.segments.last().unwrap();
        assert!(isclose3_pub(last.0, Vec3::from_xyz(2.8148169594566905, 1.0, 0.0)));
        assert!(isclose3_pub(last.1, Vec3::from_xyz(2.9881796690307327, 1.0, 0.0)));
    }

    #[test]
    fn unclamped_multispan_quadratic_spline_hatch_matches_upstream() {
        // seed 20251230 valid_quadratic_unclamped_multispan
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, -1.0, 0.0),
                        Vec3::from_xyz(3.0, 1.0, 0.0),
                    ],
                    degree: 2,
                    knots: vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
        assert_eq!(outcome.segments.len(), 89);
        assert!(isclose3_pub(outcome.segments[0].0, Vec3::from_xyz(-1.4285714285714286, -12.5, 0.0)));
        assert!(isclose3_pub(outcome.segments[0].1, Vec3::from_xyz(-1.4000000000000001, -12.5, 0.0)));
        let last = outcome.segments.last().unwrap();
        assert!(isclose3_pub(last.0, Vec3::from_xyz(1.2000000000000002, 1.0, 0.0)));
        assert!(isclose3_pub(last.1, Vec3::from_xyz(1.2999981212521865, 1.0, 0.0)));
    }

    #[test]
    fn clamped_cubic_jiggle_spline_hatch_matches_upstream() {
        // seed 20251230 valid_cubic_clamped_jiggle (c13966017 audit)
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: true,
            handle: Some("B2"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, 0.0, 0.0),
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                    ],
                    degree: 3,
                    knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
        assert_eq!(outcome.segments.len(), 3);
        assert!(isclose3_pub(outcome.segments[0].0, Vec3::from_xyz(0.0004050518189121471, 0.0004671130720916508, 0.0)));
        assert!(isclose3_pub(outcome.segments[0].1, Vec3::from_xyz(0.05247165188787294, 0.0004671130720916508, 0.0)));
        assert_eq!(outcome.segments[0].1.x.to_bits(), 0.05247165188787294_f64.to_bits());
        assert!(isclose3_pub(outcome.segments[1].0, Vec3::from_xyz(0.40040505181891217, 0.5004671130720917, 0.0)));
        assert!(isclose3_pub(outcome.segments[1].1, Vec3::from_xyz(0.6004050518189121, 0.5004671130720917, 0.0)));
        assert!(isclose3_pub(outcome.segments[2].0, Vec3::from_xyz(0.8004050518189122, 0.5004671130720917, 0.0)));
        assert!(isclose3_pub(outcome.segments[2].1, Vec3::from_xyz(1.0004050518189123, 0.5004671130720917, 0.0)));
    }

    #[test]
    fn unclamped_repeated_knot_spline_point0_returns_zero_division_error() {
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.5, 2.25, 0.0),
                        Vec3::from_xyz(2.75, 0.75, 0.0),
                        Vec3::from_xyz(3.5, -0.25, 0.0),
                        Vec3::from_xyz(4.0, 0.5, 0.0),
                    ],
                    degree: 3,
                    knots: vec![
                        0.0, 0.0, 1.0, 2.0, 2.0, 4.0, 4.0, 4.0, 4.0,
                    ],
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: 0,
        });
        assert!(outcome.segments.is_empty());
        let failure = outcome
            .failure
            .expect("expected ZeroDivisionError failure");
        assert_eq!(failure.phase, HatchPhase::Iteration);
        assert_eq!(failure.error, HatchError::ZeroDivisionError);
    }

    #[test]
    fn unclamped_duplicate_end_knot_spline_approximation_returns_zero_division_error() {
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![10.0, -10.0],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("H6UD1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.2, 0.2, 0.0),
                        Vec3::from_xyz(0.8, 1.4, 0.0),
                        Vec3::from_xyz(1.5, 0.5, 0.0),
                        Vec3::from_xyz(2.2, 1.3, 0.0),
                        Vec3::from_xyz(2.8, 0.3, 0.0),
                    ],
                    degree: 3,
                    knots: vec![
                        0.0, 0.0, 1.0, 1.0, 2.0, 2.0, 3.0, 4.0, 5.0,
                    ],
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: 16,
        });
        assert!(outcome.segments.is_empty());
        let failure = outcome
            .failure
            .expect("expected ZeroDivisionError failure");
        assert_eq!(failure.phase, HatchPhase::Iteration);
        assert_eq!(failure.error, HatchError::ZeroDivisionError);
    }

    #[test]
    fn invalid_degree_too_high_spline_returns_dxfvalue_error() {
        // saved invalid case invalid_degree_too_high (seed 20251230): degree 5 with 4 control points
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, 0.0, 0.0),
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                    ],
                    degree: 5,
                    knots: vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect("expected spline construction failure");
        assert_eq!(failure.phase, HatchPhase::Iteration);
        assert_eq!(failure.error, HatchError::DXFValueError);
        assert!(outcome.segments.is_empty());
    }

    #[test]
    fn rational_cubic_spline_hatch_uses_weights() {
        // Rational clamped cubic with non-uniform weights: differs from unweighted.
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, 0.0, 0.0),
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                    ],
                    degree: 3,
                    knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                    weights: Some(vec![1.0, 2.0, 1.0, 1.0]),
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
        assert_eq!(outcome.segments.len(), 4);
        assert!(isclose3_pub(outcome.segments[0].0, Vec3::from_xyz(0.4, 0.5, 0.0)));
        assert!(isclose3_pub(outcome.segments[0].1, Vec3::from_xyz(0.6, 0.5, 0.0)));
        assert!(isclose3_pub(outcome.segments[1].0, Vec3::from_xyz(0.8, 0.5, 0.0)));
        assert!(isclose3_pub(outcome.segments[1].1, Vec3::from_xyz(0.9904913732277904, 0.5, 0.0)));
        let last = outcome.segments.last().unwrap();
        assert!(isclose3_pub(last.0, Vec3::from_xyz(0.8, 1.0, 0.0)));
        assert!(isclose3_pub(last.1, Vec3::from_xyz(1.0, 1.0, 0.0)));
    }

    #[test]
    fn invalid_spline_weight_count_returns_value_error() {
        // Weight count mismatch: Python/BSpline Basis reports ValueError.
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, 0.0, 0.0),
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                    ],
                    degree: 3,
                    knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                    weights: Some(vec![1.0, 2.0, 1.0]),
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect("expected spline construction failure");
        assert_eq!(failure.phase, HatchPhase::Iteration);
        assert_eq!(failure.error, HatchError::ValueError);
        assert!(outcome.segments.is_empty());
    }

    #[test]
    fn degree_too_high_precedes_invalid_weight_count() {
        // BSpline checks order>count (DXFValueError) before Basis weight-count check.
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, 0.0, 0.0),
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                    ],
                    degree: 5,
                    knots: vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                    weights: Some(vec![1.0, 2.0]),
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect("expected spline construction failure");
        assert_eq!(failure.phase, HatchPhase::Iteration);
        assert_eq!(failure.error, HatchError::DXFValueError);
        assert!(outcome.segments.is_empty());
    }

    #[test]
    fn fit_only_spline_hatch_uses_fit_points() {
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![],
                    degree: 3,
                    knots: vec![],
                    weights: None,
                    fit_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, 0.0, 0.0),
                        Vec3::from_xyz(3.0, 1.0, 0.0),
                    ],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none());
        assert_eq!(outcome.segments.len(), 15);
        let (s, e) = outcome.segments[0];
        assert!((s.x - 2.0).abs() < 1e-9);
        assert!((s.y - 0.0).abs() < 1e-9);
        assert!((e.x - 2.1076645858030827).abs() < 1e-9);
        assert!((e.y - 0.0).abs() < 1e-9);
    }

    #[test]
    fn mixed_spline_prefers_control_points_over_fit_points() {
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let base = |fit_points: Vec<Vec3>| {
            hatch_entity(&HatchEntitySpec {
                pattern_lines: &pattern,
                elevation: 0.0,
                extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
                solid_fill: false,
                has_pattern: true,
                jiggle_origin: false,
                handle: Some("A1"),
                entity_kind: HatchEntityKind::Hatch,
                offset: None,
                boundary_paths: &[BoundaryPathSpec::EdgePath {
                    edges: vec![EdgeSpec::Spline {
                        control_points: vec![
                            Vec3::from_xyz(0.0, 0.0, 0.0),
                            Vec3::from_xyz(1.0, 2.0, 0.0),
                            Vec3::from_xyz(2.0, 0.0, 0.0),
                            Vec3::from_xyz(0.0, 0.0, 0.0),
                        ],
                        degree: 3,
                        knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                        weights: None,
                        fit_points,
                        start_tangent: None,
                        end_tangent: None,
                    }],
                }],
                max_intersections: i64::MAX,
            })
        };
        let with_fit = base(vec![
            Vec3::from_xyz(9.0, 9.0, 0.0),
            Vec3::from_xyz(8.0, 8.0, 0.0),
            Vec3::from_xyz(7.0, 7.0, 0.0),
        ]);
        let without_fit = base(vec![]);
        assert!(with_fit.failure.is_none());
        assert_eq!(with_fit.segments, without_fit.segments);
    }

    #[test]
    fn empty_control_points_falls_back_to_fit_points() {
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![],
                    degree: 3,
                    knots: vec![0.0, 0.0, 1.0, 1.0],
                    weights: None,
                    fit_points: vec![
                        Vec3::from_xyz(0.0, 0.0, 0.0),
                        Vec3::from_xyz(1.0, 2.0, 0.0),
                        Vec3::from_xyz(2.0, 0.0, 0.0),
                        Vec3::from_xyz(3.0, 1.0, 0.0),
                    ],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none());
        assert_eq!(outcome.segments.len(), 15);
    }

    #[test]
    fn no_control_points_and_no_fit_points_spline_is_skipped() {
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![],
                    degree: 3,
                    knots: vec![],
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        assert!(outcome.failure.is_none());
        assert!(outcome.segments.is_empty());
    }

    #[test]
    fn fit_only_spline_invalid_fit_count_fails() {
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points: vec![],
                    degree: 3,
                    knots: vec![],
                    weights: None,
                    fit_points: vec![Vec3::from_xyz(0.0, 0.0, 0.0)],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect("expected fit-point spline failure");
        assert_eq!(failure.phase, HatchPhase::Iteration);
        assert_eq!(failure.error, HatchError::ValueError);
        assert!(outcome.segments.is_empty());
    }

    // Canonical wire replays from
    // .scratch/hatch-entity-triage-20270102-986c2e90c: fit-point nonfinite
    // values and control-point/knot nonfinite values must fail in iteration.

    #[test]
    fn nonfinite_fit_nan_spline_hatch_edge_fails_in_iteration_with_empty_output() {
        let case_id = "fresh:invalid_fit_nan_numeric";
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 2.0),
            dash_length_items: vec![0.4, -0.4],
        }];
        let edge = EdgeSpec::Spline {
            control_points: vec![],
            degree: 3,
            knots: vec![],
            weights: None,
            fit_points: vec![
                Vec3::from_xyz(0.25, -0.5, 0.0),
                Vec3::from_xyz(1.0, f64::NAN, 0.0),
                Vec3::from_xyz(2.5, 0.75, 0.0),
                Vec3::from_xyz(3.25, -0.125, 0.0),
            ],
            start_tangent: None,
            end_tangent: None,
        };
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("F1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![edge],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect(case_id);
        assert_eq!(failure.phase, HatchPhase::Iteration, "{case_id}");
        assert_eq!(failure.error, HatchError::ValueError, "{case_id}");
        assert!(outcome.segments.is_empty(), "{case_id}");
    }

    #[test]
    fn nonfinite_fit_inf_spline_hatch_edge_fails_in_iteration_with_empty_output() {
        let case_id = "fresh:invalid_fit_inf_numeric";
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 2.0),
            dash_length_items: vec![0.4, -0.4],
        }];
        let edge = EdgeSpec::Spline {
            control_points: vec![],
            degree: 3,
            knots: vec![],
            weights: None,
            fit_points: vec![
                Vec3::from_xyz(0.25, -0.5, 0.0),
                Vec3::from_xyz(1.0, f64::INFINITY, 0.0),
                Vec3::from_xyz(2.5, 0.75, 0.0),
                Vec3::from_xyz(3.25, -0.125, 0.0),
            ],
            start_tangent: None,
            end_tangent: None,
        };
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("F1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![edge],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect(case_id);
        assert_eq!(failure.phase, HatchPhase::Iteration, "{case_id}");
        assert_eq!(failure.error, HatchError::ValueError, "{case_id}");
        assert!(outcome.segments.is_empty(), "{case_id}");
    }

    #[test]
    fn nonfinite_fit_ninf_spline_hatch_edge_fails_in_iteration_with_empty_output() {
        let case_id = "fresh:invalid_fit_ninf_numeric";
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 2.0),
            dash_length_items: vec![0.4, -0.4],
        }];
        let edge = EdgeSpec::Spline {
            control_points: vec![],
            degree: 3,
            knots: vec![],
            weights: None,
            fit_points: vec![
                Vec3::from_xyz(0.25, -0.5, 0.0),
                Vec3::from_xyz(1.0, f64::NEG_INFINITY, 0.0),
                Vec3::from_xyz(2.5, 0.75, 0.0),
                Vec3::from_xyz(3.25, -0.125, 0.0),
            ],
            start_tangent: None,
            end_tangent: None,
        };
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("F1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![edge],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect(case_id);
        assert_eq!(failure.phase, HatchPhase::Iteration, "{case_id}");
        assert_eq!(failure.error, HatchError::ValueError, "{case_id}");
        assert!(outcome.segments.is_empty(), "{case_id}");
    }

    #[test]
    fn nonfinite_cp_knot_nan_spline_hatch_edge_fails_in_iteration_with_empty_output() {
        let case_id = "fresh:invalid_cp_knot_nan_numeric";
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 2.0),
            dash_length_items: vec![0.4, -0.4],
        }];
        let edge = EdgeSpec::Spline {
            control_points: vec![
                Vec3::from_xyz(-1.5, 0.0, 0.0),
                Vec3::from_xyz(0.0, 2.5, 0.0),
                Vec3::from_xyz(2.0, 2.0, 0.0),
                Vec3::from_xyz(3.5, -0.5, 0.0),
            ],
            degree: 3,
            knots: vec![0.0, 0.0, 0.0, f64::NAN, 1.0, 1.0, 1.0, 1.0],
            weights: None,
            fit_points: vec![],
            start_tangent: None,
            end_tangent: None,
        };
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("F1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![edge],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect(case_id);
        assert_eq!(failure.phase, HatchPhase::Iteration, "{case_id}");
        assert_eq!(failure.error, HatchError::ValueError, "{case_id}");
        assert!(outcome.segments.is_empty(), "{case_id}");
    }

    #[test]
    fn nonfinite_cp_inf_spline_hatch_edge_fails_in_iteration_with_empty_output() {
        let case_id = "fresh:invalid_cp_inf_numeric";
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 2.0),
            dash_length_items: vec![0.4, -0.4],
        }];
        let edge = EdgeSpec::Spline {
            control_points: vec![
                Vec3::from_xyz(f64::INFINITY, 2.0, 0.0),
                Vec3::from_xyz(1.0, 1.5, 0.0),
                Vec3::from_xyz(2.5, 0.5, 0.0),
                Vec3::from_xyz(3.0, -0.5, 0.0),
            ],
            degree: 3,
            knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            weights: None,
            fit_points: vec![],
            start_tangent: None,
            end_tangent: None,
        };
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("F1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![edge],
            }],
            max_intersections: i64::MAX,
        });
        let failure = outcome.failure.expect(case_id);
        assert_eq!(failure.phase, HatchPhase::Iteration, "{case_id}");
        assert_eq!(failure.error, HatchError::ValueError, "{case_id}");
        assert!(outcome.segments.is_empty(), "{case_id}");
    }
    type SegmentBits = [u64; 6];

    const PAIRED_EXPECTED: [SegmentBits; 18] = [
        [0x3fc21c54ac2684e7, 0x0000000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x0000000000000000, 0x0000000000000000],
        [0x3fd999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x0000000000000000, 0x0000000000000000],
        [0x3fe999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x0000000000000000],
        [0x3ff3333333333334, 0x0000000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x0000000000000000, 0x0000000000000000],
        [0x3ff999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x0000000000000000, 0x0000000000000000],
        [0x4000000000000000, 0x0000000000000000, 0x0000000000000000, 0x400199999999999a, 0x0000000000000000, 0x0000000000000000],
        [0x4003333333333334, 0x0000000000000000, 0x0000000000000000, 0x4004ccccccccccce, 0x0000000000000000, 0x0000000000000000],
        [0x4006666666666667, 0x0000000000000000, 0x0000000000000000, 0x4007d77db420d8f5, 0x0000000000000000, 0x0000000000000000],
        [0x3fdd5f76bab0f60c, 0x3fe0000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3fe0000000000000, 0x0000000000000000],
        [0x3fe999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3fe0000000000000, 0x0000000000000000],
        [0x3ff3333333333334, 0x3fe0000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x3fe0000000000000, 0x0000000000000000],
        [0x3ff999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x3fe0000000000000, 0x0000000000000000],
        [0x4000000000000000, 0x3fe0000000000000, 0x0000000000000000, 0x400199999999999a, 0x3fe0000000000000, 0x0000000000000000],
        [0x4003333333333334, 0x3fe0000000000000, 0x0000000000000000, 0x4004ccccccccccce, 0x3fe0000000000000, 0x0000000000000000],
        [0x3fe999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3ff0000000000000, 0x0000000000000000],
        [0x3ff3333333333334, 0x3ff0000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x3ff0000000000000, 0x0000000000000000],
        [0x3ff999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x3ff0000000000000, 0x0000000000000000],
        [0x4000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x400199999999999a, 0x3ff0000000000000, 0x0000000000000000],
    ];

    const NO_TANGENT_EXPECTED: [SegmentBits; 20] = [
        [0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x0000000000000000, 0x0000000000000000],
        [0x3fd999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x0000000000000000, 0x0000000000000000],
        [0x3fe999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x0000000000000000],
        [0x3ff3333333333334, 0x0000000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x0000000000000000, 0x0000000000000000],
        [0x3ff999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x0000000000000000, 0x0000000000000000],
        [0x4000000000000000, 0x0000000000000000, 0x0000000000000000, 0x400199999999999a, 0x0000000000000000, 0x0000000000000000],
        [0x4003333333333334, 0x0000000000000000, 0x0000000000000000, 0x4004ccccccccccce, 0x0000000000000000, 0x0000000000000000],
        [0x4006666666666667, 0x0000000000000000, 0x0000000000000000, 0x4008000000000001, 0x0000000000000000, 0x0000000000000000],
        [0x3fd999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3fe0000000000000, 0x0000000000000000],
        [0x3fe999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3fe0000000000000, 0x0000000000000000],
        [0x3ff3333333333334, 0x3fe0000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x3fe0000000000000, 0x0000000000000000],
        [0x3ff999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x3fe0000000000000, 0x0000000000000000],
        [0x4000000000000000, 0x3fe0000000000000, 0x0000000000000000, 0x400199999999999a, 0x3fe0000000000000, 0x0000000000000000],
        [0x4003333333333334, 0x3fe0000000000000, 0x0000000000000000, 0x4004ccccccccccce, 0x3fe0000000000000, 0x0000000000000000],
        [0x3fe144486d803087, 0x3ff0000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3ff0000000000000, 0x0000000000000000],
        [0x3fe999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3ff0000000000000, 0x0000000000000000],
        [0x3ff3333333333334, 0x3ff0000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x3ff0000000000000, 0x0000000000000000],
        [0x3ff999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x3ff0000000000000, 0x0000000000000000],
        [0x4000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x400199999999999a, 0x3ff0000000000000, 0x0000000000000000],
        [0x4003333333333334, 0x3ff0000000000000, 0x0000000000000000, 0x4003a32903f911d4, 0x3ff0000000000000, 0x0000000000000000],
    ];

    const CONTROL_EXPECTED: [SegmentBits; 10] = [
        [0x3f98d56587aaf7bc, 0x3fe0000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x3fe0000000000000, 0x0000000000000000],
        [0x3fd999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3fe0000000000000, 0x0000000000000000],
        [0x3fe999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3fe0000000000000, 0x0000000000000000],
        [0x3ff3333333333334, 0x3fe0000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x3fe0000000000000, 0x0000000000000000],
        [0x3ff999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3ffb88927df639fb, 0x3fe0000000000000, 0x0000000000000000],
        [0x3feaaaaaaaaaaaac, 0x0000000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x0000000000000000],
        [0x3ff3333333333334, 0x0000000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x0000000000000000, 0x0000000000000000],
        [0x3ff999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x0000000000000000, 0x0000000000000000],
        [0x4000000000000000, 0x0000000000000000, 0x0000000000000000, 0x400199999999999a, 0x0000000000000000, 0x0000000000000000],
        [0x4003333333333334, 0x0000000000000000, 0x0000000000000000, 0x4004b49a7d16575c, 0x0000000000000000, 0x0000000000000000],
    ];

    fn outcome_segment_bits(outcome: &HatchEntityOutcome) -> Vec<SegmentBits> {
        outcome
            .segments
            .iter()
            .map(|(s, e)| {
                [
                    s.x.to_bits(),
                    s.y.to_bits(),
                    s.z.to_bits(),
                    e.x.to_bits(),
                    e.y.to_bits(),
                    e.z.to_bits(),
                ]
            })
            .collect()
    }

    fn run_fit4_edge(
        start_tangent: Option<Vec2>,
        end_tangent: Option<Vec2>,
    ) -> HatchEntityOutcome {
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let edge = EdgeSpec::Spline {
            control_points: vec![],
            degree: 3,
            knots: vec![],
            weights: None,
            fit_points: vec![
                Vec3::from_xyz(-0.080423, -0.134217, 0.0),
                Vec3::from_xyz(0.979466, 1.311378, 0.0),
                Vec3::from_xyz(2.213031, 1.192329, 0.0),
                Vec3::from_xyz(3.037237, -0.035667, 0.0),
            ],
            start_tangent,
            end_tangent,
        };
        hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("H1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath { edges: vec![edge] }],
            max_intersections: i64::MAX,
        })
    }

    fn run_control_edge(
        start_tangent: Option<Vec2>,
        end_tangent: Option<Vec2>,
    ) -> HatchEntityOutcome {
        let pattern = vec![PatternLine {
            angle: 0.0,
            base_point: Vec2::new(),
            offset: Vec2::from_xy(0.0, 0.5),
            dash_length_items: vec![0.2, -0.2],
        }];
        let edge = EdgeSpec::Spline {
            control_points: vec![
                Vec3::from_xyz(-0.2, 0.1, 0.0),
                Vec3::from_xyz(0.4, 1.3, 0.0),
                Vec3::from_xyz(1.7, 0.6, 0.0),
                Vec3::from_xyz(2.9, -0.2, 0.0),
            ],
            degree: 3,
            knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            weights: Some(vec![1.0, 2.0, 1.0, 1.5]),
            fit_points: vec![],
            start_tangent,
            end_tangent,
        };
        hatch_entity(&HatchEntitySpec {
            pattern_lines: &pattern,
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("H1"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath { edges: vec![edge] }],
            max_intersections: i64::MAX,
        })
    }

    #[test]
    fn fit_only_paired_tangents_match_python_exact_bits() {
        let outcome = run_fit4_edge(
            Some(Vec2::from_xy(1.019554, 0.35059)),
            Some(Vec2::from_xy(0.717523, -0.398619)),
        );
        assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
        let got = outcome_segment_bits(&outcome);
        assert_eq!(
            got.len(),
            PAIRED_EXPECTED.len(),
            "paired tangents must keep the Python segment count"
        );
        assert_eq!(got, PAIRED_EXPECTED);
    }

    #[test]
    fn fit_only_absent_single_zero_tangents_match_python_exact_bits() {
        let start = Vec2::from_xy(1.019554, 0.35059);
        let end = Vec2::from_xy(0.717523, -0.398619);
        let variants = [
            (None, None),
            (Some(start), None),
            (None, Some(end)),
            (Some(start), Some(Vec2::from_xy(0.0, 0.0))),
            (Some(Vec2::from_xy(0.0, 0.0)), Some(end)),
            (Some(Vec2::from_xy(0.0, 0.0)), Some(Vec2::from_xy(0.0, 0.0))),
            (Some(Vec2::from_xy(1e-13, 0.0)), Some(end)),
            (Some(start), Some(Vec2::from_xy(0.0, -1e-13))),
            (Some(Vec2::from_xy(1e-12, 0.0)), Some(end)),
        ];
        for (start_tangent, end_tangent) in variants {
            let outcome = run_fit4_edge(start_tangent, end_tangent);
            assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
            assert_eq!(outcome_segment_bits(&outcome), NO_TANGENT_EXPECTED);
        }
    }

    #[test]
    fn control_point_weights_and_explicit_knots_match_python_exact_bits() {
        let expected = CONTROL_EXPECTED;
        let without = run_control_edge(None, None);
        assert!(without.failure.is_none(), "failure {:?}", without.failure);
        assert_eq!(outcome_segment_bits(&without), expected);
        let with_tangents = run_control_edge(
            Some(Vec2::from_xy(1.019554, 0.35059)),
            Some(Vec2::from_xy(0.717523, -0.398619)),
        );
        assert!(
            with_tangents.failure.is_none(),
            "failure {:?}",
            with_tangents.failure
        );
        assert_eq!(outcome_segment_bits(&with_tangents), expected);
    }

    #[test]
    fn infinite_pattern_crossing_zero_keeps_crossing_partial_segment() {
        let cases = [
            (
                vec![f64::INFINITY, -1.4437596794020715],
                -0.7120445934385645,
                4.2667480569271925,
            ),
            (
                vec![f64::INFINITY, -1.0585185813368172],
                -0.4447473440175109,
                2.7937055159046755,
            ),
        ];
        for (pattern, start_x, end_x) in cases {
            let line = HatchLine {
                origin: Vec2::new(),
                direction: Vec2::from_xy(1.0, 0.0),
                distance: 0.0,
            };
            let renderer =
                PatternRenderer::new(&line, &pattern).expect("infinite pattern length");
            assert_eq!(renderer.pattern_length, f64::INFINITY);
            let segs = renderer
                .render(
                    Vec2::from_xy(start_x, 0.0),
                    Vec2::from_xy(end_x, 0.0),
                )
                .expect("infinite pattern render must terminate");
            assert_eq!(
                segs.len(),
                2,
                "Python yields both crossing and trailing partial segments"
            );
            for (start, end) in segs {
                assert!(start.x.is_nan() && start.y.is_nan());
                assert!(end.x.is_nan() && end.y.is_nan());
            }
        }
    }
    #[test]
    fn edge_path_connection_reset_matches_python_exact_bits() {
        // Immutable residual IDs m260, m860, m2140, m930, m1110, m1130, m1340, m2060.
        // Upstream from_hatch_edge_path matches endpoints, reverses/prepends/reorders,
        // adds straight gap lines for open loops, splits only closed loops, then closes.
        fn run_case(pattern: &[PatternLine], edges: Vec<EdgeSpec>) -> HatchEntityOutcome {
            hatch_entity(&HatchEntitySpec {
                pattern_lines: pattern,
                elevation: 0.0,
                extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
                solid_fill: false,
                has_pattern: true,
                jiggle_origin: false,
                handle: Some("A1"),
                entity_kind: HatchEntityKind::Hatch,
                offset: None,
                boundary_paths: &[BoundaryPathSpec::EdgePath { edges }],
                max_intersections: i64::MAX,
            })
        }
        fn check(name: &str, outcome: &HatchEntityOutcome, expected: &[SegmentBits]) {
            assert!(outcome.failure.is_none(), "{name} failure {:?}", outcome.failure);
            assert_eq!(outcome_segment_bits(outcome), expected, "{name}");
        }
        // m260
        let pattern = vec![
            PatternLine { angle: 0.0, base_point: Vec2::from_xy(0.0, 0.0), offset: Vec2::from_xy(0.0, 0.5), dash_length_items: vec![0.2, -0.2] },
        ];
        let edges = vec![
            EdgeSpec::Arc { center: Vec2::from_xy(0.0, 1.0), radius: 2.0, start_deg: 0.0, end_deg: 1.0, ccw: true },
            EdgeSpec::Line { start: Vec2::from_xy(0.0, 2.0), end: Vec2::from_xy(0.0, 0.0) },
        ];
        let outcome = run_case(&pattern, edges);
        let expected: &[SegmentBits] = &[
            [0x0000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fd999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3ff0000000000000, 0x0000000000000000],
            [0x3ff3333333333334, 0x3ff0000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x3ff0000000000000, 0x0000000000000000],
            [0x3ff999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x3ff0000000000000, 0x0000000000000000],
            [0x0000000000000000, 0x3ff8000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x3ff8000000000000, 0x0000000000000000],
            [0x3fd999999999999a, 0x3ff8000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3ff8000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x3ff8000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3ff8000000000000, 0x0000000000000000],
            [0x0000000000000000, 0x3fe0000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x3fe0000000000000, 0x0000000000000000],
            [0x3fd999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3fe0000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3fe0000000000000, 0x0000000000000000],
        ];
        check("m260", &outcome, expected);
        // m860
        let pattern = vec![
            PatternLine { angle: 0.0, base_point: Vec2::from_xy(0.0, 0.0), offset: Vec2::from_xy(0.0, 1.0), dash_length_items: vec![0.5, -0.5] },
        ];
        let edges = vec![
            EdgeSpec::Line { start: Vec2::from_xy(0.0, 0.0), end: Vec2::from_xy(2.0, 0.0) },
            EdgeSpec::Line { start: Vec2::from_xy(2.0, 0.0), end: Vec2::from_xy(2.0, 2.0) },
            EdgeSpec::Line { start: Vec2::from_xy(4.0, 2.0), end: Vec2::from_xy(0.0, 2.0) },
            EdgeSpec::Line { start: Vec2::from_xy(0.0, 2.0), end: Vec2::from_xy(0.0, 0.0) },
        ];
        let outcome = run_case(&pattern, edges);
        let expected: &[SegmentBits] = &[
            [0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x3fe0000000000000, 0x0000000000000000, 0x0000000000000000],
            [0x3ff0000000000000, 0x0000000000000000, 0x0000000000000000, 0x3ff8000000000000, 0x0000000000000000, 0x0000000000000000],
            [0x0000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x3fe0000000000000, 0x3ff0000000000000, 0x0000000000000000],
            [0x3ff0000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x3ff8000000000000, 0x3ff0000000000000, 0x0000000000000000],
        ];
        check("m860", &outcome, expected);
        // m2140
        let pattern = vec![
            PatternLine { angle: 1.0, base_point: Vec2::from_xy(0.0, 0.0), offset: Vec2::from_xy(0.0, 0.5), dash_length_items: vec![0.2, -0.2] },
        ];
        let edges = vec![
            EdgeSpec::Arc { center: Vec2::from_xy(0.0, 0.0), radius: 2.0, start_deg: 0.0, end_deg: 1.0, ccw: true },
            EdgeSpec::Line { start: Vec2::from_xy(0.0, 2.0), end: Vec2::from_xy(0.0, 0.0) },
        ];
        let outcome = run_case(&pattern, edges);
        let expected: &[SegmentBits] = &[
            [0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x3fc9989a132af2d5, 0x3f6c9811df42fb64, 0x0000000000000000],
            [0x3fd9989a132af2d5, 0x3f7c9811df42fb64, 0x0000000000000000, 0x3fe332738e603620, 0x3f85720d67723c8b, 0x0000000000000000],
            [0x3fe9989a132af2d5, 0x3f8c9811df42fb64, 0x0000000000000000, 0x3feffec097f5af8a, 0x3f91df0b2b89dd1e, 0x0000000000000000],
            [0x3ff332738e603620, 0x3f95720d67723c8b, 0x0000000000000000, 0x3ff66586d0c5947b, 0x3f99050fa35a9bf8, 0x0000000000000000],
            [0x3ff9989a132af2d5, 0x3f9c9811df42fb64, 0x0000000000000000, 0x3ffccbad55905130, 0x3fa0158a0d95ad68, 0x0000000000000000],
            [0x3e9bee3885b49291, 0x3fdfff9bfdc20121, 0x0000000000000000, 0x3fc9989a132af2d5, 0x3fe01c660cd9cda5, 0x0000000000000000],
            [0x3fd9989a132af2d5, 0x3fe038fe1eb910a1, 0x0000000000000000, 0x3fe332738e603620, 0x3fe055963098539c, 0x0000000000000000],
            [0x3fe9989a132af2d5, 0x3fe0722e42779698, 0x0000000000000000, 0x3feffec097f5af8a, 0x3fe08ec65456d993, 0x0000000000000000],
            [0x3ff332738e603620, 0x3fe0ab5e66361c8e, 0x0000000000000000, 0x3ff66586d0c5947b, 0x3fe0c7f678155f89, 0x0000000000000000],
            [0x3eabee3885b5b077, 0x3fefff9bfdc20121, 0x0000000000000000, 0x3fc9989a132af2d5, 0x3ff00e1a03ea2c28, 0x0000000000000000],
            [0x3fd9989a132af2d5, 0x3ff01c660cd9cda5, 0x0000000000000000, 0x3fe332738e603620, 0x3ff02ab215c96f23, 0x0000000000000000],
            [0x3fe9989a132af2d5, 0x3ff038fe1eb910a1, 0x0000000000000000, 0x3feffec097f5af8a, 0x3ff0474a27a8b21f, 0x0000000000000000],
            [0x0000000000000000, 0x3ff8001dd81a46c4, 0x0000000000000000, 0x3fc9989a132af2d5, 0x3ff80e69e109e842, 0x0000000000000000],
            [0x3fd9989a132af2d5, 0x3ff81cb5e9f989bf, 0x0000000000000000, 0x3fdffebe82b03038, 0x3ff823dbec1d9f7f, 0x0000000000000000],
        ];
        check("m2140", &outcome, expected);
        // m930
        let pattern = vec![
            PatternLine { angle: 0.0, base_point: Vec2::from_xy(0.0, 0.0), offset: Vec2::from_xy(0.0, 0.5), dash_length_items: vec![0.2, -0.2] },
        ];
        let edges = vec![
            EdgeSpec::Arc { center: Vec2::from_xy(0.0, 1.0), radius: 2.0, start_deg: 0.0, end_deg: 1.0, ccw: true },
            EdgeSpec::Line { start: Vec2::from_xy(0.0, 2.0), end: Vec2::from_xy(0.0, 0.0) },
        ];
        let outcome = run_case(&pattern, edges);
        let expected: &[SegmentBits] = &[
            [0x0000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fd999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3ff0000000000000, 0x0000000000000000],
            [0x3ff3333333333334, 0x3ff0000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x3ff0000000000000, 0x0000000000000000],
            [0x3ff999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x3ff0000000000000, 0x0000000000000000],
            [0x0000000000000000, 0x3ff8000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x3ff8000000000000, 0x0000000000000000],
            [0x3fd999999999999a, 0x3ff8000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3ff8000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x3ff8000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3ff8000000000000, 0x0000000000000000],
            [0x0000000000000000, 0x3fe0000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x3fe0000000000000, 0x0000000000000000],
            [0x3fd999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3fe0000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3fe0000000000000, 0x0000000000000000],
        ];
        check("m930", &outcome, expected);
        // m1110
        let pattern = vec![
            PatternLine { angle: 0.0, base_point: Vec2::from_xy(1.0, 0.0), offset: Vec2::from_xy(0.0, 0.5), dash_length_items: vec![0.2, -0.2] },
        ];
        let edges = vec![
            EdgeSpec::Arc { center: Vec2::from_xy(0.0, 0.0), radius: 2.0, start_deg: 0.0, end_deg: 1.0, ccw: true },
            EdgeSpec::Line { start: Vec2::from_xy(0.0, 2.0), end: Vec2::from_xy(0.0, 0.0) },
        ];
        let outcome = run_case(&pattern, edges);
        let expected: &[SegmentBits] = &[
            [0x3fc9999999999998, 0x0000000000000000, 0x0000000000000000, 0x3fd9999999999999, 0x0000000000000000, 0x0000000000000000],
            [0x3fe3333333333333, 0x0000000000000000, 0x0000000000000000, 0x3fe999999999999a, 0x0000000000000000, 0x0000000000000000],
            [0x3ff0000000000000, 0x0000000000000000, 0x0000000000000000, 0x3ff3333333333333, 0x0000000000000000, 0x0000000000000000],
            [0x3ff6666666666666, 0x0000000000000000, 0x0000000000000000, 0x3ff9999999999999, 0x0000000000000000, 0x0000000000000000],
            [0x3ffccccccccccccd, 0x0000000000000000, 0x0000000000000000, 0x4000000000000000, 0x0000000000000000, 0x0000000000000000],
            [0x3fc9999999999998, 0x3fe0000000000000, 0x0000000000000000, 0x3fd9999999999999, 0x3fe0000000000000, 0x0000000000000000],
            [0x3fe3333333333333, 0x3fe0000000000000, 0x0000000000000000, 0x3fe999999999999a, 0x3fe0000000000000, 0x0000000000000000],
            [0x3ff0000000000000, 0x3fe0000000000000, 0x0000000000000000, 0x3ff3333333333333, 0x3fe0000000000000, 0x0000000000000000],
            [0x3ff6666666666666, 0x3fe0000000000000, 0x0000000000000000, 0x3ff86c2e08d79828, 0x3fe0000000000000, 0x0000000000000000],
            [0x3fc9999999999998, 0x3ff0000000000000, 0x0000000000000000, 0x3fd9999999999999, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fe3333333333333, 0x3ff0000000000000, 0x0000000000000000, 0x3fe999999999999a, 0x3ff0000000000000, 0x0000000000000000],
            [0x3ff0000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x3ff0481eb08fbac6, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fc9999999999998, 0x3ff8000000000000, 0x0000000000000000, 0x3fd9999999999999, 0x3ff8000000000000, 0x0000000000000000],
        ];
        check("m1110", &outcome, expected);
        // m1130
        let pattern = vec![
            PatternLine { angle: 0.0, base_point: Vec2::from_xy(0.0, 0.0), offset: Vec2::from_xy(0.0, 1.0), dash_length_items: vec![0.5, -0.5] },
        ];
        let edges = vec![
            EdgeSpec::Line { start: Vec2::from_xy(0.0, 0.0), end: Vec2::from_xy(2.0, 0.0) },
            EdgeSpec::Line { start: Vec2::from_xy(2.0, 0.0), end: Vec2::from_xy(2.0, 2.0) },
            EdgeSpec::Line { start: Vec2::from_xy(2.0, 2.0), end: Vec2::from_xy(0.0, 5.0) },
            EdgeSpec::Line { start: Vec2::from_xy(0.0, 2.0), end: Vec2::from_xy(0.0, 0.0) },
        ];
        let outcome = run_case(&pattern, edges);
        let expected: &[SegmentBits] = &[
            [0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x3fe0000000000000, 0x0000000000000000, 0x0000000000000000],
            [0x3ff0000000000000, 0x0000000000000000, 0x0000000000000000, 0x3ff8000000000000, 0x0000000000000000, 0x0000000000000000],
            [0x0000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x3fe0000000000000, 0x3ff0000000000000, 0x0000000000000000],
            [0x3ff0000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x3ff8000000000000, 0x3ff0000000000000, 0x0000000000000000],
            [0x0000000000000000, 0x4000000000000000, 0x0000000000000000, 0x3fe0000000000000, 0x4000000000000000, 0x0000000000000000],
            [0x3ff0000000000000, 0x4000000000000000, 0x0000000000000000, 0x3ff8000000000000, 0x4000000000000000, 0x0000000000000000],
            [0x0000000000000000, 0x4008000000000000, 0x0000000000000000, 0x3fe0000000000000, 0x4008000000000000, 0x0000000000000000],
            [0x3ff0000000000000, 0x4008000000000000, 0x0000000000000000, 0x3ff5555555555556, 0x4008000000000000, 0x0000000000000000],
            [0x0000000000000000, 0x4010000000000000, 0x0000000000000000, 0x3fe0000000000000, 0x4010000000000000, 0x0000000000000000],
        ];
        check("m1130", &outcome, expected);
        // m1340
        let pattern = vec![
            PatternLine { angle: 0.0, base_point: Vec2::from_xy(0.0, 0.0), offset: Vec2::from_xy(0.0, 0.5), dash_length_items: vec![0.2, -0.2] },
        ];
        let edges = vec![
            EdgeSpec::Arc { center: Vec2::from_xy(0.0, 0.0), radius: 2.0, start_deg: 0.0, end_deg: 1.0, ccw: true },
            EdgeSpec::Line { start: Vec2::from_xy(1.0, 2.0), end: Vec2::from_xy(0.0, 0.0) },
        ];
        let outcome = run_case(&pattern, edges);
        let expected: &[SegmentBits] = &[
            [0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x0000000000000000, 0x0000000000000000],
            [0x3fd999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x0000000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x0000000000000000],
            [0x3ff3333333333334, 0x0000000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x0000000000000000, 0x0000000000000000],
            [0x3ff999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x0000000000000000, 0x0000000000000000],
            [0x3fd999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3fe0000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3fe0000000000000, 0x0000000000000000],
            [0x3ff3333333333334, 0x3fe0000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x3fe0000000000000, 0x0000000000000000],
            [0x3ff999999999999a, 0x3fe0000000000000, 0x0000000000000000, 0x3ffc359d1cc1d3d9, 0x3fe0000000000000, 0x0000000000000000],
            [0x3fe0000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x3ff0000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3ff0000000000000, 0x0000000000000000],
            [0x3ff3333333333334, 0x3ff0000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x3ff8000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x3ff8000000000000, 0x0000000000000000],
            [0x3ff3333333333334, 0x3ff8000000000000, 0x0000000000000000, 0x3ff411df0995f148, 0x3ff8000000000000, 0x0000000000000000],
        ];
        check("m1340", &outcome, expected);
        // m2060
        let pattern = vec![
            PatternLine { angle: 0.0, base_point: Vec2::from_xy(0.0, 0.0), offset: Vec2::from_xy(1.0, 0.5), dash_length_items: vec![0.2, -0.2] },
        ];
        let edges = vec![
            EdgeSpec::Arc { center: Vec2::from_xy(0.0, 0.0), radius: 2.0, start_deg: 0.0, end_deg: 1.0, ccw: true },
            EdgeSpec::Line { start: Vec2::from_xy(0.0, 2.0), end: Vec2::from_xy(0.0, 0.0) },
        ];
        let outcome = run_case(&pattern, edges);
        let expected: &[SegmentBits] = &[
            [0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x0000000000000000, 0x0000000000000000],
            [0x3fd999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3fe3333333333334, 0x0000000000000000, 0x0000000000000000],
            [0x3fe999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x0000000000000000],
            [0x3ff3333333333334, 0x0000000000000000, 0x0000000000000000, 0x3ff6666666666667, 0x0000000000000000, 0x0000000000000000],
            [0x3ff999999999999a, 0x0000000000000000, 0x0000000000000000, 0x3ffccccccccccccd, 0x0000000000000000, 0x0000000000000000],
            [0x3fc9999999999998, 0x3fe0000000000000, 0x0000000000000000, 0x3fd9999999999999, 0x3fe0000000000000, 0x0000000000000000],
            [0x3fe3333333333333, 0x3fe0000000000000, 0x0000000000000000, 0x3fe999999999999a, 0x3fe0000000000000, 0x0000000000000000],
            [0x3ff0000000000000, 0x3fe0000000000000, 0x0000000000000000, 0x3ff3333333333333, 0x3fe0000000000000, 0x0000000000000000],
            [0x3ff6666666666666, 0x3fe0000000000000, 0x0000000000000000, 0x3ff86c2e08d79828, 0x3fe0000000000000, 0x0000000000000000],
            [0x3ca0000000000000, 0x3ff0000000000000, 0x0000000000000000, 0x3fc999999999999a, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fd9999999999998, 0x3ff0000000000000, 0x0000000000000000, 0x3fe3333333333332, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fe9999999999998, 0x3ff0000000000000, 0x0000000000000000, 0x3feffffffffffffe, 0x3ff0000000000000, 0x0000000000000000],
            [0x3fc9999999999990, 0x3ff8000000000000, 0x0000000000000000, 0x3fd9999999999995, 0x3ff8000000000000, 0x0000000000000000],
        ];
        check("m2060", &outcome, expected);
    }

    fn pairs_bits(segments: &[(Vec3, Vec3)]) -> Vec<SegmentBits> {
        segments
            .iter()
            .map(|(s, e)| {
                [
                    s.x.to_bits(),
                    s.y.to_bits(),
                    s.z.to_bits(),
                    e.x.to_bits(),
                    e.y.to_bits(),
                    e.z.to_bits(),
                ]
            })
            .collect()
    }

    #[test]
    fn hatch_baseline_zero_direction_maps_to_hatch_line_direction_error() {
        let origin = Vec2::from_xy(0.125, -0.375);
        let offset = Vec2::from_xy(-1.25, 0.75);
        let pattern = [0.5, -0.25];
        let err = HatchBaseLine::new(
            origin,
            Vec2::from_xy(0.0, 0.0),
            offset,
            &pattern,
            0.01,
        )
        .expect_err("zero direction must raise HatchLineDirectionError");
        assert_eq!(err, HatchError::HatchLineDirectionError);

        let baseline = HatchBaseLine::new(
            origin,
            Vec2::from_xy(0.6, 0.8),
            offset,
            &pattern,
            0.01,
        )
        .expect("unit direction baseline must be accepted");
        assert_eq!(baseline.origin.x.to_bits(), 0.125_f64.to_bits());
        assert_eq!(baseline.origin.y.to_bits(), (-0.375_f64).to_bits());
        assert_eq!(baseline.direction.x.to_bits(), 0.6_f64.to_bits());
        assert_eq!(baseline.direction.y.to_bits(), 0.8_f64.to_bits());
        assert_eq!(baseline.offset.x.to_bits(), (-1.25_f64).to_bits());
        assert_eq!(baseline.offset.y.to_bits(), 0.75_f64.to_bits());
        assert_eq!(baseline.normal_distance.to_bits(), 1.45_f64.to_bits());
        assert_eq!(baseline.line_pattern.len(), pattern.len());
        assert_eq!(baseline.line_pattern[0].to_bits(), 0.5_f64.to_bits());
        assert_eq!(baseline.line_pattern[1].to_bits(), (-0.25_f64).to_bits());
    }

    #[test]
    fn ellipse_edge_ratio_zero_end_zero_fails_in_start_param() {
        // end_angle=0.0 would take the end_param conversion branch, but
        // start_param fails first for ratio=0.0; the end_param error arm is
        // not executed or claimed here.
        let err = ellipse_edge_to_hpath(
            Vec2::from_xy(0.25, -0.5),
            Vec2::from_xy(1.5, 0.0),
            0.0,
            30.0,
            0.0,
            true,
        )
        .expect_err("ratio=0.0 ellipse must raise ZeroDivisionError");
        assert_eq!(err, HatchError::ZeroDivisionError);

        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &[PatternLine {
                angle: 0.0,
                base_point: Vec2::from_xy(0.125, 0.0),
                offset: Vec2::from_xy(0.0, 0.5),
                dash_length_items: vec![6.0, -6.0],
            }],
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A63101"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Ellipse {
                    center: Vec2::from_xy(0.25, -0.5),
                    major_axis: Vec2::from_xy(1.5, 0.0),
                    ratio: 0.625,
                    start_deg: 90.0,
                    end_deg: 270.0,
                    ccw: true,
                }],
            }],
            max_intersections: 12,
        });
        assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
        let expected = [
            (
                Vec3::from_xyz(0.125, 0.0, 0.0),
                Vec3::from_xyz(0.25, 0.0, 0.0),
            ),
            (
                Vec3::from_xyz(0.125, -1.0, 0.0),
                Vec3::from_xyz(0.2499999999999998, -1.0, 0.0),
            ),
            (
                Vec3::from_xyz(0.125, -0.5, 0.0),
                Vec3::from_xyz(0.24999999999999992, -0.5, 0.0),
            ),
        ];
        assert_eq!(outcome_segment_bits(&outcome), pairs_bits(&expected));
    }

    #[test]
    fn pattern_baselines_partial_preserves_prior_baselines_on_dense_error() {
        let lines = vec![
            PatternLine {
                angle: 0.0,
                base_point: Vec2::from_xy(0.25, -0.125),
                offset: Vec2::from_xy(0.0, 1.5),
                dash_length_items: vec![2.0, -1.0],
            },
            PatternLine {
                angle: 0.0,
                base_point: Vec2::from_xy(-0.5, 0.75),
                offset: Vec2::from_xy(0.0, 0.0002),
                dash_length_items: vec![0.75, -0.5],
            },
        ];
        let (out, result) = pattern_baselines_partial(&lines, 0.001, Vec2::new());
        assert_eq!(result, Err(HatchError::DenseHatchingLinesError));
        assert_eq!(out.len(), 1);
        let baseline = &out[0];
        assert_eq!(baseline.origin.x.to_bits(), 0.25_f64.to_bits());
        assert_eq!(baseline.origin.y.to_bits(), (-0.125_f64).to_bits());
        assert_eq!(baseline.direction.x.to_bits(), 1.0_f64.to_bits());
        assert_eq!(baseline.direction.y.to_bits(), 0.0_f64.to_bits());
        assert_eq!(baseline.offset.x.to_bits(), 0.0_f64.to_bits());
        assert_eq!(baseline.offset.y.to_bits(), 1.5_f64.to_bits());
        assert_eq!(baseline.normal_distance.to_bits(), 1.5_f64.to_bits());
        assert_eq!(baseline.line_pattern.len(), 2);
        assert_eq!(baseline.line_pattern[0].to_bits(), 2.0_f64.to_bits());
        assert_eq!(baseline.line_pattern[1].to_bits(), (-1.0_f64).to_bits());
    }

    #[test]
    fn hatch_entity_preserves_partial_baseline_segments_on_dense_error() {
        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &[
                PatternLine {
                    angle: 0.0,
                    base_point: Vec2::from_xy(0.125, 0.0),
                    offset: Vec2::from_xy(0.0, 0.375),
                    dash_length_items: vec![4.0, -4.0],
                },
                PatternLine {
                    angle: 0.0,
                    base_point: Vec2::from_xy(0.125, 0.0),
                    offset: Vec2::from_xy(0.0, 0.00002),
                    dash_length_items: vec![4.0, -4.0],
                },
            ],
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A1097C"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::Polyline {
                points: vec![
                    Vec3::from_xyz(0.0, 0.0, 0.0),
                    Vec3::from_xyz(1.5, 0.0, 0.0),
                    Vec3::from_xyz(1.5, 1.0, 0.0),
                    Vec3::from_xyz(0.0, 1.0, 0.0),
                ],
                closed: true,
            }],
            max_intersections: 16,
        });
        let failure = outcome.failure.as_ref().expect("dense baseline must fail");
        assert_eq!(failure.phase, HatchPhase::Iteration);
        assert_eq!(failure.error, HatchError::DenseHatchingLinesError);
        let expected = [
            (
                Vec3::from_xyz(0.125, 0.0, 0.0),
                Vec3::from_xyz(1.5, 0.0, 0.0),
            ),
            (
                Vec3::from_xyz(0.125, 0.375, 0.0),
                Vec3::from_xyz(1.5, 0.375, 0.0),
            ),
            (
                Vec3::from_xyz(0.125, 0.75, 0.0),
                Vec3::from_xyz(1.5, 0.75, 0.0),
            ),
        ];
        assert_eq!(outcome_segment_bits(&outcome), pairs_bits(&expected));
    }

    #[test]
    fn clamped_cubic_repeated_interior_knot_bezier_decomposition_succeeds() {
        let control_points = vec![
            Vec3::from_xyz(0.15, 0.1, 0.0),
            Vec3::from_xyz(0.7, 1.35, 0.0),
            Vec3::from_xyz(1.35, 0.25, 0.0),
            Vec3::from_xyz(1.95, 1.45, 0.0),
            Vec3::from_xyz(2.55, 0.35, 0.0),
            Vec3::from_xyz(3.15, 1.2, 0.0),
            Vec3::from_xyz(3.65, 0.15, 0.0),
        ];
        let knots = vec![
            0.0, 0.0, 0.0, 0.0, 0.25, 0.5, 0.5, 1.0, 1.0, 1.0, 1.0,
        ];
        let spline = dxf_math::bspline::BSpline::new(
            control_points.clone(),
            4,
            Some(knots.clone()),
            None,
        )
        .expect("clamped repeated-knot cubic spline must validate");
        assert_eq!(spline.degree(), 3);
        assert!(!spline.is_rational());
        assert!(spline.is_clamped());
        let curves = spline
            .bezier_decomposition()
            .expect("clamped cubic bezier decomposition must succeed");
        assert!(!curves.is_empty());

        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &[PatternLine {
                angle: 0.0,
                base_point: Vec2::from_xy(0.0, 0.0),
                offset: Vec2::from_xy(0.0, 0.5),
                dash_length_items: vec![8.0, -8.0],
            }],
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A13221"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points,
                    degree: 3,
                    knots,
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: 16,
        });
        assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
        let expected = [
            (
                Vec3::from_xyz(0.3526821631745624, 0.5, 0.0),
                Vec3::from_xyz(3.4248397559735224, 0.5, 0.0),
            ),
            (
                Vec3::from_xyz(1.661615961277699, 1.0, 0.0),
                Vec3::from_xyz(2.2007879916086224, 1.0, 0.0),
            ),
        ];
        assert_eq!(outcome_segment_bits(&outcome), pairs_bits(&expected));
    }

    #[test]
    fn clamped_cubic_near_tolerance_knots_bezier_decomposition_succeeds() {
        let control_points = vec![
            Vec3::from_xyz(0.2, 0.15, 0.0),
            Vec3::from_xyz(0.85, 1.25, 0.0),
            Vec3::from_xyz(1.5, 0.3, 0.0),
            Vec3::from_xyz(2.1, 1.35, 0.0),
            Vec3::from_xyz(2.75, 0.4, 0.0),
            Vec3::from_xyz(3.3, 1.15, 0.0),
        ];
        let knots = vec![
            0.0, 0.0, 0.0, 0.0, 0.5, 0.5000000000001, 1.0, 1.0, 1.0, 1.0,
        ];
        let spline = dxf_math::bspline::BSpline::new(
            control_points.clone(),
            4,
            Some(knots.clone()),
            None,
        )
        .expect("clamped near-tolerance cubic spline must validate");
        assert_eq!(spline.degree(), 3);
        assert!(!spline.is_rational());
        assert!(spline.is_clamped());
        let curves = spline
            .bezier_decomposition()
            .expect("clamped cubic bezier decomposition must succeed");
        assert!(!curves.is_empty());

        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &[PatternLine {
                angle: 0.0,
                base_point: Vec2::from_xy(0.0, 0.0),
                offset: Vec2::from_xy(0.0, 0.5),
                dash_length_items: vec![8.0, -8.0],
            }],
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A13222"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points,
                    degree: 3,
                    knots,
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: 16,
        });
        assert!(outcome.failure.is_none(), "failure {:?}", outcome.failure);
        let expected = [
            (
                Vec3::from_xyz(0.4708175157502117, 0.5, 0.0),
                Vec3::from_xyz(1.2850000000000001, 0.5, 0.0),
            ),
            (
                Vec3::from_xyz(2.835, 1.0, 0.0),
                Vec3::from_xyz(3.1651617370824443, 1.0, 0.0),
            ),
        ];
        assert_eq!(outcome_segment_bits(&outcome), pairs_bits(&expected));
    }

    #[test]
    fn clamped_cubic_knot_multiplicity_above_order_rejected_by_basis_validation() {
        // The guarded bezier_decomposition error arm is not reached or
        // claimed here: Basis validation rejects the interior run of five
        // 0.5 knots (order 4) when constructing the BSpline.
        let control_points = vec![
            Vec3::from_xyz(0.1, 0.1, 0.0),
            Vec3::from_xyz(0.6, 1.1, 0.0),
            Vec3::from_xyz(1.1, 0.2, 0.0),
            Vec3::from_xyz(1.6, 1.2, 0.0),
            Vec3::from_xyz(2.1, 0.3, 0.0),
            Vec3::from_xyz(2.6, 1.3, 0.0),
            Vec3::from_xyz(3.1, 0.4, 0.0),
            Vec3::from_xyz(3.6, 1.2, 0.0),
            Vec3::from_xyz(4.1, 0.2, 0.0),
        ];
        let knots = vec![
            0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5, 0.5, 1.0, 1.0, 1.0, 1.0,
        ];
        let err = dxf_math::bspline::BSpline::new(
            control_points.clone(),
            4,
            Some(knots.clone()),
            None,
        )
        .expect_err("knot multiplicity above order must be rejected by Basis validation");
        assert_eq!(err, dxf_math::constructions::GeoError::Value);

        let outcome = hatch_entity(&HatchEntitySpec {
            pattern_lines: &[PatternLine {
                angle: 0.0,
                base_point: Vec2::from_xy(0.0, 0.0),
                offset: Vec2::from_xy(0.0, 0.5),
                dash_length_items: vec![8.0, -8.0],
            }],
            elevation: 0.0,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            solid_fill: false,
            has_pattern: true,
            jiggle_origin: false,
            handle: Some("A13223"),
            entity_kind: HatchEntityKind::Hatch,
            offset: None,
            boundary_paths: &[BoundaryPathSpec::EdgePath {
                edges: vec![EdgeSpec::Spline {
                    control_points,
                    degree: 3,
                    knots,
                    weights: None,
                    fit_points: vec![],
                    start_tangent: None,
                    end_tangent: None,
                }],
            }],
            max_intersections: 16,
        });
        let failure = outcome.failure.expect("invalid knot multiplicity must fail");
        assert_eq!(failure.phase, HatchPhase::Iteration);
        assert_eq!(failure.error, HatchError::ValueError);
        assert!(outcome.segments.is_empty());
    }
}
