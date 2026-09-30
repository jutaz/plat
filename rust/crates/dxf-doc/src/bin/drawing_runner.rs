//! Fixture runner for whole-file loading: `{path}` -> per-section digests or
//! the Python exception type name.
//!
//! Usage: drawing_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::Res;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;

fn digest(text: &str) -> Value {
    let hash = Sha256::digest(text.as_bytes());
    json!([text.chars().count(), format!("{hash:x}")])
}

fn run(case: &Value) -> Res<Value> {
    let path = case["path"].as_str().expect("path");
    let mut drawing = Drawing::load(&fs::read(path).expect("read file"))?;
    if case.get("write").and_then(Value::as_bool) == Some(true) {
        let text = drawing.write_string()?;
        return Ok(if case.get("text").is_some() { json!(text) } else { digest(&text) });
    }
    if let Some(section) = case.get("text").and_then(Value::as_str) {
        let text = match section {
            "tables" => drawing.export_tables()?,
            "blocks" => drawing.export_blocks()?,
            "entities" => drawing.export_entities()?,
            _ => drawing.export_objects()?,
        };
        return Ok(json!(text));
    }
    let mut out = serde_json::Map::new();
    out.insert("version".into(), json!(drawing.version));
    out.insert("tables".into(), digest(&drawing.export_tables()?));
    out.insert("blocks".into(), digest(&drawing.export_blocks()?));
    out.insert("entities".into(), digest(&drawing.export_entities()?));
    out.insert("objects".into(), digest(&drawing.export_objects()?));
    Ok(Value::Object(out))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: drawing_runner <input.json> <output.json>");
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
