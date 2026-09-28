//! Fixture runner for `dxf-codec` tag types: reads tag ops JSON, evaluates
//! with Rust types, writes results JSON. Same bridge shape as the math
//! runner; `ty` is always `tag` here.
//!
//! Usage: codec_runner <input.json> <output.json>

use dxf_codec::{DxfBinaryTag, DxfTag, DxfVertex, TagValue, XTags};
use dxf_codec::tag::{cast_tag_value, get_xcode_for, is_valid_handle};
use dxf_codec::text::{compile_text, items_from_json, write_items};
use dxf_codec::validate::validate_entity;
use serde_json::{json, Value};
use std::fs;

fn run_case(case: &Value) -> Value {
    let id = case.get("id").and_then(|v| v.as_str()).unwrap_or("?");
    let ty = case.get("ty").and_then(|v| v.as_str()).unwrap_or("tag");
    let value = match ty {
        "text" => run_text_case(case),
        "xtags" => run_xtags_case(case),
        "validate" => run_validate_case(case),
        _ => run_tag_case(case),
    };
    json!({"id": id, "value": value})
}

fn run_validate_case(case: &Value) -> Value {
    let text = case.get("text").and_then(|v| v.as_str()).expect("text");
    match compile_text(text) {
        Ok(items) => match validate_entity(items) {
            Ok(valid) => valid.iter().map(|t| t.to_json()).collect(),
            Err(e) => json!({"error": e.to_string()}),
        },
        Err(e) => json!({"error": e.to_string()}),
    }
}

fn triples(items: &[dxf_codec::text::CompiledItem]) -> Value {
    json!(items.iter().map(|t| t.to_json()).collect::<Vec<_>>())
}

fn run_xtags_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    let build = || -> Result<XTags, Value> {
        XTags::from_text(case.get("text").and_then(|v| v.as_str()).expect("text"))
    };
    match op {
        "split" => match build() {
            Ok(xt) => xt.to_json(),
            Err(e) => e,
        },
        "flatten" => match build() {
            Ok(xt) => match xt.flatten() {
                Ok(items) => triples(&items),
                Err(e) => json!({"error": e.to_string()}),
            },
            Err(e) => e,
        },
        "roundtrip" => match build() {
            Ok(xt) => match xt.flatten() {
                Ok(items) => json!(write_items(&items)),
                Err(e) => json!({"error": e.to_string()}),
            },
            Err(e) => e,
        },
        "get_subclass" => {
            let name = case.get("name").and_then(|v| v.as_str()).expect("name");
            match build() {
                Ok(xt) => match xt.get_subclass(name, 0) {
                    Ok(group) => triples(group),
                    Err(e) => json!({"error": e.to_string()}),
                },
                Err(e) => e,
            }
        }
        "get_xdata" => {
            let appid = case.get("appid").and_then(|v| v.as_str()).expect("appid");
            match build() {
                Ok(xt) => match xt.get_xdata(appid) {
                    Ok(group) => triples(group),
                    Err(e) => json!({"error": e.to_string()}),
                },
                Err(e) => e,
            }
        }
        "has_xdata" => {
            let appid = case.get("appid").and_then(|v| v.as_str()).expect("appid");
            match build() {
                Ok(xt) => json!(xt.has_xdata(appid)),
                Err(e) => e,
            }
        }
        "get_app_data" => {
            let appid = case.get("appid").and_then(|v| v.as_str()).expect("appid");
            match build() {
                Ok(xt) => match xt.get_app_data(appid) {
                    Ok(group) => triples(group),
                    Err(e) => json!({"error": e.to_string()}),
                },
                Err(e) => e,
            }
        }
        _ => json!({"error": format!("unknown xtags op: {op}")}),
    }
}

fn run_text_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    match op {
        "compile" => {
            let text = case.get("text").and_then(|v| v.as_str()).expect("text");
            match compile_text(text) {
                Ok(items) => items.iter().map(|item| item.to_json()).collect(),
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "roundtrip" => {
            let text = case.get("text").and_then(|v| v.as_str()).expect("text");
            match compile_text(text) {
                Ok(items) => json!(write_items(&items)),
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "write" => match items_from_json(case.get("items").expect("items")) {
            Ok(items) => json!(write_items(&items)),
            Err(e) => json!({"error": e.to_string()}),
        },
        _ => json!({"error": format!("unknown text op: {op}")}),
    }
}

fn run_tag_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    let value = match op {
        "make" => {
            let code = case.get("code").and_then(|v| v.as_i64()).expect("code") as i32;
            match TagValue::from_json(case.get("value").expect("value")) {
                Ok(v) => {
                    let tag = DxfTag::new(code, v);
                    json!([tag.code, tag.value.to_json()])
                }
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "eq" => {
            let code = case.get("code").and_then(|v| v.as_i64()).expect("code") as i32;
            let value = TagValue::from_json(case.get("value").expect("value")).expect("value");
            let other = case.get("other").and_then(|v| v.as_array()).expect("other");
            let other_code = other[0].as_i64().expect("other code") as i32;
            let other_value = TagValue::from_json(&other[1]).expect("other value");
            json!(DxfTag::new(code, value).eq_pair(other_code, &other_value))
        }
        "get" => {
            let code = case.get("code").and_then(|v| v.as_i64()).expect("code") as i32;
            let value = TagValue::from_json(case.get("value").expect("value")).expect("value");
            let index = case.get("index").and_then(|v| v.as_i64()).expect("index");
            match DxfTag::new(code, value).get(index) {
                Ok(v) => v,
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "dxfstr" => {
            let code = case.get("code").and_then(|v| v.as_i64()).expect("code") as i32;
            let value = TagValue::from_json(case.get("value").expect("value")).expect("value");
            json!(DxfTag::new(code, value).dxfstr())
        }
        "cast" => {
            let code = case.get("code").and_then(|v| v.as_i64()).expect("code") as i32;
            match cast_tag_value(code, case.get("raw").expect("raw")) {
                Ok(v) => v.to_json(),
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "xcode" => {
            let code = case.get("code").and_then(|v| v.as_i64()).expect("code") as i32;
            json!(get_xcode_for(code))
        }
        "handle" => json!(is_valid_handle(case.get("value").expect("value"))),
        "vertex" => {
            let code = case.get("code").and_then(|v| v.as_i64()).expect("code") as i32;
            let seq: Vec<f64> = case
                .get("seq")
                .and_then(|v| v.as_array())
                .expect("seq")
                .iter()
                .map(|x| x.as_f64().expect("number"))
                .collect();
            json!(DxfVertex::new(code, seq).dxfstr())
        }
        "vertex_tags" => {
            let code = case.get("code").and_then(|v| v.as_i64()).expect("code") as i32;
            let seq: Vec<f64> = case
                .get("seq")
                .and_then(|v| v.as_array())
                .expect("seq")
                .iter()
                .map(|x| x.as_f64().expect("number"))
                .collect();
            json!(DxfVertex::new(code, seq)
                .dxftags()
                .iter()
                .map(|t| json!([t.code, t.value.to_json()]))
                .collect::<Vec<_>>())
        }
        "binary" => {
            let code = case.get("code").and_then(|v| v.as_i64()).expect("code") as i32;
            let hex = case.get("hex").and_then(|v| v.as_str()).expect("hex");
            match DxfBinaryTag::from_hex(code, hex) {
                Ok(t) => json!(t.dxfstr()),
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "binary_str" => {
            let code = case.get("code").and_then(|v| v.as_i64()).expect("code") as i32;
            let hex = case.get("hex").and_then(|v| v.as_str()).expect("hex");
            match DxfBinaryTag::from_hex(code, hex) {
                Ok(t) => json!(t.to_hex_string()),
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        _ => json!({"error": format!("unknown tag op: {op}")}),
    };
    value
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: codec_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input fixtures");
    let doc: Value = serde_json::from_str(&input).expect("parse input fixtures");
    let cases = doc.get("cases").and_then(|v| v.as_array()).expect("cases array");
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    let out = json!({"results": results});
    fs::write(&args[2], serde_json::to_string_pretty(&out).expect("serialize")).expect("write output");
}
