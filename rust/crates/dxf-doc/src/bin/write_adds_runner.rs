//! Fixture runner for `Drawing.write` after edits: `{version | path, ops}` ->
//! the written DXF text (fixed metadata) or the Python exception type name.
//!
//! ops: `["line"]`, `["circle"]`, `["delete_last"]`, `["dimstyle", name, blk]`.
//!
//! Usage: write_adds_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::layout_core;
use dxf_doc::pyval::PyVal;
use serde_json::{json, Value};
use std::fs;

fn point(x: f64, y: f64) -> PyVal {
    PyVal::List(vec![PyVal::Float(x), PyVal::Float(y), PyVal::Float(0.0)])
}

fn run(case: &Value) -> Res<Value> {
    let mut drawing = match case.get("path").and_then(Value::as_str) {
        Some(path) => Drawing::load(&fs::read(path).expect("read file"))?,
        None => Drawing::new(case["version"].as_str().expect("version"))?,
    };
    let record = drawing.layouts_get("Model")?.block_record;
    let mut added: Vec<Id> = Vec::new();
    for op in case["ops"].as_array().expect("ops") {
        let version = drawing.version.clone();
        let attribs: Attribs = vec![("layer".to_string(), PyVal::Str("0".to_string()))];
        match op[0].as_str().expect("op") {
            "line" => {
                let args = Args { positional: vec![point(0.0, 0.0), point(1.0, 2.0)], ..Args::default() };
                added.push(factories::add(&mut drawing.tables.db, &version, record, "add_line", &args, &attribs)?);
            }
            "circle" => {
                let args = Args { positional: vec![point(1.0, 1.0), PyVal::Float(2.0)], ..Args::default() };
                added.push(factories::add(&mut drawing.tables.db, &version, record, "add_circle", &args, &attribs)?);
            }
            "delete_last" => {
                let id = added.pop().expect("an added entity");
                layout_core::delete_entity(&mut drawing.tables.db, record, id)?;
            }
            "dimstyle" => {
                let name = op[1].as_str().expect("name");
                let id = drawing.tables.new_op(dxf_doc::tables::DIMSTYLE, &PyVal::Str(name.to_string()), Vec::new())?;
                let blk = op[2].as_str().expect("blk");
                drawing.dimstyle_set_arrows(id, [blk, "", "", ""])?;
            }
            other => panic!("unknown op {other}"),
        }
    }
    Ok(json!(drawing.write_string()?))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: write_adds_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases
        .iter()
        .map(|c| {
            let value = match run(c) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
