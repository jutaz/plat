//! Fixture runner: reads Vec3 ops JSON, evaluates with Rust `Vec3`,
//! writes results JSON. This is the bridge that lets the existing pytest
//! suite test Rust without a PyO3 build (same JSON ABI will serve
//! Node/WASM bindings later).
//!
//! Usage: vec3_fixture_runner <input.json> <output.json>

use dxf_math::Vec3;
use serde_json::{json, Value};
use std::fs;

fn to_vec3(v: &Value) -> Vec3 {
    let arr = v.as_array().expect("vec as array");
    let nums: Vec<f64> = arr
        .iter()
        .map(|x| x.as_f64().expect("number"))
        .collect();
    match nums.len() {
        2 => Vec3::from_xy(nums[0], nums[1]),
        3 => Vec3::from_xyz(nums[0], nums[1], nums[2]),
        _ => panic!("fixture vec must have len 2 or 3"),
    }
}

fn tuple_value(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn run_case(case: &Value) -> Value {
    let id = case.get("id").and_then(|v| v.as_str()).unwrap_or("?");
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    let result: Value = match op {
        "new" => tuple_value(Vec3::new()),
        "seq" => {
            let arr = case.get("seq").expect("seq field");
            let nums: Vec<f64> = arr
                .as_array()
                .expect("seq array")
                .iter()
                .map(|x| x.as_f64().expect("number"))
                .collect();
            match Vec3::from_seq(&nums) {
                Ok(v) => tuple_value(v),
                Err(e) => json!({"error": format!("{e:?}")}),
            }
        }
        "xy" => {
            let a = case.get("a").expect("a field");
            let nums: Vec<f64> = a
                .as_array()
                .expect("a array")
                .iter()
                .map(|x| x.as_f64().expect("number"))
                .collect();
            tuple_value(Vec3::from_xy(nums[0], nums[1]))
        }
        "xyz" => tuple_value(to_vec3(case.get("a").expect("a field"))),
        "add" => tuple_value(to_vec3(case.get("a").expect("a")) + to_vec3(case.get("b").expect("b"))),
        "sub" => tuple_value(to_vec3(case.get("a").expect("a")) - to_vec3(case.get("b").expect("b"))),
        "mul" => {
            let s = case.get("scalar").and_then(|v| v.as_f64()).expect("scalar");
            tuple_value(to_vec3(case.get("a").expect("a")) * s)
        }
        "div" => {
            let s = case.get("scalar").and_then(|v| v.as_f64()).expect("scalar");
            tuple_value(to_vec3(case.get("a").expect("a")) / s)
        }
        "neg" => tuple_value(-to_vec3(case.get("a").expect("a"))),
        "eq" => json!(to_vec3(case.get("a").expect("a")) == to_vec3(case.get("b").expect("b"))),
        "is_null" => json!(to_vec3(case.get("a").expect("a")).is_null()),
        _ => json!({"error": format!("unknown op: {op}")}),
    };
    json!({"id": id, "value": result})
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
