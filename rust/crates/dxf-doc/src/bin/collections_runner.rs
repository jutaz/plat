//! Fixture runner for parity of upstream tests 403 (EntityDB), 404b (object
//! collections), 409 (create objects), 413 (dxfgroups) and 415 (layout
//! management). Every case is an op-script; `version == "db"` replays it on a
//! standalone `EntityDb`, any other version on `Drawing::new(version)`.
//!
//! Usage: collections_runner <input.json> <output.json>

use dxf_doc::collections::{audit_standalone, new_plain_entity, Coll};
use dxf_doc::drawing::{Drawing, Layout};
use dxf_doc::entitydb::{ns_err, EntityDb, Id, Kind, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{BLOCK_RECORD, LAYER};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

const DB_MODE: &str = "db";
const DB_SEED: &str = "1";
const MODEL_SPACE: &str = "*Model_Space";
const PAPER_SPACE: &str = "*Paper_Space";
const LAYOUT_DICT: &str = "ACAD_LAYOUT";

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn refs(step: &Value, key: &str) -> Vec<String> {
    step[key].as_array().expect("list").iter().map(|v| v.as_str().expect("ref").to_string()).collect()
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        _ => true,
    }
}

// ---- standalone EntityDB ----

struct DbState {
    db: EntityDb,
    names: HashMap<String, Id>,
}

impl DbState {
    fn id(&self, name: &str) -> Res<Id> {
        self.names.get(name).copied().ok_or(PyErr::KeyError)
    }

    fn name_of(&self, id: Id) -> Value {
        self.names.iter().find(|(_, v)| **v == id).map_or(Value::Null, |(k, _)| json!(k))
    }
}

fn db_step(st: &mut DbState, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        "new" => {
            let id = new_plain_entity(&mut st.db, step.get("handle").and_then(Value::as_str))?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "set" => {
            let id = st.id(s(step, "ref"))?;
            st.db.set_item(s(step, "handle").to_string(), id)?;
        }
        "getitem" => return st.db.get(s(step, "handle")).map(|id| st.name_of(id)).ok_or(PyErr::KeyError),
        "get" => return Ok(st.db.get(s(step, "handle")).map_or(Value::Null, |id| st.name_of(id))),
        "del" => {
            st.db.remove_key(s(step, "handle")).ok_or(PyErr::KeyError)?;
        }
        "len" => return Ok(json!(st.db.map_len())),
        "keys" => return Ok(json!(st.db.items().map(|(h, _)| h.clone()).collect::<Vec<_>>())),
        "values" => return Ok(Value::Array(st.db.items().map(|(_, id)| st.name_of(id)).collect())),
        "items" => return Ok(Value::Array(st.db.items().map(|(h, id)| json!([h, st.name_of(id)])).collect())),
        "contains" => return Ok(json!(st.db.get(s(step, "handle")).is_some())),
        "add" => st.db.add(st.id(s(step, "ref"))?)?,
        "delete_entity" => st.db.delete_entity(st.id(s(step, "ref"))?)?,
        "destroy" => st.db.destroy_tree(st.id(s(step, "ref"))?),
        "discard" => st.db.discard(st.id(s(step, "ref"))?),
        "audit" => audit_standalone(&mut st.db)?,
        "trashcan" => {
            let keys: Vec<String> = st.db.items().map(|(h, _)| h.clone()).collect();
            for index in step["indices"].as_array().expect("indices") {
                let handle = &keys[index.as_u64().expect("index") as usize];
                if let Some(id) = st.db.get(handle) {
                    if st.db.records[id].entity.alive {
                        st.db.destroy_tree(id);
                    }
                    st.db.remove_key(handle);
                }
            }
        }
        "reset_handle" => {
            let id = st.id(s(step, "ref"))?;
            let handle = match step.get("handle_of").and_then(Value::as_str) {
                Some(other) => st.db.handle_of(st.id(other)?)?.unwrap_or_default(),
                None => s(step, "handle").to_string(),
            };
            return Ok(json!(st.db.reset_handle(id, &handle)?));
        }
        "handle" => return Ok(json!(st.db.handle_of(st.id(s(step, "ref"))?)?)),
        "set_handle" => {
            let id = st.id(s(step, "ref"))?;
            st.db.records[id].entity.ns.unprotected_set("handle", step["value"].clone());
        }
        "alive" => return Ok(json!(st.db.records[st.id(s(step, "ref"))?].entity.alive)),
        "query_len" => return Ok(json!(st.db.items().count())),
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

// ---- document ----

struct DocState {
    doc: Drawing,
    names: HashMap<String, Id>,
    handles: HashMap<String, String>,
    layouts: HashMap<String, Layout>,
}

impl DocState {
    fn id(&self, name: &str) -> Res<Id> {
        self.names.get(name).copied().ok_or(PyErr::KeyError)
    }

    fn coll(step: &Value) -> Res<Coll> {
        Coll::parse(s(step, "coll")).ok_or(PyErr::Unsupported)
    }

    fn record_of(&self, layout: &str) -> Res<Id> {
        let name = if layout == "msp" { MODEL_SPACE } else { layout };
        Ok(self.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
    }

    fn bind(&mut self, step: &Value, id: Id) {
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            self.names.insert(name.to_string(), id);
        }
    }

    fn attr(&self, id: Id, key: &str) -> Res<Value> {
        self.doc.tables.db.alive(id)?.entity.ns.get(key, Value::Null).map_err(ns_err)
    }

    fn object_info(&self, id: Id) -> Res<Value> {
        let is_object = matches!(self.doc.tables.db.records[id].kind, Kind::Object);
        Ok(json!({"is_object": is_object, "name": self.attr(id, "name")?}))
    }

    fn comparable(&self, id: Id) -> Res<(Vec<(String, Value)>, Vec<String>)> {
        let record = self.doc.tables.db.alive(id)?;
        let mut attribs: Vec<(String, Value)> = record.entity.ns.ordered_items().into_iter().filter(|(k, _)| k != "handle" && k != "name").collect();
        attribs.sort_by(|a, b| a.0.cmp(&b.0));
        let mut reactors: Vec<String> = record.entity.reactors.iter().cloned().collect();
        reactors.sort();
        Ok((attribs, reactors))
    }

    fn layout_ref(&self, name: &str) -> Res<Layout> {
        self.layouts.get(name).cloned().ok_or(PyErr::KeyError)
    }

    fn layout_dict(&mut self) -> Res<Id> {
        let root = self.doc.rootdict;
        self.doc.dict_getitem(root, LAYOUT_DICT)
    }

    fn layout_info(&mut self, layout: &Layout) -> Res<Value> {
        let name = self.attr(layout.object, "name")?.as_str().unwrap_or_default().to_string();
        let record_name = self.attr(layout.block_record, "name")?.as_str().unwrap_or_default().to_string();
        let dict = self.layout_dict()?;
        let psp = self.doc.tables.get(BLOCK_RECORD, &PyVal::Str(PAPER_SPACE.into()))?[0];
        let record_key = PyVal::Str(record_name.clone());
        Ok(json!({
            "name": name,
            "in_objects": self.doc.objects_contain(layout.object),
            "in_dict": self.doc.dict_contains(dict, &name)?,
            "rec_in_records": self.doc.tables.has(BLOCK_RECORD, &record_key)?,
            "rec_in_blocks": self.doc.blocks.contains(&self.doc.tables, &record_key)?,
            "record_name": record_name,
            "key_is_psp": self.doc.tables.db.handle_of(layout.block_record)? == self.doc.tables.db.handle_of(psp)?,
            "alive": self.doc.tables.db.records[layout.object].entity.alive,
        }))
    }

    fn floats(&self, id: Id, key: &str) -> Res<Value> {
        let value = self.attr(id, key)?;
        Ok(match value {
            Value::Array(items) => Value::Array(items.iter().map(|v| json!(v.as_f64().unwrap_or(0.0))).collect()),
            other => other,
        })
    }
}

fn doc_step(st: &mut DocState, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        // ---- object collection (404b) ----
        "coll_len" | "coll_iter_len" => return Ok(json!(st.doc.coll_len(DocState::coll(step)?)?)),
        "coll_unique" => return Ok(json!(st.doc.coll_is_unique_name(DocState::coll(step)?, s(step, "name"))?)),
        "coll_contains" => return Ok(json!(!st.doc.coll_is_unique_name(DocState::coll(step)?, s(step, "name"))?)),
        "coll_getitem_name" => {
            let id = st.doc.coll_get(DocState::coll(step)?, s(step, "name"))?.ok_or(PyErr::DxfKeyError)?;
            return st.attr(id, "name");
        }
        "coll_get_name" => {
            let id = st.doc.coll_get(DocState::coll(step)?, s(step, "name"))?.ok_or(PyErr::AttributeError)?;
            return st.attr(id, "name");
        }
        "coll_get_is" => {
            let got = st.doc.coll_get(DocState::coll(step)?, s(step, "name"))?;
            return Ok(json!(got == Some(st.id(s(step, "ref"))?)));
        }
        "coll_new" => {
            let id = st.doc.coll_new(DocState::coll(step)?, s(step, "name"))?;
            st.bind(step, id);
            return st.object_info(id);
        }
        "coll_bind" => {
            let id = st.doc.coll_get(DocState::coll(step)?, s(step, "name"))?.ok_or(PyErr::DxfKeyError)?;
            st.bind(step, id);
        }
        "coll_delete" => st.doc.coll_delete(DocState::coll(step)?, s(step, "name"))?,
        "coll_dup" => {
            let id = st.doc.coll_duplicate(DocState::coll(step)?, s(step, "name"), s(step, "new"))?;
            st.bind(step, id);
            return st.object_info(id);
        }
        "coll_clear" => st.doc.coll_clear(DocState::coll(step)?)?,
        "ref_same" => return Ok(json!(st.id(s(step, "a"))? == st.id(s(step, "b"))?)),
        "same_content" => {
            let (a, b) = (st.comparable(st.id(s(step, "a"))?)?, st.comparable(st.id(s(step, "b"))?)?);
            return Ok(json!({"count_gt_1": a.0.len() > 1, "attribs": a.0 == b.0, "reactors": a.1 == b.1}));
        }
        "in_objects" => return Ok(json!(st.doc.objects_contain(st.id(s(step, "ref"))?))),

        // ---- root dictionary (409) ----
        "rootdict_type" => return Ok(json!(st.doc.tables.db.alive(st.doc.rootdict)?.entity.dxftype)),
        "rootdict_add_dict" => {
            let id = st.doc.rootdict_add_new_dict(s(step, "key"))?;
            let root = st.doc.rootdict;
            let owner = st.doc.tables.db.handle_of(root)?;
            return Ok(json!({
                "type": st.doc.tables.db.alive(id)?.entity.dxftype,
                "len": st.doc.dict_len(id)?,
                "in_root": st.doc.dict_contains(root, s(step, "key"))?,
                "owner_ok": st.attr(id, "owner")? == json!(owner),
            }));
        }
        "rootdict_contains" => {
            let root = st.doc.rootdict;
            return Ok(json!(st.doc.dict_contains(root, s(step, "key"))?));
        }
        "plotstyle" => {
            let root = st.doc.rootdict;
            let table = st.doc.dict_getitem(root, "ACAD_PLOTSTYLENAME")?;
            let holder = st.doc.dict_getitem(table, "Normal")?;
            let db = &st.doc.tables.db;
            return Ok(json!([db.alive(table)?.entity.dxftype, db.alive(holder)?.entity.dxftype, st.attr(holder, "owner")? == json!(db.handle_of(table)?)]));
        }
        "layout_dict_hard_owner" => {
            let dict = st.layout_dict()?;
            return Ok(json!(truthy(&st.attr(dict, "hard_owned")?)));
        }

        // ---- layouts (415) ----
        "new_layout" | "layouts_new" => {
            let layout = if op == "new_layout" { st.doc.new_layout(s(step, "name"))? } else { st.doc.layouts_new(s(step, "name"))? };
            if let Some(name) = step.get("as").and_then(Value::as_str) {
                st.layouts.insert(name.to_string(), layout);
            }
        }
        "delete_layout" => st.doc.delete_layout(s(step, "name"))?,
        "layouts_delete" => st.doc.layouts_delete(s(step, "name"))?,
        "layouts_rename" => st.doc.layouts_rename(s(step, "old"), s(step, "new"))?,
        "set_active" => st.doc.layouts_set_active(s(step, "name"))?,
        "layouts_contains" => return Ok(json!(st.doc.layouts_contains(s(step, "name")))),
        "layouts_get_is" => {
            let got = st.doc.layouts_get(s(step, "name"))?;
            return Ok(json!(got.object == st.layout_ref(s(step, "ref"))?.object));
        }
        "layouts_get_name" => return st.attr(st.doc.layouts_get(s(step, "name"))?.object, "name"),
        "layout_names" => return Ok(json!(st.doc.names_in_taborder()?)),
        "layout_info" => {
            let layout = st.layout_ref(s(step, "ref"))?;
            return st.layout_info(&layout);
        }
        "layout_gone" => {
            let layout = st.layout_ref(s(step, "ref"))?;
            let dict = st.layout_dict()?;
            let block = PyVal::Str(s(step, "block").to_string());
            return Ok(json!([
                st.doc.objects_contain(layout.object),
                st.doc.dict_contains(dict, s(step, "name"))?,
                st.doc.tables.db.records[layout.block_record].entity.alive,
                st.doc.blocks.contains(&st.doc.tables, &block)?,
            ]));
        }
        "layout_attribs" => {
            let layout = st.layout_ref(s(step, "ref"))?;
            let dict = st.layout_dict()?;
            let owner_ok = st.attr(layout.object, "owner")? == json!(st.doc.tables.db.handle_of(dict)?);
            return Ok(json!({
                "owner_ok": owner_ok,
                "taborder": st.attr(layout.object, "taborder")?,
                "limmin": st.floats(layout.object, "limmin")?,
                "limmax": st.floats(layout.object, "limmax")?,
            }));
        }

        // ---- groups (413) ----
        "new_block" => {
            let doc = &mut st.doc;
            doc.blocks.new_block(&mut doc.tables, &PyVal::Str(s(step, "name").to_string()), &PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]), Vec::new())?;
        }
        "add_entity" => {
            let record = st.record_of(s(step, "layout"))?;
            let mut args = Args::default();
            for key in ["a", "b"] {
                if let Some(v) = step.get(key) {
                    args.positional.push(PyVal::from_json(v)?);
                }
            }
            let version = st.doc.version.clone();
            let attribs: Attribs = Vec::new();
            let id = factories::add(&mut st.doc.tables.db, &version, record, s(step, "kind"), &args, &attribs)?;
            let handle = st.doc.tables.db.handle_of(id)?.unwrap_or_default();
            st.handles.insert(s(step, "as").to_string(), handle);
            st.bind(step, id);
        }
        "layer" => {
            let id = st.doc.tables.get(LAYER, &PyVal::Str(s(step, "name").to_string()))?[0];
            let handle = st.doc.tables.db.handle_of(id)?.unwrap_or_default();
            st.handles.insert(s(step, "as").to_string(), handle);
            st.bind(step, id);
        }
        "destroy" => st.doc.tables.db.destroy_tree(st.id(s(step, "ref"))?),
        "groups_new" => {
            let id = st.doc.groups_new(s(step, "name"), "", true)?;
            st.bind(step, id);
        }
        "group_edit" => {
            let group = st.id(s(step, "group"))?;
            let mut entities = st.doc.group_alive(group)?;
            for name in refs(step, "append") {
                entities.push(st.id(&name)?);
            }
            st.doc.group_set_data(group, &entities)?;
        }
        "group_extend" => {
            let group = st.id(s(step, "group"))?;
            let entities = refs(step, "refs").iter().map(|n| st.id(n)).collect::<Res<Vec<_>>>()?;
            st.doc.group_extend(group, &entities)?;
        }
        "group_push" => {
            let group = st.id(s(step, "group"))?;
            let handles: Vec<String> = refs(step, "refs").iter().map(|n| st.handles.get(n).cloned().ok_or(PyErr::KeyError)).collect::<Res<_>>()?;
            st.doc.group_push_handles(group, &handles)?;
        }
        "group_audit" => st.doc.group_audit(st.id(s(step, "group"))?)?,
        "group_len" => return Ok(json!(st.doc.group_data(st.id(s(step, "group"))?)?.len())),
        "group_types" => {
            let alive = st.doc.group_alive(st.id(s(step, "group"))?)?;
            let db = &st.doc.tables.db;
            return Ok(json!(alive.iter().map(|&id| db.records[id].entity.dxftype.clone()).collect::<Vec<_>>()));
        }
        "group_handles" => {
            let group = st.id(s(step, "group"))?;
            let alive = st.doc.group_alive(group)?;
            return Ok(json!(alive.iter().map(|&id| st.doc.tables.db.handle_of(id)).collect::<Res<Vec<_>>>()?.len()));
        }
        "group_contains" => {
            let group = st.id(s(step, "group"))?;
            let handle = st.handles.get(s(step, "ref")).cloned().ok_or(PyErr::KeyError)?;
            let alive = st.doc.group_alive(group)?;
            let handles = alive.iter().map(|&id| st.doc.tables.db.handle_of(id)).collect::<Res<Vec<_>>>()?;
            return Ok(json!(handles.contains(&Some(handle))));
        }
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn run_case(case: &Value) -> Res<Value> {
    let version = s(case, "version");
    let steps = case["steps"].as_array().expect("steps");
    let mut out = Vec::new();
    if version == DB_MODE {
        let mut st = DbState { db: EntityDb::new(DB_SEED)?, names: HashMap::new() };
        for step in steps {
            out.push(match db_step(&mut st, step) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            });
        }
        return Ok(json!(out));
    }
    let mut st = DocState { doc: Drawing::new(version)?, names: HashMap::new(), handles: HashMap::new(), layouts: HashMap::new() };
    for step in steps {
        out.push(match doc_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: collections_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let results: Vec<Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let value = match run_case(c) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
