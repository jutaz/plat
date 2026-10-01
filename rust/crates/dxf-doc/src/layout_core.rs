//! Layout core: the entity management of `BaseLayout` / `BlockRecord`
//! (add, unlink, delete, move), the entity level `copy_to_layout` /
//! `move_to_layout` and `EntityDB.duplicate_entity`. A layout is addressed by
//! its BLOCK_RECORD id, the entity space lives in `Extra::space`.

use crate::blocks::{self, layer_handles};
use crate::entities::{bind, export_entity};
use crate::entitydb::{ns_err, EntityDb, Id, Kind, Obj, Res};
use crate::pyval::PyErr;
use crate::tables::{dxf_type_error, TablesSection};
use serde_json::Value;

const MODEL_SPACE: &str = "*model_space";
const PAPER_SPACE: &str = "*paper_space";

/// `is_graphic_entity`: BLOCK and ENDBLK are no `DXFGraphic`, neither are
/// table entries and objects.
pub fn is_graphic_entity(db: &EntityDb, id: Id) -> bool {
    let record = &db.records[id];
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
