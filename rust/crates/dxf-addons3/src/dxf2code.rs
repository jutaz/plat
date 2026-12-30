//! `ezdxf.addons.dxf2code`: translates DXF entities, table entries and blocks
//! into the Python source code that recreates them. The text must match the
//! oracle bit for bit, so the Python formatting (`str`, `repr`, `json.dumps`)
//! is mirrored here.

use dxf_codec::pynum::py_float_repr;
use dxf_codec::text::CompiledItem;
use dxf_codec::TagValue;
use dxf_doc::entitydb::{EntityDb, Id, Res};
use dxf_doc::hatch::{Edge, Hatch, Path};
use dxf_doc::layout_core;
use dxf_doc::pyval::{PyErr, PyVal};
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub type Attribs = Vec<(String, Value)>;

const PURGE_DXF_ATTRIBUTES: [&str; 6] =
    ["handle", "owner", "paperspace", "material_handle", "visualstyle_handle", "plotstyle_handle"];
const PATH_TYPE_POLYLINE_COMMENT: &str = "polyline path";

// -- Python formatting -------------------------------------------------------------

fn flt(x: f64) -> String {
    py_float_repr(x)
}

fn number(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(u) = n.as_u64() {
        return u.to_string();
    }
    flt(n.as_f64().unwrap_or(f64::NAN))
}

/// `json.dumps(str)` with the default `ensure_ascii=True`.
pub fn json_dumps(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
    out
}

fn tuple_of(parts: Vec<String>) -> String {
    match parts.len() {
        1 => format!("({},)", parts[0]),
        _ => format!("({})", parts.join(", ")),
    }
}

fn tuple_str(items: &[Value]) -> String {
    tuple_of(items.iter().map(|v| py_repr(v, false)).collect())
}

/// `str(value)` of a namespace value; arrays are Vec3/tuples.
pub fn py_str(v: &Value) -> String {
    match v {
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Number(n) => number(n),
        Value::String(s) => s.clone(),
        Value::Array(items) => tuple_str(items),
        Value::Object(_) => v.to_string(),
    }
}

/// `repr(value)`; with `vec_names` 2/3 component arrays are `Vec2`/`Vec3`.
pub fn py_repr(v: &Value, vec_names: bool) -> String {
    match v {
        Value::String(s) => PyVal::Str(s.clone()).py_repr(),
        Value::Array(items) if vec_names && (items.len() == 2 || items.len() == 3) => {
            let parts: Vec<String> = items.iter().map(|x| py_repr(x, false)).collect();
            format!("Vec{}({})", items.len(), parts.join(", "))
        }
        other => py_str(other),
    }
}

fn vec2(p: [f64; 2]) -> String {
    format!("({}, {})", flt(p[0]), flt(p[1]))
}

fn vec3(p: [f64; 3]) -> String {
    format!("({}, {}, {})", flt(p[0]), flt(p[1]), flt(p[2]))
}

fn float_list(values: &[f64]) -> String {
    format!("[{}]", values.iter().map(|x| flt(*x)).collect::<Vec<_>>().join(", "))
}

fn purge_handles(attribs: &Attribs) -> Attribs {
    attribs.iter().filter(|(k, _)| !PURGE_DXF_ATTRIBUTES.contains(&k.as_str())).cloned().collect()
}

fn pop(attribs: &mut Attribs, key: &str) -> Res<Value> {
    let at = attribs.iter().position(|(k, _)| k == key).ok_or(PyErr::KeyError)?;
    Ok(attribs.remove(at).1)
}

fn upsert(attribs: &mut Attribs, key: &str, value: Value) {
    match attribs.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => attribs.push((key.to_string(), value)),
    }
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => json_dumps(s),
        other => py_str(other),
    }
}

// -- formatting helpers of the module -----------------------------------------------

pub fn fmt_mapping(mapping: &Attribs, indent: usize) -> Vec<String> {
    let pad = " ".repeat(indent);
    mapping.iter().map(|(k, v)| format!("{pad}'{k}': {},", value_text(v))).collect()
}

/// `_fmt_list` for pre-formatted element strings.
pub fn fmt_list(items: &[String], indent: usize) -> Vec<String> {
    let pad = " ".repeat(indent);
    items.iter().map(|v| format!("{pad}{v},")).collect()
}

pub fn fmt_api_call(func_call: &str, args: &[&str], dxfattribs: &Attribs) -> Vec<String> {
    let mut attributes = dxfattribs.clone();
    let mut out = vec![func_call.to_string()];
    for arg in args {
        let Some(at) = attributes.iter().position(|(k, _)| k == arg) else { continue };
        let value = attributes.remove(at).1;
        out.push(format!("    {arg}={},", value_text(&value)));
    }
    out.push("    dxfattribs={".to_string());
    out.extend(fmt_mapping(&attributes, 8));
    out.push("    },".to_string());
    out.push(")".to_string());
    out
}

pub fn fmt_dxf_tags(tags: &[(i64, Value)], indent: usize) -> Vec<String> {
    let pad = " ".repeat(indent);
    tags.iter().map(|(code, v)| format!("{pad}dxftag({code}, {}),", value_text(v))).collect()
}

// -- code container -----------------------------------------------------------------

#[derive(Debug, Default, Clone)]
pub struct Code {
    pub lines: Vec<String>,
    pub imports: BTreeSet<String>,
    pub layers: BTreeSet<String>,
    pub styles: BTreeSet<String>,
    pub linetypes: BTreeSet<String>,
    pub dimstyles: BTreeSet<String>,
    pub blocks: BTreeSet<String>,
}

impl Code {
    pub fn code_str(&self) -> String {
        self.lines.join("\n")
    }
}

struct Generator<'a> {
    db: &'a EntityDb,
    doc: String,
    layout: String,
    code: Code,
}

fn table_name(dxftype: &str) -> Option<&'static str> {
    Some(match dxftype {
        "LAYER" => "layers",
        "LTYPE" => "linetypes",
        "APPID" => "appids",
        "DIMSTYLE" => "dimstyles",
        "STYLE" => "styles",
        _ => return None,
    })
}

impl<'a> Generator<'a> {
    fn new(db: &'a EntityDb, layout: &str, doc: &str) -> Self {
        Self { db, doc: doc.to_string(), layout: layout.to_string(), code: Code::default() }
    }

    fn attribs(&self, id: Id) -> Attribs {
        self.db.records[id].entity.ns.ordered_items()
    }

    fn line(&mut self, text: impl Into<String>) {
        self.code.lines.push(text.into());
    }

    fn lines(&mut self, texts: Vec<String>) {
        self.code.lines.extend(texts);
    }

    fn translate_entities(&mut self, ids: &[Id], ignore: &[String]) -> Res<()> {
        for &id in ids {
            if !ignore.contains(&self.db.records[id].entity.dxftype) {
                self.translate_entity(id)?;
            }
        }
        Ok(())
    }

    fn add_used_resources(&mut self, attribs: &Attribs) {
        for (key, value) in attribs {
            let name = match value {
                Value::String(s) => s.clone(),
                other => py_str(other),
            };
            match key.as_str() {
                "layer" => self.code.layers.insert(name),
                "linetype" => self.code.linetypes.insert(name),
                "style" => self.code.styles.insert(name),
                "dimstyle" => self.code.dimstyles.insert(name),
                _ => false,
            };
        }
    }

    fn generic_api_call(&mut self, dxftype: &str, attribs: &Attribs, prefix: &str) -> Vec<String> {
        let attribs = purge_handles(attribs);
        self.add_used_resources(&attribs);
        let mut out = vec![format!("{prefix}{}.new_entity(", self.layout), format!("    '{dxftype}',"), "    dxfattribs={".to_string()];
        out.extend(fmt_mapping(&attribs, 8));
        out.push("    },".to_string());
        out.push(")".to_string());
        out
    }

    fn api_call(&self, api_call: &str, args: &[&str], attribs: &Attribs) -> Vec<String> {
        let attribs = purge_handles(attribs);
        fmt_api_call(&format!("e = {}.{api_call}", self.layout), args, &attribs)
    }

    fn generic(&mut self, id: Id, dxftype: &str) {
        let attribs = self.attribs(id);
        let lines = self.generic_api_call(dxftype, &attribs, "e = ");
        self.lines(lines);
    }

    fn specialised(&mut self, id: Id, call: &str, args: &[&str]) {
        let attribs = self.attribs(id);
        let lines = self.api_call(call, args, &attribs);
        self.lines(lines);
    }

    fn add_list(&mut self, values: &[String], prolog: &str, epilog: &str) {
        self.line(prolog);
        self.lines(fmt_list(values, 4));
        self.line(epilog);
    }

    fn translate_entity(&mut self, id: Id) -> Res<()> {
        let dxftype = self.db.records[id].entity.dxftype.clone();
        match dxftype.to_lowercase().as_str() {
            "line" => self.specialised(id, "add_line(", &["start", "end"]),
            "point" => self.specialised(id, "add_point(", &["location"]),
            "circle" => self.specialised(id, "add_circle(", &["center", "radius"]),
            "arc" => self.specialised(id, "add_arc(", &["center", "radius", "start_angle", "end_angle"]),
            "text" => self.specialised(id, "add_text(", &["text"]),
            "solid" => self.generic(id, "SOLID"),
            "trace" => self.generic(id, "TRACE"),
            "3dface" => self.generic(id, "3DFACE"),
            "shape" => self.specialised(id, "add_shape(", &["name", "insert", "size"]),
            "attrib" => self.specialised(id, "add_attrib(", &["tag", "text", "insert"]),
            "attdef" => self.generic(id, "ATTDEF"),
            "ellipse" => self.specialised(id, "add_ellipse(", &["center", "major_axis", "ratio", "start_param", "end_param"]),
            "viewport" => {
                self.generic(id, "VIEWPORT");
                self.line(
                    "# Set valid handles or remove attributes ending with \"_handle\", otherwise the DXF file is invalid for AutoCAD",
                );
            }
            "insert" => self.insert(id),
            "mtext" => self.mtext(id),
            "lwpolyline" => self.lwpolyline(id),
            "spline" => self.spline(id),
            "polyline" => self.polyline(id)?,
            "leader" => self.leader(id),
            "dimension" => self.dimension(id),
            "image" => self.image(id),
            "wipeout" => self.wipeout(id),
            "mesh" => self.mesh(id),
            "hatch" => self.hatch(id),
            "layer" | "style" | "dimstyle" | "appid" => self.table_entry(id, &dxftype)?,
            "ltype" => self.ltype(id)?,
            _ => self.line(format!("# unsupported DXF entity \"{dxftype}\"")),
        }
        Ok(())
    }

    fn new_table_entry(&mut self, id: Id, dxftype: &str) -> Res<Vec<String>> {
        let table = format!("{}.{}", self.doc, table_name(dxftype).ok_or(PyErr::KeyError)?);
        let mut attribs = purge_handles(&self.attribs(id));
        let name = py_str(&pop(&mut attribs, "name")?);
        let mut out = vec![
            format!("if \"{name}\" not in {table}:"),
            format!("    t = {table}.new("),
            format!("        \"{name}\","),
            "        dxfattribs={".to_string(),
        ];
        out.extend(fmt_mapping(&attribs, 12));
        out.push("        },".to_string());
        out.push("    )".to_string());
        Ok(out)
    }

    fn table_entry(&mut self, id: Id, dxftype: &str) -> Res<()> {
        let lines = self.new_table_entry(id, dxftype)?;
        self.lines(lines);
        Ok(())
    }

    fn ltype(&mut self, id: Id) -> Res<()> {
        for statement in [
            "from ezdxf.lldxf.tags import Tags",
            "from ezdxf.lldxf.types import dxftag",
            "from ezdxf.entities.ltype import LinetypePattern",
        ] {
            self.code.imports.insert(statement.to_string());
        }
        let lines = self.new_table_entry(id, "LTYPE")?;
        self.lines(lines);
        let mut tags = Vec::new();
        for item in self.db.records[id].pattern.as_deref().unwrap_or(&[]) {
            let CompiledItem::Tag(tag) = item else { return Err(PyErr::Unsupported) };
            let value = match &tag.value {
                TagValue::Str(s) => json!(s),
                TagValue::Int(i) => json!(i),
                TagValue::Float(x) => json!(x),
            };
            tags.push((i64::from(tag.code), value));
        }
        self.line("    tags = Tags([");
        self.lines(fmt_dxf_tags(&tags, 8));
        self.line("    ])");
        self.line("    t.pattern_tags = LinetypePattern(tags)");
        Ok(())
    }

    fn insert(&mut self, id: Id) {
        let record = &self.db.records[id];
        let name = record.entity.ns.attr("name").map(|v| py_str(&v)).unwrap_or_default();
        let subs = record.extra.subs.clone();
        self.code.blocks.insert(name);
        self.specialised(id, "add_blockref(", &["name", "insert"]);
        for attrib in subs {
            // add_attrib() attaches the ATTRIB to the INSERT only,
            // new_entity() would also add it to the layout
            let mut attribs = purge_handles(&self.attribs(attrib));
            if !attribs.iter().any(|(k, _)| k == "tag") {
                attribs.push(("tag".to_string(), Value::String(String::new())));
            }
            if !attribs.iter().any(|(k, _)| k == "text") {
                attribs.push(("text".to_string(), Value::String(String::new())));
            }
            self.add_used_resources(&attribs);
            let lines = fmt_api_call("e.add_attrib(", &["tag", "text", "insert"], &attribs);
            self.lines(lines);
        }
    }

    fn mtext(&mut self, id: Id) {
        self.generic(id, "MTEXT");
        let text = self.db.records[id].extra.text.clone().unwrap_or_default();
        self.line(format!("e.text = {}", json_dumps(&text)));
    }

    fn lwpolyline(&mut self, id: Id) {
        self.generic(id, "LWPOLYLINE");
        let points: Vec<String> = self.db.records[id]
            .extra
            .lw
            .iter()
            .map(|p| format!("({}, {}, {}, {}, {})", flt(p[0]), flt(p[1]), flt(p[2]), flt(p[3]), flt(p[4])))
            .collect();
        self.add_list(&points, "e.set_points([", "])");
    }

    fn spline(&mut self, id: Id) {
        self.specialised(id, "add_spline(", &["degree"]);
        let Some(data) = self.db.records[id].extra.spline.clone() else { return };
        if !data.fit_points.is_empty() {
            let items: Vec<String> = data.fit_points.iter().map(|p| vec3(*p)).collect();
            self.add_list(&items, "e.fit_points = [", "]");
        }
        if !data.control_points.is_empty() {
            let items: Vec<String> = data.control_points.iter().map(|p| vec3(*p)).collect();
            self.add_list(&items, "e.control_points = [", "]");
        }
        if !data.knots.is_empty() {
            let items: Vec<String> = data.knots.iter().map(|x| flt(*x)).collect();
            self.add_list(&items, "e.knots = [", "]");
        }
        if !data.weights.is_empty() {
            let items: Vec<String> = data.weights.iter().map(|x| flt(*x)).collect();
            self.add_list(&items, "e.weights = [", "]");
        }
    }

    fn polyline(&mut self, id: Id) -> Res<()> {
        self.generic(id, "POLYLINE");
        for vertex in self.db.records[id].extra.subs.clone() {
            let mut attribs = purge_handles(&self.attribs(vertex));
            let location = pop(&mut attribs, "location")?;
            if let Some(at) = attribs.iter().position(|(k, _)| k == "layer") {
                attribs.remove(at);
            }
            let dict: Vec<String> = attribs.iter().map(|(k, v)| format!("'{k}': {}", py_repr(v, true))).collect();
            self.line(format!("e.append_vertex({}, dxfattribs={{{}}})", py_str(&location), dict.join(", ")));
        }
        Ok(())
    }

    fn leader(&mut self, id: Id) {
        self.line("# Dimension style attribute overriding is not supported!");
        self.generic(id, "LEADER");
        let vertices: Vec<String> = self.db.records[id]
            .extra
            .vertices
            .iter()
            .map(|v| {
                let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
                vec3([at(0), at(1), at(2)])
            })
            .collect();
        self.add_list(&vertices, "e.set_vertices([", "])");
    }

    fn dimension(&mut self, id: Id) {
        self.code.imports.insert("from ezdxf.entities import DimStyleOverride".to_string());
        self.line("# Dimension style attribute overriding is not supported!");
        self.generic(id, "DIMENSION");
        self.lines(
            [
                "# You have to create the required graphical representation for ",
                "# the DIMENSION entity as anonymous block, otherwise the DXF file",
                "# is invalid for AutoCAD (but not for BricsCAD):",
                "# DimStyleOverride(e).render()",
                "",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        );
    }

    fn boundary(&mut self, id: Id) {
        let boundary = self.db.records[id].extra.boundary.clone();
        if boundary.is_empty() {
            return;
        }
        let items: Vec<String> = boundary.iter().map(|p| vec2(*p)).collect();
        self.add_list(&items, "e.set_boundary_path([", "])");
    }

    fn image(&mut self, id: Id) {
        self.line("# Image requires IMAGEDEF and IMAGEDEFREACTOR objects in the OBJECTS section!");
        self.generic(id, "IMAGE");
        self.boundary(id);
        self.line("# Set valid image_def_handle and image_def_reactor_handle, otherwise the DXF file is invalid for AutoCAD");
    }

    fn wipeout(&mut self, id: Id) {
        self.generic(id, "WIPEOUT");
        self.boundary(id);
    }

    fn mesh(&mut self, id: Id) {
        self.specialised(id, "add_mesh(", &[]);
        let Some(data) = self.db.records[id].extra.mesh.clone() else { return };
        if !data.vertices.is_empty() {
            let items: Vec<String> = data.vertices.iter().map(|p| vec3(*p)).collect();
            self.add_list(&items, "e.vertices = [", "]");
        }
        if !data.edges.is_empty() {
            let items: Vec<String> = data.edges.chunks(2).map(|e| tuple_of(e.iter().map(|i| i.to_string()).collect())).collect();
            self.add_list(&items, "e.edges = [", "]");
        }
        if !data.faces.is_empty() {
            let items: Vec<String> = data.faces.iter().map(|f| tuple_of(f.iter().map(|i| i.to_string()).collect())).collect();
            self.add_list(&items, "e.faces = [", "]");
        }
        if !data.creases.is_empty() {
            let items: Vec<String> = data.creases.iter().map(|x| flt(f64::from(*x))).collect();
            self.add_list(&items, "e.creases = [", "]");
        }
    }

    fn hatch(&mut self, id: Id) {
        let mut attribs = self.attribs(id);
        upsert(&mut attribs, "associative", json!(0));
        // add_hatch() would overwrite "color", "solid_fill" and "pattern_name"
        let lines = self.generic_api_call("HATCH", &attribs, "e = ");
        self.lines(lines);
        if let Some(hatch) = self.db.records[id].extra.hatch.clone() {
            self.polygon(&hatch);
        }
    }

    fn polygon(&mut self, hatch: &Hatch) {
        if !hatch.seeds.is_empty() {
            let seeds: Vec<String> = hatch.seeds.iter().map(|p| vec2(*p)).collect();
            self.line(format!("e.set_seed_points([{}])", seeds.join(", ")));
        }
        if let Some(pattern) = &hatch.pattern {
            let items: Vec<String> = pattern
                .iter()
                .map(|l| format!("[{}, {}, {}, {}]", flt(l.angle), vec2(l.base_point), vec2(l.offset), float_list(&l.dashes)))
                .collect();
            self.add_list(&items, "e.set_pattern_definition([", "])");
            self.line("e.dxf.solid_fill = 0");
        }
        if let Some(g) = &hatch.gradient {
            let rgb = |c: [i64; 3]| format!("({}, {}, {})", c[0], c[1], c[2]);
            self.line("e.set_gradient(");
            self.line(format!("    color1={},", rgb(g.color1)));
            self.line(format!("    color2={},", rgb(g.color2)));
            self.line(format!("    rotation={},", flt(g.rotation)));
            self.line(format!("    centered={},", flt(g.centered)));
            self.line(format!("    one_color={},", g.one_color));
            self.line(format!("    name={},", json_dumps(&g.name)));
            self.line(")");
        }
        for (count, path) in hatch.paths.iter().enumerate() {
            let count = count + 1;
            match path {
                Path::Polyline { flags, is_closed, vertices, .. } => {
                    self.line(format!("# {count}. {PATH_TYPE_POLYLINE_COMMENT}"));
                    let items: Vec<String> = vertices.iter().map(|v| vec3(*v)).collect();
                    self.add_list(&items, "e.paths.add_polyline_path([", "    ],");
                    self.line(format!("    is_closed={is_closed},"));
                    self.line(format!("    flags={flags},"));
                    self.line(")");
                }
                Path::Edges { flags, edges, .. } => {
                    self.line(format!("# {count}. edge path: associative hatch not supported"));
                    self.line(format!("ep = e.paths.add_edge_path(flags={flags})"));
                    for edge in edges {
                        self.edge(edge);
                    }
                }
            }
        }
    }

    fn edge(&mut self, edge: &Edge) {
        let py_bool = |b: bool| if b { "True" } else { "False" };
        match edge {
            Edge::Line { start, end } => self.line(format!("ep.add_line({}, {})", vec2(*start), vec2(*end))),
            Edge::Arc { center, radius, start_angle, end_angle, ccw } => {
                self.line("ep.add_arc(");
                self.line(format!("    center={},", vec2(*center)));
                self.line(format!("    radius={},", flt(*radius)));
                self.line(format!("    start_angle={},", flt(*start_angle)));
                self.line(format!("    end_angle={},", flt(*end_angle)));
                self.line(format!("    ccw={},", py_bool(*ccw)));
                self.line(")");
            }
            Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw } => {
                self.line("ep.add_ellipse(");
                self.line(format!("    center={},", vec2(*center)));
                self.line(format!("    major_axis={},", vec2(*major_axis)));
                self.line(format!("    ratio={},", flt(*ratio)));
                self.line(format!("    start_angle={},", flt(*start_angle)));
                self.line(format!("    end_angle={},", flt(*end_angle)));
                self.line(format!("    ccw={},", py_bool(*ccw)));
                self.line(")");
            }
            Edge::Spline(s) => {
                let point_list = |points: &[[f64; 2]]| {
                    format!("[{}]", points.iter().map(|p| vec2(*p)).collect::<Vec<_>>().join(", "))
                };
                self.line("ep.add_spline(");
                if !s.fit_points.is_empty() {
                    self.line(format!("    fit_points={},", point_list(&s.fit_points)));
                }
                if !s.control_points.is_empty() {
                    self.line(format!("    control_points={},", point_list(&s.control_points)));
                }
                if !s.knots.is_empty() {
                    self.line(format!("    knot_values={},", float_list(&s.knots)));
                }
                if !s.weights.is_empty() {
                    self.line(format!("    weights={},", float_list(&s.weights)));
                }
                self.line(format!("    degree={},", s.degree));
                self.line(format!("    periodic={},", s.periodic));
                if let Some(t) = s.start_tangent {
                    self.line(format!("    start_tangent={},", vec2(t)));
                }
                if let Some(t) = s.end_tangent {
                    self.line(format!("    end_tangent={},", vec2(t)));
                }
                self.line(")");
            }
        }
    }
}

pub fn entities_to_code(db: &EntityDb, entities: &[Id], layout: &str, ignore: &[String]) -> Res<Code> {
    let mut gen = Generator::new(db, layout, "doc");
    gen.translate_entities(entities, ignore)?;
    Ok(gen.code)
}

/// `block_to_code` for the BLOCK_RECORD `record`.
pub fn block_to_code(db: &EntityDb, record: Id, drawing: &str, ignore: &[String]) -> Res<Code> {
    let block = db.records[record].extra.block.ok_or(PyErr::AssertionError)?;
    let mut attribs = purge_handles(&db.records[block].entity.ns.ordered_items());
    let name = py_str(&pop(&mut attribs, "name")?);
    let base_point = pop(&mut attribs, "base_point")?;
    let mut gen = Generator::new(db, "b", "doc");
    gen.line(format!("b = {drawing}.blocks.new(\"{name}\", base_point={}, dxfattribs={{", py_str(&base_point)));
    gen.lines(fmt_mapping(&attribs, 4));
    gen.line("    }");
    gen.line(")");
    gen.translate_entities(&layout_core::entities(db, record), ignore)?;
    Ok(gen.code)
}

pub fn table_entries_to_code(db: &EntityDb, entries: &[Id], drawing: &str) -> Res<Code> {
    let mut gen = Generator::new(db, "layout", drawing);
    gen.translate_entities(entries, &[])?;
    Ok(gen.code)
}
