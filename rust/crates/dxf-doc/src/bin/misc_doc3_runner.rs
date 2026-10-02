//! Fixture runner for `ExtensionDict` and the `DXFEntity` surface
//! (`dxf_doc::misc_doc3`): op-script sessions.
//!
//! Usage: misc_doc3_runner <input.json> <output.json>

use serde_json::{json, Value};
use std::fs;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: misc_doc3_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let results: Vec<Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| json!({"id": c["id"], "value": dxf_doc::misc_doc3::run_session(c)}))
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
