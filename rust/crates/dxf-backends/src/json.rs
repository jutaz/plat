//! Port of `ezdxf.addons.drawing.json` (CustomJSONBackend, GeoJSONBackend).
//!
//! Output is kept as an insertion-ordered tree (`Jv`) so `get_string` can
//! mirror `json.dumps(..., indent=...)` exactly.
use dxf_math::construct::world_mercator_to_gps;
use dxf_path::nesting::{make_polygon_structure, winding_deconstruction, Node};
use dxf_path::Path;
use dxf_math::Vec3;
use dxf_shapes::npshapes::{
    single_paths, v2_isclose, Path2d, PathCmd, ShapeError, CMD_MOVE_TO, P2,
};

use crate::pynum::{py_repr, PyErr};

#[derive(Debug, Clone, PartialEq)]
pub enum Jv {
    Float(f64),
    Str(String),
    List(Vec<Jv>),
    Dict(Vec<(String, Jv)>),
}

fn s(v: &str) -> Jv {
    Jv::Str(v.to_string())
}

fn pt(p: P2) -> Jv {
    Jv::List(vec![Jv::Float(p.0), Jv::Float(p.1)])
}

fn dict(items: Vec<(&str, Jv)>) -> Jv {
    Jv::Dict(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn escape(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e && (c as u32) != 0x7f => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{:04x}", unit));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn newline(out: &mut String, indent: &str, level: usize) {
    out.push('\n');
    for _ in 0..level {
        out.push_str(indent);
    }
}

fn dump(v: &Jv, indent: &str, level: usize, out: &mut String) {
    match v {
        Jv::Float(f) => out.push_str(&py_repr(*f)),
        Jv::Str(t) => escape(t, out),
        Jv::List(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, indent, level + 1);
                dump(item, indent, level + 1, out);
            }
            newline(out, indent, level);
            out.push(']');
        }
        Jv::Dict(items) => {
            if items.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (k, item)) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, indent, level + 1);
                escape(k, out);
                out.push_str(": ");
                dump(item, indent, level + 1, out);
            }
            newline(out, indent, level);
            out.push('}');
        }
    }
}

/// `json.dumps(v, indent=indent)`; `indent` is the already expanded unit
/// (`" " * n` for an int, the string itself otherwise).
pub fn dumps(v: &Jv, indent: &str) -> String {
    let mut out = String::new();
    dump(v, indent, 0, &mut out);
    out
}

pub fn to_value(v: &Jv) -> serde_json::Value {
    match v {
        Jv::Float(f) => serde_json::json!(f),
        Jv::Str(t) => serde_json::Value::String(t.clone()),
        Jv::List(l) => serde_json::Value::Array(l.iter().map(to_value).collect()),
        Jv::Dict(d) => {
            serde_json::Value::Object(d.iter().map(|(k, v)| (k.clone(), to_value(v))).collect())
        }
    }
}

fn shape(e: ShapeError) -> PyErr {
    e.name()
}

/// Python `round(x, 2)` (correctly rounded decimal repr of the binary value).
pub fn round2(x: f64) -> f64 {
    crate::pynum::py_round_n(x, 2)
}

#[derive(Debug, Clone)]
pub struct Props {
    pub color: String,
    pub lineweight: f64,
    pub layer: String,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub min_lineweight: Option<f64>,
    pub lineweight_scaling: f64,
    pub max_flattening_distance: f64,
}

struct Base {
    entities: Vec<Jv>,
    max_sagitta: f64,
    min_lineweight: f64,
    lineweight_scaling: f64,
    fixed_lineweight: f64,
}

impl Base {
    fn new() -> Self {
        Base {
            entities: vec![],
            max_sagitta: 0.01,
            min_lineweight: 0.05,
            lineweight_scaling: 1.0,
            fixed_lineweight: 0.0,
        }
    }

    fn configure(&mut self, config: &Config) {
        if let Some(m) = config.min_lineweight {
            if m != 0.0 {
                let mm = m * 25.4 / 300.0;
                self.min_lineweight = if mm > 0.05 { mm } else { 0.05 };
            }
        }
        self.lineweight_scaling = config.lineweight_scaling;
        if self.lineweight_scaling == 0.0 {
            self.fixed_lineweight = self.min_lineweight;
        }
        self.max_sagitta = config.max_flattening_distance;
    }

    fn stroke_width(&self, p: &Props) -> f64 {
        if self.fixed_lineweight != 0.0 {
            return round2(self.fixed_lineweight);
        }
        let scaled = p.lineweight * self.lineweight_scaling;
        round2(if scaled > self.min_lineweight { scaled } else { self.min_lineweight })
    }
}

fn path_to_path2d(p: &Path) -> Result<Path2d, dxf_shapes::npshapes::ShapeError> {
    let cv: Vec<P2> = p.control_vertices().iter().map(|v| (v.x, v.y)).collect();
    let st = p.start();
    let codes: Vec<i8> = p.command_codes().iter().map(|c| *c as i8).collect();
    Path2d::from_path_parts(&cv, (st.x, st.y), &codes)
}

fn path2d_to_path(p: &Path2d) -> Path {
    let v: Vec<Vec3> = p.v.iter().map(|q| Vec3::from_xyz(q.0, q.1, 0.0)).collect();
    Path::from_vertices_and_commands(v, p.c.iter().map(|c| *c as u8).collect())
}

/// `orient_paths()` of `ezdxf.npshapes`.
pub fn orient_paths(paths: &[Path2d]) -> Result<Vec<Path2d>, PyErr> {
    let sub = single_paths(paths);
    if sub.len() < 2 {
        return Ok(paths.to_vec());
    }
    let boxed: Vec<Path> = sub.iter().map(path2d_to_path).collect();
    let polygons = make_polygon_structure(&boxed).map_err(|_| "ValueError")?;
    let (ccw, cw) = winding_deconstruction(&polygons);
    let mut outer: Vec<Path2d> = ccw.iter().map(|p| path_to_path2d(p).map_err(shape)).collect::<Result<_, _>>()?;
    let mut holes: Vec<Path2d> = cw.iter().map(|p| path_to_path2d(p).map_err(shape)).collect::<Result<_, _>>()?;
    for p in outer.iter_mut() {
        p.counter_clockwise().map_err(shape)?;
    }
    for p in holes.iter_mut() {
        p.clockwise().map_err(shape)?;
    }
    outer.extend(holes);
    Ok(outer)
}

pub fn make_json_path(path: &Path2d, close: bool) -> Vec<Jv> {
    if path.is_empty() {
        return vec![];
    }
    let start = path.v[0];
    let cmd = |name: &str, pts: &[P2]| {
        let mut items = vec![s(name)];
        for p in pts {
            items.push(Jv::Float(p.0));
            items.push(Jv::Float(p.1));
        }
        Jv::List(items)
    };
    let mut out = vec![cmd("M", &[start])];
    for c in path.commands() {
        out.push(match c {
            PathCmd::Move(e) => cmd("M", &[e]),
            PathCmd::Line(e) => cmd("L", &[e]),
            PathCmd::Curve3 { end, ctrl } => cmd("Q", &[ctrl, end]),
            PathCmd::Curve4 { end, ctrl1, ctrl2 } => cmd("C", &[ctrl1, ctrl2, end]),
        });
    }
    if close {
        out.push(s("Z"));
    }
    out
}

pub struct CustomJsonBackend {
    base: Base,
    pub orient_paths: bool,
}

impl CustomJsonBackend {
    /// `draw_image`, `set_background`, `finalize`, `enter_entity`, `exit_entity`: no-ops upstream.
    pub fn draw_image(&mut self) {}
    pub fn set_background(&mut self, _color: &str) {}
    pub fn finalize(&mut self) {}
    pub fn enter_entity(&mut self) {}
    pub fn exit_entity(&mut self) {}

    pub fn new(orient_paths: bool) -> Self {
        CustomJsonBackend { base: Base::new(), orient_paths }
    }

    pub fn configure(&mut self, config: &Config) {
        self.base.configure(config);
    }

    pub fn clear(&mut self) {
        self.base.entities.clear();
    }

    pub fn get_json_data(&self) -> Jv {
        Jv::List(self.base.entities.clone())
    }

    pub fn get_string(&self, indent: &str) -> String {
        dumps(&self.get_json_data(), indent)
    }

    fn add_entity(&mut self, kind: &str, geometry: Vec<Jv>, p: &Props) {
        if geometry.is_empty() {
            return;
        }
        let props = dict(vec![
            ("color", Jv::Str(p.color.clone())),
            ("stroke-width", Jv::Float(self.base.stroke_width(p))),
            ("layer", Jv::Str(p.layer.clone())),
        ]);
        self.base.entities.push(dict(vec![
            ("type", s(kind)),
            ("properties", props),
            ("geometry", Jv::List(geometry)),
        ]));
    }

    pub fn draw_point(&mut self, pos: P2, p: &Props) {
        self.add_entity("point", vec![Jv::Float(pos.0), Jv::Float(pos.1)], p);
    }

    pub fn draw_line(&mut self, a: P2, b: P2, p: &Props) {
        self.add_entity("lines", vec![line4(a, b)], p);
    }

    pub fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &Props) {
        if lines.is_empty() {
            return;
        }
        self.add_entity("lines", lines.iter().map(|(a, b)| line4(*a, *b)).collect(), p);
    }

    pub fn draw_path(&mut self, path: &Path2d, p: &Props) {
        self.add_entity("path", make_json_path(path, false), p);
    }

    pub fn draw_filled_paths(&mut self, paths: &[Path2d], p: &Props) -> Result<(), PyErr> {
        if paths.is_empty() {
            return Ok(());
        }
        let paths = if self.orient_paths { orient_paths(paths)? } else { single_paths(paths) };
        let json_paths: Vec<Jv> = paths
            .iter()
            .filter(|q| !q.is_empty())
            .map(|q| Jv::List(make_json_path(q, true)))
            .collect();
        if !json_paths.is_empty() {
            self.add_entity("filled-paths", json_paths, p);
        }
        Ok(())
    }

    pub fn draw_filled_polygon(&mut self, points: &[P2], p: &Props) {
        if points.len() < 3 {
            return;
        }
        let mut v = points.to_vec();
        if !v2_isclose(v[0], v[v.len() - 1]) {
            v.push(v[0]);
        }
        self.add_entity("filled-polygon", v.into_iter().map(pt).collect(), p);
    }
}

fn line4(a: P2, b: P2) -> Jv {
    Jv::List(vec![Jv::Float(a.0), Jv::Float(a.1), Jv::Float(b.0), Jv::Float(b.1)])
}

#[derive(Debug, Clone, Copy)]
pub enum Transform {
    None,
    WorldMercator(f64),
}

impl Transform {
    pub fn apply(self, p: P2) -> P2 {
        match self {
            Transform::None => p,
            Transform::WorldMercator(tol) => world_mercator_to_gps(p.0, p.1, tol).unwrap_or(p),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertiesMaker {
    Default,
    Empty,
}

/// `properties_maker()`.
pub fn properties_maker(color: &str, stroke_width: f64, layer: &str) -> Jv {
    dict(vec![
        ("color", s(color)),
        ("stroke-width", Jv::Float(round2(stroke_width))),
        ("layer", s(layer)),
    ])
}

pub type Ring = Vec<P2>;

/// `geojson_ring()`.
pub fn geojson_ring(path: &Path2d, is_hole: bool, max_sagitta: f64, tf: Transform) -> Result<Ring, PyErr> {
    if path.has_sub_paths() {
        return Err("TypeError");
    }
    let mut vertices: Ring =
        path.flattening(max_sagitta, 4).map_err(shape)?.into_iter().map(|v| tf.apply(v)).collect();
    if !path.is_closed() {
        vertices.push(tf.apply(path.start().map_err(shape)?));
    }
    let clockwise = path.has_clockwise_orientation().map_err(shape)?;
    if (is_hole && !clockwise) || (!is_hole && clockwise) {
        vertices.reverse();
    }
    Ok(vertices)
}

/// `geojson_polygons()`; mirrors the oracle quirk that only `polygon[1]`
/// (the first hole group) is read, nested sub polygons become hole rings.
pub fn geojson_polygons(path: &Path2d, max_sagitta: f64, tf: Transform) -> Result<Vec<Vec<Ring>>, PyErr> {
    let sub_paths = path.sub_paths();
    if sub_paths.is_empty() {
        return Ok(vec![]);
    }
    if sub_paths.len() == 1 {
        return Ok(vec![vec![geojson_ring(&sub_paths[0], false, max_sagitta, tf)?]]);
    }
    let boxed: Vec<Path> = sub_paths.iter().map(path2d_to_path).collect();
    let polygons = make_polygon_structure(&boxed).map_err(|_| "ValueError")?;
    let ring = |p: &Path, hole: bool| {
        let p2 = path_to_path2d(p).map_err(shape)?;
        geojson_ring(&p2, hole, max_sagitta, tf)
    };
    let mut out = vec![];
    for polygon in &polygons {
        let items = match polygon {
            Node::List(l) => l,
            Node::Path(_) => unreachable!("polygon structure entries are lists"),
        };
        let exterior = match &items[0] {
            Node::Path(p) => p,
            Node::List(_) => unreachable!("polygon starts with its exterior path"),
        };
        let mut gp = vec![ring(exterior, false)?];
        if items.len() > 1 {
            match &items[1] {
                Node::Path(h) => gp.push(ring(h, true)?),
                Node::List(holes) => {
                    for hole in holes {
                        match hole {
                            Node::Path(h) => gp.push(ring(h, true)?),
                            Node::List(sub) => match &sub[0] {
                                Node::Path(h) => gp.push(ring(h, true)?),
                                Node::List(_) => unreachable!(),
                            },
                        }
                    }
                }
            }
        }
        out.push(gp);
    }
    Ok(out)
}

pub fn ring_jv(r: &Ring) -> Jv {
    Jv::List(r.iter().map(|p| pt(*p)).collect())
}

fn geojson_object(name: &str, coordinates: Jv) -> Jv {
    dict(vec![("type", s(name)), ("coordinates", coordinates)])
}

pub struct GeoJsonBackend {
    base: Base,
    maker: PropertiesMaker,
    tf: Transform,
}

impl GeoJsonBackend {
    /// `draw_image`, `set_background`, `finalize`, `enter_entity`, `exit_entity`: no-ops upstream.
    pub fn draw_image(&mut self) {}
    pub fn set_background(&mut self, _color: &str) {}
    pub fn finalize(&mut self) {}
    pub fn enter_entity(&mut self) {}
    pub fn exit_entity(&mut self) {}

    pub fn new(maker: PropertiesMaker, tf: Transform) -> Self {
        GeoJsonBackend { base: Base::new(), maker, tf }
    }

    pub fn configure(&mut self, config: &Config) {
        self.base.configure(config);
    }

    pub fn clear(&mut self) {
        self.base.entities.clear();
    }

    pub fn get_json_data(&self) -> Jv {
        let e = &self.base.entities;
        if e.is_empty() {
            return Jv::Dict(vec![]);
        }
        let features = matches!(&e[0], Jv::Dict(d) if d[0].1 == s("Feature"));
        if features {
            dict(vec![("type", s("FeatureCollection")), ("features", Jv::List(e.clone()))])
        } else {
            dict(vec![("type", s("GeometryCollection")), ("geometries", Jv::List(e.clone()))])
        }
    }

    pub fn get_string(&self, indent: &str) -> String {
        dumps(&self.get_json_data(), indent)
    }

    fn add_entity(&mut self, entity: Jv, p: &Props) {
        let props = match self.maker {
            PropertiesMaker::Default => {
                properties_maker(&p.color, self.base.stroke_width(p), &p.layer)
            }
            PropertiesMaker::Empty => Jv::Dict(vec![]),
        };
        if props == Jv::Dict(vec![]) {
            self.base.entities.push(entity);
            return;
        }
        self.base.entities.push(dict(vec![
            ("type", s("Feature")),
            ("properties", props),
            ("geometry", entity),
        ]));
    }

    pub fn draw_point(&mut self, pos: P2, p: &Props) {
        let q = self.tf.apply(pos);
        self.add_entity(geojson_object("Point", pt(q)), p);
    }

    pub fn draw_line(&mut self, a: P2, b: P2, p: &Props) {
        let tf = self.tf;
        let coords = Jv::List(vec![pt(tf.apply(a)), pt(tf.apply(b))]);
        self.add_entity(geojson_object("LineString", coords), p);
    }

    pub fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &Props) {
        if lines.is_empty() {
            return;
        }
        let tf = self.tf;
        let coords = Jv::List(
            lines.iter().map(|(a, b)| Jv::List(vec![pt(tf.apply(*a)), pt(tf.apply(*b))])).collect(),
        );
        self.add_entity(geojson_object("MultiLineString", coords), p);
    }

    pub fn draw_path(&mut self, path: &Path2d, p: &Props) -> Result<(), PyErr> {
        if path.is_empty() {
            return Ok(());
        }
        let tf = self.tf;
        let pts = path.flattening(self.base.max_sagitta, 4).map_err(shape)?;
        let coords = Jv::List(pts.into_iter().map(|v| pt(tf.apply(v))).collect());
        self.add_entity(geojson_object("LineString", coords), p);
        Ok(())
    }

    pub fn draw_filled_paths(&mut self, paths: &[Path2d], p: &Props) -> Result<(), PyErr> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut polygons: Vec<Vec<Ring>> = vec![];
        for path in paths {
            if !path.is_empty() {
                polygons.extend(geojson_polygons(path, self.base.max_sagitta, self.tf)?);
            }
        }
        if !polygons.is_empty() {
            let coords = Jv::List(
                polygons.iter().map(|poly| Jv::List(poly.iter().map(ring_jv).collect())).collect(),
            );
            self.add_entity(geojson_object("MultiPolygon", coords), p);
        }
        Ok(())
    }

    pub fn draw_filled_polygon(&mut self, points: &[P2], p: &Props) {
        if points.len() < 3 {
            return;
        }
        let mut v = points.to_vec();
        if !v2_isclose(v[0], v[v.len() - 1]) {
            v.push(v[0]);
        }
        let tf = self.tf;
        let ring: Ring = v.into_iter().map(|q| tf.apply(q)).collect();
        self.add_entity(geojson_object("Polygon", Jv::List(vec![ring_jv(&ring)])), p);
    }
}

/// Builds a `Path2d` like `NumpyPath2d(Path(start) + ops)` (`Path.move_to`
/// semantics: a first move resets the start, consecutive moves collapse).
pub fn build_path(start: P2, ops: &[(char, Vec<P2>)]) -> Path2d {
    let mut v = vec![start];
    let mut c: Vec<i8> = vec![];
    for (kind, pts) in ops {
        match kind {
            'L' => {
                c.push(1);
                v.push(pts[0]);
            }
            'M' => {
                if c.is_empty() {
                    v[0] = pts[0];
                    continue;
                }
                if *c.last().unwrap() == CMD_MOVE_TO {
                    c.pop();
                    v.pop();
                }
                c.push(CMD_MOVE_TO);
                v.push(pts[0]);
            }
            'Q' => {
                c.push(2);
                v.extend_from_slice(&pts[..2]);
            }
            _ => {
                c.push(3);
                v.extend_from_slice(&pts[..3]);
            }
        }
    }
    Path2d { v, c }
}
