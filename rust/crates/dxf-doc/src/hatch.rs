//! HATCH data (`DXFPolygon`): boundary paths, pattern, gradient and seeds,
//! mirroring `polygon.py`, `boundary_paths.py`, `pattern.py` and `gradient.py`.
//! The AcDbHatch attributes stay in the namespace; this module keeps the
//! tag-structured parts that Python loads out of the tag stream.

use crate::entitydb::Res;
use crate::pyval::PyErr;
use crate::tables::{code_of, item_text, line};
use dxf_codec::pynum::py_float_repr;
use dxf_codec::tag::TagValue;
use dxf_codec::text::CompiledItem;
use serde_json::{json, Value};

const PATH_CODES: [i32; 18] = [10, 11, 12, 13, 40, 42, 50, 51, 72, 73, 74, 92, 93, 94, 95, 96, 97, 330];
const PATTERN_DEFINITION_LINE_CODES: [i32; 7] = [53, 43, 44, 45, 46, 79, 49];
const SEED_CODES: [i32; 3] = [98, 10, 20];

const BOUNDARY_PATH_POLYLINE: i64 = 2;
const NUMBER_OF_BOUNDARY_PATHS: i32 = 91;
const NUMBER_OF_PATTERN_LINES: i32 = 78;
const SEED_POINT_COUNT: i32 = 98;
const GRADIENT_START: i32 = 450;
const PATH_FLAGS: i32 = 92;
const EDGE_TYPE: i32 = 72;
const PATTERN_LINE_START: i32 = 53;
const SOURCE_OBJECT_COUNT: i32 = 97;
const SOURCE_OBJECT_HANDLE: i32 = 330;
const DXF2000: &str = "AC1015";
const DXF2010: &str = "AC1024";

#[derive(Debug, Clone)]
pub struct Spline {
    pub degree: i64,
    pub rational: i64,
    pub periodic: i64,
    pub knots: Vec<f64>,
    pub control_points: Vec<[f64; 2]>,
    pub fit_points: Vec<[f64; 2]>,
    pub weights: Vec<f64>,
    pub start_tangent: Option<[f64; 2]>,
    pub end_tangent: Option<[f64; 2]>,
}

#[derive(Debug, Clone)]
pub enum Edge {
    Line { start: [f64; 2], end: [f64; 2] },
    Arc { center: [f64; 2], radius: f64, start_angle: f64, end_angle: f64, ccw: bool },
    Ellipse { center: [f64; 2], major_axis: [f64; 2], ratio: f64, start_angle: f64, end_angle: f64, ccw: bool },
    Spline(Spline),
}

#[derive(Debug, Clone)]
pub enum Path {
    Polyline { flags: i64, is_closed: i64, vertices: Vec<[f64; 3]>, source: Vec<String> },
    Edges { flags: i64, edges: Vec<Edge>, source: Vec<String> },
}

#[derive(Debug, Clone)]
pub struct PatternLine {
    pub angle: f64,
    pub base_point: [f64; 2],
    pub offset: [f64; 2],
    pub dashes: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct Gradient {
    pub kind: i64,
    pub number_of_colors: i64,
    pub color1: [i64; 3],
    pub aci1: Option<i64>,
    pub color2: [i64; 3],
    pub aci2: Option<i64>,
    pub one_color: i64,
    pub rotation: f64,
    pub centered: f64,
    pub tint: f64,
    pub name: String,
}

impl Default for Gradient {
    fn default() -> Self {
        Self {
            kind: 1,
            number_of_colors: 2,
            color1: [0, 0, 0],
            aci1: None,
            color2: [255, 255, 255],
            aci2: None,
            one_color: 0,
            rotation: 0.0,
            centered: 0.0,
            tint: 0.0,
            name: "LINEAR".to_string(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Hatch {
    pub paths: Vec<Path>,
    /// `None`: no pattern object; an empty pattern is still exported.
    pub pattern: Option<Vec<PatternLine>>,
    pub gradient: Option<Gradient>,
    pub seeds: Vec<[f64; 2]>,
}

// -- tag helpers ------------------------------------------------------------------

fn float(item: &CompiledItem) -> Res<f64> {
    match item {
        CompiledItem::Tag(t) => match &t.value {
            TagValue::Float(x) => Ok(*x),
            TagValue::Int(n) => Ok(*n as f64),
            TagValue::Str(_) => Err(PyErr::Unsupported),
        },
        _ => Err(PyErr::Unsupported),
    }
}

fn int(item: &CompiledItem) -> Res<i64> {
    match item {
        CompiledItem::Tag(t) => match &t.value {
            TagValue::Int(n) => Ok(*n),
            _ => Err(PyErr::Unsupported),
        },
        _ => Err(PyErr::Unsupported),
    }
}

fn point(item: &CompiledItem) -> Res<[f64; 2]> {
    match item {
        CompiledItem::Vertex(v) if v.coords.len() >= 2 => Ok([v.coords[0], v.coords[1]]),
        _ => Err(PyErr::Unsupported),
    }
}

/// `Tags.collect_consecutive_tags`.
fn collect_consecutive(tags: &[CompiledItem], codes: &[i32], start: usize) -> Vec<CompiledItem> {
    tags.iter().skip(start).take_while(|i| codes.contains(&code_of(i))).cloned().collect()
}

/// `del tags[start:end]` (Python slices clamp).
fn delete_range(tags: &mut Vec<CompiledItem>, start: usize, end: usize) {
    let end = end.min(tags.len());
    if start < end {
        tags.drain(start..end);
    }
}

/// `group_tags`: tags in front of the first split tag are skipped.
fn group_tags(tags: &[CompiledItem], splitcode: i32) -> Vec<Vec<CompiledItem>> {
    let mut groups: Vec<Vec<CompiledItem>> = Vec::new();
    for item in tags {
        if code_of(item) == splitcode {
            groups.push(vec![item.clone()]);
        } else if let Some(group) = groups.last_mut() {
            group.push(item.clone());
        }
    }
    groups
}

// -- loading ----------------------------------------------------------------------

/// `pop_source_boundary_objects_tags`.
fn pop_source_boundary_objects(tags: &mut Vec<CompiledItem>) -> Res<Vec<String>> {
    let mut handles = Vec::new();
    while let Some(last) = tags.last() {
        let code = code_of(last);
        if code != SOURCE_OBJECT_COUNT && code != SOURCE_OBJECT_HANDLE {
            break;
        }
        let last = tags.pop().ok_or(PyErr::IndexError)?;
        if code == SOURCE_OBJECT_HANDLE {
            handles.push(item_text(&last)?);
        } else {
            handles.reverse();
            return Ok(handles);
        }
    }
    Ok(Vec::new())
}

fn load_polyline(mut tags: Vec<CompiledItem>, flags: i64) -> Res<Path> {
    let source = pop_source_boundary_objects(&mut tags)?;
    let mut vertices: Vec<[f64; 3]> = Vec::new();
    let mut is_closed = 0;
    for item in &tags {
        match code_of(item) {
            10 => {
                let [x, y] = point(item)?;
                vertices.push([x, y, 0.0]);
            }
            42 => {
                let last = vertices.pop().ok_or(PyErr::IndexError)?;
                vertices.push([last[0], last[1], float(item)?]);
            }
            73 => is_closed = int(item)?,
            _ => {}
        }
    }
    Ok(Path::Polyline { flags, is_closed, vertices, source })
}

fn load_line(tags: &[CompiledItem]) -> Res<Edge> {
    let (mut start, mut end) = ([0.0; 2], [0.0; 2]);
    for item in tags {
        match code_of(item) {
            10 => start = point(item)?,
            11 => end = point(item)?,
            _ => {}
        }
    }
    Ok(Edge::Line { start, end })
}

/// Counter-clockwise start/end angles (clockwise ones are stored complementary).
fn ccw_angles(ccw: bool, start: f64, end: f64) -> (f64, f64) {
    if ccw {
        (start, end)
    } else {
        (360.0 - end, 360.0 - start)
    }
}

fn load_arc(tags: &[CompiledItem]) -> Res<Edge> {
    let (mut center, mut radius, mut start, mut end, mut ccw) = ([0.0; 2], 1.0, 0.0, 0.0, true);
    for item in tags {
        match code_of(item) {
            10 => center = point(item)?,
            40 => radius = float(item)?,
            50 => start = float(item)?,
            51 => end = float(item)?,
            73 => ccw = int(item)? != 0,
            _ => {}
        }
    }
    let (start_angle, end_angle) = ccw_angles(ccw, start, end);
    Ok(Edge::Arc { center, radius, start_angle, end_angle, ccw })
}

fn load_ellipse(tags: &[CompiledItem]) -> Res<Edge> {
    let (mut center, mut major_axis, mut ratio, mut start, mut end, mut ccw) = ([0.0; 2], [1.0, 0.0], 1.0, 0.0, 0.0, true);
    for item in tags {
        match code_of(item) {
            10 => center = point(item)?,
            11 => major_axis = point(item)?,
            40 => ratio = float(item)?,
            50 => start = float(item)?,
            51 => end = float(item)?,
            73 => ccw = int(item)? != 0,
            _ => {}
        }
    }
    let (start_angle, end_angle) = ccw_angles(ccw, start, end);
    Ok(Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw })
}

fn load_spline(tags: &[CompiledItem]) -> Res<Edge> {
    let mut s = Spline {
        degree: 3,
        rational: 0,
        periodic: 0,
        knots: Vec::new(),
        control_points: Vec::new(),
        fit_points: Vec::new(),
        weights: Vec::new(),
        start_tangent: None,
        end_tangent: None,
    };
    for item in tags {
        match code_of(item) {
            94 => s.degree = int(item)?,
            73 => s.rational = int(item)?,
            74 => s.periodic = int(item)?,
            40 => s.knots.push(float(item)?),
            42 => s.weights.push(float(item)?),
            10 => s.control_points.push(point(item)?),
            11 => s.fit_points.push(point(item)?),
            12 => s.start_tangent = Some(point(item)?),
            13 => s.end_tangent = Some(point(item)?),
            _ => {}
        }
    }
    Ok(Edge::Spline(s))
}

fn load_edges(mut tags: Vec<CompiledItem>, flags: i64) -> Res<Path> {
    let source = pop_source_boundary_objects(&mut tags)?;
    let mut edges = Vec::new();
    for group in group_tags(&tags, EDGE_TYPE) {
        let body = &group[1..];
        match int(&group[0])? {
            1 => edges.push(load_line(body)?),
            2 => edges.push(load_arc(body)?),
            3 => edges.push(load_ellipse(body)?),
            4 => edges.push(load_spline(body)?),
            _ => {}
        }
    }
    Ok(Path::Edges { flags, edges, source })
}

/// `BoundaryPaths.load_tags`.
fn load_paths(tags: &[CompiledItem]) -> Res<Vec<Path>> {
    if code_of(&tags[0]) != PATH_FLAGS {
        return Err(PyErr::AssertionError);
    }
    let mut paths = Vec::new();
    for group in group_tags(tags, PATH_FLAGS) {
        let flags = int(&group[0])?;
        if flags & BOUNDARY_PATH_POLYLINE != 0 {
            paths.push(load_polyline(group, flags)?);
        } else {
            paths.push(load_edges(group, flags)?);
        }
    }
    Ok(paths)
}

fn load_pattern(tags: &[CompiledItem]) -> Res<Vec<PatternLine>> {
    let mut lines = Vec::new();
    for group in group_tags(tags, PATTERN_LINE_START) {
        let mut p = [0.0; 5];
        let mut dashes = Vec::new();
        for item in &group {
            match code_of(item) {
                49 => dashes.push(float(item)?),
                53 => p[0] = float(item)?,
                43 => p[1] = float(item)?,
                44 => p[2] = float(item)?,
                45 => p[3] = float(item)?,
                46 => p[4] = float(item)?,
                _ => {}
            }
        }
        lines.push(PatternLine { angle: p[0], base_point: [p[1], p[2]], offset: [p[3], p[4]], dashes });
    }
    Ok(lines)
}

pub(crate) fn int2rgb(value: i64) -> [i64; 3] {
    [(value >> 16) & 0xFF, (value >> 8) & 0xFF, value & 0xFF]
}

pub(crate) fn rgb2int(rgb: [i64; 3]) -> i64 {
    ((rgb[0] & 0xFF) << 16) | ((rgb[1] & 0xFF) << 8) | (rgb[2] & 0xFF)
}

fn load_gradient(tags: &[CompiledItem]) -> Res<Gradient> {
    let mut g = Gradient { kind: int(&tags[0])?, ..Gradient::default() };
    let (mut first_color, mut first_aci) = (true, true);
    for item in tags {
        match code_of(item) {
            460 => g.rotation = float(item)?.to_degrees(),
            461 => g.centered = float(item)?,
            452 => g.one_color = int(item)?,
            462 => g.tint = float(item)?,
            470 => match item {
                CompiledItem::Tag(t) => match &t.value {
                    TagValue::Str(s) => g.name = s.clone(),
                    _ => return Err(PyErr::Unsupported),
                },
                _ => return Err(PyErr::Unsupported),
            },
            453 => g.number_of_colors = int(item)?,
            63 => {
                if first_aci {
                    g.aci1 = Some(int(item)?);
                    first_aci = false;
                } else {
                    g.aci2 = Some(int(item)?);
                }
            }
            421 => {
                if first_color {
                    g.color1 = int2rgb(int(item)?);
                    first_color = false;
                } else {
                    g.color2 = int2rgb(int(item)?);
                }
            }
            _ => {}
        }
    }
    Ok(g)
}

impl Hatch {
    /// `DXFPolygon.load_dxf_attribs` up to `fast_load_dxfattribs`: takes the
    /// AcDbHatch subclass tags and returns the remaining attribute tags.
    pub fn load(subclass: &[CompiledItem]) -> Res<(Hatch, Vec<CompiledItem>)> {
        Self::load_polygon(subclass, true)
    }

    /// `DXFPolygon.load_dxf_attribs`; MPOLYGON keeps the seed tags (`load_seeds` is a no-op).
    pub fn load_polygon(subclass: &[CompiledItem], seeds: bool) -> Res<(Hatch, Vec<CompiledItem>)> {
        let mut tags: Vec<CompiledItem> = subclass.iter().skip(1).cloned().collect();
        let mut hatch = Hatch::default();

        let start = tags
            .iter()
            .position(|i| code_of(i) == NUMBER_OF_BOUNDARY_PATHS)
            .ok_or(PyErr::DxfStructureError)?;
        let path_tags = collect_consecutive(&tags, &PATH_CODES, start + 1);
        if !path_tags.is_empty() {
            hatch.paths = load_paths(&path_tags)?;
        }
        delete_range(&mut tags, start, start + path_tags.len() + 1);

        if let Some(index) = tags.iter().position(|i| code_of(i) == GRADIENT_START) {
            hatch.gradient = Some(load_gradient(&tags[index..])?);
            tags.truncate(index);
        }

        if let Some(index) = tags.iter().position(|i| code_of(i) == NUMBER_OF_PATTERN_LINES) {
            let pattern_tags = collect_consecutive(&tags, &PATTERN_DEFINITION_LINE_CODES, index + 1);
            hatch.pattern = Some(load_pattern(&pattern_tags)?);
            delete_range(&mut tags, index, index + pattern_tags.len() + 1);
        }

        if !seeds {
            return Ok((hatch, tags));
        }
        if let Some(index) = tags.iter().position(|i| code_of(i) == SEED_POINT_COUNT) {
            let seed_data = collect_consecutive(&tags, &SEED_CODES, index);
            // The count tag is part of `seed_data`, the deletion still takes one more.
            delete_range(&mut tags, index, index + seed_data.len() + 1);
            for item in seed_data.iter().filter(|i| code_of(i) == 10) {
                hatch.seeds.push(point(item)?);
            }
        }
        Ok((hatch, tags))
    }

    pub fn to_json(&self) -> Value {
        json!({
            "paths": self.paths.iter().map(path_json).collect::<Vec<_>>(),
            "pattern": self.pattern.as_ref().map(|lines| lines.iter().map(|l| json!({
                "angle": l.angle, "base": l.base_point, "offset": l.offset, "dashes": l.dashes,
            })).collect::<Vec<_>>()),
            "gradient": self.gradient.as_ref().map(|g| json!({
                "kind": g.kind, "colors": g.number_of_colors, "color1": g.color1, "aci1": g.aci1,
                "color2": g.color2, "aci2": g.aci2, "one_color": g.one_color, "rotation": g.rotation,
                "centered": g.centered, "tint": g.tint, "name": g.name,
            })),
            "seeds": self.seeds,
        })
    }
}

fn edge_json(edge: &Edge) -> Value {
    match edge {
        Edge::Line { start, end } => json!({"type": "line", "start": start, "end": end}),
        Edge::Arc { center, radius, start_angle, end_angle, ccw } => json!({
            "type": "arc", "center": center, "radius": radius, "start_angle": start_angle,
            "end_angle": end_angle, "ccw": i64::from(*ccw),
        }),
        Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw } => json!({
            "type": "ellipse", "center": center, "major_axis": major_axis, "ratio": ratio,
            "start_angle": start_angle, "end_angle": end_angle, "ccw": i64::from(*ccw),
        }),
        Edge::Spline(s) => json!({
            "type": "spline", "degree": s.degree, "rational": s.rational, "periodic": s.periodic,
            "knots": s.knots, "control_points": s.control_points, "fit_points": s.fit_points,
            "weights": s.weights, "start_tangent": s.start_tangent, "end_tangent": s.end_tangent,
        }),
    }
}

fn path_json(path: &Path) -> Value {
    match path {
        Path::Polyline { flags, is_closed, vertices, source } => json!({
            "type": "polyline", "flags": flags, "closed": is_closed, "vertices": vertices, "source": source,
        }),
        Path::Edges { flags, edges, source } => json!({
            "type": "edges", "flags": flags, "edges": edges.iter().map(edge_json).collect::<Vec<_>>(), "source": source,
        }),
    }
}

// -- export -----------------------------------------------------------------------

fn write_float(out: &mut String, code: i32, value: f64) {
    line(out, code, &py_float_repr(value));
}

fn write_int(out: &mut String, code: i32, value: i64) {
    line(out, code, &value.to_string());
}

fn write_len(out: &mut String, code: i32, len: usize) {
    line(out, code, &len.to_string());
}

fn write_source_boundary_objects(out: &mut String, handles: &[String]) {
    write_len(out, SOURCE_OBJECT_COUNT, handles.len());
    for handle in handles {
        line(out, SOURCE_OBJECT_HANDLE, handle);
    }
}

fn write_point(out: &mut String, code: i32, p: [f64; 2]) {
    write_float(out, code, p[0]);
    write_float(out, code + 10, p[1]);
}

/// `SplineEdge.export_dxf`; updates `rational` and the tangents like Python.
fn write_spline(s: &mut Spline, version: &str, out: &mut String) -> Res<()> {
    if !s.weights.is_empty() {
        if s.weights.len() != s.control_points.len() {
            return Err(PyErr::DxfValueError);
        }
        s.rational = 1;
    } else {
        s.rational = 0;
    }
    write_int(out, EDGE_TYPE, 4);
    write_int(out, 94, s.degree);
    write_int(out, 73, s.rational);
    write_int(out, 74, s.periodic);
    write_len(out, 95, s.knots.len());
    write_len(out, 96, s.control_points.len());
    if s.knots.is_empty() {
        return Err(PyErr::DxfValueError);
    }
    for knot in &s.knots {
        write_float(out, 40, *knot);
    }
    for (index, p) in s.control_points.iter().enumerate() {
        write_point(out, 10, *p);
        if s.rational != 0 {
            write_float(out, 42, s.weights[index]);
        }
    }
    if !s.fit_points.is_empty() {
        let cp = &s.control_points;
        if cp.len() > 1 {
            if s.start_tangent.is_none() {
                s.start_tangent = Some([cp[1][0] - cp[0][0], cp[1][1] - cp[0][1]]);
            }
            if s.end_tangent.is_none() {
                let (a, b) = (cp[cp.len() - 1], cp[cp.len() - 2]);
                s.end_tangent = Some([a[0] - b[0], a[1] - b[1]]);
            }
        }
        write_len(out, SOURCE_OBJECT_COUNT, s.fit_points.len());
        for p in &s.fit_points {
            write_point(out, 11, *p);
        }
    } else if version >= DXF2010 {
        write_int(out, SOURCE_OBJECT_COUNT, 0);
    }
    if let Some(t) = s.start_tangent {
        write_point(out, 12, t);
    }
    if let Some(t) = s.end_tangent {
        write_point(out, 13, t);
    }
    Ok(())
}

fn write_edge(edge: &mut Edge, version: &str, out: &mut String) -> Res<()> {
    match edge {
        Edge::Line { start, end } => {
            write_int(out, EDGE_TYPE, 1);
            write_point(out, 10, *start);
            write_point(out, 11, *end);
        }
        Edge::Arc { center, radius, start_angle, end_angle, ccw } => {
            write_int(out, EDGE_TYPE, 2);
            let (start, end) = ccw_angles(*ccw, *start_angle, *end_angle);
            write_point(out, 10, *center);
            write_float(out, 40, *radius);
            write_float(out, 50, start);
            write_float(out, 51, end);
            write_int(out, 73, i64::from(*ccw));
        }
        Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw } => {
            write_int(out, EDGE_TYPE, 3);
            write_point(out, 10, *center);
            write_point(out, 11, *major_axis);
            write_float(out, 40, *ratio);
            let (start, end) = ccw_angles(*ccw, *start_angle, *end_angle);
            write_float(out, 50, start);
            write_float(out, 51, end);
            write_int(out, 73, i64::from(*ccw));
        }
        Edge::Spline(s) => write_spline(s, version, out)?,
    }
    Ok(())
}

fn write_path(path: &mut Path, mpolygon: bool, version: &str, out: &mut String) -> Res<()> {
    match path {
        Path::Polyline { flags, is_closed, vertices, source } => {
            let has_bulge = vertices.iter().any(|v| v[2] != 0.0);
            write_int(out, PATH_FLAGS, *flags);
            if mpolygon {
                write_int(out, 73, *is_closed);
                write_int(out, 72, i64::from(has_bulge));
            } else {
                write_int(out, 72, i64::from(has_bulge));
                write_int(out, 73, *is_closed);
            }
            write_len(out, 93, vertices.len());
            for v in vertices.iter() {
                write_point(out, 10, [v[0], v[1]]);
                if has_bulge {
                    write_float(out, 42, v[2]);
                }
            }
            if !mpolygon {
                write_source_boundary_objects(out, source);
            }
        }
        Path::Edges { flags, edges, source } => {
            write_int(out, PATH_FLAGS, *flags);
            write_len(out, 93, edges.len());
            for edge in edges.iter_mut() {
                write_edge(edge, version, out)?;
            }
            write_source_boundary_objects(out, source);
        }
    }
    Ok(())
}

impl Hatch {
    /// `BoundaryPaths.export_dxf`.
    pub fn write_paths(&mut self, mpolygon: bool, version: &str, out: &mut String) -> Res<()> {
        write_len(out, NUMBER_OF_BOUNDARY_PATHS, self.paths.len());
        for path in &mut self.paths {
            write_path(path, mpolygon, version, out)?;
        }
        Ok(())
    }

    /// `Pattern.export_dxf`.
    pub fn write_pattern_lines(lines: &[PatternLine], out: &mut String) {
        if lines.is_empty() {
            return;
        }
        write_len(out, NUMBER_OF_PATTERN_LINES, lines.len());
        for l in lines {
            write_float(out, PATTERN_LINE_START, l.angle);
            write_float(out, 43, l.base_point[0]);
            write_float(out, 44, l.base_point[1]);
            write_float(out, 45, l.offset[0]);
            write_float(out, 46, l.offset[1]);
            write_len(out, 79, l.dashes.len());
            for dash in &l.dashes {
                write_float(out, 49, *dash);
            }
        }
    }

    /// `Hatch.export_seeds`.
    pub fn write_seeds(&self, out: &mut String) {
        write_len(out, SEED_POINT_COUNT, self.seeds.len());
        for seed in &self.seeds {
            write_point(out, 10, *seed);
        }
    }

    /// `MPolygon.export_gradient`: a missing gradient is exported as an empty one.
    pub fn write_mpolygon_gradient(&mut self, version: &str, out: &mut String) {
        if version < "AC1018" {
            return;
        }
        let empty = Gradient { kind: 0, number_of_colors: 0, name: String::new(), ..Gradient::default() };
        self.gradient.get_or_insert(empty);
        self.write_gradient(version, out);
    }

    /// `Gradient.export_dxf`, written for versions after R2000.
    pub fn write_gradient(&self, version: &str, out: &mut String) {
        let Some(g) = &self.gradient else { return };
        if version <= DXF2000 {
            return;
        }
        write_int(out, GRADIENT_START, g.kind);
        write_int(out, 451, 0);
        write_float(out, 460, g.rotation.to_radians());
        write_float(out, 461, g.centered);
        write_int(out, 452, g.one_color);
        write_float(out, 462, g.tint);
        write_int(out, 453, g.number_of_colors);
        if g.number_of_colors > 0 {
            write_int(out, 463, 0);
            if let Some(aci) = g.aci1 {
                write_int(out, 63, aci);
            }
            write_int(out, 421, rgb2int(g.color1));
        }
        if g.number_of_colors > 1 {
            write_int(out, 463, 1);
            if let Some(aci) = g.aci2 {
                write_int(out, 63, aci);
            }
            write_int(out, 421, rgb2int(g.color2));
        }
        line(out, 470, &g.name);
    }
}

// -- editing (`BoundaryPaths.add_*`, `EdgePath.add_*`, `DXFPolygon.set_*`) -----------

const DEFAULT_FLAGS: i64 = 1;
const DEFAULT_SPLINE_DEGREE: i64 = 3;

pub struct SplineArgs {
    pub fit_points: Option<Vec<[f64; 2]>>,
    pub control_points: Option<Vec<[f64; 2]>>,
    pub knots: Option<Vec<f64>>,
    pub weights: Option<Vec<f64>>,
    pub degree: i64,
    pub periodic: i64,
    pub start_tangent: Option<[f64; 2]>,
    pub end_tangent: Option<[f64; 2]>,
}

impl Default for SplineArgs {
    fn default() -> Self {
        Self {
            fit_points: None,
            control_points: None,
            knots: None,
            weights: None,
            degree: DEFAULT_SPLINE_DEGREE,
            periodic: 0,
            start_tangent: None,
            end_tangent: None,
        }
    }
}

impl Hatch {
    /// `BoundaryPaths.add_polyline_path`: a vertex is `(x, y)` or `(x, y, bulge)`.
    pub fn add_polyline_path(&mut self, vertices: &[Vec<f64>], is_closed: bool, flags: Option<i64>) -> Res<()> {
        let mut out = Vec::new();
        for v in vertices {
            match v.len() {
                2 => out.push([v[0], v[1], 0.0]),
                3 => out.push([v[0], v[1], v[2]]),
                _ => return Err(PyErr::DxfValueError),
            }
        }
        let flags = flags.unwrap_or(DEFAULT_FLAGS) | BOUNDARY_PATH_POLYLINE;
        self.paths.push(Path::Polyline { flags, is_closed: i64::from(is_closed), vertices: out, source: Vec::new() });
        Ok(())
    }

    /// `BoundaryPaths.add_edge_path`.
    pub fn add_edge_path(&mut self, flags: Option<i64>) {
        self.paths.push(Path::Edges { flags: flags.unwrap_or(DEFAULT_FLAGS), edges: Vec::new(), source: Vec::new() });
    }

    fn edges_mut(&mut self, path: usize) -> Res<&mut Vec<Edge>> {
        match self.paths.get_mut(path).ok_or(PyErr::IndexError)? {
            Path::Edges { edges, .. } => Ok(edges),
            Path::Polyline { .. } => Err(PyErr::AttributeError),
        }
    }

    pub fn add_line(&mut self, path: usize, start: [f64; 2], end: [f64; 2]) -> Res<()> {
        self.edges_mut(path)?.push(Edge::Line { start, end });
        Ok(())
    }

    pub fn add_arc(&mut self, path: usize, center: [f64; 2], radius: f64, start_angle: f64, end_angle: f64, ccw: bool) -> Res<()> {
        self.edges_mut(path)?.push(Edge::Arc { center, radius, start_angle, end_angle, ccw });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_ellipse(&mut self, path: usize, center: [f64; 2], major_axis: [f64; 2], ratio: f64, start_angle: f64, end_angle: f64, ccw: bool) -> Res<()> {
        let edges = self.edges_mut(path)?;
        if ratio > 1.0 {
            return Err(PyErr::DxfValueError);
        }
        edges.push(Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw });
        Ok(())
    }

    /// `EdgePath.add_spline`.
    pub fn add_spline(&mut self, path: usize, args: SplineArgs) -> Res<()> {
        let edges = self.edges_mut(path)?;
        let control_points = args.control_points.unwrap_or_default();
        let knots = match args.knots {
            Some(k) => k,
            None if control_points.is_empty() => Vec::new(),
            None => dxf_math::bspline::open_uniform_knot_vector(control_points.len() as i64, args.degree + 1, false)
                .map_err(crate::replace::geo_err)?,
        };
        let weights = args.weights.unwrap_or_default();
        edges.push(Edge::Spline(Spline {
            degree: args.degree,
            rational: i64::from(!weights.is_empty()),
            periodic: args.periodic,
            knots,
            control_points,
            fit_points: args.fit_points.unwrap_or_default(),
            weights,
            start_tangent: args.start_tangent,
            end_tangent: args.end_tangent,
        }));
        Ok(())
    }

    /// `EdgePath.add_spline_control_frame` (degree 3, method "distance").
    pub fn add_spline_control_frame(&mut self, path: usize, fit_points: &[[f64; 2]]) -> Res<()> {
        self.edges_mut(path)?;
        let fit: Vec<dxf_math::vec3::Vec3> = fit_points.iter().map(|p| dxf_math::vec3::Vec3::from_xyz(p[0], p[1], 0.0)).collect();
        let bspline = dxf_math::bspline::global_bspline_interpolation(&fit, DEFAULT_SPLINE_DEGREE, None, "distance").map_err(crate::replace::geo_err)?;
        self.add_spline(
            path,
            SplineArgs {
                fit_points: Some(fit_points.to_vec()),
                control_points: Some(bspline.control_points().iter().map(|p| [p.x, p.y]).collect()),
                knots: Some(bspline.knot_list()),
                ..SplineArgs::default()
            },
        )
    }

    /// The spline edge `edge` (negative indices count from the end) of path `path`.
    pub fn spline_mut(&mut self, path: usize, edge: i64) -> Res<&mut Spline> {
        let edges = self.edges_mut(path)?;
        let len = edges.len() as i64;
        let index = if edge < 0 { edge + len } else { edge };
        if index < 0 || index >= len {
            return Err(PyErr::IndexError);
        }
        match &mut edges[index as usize] {
            Edge::Spline(s) => Ok(s),
            _ => Err(PyErr::AttributeError),
        }
    }

    /// `edge.export_dxf(tagwriter)` for edge `edge` of edge path `path`.
    pub fn export_edge(&mut self, path: usize, edge: i64, version: &str, out: &mut String) -> Res<()> {
        let edges = self.edges_mut(path)?;
        let len = edges.len() as i64;
        let index = if edge < 0 { edge + len } else { edge };
        if index < 0 || index >= len {
            return Err(PyErr::IndexError);
        }
        write_edge(&mut edges[index as usize], version, out)
    }

    /// `Pattern.scale`.
    pub fn scale_pattern(&mut self, factor: f64, angle: f64) -> Res<()> {
        let lines = self.pattern.as_ref().ok_or(PyErr::AttributeError)?;
        self.pattern = Some(scale_lines(lines, factor, angle));
        Ok(())
    }

    /// `DXFPolygon.set_pattern_definition`.
    pub fn set_pattern_definition(&mut self, lines: Vec<PatternLine>, factor: f64, angle: f64) {
        let lines = if factor != 1.0 || angle != 0.0 { scale_lines(&lines, factor, angle) } else { lines };
        self.pattern = Some(lines);
    }

    /// `Hatch.set_seed_points` (without the `n_seed_points` attribute).
    pub fn set_seeds(&mut self, points: Vec<[f64; 2]>) -> Res<()> {
        if points.is_empty() {
            return Err(PyErr::DxfValueError);
        }
        self.seeds = points;
        Ok(())
    }
}

fn scale_lines(lines: &[PatternLine], factor: f64, angle: f64) -> Vec<PatternLine> {
    let input: Vec<dxf_tools::pattern::PatLine> = lines
        .iter()
        .map(|l| dxf_tools::pattern::PatLine {
            angle: l.angle,
            base: (l.base_point[0], l.base_point[1]),
            offset: (l.offset[0], l.offset[1]),
            dashes: l.dashes.clone(),
        })
        .collect();
    dxf_tools::pattern::scale_pattern(&input, factor, angle)
        .into_iter()
        .map(|l| PatternLine { angle: l.angle, base_point: [l.base.0, l.base.1], offset: [l.offset.0, l.offset.1], dashes: l.dashes })
        .collect()
}

pub fn pattern_lines_from(lines: &[dxf_tools::pattern::PatLine]) -> Vec<PatternLine> {
    lines
        .iter()
        .map(|l| PatternLine { angle: l.angle, base_point: [l.base.0, l.base.1], offset: [l.offset.0, l.offset.1], dashes: l.dashes.clone() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn last_spline(hatch: &Hatch) -> &Spline {
        let Path::Edges { edges, .. } = &hatch.paths[0] else {
            panic!("expected edge path");
        };
        let Some(Edge::Spline(spline)) = edges.last() else {
            panic!("expected spline edge");
        };
        spline
    }

    fn edge_path() -> Hatch {
        let mut hatch = Hatch::default();
        hatch.add_edge_path(None);
        hatch
    }

    #[test]
    fn fit_only_spline_omitted_knots_leaves_knots_empty() {
        let fit = vec![[0.0, 0.0], [0.35, 0.75], [0.7, 0.6], [0.9, -0.05]];
        let mut hatch = edge_path();
        hatch
            .add_spline(
                0,
                SplineArgs {
                    fit_points: Some(fit.clone()),
                    ..SplineArgs::default()
                },
            )
            .unwrap();
        let spline = last_spline(&hatch);
        assert_eq!(spline.knots, Vec::<f64>::new());
        assert_eq!(spline.control_points, Vec::<[f64; 2]>::new());
        assert_eq!(spline.fit_points, fit);
        assert_eq!(spline.degree, DEFAULT_SPLINE_DEGREE);
        assert_eq!(spline.rational, 0);
    }

    #[test]
    fn control_point_default_knots_still_generated() {
        let cp = vec![[0.0, 0.0], [0.3, 0.7], [0.65, 0.55], [0.9, -0.05]];
        let mut hatch = edge_path();
        hatch
            .add_spline(
                0,
                SplineArgs {
                    control_points: Some(cp.clone()),
                    degree: 3,
                    ..SplineArgs::default()
                },
            )
            .unwrap();
        let spline = last_spline(&hatch);
        assert_eq!(spline.control_points, cp);
        assert_eq!(spline.knots, vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn explicit_knots_are_preserved() {
        let cp = vec![[0.0, 0.0], [0.2, 0.6], [0.45, 0.6], [0.7, 0.45], [0.9, -0.05]];
        let knots = vec![0.0, 0.0, 0.0, 0.25, 0.6, 1.0, 1.0, 1.0];
        let mut hatch = edge_path();
        hatch
            .add_spline(
                0,
                SplineArgs {
                    control_points: Some(cp.clone()),
                    knots: Some(knots.clone()),
                    degree: 2,
                    ..SplineArgs::default()
                },
            )
            .unwrap();
        let spline = last_spline(&hatch);
        assert_eq!(spline.control_points, cp);
        assert_eq!(spline.knots, knots);
    }

    #[test]
    fn control_point_knot_validation_is_preserved() {
        let cp = vec![[0.0, 0.0], [0.3, 0.7], [0.65, 0.55], [0.9, -0.05]];
        let mut hatch = edge_path();
        let count_error = hatch
            .add_spline(
                0,
                SplineArgs {
                    control_points: Some(cp[..3].to_vec()),
                    degree: 3,
                    ..SplineArgs::default()
                },
            )
            .unwrap_err();
        assert_eq!(count_error, PyErr::ValueError);
        let order_error = hatch
            .add_spline(
                0,
                SplineArgs {
                    control_points: Some(cp),
                    degree: 0,
                    ..SplineArgs::default()
                },
            )
            .unwrap_err();
        assert_eq!(order_error, PyErr::ValueError);
    }
}
