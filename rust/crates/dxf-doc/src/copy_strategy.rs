//! `CopyStrategy.copy` (`src/ezdxf/entities/copy.py`) over the entity
//! database, plus the `factory.unbind` / `factory.is_bound` helpers
//! (`src/ezdxf/entities/factory.py`).
//!
//! Entities that cannot be copied (`DXFTagStorage`) raise `CopyNotSupported`;
//! the DICTIONARY copy ignores them or re-raises, following
//! `ignore_copy_errors_in_linked_entities`.

use crate::entitydb::{ns_err, EntityDb, Id, Obj, Res};
use crate::layout_core::{get_layout, unlink_entity};
use crate::objects::dict_add;
use crate::pyval::PyErr;
use dxf_entity::copy::{copy_entity, CopySettings, COPY_NOT_SUPPORTED};
use serde_json::Value;

const UNKNOWN_HANDLE_BASE: u64 = 0xFFFF_0000;

fn is_hard_owned(db: &EntityDb, id: Id) -> bool {
    match db.records[id].entity.ns.attr("hard_owned") {
        Ok(Value::Bool(b)) => b,
        Ok(Value::Number(n)) => n.as_i64().is_some_and(|n| n != 0),
        _ => false,
    }
}

/// `CopyStrategy(settings).copy(entity)`: the copy is not stored in the
/// database and resides in no layout.
pub fn copy(db: &mut EntityDb, id: Id, settings: &CopySettings, has_doc: bool) -> Res<Id> {
    let record = db.alive(id)?;
    if matches!(record.extra.obj, Some(Obj::Storage { .. })) {
        return Err(PyErr::Named(COPY_NOT_SUPPORTED));
    }
    if settings.copy_extension_dict && has_doc && record.xdict.is_some() {
        return Err(PyErr::AssertionError);
    }
    let xdict = record.extra.xdict.filter(|&d| db.records[d].entity.alive);
    let mut clone = record.clone();
    clone.entity = copy_entity(&record.entity, settings).map_err(|_| PyErr::AttributeError)?;
    clone.xdict = None;
    clone.extra.xdict = None;
    clone.extra.children.clear();
    if !settings.copy_proxy_graphic {
        clone.extra.proxy_graphic = None;
    }
    if settings.copy_extension_dict && has_doc {
        if let Some(dict) = xdict {
            clone.extra.xdict = Some(copy(db, dict, settings, has_doc)?);
        }
    }
    if matches!(clone.extra.obj, Some(Obj::Dict { .. })) && is_hard_owned(db, id) {
        let entries = match &mut clone.extra.obj {
            Some(Obj::Dict { entries, .. }) => std::mem::take(entries),
            _ => Vec::new(),
        };
        for (key, handle) in entries {
            let Some(entry) = db.get(&handle).filter(|&e| db.records[e].entity.alive) else { continue };
            match copy(db, entry, settings, has_doc) {
                Ok(copied) => clone.extra.children.push((key, copied)),
                Err(PyErr::Named(COPY_NOT_SUPPORTED)) if settings.ignore_copy_errors_in_linked_entities => {}
                Err(e) => return Err(e),
            }
        }
    }
    let subs = std::mem::take(&mut clone.extra.subs);
    let seqend = clone.extra.seqend.take();
    for sub in subs {
        let copied = copy(db, sub, settings, has_doc)?;
        clone.extra.subs.push(copied);
    }
    clone.extra.seqend = seqend.map(|s| copy(db, s, settings, has_doc)).transpose()?;
    Ok(db.push(clone))
}

/// Keys of the extension dictionary (`get_extension_dict().keys()`); the
/// entries of a virtual copy are the not yet bound children.
pub fn xdict_keys(db: &EntityDb, id: Id) -> Res<Vec<String>> {
    let dict = db.alive(id)?.extra.xdict.filter(|&d| db.records[d].entity.alive).ok_or(PyErr::AttributeError)?;
    let record = &db.records[dict];
    let mut keys: Vec<String> = match &record.extra.obj {
        Some(Obj::Dict { entries, .. }) => entries.iter().map(|(k, _)| k.clone()).collect(),
        _ => Vec::new(),
    };
    keys.extend(record.extra.children.iter().map(|(k, _)| k.clone()));
    Ok(keys)
}

/// `xdict.dictionary[key] = UnknownEntity()`: an entity that cannot be copied.
pub fn xdict_add_unknown(db: &mut EntityDb, id: Id, key: &str) -> Res<()> {
    let dict = db.alive(id)?.extra.xdict.filter(|&d| db.records[d].entity.alive).ok_or(PyErr::AttributeError)?;
    let record = crate::entities::new_tag_storage(None)?;
    let unknown = db.push(record);
    // The oracle entity is virtual: register it without consuming a handle.
    let handle = format!("{UNKNOWN_HANDLE_BASE:X}{:X}", unknown);
    db.reset_handle(unknown, &handle)?;
    dict_add(db, dict, key, unknown)
}

/// `factory.is_bound(entity, doc)` for an entity whose `doc` is `doc`
/// (`has_doc`) or `None`.
pub fn is_bound(db: &EntityDb, id: Id, has_doc: bool) -> Res<bool> {
    if !db.records[id].entity.alive {
        return Ok(false);
    }
    let Some(handle) = db.handle_of(id)? else { return Ok(false) };
    Ok(has_doc && db.get(&handle).is_some())
}

/// `factory.unbind(entity)`: a virtual entity without handle, owner and doc.
pub fn unbind(db: &mut EntityDb, id: Id, has_doc: bool) -> Res<()> {
    if !db.records[id].entity.alive || !has_doc || db.handle_of(id)?.is_none() {
        return Ok(());
    }
    if !db.alive(id)?.entity.ns.attr("owner").map_err(ns_err)?.is_null() {
        match get_layout(db, id) {
            Ok(Some(layout)) => unlink_entity(db, layout, id)?,
            Ok(None) | Err(PyErr::KeyError) => {}
            Err(e) => return Err(e),
        }
    }
    let extra = &db.records[id].extra;
    let subs: Vec<Id> = extra.subs.iter().copied().chain(extra.seqend).collect();
    for sub in subs {
        unbind(db, sub, true)?;
    }
    db.discard(id);
    Ok(())
}
