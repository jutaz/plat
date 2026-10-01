//! Layout core: the entity management of `BaseLayout` / `BlockRecord`
//! (add, unlink, delete, move), the entity level `copy_to_layout` /
//! `move_to_layout` and `EntityDB.duplicate_entity`. A layout is addressed by
//! its BLOCK_RECORD id, the entity space lives in `Extra::space`.

use crate::blocks::{self, layer_handles};
use crate::entities::{bind, export_entity};
use crate::objects::{dict_add, new_object, ObjectsSection};
use crate::entitydb::{ns_err, EntityDb, Id, Kind, Obj, Res};
use crate::pyval::PyErr;
use crate::pyval::PyVal;
use crate::hatch::Path;
use crate::tables::{dxf_type_error, TablesSection, LTYPE, STYLE};
use serde_json::{json, Value};

fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

const MODEL_SPACE: &str = "*model_space";
const PAPER_SPACE: &str = "*paper_space";
const SORTENTS: &str = "ACAD_SORTENTS";

/// `is_graphic_entity`: BLOCK and ENDBLK are no `DXFGraphic`, neither are
/// table entries and objects.
pub fn is_graphic_entity(db: &EntityDb, id: Id) -> bool {
    let record = &db.records[id];
    if let Some(Obj::Storage { subclasses, .. }) = &record.extra.obj {
        return crate::entities::find_subclass(subclasses, "AcDbEntity").is_some();
    }
    record.kind == Kind::Gfx && !matches!(record.entity.dxftype.as_str(), "BLOCK" | "ENDBLK")
}

fn is_tag_storage(db: &EntityDb, id: Id) -> bool {
    matches!(db.records[id].extra.obj, Some(Obj::Storage { .. }))
}

/// `BaseLayout.add_entity`.
pub fn add_entity(db: &mut EntityDb, record: Id, entity: Id) -> Res<()> {
    if db.handle_of(entity)?.is_none() {
        bind(db, entity)?;
    }
    match db.handle_of(entity)? {
        Some(handle) if db.get(&handle).is_some() => {}
        _ => return Err(PyErr::DxfStructureError),
    }
    if !is_graphic_entity(db, entity) {
        return Err(dxf_type_error());
    }
    blocks::add_entity(db, record, entity)
}

/// `BlockRecord.unlink_entity`: `ValueError` if the space lacks the entity.
pub fn unlink_entity(db: &mut EntityDb, record: Id, entity: Id) -> Res<()> {
    if !db.records[entity].entity.alive {
        return Ok(());
    }
    let space = &mut db.records[record].extra.space;
    let pos = space.iter().position(|&e| e == entity).ok_or(PyErr::ValueError)?;
    space.remove(pos);
    if is_tag_storage(db, entity) {
        return Ok(());
    }
    db.set_owner(entity, Value::Null, 0)
}

/// `BlockRecord.delete_entity`: the database entry stays until `purge`.
pub fn delete_entity(db: &mut EntityDb, record: Id, entity: Id) -> Res<()> {
    unlink_entity(db, record, entity)?;
    db.destroy_tree(entity);
    Ok(())
}

/// Alive entities of the space (`iter(layout)`).
pub fn entities(db: &EntityDb, record: Id) -> Vec<Id> {
    db.records[record].extra.space.iter().copied().filter(|&e| db.records[e].entity.alive).collect()
}

/// `len(layout)`: counts destroyed entities, too.
pub fn len(db: &EntityDb, record: Id) -> usize {
    db.records[record].extra.space.len()
}

pub fn delete_all_entities(db: &mut EntityDb, record: Id) -> Res<()> {
    for entity in entities(db, record) {
        delete_entity(db, record, entity)?;
    }
    Ok(())
}

/// `BaseLayout.move_to_layout`.
pub fn move_to_layout(db: &mut EntityDb, source: Id, entity: Id, target: Id) -> Res<()> {
    match unlink_entity(db, source, entity) {
        Err(PyErr::ValueError) => Err(PyErr::DxfValueError),
        Err(e) => Err(e),
        Ok(()) => add_entity(db, target, entity),
    }
}

fn is_layout_record(db: &EntityDb, id: Id) -> Res<bool> {
    if db.records[id].entity.dxftype != "BLOCK_RECORD" {
        return Ok(false);
    }
    match db.alive(id)?.entity.ns.attr("name").map_err(ns_err)? {
        Value::String(name) => {
            let lower = name.to_lowercase();
            Ok(lower == MODEL_SPACE || lower == PAPER_SPACE)
        }
        _ => Ok(false),
    }
}

/// `DXFGraphic.get_layout` against a document whose layout manager knows the
/// model space and the paper space record only.
pub fn get_layout(db: &EntityDb, entity: Id) -> Res<Option<Id>> {
    let owner = match db.alive(entity)?.entity.ns.attr("owner").map_err(ns_err)? {
        Value::String(owner) => owner,
        _ => return Ok(None),
    };
    let record = db.get(&owner).ok_or(PyErr::KeyError)?;
    if db.records[record].entity.alive && is_layout_record(db, record)? {
        return Ok(Some(record));
    }
    // `entitydb[handle].block_layout`
    let found = db.alive(record)?;
    if found.entity.dxftype != "BLOCK_RECORD" {
        return Err(PyErr::AttributeError);
    }
    Ok(found.extra.has_layout.then_some(record))
}

/// `DXFGraphic.move_to_layout`.
pub fn entity_move_to_layout(db: &mut EntityDb, entity: Id, target: Id, source: Option<Id>) -> Res<()> {
    let source = match source {
        Some(source) => source,
        None => get_layout(db, entity)?.ok_or(PyErr::DxfValueError)?,
    };
    move_to_layout(db, source, entity, target)
}

/// `DXFEntity.copy`: the copy has no handle, owner and reactors, the
/// sub-entities and the SEQEND are copied, too.
pub fn copy_entity(db: &mut EntityDb, id: Id) -> Res<Id> {
    let mut copy = db.copy_record(id)?;
    let subs = std::mem::take(&mut copy.extra.subs);
    let seqend = copy.extra.seqend.take();
    let mut new_subs = Vec::new();
    for sub in subs {
        new_subs.push(copy_entity(db, sub)?);
    }
    let new_seqend = seqend.map(|s| copy_entity(db, s)).transpose()?;
    copy.extra.subs = new_subs;
    copy.extra.seqend = new_seqend;
    Ok(db.push(copy))
}

/// `DXFGraphic.copy_to_layout` inside one document.
pub fn copy_to_layout(db: &mut EntityDb, entity: Id, target: Id) -> Res<Id> {
    let copy = copy_entity(db, entity)?;
    add_entity(db, target, copy)?;
    Ok(copy)
}

/// `EntityDB.duplicate_entity` for graphical entities.
pub fn duplicate_entity(db: &mut EntityDb, entity: Id) -> Res<Id> {
    db.alive(entity)?;
    let handle = db.next_handle();
    let copy = copy_entity(db, entity)?;
    db.records[copy].entity.ns.unprotected_set("handle", Value::String(handle));
    bind(db, copy)?;
    Ok(copy)
}

/// `layout.entity_space.export_dxf(tagwriter)`.
pub fn export_entities(tables: &mut TablesSection, record: Id, version: &str, out: &mut String) -> Res<()> {
    tables.db.layer_handles = layer_handles(tables);
    for entity in entities(&tables.db, record) {
        export_entity(&mut tables.db, entity, version, out)?;
    }
    Ok(())
}

/// `DXFEntity.new_extension_dict`: a hard owned DICTIONARY owned by `id`.
pub fn new_extension_dict(db: &mut EntityDb, objects: &mut ObjectsSection, id: Id) -> Res<()> {
    let handle = db.handle_of(id)?.ok_or(PyErr::AssertionError)?;
    let dict = new_object(db, objects, "DICTIONARY", &[("owner", json!(handle)), ("hard_owned", json!(true))])?;
    db.records[id].extra.xdict = Some(dict);
    Ok(())
}

/// `ExtensionDict.add_placeholder` / `add_xrecord`.
pub fn xdict_add(db: &mut EntityDb, objects: &mut ObjectsSection, id: Id, name: &str, kind: &str) -> Res<Id> {
    let dict = db.alive(id)?.extra.xdict.filter(|&d| db.records[d].entity.alive).ok_or(PyErr::AttributeError)?;
    let owner = db.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
    let dxftype = if kind == "xrecord" { "XRECORD" } else { "ACDBPLACEHOLDER" };
    let object = new_object(db, objects, dxftype, &[("owner", json!(owner))])?;
    dict_add(db, dict, name, object)?;
    Ok(object)
}

/// `BaseLayout.get_extension_dict`: the existing or a new extension dict.
fn layout_xdict(db: &mut EntityDb, objects: &mut ObjectsSection, record: Id) -> Res<Id> {
    if let Some(dict) = db.records[record].extra.xdict.filter(|&d| db.records[d].entity.alive) {
        return Ok(dict);
    }
    new_extension_dict(db, objects, record)?;
    db.records[record].extra.xdict.ok_or(PyErr::AssertionError)
}

fn dict_lookup(db: &EntityDb, dict: Id, key: &str) -> Option<Id> {
    let Some(Obj::Dict { entries, .. }) = &db.records[dict].extra.obj else { return None };
    let handle = &entries.iter().find(|(k, _)| k == key)?.1;
    db.get(handle).filter(|&id| db.records[id].entity.alive)
}

/// `BaseLayout.set_redraw_order`: creates the extension dictionary and the
/// SORTENTSTABLE on demand, `SortEntsTable.set_handles` is `dict(handles)`.
pub fn set_redraw_order(db: &mut EntityDb, objects: &mut ObjectsSection, record: Id, pairs: Vec<(String, String)>) -> Res<()> {
    db.alive(record)?;
    let xdict = layout_xdict(db, objects, record)?;
    let table = match dict_lookup(db, xdict, SORTENTS) {
        Some(table) => table,
        None => {
            let owner = db.handle_of(xdict)?.ok_or(PyErr::Unsupported)?;
            let key = db.handle_of(record)?.ok_or(PyErr::Unsupported)?;
            let table = new_object(db, objects, "SORTENTSTABLE", &[("owner", json!(owner)), ("block_record_handle", json!(key))])?;
            dict_add(db, xdict, SORTENTS, table)?;
            table
        }
    };
    let mut merged: Vec<(String, String)> = Vec::new();
    for (handle, sort) in pairs {
        match merged.iter_mut().find(|(h, _)| *h == handle) {
            Some(slot) => slot.1 = sort,
            None => merged.push((handle, sort)),
        }
    }
    db.alive_mut(table)?.extra.obj = Some(Obj::Sort(merged));
    Ok(())
}

/// `BaseLayout.get_redraw_order`.
pub fn get_redraw_order(db: &EntityDb, record: Id) -> Res<Vec<(String, String)>> {
    let Some(xdict) = db.alive(record)?.extra.xdict.filter(|&d| db.records[d].entity.alive) else {
        return Ok(Vec::new());
    };
    match dict_lookup(db, xdict, SORTENTS).map(|t| &db.records[t].extra.obj) {
        Some(Some(Obj::Sort(table))) => Ok(table.clone()),
        _ => Ok(Vec::new()),
    }
}

/// `SUPPORTED_FOREIGN_ENTITY_TYPES`.
const FOREIGN_TYPES: [&str; 18] = [
    "ARC", "LINE", "CIRCLE", "ELLIPSE", "POINT", "LWPOLYLINE", "SPLINE", "3DFACE", "SOLID", "TRACE", "SHAPE",
    "POLYLINE", "MESH", "TEXT", "MTEXT", "HATCH", "ATTRIB", "ATTDEF",
];

/// The type check of `add_foreign_entity` that precedes the document check.
pub fn check_foreign_type(db: &EntityDb, entity: Id) -> Res<()> {
    let record = db.alive(entity)?;
    if FOREIGN_TYPES.contains(&record.entity.dxftype.as_str()) {
        return Ok(());
    }
    Err(dxf_type_error())
}

/// `layouts.get_layout_for_entity` of the stand-in `Layouts` (the two layout
/// records): `None` for every `DXFKeyError`.
fn layout_for_owner(db: &EntityDb, entity: Id) -> Res<Option<Id>> {
    let Value::String(owner) = db.alive(entity)?.entity.ns.attr("owner").map_err(ns_err)? else { return Ok(None) };
    let Some(record) = db.get(&owner).filter(|&r| db.records[r].entity.alive) else { return Ok(None) };
    Ok(is_layout_record(db, record)?.then_some(record))
}

/// `factory.unbind`: unlink from the layout, discard from the database.
fn unbind(db: &mut EntityDb, entity: Id) -> Res<()> {
    if !db.records[entity].entity.alive || db.handle_of(entity)?.is_none() {
        return Ok(());
    }
    if let Some(layout) = layout_for_owner(db, entity)? {
        unlink_entity(db, layout, entity)?;
    }
    let extra = &db.records[entity].extra;
    let subs: Vec<Id> = extra.subs.iter().copied().chain(extra.seqend).collect();
    for sub in subs {
        unbind(db, sub)?;
    }
    db.discard(entity);
    Ok(())
}

/// Moves a record and its sub-entities into `dst`.
fn transplant(dst: &mut EntityDb, src: &EntityDb, id: Id) -> Id {
    let mut record = src.records[id].clone();
    record.xdict = None;
    record.extra.xdict = None;
    let subs = std::mem::take(&mut record.extra.subs);
    let seqend = record.extra.seqend.take();
    record.extra.subs = subs.into_iter().map(|s| transplant(dst, src, s)).collect();
    record.extra.seqend = seqend.map(|s| transplant(dst, src, s));
    dst.push(record)
}

/// `DXFGraphic.remove_dependencies` (with the sub-entities of linked entities).
fn remove_dependencies(tables: &mut TablesSection, id: Id) -> Res<()> {
    let extra = &tables.db.records[id].extra;
    let subs: Vec<Id> = extra.subs.iter().copied().chain(extra.seqend).collect();
    for sub in subs {
        remove_dependencies(tables, sub)?;
    }
    let dxftype = tables.db.alive(id)?.entity.dxftype.clone();
    // TEXT, MTEXT and HATCH call `super().remove_dependencies()` without the
    // target document: their linetype is always reset.
    let blind = matches!(dxftype.as_str(), "TEXT" | "MTEXT" | "HATCH" | "ATTRIB" | "ATTDEF");
    let has = |tables: &TablesSection, table: usize, attrib: &str| -> Res<bool> {
        match tables.db.alive(id)?.entity.ns.attr(attrib).map_err(ns_err)? {
            Value::String(name) => tables.has(table, &PyVal::Str(name)),
            _ => Ok(false),
        }
    };
    let known = !blind && has(tables, LTYPE, "linetype")?;
    let style_known = !matches!(dxftype.as_str(), "TEXT" | "MTEXT" | "ATTRIB" | "ATTDEF") || has(tables, STYLE, "style")?;
    let record = &mut tables.db.records[id];
    record.entity.ns.set("owner", Value::Null).map_err(ns_err)?;
    record.entity.ns.unprotected_set("handle", Value::Null);
    record.entity.reactors.clear();
    record.entity.appdata.clear();
    record.entity.xdata.clear();
    record.xdict = None;
    record.extra.xdict = None;
    if !known {
        record.entity.ns.set("linetype", Value::String("BYLAYER".to_string())).map_err(ns_err)?;
    }
    if !style_known {
        record.entity.ns.set("style", Value::String("Standard".to_string())).map_err(ns_err)?;
    }
    if dxftype == "HATCH" && is_truthy(&record.entity.ns.attr("associative").map_err(ns_err)?) {
        record.entity.ns.set("associative", Value::from(0)).map_err(ns_err)?;
        for path in record.extra.hatch.iter_mut().flat_map(|h| h.paths.iter_mut()) {
            match path {
                Path::Polyline { source, .. } | Path::Edges { source, .. } => source.clear(),
            }
        }
    }
    for key in ["material_handle", "visualstyle_handle", "plotstyle_enum", "plotstyle_handle"] {
        record.entity.ns.discard(key);
    }
    Ok(())
}

/// `BaseLayout.add_foreign_entity` for an entity of another document; returns
/// the entity that was added to `record`.
pub fn add_foreign_entity(dst: &mut TablesSection, record: Id, src: &mut EntityDb, entity: Id, copy: bool) -> Res<Id> {
    check_foreign_type(src, entity)?;
    let source = if copy {
        copy_entity(src, entity)?
    } else {
        unbind(src, entity)?;
        entity
    };
    let id = transplant(&mut dst.db, src, source);
    remove_dependencies(dst, id)?;
    add_entity(&mut dst.db, record, id)?;
    Ok(id)
}
