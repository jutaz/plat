//! Fixture runner for parity of upstream test_116 (Dictionary API). Every case
//! is an op-script replayed on a `Drawing`; dictionaries loaded from DXF text
//! carry a `Mode` (upstream `MockDoc` or no document at all).
//!
//! Usage: dict_api_runner <input.json> <output.json>

use dxf_codec::xtags::XTags;
use dxf_doc::audit::Auditor;
use dxf_doc::copy_strategy;
use dxf_doc::dict_api::*;
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::objects::load_object;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use dxf_entity::copy::CopySettings;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

const LOAD_VERSION: &str = "AC1015";
const MODEL_SPACE: &str = "*Model_Space";
const ROOT: &str = "root";

#[derive(Clone, Copy)]
enum Mode {
    NoDoc,
    Mock,
}

struct St {
    doc: Drawing,
    names: Vec<(String, Id)>,
    modes: HashMap<Id, Mode>,
    auditor: Option<Auditor>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn flag(step: &Value, key: &str) -> bool {
    step.get(key).and_then(Value::as_bool).unwrap_or(false)
}

impl St {
    fn id(&self, name: &str) -> Res<Id> {
        self.names.iter().find(|(n, _)| n == name).map(|(_, i)| *i).ok_or(PyErr::KeyError)
    }

    fn named(&mut self, name: &str, id: Id) {
        match self.names.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = id,
            None => self.names.push((name.to_string(), id)),
        }
    }

    fn bind(&mut self, step: &Value, id: Id) {
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            self.named(name, id);
        }
    }

    fn resolves(&self, dict: Id) -> bool {
        !self.modes.contains_key(&dict)
    }

    fn enc(&self, entry: Option<Entry>) -> Value {
        match entry {
            None => Value::Null,
            Some(Entry::Str(h)) => json!(["str", h]),
            Some(Entry::Ent(id)) => {
                let name = self.names.iter().find(|(_, i)| *i == id).map_or_else(|| format!("{}?", self.doc.tables.db.records[id].entity.dxftype), |(n, _)| n.clone());
                json!(["ent", name])
            }
        }
    }

    fn attr(&self, id: Id, key: &str) -> Res<Value> {
        self.doc.tables.db.alive(id)?.entity.ns.get(key, Value::Null).map_err(ns_err)
    }

    fn bind_entry(&mut self, step: &Value, entry: &Option<Entry>) {
        if let Some(Entry::Ent(id)) = entry {
            self.bind(step, *id);
        }
    }

    fn with_auditor<T>(&mut self, f: impl FnOnce(&mut Drawing, &mut Auditor) -> Res<T>) -> Res<T> {
        let mut auditor = self.auditor.take().ok_or(PyErr::KeyError)?;
        let out = f(&mut self.doc, &mut auditor);
        self.auditor = Some(auditor);
        out
    }
}

fn step_run(st: &mut St, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    let named = |key: &str, st: &St| step.get(key).and_then(Value::as_str).map(|n| st.id(n));
    let dd = named("d", st);
    let rr = named("ref", st);
    let resolve = dd.as_ref().and_then(|r| r.as_ref().ok()).is_some_and(|&d| st.resolves(d));
    match op {
        "load" => {
            let tags = XTags::from_text(s(step, "text")).map_err(|_| PyErr::DxfStructureError)?;
            let mut record = load_object(LOAD_VERSION, &tags)?;
            // The oracle loader leaves a missing owner tag out of the namespace.
            if record.entity.ns.attr("owner").is_ok_and(|v| v.is_null()) {
                record.entity.ns.discard("owner");
            }
            let id = st.doc.tables.db.push(record);
            st.modes.insert(id, if flag(step, "mock") { Mode::Mock } else { Mode::NoDoc });
            st.bind(step, id);
        }
        "new_virtual" => {
            let handle = step.get("handle").and_then(Value::as_str);
            let owner = step.get("owner").and_then(Value::as_str);
            let id = st.doc.dict_new_virtual(s(step, "type"), handle, owner)?;
            st.bind(step, id);
        }
        "add_line" => {
            let record = st.doc.tables.get(BLOCK_RECORD, &PyVal::Str(MODEL_SPACE.to_string()))?[0];
            let mut args = Args::default();
            for key in ["a", "b"] {
                args.positional.push(PyVal::from_json(&step[key])?);
            }
            let version = st.doc.version.clone();
            let attribs: Attribs = Vec::new();
            let id = factories::add(&mut st.doc.tables.db, &version, record, "add_line", &args, &attribs)?;
            st.bind(step, id);
        }
        "objects_add_dict_default" => {
            let owner = st.doc.tables.db.handle_of(st.id(s(step, "owner_of"))?)?.unwrap_or_default();
            let id = st.doc.objects_add_dictionary_with_default(&owner, s(step, "default"), true)?;
            st.bind(step, id);
        }

        // ---- Dictionary API ----
        "getitem" => {
            let d = st.id(s(step, "d"))?;
            let found = dict_getitem(&mut st.doc.tables.db, d, s(step, "key"), resolve)?;
            st.bind_entry(step, &found);
            return Ok(st.enc(found));
        }
        "get" => {
            let d = st.id(s(step, "d"))?;
            let found = dict_get(&mut st.doc.tables.db, d, s(step, "key"), resolve)?;
            st.bind_entry(step, &found);
            if found.is_none() && !is_with_default(&st.doc.tables.db, d) {
                if let Some(default) = step.get("default") {
                    return Ok(default.clone());
                }
            }
            return Ok(st.enc(found));
        }
        "contains" => return Ok(json!(dict_has_key(&mut st.doc.tables.db, dd.clone().ok_or(PyErr::KeyError)??, s(step, "key"))?)),
        "len" => return Ok(json!(dict_keys(&mut st.doc.tables.db, dd.clone().ok_or(PyErr::KeyError)??)?.len())),
        "keys" => return Ok(json!(dict_keys(&mut st.doc.tables.db, dd.clone().ok_or(PyErr::KeyError)??)?)),
        "items" => {
            let d = st.id(s(step, "d"))?;
            let resolve = st.resolves(d);
            let mut out = Vec::new();
            for key in dict_keys(&mut st.doc.tables.db, d)? {
                let found = dict_get(&mut st.doc.tables.db, d, &key, resolve)?;
                out.push(json!([key, st.enc(found)]));
            }
            return Ok(Value::Array(out));
        }
        "remove" | "del" => {
            let d = st.id(s(step, "d"))?;
            let ctx = match st.modes.get(&d) {
                Some(Mode::NoDoc) => ObjCtx::NoDoc,
                Some(Mode::Mock) => ObjCtx::Mock,
                None => ObjCtx::Doc(&mut st.doc.objects),
            };
            dict_remove(&mut st.doc.tables.db, ctx, d, s(step, "key"))?;
        }
        "discard" => dict_discard(&mut st.doc.tables.db, dd.clone().ok_or(PyErr::KeyError)??, s(step, "key"))?,
        "clear" => {
            let d = st.id(s(step, "d"))?;
            let ctx = match st.modes.get(&d) {
                Some(Mode::NoDoc) => ObjCtx::NoDoc,
                Some(Mode::Mock) => ObjCtx::Mock,
                None => ObjCtx::Doc(&mut st.doc.objects),
            };
            dict_clear(&mut st.doc.tables.db, ctx, d)?;
        }
        "find_key" => {
            let d = st.id(s(step, "d"))?;
            let entry = dict_getitem(&mut st.doc.tables.db, d, s(step, "key"), resolve)?.ok_or(PyErr::DxfKeyError)?;
            return Ok(json!(dict_find_key(&mut st.doc.tables.db, d, &entry)?));
        }
        "add" | "setitem" => {
            let d = st.id(s(step, "d"))?;
            let key = s(step, "key");
            match step.get("handle").and_then(Value::as_str) {
                Some(handle) => dict_add_handle(&mut st.doc.tables.db, d, key, handle)?,
                None => dict_add_entity(&mut st.doc.tables.db, d, key, rr.clone().ok_or(PyErr::KeyError)??)?,
            }
        }
        "add_new_dict" => {
            let id = st.doc.dict_add_new_dict(st.id(s(step, "d"))?, s(step, "key"), flag(step, "hard_owned"))?;
            st.bind(step, id);
        }
        "get_required_dict" => {
            let id = st.doc.dict_get_required_dict(st.id(s(step, "d"))?, s(step, "key"), flag(step, "hard_owned"))?;
            st.bind(step, id);
        }
        "add_dict_var" => {
            let id = st.doc.dict_add_dict_var(st.id(s(step, "d"))?, s(step, "key"), s(step, "value"))?;
            st.bind(step, id);
        }
        "set_or_add_dict_var" => {
            let id = st.doc.dict_set_or_add_dict_var(st.id(s(step, "d"))?, s(step, "key"), s(step, "value"))?;
            st.bind(step, id);
        }
        "add_xrecord" => {
            let id = st.doc.dict_add_xrecord(st.id(s(step, "d"))?, s(step, "key"))?;
            st.bind(step, id);
        }
        "link" => dict_link_object(&mut st.doc.tables.db, dd.clone().ok_or(PyErr::KeyError)??, s(step, "key"), rr.clone().ok_or(PyErr::KeyError)??)?,
        "set_default" => dict_set_default(&mut st.doc.tables.db, dd.clone().ok_or(PyErr::KeyError)??, rr.clone().ok_or(PyErr::KeyError)??)?,
        "set_private_default" => dict_set_private_default(&mut st.doc.tables.db, dd.clone().ok_or(PyErr::KeyError)??, rr.clone().ok_or(PyErr::KeyError)??)?,
        "is_hard_owner" => return Ok(json!(is_hard_owner(&st.doc.tables.db, st.id(s(step, "d"))?)?)),

        // ---- entity access ----
        "attr" => return st.attr(st.id(s(step, "ref"))?, s(step, "key")),
        "hasattr" => return Ok(json!(st.doc.tables.db.alive(st.id(s(step, "ref"))?)?.entity.ns.hasattr(s(step, "key")))),
        "set_attr" => {
            let id = st.id(s(step, "ref"))?;
            let key = s(step, "key");
            if key == "handle" {
                st.doc.tables.db.alive_mut(id)?.entity.ns.unprotected_set(key, step["value"].clone());
            } else {
                st.doc.tables.db.set_ns(id, key, step["value"].clone())?;
            }
        }
        "handle" => return Ok(json!(st.doc.tables.db.handle_of(st.id(s(step, "ref"))?)?)),
        "dxftype" => return Ok(json!(st.doc.tables.db.alive(st.id(s(step, "ref"))?)?.entity.dxftype)),
        "alive" => return Ok(json!(st.doc.tables.db.records[st.id(s(step, "ref"))?].entity.alive)),
        "in_objects" => return Ok(json!(st.doc.objects_contain(st.id(s(step, "ref"))?))),
        "in_db" => {
            let handle = st.doc.tables.db.handle_of(st.id(s(step, "ref"))?)?;
            return Ok(json!(handle.is_some_and(|h| st.doc.tables.db.get(&h).is_some())));
        }
        "has_handle" => return Ok(json!(st.doc.tables.db.handle_of(st.id(s(step, "ref"))?)?.is_some())),
        "handle_eq" => return Ok(json!(st.doc.tables.db.handle_of(st.id(s(step, "a"))?)? == st.doc.tables.db.handle_of(st.id(s(step, "b"))?)?)),
        "same" => return Ok(json!(st.id(s(step, "a"))? == st.id(s(step, "b"))?)),
        "owner_is_handle_of" => {
            let owner = st.attr(st.id(s(step, "ref"))?, "owner")?;
            let handle = st.doc.tables.db.handle_of(st.id(s(step, "of"))?)?;
            return Ok(json!(owner == json!(handle)));
        }
        "get_value" => return st.attr(st.id(s(step, "ref"))?, "value").map(|v| if v.is_null() { json!("") } else { v }),
        "set_value" => st.doc.tables.db.set_ns(st.id(s(step, "ref"))?, "value", step["value"].clone())?,
        "xrecord_reset" => {
            let triples: Vec<Value> = step["tags"].as_array().expect("tags").iter().map(|t| json!(["tag", t[0], t[1]])).collect();
            st.doc.dict_xrecord_reset(st.id(s(step, "ref"))?, &Value::Array(triples))?;
        }
        "xrecord_tags" => {
            let tags = xrecord_tags(&st.doc.tables.db, st.id(s(step, "ref"))?)?;
            let pairs: Vec<Value> = tags.as_array().expect("tags").iter().map(|t| json!([t[1], t[2]])).collect();
            return Ok(Value::Array(pairs));
        }

        // ---- copy / bind ----
        "copy" => {
            let id = copy_strategy::copy(&mut st.doc.tables.db, dd.clone().ok_or(PyErr::KeyError)??, &CopySettings::default(), true)?;
            st.bind(step, id);
        }
        "is_bound" => return Ok(json!(copy_strategy::is_bound(&st.doc.tables.db, st.id(s(step, "ref"))?, true)?)),
        "bind_copy" => st.doc.dict_bind_copy(st.id(s(step, "ref"))?)?,
        "duplicate" => {
            let id = st.doc.dict_duplicate(st.id(s(step, "d"))?)?;
            st.bind(step, id);
        }

        // ---- audit ----
        "auditor" => st.auditor = Some(Auditor::new(&st.doc)?),
        "audit" => {
            let d = st.id(s(step, "d"))?;
            st.with_auditor(|doc, auditor| doc.dict_audit(auditor, d))?;
        }
        "run" => st.with_auditor(|doc, auditor| auditor.run(doc))?,
        "auditor_info" => {
            let auditor = st.auditor.as_ref().ok_or(PyErr::KeyError)?;
            return Ok(json!({
                "len": auditor.errors.len(),
                "errors": auditor.errors.len(),
                "fixes": auditor.fixes.iter().map(|f| f.code).collect::<Vec<_>>(),
            }));
        }
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn run_case(case: &Value) -> Res<Value> {
    let mut st = St { doc: Drawing::new(s(case, "version"))?, names: Vec::new(), modes: HashMap::new(), auditor: None };
    let root = st.doc.rootdict;
    st.named(ROOT, root);
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match step_run(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: dict_api_runner <input.json> <output.json>");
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
