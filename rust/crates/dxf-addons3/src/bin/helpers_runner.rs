//! Fixture runner for the private `_fmt_*` helpers of `ezdxf.addons.dxf2code`.
//! Cases: `{"id", "fn", "args"}`; value is the list of produced lines.

use dxf_addons3::dxf2code::{fmt_api_call, fmt_dxf_tags, fmt_list, fmt_mapping, py_str, Attribs};
use serde_json::{json, Value};
use std::fs;

fn pairs(v: &Value) -> Attribs {
    v.as_array().into_iter().flatten().map(|p| (p[0].as_str().unwrap_or("").to_string(), p[1].clone())).collect()
}

fn run_case(case: &Value) -> Value {
    let a = &case["args"];
    let indent = a[1].as_u64().unwrap_or(0) as usize;
    match case["fn"].as_str().unwrap_or("") {
        "fmt_mapping" => json!(fmt_mapping(&pairs(&a[0]), indent)),
        "fmt_list" => {
            let items: Vec<String> = a[0].as_array().into_iter().flatten().map(py_str).collect();
            json!(fmt_list(&items, indent))
        }
        "fmt_api_call" => {
            let args: Vec<&str> = a[1].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            json!(fmt_api_call(a[0].as_str().unwrap_or(""), &args, &pairs(&a[2])))
        }
        "fmt_dxf_tags" => {
            let tags: Vec<(i64, Value)> =
                a[0].as_array().into_iter().flatten().map(|t| (t[0].as_i64().unwrap_or(0), t[1].clone())).collect();
            json!(fmt_dxf_tags(&tags, indent))
        }
        _ => json!({"error": "Unsupported"}),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).unwrap()).unwrap();
    let results: Vec<Value> = input["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| json!({"id": c["id"], "value": run_case(c)}))
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).unwrap();
}
