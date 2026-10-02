//! Fixture runner for `dxf_entity::entity_more2` (mesh packed data, boundary
//! path conversions, AppData / Reactors, xdata list helpers).
//!
//! Usage: entity_more_runner <input.json> <output.json>

use serde_json::{json, Value};
use std::fs;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: entity_more_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).cloned().unwrap_or_default();
    let results: Vec<Value> = cases.iter().map(dxf_entity::entity_more2::run).collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write");
}
