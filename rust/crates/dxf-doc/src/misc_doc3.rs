//! Leftovers of upstream test_418 (duplicate / copy of entities with an
//! extension dictionary, `origin_of_copy`), test_312 (audit of moved and
//! copied compound entities) and test_219 (default attributes of entities
//! created in a `VirtualLayout`). Op-script sessions on `Drawing::new`.
//!
//! The Rust entity record has no `_source_of_copy` slot: the session keeps it
//! as a side table with the oracle's `origin_of_copy` rule.
//!
//! Not ported: `Insert.virtual_entities()` keeping the extension dictionary of
//! the block entity (the explode path rebuilds entities from attribute dumps);
//! the same virtual copy is reproduced with `copy()`.

use crate::audit::Auditor;
use crate::dict_api::{dict_get, dict_keys, Entry};
use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::factories::{self, Args, Attribs};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use crate::query;
use crate::tables::BLOCK_RECORD;
use serde_json::{json, Value};
use std::collections::HashMap;

const MODEL_SPACE: &str = "*Model_Space";

struct Session {
    doc: Drawing,
    names: Vec<(String, Id)>,
    copy_of: HashMap<Id, Id>,
    virtuals: HashMap<String, Vec<Id>>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step.get(key).and_then(Value::as_str).unwrap_or_else(|| panic!("step needs {key}"))
}

impl Session {
    fn id(&self, name: &str) -> Res<Id> {
        self.names.iter().rev().find(|(n, _)| n == name).map(|(_, i)| *i).ok_or(PyErr::KeyError)
    }

    fn bind(&mut self, step: &Value, id: Id) {
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            self.names.push((name.to_string(), id));
        }
    }

    fn name_of(&self, id: Id) -> Value {
        self.names.iter().rev().find(|(_, i)| *i == id).map_or(Value::Null, |(n, _)| json!(n))
    }

    fn alive(&self, id: Id) -> bool {
        self.doc.tables.db.records[id].entity.alive
    }

    fn msp(&self) -> Res<Id> {
        Ok(self.doc.tables.get(BLOCK_RECORD, &PyVal::Str(MODEL_SPACE.to_string()))?[0])
    }

    fn layout(&self, step: &Value) -> Res<Id> {
        match step.get("layout").and_then(Value::as_str) {
            None | Some("msp") => self.msp(),
            Some("psp") => Ok(self.doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Paper_Space".to_string()))?[0]),
            Some(name) => Ok(self.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0]),
        }
    }

    fn flush_pending(&mut self) {
        for id in std::mem::take(&mut self.doc.tables.db.pending_objects) {
            self.doc.objects.add_object(id);
        }
    }

    fn is_virtual(&self, id: Id) -> Res<bool> {
        Ok(self.doc.tables.db.handle_of(id)?.is_none())
    }

    fn origin_of_copy(&self, id: Id) -> Option<Id> {
        let mut source = self.copy_of.get(&id).copied().filter(|&e| self.alive(e));
        while let Some(src) = source {
            if !self.is_virtual(src).unwrap_or(false) {
                break;
            }
            source = self.copy_of.get(&src).copied().filter(|&e| self.alive(e));
        }
        source
    }

    fn xdict_info(&mut self, step: &Value) -> Res<Value> {
        let id = self.id(s(step, "ref"))?;
        let db = &mut self.doc.tables.db;
        let Some(dict) = db.alive(id)?.extra.xdict.filter(|&d| db.records[d].entity.alive) else {
            return Ok(Value::Null);
        };
        let handle = db.handle_of(id)?;
        let owner = db.alive(dict)?.entity.ns.attr("owner").map_err(ns_err)?;
        let owner_state = match (&owner, &handle) {
            (Value::Null, _) => Value::Null,
            (Value::String(o), Some(h)) if o == h => json!("self"),
            _ => json!("other"),
        };
        let keys = dict_keys(db, dict)?;
        let mut types = Vec::new();
        let mut entries = Vec::new();
        for key in &keys {
            let Some(Entry::Ent(entry)) = dict_get(db, dict, key, true)? else { continue };
            types.push(json!(db.records[entry].entity.dxftype));
            entries.push(entry);
        }
        let other = match step.get("other").and_then(Value::as_str) {
            Some(name) => {
                let other = self.id(name)?;
                json!(self.doc.tables.db.records[other].extra.xdict == Some(dict))
            }
            None => Value::Null,
        };
        Ok(json!({
            "owner": owner_state,
            "keys": keys,
            "types": types,
            "same_dict": other,
            "dict_in_objects": self.alive(dict) && self.doc.objects_contain(dict),
            "entries_in_objects": entries.iter().map(|&e| self.alive(e) && self.doc.objects_contain(e)).collect::<Vec<_>>(),
        }))
    }

    fn sub_info(&self, id: Id) -> Res<Value> {
        let db = &self.doc.tables.db;
        let rec = db.alive(id)?;
        let bound = |sub: Id| -> bool { db.handle_of(sub).ok().flatten().is_some_and(|h| db.get(&h) == Some(sub)) };
        Ok(json!({
            "subs": rec.extra.subs.iter().map(|&v| bound(v)).collect::<Vec<_>>(),
            "seqend": rec.extra.seqend.map(bound),
        }))
    }

    fn step(&mut self, step: &Value) -> Res<Value> {
        let version = self.doc.version.clone();
        match s(step, "op") {
            "add" => {
                let mut args = Args::default();
                for key in ["a", "b", "c"] {
                    if let Some(v) = step.get(key) {
                        args.positional.push(PyVal::from_json(v)?);
                    }
                }
                let attribs: Attribs = match step.get("attribs") {
                    Some(Value::Object(map)) => map.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect::<Res<_>>()?,
                    _ => Vec::new(),
                };
                let id = match step.get("vl").and_then(Value::as_str) {
                    Some(vl) => {
                        let id = factories::add_virtual(&mut self.doc.tables.db, &version, s(step, "kind"), &args, &attribs)?;
                        self.virtuals.entry(vl.to_string()).or_default().push(id);
                        id
                    }
                    None => {
                        let record = self.layout(step)?;
                        factories::add(&mut self.doc.tables.db, &version, record, s(step, "kind"), &args, &attribs)?
                    }
                };
                self.bind(step, id);
            }
            "new_xdict" => {
                let id = self.id(s(step, "ref"))?;
                layout_core::new_extension_dict(&mut self.doc.tables.db, &mut self.doc.objects, id)?;
            }
            "xdict_add" => {
                let id = self.id(s(step, "ref"))?;
                let added = layout_core::xdict_add(&mut self.doc.tables.db, &mut self.doc.objects, id, s(step, "name"), s(step, "kind"))?;
                self.bind(step, added);
            }
            "duplicate" => {
                let id = self.id(s(step, "ref"))?;
                let copy = layout_core::duplicate_entity(&mut self.doc.tables.db, id)?;
                self.flush_pending();
                self.copy_of.insert(copy, id);
                self.bind(step, copy);
            }
            "copy" => {
                let id = self.id(s(step, "ref"))?;
                let copy = layout_core::copy_entity(&mut self.doc.tables.db, id)?;
                self.copy_of.insert(copy, id);
                self.bind(step, copy);
            }
            "add_entity" => {
                let record = self.layout(step)?;
                let id = self.id(s(step, "ref"))?;
                layout_core::add_entity(&mut self.doc.tables.db, record, id)?;
                self.flush_pending();
            }
            "xdict_info" => return self.xdict_info(step),
            "sub_info" => return self.sub_info(self.id(s(step, "ref"))?),
            "is_virtual" => return Ok(json!(self.is_virtual(self.id(s(step, "ref"))?)?)),
            "source_of_copy" => {
                let id = self.id(s(step, "ref"))?;
                return Ok(self.copy_of.get(&id).copied().filter(|&e| self.alive(e)).map_or(Value::Null, |e| self.name_of(e)));
            }
            "origin_of_copy" => return Ok(self.origin_of_copy(self.id(s(step, "ref"))?).map_or(Value::Null, |e| self.name_of(e))),
            "attr" => {
                let id = self.id(s(step, "ref"))?;
                return self.doc.tables.db.alive(id)?.entity.ns.attr(s(step, "key")).map_err(ns_err);
            }
            "has" => {
                let id = self.id(s(step, "ref"))?;
                return Ok(json!(self.doc.tables.db.alive(id)?.entity.ns.hasattr(s(step, "key"))));
            }
            "set" => {
                let id = self.id(s(step, "ref"))?;
                self.doc.tables.db.alive_mut(id)?.entity.ns.set(s(step, "key"), step["value"].clone()).map_err(ns_err)?;
            }
            "audit_entity" => {
                let id = self.id(s(step, "ref"))?;
                if !self.alive(id) {
                    return Err(PyErr::TypeError);
                }
                let mut auditor = Auditor::new(&self.doc)?;
                auditor.audit_entity(&mut self.doc.tables, id)?;
                return Ok(json!([!auditor.errors.is_empty(), !auditor.fixes.is_empty()]));
            }
            "db_len" => return Ok(json!(self.doc.tables.db.map_len())),
            "len" => return Ok(json!(layout_core::entities(&self.doc.tables.db, self.layout(step)?).len())),
            "last" => {
                let list = layout_core::entities(&self.doc.tables.db, self.layout(step)?);
                let last = *list.last().ok_or(PyErr::IndexError)?;
                self.bind(step, last);
            }
            "owner_is_layout" => {
                let id = self.id(s(step, "ref"))?;
                let record = self.layout(step)?;
                let owner = self.doc.tables.db.alive(id)?.entity.ns.attr("owner").map_err(ns_err)?;
                return Ok(json!(Some(owner.as_str().map(str::to_string)) == Some(self.doc.tables.db.handle_of(record)?)));
            }
            "in_db" => {
                let id = self.id(s(step, "ref"))?;
                let db = &self.doc.tables.db;
                return Ok(json!(db.handle_of(id)?.is_some_and(|h| db.get(&h) == Some(id))));
            }
            "vl_len" => return Ok(json!(self.virtuals.get(s(step, "vl")).map_or(0, Vec::len))),
            "vl_copy_all" | "vl_move_all" => {
                let record = self.layout(step)?;
                let name = s(step, "vl").to_string();
                let mut space = self.virtuals.remove(&name).unwrap_or_default();
                let copy = s(step, "op") == "vl_copy_all";
                let result = query::virtual_to_layout(&mut self.doc.tables.db, &mut space, record, copy);
                self.virtuals.insert(name, space);
                result?;
                self.flush_pending();
            }
            _ => return Err(PyErr::Unsupported),
        }
        Ok(Value::Null)
    }
}

pub fn run_session(case: &Value) -> Value {
    let version = case.get("version").and_then(Value::as_str).unwrap_or("AC1027");
    let doc = match Drawing::new(version) {
        Ok(doc) => doc,
        Err(e) => return json!({"error": e.to_string()}),
    };
    let mut st = Session { doc, names: Vec::new(), copy_of: HashMap::new(), virtuals: HashMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match st.step(step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    json!({"ok": out})
}
