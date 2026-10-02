//! Fixture runner for the document level graphics remainder (ATTRIB/ATTDEF embedded
//! MTEXT, add_mesh, splines, helix, leader, WIPEOUT): replays an op-script on
//! `Drawing::new(version)` and reports one result per step.
//!
//! Usage: gfx_misc_doc2_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories::{self, Args};
use dxf_doc::factories_more;
use dxf_doc::gfx_doc;
use dxf_doc::image_doc;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use dxf_doc::world;
use dxf_math::Matrix44;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

struct State {
    doc: Drawing,
    names: HashMap<String, Id>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn record_of(st: &State, layout: &str) -> Res<Id> {
    let name = match layout {
        "msp" => "*Model_Space",
        "psp" => "*Paper_Space",
        other => other,
    };
    Ok(st.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
}

fn msp(st: &State) -> Res<Id> {
    record_of(st, "msp")
}

fn named(st: &State, step: &Value, key: &str) -> Res<Id> {
    st.names.get(s(step, key)).copied().ok_or(PyErr::KeyError)
}

fn attribs_of(step: &Value, key: &str) -> Vec<(String, Value)> {
    match step.get(key) {
        Some(Value::Object(map)) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => Vec::new(),
    }
}

fn list<'a>(step: &'a Value, key: &str) -> &'a [Value] {
    step[key].as_array().unwrap_or_else(|| panic!("step needs {key}"))
}

fn floats(step: &Value, key: &str) -> Option<Vec<f64>> {
    step.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect())
}

fn num(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn matrix_of(ops: &[Value]) -> Matrix44 {
    let ms: Vec<Matrix44> = ops
        .iter()
        .map(|op| {
            let op = op.as_array().expect("matrix op");
            match op[0].as_str().expect("name") {
                "translate" => Matrix44::translate(num(&op[1]), num(&op[2]), num(&op[3])),
                "scale" => Matrix44::scale(num(&op[1]), Some(num(&op[2])), Some(num(&op[3]))),
                "z_rotate" => Matrix44::z_rotate(num(&op[1]) * 3.141592653589793 / 180.0),
                other => panic!("matrix op {other}"),
            }
        })
        .collect();
    Matrix44::chain(&ms)
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    let version = st.doc.version.clone();
    match op {
        "new_block" => {
            let State { doc, .. } = st;
            let record = doc.blocks.new_block(&mut doc.tables, &PyVal::Str(s(step, "name").to_string()), &PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]), Vec::new())?;
            let content = step.get("content").cloned().unwrap_or(Value::Null);
            let pt = |x: f64, y: f64| PyVal::Tuple(vec![PyVal::Float(x), PyVal::Float(y)]);
            if content == json!(true) {
                let mut args = Args::default();
                args.positional = vec![pt(-1.0, 0.5), pt(0.0, 0.0)];
                factories::add(&mut doc.tables.db, &version, record, "add_line", &args, &Vec::new())?;
                let mut args = Args::default();
                args.positional = vec![pt(0.25, 0.0), PyVal::Float(0.125)];
                factories::add(&mut doc.tables.db, &version, record, "add_circle", &args, &Vec::new())?;
            } else if content == json!("poly") {
                let poly = factories::new_entity(&mut doc.tables.db, record, "LWPOLYLINE", &Vec::new())?;
                doc.tables.db.records[poly].extra.lw = vec![[-1.0, 0.5, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0, 0.5], [-1.0, -0.5, 0.0, 0.0, 0.0]];
                doc.tables.db.set_ns(poly, "flags", json!(0))?;
            }
        }
        "add_mesh" => {
            let layout = record_of(st, s(step, "layout"))?;
            let id = gfx_doc::add_mesh(&mut st.doc, layout, &attribs_of(step, "attribs"))?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "new_entity" => {
            let layout = record_of(st, s(step, "layout"))?;
            let id = gfx_doc::new_entity(&mut st.doc, layout, s(step, "type"), &attribs_of(step, "attribs"))?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "mesh_edit" => {
            let id = named(st, step, "ref")?;
            gfx_doc::mesh_edit(&mut st.doc, id, list(step, "actions"))?;
        }
        "spline" => {
            let layout = msp(st)?;
            let degree = step.get("degree").and_then(Value::as_i64).unwrap_or(3);
            let knots = floats(step, "knots");
            let weights = floats(step, "weights");
            let weights = if step["kind"] == "rational" { Some(weights.unwrap_or_default()) } else { None };
            let id = gfx_doc::add_open_spline(&mut st.doc, layout, list(step, "points"), weights.as_deref(), degree, knots.as_deref(), &[])?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "helix" => {
            let layout = msp(st)?;
            let id = gfx_doc::add_helix(&mut st.doc, layout, num(&step["radius"]), num(&step["pitch"]), num(&step["turns"]), step["ccw"].as_bool().unwrap_or(true), &attribs_of(step, "attribs"))?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "leader" => {
            let layout = msp(st)?;
            let dimstyle = step.get("dimstyle").and_then(Value::as_str).unwrap_or("EZDXF");
            let id = gfx_doc::add_leader(&mut st.doc, layout, list(step, "vertices"), dimstyle, &attribs_of(step, "attribs"), &attribs_of(step, "override"))?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "leader_virtual" => {
            let id = named(st, step, "ref")?;
            return gfx_doc::leader_virtual(&st.doc, id);
        }
        "attdef" => {
            let layout = msp(st)?;
            let id = factories_more::add_attdef(&mut st.doc, layout, s(step, "tag"))?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "insert_ref" => {
            let layout = msp(st)?;
            let mut args = Args::default();
            args.positional.extend([PyVal::Str("X".to_string()), PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)])]);
            let id = factories::add(&mut st.doc.tables.db, &version, layout, "add_blockref", &args, &Vec::new())?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "attrib" => {
            let insert = st.names.get("i").copied().ok_or(PyErr::KeyError)?;
            let id = factories::add_attrib(&mut st.doc.tables.db, insert, &PyVal::Str(s(step, "tag").to_string()), &PyVal::Str(s(step, "text").to_string()), None, &Vec::new())?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "set_mtext" => {
            let id = named(st, step, "ref")?;
            let graphic = step.get("graphic").and_then(Value::as_bool).unwrap_or(true);
            gfx_doc::set_mtext(&mut st.doc, id, s(step, "text"), &attribs_of(step, "attribs"), graphic)?;
        }
        "discard_mtext" => {
            let id = named(st, step, "ref")?;
            gfx_doc::discard_mtext(&mut st.doc, id)?;
        }
        "virtual_mtext" => {
            let id = named(st, step, "ref")?;
            return gfx_doc::virtual_mtext_view(&mut st.doc, id);
        }
        "plain_mtext" => {
            let id = named(st, step, "ref")?;
            return Ok(json!(gfx_doc::plain_mtext(&st.doc, id)?));
        }
        "transform" => {
            let id = named(st, step, "ref")?;
            gfx_doc::transform(&mut st.doc, id, &matrix_of(list(step, "m")))?;
        }
        "wipeout" => {
            let layout = record_of(st, s(step, "layout"))?;
            let id = image_doc::add_wipeout(&mut st.doc, layout, list(step, "vertices"), &attribs_of(step, "attribs"))?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "wipeout_vars" => st.doc.set_wipeout_variables(step["frame"].as_i64().expect("frame"))?,
        "set_boundary" => {
            let id = named(st, step, "ref")?;
            image_doc::set_boundary_path(&mut st.doc, id, list(step, "vertices"))?;
        }
        "reset_boundary" => {
            let id = named(st, step, "ref")?;
            image_doc::reset_boundary_path(&mut st.doc, id)?;
        }
        "view" => {
            let id = named(st, step, "ref")?;
            return world::entity_view(&st.doc.tables, id);
        }
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn run_case(case: &Value) -> Res<Value> {
    let doc = Drawing::new(s(case, "version"))?;
    let mut st = State { doc, names: HashMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match run_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: gfx_misc_doc2_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let results: Vec<Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let value = match run_case(c) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
