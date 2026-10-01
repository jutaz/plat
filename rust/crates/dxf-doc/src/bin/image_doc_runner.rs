//! Fixture runner for document level IMAGE / WIPEOUT / UNDERLAY parity: replays an
//! op-script on `Drawing::new(version)` and reports one result per step.
//!
//! Usage: image_doc_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::image_doc::{self, Fix};
use dxf_doc::layout_core;
use dxf_doc::objects::object_view;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use dxf_doc::view;
use dxf_doc::world;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

struct State {
    doc: Drawing,
    names: HashMap<String, Id>,
    /// handle at creation time (a destroyed entity loses its own)
    handles: HashMap<String, String>,
    /// `ObjectsSection.underlay_key_generator`
    underlay_keys: u64,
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

fn named(st: &State, step: &Value, key: &str) -> Res<Id> {
    st.names.get(s(step, key)).copied().ok_or(PyErr::KeyError)
}

fn remember(st: &mut State, step: &Value, id: Id) {
    let handle = st.doc.tables.db.records[id].entity.ns.get("handle", Value::Null).ok().and_then(|v| v.as_str().map(String::from));
    if let Some(h) = handle {
        st.handles.insert(s(step, "as").to_string(), h);
    }
    st.names.insert(s(step, "as").to_string(), id);
}

fn attribs_of(step: &Value) -> Vec<(String, Value)> {
    match step.get("attribs") {
        Some(Value::Object(map)) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => Vec::new(),
    }
}

fn list<'a>(step: &'a Value, key: &str) -> &'a [Value] {
    step[key].as_array().unwrap_or_else(|| panic!("step needs {key}"))
}

fn alive(st: &State, id: Id) -> bool {
    st.doc.tables.db.records[id].entity.alive
}

fn object_json(st: &State, id: Id) -> Res<Value> {
    let db = &st.doc.tables.db;
    let mut out = view::view(db, id)?;
    if let Value::Object(extra) = object_view(db, id) {
        for (k, v) in extra.into_iter().filter(|(k, _)| k == "dict" || k == "value_code") {
            out[k] = v;
        }
    }
    // EZDXF_META stamp: version and time differ per run (the oracle masks it, too)
    let stamp = db.records[id].entity.dxftype == "DICTIONARYVAR"
        && db.records[id].entity.ns.get("value", Value::Null).ok().and_then(|v| v.as_str().map(|s| s.contains(" @ 20"))).unwrap_or(false);
    if stamp {
        out["attribs"] = json!([["value", ["str", "<stamp>"]]]);
    }
    Ok(out)
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        "new_block" => {
            let State { doc, .. } = st;
            doc.blocks.new_block(&mut doc.tables, &PyVal::Str(s(step, "name").to_string()), &PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]), Vec::new())?;
        }
        "raster" => {
            let get = |k: &str, d: i64| step.get(k).cloned().unwrap_or(json!(d));
            let units = step.get("units").and_then(Value::as_str).unwrap_or("m");
            st.doc.set_raster_variables(get("frame", 0), get("quality", 1), units)?;
        }
        "image_def" => {
            let id = st.doc.add_image_def(s(step, "filename"), step["size"].clone(), step.get("name").and_then(Value::as_str))?;
            remember(st, step, id);
        }
        "image" => {
            let layout = record_of(st, s(step, "layout"))?;
            let def = named(st, step, "def")?;
            let insert = step.get("insert").cloned().unwrap_or(json!([0, 0]));
            let size = step.get("size").cloned().unwrap_or(json!([1, 1]));
            let rotation = step.get("rotation").and_then(Value::as_f64).unwrap_or(0.0);
            let id = image_doc::add_image(&mut st.doc, layout, def, &insert, &size, rotation, &attribs_of(step))?;
            remember(st, step, id);
        }
        "wipeout" => {
            let layout = record_of(st, s(step, "layout"))?;
            let id = image_doc::add_wipeout(&mut st.doc, layout, list(step, "vertices"), &attribs_of(step))?;
            remember(st, step, id);
        }
        "wipeout_vars" => st.doc.set_wipeout_variables(step["frame"].as_i64().expect("frame"))?,
        "underlay_def" => {
            let fmt = step.get("fmt").and_then(Value::as_str).unwrap_or("ext");
            let name = step.get("name").and_then(Value::as_str);
            let id = st.doc.add_underlay_def(s(step, "filename"), fmt, name, &mut st.underlay_keys)?;
            remember(st, step, id);
        }
        "underlay" => {
            let layout = record_of(st, s(step, "layout"))?;
            let def = named(st, step, "def")?;
            let insert = step.get("insert").cloned().unwrap_or(json!([0, 0, 0]));
            let scale = step.get("scale").cloned().unwrap_or(json!([1, 1, 1]));
            let rotation = step.get("rotation").and_then(Value::as_f64).unwrap_or(0.0);
            let id = image_doc::add_underlay(&mut st.doc, layout, def, &insert, &scale, rotation, &attribs_of(step))?;
            remember(st, step, id);
        }
        "set_boundary" => {
            let id = named(st, step, "ref")?;
            image_doc::set_boundary_path(&mut st.doc, id, list(step, "vertices"))?;
        }
        "reset_boundary" => {
            let id = named(st, step, "ref")?;
            image_doc::reset_boundary_path(&mut st.doc, id)?;
        }
        "name_ref" => {
            let id = named(st, step, "ref")?;
            let db = &st.doc.tables.db;
            let value = db.alive(id)?.entity.ns.get(s(step, "attr"), Value::Null).map_err(dxf_doc::entitydb::ns_err)?;
            let target = value.as_str().and_then(|h| db.get(h)).ok_or(PyErr::KeyError)?;
            remember(st, step, target);
        }
        "set_attr" => {
            let id = named(st, step, "ref")?;
            st.doc.tables.db.set_ns(id, s(step, "key"), step["value"].clone())?;
        }
        "post_load" => {
            let id = named(st, step, "ref")?;
            let fix = match step.get("fix").and_then(Value::as_str).unwrap_or("none") {
                "run" => Fix::Run,
                "sabotage" => Fix::Sabotage,
                _ => Fix::Leave,
            };
            return Ok(json!(image_doc::post_load(&mut st.doc, id, fix)?));
        }
        "delete" => {
            let layout = record_of(st, s(step, "layout"))?;
            let id = named(st, step, "ref")?;
            image_doc::delete_entity(&mut st.doc, layout, id)?;
        }
        "purge" => st.doc.tables.db.purge(),
        "purge_objects" => {
            let State { doc, .. } = st;
            doc.objects.purge(&doc.tables.db);
        }
        "copy" => {
            let layout = record_of(st, s(step, "layout"))?;
            let id = named(st, step, "ref")?;
            let copy = image_doc::copy_entity(&mut st.doc, id)?;
            image_doc::add_entity(&mut st.doc, layout, copy)?;
            remember(st, step, copy);
        }
        "duplicate" => {
            let id = named(st, step, "ref")?;
            let copy = image_doc::duplicate_entity(&mut st.doc, id)?;
            remember(st, step, copy);
        }
        "add_entity" => {
            let layout = record_of(st, s(step, "layout"))?;
            let id = named(st, step, "ref")?;
            image_doc::add_entity(&mut st.doc, layout, id)?;
        }
        "unlink" => {
            let layout = record_of(st, s(step, "layout"))?;
            let id = named(st, step, "ref")?;
            layout_core::unlink_entity(&mut st.doc.tables.db, layout, id)?;
        }
        "move" => {
            let source = record_of(st, s(step, "source"))?;
            let target = record_of(st, s(step, "target"))?;
            let id = named(st, step, "ref")?;
            match layout_core::unlink_entity(&mut st.doc.tables.db, source, id) {
                Err(PyErr::ValueError) => return Err(PyErr::DxfValueError),
                Err(e) => return Err(e),
                Ok(()) => image_doc::add_entity(&mut st.doc, target, id)?,
            }
        }
        "view" => {
            let id = named(st, step, "ref")?;
            return world::entity_view(&st.doc.tables, id).or_else(|_| object_json(st, id));
        }
        "view_objects" => {
            let ids = st.doc.objects.ids().to_vec();
            let views = ids.into_iter().filter(|id| alive(st, *id)).map(|id| object_json(st, id)).collect::<Res<Vec<_>>>()?;
            return Ok(Value::Array(views));
        }
        "alive" => return Ok(json!(alive(st, named(st, step, "ref")?))),
        "in_db" => {
            named(st, step, "ref")?;
            let handle = st.handles.get(s(step, "ref"));
            return Ok(json!(handle.is_some_and(|h| st.doc.tables.db.get(h).is_some())));
        }
        "in_objects" => {
            let id = named(st, step, "ref")?;
            return Ok(json!(alive(st, id) && st.doc.objects.ids().contains(&id)));
        }
        "len_objects" => return Ok(json!(st.doc.objects.len())),
        "len_layout" => {
            let layout = record_of(st, s(step, "layout"))?;
            return Ok(json!(layout_core::len(&st.doc.tables.db, layout)));
        }
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn run_case(case: &Value) -> Res<Value> {
    let doc = Drawing::new(s(case, "version"))?;
    let mut st = State { doc, names: HashMap::new(), handles: HashMap::new(), underlay_keys: 1 };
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
        eprintln!("usage: image_doc_runner <input.json> <output.json>");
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
