use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, Id, Res};
use dxf_doc::pyval::PyErr;
use dxf_doc::tables::{BLOCK_RECORD, STYLE};
use dxf_math::ocs::Ocs;
use dxf_math::Vec3;
use dxf_tools::render_small::arrows;
use serde_json::{json, Map, Value};

use crate::mtext_size::{mtext_size, FontSource, SizeSpec};
use dxf_tools::texthelp::has_inline_formatting_codes;

const BUNDLED_FONT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../dxf-fonts/data/DejaVuSans.ttf");

const Z_AXIS: [f64; 3] = [0.0, 0.0, 1.0];
const X_AXIS: [f64; 3] = [1.0, 0.0, 0.0];
const BYBLOCK: i64 = 0;
const BYLAYER: i64 = 256;
const BY_BLOCK_RAW_VALUE: i64 = -1056964608;
const CONTINUOUS: &str = "Continuous";

fn v3(a: [f64; 3]) -> Vec3 { Vec3::from_xyz(a[0], a[1], a[2]) }
fn a3(v: Vec3) -> [f64; 3] { [v.x, v.y, v.z] }
fn jv(v: [f64; 3]) -> Value { json!([v[0], v[1], v[2]]) }

fn isclose(a: [f64;3], b:[f64;3]) -> bool {
    (a[0]-b[0]).abs() <= 1e-9 && (a[1]-b[1]).abs() <= 1e-9 && (a[2]-b[2]).abs() <= 1e-9
}

fn attr(db: &dxf_doc::entitydb::EntityDb, id: Id, key: &str) -> Res<Value> {
    db.alive(id)?.entity.ns.attr(key).map_err(ns_err)
}
fn int_attr(db: &dxf_doc::entitydb::EntityDb, id: Id, key: &str, default: i64) -> Res<i64> {
    Ok(attr(db, id, key)?.as_i64().map_or(default, |v| v))
}
fn float_attr(db: &dxf_doc::entitydb::EntityDb, id: Id, key: &str, default: f64) -> Res<f64> {
    Ok(attr(db, id, key)?.as_f64().map_or(default, |v| v))
}
fn str_attr(db: &dxf_doc::entitydb::EntityDb, id: Id, key: &str) -> Res<Option<String>> {
    Ok(attr(db, id, key)?.as_str().map(str::to_string))
}
fn handle_of(db: &dxf_doc::entitydb::EntityDb, id: Id) -> Res<Option<String>> {
    db.handle_of(id)
}

fn is_aci_type(t: i64) -> bool { t == 0xC0 || t == 0xC1 || t == 0xC3 }
fn decode_raw_color_int(value: i64) -> Res<(i64, i64)> {
    let flags = (value >> 24) & 0xFF;
    match flags {
        0xC1 => Ok((flags, 0)),
        0xC0 => Ok((flags, 256)),
        0xC3 => Ok((flags, value & 0xFF)),
        0xC2 => Ok((flags, value & 0xFF_FFFF)),
        0xC8 => Ok((flags, 0)),
        _ => Err(PyErr::ValueError),
    }
}
pub fn decode_raw_color(value: i64) -> Res<(i64, Option<i64>)> {
    let (t, c) = decode_raw_color_int(value)?;
    if is_aci_type(t) { Ok((c, None)) }
    else if t == 0xC2 { Ok((0, Some(c))) }
    else { Ok((0, None)) }
}

struct StyleOverride {
    style_id: Option<Id>,
    mleader_id: Id,
    property_override_flags: i64,
    block_scale_vector: [f64;3],
}

impl StyleOverride {
    fn new(doc: &Drawing, style_id: Option<Id>, mleader_id: Id) -> Res<Self> {
        let mut block_scale_vector = [1.0, 1.0, 1.0];
        if let Some(sid) = style_id {
            let db = &doc.tables.db;
            block_scale_vector = [
                float_attr(db, sid, "block_scale_x", 1.0)?,
                float_attr(db, sid, "block_scale_y", 1.0)?,
                float_attr(db, sid, "block_scale_z", 1.0)?,
            ];
        }
        let db = &doc.tables.db;
        let property_override_flags = int_attr(db, mleader_id, "property_override_flags", 0)?;
        Ok(Self { style_id, mleader_id, property_override_flags, block_scale_vector })
    }

    fn get_int(&self, doc: &Drawing, attrib: &str, ctx: &dxf_doc::mleader::Context) -> Res<i64> {
        let db = &doc.tables.db;
        let mut value = if let Some(sid) = self.style_id {
            int_attr(db, sid, attrib, 0)?
        } else { 0 };
        // IGNORE_OVERRIDE_FLAGS = True
        if attrib == "char_height" {
            value = ctx.char_height as i64;
        } else {
            // prefer mleader value if present
            let mv = attr(db, self.mleader_id, attrib)?;
            if let Some(i) = mv.as_i64() { value = i; }
            else if let Some(f) = mv.as_f64() { value = f as i64; }
        }
        Ok(value)
    }

    fn get_f64(&self, doc: &Drawing, attrib: &str, ctx: &dxf_doc::mleader::Context) -> Res<f64> {
        let db = &doc.tables.db;
        let mut value = if let Some(sid) = self.style_id {
            float_attr(db, sid, attrib, 0.0)?
        } else { 0.0 };
        if attrib == "char_height" {
            value = ctx.char_height;
        } else {
            let mv = attr(db, self.mleader_id, attrib)?;
            if let Some(f) = mv.as_f64() { value = f; }
            else if let Some(i) = mv.as_i64() { value = i as f64; }
        }
        Ok(value)
    }

    fn get_handle(&self, doc: &Drawing, attrib: &str) -> Res<Option<String>> {
        let db = &doc.tables.db;
        let mut value = if let Some(sid) = self.style_id {
            str_attr(db, sid, attrib)?
        } else { None };
        let mv = attr(db, self.mleader_id, attrib)?;
        if let Some(s) = mv.as_str() { value = Some(s.to_string()); }
        Ok(value)
    }

    fn get_vec3(&self, doc: &Drawing, attrib: &str) -> Res<[f64;3]> {
        if attrib == "block_scale_vector" {
            // prefer mleader value if present
            let mv = attr(&doc.tables.db, self.mleader_id, attrib)?;
            if let Some(arr) = mv.as_array() {
                if arr.len() == 3 {
                    return Ok([
                        arr[0].as_f64().map_or(self.block_scale_vector[0], |v| v),
                        arr[1].as_f64().map_or(self.block_scale_vector[1], |v| v),
                        arr[2].as_f64().map_or(self.block_scale_vector[2], |v| v),
                    ]);
                }
            }
            // mleader stores block_scale_x/y/z separately sometimes; fallback style
            return Ok(self.block_scale_vector);
        }
        let mut value = self.block_scale_vector;
        let mv = attr(&doc.tables.db, self.mleader_id, attrib)?;
        if let Some(arr) = mv.as_array() {
            if arr.len() == 3 {
                value = [
                    arr[0].as_f64().map_or(value[0], |v| v),
                    arr[1].as_f64().map_or(value[1], |v| v),
                    arr[2].as_f64().map_or(value[2], |v| v),
                ];
            }
        }
        Ok(value)
    }
}

fn find_standard_mleader_style(doc: &Drawing) -> Res<Option<Id>> {
    for (id, rec) in doc.tables.db.records.iter().enumerate() {
        if rec.entity.alive && rec.entity.dxftype == "MLEADERSTYLE" {
            let v = rec.entity.ns.attr("name").map_err(ns_err)?;
            if v.as_str() == Some("Standard") { return Ok(Some(id)); }
        }
    }
    Ok(None)
}

fn get_style_id(doc: &Drawing, mleader_id: Id) -> Res<Option<Id>> {
    let handle = match str_attr(&doc.tables.db, mleader_id, "style_handle")? {
        Some(v) => v,
        None => String::new(),
    };
    if let Some(id) = doc.tables.db.get(&handle) {
        return Ok(Some(id));
    }
    let standard = find_standard_mleader_style(doc)?;
    if standard.is_none() {
        return Err(PyErr::AttributeError);
    }
    Ok(standard)
}

fn get_text_style_name(doc: &Drawing, handle: &str) -> Res<String> {
    if let Some(id) = doc.tables.db.get(handle) {
        let name = match str_attr(&doc.tables.db, id, "name")? {
            Some(v) => v,
            None => "Standard".to_string(),
        };
        return Ok(name);
    }
    let standard = doc.tables.get(dxf_doc::tables::STYLE, &dxf_doc::pyval::PyVal::Str("Standard".to_string()))?
        .into_iter()
        .next();
    if let Some(sid) = standard {
        let name = match str_attr(&doc.tables.db, sid, "name")? {
            Some(v) => v,
            None => "Standard".to_string(),
        };
        return Ok(name);
    }
    Err(PyErr::AssertionError)
}

fn get_block_name(doc: &Drawing, handle: &str) -> Res<Option<String>> {
    let Some(id) = doc.tables.db.get(handle) else { return Ok(None); };
    str_attr(&doc.tables.db, id, "name")
}

fn arrow_block_name(doc: &Drawing, arrow_heads: &[(i64, String)], index: i64, default_handle: &str) -> Res<String> {
    let closed = "_CLOSED_FILLED".to_string();
    let mut handle = default_handle.to_string();
    for (i, h) in arrow_heads {
        if *i == index { handle = h.clone(); break; }
    }
    if handle.is_empty() || handle == "0" {
        return Ok(closed);
    }
    match get_block_name(doc, &handle)? {
        Some(name) => Ok(name),
        None => Ok(closed),
    }
}

fn linetype_name(doc: &Drawing, handle: &str) -> Res<String> {
    if let Some(id) = doc.tables.db.get(handle) {
        if let Some(name) = str_attr(&doc.tables.db, id, "name")? {
            return Ok(name);
        }
    }
    Ok("Continuous".to_string())
}

fn leader_line_attribs(layer: &str, ltype: &str, lineweight: i64, leader_aci: i64, leader_true: Option<i64>, raw_color: Option<i64>) -> Res<Map<String, Value>> {
    let mut aci = leader_aci;
    let mut true_color = leader_true;
    if let Some(rc) = raw_color {
        // Python uses `is not BY_BLOCK_RAW_VALUE` but large ints break identity;
        // actual behavior overrides for any truthy value.
        if rc != 0 {
            let (a,t) = decode_raw_color(rc)?;
            aci = a; true_color = t;
        }
    }
    let mut m = Map::new();
    m.insert("layer".into(), json!(layer));
    m.insert("color".into(), json!(aci));
    m.insert("linetype".into(), json!(ltype));
    m.insert("lineweight".into(), json!(lineweight));
    if let Some(tc) = true_color { m.insert("true_color".into(), json!(tc)); }
    Ok(m)
}

fn make_line_entity(attribs: &Map<String, Value>, start: [f64;3], end:[f64;3]) -> Value {
    let mut a = attribs.clone();
    a.insert("start".into(), jv(start));
    a.insert("end".into(), jv(end));
    json!({"type":"LINE","attribs": Value::Object(a)})
}

fn make_insert_entity(attribs: &Map<String, Value>) -> Value {
    json!({"type":"INSERT","attribs": Value::Object(attribs.clone())})
}

fn get_insert(ctx: &dxf_doc::mleader::Context) -> [f64;3] {
    if let Some(m) = &ctx.mtext { return m.insert; }
    if let Some(b) = &ctx.block { return b.insert; }
    ctx.plane_origin
}
fn get_extrusion(ctx: &dxf_doc::mleader::Context) -> [f64;3] {
    if let Some(m) = &ctx.mtext { return m.extrusion; }
    if let Some(b) = &ctx.block { return b.extrusion; }
    // plane_z_axis
    let px = v3(ctx.plane_x_axis);
    let py = v3(ctx.plane_y_axis);
    let z = px.cross(py);
    if z.magnitude() == 0.0 { return Z_AXIS; }
    let z = z.normalize(1.0);
    if ctx.plane_normal_reversed != 0 { a3(z.neg()) } else { a3(z) }
}

fn dogleg_vector(leader: &dxf_doc::mleader::LeaderData, default: [f64;3]) -> [f64;3] {
    if leader.has_dogleg_vector != 0 {
        let dv = v3(leader.dogleg_vector);
        if dv.magnitude() != 0.0 {
            return a3(dv.normalize(leader.dogleg_length));
        }
    }
    let d = v3(default);
    if d.magnitude() == 0.0 { return [leader.dogleg_length,0.0,0.0]; }
    a3(d.normalize(leader.dogleg_length))
}

fn arrow_length(name: &str, scale: f64) -> f64 {
    arrows::arrow_length(name, scale)
}

fn normalize(v:[f64;3]) -> [f64;3] {
    let vv = v3(v); if vv.magnitude()==0.0 { return v; } a3(vv.normalize(1.0))
}
fn addv(a:[f64;3], b:[f64;3]) -> [f64;3] { [a[0]+b[0],a[1]+b[1],a[2]+b[2]] }
fn subv(a:[f64;3], b:[f64;3]) -> [f64;3] { [a[0]-b[0],a[1]-b[1],a[2]-b[2]] }
fn mulv(a:[f64;3], s:f64) -> [f64;3] { [a[0]*s,a[1]*s,a[2]*s] }
fn mag(a:[f64;3]) -> f64 { v3(a).magnitude() }

fn from_wcs(ocs: &Ocs, p:[f64;3]) -> [f64;3] {
    let r = ocs.from_wcs(v3(p));
    a3(r)
}

fn vec2_from_wcs(ocs: &Option<Ocs>, p:[f64;3]) -> [f64;3] {
    if let Some(o)=ocs { from_wcs(o,p) } else { p }
}

fn is_point_left_of_line(p:[f64;2], s:[f64;2], e:[f64;2]) -> Res<bool> {
    dxf_math::construct2d::is_point_left_of_line((p[0],p[1]), (s[0],s[1]), (e[0],e[1]), false)
        .map_err(|_| PyErr::Named("ZeroDivisionError"))
}

fn mtext_extents_for_render(doc: &Drawing, ctx: &dxf_doc::mleader::Context, mt: &dxf_doc::mleader::MTextData) -> Res<(f64, f64)> {
    let db = &doc.tables.db;
    // resolve text style (handle -> record); fall back to Standard style record
    let mut sf: Option<(String, f64, f64)> = None; // (font, height, width_factor)
    if let Some(id) = db.get(&mt.style_handle) {
        if let Ok(rec) = db.alive(id) {
            let font = rec
                .entity
                .ns
                .attr("font")
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_else(|| "DejaVuSans.ttf".to_string());
            let height = rec
                .entity
                .ns
                .attr("height")
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let width = rec
                .entity
                .ns
                .attr("width")
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0);
            sf = Some((font, height, width));
        }
    }
    if sf.is_none() {
        // find Standard style
        let mut standard_id: Option<Id> = None;
        for (id, rec) in db.records.iter().enumerate() {
            if rec.entity.alive && rec.entity.dxftype == "STYLE" {
                let name = rec.entity.ns.attr("name").ok().and_then(|v| v.as_str().map(str::to_string));
                if name.as_deref() == Some("Standard") {
                    standard_id = Some(id);
                    break;
                }
            }
        }
        if let Some(id) = standard_id {
            if let Ok(rec) = db.alive(id) {
                let font = rec
                    .entity
                    .ns
                    .attr("font")
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_else(|| "DejaVuSans.ttf".to_string());
                let height = rec
                    .entity
                    .ns
                    .attr("height")
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let width = rec
                    .entity
                    .ns
                    .attr("width")
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0);
                sf = Some((font, height, width));
            }
        }
    }
    let (font_name_raw, style_height, style_width) =
        sf.unwrap_or_else(|| ("DejaVuSans.ttf".to_string(), 0.0, 1.0));
    let font_name = if font_name_raw.is_empty() {
        "DejaVuSans.ttf".to_string()
    } else {
        font_name_raw
    };
    let mut font_files: Vec<String> = Vec::new();
    if std::path::Path::new(BUNDLED_FONT).exists() {
        font_files.push(BUNDLED_FONT.to_string());
    }
    let src = FontSource::new(&font_name, &font_files);
    let mut cap_height = ctx.char_height;
    if cap_height == 0.0 {
        cap_height = style_height;
    }
    if cap_height == 0.0 {
        cap_height = 1.0;
    }
    let width = mt.width * ctx.scale;
    let inline = has_inline_formatting_codes(&mt.default_content);
    if inline {
        let spec = SizeSpec {
            content: mt.default_content.clone(),
            char_height: ctx.char_height,
            style_width,
            style_oblique: 0.0,
            attachment_point: mt.alignment,
            width,
            line_spacing: mt.line_spacing_factor,
            style_height,
        };
        let size = mtext_size(&spec, &src).map_err(|_| PyErr::ValueError)?;
        return Ok((size.total_width, size.total_height));
    }
    src.estimate(
        &mt.default_content,
        cap_height,
        style_width,
        width,
        mt.line_spacing_factor,
    )
    .map_err(|_| PyErr::ValueError)
}

fn mtext_entity(doc: &Drawing, mleader_id: Id, ctx: &dxf_doc::mleader::Context, style: &StyleOverride) -> Res<Option<Value>> {
    let Some(mtext) = &ctx.mtext else { return Ok(None); };
    let db = &doc.tables.db;
    let layer = match str_attr(db, mleader_id, "layer")? { Some(v) => v, None => "0".to_string() };
    let mut a = Map::new();
    a.insert("layer".into(), json!(layer));
    a.insert("char_height".into(), json!(ctx.char_height));
    let (aci, true_color) = decode_raw_color(mtext.color)?;
    a.insert("color".into(), json!(aci));
    a.insert("insert".into(), jv(mtext.insert));
    let style_name = get_text_style_name(doc, &mtext.style_handle)?;
    a.insert("style".into(), json!(style_name));
    if !isclose(mtext.extrusion, Z_AXIS) {
        a.insert("extrusion".into(), jv(mtext.extrusion));
    }
    a.insert("text_direction".into(), jv(mtext.text_direction));
    a.insert("width".into(), json!(mtext.width * ctx.scale));
    a.insert("line_spacing_factor".into(), json!(mtext.line_spacing_factor));
    a.insert("line_spacing_style".into(), json!(mtext.line_spacing_style));
    a.insert("flow_direction".into(), json!(mtext.flow_direction));
    a.insert("attachment_point".into(), json!(mtext.alignment));
    if let Some(tc) = true_color { a.insert("true_color".into(), json!(tc)); }
    if mtext.has_bg_fill != 0 {
        a.insert("box_fill_scale".into(), json!(mtext.bg_scale_factor));
        a.insert("bg_fill".into(), json!(1));
        a.insert("bg_fill_color".into(), json!(0));
        a.insert("bg_fill_transparency".into(), json!(mtext.bg_transparency));
        let (bt, bv) = decode_raw_color_int(mtext.bg_color)?;
        if is_aci_type(bt) { a.insert("bg_fill_color".into(), json!(bv)); }
        else if bt == 0xC2 { a.insert("bg_fill_true_color".into(), json!(bv)); }
        if mtext.use_window_bg_color != 0 || bt == 0xC8 {
            a.insert("bg_fill".into(), json!(3));
        }
    }
    // columns not supported (same as Python pass)
    let _ = style;
    Ok(Some(json!({"type":"MTEXT","attribs": Value::Object(a), "text": json!(mtext.default_content)})))
}

fn add_block_content(doc: &Drawing, mleader_id: Id, ctx: &dxf_doc::mleader::Context, ocs: &Option<Ocs>, entities: &mut Vec<Value>) -> Res<()> {
    let Some(block) = &ctx.block else { return Ok(()); };
    let Some(handle) = block.block_record_handle.as_ref() else { return Ok(()); };
    let Some(name) = get_block_name(doc, handle)? else { return Ok(()); };
    let mut location = block.insert;
    let mut rotation = block.rotation.map_or(0.0, |v| v).to_degrees();
    if let Some(o) = ocs {
        location = from_wcs(o, location);
    }
    let (aci, true_color) = decode_raw_color(block.color)?;
    let mut a = Map::new();
    let db = &doc.tables.db;
    a.insert("layer".into(), json!(match str_attr(db, mleader_id, "layer")? { Some(v) => v, None => "0".to_string() }));
    a.insert("name".into(), json!(name));
    a.insert("insert".into(), jv(location));
    a.insert("rotation".into(), json!(rotation));
    a.insert("color".into(), json!(aci));
    a.insert("extrusion".into(), jv(block.extrusion));
    a.insert("xscale".into(), json!(block.scale[0]));
    a.insert("yscale".into(), json!(block.scale[1]));
    a.insert("zscale".into(), json!(block.scale[2]));
    if let Some(tc) = true_color { a.insert("true_color".into(), json!(tc)); }
    // block attributes not expanded here for now - handled later
    entities.push(json!({"type":"INSERT","attribs": Value::Object(a)}));
    Ok(())
}


fn ensure_arrow_block(doc: &mut Drawing, name: &str) -> Res<String> {
    let key = dxf_doc::pyval::PyVal::Str(name.to_string());
    if doc.blocks.contains(&doc.tables, &key)? {
        return Ok(name.to_string());
    }
    if arrows::contains(name) {
        return doc.arrow_create_block(name);
    }
    let an = arrows::arrow_name(name);
    if arrows::contains(&an) {
        return doc.arrow_create_block(&an);
    }
    let closed = "_CLOSEDFILLED".to_string();
    let key2 = dxf_doc::pyval::PyVal::Str(closed.clone());
    if doc.blocks.contains(&doc.tables, &key2)? {
        return Ok(closed);
    }
    doc.arrow_create_block("_CLOSEDFILLED")
}
pub fn virtual_mleader_entities(doc: &mut Drawing, id: Id) -> Res<Vec<Value>> {
    let db = &doc.tables.db;
    let record = db.alive(id)?;
    let Some(ml) = record.extra.mleader.clone() else { return Ok(Vec::new()); };
    let ctx = ml.context.clone();
    let style_id = get_style_id(doc, id)?;
    let style = StyleOverride::new(doc, style_id, id)?;

    let insert = get_insert(&ctx);
    let extrusion = get_extrusion(&ctx);
    let ocs = if !isclose(extrusion, Z_AXIS) { Some(Ocs::new(v3(extrusion))) } else { None };

    let scale = ctx.scale;
    let mut entities: Vec<Value> = Vec::new();
    if scale.abs() <= 1e-9 {
        return Ok(entities);
    }

    let layer = match str_attr(&doc.tables.db, id, "layer")? { Some(v) => v, None => "0".to_string() };
    let leader_type = style.get_int(doc, "leader_type", &ctx)?;
    let has_dogleg = style.get_int(doc, "has_dogleg", &ctx)? != 0;
    let ltype_handle = match style.get_handle(doc, "leader_linetype_handle")? { Some(v) => v, None => String::new() };
    let ltype = linetype_name(doc, &ltype_handle)?;
    let lineweight = style.get_int(doc, "leader_lineweight", &ctx)?;
    let leader_line_color = style.get_int(doc, "leader_line_color", &ctx)?;
    let (leader_aci, leader_true) = decode_raw_color(leader_line_color)?;
    let arrow_head_handle = match style.get_handle(doc, "arrow_head_handle")? { Some(v) => v, None => String::new() };
    let text_attachment_direction = style.get_int(doc, "text_attachment_direction", &ctx)? != 0;
    let left_attachment_type = style.get_int(doc, "text_left_attachment_type", &ctx)?;
    let right_attachment_type = style.get_int(doc, "text_right_attachment_type", &ctx)?;
    let top_attachment_type = style.get_int(doc, "text_top_attachment_type", &ctx)?;
    let bottom_attachment_type = style.get_int(doc, "text_bottom_attachment_type", &ctx)?;

    // content
    let mut dxf_mtext: Option<Value> = None;
    let mut mtext_extents = (0.0f64, 0.0f64);
    if ctx.mtext.is_some() {
        if let Some(m) = mtext_entity(doc, id, &ctx, &style)? {
            dxf_mtext = Some(m.clone());
            if let Some(mt) = &ctx.mtext {
                mtext_extents = mtext_extents_for_render(doc, &ctx, mt)?;
            }
            entities.push(m);
        }
    } else if ctx.block.is_some() {
        add_block_content(doc, id, &ctx, &ocs, &mut entities)?;
    }

    if leader_type == 0 {
        return Ok(entities);
    }

    // leaders
    let arrow_heads = ml.arrow_heads.clone();
    for leader in &ctx.leaders {
        for line in &leader.lines {
            let mut has_dog = has_dogleg;
            if leader_type == 2 { has_dog = false; }
            // leader vertices
            let mut vertices: Vec<[f64;3]> = line.vertices.clone();
            let end_point = leader.last_leader_point;
            if leader.attachment_direction == 0 {
                if has_dog { vertices.push(end_point); }
                vertices.push(addv(end_point, dogleg_vector(leader, X_AXIS)));
            } else {
                vertices.push(end_point);
            }
            if vertices.len() < 2 { continue; }
            let last_seg = subv(vertices[1], vertices[0]);
            let length = mag(last_seg);
            let mut arrow_dir = X_AXIS;
            if length > 0.0 { arrow_dir = normalize(last_seg); }
            let raw_color = Some(line.color);
            let arrow_size = ctx.arrow_head_size;
            if length * arrow_size > 0.0 && length > arrow_size * 2.0 {
                let raw_name = arrow_block_name(doc, &arrow_heads, line.index, &arrow_head_handle)?;
                let block_name = ensure_arrow_block(doc, &raw_name)?;
                // add arrow
                let mut aa = leader_line_attribs(&layer, &ltype, lineweight, leader_aci, leader_true, raw_color)?;
                aa.insert("name".into(), json!(block_name));
                let mut loc = vertices[0];
                let mut dir = arrow_dir;
                if let Some(o) = &ocs {
                    loc = from_wcs(o, loc);
                    dir = from_wcs(o, dir);
                    aa.insert("extrusion".into(), jv(extrusion));
                }
                aa.insert("insert".into(), jv(loc));
                let ang = dir[1].atan2(dir[0]).to_degrees() + 180.0;
                aa.insert("rotation".into(), json!(ang));
                aa.insert("xscale".into(), json!(arrow_size));
                aa.insert("yscale".into(), json!(arrow_size));
                aa.insert("zscale".into(), json!(arrow_size));
                entities.push(make_insert_entity(&aa));
                let offset = mulv(arrow_dir, arrow_length(&block_name, arrow_size));
                vertices[0] = addv(vertices[0], offset);
            }
            if leader_type == 1 {
                for w in vertices.windows(2) {
                    let a = leader_line_attribs(&layer, &ltype, lineweight, leader_aci, leader_true, raw_color)?;
                    entities.push(make_line_entity(&a, w[0], w[1]));
                }
            } else if leader_type == 2 {
                let end_tangent = if leader.attachment_direction == 0 {
                    dogleg_vector(leader, X_AXIS)
                } else {
                    subv(*vertices.last().unwrap(), vertices[vertices.len()-2])
                };
                // build spline
                let mut a = leader_line_attribs(&layer, &ltype, lineweight, leader_aci, leader_true, raw_color)?;
                let pts: Vec<Vec3> = vertices.iter().map(|p| v3(*p)).collect();
                let tangents = vec![v3(arrow_dir), v3(end_tangent)];
                let _bs = dxf_math::bspline::fit_points_to_cad_cv(&pts, Some(&tangents))
                    .map_err(|_| PyErr::ValueError)?;
                let _ = _bs;
                a.insert("degree".into(), json!(3i64));
                a.insert("flags".into(), json!(0i64));
                entities.push(json!({"type":"SPLINE","attribs": Value::Object(a)}));
            }
        }

        // underlines / overlines for text content
        if ctx.mtext.is_some() {
            if leader.attachment_direction == 0 {
                // underline
                let has_left = left_attachment_type == 5 || left_attachment_type == 6 || left_attachment_type == 8;
                let has_right = right_attachment_type == 5 || right_attachment_type == 6 || right_attachment_type == 8;
                if has_left || has_right {
                    let connection_point = addv(leader.last_leader_point, dogleg_vector(leader, X_AXIS));
                    let width = mtext_extents.0;
                    let length_gap = width + ctx.landing_gap_size;
                    if length_gap >= 1e-9 {
                        let mtext = ctx.mtext.as_ref().unwrap();
                        let start = mtext.insert;
                        let (start2, up2, cp2) = if ocs.is_none() {
                            ([start[0],start[1]],[ -mtext.text_direction[1], mtext.text_direction[0] ], [connection_point[0],connection_point[1]])
                        } else {
                            let o = ocs.as_ref().unwrap();
                            let s = from_wcs(o, start);
                            let td = from_wcs(o, mtext.text_direction);
                            ([s[0],s[1]], [-td[1], td[0]], { let c=from_wcs(o, connection_point); [c[0],c[1]] })
                        };
                        let is_left = is_point_left_of_line(cp2, start2, [start2[0]+up2[0], start2[1]+up2[1]])?;
                        let is_right = !is_left;
                        let dir = v3(mtext.text_direction).normalize(if is_left { length_gap } else { -length_gap });
                        let line_dir = a3(dir);
                        if (is_left && has_left) || (is_right && has_right) {
                            let a = leader_line_attribs(&layer, &ltype, lineweight, leader_aci, leader_true, None)?;
                            entities.push(make_line_entity(&a, connection_point, addv(connection_point, line_dir)));
                        }
                    }
                }
            } else {
                let has_bottom = bottom_attachment_type == 10;
                let has_top = top_attachment_type == 10;
                if has_bottom || has_top {
                    let mtext = ctx.mtext.as_ref().unwrap();
                    let length = mtext_extents.0;
                    if length >= 1e-9 {
                        let center = leader.last_leader_point;
                        let insert_p = mtext.insert;
                        let line2 = v3(mtext.text_direction).normalize(length/2.0);
                        let start = subv(center, a3(line2));
                        let end = addv(center, a3(line2));
                        let bottom = if ocs.is_none() {
                            is_point_left_of_line([insert_p[0],insert_p[1]],[start[0],start[1]],[end[0],end[1]])?
                        } else {
                            let o = ocs.as_ref().unwrap();
                            let ip = from_wcs(o, insert_p);
                            let s = from_wcs(o, start);
                            let e = from_wcs(o, end);
                            is_point_left_of_line([ip[0],ip[1]],[s[0],s[1]],[e[0],e[1]])?
                        };
                        let top = !bottom;
                        if (bottom && has_bottom) || (top && has_top) {
                            let a = leader_line_attribs(&layer, &ltype, lineweight, leader_aci, leader_true, None)?;
                            entities.push(make_line_entity(&a, start, end));
                        }
                    }
                }
            }
        }
    }

    Ok(entities)
}
