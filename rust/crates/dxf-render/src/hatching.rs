//! Mirrors `src/ezdxf/render/hatching.py` (pure geometry parts).
//!
//! Paths cross as explicit command lists (the `dxf-path` crate depends on this
//! one); `hatch_entity` is ported from boundary paths + pattern lines on.

use dxf_math::bezier::Bezier;
use dxf_math::linalg::cubic_equation;
use dxf_math::ocs::Ocs;
use dxf_math::vec2::Vec2;
use dxf_math::Vec3;
use std::collections::HashMap;

pub const MIN_HATCH_LINE_DISTANCE: f64 = 1e-4;
const KEY_NDIGITS: usize = 4;
const SORT_NDIGITS: usize = 10;
const REL_TOL: f64 = 1e-9;
const ABS_TOL: f64 = 1e-12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HatchError {
    HatchLineDirectionError,
    DenseHatchingLinesError,
}

impl HatchError {
    pub fn name(self) -> &'static str {
        match self {
            Self::HatchLineDirectionError => "HatchLineDirectionError",
            Self::DenseHatchingLinesError => "DenseHatchingLinesError",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntersectionType {
    None = 0,
    Regular = 1,
    Start = 2,
    End = 3,
    Collinear = 4,
}

#[derive(Debug, Clone, Copy)]
pub struct Intersection {
    pub kind: IntersectionType,
    pub p0: Vec2,
    pub p1: Vec2,
}

const NONE_VEC2: Vec2 = Vec2 { x: f64::NAN, y: f64::NAN };

impl Intersection {
    fn none() -> Self {
        Self { kind: IntersectionType::None, p0: NONE_VEC2, p1: NONE_VEC2 }
    }

    fn new(kind: IntersectionType, p0: Vec2, p1: Vec2) -> Self {
        Self { kind, p0, p1 }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub start: Vec2,
    pub end: Vec2,
    pub distance: f64,
}

fn det(a: Vec2, b: Vec2) -> f64 {
    a.x * b.y - a.y * b.x
}

fn dot(a: Vec2, b: Vec2) -> f64 {
    a.x * b.x + a.y * b.y
}

fn close(a: f64, b: f64) -> bool {
    let diff = (b - a).abs();
    diff <= (REL_TOL * b).abs() || diff <= (REL_TOL * a).abs() || diff <= ABS_TOL
}

pub fn isclose(a: Vec2, b: Vec2) -> bool {
    close(a.x, b.x) && close(a.y, b.y)
}

pub fn isclose3_pub(a: Vec3, b: Vec3) -> bool {
    isclose3(a, b)
}

fn isclose3(a: Vec3, b: Vec3) -> bool {
    close(a.x, b.x) && close(a.y, b.y) && close(a.z, b.z)
}

fn lerp(a: Vec2, b: Vec2, f: f64) -> Vec2 {
    Vec2::from_xy(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f)
}

fn lt(a: Vec2, b: Vec2) -> bool {
    if a.x == b.x {
        a.y < b.y
    } else {
        a.x < b.x
    }
}

/// Python `round(x, ndigits)` for finite floats.
fn round_n(x: f64, n: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{:.*}", n, x).parse().unwrap_or(x)
}

/// Python `divmod(a, b)` for floats (b != 0).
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

/// `math.fsum` (Shewchuk).
fn fsum(values: &[f64]) -> f64 {
    let mut partials: Vec<f64> = Vec::new();
    for &x0 in values {
        let mut x = x0;
        let mut i = 0;
        for k in 0..partials.len() {
            let mut y = partials[k];
            if x.abs() < y.abs() {
                std::mem::swap(&mut x, &mut y);
            }
            let hi = x + y;
            let lo = y - (hi - x);
            if lo != 0.0 {
                partials[i] = lo;
                i += 1;
            }
            x = hi;
        }
        partials.truncate(i);
        partials.push(x);
    }
    let mut n = partials.len();
    if n == 0 {
        return 0.0;
    }
    n -= 1;
    let mut hi = partials[n];
    let mut lo = 0.0;
    while n > 0 {
        let x = hi;
        n -= 1;
        let y = partials[n];
        hi = x + y;
        let yr = hi - x;
        lo = y - yr;
        if lo != 0.0 {
            break;
        }
    }
    if n > 0 && ((lo < 0.0 && partials[n - 1] < 0.0) || (lo > 0.0 && partials[n - 1] > 0.0)) {
        let y = lo * 2.0;
        let x = hi + y;
        let yr = x - hi;
        if y == yr {
            hi = x;
        }
    }
    hi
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
            return Intersection::new(IntersectionType::Regular, lerp(a, b, factor), NONE_VEC2);
        }
        Intersection::none()
    }

    pub fn intersect_cubic_bezier_curve(&self, curve: &[Vec3; 4]) -> Result<Vec<Intersection>, dxf_math::constructions::GeoError> {
        let p1 = self.origin.add(self.direction);
        let bez = Bezier::new(curve, 4).expect("4 points");
        Ok(intersection_params_ray_cubic_bezier(self.origin, p1, curve)?
            .into_iter()
            .map(|t| {
                let p = bez.point(t).expect("t in range");
                Intersection::new(IntersectionType::Regular, Vec2::from_xy(p.x, p.y), NONE_VEC2)
            })
            .collect())
    }
}

fn intersection_params_ray_cubic_bezier(p0: Vec2, p1: Vec2, cp: &[Vec3; 4]) -> Result<Vec<f64>, dxf_math::constructions::GeoError> {
    let pts = [[cp[0].x, cp[0].y], [cp[1].x, cp[1].y], [cp[2].x, cp[2].y], [cp[3].x, cp[3].y]];
    dxf_math::bezier_more::intersection_params_ray_cubic_bezier((p0.x, p0.y), (p1.x, p1.y), &pts)
        .map_err(|e| match e.name() { "ZeroDivisionError" => dxf_math::constructions::GeoError::ZeroDivision, _ => dxf_math::constructions::GeoError::Value })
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
    pub fn new(hatch_line: &HatchLine, pattern: &[f64]) -> Self {
        let abs: Vec<f64> = pattern.iter().map(|e| e.abs()).collect();
        Self {
            origin: hatch_line.origin,
            direction: hatch_line.direction,
            pattern: pattern.to_vec(),
            pattern_length: fsum(&abs),
        }
    }

    fn sequence_origin(&self, index: f64) -> Vec2 {
        self.origin.add(self.direction.mul(self.pattern_length * index))
    }

    pub fn render(&self, start: Vec2, end: Vec2) -> Vec<Seg> {
        let mut out = Vec::new();
        if isclose(start, end) {
            return out;
        }
        let length = self.pattern_length;
        if length < 1e-9 {
            out.push((start, end));
            return out;
        }
        let (mut start, mut end) = (start, end);
        let direction = self.direction;
        if dot(direction, end.sub(start)) < 0.0 {
            std::mem::swap(&mut start, &mut end);
        }
        let origin = self.origin;
        let s_dist = dot(direction, start.sub(origin));
        let e_dist = dot(direction, end.sub(origin));
        let (mut s_index, s_offset) = divmod(s_dist, length);
        let (e_index, e_offset) = divmod(e_dist, length);

        if s_index == e_index {
            self.render_offset_to_offset(s_index, s_offset, e_offset, &mut out);
            return out;
        }
        if s_offset > 0.0 {
            self.render_offset_to_offset(s_index, s_offset, length, &mut out);
            s_index += 1.0;
        }
        while s_index < e_index {
            self.render_full_pattern(s_index, &mut out);
            s_index += 1.0;
        }
        if e_offset > 0.0 {
            self.render_offset_to_offset(s_index, 0.0, e_offset, &mut out);
        }
        out
    }

    pub fn render_full_pattern(&self, index: f64, out: &mut Vec<Seg>) {
        let mut start_point = self.sequence_origin(index);
        for &dash in &self.pattern {
            if dash == 0.0 {
                out.push((start_point, start_point));
            } else {
                let end_point = start_point.add(self.direction.mul(dash.abs()));
                if dash > 0.0 {
                    out.push((start_point, end_point));
                }
                start_point = end_point;
            }
        }
    }

    pub fn render_offset_to_offset(&self, index: f64, s_offset: f64, e_offset: f64, out: &mut Vec<Seg>) {
        let origin = self.sequence_origin(index);
        let mut start_point = origin.add(self.direction.mul(s_offset));
        let mut distance = 0.0;
        for &dash in &self.pattern {
            distance += dash.abs();
            if distance < s_offset {
                continue;
            }
            if dash == 0.0 {
                out.push((start_point, start_point));
            } else {
                let end_point = origin.add(self.direction.mul(py_min(distance, e_offset)));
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

/// Python `min(a, b)`: returns `b` only if `b < a`.
fn py_min(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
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
        let h = direction.x.hypot(direction.y);
        if h == 0.0 {
            return Err(HatchError::HatchLineDirectionError);
        }
        let factor = 1.0 / h;
        let direction = Vec2::from_xy(direction.x * factor, direction.y * factor);
        let normal_distance = det(offset.neg(), direction.sub(offset));
        if normal_distance.abs() < min_hatch_line_distance {
            return Err(HatchError::DenseHatchingLinesError);
        }
        Ok(Self {
            origin,
            direction,
            offset,
            normal_distance,
            line_pattern: line_pattern.to_vec(),
            end: origin.add(direction),
        })
    }

    pub fn hatch_line(&self, distance: f64) -> HatchLine {
        let factor = distance / self.normal_distance;
        HatchLine {
            origin: self.origin.add(self.offset.mul(factor)),
            direction: self.direction,
            distance,
        }
    }

    pub fn signed_distance(&self, point: Vec2) -> f64 {
        det(self.origin.sub(point), self.end.sub(point))
    }

    pub fn pattern_renderer(&self, distance: f64) -> PatternRenderer {
        PatternRenderer::new(&self.hatch_line(distance), &self.line_pattern)
    }
}

pub fn hatch_line_distances(point_distances: &[f64], normal_distance: f64) -> Vec<f64> {
    let factors: Vec<f64> = point_distances.iter().map(|d| d / normal_distance).collect();
    let max = factors.iter().cloned().fold(f64::NEG_INFINITY, |a, b| if b > a { b } else { a });
    let min = factors.iter().cloned().fold(f64::INFINITY, |a, b| if b < a { b } else { a });
    let max_n = max.ceil() as i64;
    let min_n = min.ceil() as i64;
    (min_n..max_n).map(|n| normal_distance * n as f64).collect()
}

type Hits = Vec<(Intersection, f64)>;

pub fn intersect_polygon(baseline: &HatchBaseLine, polygon: &[Vec2]) -> Hits {
    let mut out = Vec::new();
    let mut count = polygon.len();
    if count < 3 {
        return out;
    }
    if isclose(polygon[0], polygon[count - 1]) {
        count -= 1;
        if count < 3 {
            return out;
        }
    }
    let mut prev_point = polygon[count - 1];
    let mut dist_prev = baseline.signed_distance(prev_point);
    for &point in polygon.iter().take(count) {
        let dist_point = baseline.signed_distance(point);
        for d in hatch_line_distances(&[dist_prev, dist_point], baseline.normal_distance) {
            let ip = baseline.hatch_line(d).intersect_line(prev_point, point, dist_prev, dist_point);
            if ip.kind != IntersectionType::None && ip.kind != IntersectionType::Collinear {
                out.push((ip, d));
            }
        }
        prev_point = point;
        dist_prev = dist_point;
    }
    out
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

/// `quadratic_to_cubic_bezier`
fn quadratic_to_cubic(start: Vec3, control: Vec3, end: Vec3) -> Result<[Vec3; 4], dxf_math::constructions::GeoError> {
    dxf_math::bezier_more::quadratic_to_cubic_bezier(&[start, control, end])
        .map_err(|e| match e {
            dxf_math::bezier_more::CurveError::InvalidParameters => dxf_math::constructions::GeoError::InvalidParameters,
            dxf_math::bezier_more::CurveError::ZeroDivision => dxf_math::constructions::GeoError::ZeroDivision,
            dxf_math::bezier_more::CurveError::InvalidIndex => dxf_math::constructions::GeoError::InvalidIndex,
            dxf_math::bezier_more::CurveError::ArithmeticOverflow => dxf_math::constructions::GeoError::ArithmeticOverflow,
            dxf_math::bezier_more::CurveError::InvalidNumber => dxf_math::constructions::GeoError::InvalidNumber,
            dxf_math::bezier_more::CurveError::InvalidAxis => dxf_math::constructions::GeoError::InvalidAxis,
        })
}

fn v2(p: Vec3) -> Vec2 {
    Vec2::from_xy(p.x, p.y)
}

pub fn path_elements(path: &HPath) -> Result<Vec<PathElement>, dxf_math::constructions::GeoError> {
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

pub fn intersect_path(baseline: &HatchBaseLine, path: &HPath) -> Result<Hits, dxf_math::constructions::GeoError> {
    let mut out = Vec::new();
    for el in path_elements(path)? {
        match el {
            PathElement::Cubic(cp) => {
                let dists: Vec<f64> = cp.iter().map(|p| baseline.signed_distance(v2(*p))).collect();
                for d in hatch_line_distances(&dists, baseline.normal_distance) {
                    for ip in baseline.hatch_line(d).intersect_cubic_bezier_curve(&cp)? {
                        out.push((ip, d));
                    }
                }
            }
            PathElement::Line(a, b) => {
                let dist_a = baseline.signed_distance(a);
                let dist_b = baseline.signed_distance(b);
                for d in hatch_line_distances(&[dist_a, dist_b], baseline.normal_distance) {
                    let ip = baseline.hatch_line(d).intersect_line(a, b, dist_a, dist_b);
                    if ip.kind != IntersectionType::None && ip.kind != IntersectionType::Collinear {
                        out.push((ip, d));
                    }
                }
            }
        }
    }
    Ok(out)
}

pub fn hatch_polygons(baseline: &HatchBaseLine, polygons: &[Vec<Vec2>]) -> Vec<Line> {
    hatch_geometry(baseline, polygons.iter().map(|p| intersect_polygon(baseline, p)))
}

pub fn hatch_paths(baseline: &HatchBaseLine, paths: &[HPath]) -> Result<Vec<Line>, dxf_math::constructions::GeoError> {
    let hits = paths.iter().map(|p| intersect_path(baseline, p)).collect::<Result<Vec<_>, _>>()?;
    Ok(hatch_geometry(baseline, hits.into_iter()))
}

fn hatch_geometry(_baseline: &HatchBaseLine, hits: impl Iterator<Item = Hits>) -> Vec<Line> {
    let mut order: Vec<(f64, Vec<Intersection>)> = Vec::new();
    let mut index: HashMap<u64, usize> = HashMap::new();
    for hs in hits {
        for (ip, distance) in hs {
            let key = round_n(distance, KEY_NDIGITS);
            let bits = (key + 0.0).to_bits();
            let slot = *index.entry(bits).or_insert_with(|| {
                order.push((key, Vec::new()));
                order.len() - 1
            });
            order[slot].1.push(ip);
        }
    }

    let mut out = Vec::new();
    for (distance, vertices) in order.iter_mut() {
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
    out
}

fn line_segments(vertices: &mut [Intersection], distance: f64) -> Vec<Line> {
    let mut out = Vec::new();
    if vertices.len() < 2 {
        return out;
    }
    let key = |p: &Intersection| Vec2::from_xy(round_n(p.p0.x, SORT_NDIGITS), round_n(p.p0.y, SORT_NDIGITS));
    vertices.sort_by(|a, b| {
        let (ka, kb) = (key(a), key(b));
        if lt(ka, kb) {
            std::cmp::Ordering::Less
        } else if lt(kb, ka) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    let mut inside = false;
    let mut prev: Option<Vec2> = None;
    for ip in vertices.iter() {
        if ip.kind == IntersectionType::None || ip.kind == IntersectionType::Collinear {
            continue;
        }
        let point = ip.p0;
        let Some(pp) = prev else {
            inside = true;
            prev = Some(point);
            continue;
        };
        if inside {
            out.push(Line { start: pp, end: point, distance });
        }
        inside = !inside;
        prev = Some(point);
    }
    out
}

/// Pattern line: angle (deg), base point, offset, dash items.
#[derive(Debug, Clone)]
pub struct PatternLine {
    pub angle: f64,
    pub base_point: Vec2,
    pub offset: Vec2,
    pub dash_length_items: Vec<f64>,
}

/// `pattern_baselines` without the random jiggle (`jiggle` is the given offset).
pub fn pattern_baselines(
    lines: &[PatternLine],
    min_hatch_line_distance: f64,
    jiggle: Vec2,
) -> Result<Vec<HatchBaseLine>, HatchError> {
    lines
        .iter()
        .map(|l| {
            let direction = Vec2::from_xy(
                (l.angle * (std::f64::consts::PI / 180.0)).cos(),
                (l.angle * (std::f64::consts::PI / 180.0)).sin(),
            );
            HatchBaseLine::new(
                l.base_point.add(jiggle),
                direction,
                l.offset,
                &l.dash_length_items,
                min_hatch_line_distance,
            )
        })
        .collect()
}

/// Tail of `hatch_entity` (paths are the OCS boundary paths); mirrors the
/// oracle quirk of yielding the OCS line again after the WCS one.
pub fn hatch_entity_lines(
    baselines: &[HatchBaseLine],
    paths: &[HPath],
    ocs: &Ocs,
    elevation: f64,
) -> Result<Vec<(Vec3, Vec3)>, dxf_math::constructions::GeoError> {
    let mut out = Vec::new();
    for baseline in baselines {
        for line in hatch_paths(baseline, paths)? {
            let renderer = baseline.pattern_renderer(line.distance);
            for (s, e) in renderer.render(line.start, line.end) {
                if ocs.transform {
                    out.push((
                        ocs.to_wcs(Vec3::from_xyz(s.x, s.y, elevation)),
                        ocs.to_wcs(Vec3::from_xyz(e.x, e.y, elevation)),
                    ));
                }
                out.push((Vec3::from_xyz(s.x, s.y, 0.0), Vec3::from_xyz(e.x, e.y, 0.0)));
            }
        }
    }
    Ok(out)
}
