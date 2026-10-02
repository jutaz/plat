//! `ezdxf.entities.dictionary` API (upstream test_116_dictionary): `Dictionary`
//! add / get / remove / discard / clear / keys / items / find_key,
//! `add_new_dict` / `add_dict_var` / `add_xrecord` / `set_or_add_dict_var` /
//! `link_dxf_object` / `get_required_dict`, `Dictionary.audit`,
//! `DictionaryWithDefault` (default entry, `set_default`, audit), the
//! DICTIONARYVAR / XRECORD helpers and the copy / bind of hard owned entries.
//!
//! The Rust dictionary stores handle strings only. An entry resolves to an
//! entity when the entity database holds the handle (`resolve`); a dictionary of
//! a mock document (`ObjCtx::Mock`, upstream `MockDoc`) never resolves.
//!
//! Not ported: storing a virtual entity without handle in a dictionary (the
//! Rust entry is the handle), the entry of a destroyed entity reads back as its
//! handle string once the entity left the database, and the post-audit job of
//! `DictionaryWithDefault.audit` while the entity database is locked inside
//! `Auditor.run` (that dispatch lives in `audit.rs`, which has no OBJECTS
//! section access).

use crate::audit::{entity_str, Auditor};
use crate::drawing::Drawing;
use crate::entities::bind;
use crate::entitydb::{ns_err, parse_hex_py, EntityDb, Id, Kind, Obj, Res};
use crate::layout_core::{duplicate_entity, is_graphic_entity};
use crate::objects::{dict_entries, new_object, ObjectsSection};
use crate::pyval::PyErr;
use dxf_codec::text::items_from_json;
use serde_json::{json, Value};

const WITH_DEFAULT: &str = "ACDBDICTIONARYWDFLT";
pub const CREATED_MISSING_OBJECT: i64 = 112;
pub const INVALID_DICTIONARY_ENTRY: i64 = 213;
const TYPE_ERROR: PyErr = PyErr::Named("DXFTypeError");

/// A dictionary value: an unresolved handle string or an entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Str(String),
    Ent(Id),
}

/// What `Dictionary.doc.objects` is for the dictionary.
pub enum ObjCtx<'a> {
    /// `doc is None`.
    NoDoc,
    /// The oracle's `MockDoc`: `objects.delete_entity` does nothing.
    Mock,
    Doc(&'a mut ObjectsSection),
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// `Dictionary.is_hard_owner`.
pub fn is_hard_owner(db: &EntityDb, dict: Id) -> Res<bool> {
    Ok(truthy(&db.alive(dict)?.entity.ns.attr("hard_owned").map_err(ns_err)?))
}

pub fn is_with_default(db: &EntityDb, dict: Id) -> bool {
    db.records[dict].entity.dxftype == WITH_DEFAULT
}

/// `Dictionary.keys` (the not yet bound copies of a virtual copy included).
pub fn dict_keys(db: &mut EntityDb, dict: Id) -> Res<Vec<String>> {
    let mut keys: Vec<String> = dict_entries(db, dict)?.iter().map(|(k, _)| k.clone()).collect();
    keys.extend(db.records[dict].extra.children.iter().map(|(k, _)| k.clone()));
    Ok(keys)
}

/// `key in dictionary`.
pub fn dict_has_key(db: &mut EntityDb, dict: Id, key: &str) -> Res<bool> {
    Ok(dict_keys(db, dict)?.iter().any(|k| k == key))
}

fn lookup(db: &mut EntityDb, dict: Id, key: &str, resolve: bool) -> Res<Option<Entry>> {
    let handle = dict_entries(db, dict)?.iter().find(|(k, _)| k == key).map(|(_, h)| h.clone());
    if let Some(handle) = handle {
        let found = if resolve { db.get(&handle) } else { None };
        return Ok(Some(found.map_or(Entry::Str(handle), Entry::Ent)));
    }
    Ok(db.records[dict].extra.children.iter().find(|(k, _)| k == key).map(|(_, c)| Entry::Ent(*c)))
}

/// `Dictionary.get(key)`; a `DictionaryWithDefault` falls back to its default.
pub fn dict_get(db: &mut EntityDb, dict: Id, key: &str, resolve: bool) -> Res<Option<Entry>> {
    if let Some(entry) = lookup(db, dict, key, resolve)? {
        return Ok(Some(entry));
    }
    if is_with_default(db, dict) {
        return Ok(db.records[dict].extra.dict_default.map(Entry::Ent));
    }
    Ok(None)
}

/// `Dictionary.__getitem__`: `DXFKeyError` for a missing key, except for a
/// `DictionaryWithDefault`.
pub fn dict_getitem(db: &mut EntityDb, dict: Id, key: &str, resolve: bool) -> Res<Option<Entry>> {
    let found = dict_get(db, dict, key, resolve)?;
    if found.is_none() && !is_with_default(db, dict) {
        return Err(PyErr::DxfKeyError);
    }
    Ok(found)
}

fn put(db: &mut EntityDb, dict: Id, key: &str, handle: String) -> Res<()> {
    let entries = dict_entries(db, dict)?;
    match entries.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = handle,
        None => entries.push((key.to_string(), handle)),
    }
    Ok(())
}

/// `Dictionary.add(key, "<handle>")`: `DXFValueError` for an invalid handle.
pub fn dict_add_handle(db: &mut EntityDb, dict: Id, key: &str, handle: &str) -> Res<()> {
    if parse_hex_py(handle).is_none() {
        return Err(PyErr::DxfValueError);
    }
    put(db, dict, key, handle.to_string())
}

/// `Dictionary.add(key, entity)`: graphical entities raise `DXFTypeError`.
pub fn dict_add_entity(db: &mut EntityDb, dict: Id, key: &str, entity: Id) -> Res<()> {
    if is_graphic_entity(db, entity) {
        return Err(TYPE_ERROR);
    }
    let handle = db.handle_of(entity)?.ok_or(PyErr::Unsupported)?;
    put(db, dict, key, handle)
}

/// `Dictionary.link_dxf_object`.
pub fn dict_link_object(db: &mut EntityDb, dict: Id, name: &str, obj: Id) -> Res<()> {
    if is_graphic_entity(db, obj) || db.records[obj].kind != Kind::Object {
        return Err(TYPE_ERROR);
    }
    dict_add_entity(db, dict, name, obj)?;
    let owner = db.handle_of(dict)?.map_or(Value::Null, Value::String);
    db.set_ns(obj, "owner", owner)
}

/// `Dictionary.discard`.
pub fn dict_discard(db: &mut EntityDb, dict: Id, key: &str) -> Res<()> {
    dict_entries(db, dict)?.retain(|(k, _)| k != key);
    db.records[dict].extra.children.retain(|(k, _)| k != key);
    Ok(())
}

/// `ObjectsSection.delete_entity`: `ValueError` if the entity is not in the
/// entity space, `KeyError` if the database has no entry.
fn delete_object(db: &mut EntityDb, objects: &mut ObjectsSection, id: Id) -> Res<()> {
    if !objects.ids().contains(&id) {
        return Err(PyErr::ValueError);
    }
    objects.remove(id);
    db.delete_entity(id)
}

/// `Dictionary.remove`: a hard owner destroys the entry first.
pub fn dict_remove(db: &mut EntityDb, ctx: ObjCtx<'_>, dict: Id, key: &str) -> Res<()> {
    if !dict_has_key(db, dict, key)? {
        return Err(PyErr::DxfKeyError);
    }
    if is_hard_owner(db, dict)? {
        match ctx {
            ObjCtx::NoDoc => return Err(PyErr::AssertionError),
            ObjCtx::Mock => {}
            ObjCtx::Doc(objects) => match lookup(db, dict, key, true)? {
                Some(Entry::Ent(id)) => delete_object(db, objects, id)?,
                _ => return Err(PyErr::ValueError),
            },
        }
    }
    dict_discard(db, dict, key)
}

/// `Dictionary.clear`: a hard owner destroys its entries first.
pub fn dict_clear(db: &mut EntityDb, ctx: ObjCtx<'_>, dict: Id) -> Res<()> {
    if is_hard_owner(db, dict)? {
        match ctx {
            ObjCtx::NoDoc => return Err(PyErr::AttributeError),
            ObjCtx::Mock => {}
            ObjCtx::Doc(objects) => {
                for key in dict_keys(db, dict)? {
                    if let Some(Entry::Ent(id)) = lookup(db, dict, &key, true)? {
                        delete_object(db, objects, id)?;
                    }
                }
            }
        }
    }
    dict_entries(db, dict)?.clear();
    db.records[dict].extra.children.clear();
    Ok(())
}

/// `Dictionary.find_key`: the key of the first entry that is `entry`, else `""`.
pub fn dict_find_key(db: &mut EntityDb, dict: Id, entry: &Entry) -> Res<String> {
    for key in dict_keys(db, dict)? {
        let found = match entry {
            Entry::Str(handle) => lookup(db, dict, &key, false)? == Some(Entry::Str(handle.clone())),
            Entry::Ent(id) => lookup(db, dict, &key, true)? == Some(Entry::Ent(*id)),
        };
        if found {
            return Ok(key);
        }
    }
    Ok(String::new())
}

/// `DictionaryWithDefault.set_default`.
pub fn dict_set_default(db: &mut EntityDb, dict: Id, default: Id) -> Res<()> {
    let handle = db.handle_of(default)?.map_or(Value::Null, Value::String);
    db.alive_mut(dict)?.extra.dict_default = Some(default);
    db.set_ns(dict, "default", handle)
}

/// `dictionary._default = entity` without touching `dxf.default`.
pub fn dict_set_private_default(db: &mut EntityDb, dict: Id, default: Id) -> Res<()> {
    db.alive_mut(dict)?.extra.dict_default = Some(default);
    Ok(())
}

pub fn xrecord_tags(db: &EntityDb, id: Id) -> Res<Value> {
    match &db.alive(id)?.extra.obj {
        Some(Obj::Xrecord(tags)) => Ok(Value::Array(tags.iter().map(|t| t.to_json()).collect())),
        _ => Err(PyErr::AttributeError),
    }
}

impl Drawing {
    fn dict_handle(&self, id: Id) -> Res<String> {
        self.tables.db.handle_of(id)?.ok_or(PyErr::Unsupported)
    }

    fn flush_pending_objects(&mut self) {
        for id in std::mem::take(&mut self.tables.db.pending_objects) {
            self.objects.add_object(id);
        }
    }

    /// `ObjectsSection.add_dictionary`.
    pub fn objects_add_dictionary(&mut self, owner: &str, hard_owned: bool) -> Res<Id> {
        new_object(&mut self.tables.db, &mut self.objects, "DICTIONARY", &[("owner", json!(owner)), ("hard_owned", json!(hard_owned))])
    }

    /// `ObjectsSection.add_dictionary_with_default`.
    pub fn objects_add_dictionary_with_default(&mut self, owner: &str, default: &str, hard_owned: bool) -> Res<Id> {
        let attribs = [("owner", json!(owner)), ("default", json!(default)), ("hard_owned", json!(hard_owned))];
        new_object(&mut self.tables.db, &mut self.objects, WITH_DEFAULT, &attribs)
    }

    /// `ObjectsSection.add_dictionary_var`.
    pub fn objects_add_dictionary_var(&mut self, owner: &str, value: &str) -> Res<Id> {
        new_object(&mut self.tables.db, &mut self.objects, "DICTIONARYVAR", &[("owner", json!(owner)), ("value", json!(value))])
    }

    /// `ObjectsSection.add_xrecord`.
    pub fn objects_add_xrecord(&mut self, owner: &str) -> Res<Id> {
        new_object(&mut self.tables.db, &mut self.objects, "XRECORD", &[("owner", json!(owner))])
    }

    /// `ObjectsSection.add_placeholder`.
    pub fn objects_add_placeholder(&mut self, owner: &str) -> Res<Id> {
        new_object(&mut self.tables.db, &mut self.objects, "ACDBPLACEHOLDER", &[("owner", json!(owner))])
    }

    /// An object that Python keeps virtual (`factory.new(...)`, `Dictionary.new`):
    /// not part of the OBJECTS section, with the given handle and owner.
    pub fn dict_new_virtual(&mut self, dxftype: &str, handle: Option<&str>, owner: Option<&str>) -> Res<Id> {
        let id = new_object(&mut self.tables.db, &mut self.objects, dxftype, &[])?;
        self.objects.remove(id);
        if let Some(handle) = handle {
            self.tables.db.reset_handle(id, handle)?;
        }
        if let Some(owner) = owner {
            self.tables.db.set_ns(id, "owner", json!(owner))?;
        }
        Ok(id)
    }

    /// `Dictionary.add_new_dict`.
    pub fn dict_add_new_dict(&mut self, dict: Id, key: &str, hard_owned: bool) -> Res<Id> {
        let owner = self.dict_handle(dict)?;
        let id = self.objects_add_dictionary(&owner, hard_owned)?;
        dict_add_entity(&mut self.tables.db, dict, key, id)?;
        Ok(id)
    }

    /// `Dictionary.add_dict_var`.
    pub fn dict_add_dict_var(&mut self, dict: Id, key: &str, value: &str) -> Res<Id> {
        let owner = self.dict_handle(dict)?;
        let id = self.objects_add_dictionary_var(&owner, value)?;
        dict_add_entity(&mut self.tables.db, dict, key, id)?;
        Ok(id)
    }

    /// `Dictionary.add_xrecord`.
    pub fn dict_add_xrecord(&mut self, dict: Id, key: &str) -> Res<Id> {
        let owner = self.dict_handle(dict)?;
        let id = self.objects_add_xrecord(&owner)?;
        dict_add_entity(&mut self.tables.db, dict, key, id)?;
        Ok(id)
    }

    /// `Dictionary.set_or_add_dict_var`.
    pub fn dict_set_or_add_dict_var(&mut self, dict: Id, key: &str, value: &str) -> Res<Id> {
        if !dict_has_key(&mut self.tables.db, dict, key)? {
            return self.dict_add_dict_var(dict, key, value);
        }
        match dict_get(&mut self.tables.db, dict, key, true)? {
            Some(Entry::Ent(id)) => {
                self.tables.db.set_ns(id, "value", json!(value))?;
                Ok(id)
            }
            _ => Err(PyErr::AttributeError),
        }
    }

    /// `Dictionary.get_required_dict`.
    pub fn dict_get_required_dict(&mut self, dict: Id, key: &str, hard_owned: bool) -> Res<Id> {
        match dict_get(&mut self.tables.db, dict, key, true)? {
            None => self.dict_add_new_dict(dict, key, hard_owned),
            Some(Entry::Ent(id)) if matches!(self.tables.db.records[id].extra.obj, Some(Obj::Dict { .. })) => Ok(id),
            Some(_) => Err(PyErr::DxfStructureError),
        }
    }

    /// `Dictionary.audit` / `DictionaryWithDefault.audit` (entity database not locked).
    pub fn dict_audit(&mut self, auditor: &mut Auditor, dict: Id) -> Res<()> {
        if !self.tables.db.records[dict].entity.alive {
            return Ok(());
        }
        if is_with_default(&self.tables.db, dict) {
            let default = self.tables.db.records[dict].extra.dict_default;
            if default.map_or(true, |d| !self.tables.db.records[d].entity.alive) {
                let owner = self.dict_handle(dict)?;
                let placeholder = self.objects_add_placeholder(&owner)?;
                dict_set_default(&mut self.tables.db, dict, placeholder)?;
                let message = format!("Created missing default object in {}.", entity_str(&self.tables, dict));
                auditor.fixed_error(CREATED_MISSING_OBJECT, message, None);
            }
        }
        let items = dict_entries(&mut self.tables.db, dict)?.clone();
        let mut trash: Vec<String> = Vec::new();
        for (key, handle) in items {
            let db = &self.tables.db;
            let invalid = match db.get(&handle) {
                None => true,
                Some(id) if !db.records[id].entity.alive => true,
                Some(id) => db.handle_of(id)?.map_or(true, |h| db.get(&h).is_none()),
            };
            if invalid {
                trash.push(key);
            }
        }
        dict_entries(&mut self.tables.db, dict)?.retain(|(k, _)| !trash.contains(k));
        for key in trash {
            let message = format!("Removed entry \"{key}\" with invalid handle in {}", entity_str(&self.tables, dict));
            auditor.fixed_error(INVALID_DICTIONARY_ENTRY, message, Some(dict));
        }
        Ok(())
    }

    /// `factory.bind(copy, doc)` followed by `doc.objects.add_object(copy)`.
    pub fn dict_bind_copy(&mut self, id: Id) -> Res<()> {
        bind(&mut self.tables.db, id)?;
        self.flush_pending_objects();
        self.objects.add_object(id);
        Ok(())
    }

    /// `EntityDB.duplicate_entity` of a DXF object: the copy joins the OBJECTS section.
    pub fn dict_duplicate(&mut self, id: Id) -> Res<Id> {
        let copy = duplicate_entity(&mut self.tables.db, id)?;
        self.flush_pending_objects();
        self.objects.add_object(copy);
        Ok(copy)
    }

    /// `XRecord.reset(tags)`.
    pub fn dict_xrecord_reset(&mut self, id: Id, tags: &Value) -> Res<()> {
        let items = items_from_json(tags).map_err(|_| PyErr::ValueError)?;
        match &mut self.tables.db.alive_mut(id)?.extra.obj {
            Some(Obj::Xrecord(payload)) => {
                *payload = items;
                Ok(())
            }
            _ => Err(PyErr::AttributeError),
        }
    }
}
