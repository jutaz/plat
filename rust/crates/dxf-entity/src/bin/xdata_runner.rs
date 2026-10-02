//! Fixture runner for `ezdxf.entities.xdata` and `RoundtripXRecord`
//! (`dxf_entity::xdata_api`): op-script sessions.
//!
//! Usage: xdata_runner <input.json> <output.json>

use serde_json::{json, Value};
use std::fs;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: xdata_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).cloned().unwrap_or_default();
    let results: Vec<Value> = cases
        .iter()
        .map(|case| json!({"id": case["id"], "value": dxf_entity::xdata_api::run_session(case)}))
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write");
}
