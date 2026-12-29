//! Port of `ezdxf.proxygraphic.ProxyGraphic` on canonical entity dumps
//! `{"type", "attribs", ...}` (vectors `[x, y, z]`, errors are Python class
//! names). Entities are validated like `factory.new(dxfattribs=...)`.
//!
//! Not ported (oracle evidence in `tests/test_rust_backend/test_proxygraphic_parity.py`):
//! * `ProxyGraphicDebugger`: prints to stdout, no data result.
//! * `required_fonts` and `logger` output: write-only side effects.
//! * Generator laziness: entities yielded before an error are dropped, the
//!   whole call returns the error (the parity test collects into a list).
//! * `info()` on a zero-size chunk loops forever in Python, here it stops.

use crate::explode::transform_entity;
use dxf_math::constructions::{Arc, Circle, GeoError};
use dxf_math::ucs::Ucs;
use dxf_math::{Matrix44, Ocs, Vec3};
use dxf_tools::binstream::{bytes_to_hexstr, hex_strings_to_bytes, BitStream, ByteStream, StreamError};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

type Attribs = Map<String, Value>;
type R<T> = Result<T, String>;

const CHUNK_SIZE: usize = 127;
const HEADER_SIZE: usize = 8;
const BYLAYER: i64 = 256;
const LINEWEIGHT_DEFAULT: i64 = -3;
const LINEWEIGHT_BYLAYER: i64 = -1;
const MAX_VALID_LINEWEIGHT: i64 = 211;
const VALID_LINEWEIGHTS: [i64; 24] = [
    0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211,
];
const INVALID_NAME_CHARACTERS: &str = "<>/\\\":;?*=`";
const Z_AXIS: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
const X_AXIS: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
const MIN_RATIO: f64 = 1e-10;
const MAX_RATIO: f64 = 1.0;
const RATIO_TOL: f64 = 1e-9;
const DXF_VALUE: &str = "DXFValueError";
const ZERO_DIV: &str = "ZeroDivisionError";
const POLYLINE_3D: i64 = 8;
const POLYLINE_MESH: i64 = 16;
const POLYLINE_POLYFACE: i64 = 64;
const VERTEX_3D: i64 = 32;
const VERTEX_MESH: i64 = 64;
const VERTEX_POLYFACE: i64 = 192;
const VERTEX_FACE_RECORD: i64 = 128;

const TYPE_NAMES: [(u32, &str); 38] = [
    (1, "EXTENTS"),
    (2, "CIRCLE"),
    (3, "CIRCLE_3P"),
    (4, "CIRCULAR_ARC"),
    (5, "CIRCULAR_ARC_3P"),
    (6, "POLYLINE"),
    (7, "POLYGON"),
    (8, "MESH"),
    (9, "SHELL"),
    (10, "TEXT"),
    (11, "TEXT2"),
    (12, "XLINE"),
    (13, "RAY"),
    (14, "ATTRIBUTE_COLOR"),
    (15, "UNUSED_15"),
    (16, "ATTRIBUTE_LAYER"),
    (17, "UNUSED_17"),
    (18, "ATTRIBUTE_LINETYPE"),
    (19, "ATTRIBUTE_MARKER"),
    (20, "ATTRIBUTE_FILL"),
    (21, "UNUSED_21"),
    (22, "ATTRIBUTE_TRUE_COLOR"),
    (23, "ATTRIBUTE_LINEWEIGHT"),
    (24, "ATTRIBUTE_LTSCALE"),
    (25, "ATTRIBUTE_THICKNESS"),
    (26, "ATTRIBUTE_PLOT_STYLE_NAME"),
    (27, "PUSH_CLIP"),
    (28, "POP_CLIP"),
    (29, "PUSH_MATRIX"),
    (30, "PUSH_MATRIX2"),
    (31, "POP_MATRIX"),
    (32, "POLYLINE_WITH_NORMALS"),
    (33, "LWPOLYLINE"),
    (34, "ATTRIBUTE_MATERIAL"),
    (35, "ATTRIBUTE_MAPPER"),
    (36, "UNICODE_TEXT"),
    (37, "UNKNOWN_37"),
    (38, "UNICODE_TEXT2"),
];

/// Minimal Drawing model: what ProxyGraphic reads and writes.
#[derive(Debug, Clone, Default)]
pub struct Doc {
    pub dxfversion: String,
    pub encoding: String,
    pub layers: Vec<String>,
    pub linetypes: Vec<String>,
    /// (name, font, bigfont)
    pub styles: Vec<(String, String, String)>,
}

impl Doc {
    pub fn from_json(v: &Value) -> R<Doc> {
        let strs = |k: &str| -> Vec<String> {
            v[k].as_array()
                .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
                .unwrap_or_default()
        };
        let styles = v["styles"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|s| {
                        let f = |i: usize| s[i].as_str().unwrap_or("").to_string();
                        (f(0), f(1), f(2))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Doc {
            dxfversion: v["dxfversion"].as_str().unwrap_or("AC1015").to_string(),
            encoding: v["encoding"].as_str().unwrap_or("cp1252").to_string(),
            layers: strs("layers"),
            linetypes: strs("linetypes"),
            styles,
        })
    }

    pub fn styles_json(&self) -> Value {
        Value::Array(self.styles.iter().map(|(n, f, b)| json!([n, f, b])).collect())
    }

    fn has_style(&self, name: &str) -> bool {
        let key = name.to_lowercase();
        self.styles.iter().any(|s| s.0.to_lowercase() == key)
    }
}

fn se(e: StreamError) -> String {
    e.name().to_string()
}

fn ge(e: GeoError) -> String {
    e.name().to_string()
}

fn vj(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn getv(a: &Attribs, k: &str) -> Option<Vec3> {
    let arr = a.get(k)?.as_array()?;
    Some(Vec3::from_xyz(arr.first()?.as_f64()?, arr.get(1)?.as_f64()?, arr.get(2)?.as_f64()?))
}

fn py_isclose(a: f64, b: f64, rel: f64) -> bool {
    if a == b {
        return true;
    }
    (a - b).abs() <= (rel * a.abs().max(b.abs())).max(0.0)
}

fn valid_table_name(name: &str) -> bool {
    let n = if name.contains('\\') { name.replace("\\U+", "").replace("\\M+", "") } else { name.to_string() };
    !n.chars().any(|c| INVALID_NAME_CHARACTERS.contains(c))
}

fn valid_layer_name(name: &str) -> bool {
    if name.starts_with('*') && name.chars().count() > 1 {
        return valid_table_name(&name[1..]);
    }
    valid_table_name(name)
}

fn fix_lineweight(v: i64) -> i64 {
    if VALID_LINEWEIGHTS.contains(&v) || (-3..=-1).contains(&v) {
        return v;
    }
    if v < LINEWEIGHT_DEFAULT {
        return LINEWEIGHT_BYLAYER;
    }
    if v > MAX_VALID_LINEWEIGHT {
        return MAX_VALID_LINEWEIGHT;
    }
    *VALID_LINEWEIGHTS.iter().find(|x| **x > v).unwrap_or(&MAX_VALID_LINEWEIGHT)
}

fn clamp_axis_ratio(r: f64) -> f64 {
    let sign = if r < 0.0 { -1.0 } else { 1.0 };
    let a = r.abs();
    if a < MIN_RATIO {
        return MIN_RATIO * sign;
    }
    if a > MAX_RATIO {
        return MAX_RATIO * sign;
    }
    a * sign
}

/// Applies the DXFAttr validators/fixers of `factory.new(type, dxfattribs)`.
fn make(ty: &str, mut a: Attribs) -> R<Value> {
    let layer = a.get("layer").and_then(|v| v.as_str()).unwrap_or("0").to_string();
    if !valid_layer_name(&layer) {
        return Err(DXF_VALUE.into());
    }
    a.insert("layer".into(), json!(layer));
    if let Some(lt) = a.get("linetype").and_then(|v| v.as_str()) {
        if !valid_table_name(lt) {
            return Err(DXF_VALUE.into());
        }
    }
    if let Some(c) = a.get("color").and_then(|v| v.as_i64()) {
        if !(0..=257).contains(&c) {
            a.insert("color".into(), json!(BYLAYER));
        }
    }
    if let Some(lw) = a.get("lineweight").and_then(|v| v.as_i64()) {
        a.insert("lineweight".into(), json!(fix_lineweight(lw)));
    }
    if let Some(s) = a.get("ltscale").and_then(|v| v.as_f64()) {
        if !(s > 0.0) {
            a.insert("ltscale".into(), json!(1.0));
        }
    }
    if matches!(ty, "CIRCLE" | "ARC" | "ELLIPSE" | "TEXT" | "LWPOLYLINE") {
        if let Some(e) = getv(&a, "extrusion") {
            if e.is_null() {
                a.insert("extrusion".into(), vj(Z_AXIS));
            }
        }
    }
    match ty {
        "ELLIPSE" => {
            if getv(&a, "major_axis").map_or(false, |m| m.is_null()) {
                return Err(DXF_VALUE.into());
            }
            if let Some(r) = a.get("ratio").and_then(|v| v.as_f64()) {
                let valid = MIN_RATIO <= r.abs() && r.abs() < MAX_RATIO + RATIO_TOL;
                if !valid {
                    a.insert("ratio".into(), json!(clamp_axis_ratio(r)));
                }
            }
        }
        "TEXT" => {
            if let Some(t) = a.get("text").and_then(|v| v.as_str()) {
                let fixed = t.replace(['\n', '\r'], "").trim_end_matches('^').to_string();
                a.insert("text".into(), json!(fixed));
            }
            for (k, d) in [("height", 2.5), ("width", 1.0)] {
                if let Some(h) = a.get(k).and_then(|v| v.as_f64()) {
                    if !(h > 0.0) {
                        a.insert(k.into(), json!(d));
                    }
                }
            }
            if let Some(f) = a.get("text_generation_flag").and_then(|v| v.as_i64()) {
                if !matches!(f, 0 | 2 | 4 | 6) {
                    a.insert("text_generation_flag".into(), json!(0));
                }
            }
        }
        "XLINE" | "RAY" => {
            if getv(&a, "unit_vector").map_or(false, |u| u.is_null()) {
                a.insert("unit_vector".into(), vj(Z_AXIS));
            }
        }
        _ => {}
    }
    Ok(json!({"type": ty, "attribs": a}))
}

fn truthy(e: &Value) -> bool {
    if e["type"] == "POLYLINE" {
        return e["vertices"].as_array().map_or(false, |v| !v.is_empty());
    }
    true
}

fn rd(bs: &mut ByteStream) -> R<f64> {
    Ok(bs.read_struct("<d").map_err(se)?[0].as_f64())
}

fn rl(bs: &mut ByteStream) -> R<i64> {
    Ok(bs.read_struct("<L").map_err(se)?[0].as_i64())
}

fn rsl(bs: &mut ByteStream) -> R<i64> {
    Ok(bs.read_struct("<l").map_err(se)?[0].as_i64())
}

/// Python advances the stream index before decoding, so a decode failure still consumes the string.
fn pstr(data: &[u8], bs: &mut ByteStream, enc: &str, unicode: bool) -> Result<String, StreamError> {
    let start = bs.index;
    let r = if unicode { bs.read_padded_unicode_string() } else { bs.read_padded_string(enc) };
    if !matches!(r, Err(StreamError::Unicode)) {
        return r;
    }
    let buf_end = if unicode {
        let mut i = start;
        loop {
            if data[i] == 0 && data[i + 1] == 0 {
                break i + 2;
            }
            i += 2;
        }
    } else {
        start + data[start..].iter().position(|b| *b == 0).unwrap() + 1
    };
    bs.index = bs.align_index(buf_end);
    r
}

fn rv(bs: &mut ByteStream) -> R<Vec3> {
    let v = bs.read_struct("<3d").map_err(se)?;
    Ok(Vec3::from_xyz(v[0].as_f64(), v[1].as_f64(), v[2].as_f64()))
}

/// `struct.unpack(fmt, data)` demands the exact size.
fn exact<'a>(data: &'a [u8], size: usize) -> R<&'a [u8]> {
    if data.len() != size {
        return Err("error".into());
    }
    Ok(data)
}

fn unpack_l(data: &[u8]) -> R<i64> {
    let d = exact(data, 4)?;
    Ok(u32::from_le_bytes([d[0], d[1], d[2], d[3]]) as i64)
}

fn unpack_d(data: &[u8]) -> R<f64> {
    let d = exact(data, 8)?;
    Ok(f64::from_le_bytes(d.try_into().unwrap()))
}

fn ocs_of(normal: Vec3) -> R<Ocs> {
    if normal.magnitude() == 0.0 {
        return Err(ZERO_DIV.into());
    }
    Ok(Ocs::new(normal))
}

fn ocs_from_wcs_center(normal: Vec3, center: Vec3) -> R<Vec3> {
    Ok(ocs_of(normal)?.from_wcs(center))
}

fn is_2d_polyline(vertices: &[Vec3]) -> bool {
    match vertices.first() {
        None => true,
        Some(f) => vertices.iter().all(|v| py_isclose(f.z, v.z, 1e-9)),
    }
}

fn key6(v: &Vec3) -> [String; 3] {
    let f = |x: f64| {
        let s = format!("{:.6}", x);
        if s == "-0.000000" { "0.000000".to_string() } else { s }
    };
    [f(v.x), f(v.y), f(v.z)]
}

/// Face colors of `read_mesh_traits`, all other traits are read and dropped.
fn read_mesh_traits(bs: &mut ByteStream, edge_count: i128, face_count: i128) -> Result<Option<Vec<i64>>, StreamError> {
    let long = |bs: &mut ByteStream| -> Result<i64, StreamError> { Ok(bs.read_struct("<L")?[0].as_i64()) };
    let edge_flags = long(bs)?;
    if edge_flags & 0xFFFF != 0 {
        for bit in [0x1, 0x2, 0x4, 0x20, 0x40] {
            if edge_flags & bit != 0 {
                for _ in 0..edge_count.max(0) {
                    long(bs)?;
                }
            }
        }
    }
    let face_flags = long(bs)?;
    let mut colors = None;
    if face_flags & 0xFFFF != 0 {
        for bit in [0x1, 0x2, 0x20, 0x80, 0x40] {
            if face_flags & bit == 0 {
                continue;
            }
            if bit == 0x80 {
                for _ in 0..face_count.max(0) {
                    bs.read_struct("<3d")?;
                }
                continue;
            }
            let mut list = Vec::new();
            for _ in 0..face_count.max(0) {
                list.push(long(bs)?);
            }
            if bit == 0x1 {
                colors = Some(list);
            }
        }
    }
    Ok(colors.filter(|c| !c.is_empty()))
}

struct Pg<'a> {
    doc: Option<&'a mut Doc>,
    dxfversion: String,
    encoding: String,
    color: i64,
    layer: String,
    linetype: String,
    fill: bool,
    true_color: Option<i64>,
    lineweight: i64,
    ltscale: f64,
    layers: Vec<String>,
    linetypes: Vec<String>,
    textstyles: HashMap<String, String>,
    matrices: Vec<Matrix44>,
}

impl<'a> Pg<'a> {
    fn new(dxfversion: &str, doc: Option<&'a mut Doc>) -> Pg<'a> {
        let mut pg = Pg {
            dxfversion: dxfversion.to_string(),
            encoding: String::new(),
            color: BYLAYER,
            layer: "0".into(),
            linetype: "BYLAYER".into(),
            fill: false,
            true_color: None,
            lineweight: LINEWEIGHT_DEFAULT,
            ltscale: 1.0,
            layers: vec![],
            linetypes: vec![],
            textstyles: HashMap::new(),
            matrices: vec![],
            doc: None,
        };
        if let Some(d) = doc {
            pg.dxfversion = d.dxfversion.clone();
            pg.layers = d.layers.clone();
            pg.linetypes = d.linetypes.clone();
            for (name, font, _) in &d.styles {
                pg.textstyles.insert(font.clone(), name.clone());
            }
            pg.encoding = d.encoding.clone();
            pg.doc = Some(d);
        } else {
            pg.encoding = if pg.dxfversion.as_str() < "AC1021" { "cp1252".into() } else { "utf-8".into() };
        }
        pg
    }

    fn has_doc(&self) -> bool {
        self.doc.is_some()
    }

    fn build_attribs(&self) -> Attribs {
        let mut a = Attribs::new();
        if self.layer != "0" {
            a.insert("layer".into(), json!(self.layer));
        }
        if self.color != BYLAYER {
            a.insert("color".into(), json!(self.color));
        }
        if self.linetype != "BYLAYER" {
            a.insert("linetype".into(), json!(self.linetype));
        }
        if self.lineweight != LINEWEIGHT_DEFAULT {
            a.insert("lineweight".into(), json!(self.lineweight));
        }
        if self.ltscale != 1.0 {
            a.insert("ltscale".into(), json!(self.ltscale));
        }
        if let Some(tc) = self.true_color {
            a.insert("true_color".into(), json!(tc));
        }
        a
    }

    fn transform(&self, mut e: Value) -> R<Value> {
        if let Some(m) = self.matrices.last() {
            transform_entity(&mut e, m)?;
        }
        Ok(e)
    }

    // ---- attributes -------------------------------------------------

    fn push_matrix(&mut self, data: &[u8]) -> R<()> {
        let d = exact(data, 128)?;
        let v: Vec<f64> = d.chunks(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
        let mut t = [0.0; 16];
        for i in 0..4 {
            for j in 0..4 {
                t[i * 4 + j] = v[j * 4 + i];
            }
        }
        self.matrices.push(Matrix44::from_slice(&t).map_err(|e| e.to_string())?);
        Ok(())
    }

    fn attribute_color(&mut self, data: &[u8]) -> R<()> {
        self.color = BYLAYER;
        self.true_color = None;
        self.color = unpack_l(data)?;
        if self.color < 0 || self.color > 256 {
            self.color = BYLAYER;
        }
        Ok(())
    }

    fn attribute_layer(&mut self, data: &[u8]) -> R<()> {
        if self.has_doc() {
            let index = unpack_l(data)? as usize;
            if index < self.layers.len() {
                self.layer = self.layers[index].clone();
            }
        }
        Ok(())
    }

    fn attribute_linetype(&mut self, data: &[u8]) -> R<()> {
        if self.has_doc() {
            let index = unpack_l(data)? as usize;
            self.linetype = match self.linetypes.get(index + 2) {
                Some(l) => l.clone(),
                None if index == 32766 => "BYBLOCK".into(),
                None => "BYLAYER".into(),
            };
        }
        Ok(())
    }

    fn attribute_true_color(&mut self, data: &[u8]) -> R<()> {
        self.color = BYLAYER;
        self.true_color = None;
        let v = unpack_l(data)?;
        match (v >> 24) & 0xFF {
            0xC0 => self.color = BYLAYER,
            0xC1 => self.color = 0,
            0xC3 => self.color = v & 0xFF,
            0xC2 => self.true_color = Some(v & 0xFFFFFF),
            0xC8 => self.color = 0,
            _ => return Err("ValueError".into()),
        }
        Ok(())
    }

    fn attribute_lineweight(&mut self, data: &[u8]) -> R<()> {
        let lw = unpack_l(data)?;
        self.lineweight = if lw > MAX_VALID_LINEWEIGHT { (lw - 0x1_0000_0000).max(LINEWEIGHT_DEFAULT) } else { lw };
        Ok(())
    }

    // ---- entities ---------------------------------------------------

    fn circle(&mut self, data: &[u8]) -> R<Option<Value>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let mut a = self.build_attribs();
        let mut center = rv(&mut bs)?;
        a.insert("radius".into(), json!(rd(&mut bs)?));
        let normal = rv(&mut bs)?;
        a.insert("extrusion".into(), vj(normal));
        if !normal.isclose(Z_AXIS, 1e-9, 1e-12) {
            center = ocs_from_wcs_center(normal, center)?;
        }
        a.insert("center".into(), vj(center));
        Ok(Some(make("CIRCLE", a)?))
    }

    fn circle_3p(&mut self, data: &[u8]) -> R<Option<Value>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let mut a = self.build_attribs();
        let p1 = rv(&mut bs)?;
        let p2 = rv(&mut bs)?;
        let p3 = rv(&mut bs)?;
        let c = Circle::from_3p((p1.x, p1.y), (p2.x, p2.y), (p3.x, p3.y)).map_err(ge)?;
        a.insert("center".into(), vj(Vec3::from_xyz(c.center.0, c.center.1, 0.0)));
        a.insert("radius".into(), json!(c.radius));
        Ok(Some(make("CIRCLE", a)?))
    }

    fn circular_arc(&mut self, data: &[u8]) -> R<Option<Value>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let mut a = self.build_attribs();
        let mut center = rv(&mut bs)?;
        a.insert("radius".into(), json!(rd(&mut bs)?));
        let normal = rv(&mut bs)?;
        let start_vec = rv(&mut bs)?;
        let sweep = rd(&mut bs)?;
        let (start_angle, end_angle);
        if !normal.isclose(Z_AXIS, 1e-9, 1e-12) {
            let ucs = Ucs::new(Vec3::new(), Some(start_vec), None, Some(normal)).map_err(ge)?;
            let ocs = ocs_of(normal)?;
            start_angle = ocs.from_wcs(ucs.to_wcs(X_AXIS).map_err(ge)?).angle_deg();
            let end_vec = Vec3::from_angle(sweep, 1.0);
            end_angle = ocs.from_wcs(ucs.to_wcs(end_vec).map_err(ge)?).angle_deg();
            a.insert("extrusion".into(), vj(normal));
            center = ocs.from_wcs(center);
        } else {
            start_angle = start_vec.angle_deg();
            end_angle = start_angle + sweep.to_degrees();
        }
        a.insert("center".into(), vj(center));
        a.insert("start_angle".into(), json!(start_angle));
        a.insert("end_angle".into(), json!(end_angle));
        Ok(Some(make("ARC", a)?))
    }

    fn circular_arc_3p(&mut self, data: &[u8]) -> R<Option<Value>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let mut a = self.build_attribs();
        let p1 = rv(&mut bs)?;
        let p2 = rv(&mut bs)?;
        let p3 = rv(&mut bs)?;
        let arc = Arc::from_3p((p1.x, p1.y), (p3.x, p3.y), (p2.x, p2.y), true).map_err(ge)?;
        a.insert("center".into(), vj(Vec3::from_xyz(arc.center.0, arc.center.1, 0.0)));
        a.insert("radius".into(), json!(arc.radius));
        a.insert("start_angle".into(), json!(arc.start_angle));
        a.insert("end_angle".into(), json!(arc.end_angle));
        Ok(Some(make("ARC", a)?))
    }

    fn elliptic_arc(&mut self, data: &[u8]) -> R<Option<Value>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let mut a = self.build_attribs();
        a.insert("center".into(), vj(rv(&mut bs)?));
        let extrusion = rv(&mut bs)?;
        a.insert("extrusion".into(), vj(extrusion));
        let major = rd(&mut bs)?;
        let minor = rd(&mut bs)?;
        if major == 0.0 {
            return Err(ZERO_DIV.into());
        }
        a.insert("ratio".into(), json!(minor / major));
        let start_param = rd(&mut bs)?;
        let end_param = rd(&mut bs)?;
        let angle = rd(&mut bs)?;
        let ocs = ocs_of(extrusion)?;
        a.insert("major_axis".into(), vj(ocs.to_wcs(Vec3::from_angle(angle, major))));
        a.insert("start_param".into(), json!(start_param));
        a.insert("end_param".into(), json!(end_param));
        Ok(Some(make("ELLIPSE", a)?))
    }

    fn load_vertices(data: &[u8], load_normal: bool) -> R<Vec<Vec3>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let mut count = rl(&mut bs)?;
        if load_normal {
            count += 1;
        }
        let mut vertices = Vec::new();
        while count > 0 {
            vertices.push(rv(&mut bs)?);
            count -= 1;
        }
        if load_normal {
            vertices.pop();
        }
        Ok(vertices)
    }

    fn filled_polygon(&self, vertices: &[Vec3]) -> R<Value> {
        let mut hatch = make("HATCH", self.build_attribs())?;
        let elevation = vertices.first().map_or(0.0, |v| v.z);
        let path_vertices: Vec<Value> = vertices.iter().map(|v| json!([v.x, v.y, 0.0])).collect();
        hatch["paths"] = json!([{"type": "polyline", "vertices": path_vertices, "closed": true}]);
        hatch["pattern"] = Value::Null;
        if elevation != 0.0 {
            hatch["attribs"]["elevation"] = vj(Vec3::from_xyz(0.0, 0.0, elevation));
        }
        Ok(hatch)
    }

    fn new_vertex(layer: &str, flags: i64, linetype: Option<&str>, location: Vec3) -> Value {
        let mut v = Attribs::new();
        v.insert("layer".into(), json!(layer));
        v.insert("flags".into(), json!(flags));
        v.insert("location".into(), vj(location));
        v.insert("paperspace".into(), json!(0));
        if let Some(lt) = linetype {
            v.insert("linetype".into(), json!(lt));
        }
        json!({"attribs": v})
    }

    fn append_vertices(polyline: &mut Value, points: &[Vec3], vertex_flags: i64) {
        let layer = polyline["attribs"]["layer"].as_str().unwrap_or("0").to_string();
        let linetype = polyline["attribs"]["linetype"].as_str().map(String::from);
        let list: Vec<Value> =
            points.iter().map(|p| Self::new_vertex(&layer, vertex_flags, linetype.as_deref(), *p)).collect();
        polyline["vertices"] = Value::Array(list);
    }

    fn polyline_entity(&mut self, vertices: &[Vec3], close: bool) -> R<Option<Value>> {
        let mut a = self.build_attribs();
        let count = vertices.len();
        if count == 1 || (count == 2 && vertices[0].isclose(vertices[1], 1e-9, 1e-12)) {
            a.insert("location".into(), vj(vertices[0]));
            return Ok(Some(make("POINT", a)?));
        }
        let mut flags = 0;
        if !is_2d_polyline(vertices) {
            flags = POLYLINE_3D;
            a.insert("flags".into(), json!(flags));
        }
        let mut pl = make("POLYLINE", a)?;
        Self::append_vertices(&mut pl, vertices, if flags == POLYLINE_3D { VERTEX_3D } else { 0 });
        if close {
            pl["attribs"]["flags"] = json!((flags | 1) & !2);
        }
        pl["seqend"] = json!({"layer": pl["attribs"]["layer"].clone()});
        Ok(Some(pl))
    }

    fn polyline_with_normals(&mut self, data: &[u8]) -> R<Option<Value>> {
        let v = Self::load_vertices(data, true)?;
        self.polyline_entity(&v, false)
    }

    fn polyline(&mut self, data: &[u8]) -> R<Option<Value>> {
        let v = Self::load_vertices(data, false)?;
        self.polyline_entity(&v, false)
    }

    fn polygon(&mut self, data: &[u8]) -> R<Option<Value>> {
        let v = Self::load_vertices(data, false)?;
        if self.fill {
            return Ok(Some(self.filled_polygon(&v)?));
        }
        self.polyline_entity(&v, true)
    }

    fn lwpolyline(&mut self, data: &[u8]) -> R<Option<Value>> {
        let mut a = self.build_attribs();
        let mut bs = BitStream::new(data.to_vec(), &self.dxfversion, &self.encoding);
        bs.read_unsigned_long().map_err(se)?;
        let flag = bs.read_bit_short(1).map_err(se)?[0];
        if flag & 4 != 0 {
            a.insert("const_width".into(), json!(bs.read_bit_double(1).map_err(se)?[0]));
        }
        if flag & 8 != 0 {
            a.insert("elevation".into(), json!(bs.read_bit_double(1).map_err(se)?[0]));
        }
        if flag & 2 != 0 {
            a.insert("thickness".into(), json!(bs.read_bit_double(1).map_err(se)?[0]));
        }
        if flag & 1 != 0 {
            let e = bs.read_bit_double(3).map_err(se)?;
            a.insert("extrusion".into(), vj(Vec3::from_xyz(e[0], e[1], e[2])));
        }
        let closed = flag & 512 != 0;
        let num_points = bs.read_bit_long(1).map_err(se)?[0];
        if num_points <= 0 {
            return Ok(None);
        }
        let (mut num_bulges, mut num_ids, mut num_width) = (0, 0, 0);
        if flag & 16 != 0 {
            num_bulges = bs.read_bit_long(1).map_err(se)?[0];
        }
        if self.dxfversion.as_str() >= "AC1024" {
            if flag & 1024 != 0 {
                num_ids = bs.read_bit_long(1).map_err(se)?[0];
            }
            if flag & 32 != 0 {
                num_width = bs.read_bit_long(1).map_err(se)?[0];
            }
        }
        let first = bs.read_raw_double(2).map_err(se)?;
        let mut vertices = vec![(first[0], first[1])];
        let mut prev = vertices[0];
        for _ in 0..num_points - 1 {
            let x = bs.read_bit_double_default(1, prev.0).map_err(se)?[0];
            let y = bs.read_bit_double_default(1, prev.1).map_err(se)?[0];
            prev = (x, y);
            vertices.push(prev);
        }
        let mut bulges = Vec::new();
        for _ in 0..num_bulges {
            bulges.push(bs.read_bit_double(1).map_err(se)?[0]);
        }
        for _ in 0..num_ids {
            bs.read_bit_long(1).map_err(se)?;
        }
        let mut widths = Vec::new();
        for _ in 0..num_width {
            let s = bs.read_bit_double(1).map_err(se)?[0];
            let e = bs.read_bit_double(1).map_err(se)?[0];
            widths.push((s, e));
        }
        if bulges.is_empty() {
            bulges = vec![0.0; num_points as usize];
        }
        if widths.is_empty() {
            widths = vec![(0.0, 0.0); num_points as usize];
        }
        let points: Vec<Value> = vertices
            .iter()
            .zip(&widths)
            .zip(&bulges)
            .map(|((v, w), b)| json!([v.0, v.1, w.0, w.1, b]))
            .collect();
        a.insert("flags".into(), json!(closed as i64));
        let mut e = make("LWPOLYLINE", a)?;
        e["points"] = Value::Array(points);
        Ok(Some(e))
    }

    fn mesh(&mut self, data: &[u8]) -> R<Option<Value>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let rc = bs.read_struct("<2L").map_err(se)?;
        let (rows, columns) = (rc[0].as_i64(), rc[1].as_i64());
        let (r, c) = (rows as i128, columns as i128);
        let total_edge_count = (r - 1) * c + (c - 1) * r;
        let total_face_count = (r - 1) * (c - 1);
        let mut vertices = Vec::new();
        for _ in 0..r * c {
            vertices.push(rv(&mut bs)?);
        }
        match read_mesh_traits(&mut bs, total_edge_count, total_face_count) {
            Ok(_) | Err(StreamError::Struct) => {}
            Err(e) => return Err(se(e)),
        }
        let mut a = self.build_attribs();
        a.insert("m_count".into(), json!(rows));
        a.insert("n_count".into(), json!(columns));
        a.insert("flags".into(), json!(POLYLINE_MESH));
        let mut pl = make("POLYLINE", a)?;
        Self::append_vertices(&mut pl, &vertices, VERTEX_MESH);
        pl["seqend"] = Value::Null;
        Ok(Some(pl))
    }

    fn shell(&mut self, data: &[u8]) -> R<Option<Value>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let mut a = self.build_attribs();
        a.insert("flags".into(), json!(POLYLINE_POLYFACE));
        let mut pl = make("POLYLINE", a)?;
        let total_vertex_count = rl(&mut bs)?;
        let mut vertices = Vec::new();
        for _ in 0..total_vertex_count {
            vertices.push(rv(&mut bs)?);
        }
        let face_entry_count = rl(&mut bs)?;
        let mut faces: Vec<Vec<Vec3>> = Vec::new();
        let (mut read_count, mut total_edge_count) = (0i64, 0i128);
        while read_count < face_entry_count {
            let edge_count = rsl(&mut bs)?.abs();
            read_count += 1 + edge_count;
            let mut indices = Vec::new();
            for _ in 0..edge_count {
                indices.push(rl(&mut bs)?);
            }
            let mut face = Vec::new();
            for i in indices {
                face.push(*vertices.get(i as usize).ok_or("IndexError")?);
            }
            total_edge_count += edge_count as i128;
            faces.push(face);
        }
        let colors = match read_mesh_traits(&mut bs, total_edge_count, faces.len() as i128) {
            Ok(c) => c,
            Err(StreamError::Struct) => None,
            Err(e) => return Err(se(e)),
        };
        let layer = pl["attribs"]["layer"].as_str().unwrap_or("0").to_string();
        let mut mapping: HashMap<[String; 3], usize> = HashMap::new();
        let mut out_vertices: Vec<Vec3> = Vec::new();
        let mut records: Vec<Value> = Vec::new();
        for (n, face) in faces.iter().enumerate() {
            let mut rec = Attribs::new();
            rec.insert("layer".into(), json!(layer));
            rec.insert("flags".into(), json!(VERTEX_FACE_RECORD));
            rec.insert("location".into(), vj(Vec3::new()));
            rec.insert("paperspace".into(), json!(0));
            for (k, v) in face.iter().take(4).enumerate() {
                let index = *mapping.entry(key6(v)).or_insert_with(|| {
                    out_vertices.push(*v);
                    out_vertices.len() - 1
                });
                rec.insert(format!("vtx{k}"), json!(index + 1));
            }
            if let Some(c) = colors.as_ref().and_then(|c| c.get(n)) {
                rec.insert("color".into(), json!(if (0..=257).contains(c) { *c } else { BYLAYER }));
            }
            records.push(json!({"attribs": rec}));
        }
        let mut list: Vec<Value> =
            out_vertices.iter().map(|v| Self::new_vertex(&layer, VERTEX_POLYFACE, None, *v)).collect();
        pl["attribs"]["m_count"] = json!(out_vertices.len());
        pl["attribs"]["n_count"] = json!(records.len());
        list.extend(records);
        pl["vertices"] = Value::Array(list);
        pl["seqend"] = Value::Null;
        Ok(Some(pl))
    }

    #[allow(clippy::too_many_arguments)]
    fn text_entity(
        &mut self,
        insert: Vec3,
        normal: Vec3,
        direction: Vec3,
        text: String,
        height: f64,
        width: f64,
        oblique: f64,
        style: Option<(String, i64)>,
    ) -> R<Option<Value>> {
        let mut a = self.build_attribs();
        a.insert("insert".into(), vj(insert));
        a.insert("text".into(), json!(text));
        a.insert("height".into(), json!(height));
        a.insert("width".into(), json!(width));
        a.insert("rotation".into(), json!(direction.angle_deg()));
        a.insert("oblique".into(), json!(oblique.to_degrees()));
        if let Some((s, flag)) = style {
            a.insert("style".into(), json!(s));
            a.insert("text_generation_flag".into(), json!(flag));
        }
        a.insert("extrusion".into(), vj(normal));
        Ok(Some(make("TEXT", a)?))
    }

    fn text(&mut self, data: &[u8], unicode: bool) -> R<Option<Value>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let start = rv(&mut bs)?;
        let normal = rv(&mut bs)?;
        let direction = rv(&mut bs)?;
        let h = bs.read_struct("<3d").map_err(se)?;
        let read = pstr(data, &mut bs, &self.encoding, unicode);
        let text = match read {
            Ok(s) => s,
            Err(StreamError::Unicode) => String::new(),
            Err(e) => return Err(se(e)),
        };
        self.text_entity(start, normal, direction, text, h[0].as_f64(), h[1].as_f64(), h[2].as_f64(), None)
    }

    fn text2(&mut self, data: &[u8], unicode: bool) -> R<Option<Value>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let start = rv(&mut bs)?;
        let normal = rv(&mut bs)?;
        let direction = rv(&mut bs)?;
        let enc = self.encoding.clone();
        let rs = |bs: &mut ByteStream| pstr(data, bs, &enc, unicode);
        let text = match rs(&mut bs) {
            Ok(s) => s,
            Err(StreamError::Unicode) => String::new(),
            Err(e) => return Err(se(e)),
        };
        bs.read_struct("<2l").map_err(se)?;
        let d = bs.read_struct("<4d").map_err(se)?;
        let (height, width, oblique) = (d[0].as_f64(), d[1].as_f64(), d[2].as_f64());
        let f = bs.read_struct("<5L").map_err(se)?;
        let (backwards, upside_down) = (f[0].as_i64(), f[1].as_i64());
        if unicode {
            bs.read_struct("<4L").map_err(se)?;
        }
        let mut font = "TXT.SHX".to_string();
        let mut bigfont = String::new();
        let mut names = || -> Result<(), StreamError> {
            if unicode {
                rs(&mut bs)?; // type_face
            }
            font = rs(&mut bs)?;
            bigfont = rs(&mut bs)?;
            Ok(())
        };
        match names() {
            Ok(()) | Err(StreamError::Unicode) => {}
            Err(e) => return Err(se(e)),
        }
        let style = self.get_style(&font, &bigfont)?;
        self.text_entity(start, normal, direction, text, height, width, oblique, Some((style, 2 * backwards + 4 * upside_down)))
    }

    fn get_style(&mut self, font: &str, bigfont: &str) -> R<String> {
        if let Some(s) = self.textstyles.get(font) {
            return Ok(s.clone());
        }
        if let Some(doc) = self.doc.as_deref_mut() {
            if !doc.has_style(font) {
                if !valid_table_name(font) {
                    return Err(DXF_VALUE.into());
                }
                doc.styles.push((font.into(), font.into(), bigfont.into()));
                self.textstyles.insert(font.into(), font.into());
            }
        }
        Ok(font.to_string())
    }

    fn xline(&mut self, data: &[u8], ty: &str) -> R<Option<Value>> {
        let mut bs = ByteStream::new(data.to_vec(), 4);
        let mut a = self.build_attribs();
        let start = rv(&mut bs)?;
        let other = rv(&mut bs)?;
        let d = other.sub(start);
        if d.magnitude() == 0.0 {
            return Err(ZERO_DIV.into());
        }
        a.insert("start".into(), vj(start));
        a.insert("unit_vector".into(), vj(d.normalize(1.0)));
        Ok(Some(make(ty, a)?))
    }

    fn dispatch(&mut self, ty: u32, p: &[u8]) -> R<Option<Value>> {
        match ty {
            2 => self.circle(p),
            3 => self.circle_3p(p),
            4 => self.circular_arc(p),
            5 => self.circular_arc_3p(p),
            6 => self.polyline(p),
            7 => self.polygon(p),
            8 => self.mesh(p),
            9 => self.shell(p),
            10 => self.text(p, false),
            11 => self.text2(p, false),
            12 => self.xline(p, "XLINE"),
            13 => self.xline(p, "RAY"),
            32 => self.polyline_with_normals(p),
            33 => self.lwpolyline(p),
            36 => self.text(p, true),
            38 => self.text2(p, true),
            44 => self.elliptic_arc(p),
            _ => {
                match ty {
                    14 => self.attribute_color(p)?,
                    16 => self.attribute_layer(p)?,
                    18 => self.attribute_linetype(p)?,
                    19 => {
                        unpack_l(p)?;
                    }
                    20 => self.fill = unpack_l(p)? != 0,
                    22 => self.attribute_true_color(p)?,
                    23 => self.attribute_lineweight(p)?,
                    24 => self.ltscale = unpack_d(p)?,
                    25 => {
                        unpack_d(p)?;
                    }
                    29 => self.push_matrix(p)?,
                    31 => {
                        self.matrices.pop();
                    }
                    _ => {}
                }
                Ok(None)
            }
        }
    }

    fn run(&mut self, data: &[u8]) -> R<Vec<Value>> {
        let mut out = Vec::new();
        let mut index = HEADER_SIZE;
        while index < data.len() {
            if index + HEADER_SIZE > data.len() {
                return Err("error".into());
            }
            let size = u32::from_le_bytes(data[index..index + 4].try_into().unwrap()) as usize;
            let ty = u32::from_le_bytes(data[index + 4..index + 8].try_into().unwrap());
            if size < HEADER_SIZE {
                return Err("ValueError".into());
            }
            let end = (index + size).min(data.len());
            let payload = data[index + HEADER_SIZE..end].to_vec();
            if let Some(entity) = self.dispatch(ty, &payload)? {
                if truthy(&entity) {
                    out.push(self.transform(entity)?);
                    self.fill = false;
                }
            }
            index += size;
        }
        Ok(out)
    }
}

/// `ProxyGraphic.unsafe_virtual_entities()`: raw Python exception names.
pub fn unsafe_virtual_entities(data: &[u8], dxfversion: &str, doc: Option<&mut Doc>) -> R<Vec<Value>> {
    Pg::new(dxfversion, doc).run(data)
}

/// `ProxyGraphic.virtual_entities()`: every failure is a `ProxyGraphicError`.
pub fn virtual_entities(data: &[u8], dxfversion: &str, doc: Option<&mut Doc>) -> R<Vec<Value>> {
    unsafe_virtual_entities(data, dxfversion, doc).map_err(|_| "ProxyGraphicError".to_string())
}

/// `ProxyGraphic.info()`: (index, size, type name).
pub fn info(data: &[u8]) -> R<Vec<(usize, u32, String)>> {
    let mut out = Vec::new();
    let mut index = HEADER_SIZE;
    while index < data.len() {
        if index + HEADER_SIZE > data.len() {
            return Err("error".into());
        }
        let size = u32::from_le_bytes(data[index..index + 4].try_into().unwrap());
        let ty = u32::from_le_bytes(data[index + 4..index + 8].try_into().unwrap());
        let name = match TYPE_NAMES.iter().find(|(t, _)| *t == ty) {
            Some((_, n)) => n.to_string(),
            None if ty == 44 => "ELLIPTIC_ARC".to_string(),
            None => format!("UNKNOWN_TYPE_{ty}"),
        };
        out.push((index, size, name));
        if size == 0 {
            break;
        }
        index += size as usize;
    }
    Ok(out)
}

/// `load_proxy_graphic`: joined data of all `data_code` tags, None without any.
pub fn load_proxy_graphic(tags: &[(i64, Vec<u8>)], data_code: i64) -> Option<Vec<u8>> {
    let parts: Vec<&Vec<u8>> = tags.iter().filter(|t| t.0 == data_code).map(|t| &t.1).collect();
    if parts.is_empty() {
        return None;
    }
    Some(parts.into_iter().flatten().copied().collect())
}

/// `export_proxy_graphic`: (code, value) tags, the length tag then hex chunks.
pub fn export_proxy_graphic(data: &[u8], length_code: i64, data_code: i64) -> Vec<(i64, Value)> {
    if data.is_empty() {
        return vec![];
    }
    let mut tags = vec![(length_code, json!(data.len()))];
    for chunk in data.chunks(CHUNK_SIZE) {
        tags.push((data_code, json!(bytes_to_hexstr(chunk))));
    }
    tags
}

fn hex_bytes(v: &Value) -> R<Vec<u8>> {
    hex_strings_to_bytes(&[v.as_str().unwrap_or("").to_string()]).map_err(se)
}

fn run_case(case: &Value) -> R<Value> {
    let args = case["args"].as_array().ok_or("TypeError")?;
    let func = case["fn"].as_str().unwrap_or("");
    if func == "load_proxy_graphic" {
        let mut tags = Vec::new();
        for t in args[0].as_array().ok_or("TypeError")? {
            let code = t[0].as_i64().unwrap_or(0);
            let bytes = if code == 310 { hex_bytes(&t[1])? } else { vec![] };
            tags.push((code, bytes));
        }
        return Ok(load_proxy_graphic(&tags, 310).map_or(Value::Null, |d| json!(bytes_to_hexstr(&d))));
    }
    if func == "export_proxy_graphic" {
        let tags = export_proxy_graphic(&hex_bytes(&args[0])?, 160, 310);
        return Ok(Value::Array(tags.into_iter().map(|(c, v)| json!([c, v])).collect()));
    }
    let data = hex_bytes(&args[0])?;
    let version = args[1].as_str().unwrap_or("AC1015");
    let mut doc = if args[2].is_null() { None } else { Some(Doc::from_json(&args[2])?) };
    if func == "info" {
        let list = info(&data)?;
        return Ok(Value::Array(list.into_iter().map(|(i, s, n)| json!([i, s, n])).collect()));
    }
    let entities = match func {
        "virtual_entities" => virtual_entities(&data, version, doc.as_mut())?,
        "unsafe_virtual_entities" => unsafe_virtual_entities(&data, version, doc.as_mut())?,
        _ => return Err("ValueError".into()),
    };
    let styles = doc.as_ref().map_or(Value::Null, |d| d.styles_json());
    Ok(json!({"entities": entities, "styles": styles}))
}

pub fn run(case: &Value) -> Value {
    let id = case.get("id").cloned().unwrap_or(Value::Null);
    let value = match run_case(case) {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    };
    json!({"id": id, "value": value})
}
