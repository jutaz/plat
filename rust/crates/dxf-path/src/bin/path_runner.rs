//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use dxf_math::{Matrix44, Ocs, Vec3};
use dxf_path::*;
use serde_json::{json, Value};
use std::fs;

fn vecs_json(v: &[Vec3]) -> Value {
    Value::Array(v.iter().map(|p| vec_to_json(*p)).collect())
}

fn f64_tok(v: &Value) -> Result<f64, PyErr> {
    if let Some(x) = v.as_f64() { return Ok(x); }
    if let Some(s) = v.as_str() {
        return match s { "nan" => Ok(f64::NAN), "inf" => Ok(f64::INFINITY), "-inf" => Ok(f64::NEG_INFINITY), _ => Err("ValueError") };
    }
    Err("ValueError")
}

fn script(start: &Value, ops: &[Value]) -> Result<Value, PyErr> {
    let mut path = Path::new(vec_from_json(start)?)?;
    let mut out: Vec<Value> = vec![];
    for op in ops {
        let name = op[0].as_str().expect("op");
        let v = |i: usize| -> Result<Vec3, PyErr> { vec_from_json(&op[i]) };
        let f = |i: usize| -> Result<f64, PyErr> { f64_tok(&op[i]) };
        match name {
            "line_to" => path.line_to(v(1)?)?,
            "move_to" => path.move_to(v(1)?)?,
            "curve3_to" => path.curve3_to(v(1)?, v(2)?)?,
            "curve4_to" => path.curve4_to(v(1)?, v(2)?, v(3)?)?,
            "close" => { path.close()?; },
            "close_sub_path" => { path.close_sub_path()?; },
            "start" => path.set_start(v(1)?)?,
            "append_path" => path.append_path(&path_from_json(&op[1])?)?,
            "extend_multi_path" => path.extend_multi_path(&path_from_json(&op[1])?)?,
            "to_wcs" => path.to_wcs(&Ocs::new(v(1)?), f(2)?)?,
            "transform" => {
                let vals: Result<Vec<f64>, PyErr> = op[1].as_array().unwrap().iter().map(|x| f64_tok(x)).collect();
                let vals = vals?;
                path = path.transform(&Matrix44::from_slice(&vals).map_err(|_| "ValueError")?)?;
            }
            "reversed" => path = path.reversed(),
            "clockwise" => path = path.clockwise()?,
            "counter_clockwise" => path = path.counter_clockwise()?,
            "set_user_data" => path.set_user_data(Some(op[1].clone())),
            "user_data" => out.push(path.user_data().cloned().unwrap_or(Value::Null)),
            "sub_paths_user_data" => out.push(Value::Array(
                path.sub_paths().iter().map(|p| p.user_data().cloned().unwrap_or(Value::Null)).collect(),
            )),
            "is_closed" => out.push(json!(path.is_closed())),
            "has_lines" => out.push(json!(path.has_lines())),
            "has_curves" => out.push(json!(path.has_curves())),
            "has_sub_paths" => out.push(json!(path.has_sub_paths())),
            "has_cw" => out.push(json!(path.has_clockwise_orientation()?)),
            "len" => out.push(json!(path.len())),
            "start_q" => out.push(vec_to_json(path.start())),
            "end_q" => out.push(vec_to_json(path.end())),
            "control_vertices" => out.push(vecs_json(&path.control_vertices())),
            "command_codes" => out.push(json!(path.command_codes())),
            "bbox" => {
                let b = path.bbox();
                out.push(if b.has_data() { json!([b.min, b.max]) } else { Value::Null });
            }
            "approximate" => out.push(vecs_json(&path.approximate(op[1].as_i64().unwrap())?)),
            "flattening" => out.push(vecs_json(&path.flattening(f(1)?, op[2].as_i64().unwrap())?)),
            "sub_paths" => out.push(Value::Array(path.sub_paths().iter().map(path_to_json).collect())),
            other => panic!("unknown op {other}"),
        }
    }
    Ok(json!({"path": path_to_json(&path), "out": out}))
}

fn run(c: &Value) -> Value {
    let fn_ = c["fn"].as_str().expect("fn");
    let a = c["args"].as_array().expect("args");
    let res = match fn_ {
        "path" => script(&a[0], a[1].as_array().expect("ops")),
        other => nesting::run(other, a)
            .or_else(|| shapes::run(other, a))
            .or_else(|| spline::run(other, a))
            .or_else(|| tools::run(other, a))
            .or_else(|| entity_convert::run(other, a))
            .unwrap_or_else(|| panic!("unknown runner fn: {other}")),
    };
    res.unwrap_or_else(|e| json!({"error": e}))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(|c| json!({"id": c["id"], "value": run(c)})).collect();
    fs::write(&args[2], serde_json::to_string_pretty(&json!({"results": results})).expect("serialize")).expect("write output");
}
