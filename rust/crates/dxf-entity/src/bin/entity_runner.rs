//! Fixture runner for `dxf-entity` namespace sessions: runs a scripted
//! list of get/set/del/update steps against one namespace, reporting
//! `{ok: value} | {error: ExcTypeName}` per step.
//!
//! Usage: entity_runner <input.json> <output.json>

use dxf_entity::{Namespace, Schema};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;

fn run_step(ns: &mut Namespace, step: &Value) -> Value {
    let op = step.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    let outcome: Result<Value, String> = (|| {
        match op {
            "attr" => {
                let key = step.get("key").and_then(|v| v.as_str()).expect("key");
                ns.attr(key).map_err(|e| e.to_string())
            }
            "get" => {
                let key = step.get("key").and_then(|v| v.as_str()).expect("key");
                let default = step.get("default").cloned().unwrap_or(Value::Null);
                ns.get(key, default).map_err(|e| e.to_string())
            }
            "set" => {
                let key = step.get("key").and_then(|v| v.as_str()).expect("key");
                let value = step.get("value").cloned().unwrap_or(Value::Null);
                ns.set(key, value).map(|_| Value::Null).map_err(|e| e.to_string())
            }
            "del" => {
                let key = step.get("key").and_then(|v| v.as_str()).expect("key");
                ns.del(key).map(|_| Value::Null).map_err(|e| e.to_string())
            }
            "discard" => {
                let key = step.get("key").and_then(|v| v.as_str()).expect("key");
                ns.discard(key);
                Ok(Value::Null)
            }
            "has" => {
                let key = step.get("key").and_then(|v| v.as_str()).expect("key");
                Ok(json!(ns.hasattr(key)))
            }
            "supported" => {
                let key = step.get("key").and_then(|v| v.as_str()).expect("key");
                Ok(json!(ns.is_supported(key)))
            }
            "get_default" => {
                let key = step.get("key").and_then(|v| v.as_str()).expect("key");
                ns.get_default(key).map_err(|e| e.to_string())
            }
            "update" => {
                let values = step
                    .get("values")
                    .and_then(|v| v.as_object())
                    .expect("values")
                    .clone();
                let exclude: Option<HashSet<String>> = match step.get("exclude") {
                    None | Some(Value::String(_)) => None,
                    Some(Value::Array(names)) => Some(
                        names
                            .iter()
                            .filter_map(|n| n.as_str().map(|s| s.to_string()))
                            .collect(),
                    ),
                    _ => None,
                };
                let ignore_errors = step
                    .get("ignore_errors")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                ns.update(values, exclude, ignore_errors)
                    .map(|_| Value::Null)
                    .map_err(|e| e.to_string())
            }
            _ => Err(format!("unknown ns op: {op}")),
        }
    })();
    match outcome {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    }
}

fn run_case(case: &Value) -> Value {
    let id = case.get("id").and_then(|v| v.as_str()).unwrap_or("?");
    let schema = match Schema::from_json(case.get("schema").expect("schema")) {
        Ok(s) => s,
        Err(e) => return json!({"id": id, "value": {"error": e}}),
    };
    let mut ns = Namespace::new(schema);
    if let Some(init) = case.get("init").and_then(|v| v.as_object()) {
        for (key, value) in init {
            ns.unprotected_set(key, value.clone());
        }
    }
    let steps = case.get("steps").and_then(|v| v.as_array()).expect("steps");
    let results: Vec<Value> = steps.iter().map(|s| run_step(&mut ns, s)).collect();
    json!({"id": id, "value": results})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: entity_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input fixtures");
    let doc: Value = serde_json::from_str(&input).expect("parse input fixtures");
    // The ns bridge sends single-case payloads; accept a list too.
    let cases: Vec<Value> = match doc.get("cases") {
        Some(Value::Array(cases)) => cases.clone(),
        _ => vec![doc],
    };
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    let out = json!({"results": results});
    fs::write(&args[2], serde_json::to_string_pretty(&out).expect("serialize")).expect("write output");
}
