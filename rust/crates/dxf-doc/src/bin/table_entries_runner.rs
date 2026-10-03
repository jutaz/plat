//! Fixture runner for LAYER / STYLE / LTYPE table entry extras (upstream
//! test_117 / test_120 / test_121): replays an op-script on `Drawing::new`,
//! one `{ok} | {error}` result per step.
//!
//! Usage: table_entries_runner <input.json> <output.json>

use dxf_codec::text::{compile_text, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, Id, Res};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::table_entries as te;
use dxf_doc::tables::{load_record, py_err, LAYER, LTYPE, STYLE};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

struct State {
    doc: Drawing,
    names: HashMap<String, Id>,
    fm: dxf_fonts::fonts::FontManager,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn named(st: &State, step: &Value) -> Res<Id> {
    st.names.get(s(step, "ref")).copied().ok_or(PyErr::KeyError)
}

fn float_json(v: f64) -> Value {
    PyVal::Float(v).to_typed_json()
}

fn floats_json(v: &[f64]) -> Value {
    Value::Array(v.iter().map(|&x| float_json(x)).collect())
}

fn items_json(items: &[CompiledItem]) -> Value {
    Value::Array(items.iter().map(CompiledItem::to_json).collect())
}

fn pattern_of(st: &State, id: Id) -> Res<Vec<CompiledItem>> {
    Ok(st.doc.tables.db.alive(id)?.pattern.clone().unwrap_or_default())
}

fn float_list(v: &Value) -> Vec<f64> {
    v.as_array().expect("list").iter().map(|x| x.as_f64().expect("float")).collect()
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        "layer_new" | "style_new" => {
            let idx = if op == "layer_new" { LAYER } else { STYLE };
            let id = st.doc.tables.new_op(idx, &PyVal::Str(s(step, "name").to_string()), Vec::new())?;
            st.names.insert(s(step, "as").to_string(), id);
            Ok(Value::Null)
        }
        "set_xdata" => {
            let id = named(st, step)?;
            st.doc.tables.db.alive_mut(id)?.entity.set_xdata(s(step, "appid"), &step["tags"]).map_err(|e| py_err(&e))?;
            Ok(Value::Null)
        }
        "get_xdata" => {
            let id = named(st, step)?;
            let tags = st.doc.tables.db.alive(id)?.entity.get_xdata(s(step, "appid")).map_err(|e| py_err(&e))?;
            Ok(Value::Array(tags))
        }
        "has_xdata_key" => {
            let id = named(st, step)?;
            Ok(json!(st.doc.tables.db.alive(id)?.entity.xdata.iter().any(|(k, _)| k == s(step, "appid"))))
        }
        "has_appid" => Ok(json!(st.doc.tables.has(dxf_doc::tables::APPID, &PyVal::Str(s(step, "name").to_string()))?)),
        "get_description" => Ok(PyVal::Str(te::layer_description(&st.doc.tables, named(st, step)?)?.as_str().unwrap_or("").to_string()).to_typed_json()),
        "set_description" => {
            let id = named(st, step)?;
            te::set_layer_description(&mut st.doc.tables, id, s(step, "value"))?;
            Ok(Value::Null)
        }
        "get_transparency" => Ok(float_json(te::layer_transparency(&st.doc.tables, named(st, step)?)?)),
        "set_transparency" => {
            let id = named(st, step)?;
            let value = step["value"].as_f64().expect("float");
            te::set_layer_transparency(&mut st.doc.tables, id, value)?;
            Ok(Value::Null)
        }
        "has_ext_font" => Ok(json!(te::has_extended_font_data(&st.doc.tables, named(st, step)?)?)),
        "get_ext_font" => {
            let (family, italic, bold) = te::get_extended_font_data(&st.doc.tables, named(st, step)?)?;
            Ok(json!([family, italic, bold]))
        }
        "set_ext_font" => {
            let id = named(st, step)?;
            let flag = |k: &str| step.get(k).and_then(Value::as_bool).unwrap_or(false);
            te::set_extended_font_data(&mut st.doc.tables, id, s(step, "family"), flag("italic"), flag("bold"))?;
            Ok(Value::Null)
        }
        "discard_ext_font" => {
            let id = named(st, step)?;
            te::discard_extended_font_data(&mut st.doc.tables, id)?;
            Ok(Value::Null)
        }
        "style_attr" | "layer_attr" => {
            let id = named(st, step)?;
            let value = st.doc.tables.db.alive(id)?.entity.ns.attr(s(step, "key")).map_err(ns_err)?;
            Ok(dxf_doc::view::typed_json(&value))
        }
        "style_set_attr" => {
            let id = named(st, step)?;
            st.doc.tables.db.set_ns(id, s(step, "key"), step["value"].clone())?;
            Ok(Value::Null)
        }
        "get_textstyle" => {
            let entry = match step.get("style").and_then(Value::as_str) {
                Some(name) => st.doc.tables.get(STYLE, &PyVal::Str(name.to_string())).ok().map(|ids| ids[0]),
                None => None,
            };
            let values = te::textstyle_summary(&st.doc.tables, entry)?;
            Ok(Value::Array(values.iter().map(dxf_doc::view::typed_json).collect()))
        }
        "load_text" => {
            let kind = s(step, "kind");
            let items = compile_text(s(step, "text")).map_err(|_| PyErr::ValueError)?;
            let tags = XTags::split(items).map_err(|_| PyErr::DxfStructureError)?;
            let record = load_record("AC1027", &tags)?;
            let ns = &record.entity.ns;
            let keys: &[&str] = if kind == "LAYER" { &["name", "color", "linetype"] } else { &["name", "width", "oblique"] };
            let mut out = vec![dxf_doc::view::typed_json(&ns.attr("handle").map_err(ns_err)?)];
            for k in keys {
                out.push(dxf_doc::view::typed_json(&ns.attr(k).map_err(ns_err)?));
            }
            Ok(Value::Array(out))
        }
        "ltype_add" => {
            let name = PyVal::Str(s(step, "name").to_string());
            let pattern = PyVal::from_json(&step["pattern"])?;
            let length = step.get("length").and_then(Value::as_f64).unwrap_or(0.0);
            let id = st.doc.tables.add_ltype_len(&name, pattern, None, length, Vec::new())?;
            st.names.insert(s(step, "as").to_string(), id);
            Ok(Value::Null)
        }
        "ltype_pattern" => Ok(items_json(&pattern_of(st, named(st, step)?)?)),
        "ltype_detached" => {
            let length = step.get("length").and_then(Value::as_f64).unwrap_or(0.0);
            Ok(items_json(&te::complex_pattern(None, s(step, "pattern"), length)?))
        }
        "ltype_is_complex" => Ok(json!(te::is_complex_pattern(&pattern_of(st, named(st, step)?)?))),
        "ltype_style_handle" => Ok(json!(te::pattern_style_handle(&pattern_of(st, named(st, step)?)?))),
        "ltype_simplified" => Ok(floats_json(&te::simplified_line_pattern(&pattern_of(st, named(st, step)?)?)?)),
        "compile_pattern" => {
            let total = step["total"].as_f64();
            Ok(floats_json(&te::compile_line_pattern(total, &float_list(&step["elements"]))?))
        }
        "fm_scan" => {
            let folders: Vec<&str> = step["folders"].as_array().expect("folders").iter().map(|v| v.as_str().expect("str")).collect();
            st.fm.scan_all(&folders).map_err(PyErr::Named)?;
            Ok(Value::Null)
        }
        "make_font" => {
            let id = named(st, step)?;
            let font = te::make_font(&st.doc.tables, &mut st.fm, id, step["cap"].as_f64(), step["width"].as_f64())?;
            Ok(json!([font.class_name(), font.name()]))
        }
        "ltype_count" => Ok(json!(st.doc.tables.len(LTYPE))),
        _ => Err(PyErr::Unsupported),
    }
}

fn run_case(case: &Value) -> Value {
    let value = match Drawing::new(s(case, "version")) {
        Err(e) => json!({"error": e.to_string()}),
        Ok(doc) => {
            let mut st = State { doc, names: HashMap::new(), fm: dxf_fonts::fonts::FontManager::new() };
            let out: Vec<Value> = case["steps"]
                .as_array()
                .expect("steps")
                .iter()
                .map(|step| match run_step(&mut st, step) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e.to_string()}),
                })
                .collect();
            json!({"ok": out})
        }
    };
    json!({"id": case["id"], "value": value})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: table_entries_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let results: Vec<Value> = doc["cases"].as_array().expect("cases").iter().map(run_case).collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
