use serde_json::{json, Value};
use std::fs;

fn dispatch(c: &Value) -> Value {
    match c.get("fn").and_then(Value::as_str).unwrap_or("") {
        "cache_run" | "bbox_cache" => dxf_entity::bbox_cache::run(c),
        "source_chain" => dxf_entity::primitives_more::run_chain(c),
        "prim_more" => dxf_entity::primitives_more::run(c),
        _ => dxf_entity::textline::run(c),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: text_bbox_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(|c| c.as_array()).cloned().unwrap_or_default();
    let results: Vec<Value> = cases.iter().map(dispatch).collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write");
}
