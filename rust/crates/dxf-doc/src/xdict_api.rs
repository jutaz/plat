//! `ezdxf.entities.xdict.ExtensionDict` and the `DXFEntity` surface of upstream
//! test_104_extension_dict and test_110_dxfentity (uuid, set compatibility,
//! `source_of_copy`, `source_block_reference`, `get_layout`, `ocs`, defaults).
//!
//! `run_session` replays an op-script on `Drawing::new(version)`; every step
//! yields `{ok: value}` or `{error: ExcTypeName}`.
//!
//! The Rust entity record has no storage for the dynamic attributes of
//! `DXFEntity` (`_uuid`, `_source_of_copy`, `_source_block_reference`) and no
//! `ExtensionDict` wrapper object (the entity keeps the dictionary id). The
//! session therefore carries them as side tables with the oracle's rules:
//! lazily created uuid, links to destroyed entities read back as `None`, the
//! block reference is set once and only on a virtual entity, a copy gets
//! `source_of_copy` but no block reference. An `ExtensionDict` object is a
//! named slot over the dictionary id (`None` once destroyed).
//!
//! Not ported: Python object identity itself (`is`), reported as id equality.

use crate::dict_api::{dict_add_entity, dict_discard, dict_get, dict_keys, dict_link_object, dict_remove, Entry, ObjCtx};
use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::factories::{self, Args, Attribs};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use crate::tables::BLOCK_RECORD;
use dxf_entity::gfx_api;
use serde_json::{json, Value};
use std::collections::HashMap;

const MODEL_SPACE: &str = "*Model_Space";
const PAPER_SPACE: &str = "*Paper_Space";
const ROUND_DIGITS: f64 = 1e12;

struct Session {
    doc: Drawing,
    names: Vec<(String, Id)>,
    xds: Vec<(String, Option<Id>)>,
    copy_of: HashMap<Id, Id>,
    block_ref: HashMap<Id, Id>,
    uuids: HashMap<Id, u64>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn round(x: f64) -> f64 {
    (x * ROUND_DIGITS).round() / ROUND_DIGITS
}

impl Session {
    fn id(&self, name: &str) -> Res<Id> {
        self.names.iter().find(|(n, _)| n == name).map(|(_, i)| *i).ok_or(PyErr::KeyError)
    }

    fn bind(&mut self, step: &Value, id: Id) {
        let Some(name) = step.get("as").and_then(Value::as_str) else { return };
        match self.names.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = id,
            None => self.names.push((name.to_string(), id)),
        }
    }

    fn bind_xd(&mut self, step: &Value, dict: Option<Id>) {
        let Some(name) = step.get("as").and_then(Value::as_str) else { return };
        match self.xds.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = dict,
            None => self.xds.push((name.to_string(), dict)),
        }
    }

    fn slot(&self, name: &str) -> Res<Option<Id>> {
        self.xds.iter().find(|(n, _)| n == name).map(|(_, d)| *d).ok_or(PyErr::KeyError)
    }

    /// `ExtensionDict.dictionary`: asserts for a destroyed extension dict.
    fn dict_of(&self, step: &Value) -> Res<Id> {
        self.slot(s(step, "xd"))?.ok_or(PyErr::AssertionError)
    }

    fn kill_slots(&mut self, dict: Id) {
        for slot in self.xds.iter_mut().filter(|(_, d)| *d == Some(dict)) {
            slot.1 = None;
        }
    }

    fn alive(&self, id: Id) -> bool {
        self.doc.tables.db.records[id].entity.alive
    }

    fn enc_ent(&self, id: Id) -> Value {
        let name = self.names.iter().find(|(_, i)| *i == id).map_or_else(|| format!("{}?", self.doc.tables.db.records[id].entity.dxftype), |(n, _)| n.clone());
        json!(["ent", name])
    }

    fn enc(&self, entry: Option<Entry>) -> Value {
        match entry {
            None => Value::Null,
            Some(Entry::Str(h)) => json!(["str", h]),
            Some(Entry::Ent(id)) => self.enc_ent(id),
        }
    }

    fn opt_ent(&self, id: Option<Id>) -> Value {
        id.map_or(Value::Null, |id| self.enc_ent(id))
    }

    fn layout_record(&mut self, name: &str) -> Res<Id> {
        let key = match name {
            "msp" => MODEL_SPACE,
            "psp" => PAPER_SPACE,
            other => other,
        };
        Ok(self.doc.tables.get(BLOCK_RECORD, &PyVal::Str(key.to_string()))?[0])
    }

    fn attribs(step: &Value) -> Res<Attribs> {
        let Some(Value::Object(map)) = step.get("attribs") else { return Ok(Vec::new()) };
        map.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect()
    }

    fn uuid(&mut self, id: Id) -> u64 {
        let next = self.uuids.len() as u64 + 1;
        *self.uuids.entry(id).or_insert(next)
    }

    fn entity_xdict(&self, id: Id) -> Res<Option<Id>> {
        Ok(self.doc.tables.db.alive(id)?.extra.xdict)
    }

    fn has_extension_dict(&self, id: Id) -> Res<bool> {
        Ok(self.entity_xdict(id)?.is_some_and(|d| self.alive(d)))
    }

    fn discard_extension_dict(&mut self, id: Id) -> Res<()> {
        if let Some(dict) = self.entity_xdict(id)? {
            self.doc.tables.db.destroy_xdict(dict);
            self.kill_slots(dict);
        }
        self.doc.tables.db.alive_mut(id)?.extra.xdict = None;
        Ok(())
    }

    fn destroy_entity(&mut self, id: Id) {
        let dict = self.doc.tables.db.records[id].extra.xdict.filter(|_| self.alive(id));
        self.doc.tables.db.destroy_tree(id);
        if let Some(dict) = dict {
            self.kill_slots(dict);
        }
        self.copy_of.remove(&id);
        self.block_ref.remove(&id);
    }

    fn new_in_xdict(&mut self, step: &Value, kind: &str) -> Res<Id> {
        let dict = self.dict_of(step)?;
        let owner = self.doc.tables.db.handle_of(dict)?.ok_or(PyErr::AttributeError)?;
        let name = s(step, "name");
        let id = match kind {
            "dictionary" => self.doc.objects_add_dictionary(&owner, step.get("hard_owned").and_then(Value::as_bool).unwrap_or(true))?,
            "xrecord" => self.doc.objects_add_xrecord(&owner)?,
            "dictionary_var" => self.doc.objects_add_dictionary_var(&owner, s(step, "value"))?,
            _ => self.doc.objects_add_placeholder(&owner)?,
        };
        dict_add_entity(&mut self.doc.tables.db, dict, name, id)?;
        Ok(id)
    }

    fn step(&mut self, step: &Value) -> Res<Value> {
        let op = s(step, "op");
        match op {
            "add" => {
                let record = self.layout_record(step.get("layout").and_then(Value::as_str).unwrap_or("msp"))?;
                let mut args = Args::default();
                for key in ["a", "b"] {
                    if let Some(v) = step.get(key) {
                        args.positional.push(PyVal::from_json(v)?);
                    }
                }
                let kind = s(step, "kind");
                let version = self.doc.version.clone();
                let id = factories::add(&mut self.doc.tables.db, &version, record, kind, &args, &Self::attribs(step)?)?;
                self.bind(step, id);
            }
            "new_block" => {
                let Drawing { tables, blocks, .. } = &mut self.doc;
                blocks.new_block(tables, &PyVal::Str(s(step, "name").to_string()), &PyVal::List(vec![PyVal::Float(0.0); 3]), Vec::new())?;
            }
            "new_virtual" => {
                let id = factories::new_virtual(&mut self.doc.tables.db, s(step, "type"), &Vec::new())?;
                self.bind(step, id);
            }
            "new_virtual_object" => {
                let id = self.doc.dict_new_virtual(s(step, "type"), step.get("handle").and_then(Value::as_str), None)?;
                self.bind(step, id);
            }
            "unlink" => {
                let record = self.layout_record(s(step, "layout"))?;
                let id = self.id(s(step, "ref"))?;
                layout_core::unlink_entity(&mut self.doc.tables.db, record, id)?;
            }
            "delete" => {
                let record = self.layout_record(s(step, "layout"))?;
                let id = self.id(s(step, "ref"))?;
                let dict = self.doc.tables.db.records[id].extra.xdict;
                layout_core::delete_entity(&mut self.doc.tables.db, record, id)?;
                if let Some(dict) = dict {
                    self.kill_slots(dict);
                }
            }
            "destroy" => {
                let id = self.id(s(step, "ref"))?;
                self.destroy_entity(id);
            }
            "purge_objects" => self.doc.objects.purge(&self.doc.tables.db),
            // a destroyed object lost its handle, `entity in objects` is False
            "in_objects" => {
                let id = self.id(s(step, "ref"))?;
                return Ok(json!(self.alive(id) && self.doc.objects_contain(id)));
            }
            "alive" => return Ok(json!(self.alive(self.id(s(step, "ref"))?))),
            "handle" => return Ok(json!(self.doc.tables.db.handle_of(self.id(s(step, "ref"))?)?)),
            "dxftype" => return Ok(json!(self.doc.tables.db.alive(self.id(s(step, "ref"))?)?.entity.dxftype)),
            "attr" => {
                let id = self.id(s(step, "ref"))?;
                return self.doc.tables.db.alive(id)?.entity.ns.get(s(step, "key"), Value::Null).map_err(ns_err);
            }
            "get_default" => {
                let id = self.id(s(step, "ref"))?;
                return self.doc.tables.db.alive(id)?.entity.ns.get_default(s(step, "key")).map_err(ns_err);
            }
            "has_app_data" => {
                let id = self.id(s(step, "ref"))?;
                let appid = s(step, "appid");
                return Ok(json!(self.doc.tables.db.alive(id)?.entity.appdata.iter().any(|(k, _)| k == appid)));
            }
            "ocs" => {
                let id = self.id(s(step, "ref"))?;
                let ocs = gfx_api::ocs(&self.doc.tables.db.alive(id)?.entity).map_err(|_| PyErr::TypeError)?;
                let uz = ocs.uz();
                return Ok(json!({"uz": [round(uz.x), round(uz.y), round(uz.z)], "transform": ocs.transform}));
            }

            // ---- DXFEntity: uuid, identity, copy, sources ----
            "uuid" => {
                let (a, b) = (self.id(s(step, "a"))?, self.id(s(step, "b"))?);
                let (first, again, other) = (self.uuid(a), self.uuid(a), self.uuid(b));
                return Ok(json!([first == again, first != other]));
            }
            "set_len" => {
                let mut ids = Vec::new();
                for name in step["refs"].as_array().expect("refs") {
                    let id = self.id(name.as_str().expect("name"))?;
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                return Ok(json!(ids.len()));
            }
            "eq" => return Ok(json!(self.id(s(step, "a"))? == self.id(s(step, "b"))?)),
            "copy" => {
                let id = self.id(s(step, "ref"))?;
                let copy = layout_core::copy_entity(&mut self.doc.tables.db, id)?;
                self.copy_of.insert(copy, id);
                self.bind(step, copy);
            }
            "source_of_copy" => {
                let id = self.id(s(step, "ref"))?;
                return Ok(self.opt_ent(self.copy_of.get(&id).copied().filter(|&src| self.alive(src))));
            }
            "set_source_of_copy" => {
                let (id, src) = (self.id(s(step, "ref"))?, self.id(s(step, "source"))?);
                match self.alive(src) {
                    true => self.copy_of.insert(id, src),
                    false => self.copy_of.remove(&id),
                };
            }
            "del_source_of_copy" => {
                self.copy_of.remove(&self.id(s(step, "ref"))?);
            }
            "has_source_block_reference" => return Ok(json!(self.block_ref.contains_key(&self.id(s(step, "ref"))?))),
            "source_block_reference" => {
                let id = self.id(s(step, "ref"))?;
                return Ok(self.opt_ent(self.block_ref.get(&id).copied().filter(|&r| self.alive(r))));
            }
            "set_source_block_reference" => {
                let (id, insert) = (self.id(s(step, "ref"))?, self.id(s(step, "insert"))?);
                if self.doc.tables.db.handle_of(id)?.is_some() {
                    return Err(PyErr::AssertionError);
                }
                self.block_ref.entry(id).or_insert(insert);
            }
            "del_source_block_reference" => {
                self.block_ref.remove(&self.id(s(step, "ref"))?);
            }
            "get_layout" => {
                let id = self.id(s(step, "ref"))?;
                let Some(record) = layout_core::get_layout(&self.doc.tables.db, id)? else { return Ok(Value::Null) };
                return Ok(self.doc.tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)?);
            }

            // ---- DXFEntity: extension dict ----
            "has_extension_dict" => return Ok(json!(self.has_extension_dict(self.id(s(step, "ref"))?)?)),
            "new_extension_dict" => {
                let id = self.id(s(step, "ref"))?;
                layout_core::new_extension_dict(&mut self.doc.tables.db, &mut self.doc.objects, id)?;
                let dict = self.entity_xdict(id)?;
                self.bind_xd(step, dict);
            }
            "get_extension_dict" => {
                let id = self.id(s(step, "ref"))?;
                if !self.has_extension_dict(id)? {
                    return Err(PyErr::AttributeError);
                }
                let dict = self.entity_xdict(id)?;
                self.bind_xd(step, dict);
            }
            "discard_extension_dict" => self.discard_extension_dict(self.id(s(step, "ref"))?)?,
            "discard_empty_extension_dict" => {
                let id = self.id(s(step, "ref"))?;
                if let Some(dict) = self.entity_xdict(id)? {
                    if dict_keys(&mut self.doc.tables.db, dict)?.is_empty() {
                        self.discard_extension_dict(id)?;
                    }
                }
            }

            // ---- ExtensionDict ----
            "xd_new" => {
                let dict = self.doc.objects_add_dictionary(s(step, "owner"), true)?;
                self.bind_xd(step, Some(dict));
            }
            "xd_wrap" => {
                let dict = self.doc.objects_add_dictionary("0", false)?;
                self.bind_xd(step, Some(dict));
            }
            "xd_dictionary" => {
                let dict = self.dict_of(step)?;
                self.bind(step, dict);
            }
            "xd_dictionary_type" => return Ok(json!(self.doc.tables.db.records[self.dict_of(step)?].entity.dxftype)),
            "xd_handle" => return Ok(json!(self.doc.tables.db.handle_of(self.dict_of(step)?)?)),
            "xd_is_alive" => return Ok(json!(self.slot(s(step, "xd"))?.is_some())),
            "xd_has_valid_dictionary" => return Ok(json!(self.slot(s(step, "xd"))?.is_some_and(|d| self.alive(d)))),
            "xd_owner_is_dict_handle" => {
                let dict = self.dict_of(step)?;
                let id = self.id(s(step, "ref"))?;
                let owner = self.doc.tables.db.alive(id)?.entity.ns.get("owner", Value::Null).map_err(ns_err)?;
                return Ok(json!(owner == json!(self.doc.tables.db.handle_of(dict)?)));
            }
            "xd_len" | "xd_keys" | "xd_contains" => {
                let dict = self.dict_of(step)?;
                let keys = dict_keys(&mut self.doc.tables.db, dict)?;
                return Ok(match op {
                    "xd_len" => json!(keys.len()),
                    "xd_keys" => json!(keys),
                    _ => json!(keys.iter().any(|k| k == s(step, "key"))),
                });
            }
            "xd_get" => {
                let dict = self.dict_of(step)?;
                let found = dict_get(&mut self.doc.tables.db, dict, s(step, "key"), true)?;
                if let Some(Entry::Ent(id)) = found {
                    self.bind(step, id);
                }
                return Ok(self.enc(found));
            }
            "xd_setitem" => {
                let dict = self.dict_of(step)?;
                let id = self.id(s(step, "ref"))?;
                dict_add_entity(&mut self.doc.tables.db, dict, s(step, "key"), id)?;
            }
            "xd_delitem" => {
                let dict = self.dict_of(step)?;
                dict_remove(&mut self.doc.tables.db, ObjCtx::Doc(&mut self.doc.objects), dict, s(step, "key"))?;
            }
            "xd_discard" => {
                let dict = self.dict_of(step)?;
                dict_discard(&mut self.doc.tables.db, dict, s(step, "key"))?;
            }
            "xd_link" => {
                let dict = self.dict_of(step)?;
                let id = self.id(s(step, "ref"))?;
                dict_link_object(&mut self.doc.tables.db, dict, s(step, "key"), id)?;
            }
            "xd_destroy" => {
                let name = s(step, "xd");
                if let Some(dict) = self.slot(name)? {
                    self.doc.tables.db.destroy_xdict(dict);
                    self.kill_slots(dict);
                }
            }
            "xd_add_placeholder" | "xd_add_xrecord" | "xd_add_dictionary" | "xd_add_dictionary_var" => {
                let id = self.new_in_xdict(step, op.trim_start_matches("xd_add_"))?;
                self.bind(step, id);
            }
            _ => return Err(PyErr::Unsupported),
        }
        Ok(Value::Null)
    }
}

pub fn run_session(case: &Value) -> Value {
    let doc = match Drawing::new(s(case, "version")) {
        Ok(doc) => doc,
        Err(e) => return json!({"error": e.to_string()}),
    };
    let mut st = Session { doc, names: Vec::new(), xds: Vec::new(), copy_of: HashMap::new(), block_ref: HashMap::new(), uuids: HashMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match st.step(step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    json!({"ok": out})
}
