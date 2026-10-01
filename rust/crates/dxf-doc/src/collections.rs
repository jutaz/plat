//! Object collections (`ObjectCollection`, `GroupCollection`), layout
//! management (`Layouts.new/rename/delete/set_active_layout`) and `DXFGroup`
//! content handling, plus a standalone `EntityDB` helper for the parity runner.

use crate::audit::Auditor;
use crate::drawing::{required_dict, Drawing, Layout};
use crate::entities::new_tag_storage;
use crate::entitydb::{ns_err, EntityDb, Id, Obj, Res};
use crate::objects::{dict_add, dict_entries, new_object};
use crate::pyval::{PyErr, PyVal};
use crate::tables::BLOCK_RECORD;
use serde_json::{json, Value};
use std::collections::HashSet;

const MAX_NAME_LEN: usize = 255;
const MODEL_KEY: &str = "MODEL";
const MODEL_SPACE_LOWER: &str = "*model_space";
const PAPER_SPACE_LOWER_PREFIX: &str = "*paper_space";
const PAPER_SPACE: &str = "*Paper_Space";
const TMP_PAPER_SPACE_NAME: &str = "*Paper_Space999999";
const LAYOUT_DICT: &str = "ACAD_LAYOUT";
const AUDITOR_VERSION: &str = "AC1027";

/// The object collections of the document that share the `ObjectCollection` logic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coll {
    MLeaderStyles,
    Groups,
}

impl Coll {
    pub fn parse(name: &str) -> Option<Coll> {
        match name {
            "mleader" => Some(Coll::MLeaderStyles),
            "groups" => Some(Coll::Groups),
            _ => None,
        }
    }

    fn dict_name(self) -> &'static str {
        match self {
            Coll::MLeaderStyles => "ACAD_MLEADERSTYLE",
            Coll::Groups => "ACAD_GROUP",
        }
    }

    fn object_type(self) -> &'static str {
        match self {
            Coll::MLeaderStyles => "MLEADERSTYLE",
            Coll::Groups => "GROUP",
        }
    }
}

fn text(value: Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s),
        _ => None,
    }
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn layout_key(name: &str) -> String {
    name.to_uppercase()
}

fn str_attr(db: &EntityDb, id: Id, key: &str) -> Res<Option<String>> {
    Ok(text(db.alive(id)?.entity.ns.get(key, Value::Null).map_err(ns_err)?))
}

/// `validate_name` of `objectcollection.py`.
fn validate_name(name: &str) -> Res<String> {
    let name: String = name.chars().take(MAX_NAME_LEN).collect();
    match dxf_codec::validate::is_valid_table_name(&json!(name)) {
        Ok(true) => Ok(name),
        _ => Err(PyErr::DxfValueError),
    }
}

/// `DXFEntity()` / `DXFEntity.new(handle=...)` stored nowhere.
pub fn new_plain_entity(db: &mut EntityDb, handle: Option<&str>) -> Res<Id> {
    let mut record = new_tag_storage(None)?;
    if let Some(handle) = handle {
        record.entity.ns.unprotected_set("handle", json!(handle));
    }
    Ok(db.push(record))
}

/// `EntityDB.audit` of a database that is not owned by a document.
pub fn audit_standalone(db: &mut EntityDb) -> Res<()> {
    let doc = Drawing::new(AUDITOR_VERSION)?;
    let mut auditor = Auditor::new(&doc)?;
    auditor.audit_entitydb(db)
}

impl Drawing {
    fn coll_dict(&mut self, coll: Coll) -> Res<Id> {
        let root = self.rootdict;
        required_dict(&mut self.tables.db, root, coll.dict_name())
    }

    pub fn coll_len(&mut self, coll: Coll) -> Res<usize> {
        let dict = self.coll_dict(coll)?;
        Ok(dict_entries(&mut self.tables.db, dict)?.len())
    }

    fn coll_find(&mut self, coll: Coll, name: &str) -> Res<Option<String>> {
        let dict = self.coll_dict(coll)?;
        let lower = name.to_lowercase();
        Ok(dict_entries(&mut self.tables.db, dict)?.iter().find(|(k, _)| k.to_lowercase() == lower).map(|(_, h)| h.clone()))
    }

    pub fn coll_is_unique_name(&mut self, coll: Coll, name: &str) -> Res<bool> {
        Ok(self.coll_find(coll, name)?.is_none())
    }

    /// `ObjectCollection.get`.
    pub fn coll_get(&mut self, coll: Coll, name: &str) -> Res<Option<Id>> {
        let Some(handle) = self.coll_find(coll, name)? else { return Ok(None) };
        self.tables.db.get(&handle).map(Some).ok_or(PyErr::Unsupported)
    }

    /// `ObjectCollection._new`.
    fn coll_new_raw(&mut self, coll: Coll, key: &str, attribs: Vec<(&str, Value)>) -> Res<Id> {
        let dict = self.coll_dict(coll)?;
        let owner = self.tables.db.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
        let mut all = attribs;
        all.push(("owner", json!(owner)));
        let id = new_object(&mut self.tables.db, &mut self.objects, coll.object_type(), &all)?;
        let record = self.tables.db.alive_mut(id)?;
        if coll == Coll::Groups {
            record.extra.obj = Some(Obj::Group(Vec::new()));
        }
        record.entity.reactors.clear();
        record.entity.reactors.insert(owner);
        dict_add(&mut self.tables.db, dict, key, id)?;
        Ok(id)
    }

    /// `ObjectCollection.new`.
    pub fn coll_new(&mut self, coll: Coll, name: &str) -> Res<Id> {
        let name = validate_name(name)?;
        if !self.coll_is_unique_name(coll, &name)? {
            return Err(PyErr::DxfValueError);
        }
        self.coll_new_raw(coll, &name, vec![("name", json!(name))])
    }

    /// `ObjectCollection.delete`.
    pub fn coll_delete(&mut self, coll: Coll, name: &str) -> Res<()> {
        let Some(id) = self.coll_get(coll, name)? else { return Ok(()) };
        let mut key = name.to_string();
        if self.tables.db.alive(id)?.entity.ns.is_supported("name") {
            let stored = self.tables.db.alive(id)?.entity.ns.get("name", json!(name)).map_err(ns_err)?;
            key = text(stored).unwrap_or(key);
        }
        let dict = self.coll_dict(coll)?;
        dict_entries(&mut self.tables.db, dict)?.retain(|(k, _)| *k != key);
        self.objects.remove(id);
        self.tables.db.delete_entity(id)
    }

    /// `ObjectCollection.duplicate_entry`.
    pub fn coll_duplicate(&mut self, coll: Coll, name: &str, new_name: &str) -> Res<Id> {
        let entry = self.coll_get(coll, name)?.ok_or(PyErr::DxfValueError)?;
        let new_name = validate_name(new_name)?;
        if self.coll_get(coll, &new_name)?.is_some() {
            self.coll_delete(coll, &new_name)?;
        }
        let new_entry = self.tables.db.duplicate(entry)?;
        self.objects.add_object(new_entry);
        if self.tables.db.alive(new_entry)?.entity.ns.is_supported("name") {
            self.tables.db.set_ns(new_entry, "name", json!(new_name))?;
        }
        let dict = self.coll_dict(coll)?;
        dict_add(&mut self.tables.db, dict, &new_name, new_entry)?;
        let owner = self.tables.db.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
        self.tables.db.set_ns(new_entry, "owner", json!(owner))?;
        let record = self.tables.db.alive_mut(new_entry)?;
        record.entity.reactors.clear();
        record.entity.reactors.insert(owner);
        Ok(new_entry)
    }

    /// `ObjectCollection.clear`: hard owned entries are deleted as well.
    pub fn coll_clear(&mut self, coll: Coll) -> Res<()> {
        let dict = self.coll_dict(coll)?;
        let hard = is_truthy(&self.tables.db.alive(dict)?.entity.ns.attr("hard_owned").map_err(ns_err)?);
        let entries = std::mem::take(dict_entries(&mut self.tables.db, dict)?);
        if hard {
            for (_, handle) in entries {
                if let Some(id) = self.tables.db.get(&handle) {
                    self.objects.remove(id);
                    self.tables.db.delete_entity(id)?;
                }
            }
        }
        Ok(())
    }

    /// `rootdict.add_new_dict(key)`.
    pub fn rootdict_add_new_dict(&mut self, key: &str) -> Res<Id> {
        let owner = self.tables.db.handle_of(self.rootdict)?.ok_or(PyErr::Unsupported)?;
        let id = new_object(&mut self.tables.db, &mut self.objects, "DICTIONARY", &[("owner", json!(owner)), ("hard_owned", json!(false))])?;
        dict_add(&mut self.tables.db, self.rootdict, key, id)?;
        Ok(id)
    }

    /// `Dictionary.__getitem__` (exact key).
    pub fn dict_getitem(&mut self, dict: Id, key: &str) -> Res<Id> {
        let handle = dict_entries(&mut self.tables.db, dict)?.iter().find(|(k, _)| k == key).map(|(_, h)| h.clone()).ok_or(PyErr::DxfKeyError)?;
        self.tables.db.get(&handle).ok_or(PyErr::Unsupported)
    }

    pub fn dict_contains(&mut self, dict: Id, key: &str) -> Res<bool> {
        Ok(dict_entries(&mut self.tables.db, dict)?.iter().any(|(k, _)| k == key))
    }

    pub fn dict_len(&mut self, dict: Id) -> Res<usize> {
        Ok(dict_entries(&mut self.tables.db, dict)?.len())
    }

    // ---- layouts ----

    pub fn layouts_contains(&self, name: &str) -> bool {
        let key = layout_key(name);
        self.layouts.iter().any(|(k, _)| *k == key)
    }

    /// `Layouts.get`: `KeyError` for an unknown layout.
    pub fn layouts_get(&self, name: &str) -> Res<Layout> {
        let key = layout_key(name);
        self.layouts.iter().find(|(k, _)| *k == key).map(|(_, l)| l.clone()).ok_or(PyErr::KeyError)
    }

    pub fn layout_names(&self) -> Vec<String> {
        self.layouts.iter().map(|(_, l)| l.name.clone()).collect()
    }

    pub fn names_in_taborder(&self) -> Res<Vec<String>> {
        let mut named = Vec::new();
        for (_, layout) in &self.layouts {
            let order = self.tables.db.alive(layout.object)?.entity.ns.attr("taborder").map_err(ns_err)?;
            named.push((order.as_i64().unwrap_or(0), layout.name.clone()));
        }
        named.sort();
        Ok(named.into_iter().map(|(_, n)| n).collect())
    }

    fn unique_paperspace_name(&self) -> Res<String> {
        let mut count = 0;
        while self.blocks.contains(&self.tables, &PyVal::Str(format!("{PAPER_SPACE}{count}")))? {
            count += 1;
        }
        Ok(format!("{PAPER_SPACE}{count}"))
    }

    fn layout_dict(&mut self) -> Res<Id> {
        let root = self.rootdict;
        required_dict(&mut self.tables.db, root, LAYOUT_DICT)
    }

    /// `Layouts._add_layout`.
    fn add_layout(&mut self, name: &str, layout: Layout) -> Res<()> {
        let dict = self.layout_dict()?;
        let owner = self.tables.db.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
        self.tables.db.set_ns(layout.object, "name", json!(name))?;
        self.tables.db.set_ns(layout.object, "owner", json!(owner))?;
        let entry = (layout_key(name), Layout { name: name.to_string(), ..layout.clone() });
        match self.layouts.iter_mut().find(|(k, _)| *k == entry.0) {
            Some(slot) => *slot = entry,
            None => self.layouts.push(entry),
        }
        dict_add(&mut self.tables.db, dict, name, layout.object)
    }

    /// `Layouts._discard`.
    fn discard_layout(&mut self, layout: &Layout) -> Res<()> {
        let dict = self.layout_dict()?;
        dict_entries(&mut self.tables.db, dict)?.retain(|(k, _)| *k != layout.name);
        let key = layout_key(&layout.name);
        self.layouts.retain(|(k, _)| *k != key);
        Ok(())
    }

    /// `Layouts.new`.
    pub fn layouts_new(&mut self, name: &str) -> Res<Layout> {
        self.layouts_new_with_attribs(name, Vec::new())
    }

    /// `Layouts.new(name, dxfattribs=...)`.
    pub fn layouts_new_with_attribs(&mut self, name: &str, extra: Vec<(String, Value)>) -> Res<Layout> {
        if !matches!(dxf_codec::validate::is_valid_table_name(&json!(name)), Ok(true)) {
            return Err(PyErr::DxfValueError);
        }
        if self.layouts_contains(name) {
            return Err(PyErr::DxfValueError);
        }
        let dict = self.layout_dict()?;
        let owner = self.tables.db.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
        let taborder = self.layouts.len() as i64 + 1;
        let block_name = self.unique_paperspace_name()?;
        let origin = PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]);
        let record = self.blocks.new_block(&mut self.tables, &PyVal::Str(block_name), &origin, Vec::new())?;
        let record_handle = self.tables.db.handle_of(record)?.ok_or(PyErr::Unsupported)?;
        let mut attribs: Vec<(&str, Value)> = extra.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        if !extra.iter().any(|(k, _)| k == "taborder") {
            attribs.push(("taborder", json!(taborder)));
        }
        attribs.push(("owner", json!(owner)));
        attribs.push(("name", json!(name)));
        attribs.push(("block_record_handle", json!(record_handle)));
        let object = new_object(&mut self.tables.db, &mut self.objects, "LAYOUT", &attribs)?;
        let layout = self.layout_of(object)?;
        let ns = &self.tables.db.alive(object)?.entity.ns;
        let (width, height) = (ns.attr("paper_width").map_err(ns_err)?, ns.attr("paper_height").map_err(ns_err)?);
        self.tables.db.set_ns(object, "limmin", json!([0, 0]))?;
        self.tables.db.set_ns(object, "limmax", json!([width, height]))?;
        self.add_layout(name, layout.clone())?;
        self.layouts_get(name)
    }

    /// `Drawing.new_layout`.
    pub fn new_layout(&mut self, name: &str) -> Res<Layout> {
        if self.layouts_contains(name) {
            return Err(PyErr::DxfValueError);
        }
        self.layouts_new(name)
    }

    /// `Layouts.rename`.
    pub fn layouts_rename(&mut self, old: &str, new: &str) -> Res<()> {
        if layout_key(old) == MODEL_KEY || self.layouts_contains(new) || !self.layouts_contains(old) {
            return Err(PyErr::DxfValueError);
        }
        let layout = self.layouts_get(old)?;
        self.discard_layout(&layout)?;
        self.add_layout(new, layout)
    }

    fn active_layout_key(&self) -> Res<String> {
        let record = self.tables.get(BLOCK_RECORD, &PyVal::Str(PAPER_SPACE.into()))?[0];
        self.tables.db.handle_of(record)?.ok_or(PyErr::Unsupported)
    }

    /// `Layouts.set_active_layout`.
    pub fn layouts_set_active(&mut self, name: &str) -> Res<()> {
        if layout_key(name) == MODEL_KEY {
            return Err(PyErr::DxfValueError);
        }
        let layout = self.layouts_get(name)?;
        let old_key = self.active_layout_key()?;
        if Some(&old_key) == self.tables.db.handle_of(layout.block_record)?.as_ref() {
            return Ok(());
        }
        let block_name = str_attr(&self.tables.db, layout.block_record, "name")?.unwrap_or_default();
        let (active, tmp, target) = (PyVal::Str(PAPER_SPACE.into()), PyVal::Str(TMP_PAPER_SPACE_NAME.into()), PyVal::Str(block_name));
        self.blocks.rename_block(&mut self.tables, &active, &tmp)?;
        self.blocks.rename_block(&mut self.tables, &target, &active)?;
        self.blocks.rename_block(&mut self.tables, &tmp, &target)
    }

    /// `Layouts.delete`.
    pub fn layouts_delete(&mut self, name: &str) -> Res<()> {
        if layout_key(name) == MODEL_KEY {
            return Err(PyErr::DxfValueError);
        }
        let layout = self.layouts_get(name)?;
        if self.layouts.len() < 3 {
            return Err(PyErr::DxfValueError);
        }
        if Some(self.active_layout_key()?) == self.tables.db.handle_of(layout.block_record)? {
            let other = self.layouts.iter().map(|(k, _)| k.clone()).find(|k| *k != layout_key(name) && k != MODEL_KEY);
            if let Some(other) = other {
                self.layouts_set_active(&other)?;
            }
        }
        self.discard_layout(&layout)?;
        self.objects.remove(layout.object);
        self.tables.db.delete_entity(layout.object)?;
        let block_name = str_attr(&self.tables.db, layout.block_record, "name")?.unwrap_or_default();
        self.tables.remove(BLOCK_RECORD, &PyVal::Str(block_name))
    }

    /// `Drawing.delete_layout`.
    pub fn delete_layout(&mut self, name: &str) -> Res<()> {
        if !self.layouts_contains(name) {
            return Err(PyErr::DxfValueError);
        }
        self.layouts_delete(name)
    }

    /// `layout.dxf_layout in doc.objects`.
    pub fn objects_contain(&self, id: Id) -> bool {
        self.objects.ids().contains(&id)
    }

    // ---- groups ----

    /// `GroupCollection.new`.
    pub fn groups_new(&mut self, name: &str, description: &str, selectable: bool) -> Res<Id> {
        if self.coll_get(Coll::Groups, name)?.is_some() {
            return Err(PyErr::DxfValueError);
        }
        let attribs = vec![("description", json!(description)), ("unnamed", json!(0)), ("selectable", json!(i64::from(selectable)))];
        self.coll_new_raw(Coll::Groups, name, attribs)
    }

    pub fn group_data(&self, group: Id) -> Res<Vec<String>> {
        match &self.tables.db.alive(group)?.extra.obj {
            Some(Obj::Group(handles)) => Ok(handles.clone()),
            _ => Err(PyErr::AttributeError),
        }
    }

    fn set_group_data(&mut self, group: Id, handles: Vec<String>) -> Res<()> {
        self.tables.db.alive_mut(group)?.extra.obj = Some(Obj::Group(handles));
        Ok(())
    }

    /// `DXFGroup.__iter__`: the alive entities.
    pub fn group_alive(&self, group: Id) -> Res<Vec<Id>> {
        let db = &self.tables.db;
        Ok(self.group_data(group)?.iter().filter_map(|h| db.get(h)).filter(|&e| db.records[e].entity.alive).collect())
    }

    fn valid_layout_keys(&self) -> Res<Vec<String>> {
        let mut keys = Vec::new();
        for (_, layout) in &self.layouts {
            let name = str_attr(&self.tables.db, layout.block_record, "name")?.unwrap_or_default().to_lowercase();
            if name == MODEL_SPACE_LOWER || name.starts_with(PAPER_SPACE_LOWER_PREFIX) {
                keys.extend(self.tables.db.handle_of(layout.block_record)?);
            }
        }
        Ok(keys)
    }

    fn owner_of(&self, id: Id) -> Option<String> {
        let ns = &self.tables.db.records[id].entity.ns;
        text(ns.get("owner", Value::Null).unwrap_or(Value::Null))
    }

    /// `filter_invalid_entities`.
    fn filter_invalid(&self, entities: &[Id]) -> Res<Vec<Id>> {
        let db = &self.tables.db;
        let valid = self.valid_layout_keys()?;
        let mut out = Vec::new();
        for &id in entities {
            if !db.records[id].entity.alive {
                continue;
            }
            let Some(owner) = self.owner_of(id) else { continue };
            if !valid.is_empty() && !valid.contains(&owner) {
                continue;
            }
            let Some(layout) = db.get(&owner).filter(|&l| db.records[l].entity.alive) else { continue };
            let flag = db.records[layout].entity.ns.get("layout", json!("0")).unwrap_or(json!("0"));
            if flag != json!("0") {
                out.push(id);
            }
        }
        Ok(out)
    }

    fn on_same_layout(&self, entities: &[Id]) -> bool {
        let owners: HashSet<Option<String>> = entities.iter().map(|&e| self.owner_of(e)).collect();
        owners.len() < 2
    }

    /// `DXFGroup._validate_entities`.
    fn validate_group_entities(&self, entities: &[Id]) -> Res<Vec<Id>> {
        let valid = self.filter_invalid(entities)?;
        if valid.len() != entities.len() || !self.on_same_layout(&valid) {
            return Err(PyErr::DxfStructureError);
        }
        Ok(valid)
    }

    fn group_handle(&self, group: Id) -> Res<String> {
        self.tables.db.handle_of(group)?.ok_or(PyErr::Unsupported)
    }

    fn handles_of(&self, entities: &[Id]) -> Res<Vec<String>> {
        entities.iter().map(|&e| self.tables.db.handle_of(e)?.ok_or(PyErr::Unsupported)).collect()
    }

    fn add_group_reactor(&mut self, group: Id, entities: &[Id]) -> Res<()> {
        let handle = self.group_handle(group)?;
        for &e in entities {
            self.tables.db.alive_mut(e)?.entity.reactors.insert(handle.clone());
        }
        Ok(())
    }

    /// `DXFGroup.clear`.
    pub fn group_clear(&mut self, group: Id) -> Res<()> {
        let handle = self.group_handle(group)?;
        for e in self.group_alive(group)? {
            self.tables.db.records[e].entity.reactors.remove(&handle);
        }
        self.set_group_data(group, Vec::new())
    }

    /// `DXFGroup.set_data` (also the end of `edit_data`).
    pub fn group_set_data(&mut self, group: Id, entities: &[Id]) -> Res<()> {
        let valid = self.validate_group_entities(entities)?;
        self.group_clear(group)?;
        self.add_group_reactor(group, &valid)?;
        let handles = self.handles_of(&valid)?;
        self.set_group_data(group, handles)
    }

    /// `DXFGroup.extend`.
    pub fn group_extend(&mut self, group: Id, entities: &[Id]) -> Res<()> {
        let valid = self.validate_group_entities(entities)?;
        let present: HashSet<String> = self.handles_of(&self.group_alive(group)?)?.into_iter().collect();
        let mut fresh = Vec::new();
        for id in valid {
            if !present.contains(&self.tables.db.handle_of(id)?.ok_or(PyErr::Unsupported)?) {
                fresh.push(id);
            }
        }
        self.add_group_reactor(group, &fresh)?;
        let mut data = self.group_data(group)?;
        data.extend(self.handles_of(&fresh)?);
        self.set_group_data(group, data)
    }

    /// `group._data.extend(...)`: no validation.
    pub fn group_push_handles(&mut self, group: Id, handles: &[String]) -> Res<()> {
        let mut data = self.group_data(group)?;
        data.extend(handles.iter().cloned());
        self.set_group_data(group, data)
    }

    /// `DXFGroup.audit` without the auditor log.
    pub fn group_audit(&mut self, group: Id) -> Res<()> {
        let db = &self.tables.db;
        let entities: Vec<Id> = self.group_data(group)?.iter().filter_map(|h| db.get(h)).collect();
        let valid = self.filter_invalid(&entities)?;
        let handles = self.handles_of(&valid)?;
        self.set_group_data(group, handles)?;
        if !self.on_same_layout(&valid) {
            self.group_clear(group)?;
            return Ok(());
        }
        self.add_group_reactor(group, &valid)
    }
}
