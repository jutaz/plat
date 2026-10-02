//! Fixture runner for document bound DIMSTYLE / SORTENTSTABLE / FIELDLIST parity:
//! replays an op-script on `Drawing::new(version)`, one result per step.
//!
//! Usage: entity_doc_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Obj, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::layer_ovr::objects_new_entity;
use dxf_doc::layout_core;
use dxf_doc::objects::{export_object, object_view};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{BLOCK_RECORD, DIMSTYLE, STYLE};
use dxf_doc::view;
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

fn named(st: &State, step: &Value, key: &str) -> Res<Id> {
    st.names.get(s(step, key)).copied().ok_or(PyErr::KeyError)
}

fn attribs_of(step: &Value) -> Vec<(String, Value)> {
    match step.get("attribs") {
        Some(Value::Object(map)) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => Vec::new(),
    }
}

/// `$name` stands for the handle of a named entity.
fn resolve(st: &State, text: &str) -> Res<String> {
    let Some(name) = text.strip_prefix('$') else { return Ok(text.to_string()) };
    let id = st.names.get(name).copied().ok_or(PyErr::KeyError)?;
    st.doc.tables.db.handle_of(id)?.ok_or(PyErr::Unsupported)
}

fn pairs_of(st: &State, step: &Value) -> Res<Vec<(String, String)>> {
    step["pairs"]
        .as_array()
        .expect("pairs")
        .iter()
        .map(|p| Ok((resolve(st, p[0].as_str().expect("handle"))?, resolve(st, p[1].as_str().expect("sort"))?)))
        .collect()
}

fn object_json(st: &State, id: Id) -> Res<Value> {
    let db = &st.doc.tables.db;
    let mut out = view::view(db, id)?;
    if let Value::Object(extra) = object_view(db, id) {
        for (k, v) in extra.into_iter().filter(|(k, _)| matches!(k.as_str(), "dict" | "table" | "handles" | "data" | "csd" | "source" | "target" | "faces")) {
            out[k] = v;
        }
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
        "style_new" => {
            st.doc.tables.new_op(STYLE, &PyVal::Str(s(step, "name").to_string()), Vec::new())?;
        }
        "dimstyle_new" => {
            let attribs: Res<Attribs> = attribs_of(step).iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect();
            let id = st.doc.tables.new_op(DIMSTYLE, &PyVal::Str(s(step, "name").to_string()), attribs?)?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "set_arrows" => {
            let id = named(st, step, "ref")?;
            let arg = |k: &str| step.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let names = [arg("blk"), arg("blk1"), arg("blk2"), arg("ldrblk")];
            st.doc.dimstyle_set_arrows(id, [&names[0], &names[1], &names[2], &names[3]])?;
        }
        "set_handles" => {
            let id = named(st, step, "ref")?;
            st.doc.dimstyle_set_handles(id)?;
        }
        "post_load" => {
            st.doc.tables.dimstyle_post_load()?;
        }
        "set_tick" | "set_text_align" | "set_text_format" | "set_dimline_format" | "set_extline_format" | "set_extline1" | "set_extline2" => {
            let id = named(st, step, "ref")?;
            st.doc.dimstyle_format(id, op, &step["args"])?;
        }
        "set_attr" => {
            let id = named(st, step, "ref")?;
            st.doc.tables.db.set_ns(id, s(step, "key"), step["value"].clone())?;
        }
        "get_attr" => {
            let id = named(st, step, "ref")?;
            let value = st.doc.tables.db.alive(id)?.entity.ns.get(s(step, "key"), Value::Null).map_err(dxf_doc::entitydb::ns_err)?;
            return Ok(value);
        }
        "has_block" => return Ok(json!(st.doc.blocks.contains(&st.doc.tables, &PyVal::Str(s(step, "name").to_string()))?)),
        "export_dimstyles" => return Ok(json!(st.doc.export_dimstyle_table(s(step, "version"))?)),
        "new_object" => {
            let dxftype = s(step, "type");
            let id = if dxftype == "FIELDLIST" {
                st.doc.new_fieldlist(&attribs_of(step))?
            } else {
                objects_new_entity(&mut st.doc, dxftype, &attribs_of(step))?
            };
            st.names.insert(s(step, "as").to_string(), id);
        }
        "set_units" => st.doc.set_units_enum(step["value"].as_i64().ok_or(PyErr::TypeError)?)?,
        "obj_assign" => {
            let id = named(st, step, "ref")?;
            st.doc.object_assign(id, s(step, "field"), &step["value"])?;
        }
        "new_geodata" => {
            let record = record_of(st, s(step, "layout"))?;
            let id = st.doc.new_geodata(record, &attribs_of(step))?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "get_geodata" => {
            let record = record_of(st, s(step, "layout"))?;
            return Ok(match st.doc.get_geodata(record) {
                Some(id) => json!(st.doc.tables.db.handle_of(id)?),
                None => Value::Null,
            });
        }
        "setup_local_grid" => {
            let id = named(st, step, "ref")?;
            let crs = step.get("crs").and_then(Value::as_str);
            st.doc.geodata_setup_local_grid(id, &step["design"], &step["reference"], step.get("north").unwrap_or(&json!([0.0, 1.0])), crs)?;
        }
        "sort_append" => {
            let id = named(st, step, "ref")?;
            let (handle, sort) = (resolve(st, s(step, "handle"))?, resolve(st, s(step, "sort"))?);
            st.doc.sort_append(id, &handle, &sort)?;
        }
        "sort_clear" => st.doc.sort_clear(named(st, step, "ref")?)?,
        "sort_set_handles" => {
            let id = named(st, step, "ref")?;
            let pairs = pairs_of(st, step)?;
            st.doc.sort_set_handles(id, &pairs)?;
        }
        "sort_remove_handle" => {
            let id = named(st, step, "ref")?;
            let handle = resolve(st, s(step, "handle"))?;
            st.doc.sort_remove_handle(id, &handle)?;
        }
        "sort_remove_invalid" => st.doc.sort_remove_invalid_handles(named(st, step, "ref")?)?,
        "sort_len" | "sort_iter" => {
            let id = named(st, step, "ref")?;
            return match &st.doc.tables.db.alive(id)?.extra.obj {
                Some(Obj::Sort(table)) if op == "sort_len" => Ok(json!(table.len())),
                Some(Obj::Sort(table)) => Ok(json!(table)),
                _ => Err(PyErr::AttributeError),
            };
        }
        "set_handles_list" => {
            let id = named(st, step, "ref")?;
            let handles = step["handles"].as_array().expect("handles").iter().map(|h| resolve(st, h.as_str().expect("handle"))).collect::<Res<Vec<_>>>()?;
            st.doc.set_object_handles(id, handles)?;
        }
        "export_obj" => {
            let id = named(st, step, "ref")?;
            let mut out = String::new();
            export_object(&mut st.doc.tables.db, id, s(step, "version"), &mut out)?;
            return Ok(json!(out));
        }
        "add_line" => {
            let record = record_of(st, s(step, "layout"))?;
            let mut args = Args::default();
            for key in ["a", "b"] {
                args.positional.push(PyVal::from_json(&step[key])?);
            }
            let version = st.doc.version.clone();
            let id = factories::add(&mut st.doc.tables.db, &version, record, "add_line", &args, &Vec::new())?;
            st.names.insert(s(step, "as").to_string(), id);
            return Ok(json!(st.doc.tables.db.handle_of(id)?));
        }
        "set_redraw_order" => {
            let record = record_of(st, s(step, "layout"))?;
            let pairs = pairs_of(st, step)?;
            let State { doc, .. } = st;
            layout_core::set_redraw_order(&mut doc.tables.db, &mut doc.objects, record, pairs)?;
        }
        "get_redraw_order" => {
            let record = record_of(st, s(step, "layout"))?;
            return Ok(json!(layout_core::get_redraw_order(&st.doc.tables.db, record)?));
        }
        "redraw_order_table" => {
            let record = record_of(st, s(step, "layout"))?;
            let db = &st.doc.tables.db;
            let xdict = db.alive(record)?.extra.xdict.ok_or(PyErr::AttributeError)?;
            let Some(Obj::Dict { entries, .. }) = &db.alive(xdict)?.extra.obj else { return Err(PyErr::Unsupported) };
            let handle = &entries.iter().find(|(k, _)| k == "ACAD_SORTENTS").ok_or(PyErr::DxfKeyError)?.1;
            st.names.insert(s(step, "as").to_string(), db.get(handle).ok_or(PyErr::KeyError)?);
        }
        "entities_in_redraw_order" => {
            let record = record_of(st, s(step, "layout"))?;
            let reverse = step.get("reverse").and_then(Value::as_bool).unwrap_or(false);
            let db = &st.doc.tables.db;
            let handles = st.doc.entities_in_redraw_order(record, reverse)?.into_iter().map(|e| db.handle_of(e)).collect::<Res<Vec<_>>>()?;
            return Ok(json!(handles));
        }
        "view" => return object_json(st, named(st, step, "ref")?),
        "copy_attr" => {
            let from = *st.names.get(s(step, "from")).ok_or(PyErr::KeyError)?;
            let id = named(st, step, "ref")?;
            let value = st.doc.tables.db.alive(from)?.entity.ns.get(s(step, "from_key"), Value::Null).map_err(dxf_doc::entitydb::ns_err)?;
            st.doc.tables.db.set_ns(id, s(step, "key"), value)?;
        }
        "block_names" => {
            let db = &st.doc.tables.db;
            let mut names: Vec<String> = st
                .doc
                .tables
                .iter_entries(BLOCK_RECORD)
                .into_iter()
                .map(|id| db.records[id].entity.ns.attr("name").ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default())
                .collect();
            names.sort();
            return Ok(json!(names));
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
        eprintln!("usage: entity_doc_runner <input.json> <output.json>");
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
