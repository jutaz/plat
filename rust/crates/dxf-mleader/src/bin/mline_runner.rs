//! Fixture runner for MLINE geometry (upstream test_237_mline).
//!
//! Case: `{"id", "kind": "mline"|"vertex_new", ...}`; the result is a state
//! dump or `{"error": <PythonExcName>}`.
//!
//! Usage: mline_runner <input.json> <output.json>

use dxf_math::{Matrix44, Vec3};
use dxf_mleader::mline::{MLine, Style, Vertex};
use serde_json::{json, Value};
use std::fs;

type Res<T> = Result<T, String>;

fn f(v: &Value) -> Res<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

fn vec3(v: &Value) -> Res<Vec3> {
    let a = v.as_array().ok_or("TypeError")?;
    Ok(Vec3::from_xyz(f(&a[0])?, f(&a[1])?, f(&a[2])?))
}

fn vec3s(v: &Value) -> Res<Vec<Vec3>> {
    v.as_array().ok_or("TypeError")?.iter().map(vec3).collect()
}

fn param_lists(v: &Value) -> Res<Vec<Vec<f64>>> {
    v.as_array()
        .ok_or("TypeError")?
        .iter()
        .map(|row| -> Res<Vec<f64>> { row.as_array().ok_or("TypeError")?.iter().map(f).collect() })
        .collect()
}

fn jv(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn dump(m: &MLine) -> Value {
    let text: String = m.vertices.iter().map(Vertex::export).collect();
    let vertices: Vec<Value> = m
        .vertices
        .iter()
        .map(|v| {
            json!({
                "location": jv(v.location), "line_direction": jv(v.line_direction),
                "miter_direction": jv(v.miter_direction),
                "line_params": v.line_params, "fill_params": v.fill_params,
            })
        })
        .collect();
    json!({
        "count": m.vertices.len(), "start_location": jv(m.start_location()),
        "extrusion": jv(m.extrusion), "scale_factor": m.scale_factor,
        "justification": m.justification, "flags": m.flags, "is_closed": m.is_closed(),
        "vertices": vertices, "text": text,
    })
}

fn run_mline(case: &Value) -> Res<Value> {
    let style = &case["style"];
    let style = Style {
        offsets: style["offsets"].as_array().ok_or("TypeError")?.iter().map(f).collect::<Res<_>>()?,
        start_angle: f(&style["start_angle"])?,
        end_angle: f(&style["end_angle"])?,
    };
    let closed = case["close"].as_bool().unwrap_or(false);
    let mut mline = MLine {
        vertices: Vec::new(),
        extrusion: vec3(&case["extrusion"])?,
        scale_factor: f(&case["scale_factor"])?,
        justification: case["justification"].as_i64().ok_or("TypeError")?,
        flags: if closed { 2 } else { 0 },
        style,
    };
    for op in case["ops"].as_array().cloned().unwrap_or_default() {
        match op["op"].as_str().ok_or("TypeError")? {
            "extend" => mline.extend(vec3s(&op["vertices"])?),
            "set_justification" => mline.set_justification(op["value"].as_i64().ok_or("TypeError")?),
            "set_scale_factor" => mline.set_scale_factor(f(&op["value"])?),
            "close" => mline.close(op["state"].as_bool().ok_or("TypeError")?),
            "transform" => {
                let values: Vec<f64> = op["m"].as_array().ok_or("TypeError")?.iter().map(f).collect::<Res<_>>()?;
                mline.transform(&Matrix44::from_slice(&values).map_err(|_| "ValueError")?)
            }
            other => return Err(format!("unknown op {other}")),
        }
        .map_err(str::to_string)?;
    }
    Ok(dump(&mline))
}

fn style_of(v: &Value) -> Res<Style> {
    Ok(Style {
        offsets: v["offsets"].as_array().ok_or("TypeError")?.iter().map(f).collect::<Res<_>>()?,
        start_angle: f(&v["start_angle"])?,
        end_angle: f(&v["end_angle"])?,
    })
}

/// Scripted `MLine` API session: one `{"ok"|"error"}` entry per op.
fn run_mline_api(case: &Value) -> Res<Value> {
    let closed = case["close"].as_bool().unwrap_or(false);
    let mut mline = MLine {
        vertices: Vec::new(),
        extrusion: vec3(&case["extrusion"])?,
        scale_factor: f(&case["scale_factor"])?,
        justification: case["justification"].as_i64().ok_or("TypeError")?,
        flags: if closed { 2 } else { 0 },
        style: style_of(&case["style"])?,
    };
    let mut out = Vec::new();
    for op in case["ops"].as_array().cloned().unwrap_or_default() {
        let step = (|| -> Res<Value> {
            match op["op"].as_str().ok_or("TypeError")? {
                "extend" => mline.extend(vec3s(&op["vertices"])?).map(|_| Value::Null).map_err(str::to_string),
                "set_justification" => mline.set_justification(op["value"].as_i64().ok_or("TypeError")?).map(|_| Value::Null).map_err(str::to_string),
                "set_scale_factor" => mline.set_scale_factor(f(&op["value"])?).map(|_| Value::Null).map_err(str::to_string),
                "close" => mline.close(op["state"].as_bool().ok_or("TypeError")?).map(|_| Value::Null).map_err(str::to_string),
                "transform" => {
                    let values: Vec<f64> = op["m"].as_array().ok_or("TypeError")?.iter().map(f).collect::<Res<_>>()?;
                    mline.transform(&Matrix44::from_slice(&values).map_err(|_| "ValueError")?).map(|_| Value::Null).map_err(str::to_string)
                }
                "set_style" => mline.set_style(style_of(&op["style"])?).map(|_| Value::Null).map_err(str::to_string),
                "clear" => {
                    mline.clear();
                    Ok(Value::Null)
                }
                "get_locations" => Ok(json!(mline.get_locations().into_iter().map(jv).collect::<Vec<_>>())),
                "start_location" => Ok(jv(mline.start_location())),
                "start_caps" => Ok(json!(mline.start_caps())),
                "end_caps" => Ok(json!(mline.end_caps())),
                "set_start_caps" => {
                    mline.set_start_caps(op["value"].as_bool().ok_or("TypeError")?);
                    Ok(Value::Null)
                }
                "set_end_caps" => {
                    mline.set_end_caps(op["value"].as_bool().ok_or("TypeError")?);
                    Ok(Value::Null)
                }
                "is_closed" => Ok(json!(mline.is_closed())),
                "dump" => Ok(dump(&mline)),
                other => Err(format!("unknown op {other}")),
            }
        })();
        out.push(match step {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e}),
        });
    }
    Ok(Value::Array(out))
}

fn run_vertex_new(case: &Value) -> Res<Value> {
    let v = Vertex::new(
        vec3(&case["location"])?,
        vec3(&case["line_direction"])?,
        vec3(&case["miter_direction"])?,
        param_lists(&case["line_params"])?,
        param_lists(&case["fill_params"])?,
    )
    .map_err(str::to_string)?;
    Ok(json!({"location": jv(v.location), "text": v.export()}))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("input")).expect("json");
    let results: Vec<Value> = input["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| {
            let outcome = match case["kind"].as_str() {
                Some("mline") => run_mline(case),
                Some("mline_api") => run_mline_api(case),
                Some("vertex_new") => run_vertex_new(case),
                other => Err(format!("unknown kind {other:?}")),
            };
            json!({"id": case["id"], "value": outcome.unwrap_or_else(|e| json!({"error": e}))})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).expect("output");
}
