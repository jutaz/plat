//! Fixture runner for `dxf-entity` namespace sessions: runs a scripted
//! list of get/set/del/update steps against one namespace, reporting
//! `{ok: value} | {error: ExcTypeName}` per step.
//!
//! Usage: entity_runner <input.json> <output.json>

use dxf_entity::{pipeline, Namespace, Schema};
use dxf_entity::pipeline::{export_attribs, fast_load, is_r12, parse_mapping, triples_to_items};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;

fn run_step(ns: &mut Namespace, step: &Value) -> Value {    let op = step.get("op").and_then(|v| v.as_str()).unwrap_or("?");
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
    let ty = case.get("ty").and_then(|v| v.as_str()).unwrap_or("ns");
    let value = match ty {
        "load" => run_load_case(case),
        "export" => run_export_case(case),
        "is_r12" => run_is_r12_case(case),
        _ => run_ns_case(case),
    };
    json!({"id": id, "value": value})
}

fn run_ns_case(case: &Value) -> Value {
    let schema = match Schema::from_json(case.get("schema").expect("schema")) {
        Ok(s) => s,
        Err(e) => return json!({"error": e}),
    };
    let mut ns = Namespace::new(schema);
    if let Some(init) = case.get("init").and_then(|v| v.as_object()) {
        for (key, value) in init {
            ns.unprotected_set(key, value.clone());
        }
    }
    let steps = case.get("steps").and_then(|v| v.as_array()).expect("steps");
    steps.iter().map(|s| run_step(&mut ns, s)).collect()
}

fn run_load_case(case: &Value) -> Value {
    let mapping = match parse_mapping(case.get("mapping").expect("mapping")) {
        Ok(m) => m,
        Err(e) => return json!({"error": e}),
    };
    let groups = case.get("subclasses").and_then(|v| v.as_array()).expect("subclasses");
    let mut subclasses = Vec::with_capacity(groups.len());
    for group in groups {
        match triples_to_items(group) {
            Ok(items) => subclasses.push(items),
            Err(e) => return json!({"error": e}),
        }
    }
    let selector = case.get("selector").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let r12 = case.get("r12").and_then(|v| v.as_bool()).unwrap_or(false);
    match fast_load(&mapping, &subclasses, selector, r12) {
        Ok(out) => json!({
            "values": out.values,
            "unprocessed": out.unprocessed,
        }),
        Err(e) => json!({"error": e}),
    }
}

fn run_export_case(case: &Value) -> Value {
    let schema = match Schema::from_json(case.get("schema").expect("schema")) {
        Ok(s) => s,
        Err(e) => return json!({"error": e}),
    };
    let values = case.get("values").and_then(|v| v.as_object()).expect("values").clone();
    let names: Vec<String> = case
        .get("names")
        .and_then(|v| v.as_array())
        .expect("names")
        .iter()
        .filter_map(|n| n.as_str().map(|s| s.to_string()))
        .collect();
    let writer_version = case
        .get("writer_version")
        .and_then(|v| v.as_str())
        .unwrap_or(pipeline::DXF12);
    let force_optional = case
        .get("force_optional")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    match export_attribs(&schema, &values, &names, writer_version, force_optional) {
        Ok(tags) => Value::Array(tags),
        Err(e) => json!({"error": e}),
    }
}

fn run_is_r12_case(case: &Value) -> Value {
    let groups = case.get("subclasses").and_then(|v| v.as_array()).expect("subclasses");
    if groups.is_empty() {
        // Mirrors SubclassProcessor raising ValueError("Invalid tags.").
        return json!({"error": "ValueError"});
    }
    let dxfversion = case.get("dxfversion").and_then(|v| v.as_str());
    json!(is_r12(groups.len(), dxfversion))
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
