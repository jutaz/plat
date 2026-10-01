//! Fixture runner for `ezdxf.entities.copy` / `ezdxf.entities.factory`
//! (upstream test_142_copy_strategy.py, test_114_factory.py).
//!
//! A case is either flat (`{"fn": ..., "args": [...]}`) or an op-script
//! (`{"version": ..., "steps": [...]}`) replayed on `Drawing::new(version)`;
//! every step yields `{ok: value}` or `{error: ExcTypeName}`.
//!
//! The runner lives in `dxf-doc` (not `dxf-entity`): copying linked entities
//! and binding need the entity database, and `dxf-doc` depends on `dxf-entity`.
//!
//! Usage: copy_factory_runner <input.json> <output.json>

use dxf_codec::xtags::XTags;
use dxf_doc::copy_strategy;
use dxf_doc::drawing::Drawing;
use dxf_doc::entities::{self, bind, create_db_entry, new_gfx};
use dxf_doc::entitydb::{ns_err, Id, Res};
use dxf_doc::layout_core;
use dxf_doc::pyval::PyErr;
use dxf_doc::tables::{py_err, BLOCK_RECORD};
use dxf_doc::PyVal;
use dxf_entity::copy::CopySettings;
use dxf_entity::factory;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;

const LOAD_VERSION: &str = "AC1027";

struct State {
    doc: Drawing,
    names: HashMap<String, Id>,
    /// Entities whose `doc` is the document.
    with_doc: HashSet<Id>,
    /// `source_of_copy` of the copies.
    sources: HashMap<Id, Id>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn named(st: &State, step: &Value, key: &str) -> Res<Id> {
    st.names.get(s(step, key)).copied().ok_or(PyErr::KeyError)
}

fn msp(st: &State) -> Res<Id> {
    Ok(st.doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".to_string()))?[0])
}

fn pairs_to_triples(tags: &Value) -> Value {
    Value::Array(tags.as_array().expect("tags").iter().map(|t| json!(["tag", t[0], t[1]])).collect())
}

fn attribs(step: &Value) -> Vec<(String, Value)> {
    match step.get("dxfattribs") {
        Some(Value::Object(map)) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => Vec::new(),
    }
}

fn register(st: &mut State, step: &Value, id: Id, with_doc: bool) {
    if with_doc {
        st.with_doc.insert(id);
    }
    if let Some(name) = step.get("as").and_then(Value::as_str) {
        st.names.insert(name.to_string(), id);
    }
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        "add_line" | "add_point" => {
            let mut all = attribs(step);
            let (key, value) = if op == "add_line" { ("start", &step["a"]) } else { ("location", &step["a"]) };
            all.push((key.to_string(), json!([value[0], value[1], 0.0])));
            if op == "add_line" {
                all.push(("end".to_string(), json!([step["b"][0], step["b"][1], 0.0])));
            }
            let id = create_db_entry(&mut st.doc.tables.db, if op == "add_line" { "LINE" } else { "POINT" }, all)?;
            let record = msp(st)?;
            layout_core::add_entity(&mut st.doc.tables.db, record, id)?;
            register(st, step, id, true);
        }
        "new" => {
            let record = new_gfx(s(step, "type"), Vec::new())?;
            let id = st.doc.tables.db.push(record);
            register(st, step, id, false);
        }
        "load" => {
            let tags = XTags::from_text(s(step, "text")).map_err(|_| PyErr::DxfStructureError)?;
            let record = entities::load_any(LOAD_VERSION, &tags)?;
            let id = st.doc.tables.db.push(record);
            register(st, step, id, false);
        }
        "create_db_entry" => {
            let id = create_db_entry(&mut st.doc.tables.db, s(step, "type"), attribs(step))?;
            register(st, step, id, true);
        }
        "bind" => {
            let id = named(st, step, "ref")?;
            bind(&mut st.doc.tables.db, id)?;
            st.with_doc.insert(id);
        }
        "add_entity" => {
            let id = named(st, step, "ref")?;
            let record = msp(st)?;
            layout_core::add_entity(&mut st.doc.tables.db, record, id)?;
        }
        "unbind" => {
            let id = named(st, step, "ref")?;
            let has_doc = st.with_doc.contains(&id);
            copy_strategy::unbind(&mut st.doc.tables.db, id, has_doc)?;
            if st.doc.tables.db.records[id].entity.alive && has_doc && st.doc.tables.db.handle_of(id)?.is_none() {
                st.with_doc.remove(&id);
            }
        }
        "destroy" => {
            let id = named(st, step, "ref")?;
            st.doc.tables.db.destroy_tree(id);
        }
        "doc" => {
            let id = named(st, step, "ref")?;
            st.doc.tables.db.alive(id)?;
            return Ok(json!(st.with_doc.contains(&id)));
        }
        "is_alive" => {
            let id = named(st, step, "ref")?;
            return Ok(json!(st.doc.tables.db.records[id].entity.alive));
        }
        "is_virtual" => {
            let id = named(st, step, "ref")?;
            let handle = st.doc.tables.db.handle_of(id)?;
            return Ok(json!(!st.with_doc.contains(&id) || handle.is_none()));
        }
        "is_bound" => {
            let id = named(st, step, "ref")?;
            return Ok(json!(copy_strategy::is_bound(&mut st.doc.tables.db, id, st.with_doc.contains(&id))?));
        }
        "in_db" => {
            let id = named(st, step, "ref")?;
            let handle = st.doc.tables.db.handle_of(id)?;
            return Ok(json!(handle.is_some_and(|h| st.doc.tables.db.get(&h).is_some())));
        }
        "dxftype" => {
            let id = named(st, step, "ref")?;
            return Ok(json!(st.doc.tables.db.alive(id)?.entity.dxftype));
        }
        "attr" => {
            let id = named(st, step, "ref")?;
            return st.doc.tables.db.alive(id)?.entity.ns.attr(s(step, "key")).map_err(ns_err);
        }
        "set" => {
            let id = named(st, step, "ref")?;
            st.doc.tables.db.set_ns(id, s(step, "key"), step["value"].clone())?;
        }
        "same" => return Ok(json!(named(st, step, "a")? == named(st, step, "b")?)),
        "copy" => {
            let id = named(st, step, "ref")?;
            let settings = CopySettings::from_json(step.get("settings").unwrap_or(&Value::Null)).map_err(|e| py_err(&e))?;
            let has_doc = st.with_doc.contains(&id);
            let copied = copy_strategy::copy(&mut st.doc.tables.db, id, &settings, has_doc)?;
            if settings.set_source_of_copy {
                st.sources.insert(copied, id);
            }
            register(st, step, copied, has_doc);
        }
        "is_copy" | "source_is" => {
            let id = named(st, step, "ref")?;
            let source = st.sources.get(&id).copied().filter(|&src| st.doc.tables.db.records[src].entity.alive);
            if op == "is_copy" {
                return Ok(json!(source.is_some()));
            }
            return Ok(json!(source == Some(named(st, step, "other")?)));
        }
        "has_extension_dict" => {
            let id = named(st, step, "ref")?;
            let db = &st.doc.tables.db;
            let dict = db.alive(id)?.extra.xdict;
            return Ok(json!(dict.is_some_and(|d| db.records[d].entity.alive)));
        }
        "new_xdict" => {
            let id = named(st, step, "ref")?;
            layout_core::new_extension_dict(&mut st.doc.tables.db, &mut st.doc.objects, id)?;
        }
        "xdict_add_unknown" => {
            let id = named(st, step, "ref")?;
            copy_strategy::xdict_add_unknown(&mut st.doc.tables.db, id, s(step, "key"))?;
        }
        "xdict_add" => {
            let id = named(st, step, "ref")?;
            layout_core::xdict_add(&mut st.doc.tables.db, &mut st.doc.objects, id, s(step, "key"), s(step, "kind"))?;
        }
        "xdict_keys" => {
            let id = named(st, step, "ref")?;
            return Ok(json!(copy_strategy::xdict_keys(&st.doc.tables.db, id)?));
        }
        "set_xdata" | "set_app_data" => {
            let id = named(st, step, "ref")?;
            let tags = pairs_to_triples(&step["tags"]);
            if op == "set_xdata" {
                st.doc.tables.db.alive_mut(id)?.entity.set_xdata(s(step, "appid"), &tags).map_err(|e| py_err(&e))?;
            } else {
                dxf_doc::docops::set_app_data(&mut st.doc, id, s(step, "appid"), &tags)?;
            }
        }
        "has_xdata" | "get_xdata" | "has_app_data" | "get_app_data" => {
            let id = named(st, step, "ref")?;
            let entity = &st.doc.tables.db.alive(id)?.entity;
            let appid = s(step, "appid");
            let result = match op {
                "has_xdata" => entity.has_xdata(appid).map(|b| json!(b)),
                "get_xdata" => entity.get_xdata(appid).map(|v| json!(v)),
                "has_app_data" => entity.has_app_data(appid).map(|b| json!(b)),
                _ => entity.get_app_data(appid).map(|v| json!(v)),
            };
            return result.map_err(|e| py_err(&e));
        }
        "set_reactors" => {
            let id = named(st, step, "ref")?;
            let handles = step["handles"].as_array().expect("handles").iter().map(|h| h.as_str().expect("handle").to_string()).collect();
            st.doc.tables.db.alive_mut(id)?.entity.set_reactors(handles).map_err(|e| py_err(&e))?;
        }
        "get_reactors" => {
            let id = named(st, step, "ref")?;
            return st.doc.tables.db.alive(id)?.entity.get_reactors().map(|v| json!(v)).map_err(|e| py_err(&e));
        }
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn run_script(case: &Value) -> Res<Value> {
    let doc = Drawing::new(s(case, "version"))?;
    let mut st = State { doc, names: HashMap::new(), with_doc: HashSet::new(), sources: HashMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match run_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}

fn run_flat(case: &Value) -> Res<Value> {
    let args = case["args"].as_array().expect("args");
    let text = |i: usize| args[i].as_str().expect("string arg");
    match s(case, "fn") {
        "is_registered" => Ok(json!(factory::is_registered(text(0)))),
        "class_dxftype" => Ok(json!(factory::class_dxftype(text(0)))),
        "registry" => Ok(json!(factory::ENTITY_CLASSES.as_slice())),
        "settings" => {
            let settings = CopySettings::from_json(&args[0]).map_err(|e| py_err(&e))?;
            Ok(json!([
                settings.reset_handles,
                settings.copy_extension_dict,
                settings.copy_xdata,
                settings.copy_appdata,
                settings.copy_reactors,
                settings.copy_proxy_graphic,
                settings.set_source_of_copy,
                settings.ignore_copy_errors_in_linked_entities
            ]))
        }
        _ => Err(PyErr::Unsupported),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: copy_factory_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let results: Vec<Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let run = if c.get("fn").is_some() { run_flat(c) } else { run_script(c) };
            let value = match run {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
