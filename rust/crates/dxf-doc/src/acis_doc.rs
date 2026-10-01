//! Document level behaviour of the ACIS container entities (`ezdxf.entities.acis`
//! `Body`, `Region`, `Solid3d` and the surfaces): the `add_*` factories, SAT/SAB
//! access, `copy()`, the temporary transformation, `acis.export_dxf` /
//! `load_dxf` and the SAB storage in the document ACDSDATA section.
//!
//! The Python state that the entity record has no slot for (`_sab`, `_update`,
//! the temporary matrix, the `doc` link) lives in [`AcisState`], keyed by the
//! entity id.

use crate::drawing::Drawing;
use crate::entities::{create_db_entry, def_of, new_gfx};
use crate::entitydb::{ns_err, Id, Res};
use crate::factories::{self, Args};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use crate::tables::{dxf_type_error, BLOCK_RECORD};
use dxf_acis::entities::{export_sab, export_sat, load_sab, load_sat, Model};
use dxf_codec::tag::{DxfBinaryTag, DxfTag, TagValue};
use dxf_codec::text::{compile_text_partial, CompiledItem};
use dxf_entity::graphic::{transform_insert, InsertState};
use dxf_math::vec3::Vec3;
use dxf_math::Matrix44;
use serde_json::{json, Value};
use std::collections::HashMap;

const DXF2000: &str = "AC1015";
const DXF2007: &str = "AC1021";
const DXF2013: &str = "AC1027";
const MODEL_SPACE: &str = "*Model_Space";
const PAPER_SPACE: &str = "*Paper_Space";
const SAT_EXPORT_VERSION: i64 = 700;
const SAB_EXPORT_VERSION: i64 = 21800;
const ACDS_CHUNK_SIZE: usize = 127;
const ACDS_DEFAULT: &str = include_str!("../../dxf-lldxf/src/acds_default.txt");

pub type Matrix = [f64; 16];

pub struct Body {
    pub sab: Vec<u8>,
    pub update: bool,
    pub tt: Option<Matrix>,
    /// `entity.doc is not None`.
    pub doc: bool,
}

impl Default for Body {
    fn default() -> Self {
        Body { sab: Vec::new(), update: false, tt: None, doc: true }
    }
}

#[derive(Default)]
pub struct AcisState {
    bodies: HashMap<Id, Body>,
}

impl AcisState {
    pub fn body(&mut self, id: Id) -> &mut Body {
        self.bodies.entry(id).or_default()
    }
}

/// `ezdxf.tools.guid()`: `{` + upper case UUID4 + `}`.
pub fn guid() -> String {
    let mut b = [0u8; 16];
    let filled = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).is_ok();
    if !filled {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        for (i, byte) in b.iter_mut().enumerate() {
            *byte = (nanos >> ((i % 16) * 8)) as u8 ^ (i as u8).wrapping_mul(151);
        }
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: Vec<String> = b.iter().map(|x| format!("{x:02X}")).collect();
    format!("{{{}-{}-{}-{}-{}}}", hex[..4].concat(), hex[4..6].concat(), hex[6..8].concat(), hex[8..10].concat(), hex[10..].concat())
}

pub fn is_modeler(doc: &Drawing, id: Id) -> bool {
    def_of(&doc.tables.db.records[id].entity.dxftype).is_some_and(|d| d.modeler)
}

fn matrix_count(dxftype: &str) -> usize {
    match dxftype {
        "EXTRUDEDSURFACE" => 3,
        "LOFTEDSURFACE" | "REVOLVEDSURFACE" => 1,
        "SWEPTSURFACE" => 4,
        _ => 0,
    }
}

fn init_matrices(doc: &mut Drawing, id: Id) {
    let record = &mut doc.tables.db.records[id];
    let identity = Matrix44::identity().as_array();
    let count = matrix_count(&record.entity.dxftype);
    record.extra.matrices = vec![identity; count];
}

/// `BaseLayout._add_acis_entity` (plus the version check of the surfaces).
pub fn add_acis(doc: &mut Drawing, st: &mut AcisState, layout: Id, dxftype: &str, attribs: Vec<(String, Value)>) -> Res<Id> {
    let version = doc.version.clone();
    if dxftype.ends_with("SURFACE") && dxftype != "SURFACE" || dxftype == "SURFACE" {
        if version.as_str() < DXF2007 {
            return Err(PyErr::Named("DXFVersionError"));
        }
    }
    if version.as_str() < DXF2000 {
        return Err(PyErr::Named("DXFVersionError"));
    }
    let mut attribs = attribs;
    if version.as_str() >= DXF2013 {
        for (key, value) in [("flags", json!(1)), ("uid", json!(guid()))] {
            if !attribs.iter().any(|(k, _)| k == key) {
                attribs.push((key.to_string(), value));
            }
        }
    }
    new_entity(doc, st, layout, dxftype, attribs)
}

/// `layout.new_entity(type, dxfattribs)`.
pub fn new_entity(doc: &mut Drawing, st: &mut AcisState, layout: Id, dxftype: &str, attribs: Vec<(String, Value)>) -> Res<Id> {
    let id = create_db_entry(&mut doc.tables.db, dxftype, attribs)?;
    init_matrices(doc, id);
    layout_core::add_entity(&mut doc.tables.db, layout, id)?;
    st.bodies.insert(id, Body::default());
    Ok(id)
}

/// `Body.new()`: an entity without document.
pub fn virtual_body(doc: &mut Drawing, st: &mut AcisState) -> Res<Id> {
    let id = doc.tables.db.push(new_gfx("BODY", Vec::new())?);
    st.bodies.insert(id, Body { doc: false, ..Body::default() });
    Ok(id)
}

pub fn has_binary(doc: &Drawing, st: &mut AcisState, id: Id) -> bool {
    st.body(id).doc && doc.version.as_str() >= DXF2013
}

pub fn get_sat(doc: &Drawing, id: Id) -> Res<Vec<String>> {
    Ok(doc.tables.db.alive(id)?.extra.sat.clone())
}

pub fn set_sat(doc: &mut Drawing, id: Id, lines: Vec<String>) -> Res<()> {
    doc.tables.db.alive_mut(id)?.extra.sat = lines;
    Ok(())
}

/// `Body.sab`: loads the data on demand from the ACDSDATA section.
pub fn get_sab(doc: &Drawing, st: &mut AcisState, id: Id) -> Res<Vec<u8>> {
    let handle = doc.tables.db.handle_of(id)?;
    let binary = has_binary(doc, st, id);
    let body = st.body(id);
    if binary && body.sab.is_empty() {
        body.sab = acds_get(&doc.acdsdata, handle.as_deref());
    }
    Ok(body.sab.clone())
}

pub fn set_sab(st: &mut AcisState, id: Id, data: Vec<u8>) {
    let body = st.body(id);
    body.update = true;
    body.sab = data;
}

pub fn tostring(doc: &Drawing, st: &mut AcisState, id: Id) -> Res<String> {
    if has_binary(doc, st, id) {
        return Ok(String::new());
    }
    Ok(get_sat(doc, id)?.join("\n"))
}

/// `Body.copy()` including `copy_data`: SAT shared, SAB (loaded on demand)
/// copied, new `uid`, the temporary matrix copied.
pub fn copy(doc: &mut Drawing, st: &mut AcisState, id: Id) -> Res<Id> {
    let sab = get_sab(doc, st, id)?;
    let clone = layout_core::copy_entity(&mut doc.tables.db, id)?;
    let (tt, has_doc) = {
        let body = st.body(id);
        (body.tt, body.doc)
    };
    st.bodies.insert(clone, Body { sab, update: true, tt, doc: has_doc });
    doc.tables.db.set_ns(clone, "uid", json!(guid()))?;
    Ok(clone)
}

fn matrix_index(dxftype: &str, name: &str) -> Option<usize> {
    let names: &[&str] = match dxftype {
        "EXTRUDEDSURFACE" => &["transformation_matrix_extruded_entity", "sweep_entity_transformation_matrix", "path_entity_transformation_matrix"],
        "LOFTEDSURFACE" => &["transformation_matrix_lofted_entity"],
        "REVOLVEDSURFACE" => &["transformation_matrix_revolved_entity"],
        "SWEPTSURFACE" => &[
            "transformation_matrix_sweep_entity",
            "transformation_matrix_path_entity",
            "sweep_entity_transformation_matrix",
            "path_entity_transformation_matrix",
        ],
        _ => &[],
    };
    names.iter().position(|n| *n == name)
}

pub fn get_matrix(doc: &Drawing, id: Id, name: &str) -> Res<Matrix> {
    let record = doc.tables.db.alive(id)?;
    let index = matrix_index(&record.entity.dxftype, name).ok_or(PyErr::AttributeError)?;
    record.extra.matrices.get(index).copied().ok_or(PyErr::AttributeError)
}

pub fn set_matrix(doc: &mut Drawing, id: Id, name: &str, m: Matrix) -> Res<()> {
    let record = doc.tables.db.alive_mut(id)?;
    let index = matrix_index(&record.entity.dxftype, name).ok_or(PyErr::AttributeError)?;
    *record.extra.matrices.get_mut(index).ok_or(PyErr::AttributeError)? = m;
    Ok(())
}

pub fn tt_set(st: &mut AcisState, id: Id, m: Option<Matrix>) {
    st.body(id).tt = m;
}

/// `Body.transform(m)`: `TemporaryTransformation.add_matrix`.
pub fn tt_add(st: &mut AcisState, id: Id, m: Matrix) {
    let body = st.body(id);
    body.tt = Some(match body.tt {
        Some(existing) => product(&existing, &m),
        None => m,
    });
}

fn product(a: &Matrix, b: &Matrix) -> Matrix {
    let a = Matrix44::from_slice(a).expect("16 values");
    a.mul(Matrix44::from_slice(b).expect("16 values")).as_array()
}

fn vec3_of(v: &Value) -> Res<Vec3> {
    let n: Vec<f64> = v.as_array().ok_or(PyErr::TypeError)?.iter().map(|x| x.as_f64().ok_or(PyErr::TypeError)).collect::<Res<_>>()?;
    match n.len() {
        2 => Ok(Vec3::from_xyz(n[0], n[1], 0.0)),
        3 => Ok(Vec3::from_xyz(n[0], n[1], n[2])),
        _ => Err(PyErr::TypeError),
    }
}

fn block_name(doc: &Drawing, record: Id) -> Res<String> {
    match doc.tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)? {
        Value::String(s) => Ok(s),
        _ => Err(PyErr::AttributeError),
    }
}

/// `TransformByBlockReference.apply_transformation`.
pub fn tt_apply(doc: &mut Drawing, st: &mut AcisState, id: Id) -> Res<bool> {
    let Some(m) = st.body(id).tt else { return Ok(false) };
    if !st.body(id).doc {
        return Ok(false);
    }
    let Some(layout) = layout_core::get_layout(&doc.tables.db, id)? else { return Ok(false) };
    let origin = || PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0), PyVal::Int(0)]);
    let block = doc.blocks.new_anonymous_block(&mut doc.tables, "U", &origin())?;
    let name = block_name(doc, block)?;
    let version = doc.version.clone();
    let args = Args { positional: vec![PyVal::Str(name.clone()), origin()], ..Args::default() };
    let insert = factories::add(&mut doc.tables.db, &version, layout, "add_blockref", &args, &Vec::new())?;

    let ns = &doc.tables.db.alive(insert)?.entity.ns;
    let scale = |key: &str| ns.attr(key).map_err(ns_err).and_then(|v| v.as_f64().ok_or(PyErr::TypeError));
    let state = InsertState {
        insert: vec3_of(&ns.attr("insert").map_err(ns_err)?)?,
        scale: [scale("xscale")?, scale("yscale")?, scale("zscale")?],
        rotation: scale("rotation")?,
        extrusion: vec3_of(&ns.attr("extrusion").map_err(ns_err)?)?,
    };
    let matrix = Matrix44::from_slice(&m).expect("16 values");
    match transform_insert(state, &matrix) {
        Err(_) => {
            layout_core::delete_entity(&mut doc.tables.db, layout, insert)?;
            doc.blocks.delitem(&mut doc.tables, &PyVal::Str(name))?;
            Ok(false)
        }
        Ok(state) => {
            let ns = &mut doc.tables.db.alive_mut(insert)?.entity.ns;
            ns.unprotected_set("insert", json!([state.insert.x, state.insert.y, state.insert.z]));
            ns.unprotected_set("xscale", json!(state.scale[0]));
            ns.unprotected_set("yscale", json!(state.scale[1]));
            ns.unprotected_set("zscale", json!(state.scale[2]));
            ns.unprotected_set("rotation", json!(state.rotation));
            ns.unprotected_set("extrusion", json!([state.extrusion.x, state.extrusion.y, state.extrusion.z]));
            layout_core::move_to_layout(&mut doc.tables.db, layout, id, block)?;
            st.body(id).tt = None;
            Ok(true)
        }
    }
}

pub enum Source {
    Sat(Vec<String>),
    Sab(Vec<u8>),
}

fn named(e: &'static str) -> PyErr {
    PyErr::Named(e)
}

/// `acis.load(data)`.
pub fn load_source(source: &Source, builder_id: &str) -> Res<(Model, Vec<usize>)> {
    let mut model = Model::default();
    let bodies = match source {
        Source::Sat(lines) => load_sat(&mut model, lines, builder_id),
        Source::Sab(data) => load_sab(&mut model, data, builder_id),
    }
    .map_err(named)?;
    Ok((model, bodies))
}

fn check_body(doc: &Drawing, st: &mut AcisState, id: Id) -> Res<()> {
    if !is_modeler(doc, id) {
        return Err(dxf_type_error());
    }
    if !st.body(id).doc {
        return Err(PyErr::DxfValueError);
    }
    if doc.version.as_str() < DXF2000 {
        return Err(named("DXFVersionError"));
    }
    Ok(())
}

/// `acis.export_dxf(entity, bodies)`.
pub fn export_dxf(doc: &mut Drawing, st: &mut AcisState, id: Id, model: &mut Model, bodies: &[usize], builder_id: &str, date: Option<[i64; 6]>) -> Res<()> {
    check_body(doc, st, id)?;
    if doc.version.as_str() < DXF2013 {
        let lines = export_sat(model, bodies, SAT_EXPORT_VERSION, builder_id, date).map_err(named)?;
        set_sat(doc, id, lines)
    } else {
        let data = export_sab(model, bodies, SAB_EXPORT_VERSION, builder_id, date).map_err(named)?;
        set_sab(st, id, data);
        Ok(())
    }
}

/// `acis.load_dxf(entity)`: the number of loaded bodies.
pub fn load_dxf(doc: &mut Drawing, st: &mut AcisState, id: Id, builder_id: &str) -> Res<usize> {
    check_body(doc, st, id)?;
    if has_binary(doc, st, id) {
        let data = get_sab(doc, st, id)?;
        if !data.is_empty() {
            return Ok(load_source(&Source::Sab(data), builder_id)?.1.len());
        }
        return Ok(0);
    }
    let lines = get_sat(doc, id)?;
    if lines.is_empty() {
        return Ok(0);
    }
    Ok(load_source(&Source::Sat(lines), builder_id)?.1.len())
}

/// `layout.delete_entity(entity)` including `Body.destroy`.
pub fn delete(doc: &mut Drawing, st: &mut AcisState, layout: Id, id: Id) -> Res<()> {
    let binary = has_binary(doc, st, id);
    let handle = doc.tables.db.handle_of(id)?;
    layout_core::delete_entity(&mut doc.tables.db, layout, id)?;
    if binary {
        acds_del(&mut doc.acdsdata, handle.as_deref());
    }
    Ok(())
}

fn space_of(doc: &Drawing, name: &str) -> Res<Id> {
    Ok(doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
}

/// The entities in the order of the DXF export: block definitions, model
/// space, paper space.
fn export_order(doc: &Drawing) -> Res<Vec<Id>> {
    let mut order = Vec::new();
    for record in doc.tables.iter_entries(BLOCK_RECORD) {
        let lower = block_name(doc, record)?.to_lowercase();
        if lower != MODEL_SPACE.to_lowercase() && lower != PAPER_SPACE.to_lowercase() {
            order.extend(doc.tables.db.records[record].extra.space.iter().copied());
        }
    }
    for name in [MODEL_SPACE, PAPER_SPACE] {
        order.extend(doc.tables.db.records[space_of(doc, name)?].extra.space.iter().copied());
    }
    Ok(order)
}

/// Everything `Drawing.write` does to the ACIS entities before the export:
/// `commit_pending_changes`, `preprocess_export` and the write back of the
/// changed SAB data into the ACDSDATA section.
pub fn prepare_write(doc: &mut Drawing, st: &mut AcisState) -> Res<()> {
    let ids: Vec<Id> = doc.tables.db.items().map(|(_, id)| id).collect();
    for id in ids {
        if is_modeler(doc, id) {
            tt_apply(doc, st, id)?;
        }
    }
    let binary_version = doc.version.as_str() >= DXF2013;
    if binary_version && doc.acdsdata.is_empty() {
        doc.acdsdata = group_tags(&compile_text_partial(ACDS_DEFAULT).0, 0);
    }
    for id in export_order(doc)? {
        if !doc.tables.db.records[id].entity.alive || !is_modeler(doc, id) {
            continue;
        }
        let skip = if binary_version { get_sab(doc, st, id)?.is_empty() } else { doc.tables.db.records[id].extra.sat.is_empty() };
        doc.tables.db.records[id].extra.acis_skip = skip;
        if skip || !binary_version || !st.body(id).doc || !st.body(id).update {
            continue;
        }
        let handle = doc.tables.db.handle_of(id)?;
        let data = st.body(id).sab.clone();
        acds_set(&mut doc.acdsdata, handle.as_deref().unwrap_or(""), &data);
    }
    Ok(())
}

// -- ACDSDATA section -------------------------------------------------------------

type Tags = Vec<CompiledItem>;

fn item_code(i: &CompiledItem) -> i32 {
    match i {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

fn item_str(i: &CompiledItem) -> Option<&str> {
    match i {
        CompiledItem::Tag(DxfTag { value: TagValue::Str(s), .. }) => Some(s),
        _ => None,
    }
}

fn tag(code: i32, value: TagValue) -> CompiledItem {
    CompiledItem::Tag(DxfTag::new(code, value))
}

/// `group_tags(tags, splitcode)`: tags before the first split tag are skipped.
fn group_tags(tags: &[CompiledItem], splitcode: i32) -> Vec<Tags> {
    let mut groups: Vec<Tags> = Vec::new();
    for t in tags {
        if item_code(t) == splitcode {
            groups.push(vec![t.clone()]);
        } else if let Some(g) = groups.last_mut() {
            g.push(t.clone());
        }
    }
    groups
}

fn is_record(e: &Tags) -> bool {
    e.len() >= 2 && item_code(&e[0]) == 0 && item_str(&e[0]) == Some("ACDSRECORD")
}

fn sections_of(e: &Tags) -> Vec<Tags> {
    group_tags(&e[2..], 2)
}

fn section_named<'a>(sections: &'a [Tags], name: &str) -> Option<&'a Tags> {
    sections.iter().find(|s| item_str(&s[0]) == Some(name))
}

fn record_handle(sections: &[Tags]) -> Option<String> {
    let section = section_named(sections, "AcDbDs::ID")?;
    section.iter().find(|t| item_code(t) == 320).and_then(|t| item_str(t).map(str::to_string))
}

fn find_acis_record(acds: &[Tags], handle: &str) -> Option<usize> {
    acds.iter().position(|e| {
        if !is_record(e) {
            return false;
        }
        let sections = sections_of(e);
        section_named(&sections, "ASM_Data").is_some() && record_handle(&sections).as_deref() == Some(handle)
    })
}

fn acds_get(acds: &[Tags], handle: Option<&str>) -> Vec<u8> {
    let Some(index) = handle.and_then(|h| find_acis_record(acds, h)) else { return Vec::new() };
    let sections = sections_of(&acds[index]);
    let Some(section) = section_named(&sections, "ASM_Data") else { return Vec::new() };
    section
        .iter()
        .filter_map(|t| match t {
            CompiledItem::Binary(b) if b.code == 310 => Some(b.data.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn set_asm_data(record: &mut Tags, data: &[u8]) {
    let mut section = vec![tag(2, TagValue::Str("ASM_Data".into())), tag(280, TagValue::Int(15)), tag(94, TagValue::Int(data.len() as i64))];
    for chunk in data.chunks(ACDS_CHUNK_SIZE) {
        section.push(CompiledItem::Binary(DxfBinaryTag { code: 310, data: chunk.to_vec() }));
    }
    let mut sections = sections_of(record);
    match sections.iter().position(|s| item_str(&s[0]) == Some("ASM_Data")) {
        Some(i) => sections[i] = section,
        None => sections.push(section),
    }
    record.truncate(2);
    record.extend(sections.into_iter().flatten());
}

fn acds_set(acds: &mut Vec<Tags>, handle: &str, data: &[u8]) {
    if let Some(index) = find_acis_record(acds, handle) {
        set_asm_data(&mut acds[index], data);
        return;
    }
    let mut record = vec![
        tag(0, TagValue::Str("ACDSRECORD".into())),
        tag(90, TagValue::Int(1)),
        tag(2, TagValue::Str("AcDbDs::ID".into())),
        tag(280, TagValue::Int(10)),
        tag(320, TagValue::Str(handle.to_string())),
    ];
    set_asm_data(&mut record, data);
    acds.push(record);
}

fn acds_del(acds: &mut Vec<Tags>, handle: Option<&str>) {
    if let Some(index) = handle.and_then(|h| find_acis_record(acds, h)) {
        acds.remove(index);
    }
}

/// `doc.acdsdata.get_acis_data(handle)`.
pub fn acds_data(doc: &Drawing, handle: &str) -> Vec<u8> {
    acds_get(&doc.acdsdata, Some(handle))
}
