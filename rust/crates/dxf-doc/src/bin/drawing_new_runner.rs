//! Fixture runner for `ezdxf.new`: `{version}` -> the written DXF text
//! (fixed metadata) or the Python exception type name.
//!
//! Usage: drawing_new_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::Res;
use dxf_doc::pyval::PyVal;
use serde_json::{json, Value};
use std::fs;

fn header_json(value: PyVal) -> Value {
    match value {
        PyVal::Int(i) => json!(i),
        PyVal::Float(f) => json!(f),
        PyVal::Str(s) => json!(s),
        _ => Value::Null,
    }
}

/// `ops`: appsettings calls `[name, arg]`; each result is the header value
/// the call set (`$CLAYER`, ...) or the exception name.
fn run_op(drawing: &mut Drawing, op: &Value) -> Res<Value> {
    let (name, arg) = (op[0].as_str().expect("op"), &op[1]);
    let text = || arg.as_str().expect("str arg");
    let (var, ()) = match name {
        "layer" => ("$CLAYER", drawing.set_current_layer(text())?),
        "color" => ("$CECOLOR", drawing.set_current_color(arg.as_i64().expect("int"))?),
        "linetype" => ("$CELTYPE", drawing.set_current_linetype(text())?),
        "lineweight" => ("$CELWEIGHT", drawing.set_current_lineweight(arg.as_i64().expect("int"))?),
        "ltscale" => ("$CELTSCALE", drawing.set_current_linetype_scale(arg.as_f64().expect("float"))?),
        "textstyle" => ("$TEXTSTYLE", drawing.set_current_textstyle(text())?),
        "dimstyle" => ("$DIMSTYLE", drawing.set_current_dimstyle(text())?),
        "add_linetype" => return add_entry(drawing, dxf_doc::tables::LTYPE, text()),
        "add_textstyle" => return add_entry(drawing, dxf_doc::tables::STYLE, text()),
        "add_dimstyle" => return add_entry(drawing, dxf_doc::tables::DIMSTYLE, text()),
        _ => panic!("unknown op {name}"),
    };
    Ok(header_json(drawing.header.get_item(var)?))
}

fn add_entry(drawing: &mut Drawing, table: usize, name: &str) -> Res<Value> {
    drawing.tables.new_op(table, &PyVal::Str(name.to_string()), Vec::new())?;
    Ok(Value::Null)
}

fn run(case: &Value) -> Res<Value> {
    let mut drawing = Drawing::new(case["version"].as_str().expect("version"))?;
    if let Some(ops) = case.get("ops").and_then(Value::as_array) {
        let results: Vec<Value> = ops
            .iter()
            .map(|op| match run_op(&mut drawing, op) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            })
            .collect();
        return Ok(json!(results));
    }
    Ok(json!(drawing.write_string()?))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: drawing_new_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases
        .iter()
        .map(|c| {
            let value = match run(c) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
