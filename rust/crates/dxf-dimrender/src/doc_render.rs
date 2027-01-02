//! Document level DIMENSION support: factories (`add_*_dim`), `DimStyleOverride`
//! (override dict, DSTYLE commit), `render`, `virtual_entities`, `explode` and
//! `Dimension.audit` on top of a `dxf_doc::Drawing`.

use crate::base::{parse_ucs, Dim, DocInfo, Style, StyleInfo};
use crate::curved::CurvedDimension;
use crate::dim_ordinate::OrdinateDimension;
use crate::dim_radius::RadiusDimension;
use crate::linear::LinearDimension;
use dxf_codec::tag::get_xcode_for;
use dxf_doc::audit::{Auditor, ErrorEntry, UNDEFINED_BLOCK};
use dxf_doc::blkrefs::BlockReferenceCounter;
use dxf_doc::docops;
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, Id, Res};
use dxf_doc::factories::{new_entity, Attribs};
use dxf_doc::layout_core;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{py_err, BLOCK_RECORD, DIMSTYLE, LTYPE, STYLE};
use dxf_entity::explode::transform_entity;
use dxf_math::ucs::Ucs;
use dxf_math::{Matrix44, Ocs, Vec3};
use dxf_tools::render_small::arrows;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const INVALID_DIMSTYLE: i64 = 207;
const ADSK_CONSTRAINTS: &str = "*ADSK_CONSTRAINTS";
const DXF12: &str = "AC1009";
const DXF2007: &str = "AC1021";
const BLOCK_EXCLUSIVE: i64 = 32;
const USER_LOCATION_OVERRIDE: i64 = 128;
const ORDINATE_TYPE: i64 = 64;
const HIDDEN: [&str; 2] = ["handle", "owner"];

pub type Ordered = Vec<(String, Value)>;

const CODE_TO_ATTRIB: &[(i64, &str)] = &[
    (3, "dimpost"), (4, "dimapost"), (5, "dimblk"), (6, "dimblk1"), (7, "dimblk2"), (40, "dimscale"),
    (41, "dimasz"), (42, "dimexo"), (43, "dimdli"), (44, "dimexe"), (45, "dimrnd"), (46, "dimdle"),
    (47, "dimtp"), (48, "dimtm"), (49, "dimfxl"), (50, "dimjogang"), (69, "dimtfill"), (70, "dimtfillclr"),
    (71, "dimtol"), (72, "dimlim"), (73, "dimtih"), (74, "dimtoh"), (75, "dimse1"), (76, "dimse2"),
    (77, "dimtad"), (78, "dimzin"), (79, "dimazin"), (90, "dimarcsym"), (140, "dimtxt"), (141, "dimcen"),
    (142, "dimtsz"), (143, "dimaltf"), (144, "dimlfac"), (145, "dimtvp"), (146, "dimtfac"), (147, "dimgap"),
    (148, "dimaltrnd"), (170, "dimalt"), (171, "dimaltd"), (172, "dimtofl"), (173, "dimsah"), (174, "dimtix"),
    (175, "dimsoxd"), (176, "dimclrd"), (177, "dimclre"), (178, "dimclrt"), (179, "dimadec"), (270, "dimunit"),
    (271, "dimdec"), (272, "dimtdec"), (273, "dimaltu"), (274, "dimalttd"), (275, "dimaunit"), (276, "dimfrac"),
    (277, "dimlunit"), (278, "dimdsep"), (279, "dimtmove"), (280, "dimjust"), (281, "dimsd1"), (282, "dimsd2"),
    (283, "dimtolj"), (284, "dimtzin"), (285, "dimaltz"), (286, "dimalttz"), (287, "dimfit"), (288, "dimupt"),
    (289, "dimatfit"),
];
const CODE_TO_ATTRIB_2: &[(i64, &str)] = &[
    (290, "dimfxlon"), (340, "dimtxsty_handle"), (341, "dimldrblk_handle"), (342, "dimblk_handle"),
    (343, "dimblk1_handle"), (344, "dimblk2_handle"), (345, "dimltype_handle"), (346, "dimltex1_handle"),
    (347, "dimltex2_handle"), (371, "dimlwd"), (372, "dimlwe"),
];

fn attrib_of_code(code: i64) -> Option<&'static str> {
    CODE_TO_ATTRIB.iter().chain(CODE_TO_ATTRIB_2.iter()).find(|(c, _)| *c == code).map(|(_, n)| *n)
}

fn s(v: &str) -> PyVal {
    PyVal::Str(v.to_string())
}

fn named(e: &'static str) -> PyErr {
    PyErr::Named(e)
}

fn update(list: &mut Ordered, key: &str, value: Value) {
    match list.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => list.push((key.to_string(), value)),
    }
}

fn jv3(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    Some(Vec3::from_xyz(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(Value::as_f64).unwrap_or(0.0)))
}

fn pj(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn orthogonal(v: Vec3) -> Vec3 {
    Vec3::from_xyz(-v.y, v.x, v.z)
}

fn rotate_deg(v: Vec3, deg: f64) -> Vec3 {
    let flat = Vec3::from_xyz(v.x, v.y, 0.0);
    let w = Vec3::from_angle(flat.angle() + deg.to_radians(), flat.magnitude());
    Vec3::from_xyz(w.x, w.y, v.z)
}

fn msp_record(doc: &Drawing) -> Res<Id> {
    Ok(doc.tables.get(BLOCK_RECORD, &s("*Model_Space"))?[0])
}

fn ns_get(doc: &Drawing, id: Id, key: &str, default: Value) -> Res<Value> {
    doc.tables.db.alive(id)?.entity.ns.get(key, default).map_err(ns_err)
}

fn set(doc: &mut Drawing, id: Id, key: &str, v: Value) -> Res<()> {
    doc.tables.db.set_ns(id, key, v)
}

fn text_of(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// `DimStyleOverride` of one DIMENSION entity.
pub struct Ov {
    pub dim: Id,
    pub attribs: Ordered,
}

// ---------------------------------------------------------------------
// DSTYLE xdata
// ---------------------------------------------------------------------

fn raw_group(doc: &Drawing, id: Id) -> Res<Option<Vec<(i64, Value)>>> {
    let rec = doc.tables.db.alive(id)?;
    let Some((_, group)) = rec.entity.xdata.iter().find(|(k, _)| k == "ACAD") else {
        return Ok(None);
    };
    Ok(Some(
        group
            .iter()
            .map(|i| {
                let j = i.to_json();
                (j[1].as_i64().unwrap_or(0), j[2].clone())
            })
            .collect(),
    ))
}

/// `get_start_and_end_of_named_list_in_xdata`; `None` = `NotFoundException`.
fn find_list(tags: &[(i64, Value)], name: &str) -> Res<Option<(usize, usize)>> {
    let (mut start, mut end, mut level) = (None, None, 0);
    for i in 0..tags.len() {
        let (code, value) = &tags[i];
        if start.is_none() && *code == 1000 && value.as_str() == Some(name) {
            let next = tags.get(i + 1).ok_or(PyErr::IndexError)?;
            if next.0 == 1002 && next.1.as_str() == Some("{") {
                start = Some(i);
                continue;
            }
        }
        if start.is_some() {
            if *code == 1002 && value.as_str() == Some("{") {
                level += 1;
            } else if *code == 1002 && value.as_str() == Some("}") {
                level -= 1;
            }
            if level == 0 {
                end = Some(i);
                break;
            }
        }
    }
    match (start, end) {
        (None, _) => Ok(None),
        (Some(_), None) => Err(PyErr::DxfStructureError),
        (Some(a), Some(b)) => Ok(Some((a, b + 1))),
    }
}

fn block_name_of(doc: &Drawing, handle: &str) -> Option<String> {
    let id = doc.tables.db.get(handle)?;
    doc.tables.db.alive(id).ok()?.entity.ns.get("name", Value::Null).ok()?.as_str().map(String::from)
}

fn handles_to_names(doc: &Drawing, data: &Ordered) -> Ordered {
    let mut data = data.clone();
    let pop = |data: &mut Ordered, key: &str| -> Option<Value> {
        let pos = data.iter().position(|(k, _)| k == key)?;
        Some(data.remove(pos).1)
    };
    for attr in ["dimblk", "dimblk1", "dimblk2", "dimldrblk"] {
        let Some(v) = pop(&mut data, &format!("{attr}_handle")) else { continue };
        let handle = text_of(&v);
        if handle.is_empty() {
            continue;
        }
        if handle == "0" {
            update(&mut data, attr, json!(""));
            continue;
        }
        let Some(mut name) = block_name_of(doc, &handle) else { continue };
        if let Some(rest) = name.strip_prefix('_') {
            if arrows::is_acad_arrow(rest) {
                name = rest.to_string();
            }
        }
        update(&mut data, attr, json!(name));
    }
    if let Some(v) = pop(&mut data, "dimtxsty_handle") {
        let handle = text_of(&v);
        if !handle.is_empty() {
            if let Some(name) = block_name_of(doc, &handle) {
                update(&mut data, "dimtxsty", json!(name));
            }
        }
    }
    for attr in ["dimltype", "dimltex1", "dimltex2"] {
        let Some(v) = pop(&mut data, &format!("{attr}_handle")) else { continue };
        let handle = text_of(&v);
        if handle.is_empty() {
            continue;
        }
        if let Some(name) = block_name_of(doc, &handle) {
            update(&mut data, attr, json!(name));
        }
    }
    data
}

/// `Dimension.get_acad_dstyle`
pub fn get_acad_dstyle(doc: &Drawing, id: Id) -> Res<Ordered> {
    let Some(tags) = raw_group(doc, id)? else { return Ok(vec![]) };
    let Some((start, end)) = find_list(&tags, "DSTYLE")? else { return Ok(vec![]) };
    let mut attribs: Ordered = vec![];
    for pair in tags[start..end].chunks_exact(2) {
        let Some(code) = pair[0].1.as_i64() else { continue };
        if let Some(name) = attrib_of_code(code) {
            update(&mut attribs, name, pair[1].1.clone());
        }
    }
    Ok(handles_to_names(doc, &attribs))
}

fn block_handle(doc: &Drawing, name: &str) -> Res<String> {
    let record = doc.blocks.getitem(&doc.tables, &s(name))?.ok_or(PyErr::DxfKeyError)?;
    doc.tables.db.handle_of(record)?.ok_or(PyErr::Unsupported)
}

fn names_to_handles(doc: &mut Drawing, data: &Ordered) -> Res<Ordered> {
    let mut data = data.clone();
    let pop = |data: &mut Ordered, key: &str| -> Option<Value> {
        let pos = data.iter().position(|(k, _)| k == key)?;
        Some(data.remove(pos).1)
    };
    if doc.version.as_str() > DXF12 {
        for attr in ["dimblk", "dimblk1", "dimblk2", "dimldrblk"] {
            let Some(v) = pop(&mut data, attr) else { continue };
            let name = v.as_str().ok_or(PyErr::AttributeError)?.to_string();
            let handle = if arrows::contains(&name) {
                let block = doc.arrow_create_block(&name)?;
                if block == "_CLOSEDFILLED" {
                    "0".to_string()
                } else {
                    block_handle(doc, &block)?
                }
            } else {
                block_handle(doc, &name)?
            };
            data.push((format!("{attr}_handle"), json!(handle)));
        }
        if let Some(v) = pop(&mut data, "dimtxsty") {
            let name = v.as_str().ok_or(PyErr::AttributeError)?.to_string();
            let style = doc.tables.get(STYLE, &s(&name))?[0];
            let handle = doc.tables.db.handle_of(style)?.ok_or(PyErr::Unsupported)?;
            data.push(("dimtxsty_handle".into(), json!(handle)));
        }
    }
    if doc.version.as_str() >= DXF2007 {
        for attr in ["dimltype", "dimltex1", "dimltex2"] {
            let Some(v) = pop(&mut data, attr) else { continue };
            let name = v.as_str().ok_or(PyErr::AttributeError)?.to_string();
            let Ok(found) = doc.tables.get(LTYPE, &s(&name)) else { continue };
            let handle = doc.tables.db.handle_of(found[0])?.ok_or(PyErr::Unsupported)?;
            data.push((format!("{attr}_handle"), json!(handle)));
        }
    }
    Ok(data)
}

fn cast_tag(code: i32, v: Value) -> Value {
    match code {
        1040 => v.as_f64().map(|f| json!(f)).unwrap_or(v),
        1070 => v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).map(|i| json!(i)).unwrap_or(v),
        _ => v,
    }
}

fn triple(code: i64, v: Value) -> Value {
    json!(["tag", code, v])
}

/// `Dimension.set_acad_dstyle`
fn commit(doc: &mut Drawing, ov: &Ov) -> Res<()> {
    let data = names_to_handles(doc, &ov.attribs)?;
    let first = *doc.tables.iter_entries(DIMSTYLE).first().ok_or(PyErr::Unsupported)?;
    let schema = doc.tables.db.alive(first)?.entity.ns.schema_clone();
    let mut tags: Vec<(i64, Value)> = vec![];
    for (key, value) in data {
        let Some(def) = schema.get(&key) else { continue };
        if def.code <= 0 || def.dxfversion.as_str() > doc.version.as_str() {
            continue;
        }
        tags.push((1070, json!(def.code)));
        if def.code == 5 {
            tags.push((1000, value));
        } else {
            let x = get_xcode_for(def.code);
            tags.push((x as i64, cast_tag(x, value)));
        }
    }
    if tags.is_empty() {
        return Ok(());
    }
    let mut keep: Vec<(i64, Value)> = vec![];
    if let Some(group) = raw_group(doc, ov.dim)? {
        keep = group;
        if let Some((a, b)) = find_list(&keep, "DSTYLE")? {
            keep.drain(a..b);
        }
        keep.remove(0);
    }
    keep.push((1000, json!("DSTYLE")));
    keep.push((1002, json!("{")));
    keep.extend(tags);
    keep.push((1002, json!("}")));
    let triples: Vec<Value> = keep.into_iter().map(|(c, v)| triple(c, v)).collect();
    docops::set_xdata(doc, ov.dim, "ACAD", &Value::Array(triples))
}

// ---------------------------------------------------------------------
// DimStyleOverride
// ---------------------------------------------------------------------

fn make_ov(doc: &Drawing, id: Id, over: Ordered) -> Res<Ov> {
    let name = text_of(&ns_get(doc, id, "dimstyle", json!("STANDARD"))?);
    doc.tables.get(DIMSTYLE, &s(&name))?;
    let mut attribs = get_acad_dstyle(doc, id)?;
    for (k, v) in over {
        update(&mut attribs, &k, v);
    }
    Ok(Ov { dim: id, attribs })
}

fn dimstyle_id(doc: &Drawing, dim: Id) -> Res<Id> {
    let name = text_of(&ns_get(doc, dim, "dimstyle", json!("STANDARD"))?);
    Ok(doc.tables.get(DIMSTYLE, &s(&name))?[0])
}

fn ov_get(doc: &Drawing, ov: &Ov, key: &str) -> Res<Value> {
    if let Some((_, v)) = ov.attribs.iter().find(|(k, _)| k == key) {
        return Ok(v.clone());
    }
    let style = dimstyle_id(doc, ov.dim)?;
    Ok(ns_get(doc, style, key, Value::Null).unwrap_or(Value::Null))
}

fn dimtype_masked(doc: &Drawing, id: Id) -> Res<i64> {
    Ok(ns_get(doc, id, "dimtype", json!(0))?.as_i64().unwrap_or(0) & 15)
}

fn user_location_override(doc: &mut Drawing, ov: &mut Ov, location: Vec3) -> Res<()> {
    let flags = ns_get(doc, ov.dim, "dimtype", json!(0))?.as_i64().unwrap_or(0);
    set(doc, ov.dim, "dimtype", json!(flags | USER_LOCATION_OVERRIDE))?;
    update(&mut ov.attribs, "user_location", pj(location));
    Ok(())
}

fn set_location(doc: &mut Drawing, ov: &mut Ov, location: Vec3, leader: bool, relative: bool) -> Res<()> {
    user_location_override(doc, ov, location)?;
    let t = dimtype_masked(doc, ov.dim)?;
    if t < 2 || t == 2 || t == 5 || t == 8 {
        update(&mut ov.attribs, "dimtmove", json!(if leader { 1 } else { 2 }));
        update(&mut ov.attribs, "relative_user_location", json!(relative));
    }
    Ok(())
}

fn set_arrows(ov: &mut Ov, args: &Value) {
    let a = &mut ov.attribs;
    if let Some(size) = args.get("size").and_then(Value::as_f64) {
        update(a, "dimasz", json!(size));
    }
    for (arg, attr, sah) in [("blk", "dimblk", 0), ("blk1", "dimblk1", 1), ("blk2", "dimblk2", 1)] {
        if let Some(name) = args.get(arg).filter(|v| !v.is_null()) {
            update(a, attr, name.clone());
            update(a, "dimsah", json!(sah));
            update(a, "dimtsz", json!(0.0));
        }
    }
    if let Some(name) = args.get("ldrblk").filter(|v| !v.is_null()) {
        update(a, "dimldrblk", name.clone());
    }
}

// ---------------------------------------------------------------------
// rendering
// ---------------------------------------------------------------------

fn doc_info(doc: &Drawing) -> Res<DocInfo> {
    let mut styles = vec![];
    for id in doc.tables.iter_entries(STYLE) {
        let ns = &doc.tables.db.alive(id)?.entity.ns;
        let num = |k: &str, d: f64| ns.get(k, Value::Null).ok().and_then(|v| v.as_f64()).unwrap_or(d);
        styles.push(StyleInfo {
            name: text_of(&ns.attr("name").map_err(ns_err)?),
            height: Some(num("height", 0.0)),
            width: Some(num("width", 1.0)),
        });
    }
    Ok(DocInfo { dxfversion: doc.version.clone(), styles, blocks: doc.blocks.block_names(&doc.tables) })
}

enum Rend {
    L(Box<LinearDimension>),
    C(Box<CurvedDimension>),
    R(Box<RadiusDimension>),
    O(Box<OrdinateDimension>),
}

impl Rend {
    fn run(&mut self) -> Result<(), &'static str> {
        match self {
            Rend::L(d) => d.render().and_then(|_| d.finalize()),
            Rend::C(d) => d.render().and_then(|_| d.finalize()),
            Rend::R(d) => d.render().and_then(|_| d.finalize()),
            Rend::O(d) => d.render().and_then(|_| d.finalize()),
        }
    }

    fn base(&self) -> &crate::base::Base {
        match self {
            Rend::L(d) => &d.b,
            Rend::C(d) => &d.b,
            Rend::R(d) => &d.b,
            Rend::O(d) => &d.b,
        }
    }

    fn dimension(&self) -> Value {
        let r = match self {
            Rend::L(d) => d.result(),
            Rend::C(d) => d.result(),
            Rend::R(d) => d.result(),
            Rend::O(d) => d.result(),
        };
        r["dimension"].clone()
    }
}

fn build_renderer(doc: &Drawing, ov: &Ov, ucs: Option<Ucs>) -> Res<Rend> {
    let id = ov.dim;
    let dxftype = doc.tables.db.alive(id)?.entity.dxftype.clone();
    let raw = ns_get(doc, id, "dimtype", json!(0))?.as_i64().unwrap_or(0);
    let masked = raw & 15;
    if dxftype == "LARGE_RADIAL_DIMENSION" {
        return Err(named("NotImplementedError"));
    }
    let arc = dxftype == "ARC_DIMENSION";
    if !arc && !(0..=6).contains(&masked) {
        return Err(PyErr::DxfValueError);
    }
    let style_id = dimstyle_id(doc, id)?;
    let base: Map<String, Value> = doc.tables.db.alive(style_id)?.entity.ns.ordered_items().into_iter().collect();
    let style = Style { over: ov.attribs.iter().cloned().collect(), base };
    let get = |k: &str| ns_get(doc, id, k, Value::Null);
    let mut obj = Map::new();
    obj.insert("layer".into(), doc.tables.db.alive(id)?.entity.ns.attr("layer").map_err(ns_err)?);
    obj.insert("color".into(), doc.tables.db.alive(id)?.entity.ns.attr("color").map_err(ns_err)?);
    obj.insert("text".into(), get("text")?);
    for k in ["defpoint", "defpoint2", "defpoint3", "defpoint4", "defpoint5", "angle", "oblique_angle", "text_rotation"] {
        obj.insert(k.into(), get(k).unwrap_or(Value::Null));
    }
    obj.insert("is_arc".into(), json!(arc));
    let mut dim = Dim::from_json(&Value::Object(obj));
    dim.dimtype = if masked == 6 && !arc { raw } else { masked };
    let info = doc_info(doc)?;
    let present = ["defpoint", "defpoint2", "defpoint3"]
        .map(|k| doc.tables.db.alive(id).map(|r| r.entity.ns.hasattr(k)).unwrap_or(false));
    let hd = get("horizontal_direction")?.as_f64().unwrap_or(0.0);
    let rend = if arc {
        Rend::C(Box::new(CurvedDimension::new(info, dim, ucs, style).map_err(named)?))
    } else {
        match masked {
            0 | 1 => Rend::L(Box::new(LinearDimension::new(info, dim, ucs, style).map_err(named)?)),
            2 | 5 => Rend::C(Box::new(CurvedDimension::new(info, dim, ucs, style).map_err(named)?)),
            3 | 4 => Rend::R(Box::new(RadiusDimension::new(info, dim, ucs, style, masked == 3).map_err(named)?)),
            _ => Rend::O(Box::new(OrdinateDimension::new(info, dim, ucs, style, present, hd).map_err(named)?)),
        }
    };
    Ok(rend)
}

fn write_geometry(doc: &mut Drawing, record: Id, entities: &[Value]) -> Res<()> {
    for e in entities {
        let ty = e["type"].as_str().unwrap_or("");
        let mut attribs: Attribs = vec![];
        let mut text = None;
        for (k, v) in e["attribs"].as_object().cloned().unwrap_or_default() {
            if ty == "MTEXT" && k == "text" {
                text = v.as_str().map(String::from);
                continue;
            }
            attribs.push((k, PyVal::from_json(&v)?));
        }
        if ty == "INSERT" {
            let name = attribs.iter().find(|(k, _)| k == "name").and_then(|(_, v)| if let PyVal::Str(n) = v { Some(n.clone()) } else { None });
            if let Some(n) = name {
                let arrow = arrows::arrow_name(&n);
                if arrow != n || arrows::is_ezdxf_arrow(&n) {
                    doc.arrow_create_block(&arrow)?;
                }
            }
        }
        let id = new_entity(&mut doc.tables.db, record, ty, &attribs)?;
        if let Some(t) = text {
            doc.tables.db.alive_mut(id)?.extra.text = Some(t.replace('\r', "").replace('\n', "\\P"));
        }
    }
    Ok(())
}

fn render(doc: &mut Drawing, ov: &mut Ov, ucs: Option<Ucs>) -> Res<()> {
    let mut rend = build_renderer(doc, ov, ucs)?;
    let record = doc.blocks.new_anonymous_block(&mut doc.tables, "D", &PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]))?;
    let name = ns_get(doc, record, "name", Value::Null)?;
    set(doc, ov.dim, "geometry", name)?;
    rend.run().map_err(named)?;
    write_geometry(doc, record, &rend.base().geometry.entities)?;
    if let Some(dimension) = rend.dimension().as_object() {
        let non_arc_curved = matches!(rend, Rend::C(_)) && ns_get(doc, ov.dim, "dimtype", json!(0))?.as_i64().unwrap_or(0) & 15 != 8;
        for (k, v) in dimension {
            if k == "defpoint5" && v.is_null() && non_arc_curved {
                let p = rend.base().geometry.to_wcs(Vec3::new());
                set(doc, ov.dim, k, pj(p))?;
                continue;
            }
            if !v.is_null() {
                set(doc, ov.dim, k, v.clone())?;
            }
        }
    }
    let remaining = &rend.base().style.over;
    ov.attribs.retain(|(k, _)| remaining.contains_key(k));
    if !ov.attribs.is_empty() {
        commit(doc, ov)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------
// dump helpers
// ---------------------------------------------------------------------

fn dump(doc: &Drawing, id: Id) -> Res<Value> {
    let rec = doc.tables.db.alive(id)?;
    let mut attribs = Map::new();
    for (k, v) in rec.entity.ns.ordered_items() {
        if !HIDDEN.contains(&k.as_str()) {
            attribs.insert(k, v);
        }
    }
    if rec.entity.dxftype == "MTEXT" {
        attribs.insert("text".into(), json!(rec.extra.text.clone().unwrap_or_default()));
    }
    Ok(json!({"type": rec.entity.dxftype, "attribs": attribs}))
}

fn dump_all(doc: &Drawing, ids: &[Id]) -> Res<Value> {
    Ok(Value::Array(ids.iter().map(|&i| dump(doc, i)).collect::<Res<Vec<_>>>()?))
}

fn geometry_record(doc: &Drawing, dim: Id) -> Res<Option<Id>> {
    let name = text_of(&ns_get(doc, dim, "geometry", json!("*"))?);
    doc.blocks.get(&doc.tables, &s(&name))
}

// ---------------------------------------------------------------------
// virtual entities / explode
// ---------------------------------------------------------------------

fn point(doc: &Drawing, id: Id, key: &str) -> Res<Option<Vec3>> {
    Ok(ns_get(doc, id, key, Value::Null)?.as_array().and(jv3(&ns_get(doc, id, key, Value::Null)?)))
}

fn with_z(v: Vec3, z: f64) -> Vec3 {
    Vec3::from_xyz(v.x, v.y, z)
}

fn ocs_to_wcs(doc: &mut Drawing, copy: Id, ocs: &Ocs, elevation: f64) -> Res<()> {
    let ty = doc.tables.db.alive(copy)?.entity.dxftype.clone();
    let req = |doc: &Drawing, key: &str| -> Res<Vec3> { point(doc, copy, key)?.ok_or(PyErr::DxfValueError) };
    match ty.as_str() {
        "LINE" => {
            for key in ["start", "end"] {
                let p = ocs.to_wcs(with_z(req(doc, key)?, elevation));
                set(doc, copy, key, pj(p))?;
            }
        }
        "MTEXT" => {
            let has_rotation = doc.tables.db.alive(copy)?.entity.ns.hasattr("rotation");
            if has_rotation {
                if !doc.tables.db.alive(copy)?.entity.ns.hasattr("text_direction") {
                    let ext = point(doc, copy, "extrusion")?.unwrap_or(Vec3::from_xyz(0.0, 0.0, 1.0));
                    let rotation = ns_get(doc, copy, "rotation", Value::Null)?.as_f64().unwrap_or(0.0);
                    let dir = Ocs::new(ext).to_wcs(Vec3::from_deg_angle(rotation, 1.0));
                    set(doc, copy, "text_direction", pj(dir))?;
                }
                doc.tables.db.alive_mut(copy)?.entity.ns.discard("rotation");
            }
            set(doc, copy, "extrusion", pj(ocs.uz()))?;
            let dir = doc.tables.db.alive(copy)?.entity.ns.attr("text_direction").map_err(ns_err)?;
            let dir = jv3(&dir).ok_or(PyErr::TypeError)?;
            set(doc, copy, "text_direction", pj(ocs.to_wcs(dir)))?;
            let insert = ocs.to_wcs(with_z(req(doc, "insert")?, elevation));
            set(doc, copy, "insert", pj(insert))?;
        }
        "POINT" => {
            let p = ocs.to_wcs(with_z(req(doc, "location")?, elevation));
            set(doc, copy, "location", pj(p))?;
        }
        _ => {
            set(doc, copy, "extrusion", pj(ocs.uz()))?;
            let has = |doc: &Drawing, k: &str| doc.tables.db.alive(copy).map(|r| r.entity.ns.hasattr(k)).unwrap_or(false);
            if has(doc, "insert") {
                let p = req(doc, "insert")?;
                set(doc, copy, "insert", pj(with_z(p, elevation)))?;
            } else if has(doc, "center") {
                let p = req(doc, "center")?;
                set(doc, copy, "center", pj(with_z(p, elevation)))?;
            } else if ty == "SOLID" {
                for key in ["vtx0", "vtx1", "vtx2", "vtx3"] {
                    let p = point(doc, copy, key)?.unwrap_or(Vec3::new());
                    set(doc, copy, key, pj(with_z(p, elevation)))?;
                }
            }
        }
    }
    Ok(())
}

fn translate(doc: &mut Drawing, copy: Id, m: &Matrix44) -> Res<()> {
    dxf_doc::entity_json::transform_entity(&mut doc.tables.db, copy, m).map_err(|e| e)
}

/// Render a DIMENSION/ARC_DIMENSION entity in place (creates its geometry block).
pub fn render_dimension(doc: &mut Drawing, dim: Id) -> Res<()> {
    let mut ov = Ov { dim, attribs: vec![] };
    render(doc, &mut ov, None)
}

fn virtual_entities(doc: &mut Drawing, dim: Id) -> Res<Vec<Id>> {
    let extrusion = doc.tables.db.alive(dim)?.entity.ns.attr("extrusion").map_err(ns_err)?;
    let ocs = Ocs::new(jv3(&extrusion).ok_or(PyErr::TypeError)?);
    // `Dimension.__virtual_entities__` calls `_get_text_midpoint()`, which
    // raises DXFStructureError for an unrendered DIMENSION before touching the
    // geometry block or insert.
    let elevation = point(doc, dim, "text_midpoint")?.ok_or(PyErr::DxfStructureError)?.z;
    let m = match point(doc, dim, "insert")? {
        Some(p) if !p.is_null() => {
            let w = ocs.to_wcs(p);
            Some(Matrix44::translate(w.x, w.y, w.z))
        }
        _ => None,
    };
    let content = match geometry_record(doc, dim)? {
        Some(record) => layout_core::entities(&doc.tables.db, record),
        None => vec![],
    };
    let mut out = vec![];
    for entity in content {
        let copy = layout_core::copy_entity(&mut doc.tables.db, entity)?;
        if ocs.transform {
            ocs_to_wcs(doc, copy, &ocs, elevation)?;
        }
        if let Some(m) = &m {
            translate(doc, copy, m)?;
        }
        out.push(copy);
    }
    Ok(out)
}

fn explode(doc: &mut Drawing, dim: Id) -> Res<()> {
    let target = layout_core::get_layout(&doc.tables.db, dim)?.ok_or(PyErr::DxfStructureError)?;
    for part in virtual_entities(doc, dim)? {
        layout_core::add_entity(&mut doc.tables.db, target, part)?;
    }
    layout_core::delete_entity(&mut doc.tables.db, target, dim)
}

// ---------------------------------------------------------------------
// audit
// ---------------------------------------------------------------------

fn audit(doc: &mut Drawing) -> Res<Value> {
    let mut auditor = Auditor::new(doc)?;
    auditor.run(doc)?;
    let ids: Vec<Id> = doc.tables.db.items().map(|(_, id)| id).collect();
    for id in ids {
        if doc.tables.db.alive(id)?.entity.dxftype != "DIMENSION" {
            continue;
        }
        let ns = &doc.tables.db.alive(id)?.entity.ns;
        let constraint = text_of(&ns.attr("layer").map_err(ns_err)?) == ADSK_CONSTRAINTS && !ns.hasattr("geometry");
        let geometry = text_of(&ns.get("geometry", json!("*")).map_err(ns_err)?);
        if !constraint && !doc.blocks.contains(&doc.tables, &s(&geometry))? {
            auditor.fixes.push(ErrorEntry { code: UNDEFINED_BLOCK, message: "Removed DIMENSION without valid geometry block.".into(), entity: Some(id) });
            auditor.trash(&mut doc.tables, id);
            continue;
        }
        let style = text_of(&ns.get("dimstyle", json!("Standard")).map_err(ns_err)?);
        if !doc.tables.has(DIMSTYLE, &s(&style))? {
            auditor.fixes.push(ErrorEntry { code: INVALID_DIMSTYLE, message: format!("Replaced invalid DIMSTYLE '{style}' by 'Standard'."), entity: Some(id) });
            doc.tables.db.alive_mut(id)?.entity.ns.discard("dimstyle");
        }
    }
    auditor.empty_trashcan(&mut doc.tables);
    Ok(json!({"fixes": auditor.fixes.len(), "errors": auditor.errors.len()}))
}

// ---------------------------------------------------------------------
// factories
// ---------------------------------------------------------------------

fn arg_f(args: &Value, k: &str) -> Option<f64> {
    args.get(k).and_then(Value::as_f64)
}

fn arg_p(args: &Value, k: &str) -> Res<Option<Vec3>> {
    match args.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => jv3(v).map(Some).ok_or(PyErr::TypeError),
    }
}

fn req_p(args: &Value, k: &str) -> Res<Vec3> {
    arg_p(args, k)?.ok_or(PyErr::TypeError)
}

fn arg_text(args: &Value) -> String {
    match args.get("text") {
        None | Some(Value::Null) => "<>".into(),
        Some(Value::String(t)) => t.clone(),
        Some(v) => v.to_string(),
    }
}

fn pairs(v: Option<&Value>) -> Ordered {
    match v {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.clone())))
            .collect(),
        Some(Value::Object(m)) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => vec![],
    }
}

fn safe_dimstyle(doc: &Drawing, args: &Value, default: &str) -> Res<String> {
    let name = args.get("dimstyle").and_then(Value::as_str).unwrap_or(default);
    Ok(if doc.tables.has(DIMSTYLE, &s(name))? { name.to_string() } else { "Standard".to_string() })
}

fn new_dim(doc: &mut Drawing, ty: &str, dimtype: i64) -> Res<Id> {
    let msp = msp_record(doc)?;
    new_entity(&mut doc.tables.db, msp, ty, &vec![("dimtype".to_string(), PyVal::Int(dimtype))])
}

fn set_all(doc: &mut Drawing, id: Id, list: Vec<(&str, Value)>) -> Res<()> {
    for (k, v) in list {
        set(doc, id, k, v)?;
    }
    Ok(())
}

struct LinearArgs {
    base: Vec3,
    p1: Vec3,
    p2: Vec3,
    angle: f64,
}

fn linear(doc: &mut Drawing, args: &Value, a: LinearArgs, location: Option<Vec3>) -> Res<Ov> {
    let id = new_dim(doc, "DIMENSION", BLOCK_EXCLUSIVE)?;
    let mut list = vec![
        ("dimstyle", json!(safe_dimstyle(doc, args, "EZDXF")?)),
        ("defpoint", pj(a.base)),
        ("text", json!(arg_text(args))),
        ("defpoint2", pj(a.p1)),
        ("defpoint3", pj(a.p2)),
        ("angle", json!(a.angle)),
    ];
    if let Some(r) = arg_f(args, "text_rotation") {
        list.push(("text_rotation", json!(r)));
    }
    set_all(doc, id, list)?;
    let mut ov = make_ov(doc, id, pairs(args.get("override")))?;
    if let Some(loc) = location {
        set_location(doc, &mut ov, loc, false, false)?;
    }
    Ok(ov)
}

fn add_dim(doc: &mut Drawing, method: &str, args: &Value) -> Res<Ov> {
    let over = pairs(args.get("override"));
    let location = arg_p(args, "location")?;
    match method {
        "add_linear_dim" => {
            let a = LinearArgs { base: req_p(args, "base")?, p1: req_p(args, "p1")?, p2: req_p(args, "p2")?, angle: arg_f(args, "angle").unwrap_or(0.0) };
            linear(doc, args, a, location)
        }
        "add_aligned_dim" => {
            let p1 = req_p(args, "p1")?;
            let p2 = req_p(args, "p2")?;
            let distance = arg_f(args, "distance").ok_or(PyErr::TypeError)?;
            let direction = p2.sub(p1);
            let base = orthogonal(direction).normalize(distance).add(p1);
            linear(doc, args, LinearArgs { base, p1, p2, angle: direction.angle_deg() }, location)
        }
        "add_angular_dim_2l" | "add_angular_dim_3p" | "add_arc_dim_3p" => {
            let (ty, dimtype) = match method {
                "add_angular_dim_2l" => ("DIMENSION", 2),
                "add_angular_dim_3p" => ("DIMENSION", 5),
                _ => ("ARC_DIMENSION", 8),
            };
            let mut points: Vec<(&str, Value)> = vec![];
            if method == "add_angular_dim_2l" {
                let line = |k: &str| -> Res<(Vec3, Vec3)> {
                    let l = args.get(k).and_then(Value::as_array).ok_or(PyErr::TypeError)?;
                    let get = |i: usize| l.get(i).and_then(jv3).ok_or(PyErr::TypeError);
                    Ok((get(0)?, get(1)?))
                };
                let (l1, l2) = (line("line1")?, line("line2")?);
                let base = req_p(args, "base")?;
                points = vec![("defpoint2", pj(l1.0)), ("defpoint3", pj(l1.1)), ("defpoint4", pj(l2.0)), ("defpoint", pj(l2.1)), ("defpoint5", pj(base))];
            }
            let (base, p1, p2, center) = if method == "add_angular_dim_2l" {
                (Vec3::new(), Vec3::new(), Vec3::new(), Vec3::new())
            } else {
                (req_p(args, "base")?, req_p(args, "p1")?, req_p(args, "p2")?, req_p(args, "center")?)
            };
            let id = new_dim(doc, ty, dimtype | BLOCK_EXCLUSIVE)?;
            let mut list = vec![("dimstyle", json!(safe_dimstyle(doc, args, "EZ_CURVED")?)), ("text", json!(arg_text(args)))];
            if method == "add_angular_dim_2l" {
                list.extend(points);
            } else {
                list.extend([("defpoint", pj(base)), ("defpoint2", pj(p1)), ("defpoint3", pj(p2)), ("defpoint4", pj(center))]);
            }
            if method == "add_arc_dim_3p" {
                list.extend([
                    ("start_angle", json!(0.0)),
                    ("end_angle", json!(0.0)),
                    ("is_partial", json!(0)),
                    ("has_leader", json!(0)),
                    ("leader_point1", pj(Vec3::new())),
                    ("leader_point2", pj(Vec3::new())),
                ]);
            }
            if let Some(r) = arg_f(args, "text_rotation") {
                list.push(("text_rotation", json!(r)));
            }
            set_all(doc, id, list)?;
            let mut ov = make_ov(doc, id, over)?;
            if let Some(loc) = location {
                user_location_override(doc, &mut ov, loc)?;
            }
            Ok(ov)
        }
        "add_radius_dim" | "add_diameter_dim" => {
            let diameter = method == "add_diameter_dim";
            let id = new_dim(doc, "DIMENSION", (if diameter { 3 } else { 4 }) | BLOCK_EXCLUSIVE)?;
            let center = req_p(args, "center")?;
            let mpoint = arg_p(args, "mpoint")?;
            let radius = arg_f(args, "radius");
            let angle = arg_f(args, "angle");
            let (def, def4) = if let Some(loc) = location {
                let radius = radius.ok_or(PyErr::ValueError)?;
                if diameter {
                    let vec = center.sub(loc).normalize(radius);
                    (center.add(vec), center.sub(vec))
                } else {
                    (center, center.add(loc.sub(center).normalize(radius)))
                }
            } else {
                match mpoint {
                    Some(m) if diameter => {
                        let vec = m.sub(center);
                        (center.add(vec), center.sub(vec))
                    }
                    Some(m) => (center, m),
                    None => {
                        let angle = angle.ok_or(PyErr::ValueError)?;
                        let radius = radius.ok_or(PyErr::ValueError)?;
                        let vec = Vec3::from_deg_angle(angle, radius);
                        if diameter {
                            (center.add(vec), center.sub(vec))
                        } else {
                            (center, center.add(vec))
                        }
                    }
                }
            };
            set_all(
                doc,
                id,
                vec![("dimstyle", json!(safe_dimstyle(doc, args, "EZ_RADIUS")?)), ("defpoint", pj(def)), ("defpoint4", pj(def4)), ("text", json!(arg_text(args)))],
            )?;
            let mut ov = make_ov(doc, id, over)?;
            if let Some(loc) = location {
                user_location_override(doc, &mut ov, loc)?;
            }
            Ok(ov)
        }
        "add_ordinate_dim" => {
            let dtype = args.get("dtype").and_then(Value::as_i64).ok_or(PyErr::TypeError)?;
            if dtype != 0 && dtype != 1 {
                return Err(PyErr::DxfValueError);
            }
            let id = new_dim(doc, "DIMENSION", 6 | BLOCK_EXCLUSIVE | (ORDINATE_TYPE * dtype))?;
            let origin = arg_p(args, "origin")?.unwrap_or(Vec3::new());
            let feature = req_p(args, "feature_location")?;
            let end = feature.add(req_p(args, "offset")?);
            let rotation = arg_f(args, "rotation").unwrap_or(0.0);
            let mut list = vec![("dimstyle", json!(safe_dimstyle(doc, args, "EZDXF")?)), ("defpoint", pj(origin))];
            if rotation != 0.0 {
                list.push(("horizontal_direction", json!(-rotation)));
            }
            list.push(("defpoint2", pj(origin.add(rotate_deg(feature.sub(origin), rotation)))));
            list.push(("defpoint3", pj(rotate_deg(end, rotation))));
            list.push(("text", json!(arg_text(args))));
            set_all(doc, id, list)?;
            make_ov(doc, id, over)
        }
        _ => Err(PyErr::AttributeError),
    }
}

/// Facade entry: `add_*_dim` followed by `DimStyleOverride.render()`. `attribs`
/// (layer, color, ...) are applied like oracle `dxfattribs`, before rendering.
/// The DIMENSION is created in model space; the caller moves it.
pub fn add_and_render(doc: &mut Drawing, method: &str, args: &Value, attribs: Vec<(String, Value)>) -> Res<Id> {
    let mut ov = add_dim(doc, method, args)?;
    for (k, v) in attribs {
        set(doc, ov.dim, &k, v)?;
    }
    render(doc, &mut ov, None)?;
    Ok(ov.dim)
}

// ---------------------------------------------------------------------
// op-script runner
// ---------------------------------------------------------------------

fn make_ucs(spec: &Value) -> Res<Option<Ucs>> {
    if spec.is_null() {
        return Ok(None);
    }
    let origin = spec.get("origin").and_then(jv3).unwrap_or(Vec3::new());
    let ucs = Ucs::new(origin, None, None, None).map_err(|e| named(e.name()))?;
    match spec.get("rotate_local_x_deg").and_then(Value::as_f64) {
        Some(deg) => ucs.rotate_local_x(deg.to_radians()).map(Some).map_err(|e| named(e.name())),
        None => Ok(Some(ucs)),
    }
}

fn norm(v: Value) -> Value {
    match v {
        Value::Array(items) => Value::Array(items.into_iter().map(norm).collect()),
        Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, norm(v))).collect()),
        Value::Number(n) => json!(n.as_f64()),
        other => other,
    }
}

fn type_counts(doc: &Drawing, ids: &[Id]) -> Res<Value> {
    let mut out = Map::new();
    for &id in ids {
        let ty = doc.tables.db.alive(id)?.entity.dxftype.clone();
        let n = out.get(&ty).and_then(Value::as_i64).unwrap_or(0);
        out.insert(ty, json!(n + 1));
    }
    Ok(Value::Object(out))
}

fn step(doc: &mut Drawing, names: &mut HashMap<String, Ov>, st: &Value) -> Res<Value> {
    let key = |k: &str| st.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let op = key("op");
    if op == "add_dim" {
        let ov = add_dim(doc, &key("method"), st.get("args").unwrap_or(&Value::Null))?;
        names.insert(key("as"), ov);
        return Ok(Value::Null);
    }
    if op == "msp" {
        let ids = layout_core::entities(&doc.tables.db, msp_record(doc)?);
        return dump_all(doc, &ids);
    }
    if op == "audit" {
        return audit(doc);
    }
    let name = key("ref");
    let full = st.get("full").and_then(Value::as_bool).unwrap_or(false);
    let ov = names.get_mut(&name).ok_or(PyErr::KeyError)?;
    let dim = ov.dim;
    let keys: Vec<String> = st.get("keys").and_then(Value::as_array).map(|a| a.iter().filter_map(|k| k.as_str().map(String::from)).collect()).unwrap_or_default();
    match op.as_str() {
        "render" => {
            render(doc, ov, make_ucs(st.get("ucs").unwrap_or(&Value::Null))?)?;
            Ok(Value::Null)
        }
        "explode" => {
            explode(doc, dim)?;
            Ok(Value::Null)
        }
        "dim" => {
            let mut out = Map::new();
            for k in keys {
                out.insert(k.clone(), ns_get(doc, dim, &k, Value::Null)?);
            }
            Ok(Value::Object(out))
        }
        "dim_all" => Ok(dump(doc, dim)?["attribs"].clone()),
        "geometry" => {
            let record = geometry_record(doc, dim)?.ok_or(PyErr::TypeError)?;
            let ids = layout_core::entities(&doc.tables.db, record);
            if full { dump_all(doc, &ids) } else { type_counts(doc, &ids) }
        }
        "geometry_exists" => {
            let name = text_of(&ns_get(doc, dim, "geometry", Value::Null)?);
            Ok(json!(doc.blocks.contains(&doc.tables, &s(&name))?))
        }
        "virtual" => {
            let ids = virtual_entities(doc, dim)?;
            if full { dump_all(doc, &ids) } else { Ok(json!(ids.len())) }
        }
        "alive" => Ok(json!(doc.tables.db.records[dim].entity.alive)),
        "by_name" => {
            let name = text_of(&ns_get(doc, dim, "geometry", Value::Null)?);
            Ok(json!(BlockReferenceCounter::new(doc).by_name(&doc.tables, &name)))
        }
        "xdata" => {
            let rec = doc.tables.db.alive(dim)?;
            let tags = rec.entity.get_xdata("ACAD").map_err(|e| py_err(&e))?;
            let mut out = vec![];
            out.extend(tags.iter().map(|t| json!([t[1], t[2]])));
            Ok(Value::Array(out))
        }
        "override_get" => {
            let mut out = Map::new();
            for k in keys {
                out.insert(k.clone(), ov_get(doc, ov, &k)?);
            }
            Ok(Value::Object(out))
        }
        "override_set" => {
            for (k, v) in pairs(st.get("attribs")) {
                update(&mut ov.attribs, &k, v);
            }
            Ok(Value::Null)
        }
        "override_arrows" => {
            set_arrows(ov, st.get("args").unwrap_or(&Value::Null));
            Ok(Value::Null)
        }
        "commit" => {
            commit(doc, ov)?;
            Ok(Value::Null)
        }
        "dstyle" => Ok(Value::Object(get_acad_dstyle(doc, dim)?.into_iter().collect())),
        "delete_geometry" => {
            let name = text_of(&ns_get(doc, dim, "geometry", Value::Null)?);
            doc.blocks.delitem(&mut doc.tables, &s(&name))?;
            Ok(Value::Null)
        }
        "set_dim" => {
            for (k, v) in pairs(st.get("attribs")) {
                set(doc, dim, &k, v)?;
            }
            Ok(Value::Null)
        }
        _ => Err(PyErr::Unsupported),
    }
}

pub fn run_case(case: &Value) -> Res<Value> {
    let version = case["version"].as_str().unwrap_or("R2000");
    let mut doc = Drawing::new(version)?;
    let setup = &case["setup"];
    if setup.as_bool().unwrap_or(false) || setup.is_string() {
        crate::setup::setup_drawing(&mut doc)?;
    }
    let mut names: HashMap<String, Ov> = HashMap::new();
    let mut out = vec![];
    for st in case["steps"].as_array().cloned().unwrap_or_default() {
        out.push(match step(&mut doc, &mut names, &st) {
            Ok(v) => json!({"ok": norm(v)}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    let _ = parse_ucs;
    Ok(json!({"ok": out}))
}

#[cfg(test)]
mod unrendered_dimension_tests {
    use super::*;

    fn build_unrendered(attribs: &[(&str, Value)]) -> (Drawing, Id) {
        let mut doc = Drawing::new("R2000").unwrap();
        crate::setup::setup_drawing(&mut doc).unwrap();
        let ov = add_dim(
            &mut doc,
            "add_linear_dim",
            &json!({"base": [3, 2], "p1": [0, 0], "p2": [3, 0]}),
        )
        .unwrap();
        for &(key, ref value) in attribs {
            set(&mut doc, ov.dim, key, value.clone()).unwrap();
        }
        (doc, ov.dim)
    }

    #[test]
    fn unrendered_dimension_virtual_and_explode_raise_structure_error() {
        let variants: [Vec<(&str, Value)>; 3] = [
            vec![],
            vec![("geometry", json!("_ARCHTICK"))],
            vec![("insert", json!([2.0, 3.0, 0.25]))],
        ];
        for attribs in variants {
            let (mut doc, dim) = build_unrendered(&attribs);
            let before = dump(&doc, dim).unwrap();
            let msp_before = layout_core::entities(&doc.tables.db, msp_record(&doc).unwrap());
            assert_eq!(virtual_entities(&mut doc, dim).unwrap_err(), PyErr::DxfStructureError);
            assert_eq!(dump(&doc, dim).unwrap(), before);
            assert_eq!(
                layout_core::entities(&doc.tables.db, msp_record(&doc).unwrap()),
                msp_before
            );
            assert_eq!(explode(&mut doc, dim).unwrap_err(), PyErr::DxfStructureError);
            assert_eq!(dump(&doc, dim).unwrap(), before);
            assert_eq!(
                layout_core::entities(&doc.tables.db, msp_record(&doc).unwrap()),
                msp_before
            );
        }
    }
}

#[cfg(test)]
mod rendered_insert_threshold_tests {
    use super::*;

    fn virtual_dump_for_insert(insert: Option<[f64; 3]>) -> Value {
        let mut doc = Drawing::new("R2000").unwrap();
        crate::setup::setup_drawing(&mut doc).unwrap();
        let ov = add_dim(
            &mut doc,
            "add_linear_dim",
            &json!({"base": [3, 2], "p1": [0, 0], "p2": [3, 0]}),
        )
        .unwrap();
        render_dimension(&mut doc, ov.dim).unwrap();
        if let Some(v) = insert {
            set(&mut doc, ov.dim, "insert", json!(v)).unwrap();
        }
        let ids = virtual_entities(&mut doc, ov.dim).unwrap();
        dump_all(&doc, &ids).unwrap()
    }

    #[test]
    fn rendered_dimension_insert_uses_component_null_check() {
        let baseline = virtual_dump_for_insert(None);
        let null_inserts = [
            [0.0, 0.0, 0.0],
            [1e-13, 1e-13, 0.0],
            [1e-12, 0.0, 0.0],
            [1e-12, 1e-12, 0.0],
            [-1e-12, -1e-12, 0.0],
            [1e-12, 1e-12, 1e-12],
            [8e-13, 8e-13, 0.0],
        ];
        for insert in null_inserts {
            assert_eq!(
                virtual_dump_for_insert(Some(insert)),
                baseline,
                "insert {insert:?} must be null when each component is <= 1e-12"
            );
        }
        let translated_inserts = [
            [1.0000000000000002e-12, 0.0, 0.0],
            [0.0, -1.0000000000000002e-12, 0.0],
            [0.0, 0.0, 1.0000000000000002e-12],
            [-1e-12, 1.0000000000000002e-12, 0.0],
            [2e-12, 0.0, 0.0],
        ];
        for insert in translated_inserts {
            assert_ne!(
                virtual_dump_for_insert(Some(insert)),
                baseline,
                "insert {insert:?} must translate when a component exceeds 1e-12"
            );
        }
    }
}
