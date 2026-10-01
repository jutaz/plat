//! Fixture runner for Drawing object behaviour (`drawing_obj::run_case`) and
//! `readzip`.
//!
//! Usage: drawing_obj_runner <input.json> <output.json>

use dxf_doc::drawing_obj;
use dxf_doc::entitydb::Res;
use dxf_doc::zipread;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn run(case: &Value) -> Res<Value> {
    if case.get("fn").and_then(Value::as_str) == Some("readzip") {
        let path = case["path"].as_str().expect("path");
        let name = case.get("name").and_then(Value::as_str);
        let bytes = zipread::read_zip_dxf(Path::new(path), name)?;
        let doc = dxf_doc::drawing::Drawing::load(&bytes)?;
        let record = doc.tables.get(dxf_doc::tables::BLOCK_RECORD, &dxf_doc::pyval::PyVal::Str("*Model_Space".into()))?[0];
        let lines = dxf_doc::layout_core::entities(&doc.tables.db, record)
            .into_iter()
            .filter(|&id| doc.tables.db.records[id].entity.dxftype == "LINE")
            .count();
        return Ok(json!({"lines": lines, "version": doc.version}));
    }
    drawing_obj::run_case(case)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: drawing_obj_runner <input.json> <output.json>");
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
