//! Fixture runner for the ACIS code 1/3 text chunking helpers and the SAT
//! line codec. Ops: `to_tags`, `to_lines`, `roundtrip`, `encode`, `decode`.
//!
//! Usage: acis_text_runner <input.json> <output.json>

use dxf_codec::acis::{decode_line, encode_line, tags_to_textlines, textlines_to_tags};
use serde_json::{json, Value};
use std::fs;

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(|s| s.as_str().unwrap_or("").to_string()).collect())
        .unwrap_or_default()
}

fn tags_json(tags: &[(i32, String)]) -> Value {
    json!(tags.iter().map(|(c, s)| json!([c, s])).collect::<Vec<_>>())
}

fn run_case(case: &Value) -> Value {
    let id = case.get("id").and_then(|v| v.as_str()).unwrap_or("?");
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    let lines = strings(case.get("lines").unwrap_or(&Value::Null));
    let value = match op {
        "to_tags" => tags_json(&textlines_to_tags(&lines)),
        "to_lines" => {
            let tags: Vec<(i32, String)> = case
                .get("tags")
                .and_then(|t| t.as_array())
                .map(|a| {
                    a.iter()
                        .map(|t| {
                            (
                                t[0].as_i64().unwrap_or(0) as i32,
                                t[1].as_str().unwrap_or("").to_string(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!(tags_to_textlines(&tags))
        }
        "roundtrip" => json!(tags_to_textlines(&textlines_to_tags(&lines))),
        "encode" => json!(lines.iter().map(|l| encode_line(l)).collect::<Vec<_>>()),
        "decode" => json!(lines.iter().map(|l| decode_line(l)).collect::<Vec<_>>()),
        _ => json!({"error": "unknown op"}),
    };
    json!({"id": id, "value": value})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).unwrap()).unwrap();
    let results: Vec<Value> = input["cases"].as_array().unwrap().iter().map(run_case).collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).unwrap();
}
