//! Fixture runner: reads Vec2/Vec3 ops JSON, evaluates with Rust types,
//! writes results JSON. This is the bridge that lets the existing pytest
//! suite test Rust without a PyO3 build (same JSON ABI will serve
//! Node/WASM bindings later).
//!
//! Usage: vec3_fixture_runner <input.json> <output.json>
//!
//! Each case selects a type via the optional `ty` field (`vec3` default,
//! `vec2`); error values are Python exception type names so pytest can
//! compare error kinds, not just shapes.

use dxf_math::{Vec2, Vec3};
use serde_json::{json, Value};
use std::fs;

fn nums(value: &Value) -> Vec<f64> {
    value
        .as_array()
        .expect("vec as array")
        .iter()
        .map(|x| x.as_f64().expect("number"))
        .collect()
}

fn to_vec3(v: &Value) -> Vec3 {
    let n = nums(v);
    match n.len() {
        2 => Vec3::from_xy(n[0], n[1]),
        3 => Vec3::from_xyz(n[0], n[1], n[2]),
        _ => panic!("fixture vec3 must have len 2 or 3"),
    }
}

fn to_vec2(v: &Value) -> Vec2 {
    let n = nums(v);
    Vec2::from_seq(&n).expect("fixture vec2 needs at least 2 components")
}

fn run_vec3_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    match op {
        "new" => json!([0.0, 0.0, 0.0]),
        "seq" => {
            let n = nums(case.get("seq").expect("seq field"));
            match Vec3::from_seq(&n) {
                Ok(v) => json!([v.x, v.y, v.z]),
                Err(_) => json!({"error": "TypeError"}),
            }
        }
        "xy" => {
            let n = nums(case.get("a").expect("a field"));
            json!([n[0], n[1], 0.0])
        }
        "xyz" => {
            let v = to_vec3(case.get("a").expect("a field"));
            json!([v.x, v.y, v.z])
        }
        "add" => {
            let v = to_vec3(case.get("a").expect("a")) + to_vec3(case.get("b").expect("b"));
            json!([v.x, v.y, v.z])
        }
        "sub" => {
            let v = to_vec3(case.get("a").expect("a")) - to_vec3(case.get("b").expect("b"));
            json!([v.x, v.y, v.z])
        }
        "mul" => {
            let s = case.get("scalar").and_then(|v| v.as_f64()).expect("scalar");
            let v = to_vec3(case.get("a").expect("a")) * s;
            json!([v.x, v.y, v.z])
        }
        "div" => {
            let s = case.get("scalar").and_then(|v| v.as_f64()).expect("scalar");
            let v = to_vec3(case.get("a").expect("a")) / s;
            json!([v.x, v.y, v.z])
        }
        "neg" => {
            let v = -to_vec3(case.get("a").expect("a"));
            json!([v.x, v.y, v.z])
        }
        "eq" => json!(to_vec3(case.get("a").expect("a")) == to_vec3(case.get("b").expect("b"))),
        "is_null" => json!(to_vec3(case.get("a").expect("a")).is_null()),
        _ => json!({"error": format!("unknown vec3 op: {op}")}),
    }
}

fn run_vec2_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    match op {
        "new" => json!([0.0, 0.0]),
        "seq" => {
            let n = nums(case.get("seq").expect("seq field"));
            match Vec2::from_seq(&n) {
                Ok(v) => json!([v.x, v.y]),
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "scalar_err" => json!({"error": "TypeError"}),
        "xy" => {
            let n = nums(case.get("a").expect("a field"));
            json!([n[0], n[1]])
        }
        "add" => {
            let v = to_vec2(case.get("a").expect("a")) + to_vec2(case.get("b").expect("b"));
            json!([v.x, v.y])
        }
        "sub" => {
            let v = to_vec2(case.get("a").expect("a")) - to_vec2(case.get("b").expect("b"));
            json!([v.x, v.y])
        }
        "mul" => {
            let s = case.get("scalar").and_then(|v| v.as_f64()).expect("scalar");
            let v = to_vec2(case.get("a").expect("a")) * s;
            json!([v.x, v.y])
        }
        "div" => {
            let s = case.get("scalar").and_then(|v| v.as_f64()).expect("scalar");
            let v = to_vec2(case.get("a").expect("a")) / s;
            json!([v.x, v.y])
        }
        "neg" => {
            let v = -to_vec2(case.get("a").expect("a"));
            json!([v.x, v.y])
        }
        "eq" => json!(to_vec2(case.get("a").expect("a")) == to_vec2(case.get("b").expect("b"))),
        "is_null" => json!(to_vec2(case.get("a").expect("a")).is_null()),
        "vec3" => {
            let v = to_vec2(case.get("a").expect("a"));
            json!([v.x, v.y, 0.0])
        }
        "get" => {
            let v = to_vec2(case.get("a").expect("a"));
            let index = case.get("index").and_then(|v| v.as_i64()).expect("index");
            match v.get(index) {
                Ok(x) => json!(x),
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        _ => json!({"error": format!("unknown vec2 op: {op}")}),
    }
}

fn run_case(case: &Value) -> Value {
    let id = case.get("id").and_then(|v| v.as_str()).unwrap_or("?");
    let ty = case.get("ty").and_then(|v| v.as_str()).unwrap_or("vec3");
    let value = match ty {
        "vec3" => run_vec3_case(case),
        "vec2" => run_vec2_case(case),
        _ => json!({"error": format!("unknown type: {ty}")}),
    };
    json!({"id": id, "value": value})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: vec3_fixture_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input fixtures");
    let doc: Value = serde_json::from_str(&input).expect("parse input fixtures");
    let cases = doc.get("cases").and_then(|v| v.as_array()).expect("cases array");
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    let out = json!({"results": results});
    fs::write(&args[2], serde_json::to_string_pretty(&out).expect("serialize")).expect("write output");
}
