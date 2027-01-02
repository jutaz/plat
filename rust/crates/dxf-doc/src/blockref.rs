//! Block references with attributes: `Insert.place/grid/get_attrib/
//! add_auto_attribs`, `GraphicsFactory.add_auto_blockref` and the ATTDEF
//! queries of `BlockLayout`.

use crate::blocks::BlocksSection;
use crate::entities::ATTRIB_CONST;
use crate::entitydb::{ns_err, EntityDb, Id, Res};
use crate::factories::{self, attach_attrib, require_insert, Args, Attribs};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use crate::tables::{to_json, TablesSection};
use dxf_entity::graphic::{transform_text, TextState};
use dxf_math::ucs::axis_rotate;
use dxf_math::{Matrix44, Ocs, OcsTransform, Vec3};
use serde_json::{json, Value};

const SKIPPED_ATTDEF_ATTRIBS: [&str; 3] = ["prompt", "handle", "owner"];

fn present(value: Option<&PyVal>) -> Option<&PyVal> {
    value.filter(|v| !matches!(v, PyVal::None))
}

fn unpack2(value: &PyVal) -> Res<(&PyVal, &PyVal)> {
    let (PyVal::List(items) | PyVal::Tuple(items)) = value else {
        return Err(PyErr::TypeError);
    };
    match items.as_slice() {
        [a, b] => Ok((a, b)),
        _ => Err(PyErr::DxfValueError),
    }
}

/// `Insert.place`.
pub fn place(db: &mut EntityDb, insert: Id, location: Option<&PyVal>, scale: Option<&PyVal>, rotation: Option<&PyVal>) -> Res<()> {
    require_insert(db, insert)?;
    if let Some(location) = present(location) {
        db.set_ns(insert, "insert", to_json(location)?)?;
    }
    if let Some(scale) = present(scale) {
        let (PyVal::List(items) | PyVal::Tuple(items)) = scale else {
            return Err(PyErr::TypeError);
        };
        if items.len() != 3 {
            return Err(PyErr::DxfValueError);
        }
        for (key, item) in ["xscale", "yscale", "zscale"].into_iter().zip(items) {
            db.set_ns(insert, key, to_json(item)?)?;
        }
    }
    if let Some(rotation) = present(rotation) {
        db.set_ns(insert, "rotation", to_json(rotation)?)?;
    }
    Ok(())
}

/// `Insert.grid`.
pub fn grid(db: &mut EntityDb, insert: Id, size: &PyVal, spacing: &PyVal) -> Res<()> {
    require_insert(db, insert)?;
    let (rows, cols) = unpack2(size)?;
    db.set_ns(insert, "row_count", to_json(rows)?)?;
    db.set_ns(insert, "column_count", to_json(cols)?)?;
    let (row_spacing, col_spacing) = unpack2(spacing)?;
    db.set_ns(insert, "row_spacing", to_json(row_spacing)?)?;
    db.set_ns(insert, "column_spacing", to_json(col_spacing)?)
}

/// `BlockLayout.attdefs`.
pub fn attdefs(db: &EntityDb, record: Id) -> Vec<Id> {
    layout_core::entities(db, record).into_iter().filter(|&e| db.records[e].entity.dxftype == "ATTDEF").collect()
}

fn tag_of(db: &EntityDb, entity: Id) -> Res<Value> {
    db.alive(entity)?.entity.ns.attr("tag").map_err(ns_err)
}

/// `BlockLayout.get_attdef`.
pub fn get_attdef(db: &EntityDb, record: Id, tag: &PyVal) -> Res<Option<Id>> {
    let wanted = to_json(tag)?;
    for attdef in attdefs(db, record) {
        if tag_of(db, attdef)? == wanted {
            return Ok(Some(attdef));
        }
    }
    Ok(None)
}

/// `BlockLayout.get_attdef_text`.
pub fn get_attdef_text(db: &EntityDb, record: Id, tag: &PyVal, default: &PyVal) -> Res<Value> {
    match get_attdef(db, record, tag)? {
        None => to_json(default),
        Some(attdef) => db.alive(attdef)?.entity.ns.attr("text").map_err(ns_err),
    }
}

fn is_const(db: &EntityDb, attdef: Id) -> Res<bool> {
    let flags = db.alive(attdef)?.entity.ns.get("flags", json!(0)).map_err(ns_err)?;
    Ok(flags.as_i64().ok_or(PyErr::Unsupported)? & ATTRIB_CONST != 0)
}

pub(crate) fn block_name(db: &EntityDb, insert: Id) -> Res<PyVal> {
    match db.alive(insert)?.entity.ns.attr("name").map_err(ns_err)? {
        Value::String(name) => Ok(PyVal::Str(name)),
        Value::Null => Ok(PyVal::None),
        _ => Err(PyErr::Unsupported),
    }
}

/// `Insert.get_attrib`.
pub fn get_attrib(tables: &TablesSection, blocks: &BlocksSection, insert: Id, tag: &PyVal, search_const: bool) -> Res<Option<Id>> {
    let db = &tables.db;
    require_insert(db, insert)?;
    let wanted = to_json(tag)?;
    for &attrib in &db.records[insert].extra.subs {
        if tag_of(db, attrib)? == wanted {
            return Ok(Some(attrib));
        }
    }
    if !search_const {
        return Ok(None);
    }
    let record = blocks.getitem(tables, &block_name(db, insert)?)?.ok_or(PyErr::AttributeError)?;
    for attdef in attdefs(db, record) {
        if is_const(db, attdef)? && tag_of(db, attdef)? == wanted {
            return Ok(Some(attdef));
        }
    }
    Ok(None)
}

/// `Insert.get_attrib_text`.
pub fn get_attrib_text(
    tables: &TablesSection,
    blocks: &BlocksSection,
    insert: Id,
    tag: &PyVal,
    default: &PyVal,
    search_const: bool,
) -> Res<Value> {
    match get_attrib(tables, blocks, insert, tag, search_const)? {
        None => to_json(default),
        Some(attrib) => tables.db.alive(attrib)?.entity.ns.attr("text").map_err(ns_err),
    }
}

/// `attdef.dxfattribs(drop={"prompt", "handle"})`; the owner is dropped as
/// well, `update_dxf_attribs` ignores it.
pub(crate) fn attdef_attribs(db: &EntityDb, attdef: Id) -> Res<Vec<(String, Value)>> {
    let values = db.alive(attdef)?.entity.ns.values_clone();
    Ok(values.into_iter().filter(|(k, _)| !SKIPPED_ATTDEF_ATTRIBS.contains(&k.as_str())).collect())
}

pub(crate) fn pop(attribs: &mut Vec<(String, Value)>, key: &str) -> Option<Value> {
    let pos = attribs.iter().position(|(k, _)| k == key)?;
    Some(attribs.remove(pos).1)
}

fn value_for(values: &[(String, String)], tag: &Value) -> Option<String> {
    let Value::String(tag) = tag else { return None };
    values.iter().find(|(k, _)| k == tag).map(|(_, v)| v.clone())
}

pub(crate) fn attach(db: &mut EntityDb, insert: Id, mut attribs: Vec<(String, Value)>, tag: Value, text: Value, location: Value) -> Res<Id> {
    attribs.push(("tag".to_string(), tag));
    attribs.push(("text".to_string(), text));
    attribs.push(("insert".to_string(), location));
    attach_attrib(db, insert, attribs)
}

/// `GraphicsFactory.add_auto_blockref`.
pub fn add_auto_blockref(
    tables: &mut TablesSection,
    blocks: &mut BlocksSection,
    layout: Id,
    name: &PyVal,
    insert: &PyVal,
    values: &[(String, String)],
    attribs: &Attribs,
) -> Res<Id> {
    if !matches!(name, PyVal::Str(_)) {
        return Err(PyErr::DxfValueError);
    }
    let origin = PyVal::List(vec![PyVal::Float(0.0); 3]);
    let autoblock = blocks.new_anonymous_block(tables, "U", &origin)?;
    let version = tables.version.clone();
    let args = Args { positional: vec![name.clone(), PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)])], ..Args::default() };
    let blockref = factories::add(&mut tables.db, &version, autoblock, "add_blockref", &args, &Vec::new())?;
    let definition = blocks.getitem(tables, name)?.ok_or(PyErr::AttributeError)?;
    let db = &mut tables.db;
    for attdef in attdefs(db, definition) {
        let mut attrib = attdef_attribs(db, attdef)?;
        let tag = pop(&mut attrib, "tag").ok_or(PyErr::KeyError)?;
        let text = value_for(values, &tag).unwrap_or_default();
        let location = pop(&mut attrib, "insert").ok_or(PyErr::KeyError)?;
        attach(db, blockref, attrib, tag, Value::String(text), location)?;
    }
    let autoname = match db.alive(autoblock)?.entity.ns.attr("name").map_err(ns_err)? {
        Value::String(name) => name,
        _ => return Err(PyErr::Unsupported),
    };
    let args = Args { positional: vec![PyVal::Str(autoname), insert.clone()], ..Args::default() };
    factories::add(db, &version, layout, "add_blockref", &args, attribs)
}

pub(crate) fn json_vec(value: &Value) -> Res<Vec3> {
    let items = value.as_array().ok_or(PyErr::Unsupported)?;
    let at = |i: usize| items.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    Ok(Vec3::from_xyz(at(0), at(1), at(2)))
}

fn xyz(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

/// `Insert.matrix44`.
pub(crate) fn insert_matrix(db: &EntityDb, insert: Id, base_point: Vec3) -> Res<Matrix44> {
    let ns = &db.alive(insert)?.entity.ns;
    let num = |key: &str, default: f64| ns.get(key, json!(default)).map_err(ns_err)?.as_f64().ok_or(PyErr::Unsupported);
    let (sx, sy, sz) = (num("xscale", 1.0)?, num("yscale", 1.0)?, num("zscale", 1.0)?);
    let extrusion = json_vec(&ns.get("extrusion", json!([0.0, 0.0, 1.0])).map_err(ns_err)?)?;
    let ocs = Ocs::new(extrusion);
    let uz = ocs.uz();
    let ux = ocs.to_wcs(Vec3::from_xyz(1.0, 0.0, 0.0));
    let uy = ocs.to_wcs(Vec3::from_xyz(0.0, 1.0, 0.0));
    let arr = |v: Vec3| [v.x, v.y, v.z];
    let mut m = Matrix44::ucs(arr(ux.mul(sx)), arr(uy.mul(sy)), arr(uz.mul(sz)), [0.0; 3]);
    let angle = num("rotation", 0.0)?.to_radians();
    if angle != 0.0 {
        m = m.mul(axis_rotate(uz, angle).map_err(|_| PyErr::Unsupported)?);
    }
    let location = json_vec(&ns.get("insert", json!([0.0, 0.0, 0.0])).map_err(ns_err)?)?;
    let shift = m.transform_direction(base_point.x, base_point.y, base_point.z);
    let origin = ocs.to_wcs(location).sub(Vec3::from_xyz(shift[0], shift[1], shift[2]));
    for (col, value) in [origin.x, origin.y, origin.z].into_iter().enumerate() {
        m.set(3, col as i64, value).map_err(|_| PyErr::Unsupported)?;
    }
    Ok(m)
}

/// `Text.transform(m)` of a fresh ATTRIB.
pub(crate) fn transform_attrib(db: &mut EntityDb, id: Id, m: &Matrix44) -> Res<()> {
    let ns = &db.alive(id)?.entity.ns;
    let get = |key: &str| ns.attr(key).map_err(ns_err);
    let num = |key: &str| get(key)?.as_f64().ok_or(PyErr::Unsupported);
    let extrusion = json_vec(&get("extrusion")?)?;
    let state = TextState {
        insert: json_vec(&get("insert")?)?,
        align_point: if ns.hasattr("align_point") { Some(json_vec(&get("align_point")?)?) } else { None },
        rotation: num("rotation")?,
        oblique: if ns.hasattr("oblique") { num("oblique")? } else { 0.0 },
        width: num("width")?,
        height: num("height")?,
        extrusion,
        thickness: if ns.hasattr("thickness") { Some(num("thickness")?) } else { None },
    };
    let had_oblique = ns.hasattr("oblique");
    let uniform = OcsTransform::from_extrusion(extrusion, m).map_err(crate::replace::geo_err)?.scale_uniform;
    let out = transform_text(state, m).map_err(crate::replace::geo_err)?;
    db.set_ns(id, "insert", xyz(out.insert))?;
    db.set_ns(id, "align_point", xyz(out.align_point.unwrap_or(out.insert)))?;
    if had_oblique || !uniform {
        db.set_ns(id, "oblique", json!(out.oblique))?;
    }
    db.set_ns(id, "width", json!(out.width))?;
    db.set_ns(id, "height", json!(out.height))?;
    db.set_ns(id, "rotation", json!(out.rotation))?;
    if let Some(thickness) = out.thickness {
        db.set_ns(id, "thickness", json!(thickness))?;
    }
    db.set_ns(id, "extrusion", xyz(out.extrusion))
}

/// `Insert.add_auto_attribs`.
pub fn add_auto_attribs(tables: &mut TablesSection, blocks: &BlocksSection, insert: Id, values: &[(String, String)]) -> Res<()> {
    require_insert(&tables.db, insert)?;
    let name = block_name(&tables.db, insert)?;
    let Some(record) = blocks.get(tables, &name)? else {
        return Ok(());
    };
    let db = &mut tables.db;
    let block = db.records[record].extra.block.ok_or(PyErr::AssertionError)?;
    let base_point = json_vec(&db.alive(block)?.entity.ns.attr("base_point").map_err(ns_err)?)?;
    let m = insert_matrix(db, insert, base_point)?;
    for attdef in attdefs(db, record) {
        let mut attrib = attdef_attribs(db, attdef)?;
        if !attrib.iter().any(|(k, _)| k == "tag") || !attrib.iter().any(|(k, _)| k == "insert") {
            continue;
        }
        if db.records[attdef].extra.embedded.is_some() {
            return Err(PyErr::Unsupported);
        }
        let tag = pop(&mut attrib, "tag").ok_or(PyErr::KeyError)?;
        let text = match value_for(values, &tag) {
            Some(text) => Value::String(text),
            None => attrib.iter().find(|(k, _)| k == "text").map_or(Value::String(String::new()), |(_, v)| v.clone()),
        };
        let location = pop(&mut attrib, "insert").ok_or(PyErr::KeyError)?;
        let added = attach(db, insert, attrib, tag, text, location)?;
        transform_attrib(db, added, &m)?;
    }
    Ok(())
}
