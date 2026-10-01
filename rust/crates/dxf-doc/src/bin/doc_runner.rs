//! Fixture runner for document level parity (upstream test_524 blkrefs): replays
//! an op-script on `Drawing::new(version)` and reports one result per step.
//!
//! Usage: doc_runner <input.json> <output.json>

use dxf_doc::blkrefs::{find_unreferenced_blocks, BlockReferenceCounter};
use dxf_doc::docops;
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{BLOCK_RECORD, DIMSTYLE};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

struct State {
    doc: Drawing,
    names: HashMap<String, Id>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn record_of(st: &State, layout: &str) -> Res<Id> {
    let name = match layout {
        "msp" => "*Model_Space",
        "psp" => "*Paper_Space",
        other => other,
    };
    Ok(st.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
}

fn block_handle(st: &State, name: &str) -> Res<String> {
    let id = st.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0];
    Ok(st.doc.tables.db.handle_of(id)?.unwrap_or_default())
}

/// Replaces `{"$block": name}` with the handle of the block record.
fn resolve(st: &State, value: &Value) -> Res<Value> {
    match value {
        Value::Object(map) if map.len() == 1 && map.contains_key("$block") => {
            Ok(json!(block_handle(st, map["$block"].as_str().expect("name"))?))
        }
        Value::Array(items) => Ok(Value::Array(items.iter().map(|v| resolve(st, v)).collect::<Res<Vec<_>>>()?)),
        other => Ok(other.clone()),
    }
}

fn attribs_of(st: &State, step: &Value, key: &str) -> Res<Vec<(String, Value)>> {
    let Some(Value::Object(map)) = step.get(key) else { return Ok(Vec::new()) };
    map.iter().map(|(k, v)| Ok((k.clone(), resolve(st, v)?))).collect()
}

fn to_attribs(list: &[(String, Value)]) -> Res<Attribs> {
    list.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect()
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        "new_block" => {
            let State { doc, .. } = st;
            doc.blocks.new_block(&mut doc.tables, &PyVal::Str(s(step, "name").to_string()), &PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]), Vec::new())?;
        }
        "add_blockref" | "add_line" => {
            let record = record_of(st, s(step, "layout"))?;
            let mut args = Args::default();
            for key in ["a", "b"] {
                if let Some(v) = step.get(key) {
                    args.positional.push(PyVal::from_json(v)?);
                }
            }
            let version = st.doc.version.clone();
            let attribs = to_attribs(&attribs_of(st, step, "dxfattribs")?)?;
            let id = factories::add(&mut st.doc.tables.db, &version, record, op, &args, &attribs)?;
            if let Some(name) = step.get("as").and_then(Value::as_str) {
                st.names.insert(name.to_string(), id);
            }
        }
        "set_xdata" | "set_app_data" => {
            let id = *st.names.get(s(step, "ref")).ok_or(PyErr::KeyError)?;
            let tags = resolve_tags(st, &step["tags"])?;
            if op == "set_xdata" {
                docops::set_xdata(&mut st.doc, id, s(step, "appid"), &tags)?;
            } else {
                docops::set_app_data(&mut st.doc, id, s(step, "appid"), &tags)?;
            }
        }
        "xrecord" => {
            let tags = resolve_tags(st, &step["tags"])?;
            docops::add_rootdict_xrecord(&mut st.doc, s(step, "name"), &tags)?;
        }
        "header" => {
            st.doc.header.set_item(s(step, "var"), &PyVal::from_json(&step["value"])?)?;
        }
        "dimstyle" => {
            let attribs = to_attribs(&attribs_of(st, step, "dxfattribs")?)?;
            st.doc.tables.new_op(DIMSTYLE, &PyVal::Str(s(step, "name").to_string()), attribs)?;
        }
        "add_leader" => {
            let record = record_of(st, s(step, "layout"))?;
            let vertices: Vec<Vec<f64>> = step["vertices"].as_array().expect("vertices").iter().map(|v| v.as_array().expect("vertex").iter().map(|n| n.as_f64().expect("num")).collect()).collect();
            let overrides: Vec<(String, PyVal)> = match step.get("override") {
                Some(Value::Object(map)) => map.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect::<Res<_>>()?,
                _ => Vec::new(),
            };
            docops::add_leader(&mut st.doc, record, &vertices, &overrides)?;
        }
        "mleader_style" => {
            let attribs = attribs_of(st, step, "dxfattribs")?;
            docops::new_mleader_style(&mut st.doc, s(step, "name"), &attribs)?;
        }
        "by_name" | "by_handle" => {
            let counter = BlockReferenceCounter::new(&st.doc);
            let count = if op == "by_name" {
                counter.by_name(&st.doc.tables, s(step, "name"))
            } else {
                let handle = match step.get("block") {
                    Some(b) => block_handle(st, b.as_str().expect("block"))?,
                    None => s(step, "handle").to_string(),
                };
                counter.by_handle(&handle)
            };
            return Ok(json!(count));
        }
        "unreferenced" => return Ok(json!(find_unreferenced_blocks(&st.doc))),
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn resolve_tags(st: &State, tags: &Value) -> Res<Value> {
    let items = tags.as_array().expect("tags");
    let out = items
        .iter()
        .map(|t| {
            let t = t.as_array().expect("tag");
            let value = resolve(st, &t[1])?;
            Ok(json!(["tag", t[0], value]))
        })
        .collect::<Res<Vec<_>>>()?;
    Ok(Value::Array(out))
}

fn run_case(case: &Value) -> Res<Value> {
    let doc = Drawing::new(s(case, "version"))?;
    let mut st = State { doc, names: HashMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match run_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: doc_runner <input.json> <output.json>");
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
