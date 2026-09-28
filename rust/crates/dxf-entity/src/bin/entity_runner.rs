//! Fixture runner for `dxf-entity` namespace sessions: runs a scripted
//! list of get/set/del/update steps against one namespace, reporting
//! `{ok: value} | {error: ExcTypeName}` per step.
//!
//! Usage: entity_runner <input.json> <output.json>

use dxf_entity::{pipeline, Namespace, Schema};
use dxf_entity::entity::EntityDef;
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
        "entity" => run_entity_case(case),
        _ => run_ns_case(case),
    };
    json!({"id": id, "value": value})
}

fn run_entity_case(case: &Value) -> Value {
    use dxf_entity::entity::Entity;
    let def = match EntityDef::from_case(case) {
        Ok(d) => d,
        Err(e) => return json!({"error": e}),
    };
    let text = case.get("text").and_then(|v| v.as_str()).expect("text");
    let structure = match dxf_codec::text::compile_text(text)
        .map_err(|e| e.to_string())
        .and_then(|items| dxf_codec::xtags::XTags::split(items).map_err(|e| e.to_string()))
    {
        Ok(s) => s,
        Err(e) => return json!({"error": e}),
    };
    let mut entity = Entity::load(&def.dxftype, def.schema.clone(), &def.mapping, &structure);
    let steps = case.get("steps").and_then(|v| v.as_array()).expect("steps");
    steps.iter().map(|s| run_entity_step(&mut entity, &def, s)).collect()
}

fn run_entity_step(
    entity: &mut dxf_entity::entity::Entity,
    def: &dxf_entity::entity::EntityDef,
    step: &Value,
) -> Value {
    use std::collections::HashSet;
    let op = step.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    let outcome: Result<Value, String> = (|| {
        match op {
            "dxftype" => Ok(json!(entity.dxftype.clone())),
            "str" => entity.display().map(|s| json!(s)),
            "attr" => {
                let key = step.get("key").and_then(|v| v.as_str()).expect("key");
                entity.ns_attr(key)
            }
            "set" => {
                let key = step.get("key").and_then(|v| v.as_str()).expect("key");
                let value = step.get("value").cloned().unwrap_or(Value::Null);
                entity.ns_set(key, value).map(|_| Value::Null)
            }
            "dxfattribs" => {
                let drop: HashSet<String> = step
                    .get("drop")
                    .and_then(|v| v.as_array())
                    .map(|names| {
                        names.iter().filter_map(|n| n.as_str().map(|s| s.to_string())).collect()
                    })
                    .unwrap_or_default();
                entity.dxfattribs(&drop).map(Value::Object).map_err(|e| e.to_string())
            }
            "has_app_data" => {
                let appid = step.get("appid").and_then(|v| v.as_str()).expect("appid");
                entity.has_app_data(appid).map(|b| json!(b))
            }
            "get_app_data" => {
                let appid = step.get("appid").and_then(|v| v.as_str()).expect("appid");
                entity.get_app_data(appid).map(Value::Array)
            }
            "discard_app_data" => {
                let appid = step.get("appid").and_then(|v| v.as_str()).expect("appid");
                entity.discard_app_data(appid).map(|_| Value::Null)
            }
            "has_xdata" => {
                let appid = step.get("appid").and_then(|v| v.as_str()).expect("appid");
                entity.has_xdata(appid).map(|b| json!(b))
            }
            "get_xdata" => {
                let appid = step.get("appid").and_then(|v| v.as_str()).expect("appid");
                entity.get_xdata(appid).map(Value::Array)
            }
            "set_xdata" => {
                let appid = step.get("appid").and_then(|v| v.as_str()).expect("appid");
                entity
                    .set_xdata(appid, step.get("tags").expect("tags"))
                    .map(|_| Value::Null)
            }
            "discard_xdata" => {
                let appid = step.get("appid").and_then(|v| v.as_str()).expect("appid");
                entity.discard_xdata(appid).map(|_| Value::Null)
            }
            "has_reactors" => entity.has_reactors().map(|b| json!(b)),
            "get_reactors" => entity.get_reactors().map(|h| json!(h)),
            "set_reactors" => {
                let handles: Vec<String> = step
                    .get("handles")
                    .and_then(|v| v.as_array())
                    .expect("handles")
                    .iter()
                    .filter_map(|h| h.as_str().map(|s| s.to_string()))
                    .collect();
                entity.set_reactors(handles).map(|_| Value::Null)
            }
            "append_reactor" => {
                let handle = step.get("handle").and_then(|v| v.as_str()).expect("handle");
                entity.append_reactor(handle).map(|_| Value::Null)
            }
            "discard_reactor" => {
                let handle = step.get("handle").and_then(|v| v.as_str()).expect("handle");
                entity.discard_reactor(handle).map(|_| Value::Null)
            }
            "export" => {
                let writer_version = step
                    .get("writer_version")
                    .and_then(|v| v.as_str())
                    .unwrap_or(pipeline::DXF12);
                let write_handles = step
                    .get("write_handles")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                entity
                    .export(&def.subclasses, writer_version, write_handles)
                    .map(Value::Array)
            }
            "destroy" => {
                entity.destroy();
                Ok(Value::Null)
            }
            "alive" => Ok(json!(entity.alive)),
            _ => Err(format!("unknown entity op: {op}")),
        }
    })();
    match outcome {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    }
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
