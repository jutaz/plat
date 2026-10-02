//! Fixture runner for the POLYLINE and VIEWPORT APIs
//! (`dxf_entity::polyline_api`, `dxf_entity::viewport_api`).
//!
//! Usage: poly_viewport_runner <input.json> <output.json>

use dxf_entity::{polyline_api, viewport_api};
use serde_json::{json, Value};
use std::fs;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: poly_viewport_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).cloned().unwrap_or_default();
    let results: Vec<Value> = cases
        .iter()
        .map(|case| {
            let value = match case.get("ty").and_then(Value::as_str).unwrap_or("") {
                "poly" => polyline_api::run_case(case),
                "viewport_api" => viewport_api::run_case(case),
                other => json!({"error": format!("unknown ty {other}")}),
            };
            json!({"id": case["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write");
}
