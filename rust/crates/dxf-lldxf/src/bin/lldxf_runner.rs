//! Fixture runner for the pure low-level ezdxf modules.
//! Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use serde_json::{json, Value};
use std::fs;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: lldxf_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases
        .iter()
        .map(|c| json!({"id": c["id"], "value": dxf_lldxf::run(c)}))
        .collect();
    fs::write(&args[2], serde_json::to_string_pretty(&json!({"results": results})).expect("serialize")).expect("write output");
}
