//! Fixture runner for the module functions of `ezdxf.xref` (define, attach, embed,
//! detach, write_block, find_xref, dxf_info): replays an op-script on named documents
//! and reports one result per step plus the written text of every document.
//!
//! Usage: xref_ops_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::layout_core;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use dxf_doc::xref::ConflictPolicy;
use dxf_doc::xref_ops;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

const HOST: &str = "host";

struct State {
    docs: BTreeMap<String, Drawing>,
    filenames: BTreeMap<String, String>,
    virtuals: BTreeMap<String, Id>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn pv(v: &str) -> PyVal {
    PyVal::Str(v.to_string())
}

fn doc_name(step: &Value) -> String {
    step.get("doc").and_then(Value::as_str).unwrap_or(HOST).to_string()
}

fn model(doc: &Drawing) -> Id {
    doc.layouts.iter().find(|(k, _)| k == "MODEL").map(|(_, l)| l.block_record).expect("MODEL")
}

fn record_of(doc: &Drawing, layout: &str) -> Res<Id> {
    if layout == "msp" {
        return Ok(model(doc));
    }
    doc.blocks.get(&doc.tables, &pv(layout))?.ok_or(PyErr::KeyError)
}

fn policy_of(step: &Value) -> ConflictPolicy {
    match step.get("policy").and_then(Value::as_str).unwrap_or("xref") {
        "keep" => ConflictPolicy::Keep,
        "num" => ConflictPolicy::NumPrefix,
        _ => ConflictPolicy::XrefPrefix,
    }
}

fn point(v: &Value) -> [f64; 3] {
    let a = v.as_array().expect("point");
    let c = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    [c(0), c(1), c(2)]
}

fn pyval_point(v: &Value) -> PyVal {
    PyVal::from_json(v).expect("point")
}

fn paths(step: &Value) -> Vec<PathBuf> {
    step.get("search_paths")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|p| PathBuf::from(p.as_str().expect("path"))).collect())
        .unwrap_or_default()
}

fn entity_attribs(step: &Value) -> Attribs {
    match step.get("layer").and_then(Value::as_str) {
        Some(l) => vec![("layer".to_string(), pv(l))],
        None => Vec::new(),
    }
}

/// One `layout.add_*` call described by `kind`.
fn add_entity(db: &mut dxf_doc::entitydb::EntityDb, version: &str, layout: Option<Id>, step: &Value) -> Res<Id> {
    let attribs = entity_attribs(step);
    let (op, args) = match s(step, "kind") {
        "line" => ("add_line", Args { positional: vec![pyval_point(&json!([0, 0])), pyval_point(&json!([1, 1]))], ..Args::default() }),
        "circle" => ("add_circle", Args { positional: vec![pyval_point(&json!([0, 0])), PyVal::Float(0.4)], ..Args::default() }),
        "point" => ("add_point", Args { positional: vec![pyval_point(&json!([0, 0]))], ..Args::default() }),
        "blockref" => ("add_blockref", Args { positional: vec![pv(s(step, "name")), pyval_point(&json!([0, 0]))], ..Args::default() }),
        "attdef" => (
            "add_attdef",
            Args { positional: vec![pv(s(step, "name")), pyval_point(&json!([0.5, -0.5]))], height: Some(PyVal::Float(0.5)), ..Args::default() },
        ),
        "polyline" => (
            "add_polyline2d",
            Args { positional: vec![pyval_point(&json!([[0, 0], [0, 5], [4, 3], [0, 3]]))], ..Args::default() },
        ),
        other => panic!("unknown kind {other}"),
    };
    match layout {
        Some(layout) => factories::add(db, version, layout, op, &args, &attribs),
        None => factories::add_virtual(db, version, op, &args, &attribs),
    }
}

fn info_json(info: &dxf_codec::info::DxfInfo) -> Value {
    json!({
        "release": info.release, "version": info.version, "encoding": info.encoding,
        "handseed": info.handseed, "insert_units": info.insert_units, "insert_base": info.insert_base,
    })
}

fn attr(doc: &Drawing, id: Id, key: &str) -> Res<Value> {
    doc.tables.db.alive(id)?.entity.ns.get(key, Value::Null).map_err(ns_err)
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    let name = doc_name(step);
    match op {
        "new_doc" => {
            let mut doc = Drawing::new(s(step, "version"))?;
            if let Some(units) = step.get("units").and_then(Value::as_i64) {
                doc.set_units_enum(units)?;
                let imperial = [1, 2, 3, 8, 9, 10].contains(&units);
                doc.header.set_item("$MEASUREMENT", &PyVal::Int(i64::from(!imperial)))?;
            }
            st.docs.insert(name.clone(), doc);
            if let Some(f) = step.get("filename").and_then(Value::as_str) {
                st.filenames.insert(name, f.to_string());
            }
            Ok(Value::Null)
        }
        "layer" => {
            let doc = st.docs.get_mut(&name).expect("doc");
            doc.tables.add_layer(&pv(s(step, "name")), Some(PyVal::Int(step["color"].as_i64().unwrap_or(7))), None, None, None, None, Vec::new())?;
            Ok(Value::Null)
        }
        "block" => {
            let doc = st.docs.get_mut(&name).expect("doc");
            let record = doc.blocks.new_block(&mut doc.tables, &pv(s(step, "name")), &PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]), Vec::new())?;
            if let Some(bp) = step.get("base_point") {
                let block = doc.tables.db.records[record].extra.block.expect("block");
                doc.tables.db.set_ns(block, "base_point", json!(point(bp)))?;
            }
            if let Some(units) = step.get("units").and_then(Value::as_i64) {
                doc.tables.db.set_ns(record, "units", json!(units))?;
            }
            Ok(Value::Null)
        }
        "add" => {
            let doc = st.docs.get_mut(&name).expect("doc");
            let layout = record_of(doc, step.get("layout").and_then(Value::as_str).unwrap_or("msp"))?;
            let version = doc.version.clone();
            add_entity(&mut doc.tables.db, &version, Some(layout), step)?;
            Ok(Value::Null)
        }
        "virtual" => {
            let doc = st.docs.get_mut(&name).expect("doc");
            let version = doc.version.clone();
            let id = add_entity(&mut doc.tables.db, &version, None, step)?;
            st.virtuals.insert(s(step, "as").to_string(), id);
            Ok(Value::Null)
        }
        "define" => {
            let doc = st.docs.get_mut(&name).expect("doc");
            xref_ops::define(doc, s(step, "block"), s(step, "file"), step["overlay"].as_bool().unwrap_or(false))?;
            Ok(Value::Null)
        }
        "attach" => {
            let doc = st.docs.get_mut(&name).expect("doc");
            let insert = step.get("insert").map(point).unwrap_or([0.0; 3]);
            let scale = step.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
            let rotation = step.get("rotation").and_then(Value::as_f64).unwrap_or(0.0);
            let id = xref_ops::attach(doc, s(step, "block"), s(step, "file"), insert, scale, rotation, step["overlay"].as_bool().unwrap_or(false))?;
            let mut out = serde_json::Map::new();
            for key in ["name", "insert", "rotation", "xscale", "yscale", "zscale"] {
                out.insert(key.to_string(), attr(doc, id, key)?);
            }
            Ok(Value::Object(out))
        }
        "block_flags" => {
            let doc = st.docs.get_mut(&name).expect("doc");
            let record = record_of(doc, s(step, "block"))?;
            let block = doc.tables.db.records[record].extra.block.expect("block");
            let mut out = serde_json::Map::new();
            for key in ["flags", "xref_path", "base_point"] {
                out.insert(key.to_string(), attr(doc, block, key)?);
            }
            out.insert("len".to_string(), json!(layout_core::len(&doc.tables.db, record)));
            Ok(Value::Object(out))
        }
        "find_xref" => {
            let found = xref_ops::find_xref(s(step, "file"), &paths(step));
            Ok(json!(found.to_string_lossy()))
        }
        "embed" => {
            let filename = st.filenames.get(&name).cloned();
            let doc = st.docs.get_mut(&name).expect("doc");
            let record = doc.blocks.get(&doc.tables, &pv(s(step, "block")))?;
            xref_ops::embed(doc, filename.as_deref(), record, &paths(step), policy_of(step))?;
            Ok(Value::Null)
        }
        "detach" => {
            let doc = st.docs.get_mut(&name).expect("doc");
            let record = record_of(doc, s(step, "block"))?;
            let target = xref_ops::detach(doc, record, s(step, "file"), step["overlay"].as_bool().unwrap_or(false))?;
            st.docs.insert(s(step, "as").to_string(), target);
            Ok(Value::Null)
        }
        "write_block" => {
            let mut ids = Vec::new();
            {
                let doc = st.docs.get(&name).expect("doc");
                for spec in step["entities"].as_array().expect("entities") {
                    if let Some(v) = spec.get("virtual").and_then(Value::as_str) {
                        ids.push(*st.virtuals.get(v).expect("virtual"));
                        continue;
                    }
                    let record = record_of(doc, s(spec, "layout"))?;
                    let all = layout_core::entities(&doc.tables.db, record);
                    ids.push(all[spec["index"].as_u64().expect("index") as usize]);
                }
            }
            let doc = st.docs.get_mut(&name).expect("doc");
            let origin = step.get("origin").map(point).unwrap_or([0.0; 3]);
            let target = xref_ops::write_block(doc, &ids, origin)?;
            st.docs.insert(s(step, "as").to_string(), target);
            Ok(Value::Null)
        }
        "dxf_info" => {
            let info = xref_ops::dxf_info(std::path::Path::new(s(step, "file")))?;
            Ok(info_json(&info))
        }
        "records" => {
            let doc = st.docs.get(&name).expect("doc");
            let mut out = Vec::new();
            for record in doc.tables.iter_entries(BLOCK_RECORD) {
                out.push(attr(doc, record, "name")?);
            }
            Ok(json!(out))
        }
        other => panic!("unknown op {other}"),
    }
}

fn run_case(case: &Value) -> Res<Value> {
    let mut st = State { docs: BTreeMap::new(), filenames: BTreeMap::new(), virtuals: BTreeMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match run_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    let mut texts = serde_json::Map::new();
    for (name, doc) in st.docs.iter_mut() {
        texts.insert(name.clone(), json!(doc.write_string()?));
    }
    Ok(json!({"steps": out, "docs": texts}))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: xref_ops_runner <input.json> <output.json>");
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
