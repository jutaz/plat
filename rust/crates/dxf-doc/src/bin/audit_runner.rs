//! Fixture runner for the `Auditor` (upstream test_424_audit): replays an
//! op-script on `Drawing::new(version)` and reports after every step the
//! auditor state (`fixes`/`errors` as `[code, message]`) and the queried values.
//!
//! Usage: audit_runner <input.json> <output.json>

use dxf_doc::audit::{Auditor, BlockCycleDetector, ErrorEntry};
use dxf_doc::drawing::Drawing;
use dxf_doc::entities::new_gfx;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::layout_core;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;

struct State {
    doc: Drawing,
    auditor: Auditor,
    names: HashMap<String, Id>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn record_of(st: &State, layout: &str) -> Res<Id> {
    let name = if layout == "msp" { "*Model_Space" } else { layout };
    Ok(st.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
}

fn entity(st: &State, step: &Value) -> Res<Id> {
    st.names.get(s(step, "ref")).copied().ok_or(PyErr::KeyError)
}

fn attribs_of(step: &Value) -> Res<Attribs> {
    let Some(Value::Object(map)) = step.get("dxfattribs") else { return Ok(Vec::new()) };
    map.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect()
}

fn entries(list: &[ErrorEntry]) -> Value {
    json!(list.iter().map(|e| json!([e.code, e.message])).collect::<Vec<_>>())
}

fn values(st: &State, step: &Value) -> Value {
    let Some(keys) = step.get("keys").and_then(Value::as_array).filter(|k| !k.is_empty()) else { return Value::Null };
    let id = st.names[s(step, "ref")];
    let record = &st.doc.tables.db.records[id];
    let mut out = Map::new();
    out.insert("alive".into(), json!(record.entity.alive));
    for key in keys {
        let key = key.as_str().expect("key");
        let value = if record.entity.alive { record.entity.ns.get(key, Value::Null).unwrap_or(Value::Null) } else { Value::Null };
        out.insert(key.to_string(), value);
    }
    Value::Object(out)
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        "new_block" => {
            let State { doc, names, .. } = st;
            let id = doc.blocks.new_block(&mut doc.tables, &PyVal::Str(s(step, "name").to_string()), &PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]), Vec::new())?;
            names.insert(format!("@{}", s(step, "name")), id);
        }
        _ if op.starts_with("add_") && !matches!(op, "add_entity" | "add_layer") => {
            let record = record_of(st, s(step, "layout"))?;
            let mut args = Args::default();
            for key in ["a", "b"] {
                if let Some(v) = step.get(key) {
                    args.positional.push(PyVal::from_json(v)?);
                }
            }
            let version = st.doc.version.clone();
            let id = factories::add(&mut st.doc.tables.db, &version, record, op, &args, &attribs_of(step)?)?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "new_entity" => {
            let attribs = attribs_of(step)?.iter().map(|(k, v)| Ok((k.clone(), dxf_doc::tables::to_json(v)?))).collect::<Res<Vec<_>>>()?;
            let id = st.doc.tables.db.push(new_gfx(s(step, "type"), attribs)?);
            st.names.insert(s(step, "as").to_string(), id);
        }
        "inject_tag_storage" => {
            let record = record_of(st, s(step, "layout"))?;
            let id = st.doc.tables.db.push(dxf_doc::entities::new_tag_storage(None)?);
            st.doc.tables.db.records[record].extra.space.push(id);
        }
        "add_entity" => {
            let record = record_of(st, s(step, "layout"))?;
            let id = entity(st, step)?;
            layout_core::add_entity(&mut st.doc.tables.db, record, id)?;
        }
        "bypass" => {
            let id = entity(st, step)?;
            st.doc.tables.db.records[id].entity.ns.unprotected_set(s(step, "key"), step["value"].clone());
        }
        "add_layer" => {
            let linetype = Some(PyVal::Str(s(step, "linetype").to_string()));
            st.doc.tables.add_layer(&PyVal::Str(s(step, "name").to_string()), None, linetype, None, None, None, Vec::new())?;
        }
        "check" => {
            let id = entity(st, step)?;
            let t = &mut st.doc.tables;
            let a = &mut st.auditor;
            match s(step, "name") {
                "color_index" => a.check_entity_color_index(t, id)?,
                "lineweight" => a.check_entity_lineweight(t, id)?,
                "layer_name" => a.check_for_valid_layer_name(t, id)?,
                "owner" => a.check_owner_exist(t, id)?,
                "text_style" => a.check_text_style(t, id)?,
                other => panic!("unknown check {other}"),
            }
        }
        "audit_entity" => {
            let id = entity(st, step)?;
            st.auditor.audit_entity(&mut st.doc.tables, id)?;
        }
        "empty_trashcan" => st.auditor.empty_trashcan(&mut st.doc.tables),
        "reset" => st.auditor.reset(&mut st.doc.tables),
        "new_auditor" => st.auditor = Auditor::new(&st.doc)?,
        "doc_audit" => {
            st.auditor = Auditor::new(&st.doc)?;
            st.auditor.run(&mut st.doc)?;
        }
        "cycles" => st.auditor.check_block_reference_cycles(&mut st.doc.tables)?,
        "detector" => {
            let blocks: HashMap<String, HashSet<String>> = step["data"]
                .as_object()
                .expect("data")
                .iter()
                .map(|(k, v)| (k.clone(), v.as_array().expect("set").iter().map(|n| n.as_str().expect("name").to_string()).collect()))
                .collect();
            let detector = BlockCycleDetector { blocks };
            let result: Map<String, Value> = step["query"].as_array().expect("query").iter().map(|n| (n.as_str().expect("name").to_string(), json!(detector.has_cycle(n.as_str().expect("name"))))).collect();
            return Ok(Value::Object(result));
        }
        "len" => {
            let record = record_of(st, s(step, "layout"))?;
            return Ok(json!(layout_core::entities(&st.doc.tables.db, record).len()));
        }
        "destroy_layout" => {
            let records: Vec<Id> = match s(step, "which") {
                "msp" => vec![record_of(st, "msp")?],
                _ => st
                    .doc
                    .layouts
                    .iter()
                    .filter(|(k, _)| k != "MODEL")
                    .map(|(_, l)| l.block_record)
                    .collect(),
            };
            for record in records {
                st.doc.tables.db.destroy_tree(record);
            }
        }
        "root_owner" => {
            let root = st.doc.rootdict;
            st.doc.tables.db.set_ns(root, "owner", json!(s(step, "value")))?;
        }
        "dup_head_handle" => {
            let idx = dxf_doc::tabledefs::index_of(s(step, "table")).expect("table");
            let head = st.doc.tables.tables[idx].head.expect("head");
            let root = st.doc.tables.db.handle_of(st.doc.rootdict)?;
            st.doc.tables.db.set_ns(head, "handle", json!(root))?;
        }
        "get" => {}
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn run_case(case: &Value) -> Res<Value> {
    let doc = match case.get("dxf").and_then(Value::as_str) {
        Some(text) => Drawing::load(text.as_bytes())?,
        None => Drawing::new(s(case, "version"))?,
    };
    let auditor = Auditor::new(&doc)?;
    let mut st = State { doc, auditor, names: HashMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        let result = match run_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        };
        out.push(json!({
            "result": result,
            "fixes": entries(&st.auditor.fixes),
            "errors": entries(&st.auditor.errors),
            "values": values(&st, step),
        }));
    }
    Ok(json!(out))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: audit_runner <input.json> <output.json>");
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
