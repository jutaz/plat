//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use dxf_dimrender::base::{apply_dimpost, format_text, parse_doc, parse_style, parse_ucs, Dim};
use dxf_dimrender::curved::CurvedDimension;
use dxf_dimrender::dim_ordinate::OrdinateDimension;
use dxf_dimrender::dim_radius::RadiusDimension;
use dxf_dimrender::linear::LinearDimension;
use serde_json::{json, Value};
use std::fs;

type R = Result<Value, &'static str>;

fn linear(a: &[Value]) -> R {
    let doc = parse_doc(&a[0]);
    let style = parse_style(&a[1], &a[2]);
    let dim = Dim::from_json(&a[3]);
    let ucs = parse_ucs(&a[4])?;
    let mut d = LinearDimension::new(doc, dim, ucs, style)?;
    if a.get(5).map(|v| v.as_bool().unwrap_or(true)).unwrap_or(true) {
        d.render()?;
        d.finalize()?;
        d.b.commit_check()?;
    }
    Ok(d.result())
}

fn curved(a: &[Value]) -> R {
    let doc = parse_doc(&a[0]);
    let style = parse_style(&a[1], &a[2]);
    let dim = Dim::from_json(&a[3]);
    let ucs = parse_ucs(&a[4])?;
    let mut d = CurvedDimension::new(doc, dim, ucs, style)?;
    if a.get(5).map(|v| v.as_bool().unwrap_or(true)).unwrap_or(true) {
        d.render()?;
        d.finalize()?;
        d.b.commit_check()?;
    }
    Ok(d.result())
}

fn radial(a: &[Value]) -> R {
    let doc = parse_doc(&a[0]);
    let style = parse_style(&a[1], &a[2]);
    let dim = Dim::from_json(&a[3]);
    let ucs = parse_ucs(&a[4])?;
    let diameter = dim.dimtype == 3;
    if dim.dimtype != 3 && dim.dimtype != 4 {
        return Err("DXFValueError");
    }
    let mut d = RadiusDimension::new(doc, dim, ucs, style, diameter)?;
    if a.get(5).map(|v| v.as_bool().unwrap_or(true)).unwrap_or(true) {
        d.render()?;
        d.finalize()?;
        d.b.commit_check()?;
    }
    Ok(d.result())
}

fn ordinate(a: &[Value]) -> R {
    let doc = parse_doc(&a[0]);
    let style = parse_style(&a[1], &a[2]);
    let dim = Dim::from_json(&a[3]);
    let ucs = parse_ucs(&a[4])?;
    let present = [0, 1, 2].map(|i| a[3]["present"][i].as_bool().unwrap_or(false));
    let hd = a[3]["horizontal_direction"].as_f64().unwrap_or(0.0);
    let mut d = OrdinateDimension::new(doc, dim, ucs, style, present, hd)?;
    if a.get(5).map(|v| v.as_bool().unwrap_or(true)).unwrap_or(true) {
        d.render()?;
        d.finalize()?;
        d.b.commit_check()?;
    }
    Ok(d.result())
}

fn run(c: &Value) -> R {
    let a = c["args"].as_array().expect("args");
    match c["fn"].as_str().expect("fn") {
        "linear" => linear(a),
        "curved" => curved(a),
        "radial" => radial(a),
        "ordinate" => ordinate(a),
        "format_text" => {
            let rnd = a[1].as_f64();
            let dec = a[2].as_i64();
            format_text(a[0].as_f64().unwrap(), rnd, dec, a[3].as_i64().unwrap(), a[4].as_str().unwrap()).map(Value::String)
        }
        "detect_closer_defpoint" => {
            let v = |x: &Value| dxf_dimrender::base::V2::new(x[0].as_f64().unwrap(), x[1].as_f64().unwrap());
            let r = dxf_dimrender::curved::detect_closer_defpoint(v(&a[0]), v(&a[1]), v(&a[2]), v(&a[3]));
            Ok(json!([r.x, r.y]))
        }
        "apply_dimpost" => apply_dimpost(a[0].as_str().unwrap(), a[1].as_str().unwrap()).map(Value::String),
        other => panic!("unknown fn {other}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: dimrender_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read")).expect("parse");
    let results: Vec<Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let value = match run(c) {
                Ok(v) => v,
                Err(e) => json!({"error": e}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).expect("write");
}
