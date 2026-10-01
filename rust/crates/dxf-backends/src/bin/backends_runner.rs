//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.
use dxf_backends::{crc, hpgl2};
use serde_json::{json, Value};
use std::fs;

fn hex(v: &Value) -> Vec<u8> {
    let s = v.as_str().expect("hex");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn run(f: &str, a: &[Value]) -> Value {
    match f {
        "crc8" => json!(crc::crc8(&hex(&a[0]), a[1].as_i64().unwrap())),
        "crc32" => json!(crc::crc32(&hex(&a[0]), a[1].as_i64().unwrap())),
        _ => hpgl2::bridge::run(f, a)
            .or_else(|| dxf_backends::json_bridge::run(f, a))
            .or_else(|| dxf_backends::plotter_bridge::run(f, a))
            .or_else(|| dxf_backends::svg_bridge::run(f, a))
            .unwrap_or_else(|| panic!("unknown fn {f}")),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).unwrap()).unwrap();
    let results: Vec<Value> = input["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let a = c["args"].as_array().unwrap();
            json!({"id": c["id"], "value": run(c["fn"].as_str().unwrap(), a)})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).unwrap();
}
