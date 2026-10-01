//! Fixture runner for limits/extents (test_425), XClip (test_429) and
//! replace_entity (test_243) parity: replays an op-script on `Drawing::new(version)`.
//!
//! Usage: misc_doc_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::layout_core;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::replace;
use dxf_doc::tables::{to_json, BLOCK_RECORD, VPORT};
use dxf_doc::xclip::{parse_xclip_vertices, Clipper};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

const TEST_BLK: &str = "TEST_BLK";
const EMPTY_BLK: &str = "EMPTY_BLK";
const BASE_BLK: &str = "BASE_BLK";
const COMMON: [&str; 5] = ["layer", "color", "lineweight", "ltscale", "linetype"];

struct State {
    doc: Drawing,
    names: HashMap<String, Id>,
    clips: HashMap<String, Clipper>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn msp(st: &State) -> Res<Id> {
    Ok(st.doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".to_string()))?[0])
}

fn named(st: &State, key: &str) -> Res<Id> {
    st.names.get(key).copied().ok_or(PyErr::KeyError)
}

fn clip_of(st: &State, step: &Value) -> Res<Clipper> {
    st.clips.get(s(step, "clip")).copied().ok_or(PyErr::AttributeError)
}

fn attribs_of(step: &Value) -> Res<Attribs> {
    let Some(Value::Object(map)) = step.get("dxfattribs") else { return Ok(Vec::new()) };
    map.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect()
}

fn args_of(step: &Value, key: &str) -> Res<Args> {
    let mut args = Args::default();
    for v in step.get(key).and_then(Value::as_array).cloned().unwrap_or_default() {
        args.positional.push(PyVal::from_json(&v)?);
    }
    Ok(args)
}

fn floats(v: &Value) -> Value {
    match v {
        Value::Array(items) => Value::Array(items.iter().map(floats).collect()),
        Value::Number(n) => json!(n.as_f64()),
        other => other.clone(),
    }
}

fn norm(v: Value) -> Value {
    match v {
        Value::Array(_) => floats(&v),
        other => other,
    }
}

fn setup_xclip(st: &mut State) -> Res<()> {
    let version = st.doc.version.clone();
    let zero = || PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]);
    for (name, base, with_line) in [(TEST_BLK, zero(), true), (EMPTY_BLK, zero(), false), (BASE_BLK, PyVal::Tuple(vec![PyVal::Int(3), PyVal::Int(4)]), true)] {
        let Drawing { tables, blocks, .. } = &mut st.doc;
        blocks.new_block(tables, &PyVal::Str(name.to_string()), &base, Vec::new())?;
        if !with_line {
            continue;
        }
        let record = st.doc.blocks.get(&st.doc.tables, &PyVal::Str(name.to_string()))?.ok_or(PyErr::KeyError)?;
        let mut args = Args::default();
        args.positional.push(PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]));
        args.positional.push(PyVal::Tuple(vec![PyVal::Int(10), PyVal::Int(10)]));
        factories::add(&mut st.doc.tables.db, &version, record, "add_line", &args, &Vec::new())?;
    }
    Ok(())
}

fn vertex_list(step: &Value, key: &str) -> Res<Vec<[f64; 2]>> {
    parse_xclip_vertices(&step[key])
}

fn run_xclip(st: &mut State, op: &str, step: &Value) -> Res<Option<Value>> {
    let version = st.doc.version.clone();
    let value = match op {
        "insert" => {
            let record = msp(st)?;
            let mut args = Args::default();
            args.positional.push(PyVal::Str(s(step, "block").to_string()));
            args.positional.push(PyVal::from_json(&step["at"])?);
            let id = factories::add(&mut st.doc.tables.db, &version, record, "add_blockref", &args, &attribs_of(step)?)?;
            st.names.insert(s(step, "as").to_string(), id);
            Value::Null
        }
        "add_line" => {
            let record = msp(st)?;
            let mut args = Args::default();
            args.positional.push(PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]));
            args.positional.push(PyVal::Tuple(vec![PyVal::Int(1), PyVal::Int(1)]));
            let id = factories::add(&mut st.doc.tables.db, &version, record, "add_line", &args, &Vec::new())?;
            st.names.insert(s(step, "as").to_string(), id);
            Value::Null
        }
        "clip" => {
            let insert = named(st, s(step, "ref"))?;
            let c = st.doc.xclip_new(insert)?;
            st.clips.insert(s(step, "as").to_string(), c);
            Value::Null
        }
        "set_block" | "set_wcs" | "invert" | "discard" => {
            let mut c = clip_of(st, step)?;
            let result = match op {
                "set_block" => st.doc.xclip_set_block(&mut c, &vertex_list(step, "vertices")?),
                "set_wcs" => st.doc.xclip_set_wcs(&mut c, &vertex_list(step, "vertices")?),
                "discard" => st.doc.xclip_discard(&mut c),
                _ => {
                    let extents = if step["extents"].is_null() { None } else { Some(vertex_list(step, "extents")?) };
                    st.doc.xclip_invert(&mut c, extents, step["flag"].as_bool().unwrap_or(false))
                }
            };
            st.clips.insert(s(step, "clip").to_string(), c);
            result?;
            Value::Null
        }
        "enable" | "disable" => {
            let c = clip_of(st, step)?;
            st.doc.xclip_set_enabled(&c, op == "enable")?;
            Value::Null
        }
        "cleanup" => {
            let c = clip_of(st, step)?;
            st.doc.xclip_cleanup(&c);
            Value::Null
        }
        "capture_sf" => {
            let c = clip_of(st, step)?;
            if let Some(sf) = c.sf {
                st.names.insert(s(step, "as").to_string(), sf);
            }
            Value::Null
        }
        "sf_info" => {
            let sf = named(st, s(step, "ref"))?;
            let alive = st.doc.tables.db.records[sf].entity.alive;
            json!({"alive": alive, "in_objects": st.doc.sf_in_objects(sf)})
        }
        "props" => st.doc.xclip_props(&clip_of(st, step)?)?,
        "block_path" => st.doc.xclip_block_path(&clip_of(st, step)?)?.to_json(),
        "wcs_path" => st.doc.xclip_wcs_path(&clip_of(st, step)?)?.to_json(),
        "structure" => st.doc.xclip_structure(&clip_of(st, step)?)?,
        "sf_data" => st.doc.xclip_sf_data(&clip_of(st, step)?)?,
        "sections" => st.doc.xclip_sections(&clip_of(st, step)?)?,
        "insert_xdict" => json!(st.doc.xclip_insert_has_xdict(&clip_of(st, step)?)),
        "objects_len" => json!(st.doc.objects_alive_len()),
        _ => return Ok(None),
    };
    Ok(Some(value))
}

fn vpt_json(v: &Value) -> Value {
    norm(v.clone())
}

fn run_limits(st: &mut State, op: &str, step: &Value) -> Res<Option<Value>> {
    let layout = || step["layout"].as_str().unwrap_or_default().to_string();
    let opt = |key: &str| step.get(key).filter(|v| !v.is_null()).cloned();
    let value = match op {
        "header_get" => norm(to_json(&st.doc.header.get_item(s(step, "var"))?)?),
        "layout_attr" => norm(st.doc.layout_get(&layout(), s(step, "attr"))?),
        "set_layout_attr" => {
            st.doc.layout_set(&layout(), s(step, "attr"), step["value"].clone())?;
            Value::Null
        }
        "reset_extents" => {
            let limits = match (opt("min"), opt("max")) {
                (Some(lo), Some(hi)) => Some((lo, hi)),
                _ => None,
            };
            st.doc.reset_extents(&layout(), limits)?;
            Value::Null
        }
        "reset_limits" => {
            st.doc.reset_limits(&layout(), opt("min"), opt("max"))?;
            Value::Null
        }
        "reset_paper_limits" => {
            st.doc.reset_paper_limits(&layout())?;
            Value::Null
        }
        "update_extents" => {
            st.doc.update_extents()?;
            Value::Null
        }
        "update_limits" => {
            st.doc.update_limits()?;
            Value::Null
        }
        "vport_active" => {
            let ids = st.doc.tables.get(VPORT, &PyVal::Str("*ACTIVE".to_string()))?;
            let ns = &st.doc.tables.db.alive(ids[0])?.entity.ns;
            json!({
                "count": ids.len(),
                "center": vpt_json(&ns.attr("center").map_err(ns_err)?),
                "height": ns.attr("height").map_err(ns_err)?,
            })
        }
        "viewports" => json!(st.doc.layout_viewports(&layout())?.len()),
        "reset_main_viewport" => {
            let vp = st.doc.reset_main_viewport(&layout(), opt("center"), opt("size"))?;
            let ns = &st.doc.tables.db.alive(vp)?.entity.ns;
            json!({
                "center": vpt_json(&ns.attr("center").map_err(ns_err)?),
                "width": ns.attr("width").map_err(ns_err)?,
                "height": ns.attr("height").map_err(ns_err)?,
            })
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}

fn data_of(st: &State, id: Id) -> Res<Value> {
    let record = st.doc.tables.db.alive(id)?;
    let ns = &record.entity.ns;
    let dxftype = record.entity.dxftype.as_str();
    let extra: &[&str] = match dxftype {
        "ELLIPSE" => &["center", "major_axis", "extrusion", "ratio", "start_param", "end_param"],
        "POINT" => &["location"],
        "SPLINE" => &["degree", "flags"],
        _ => &[],
    };
    let mut out = serde_json::Map::new();
    for key in COMMON.iter().chain(extra.iter()) {
        out.insert(key.to_string(), norm(ns.get(key, Value::Null).map_err(ns_err)?));
    }
    if dxftype == "SPLINE" {
        let spline = record.extra.spline.clone().unwrap_or_default();
        out.insert("control_points".into(), json!(spline.control_points));
        out.insert("knots".into(), json!(spline.knots));
        out.insert("weights".into(), json!(spline.weights));
    }
    Ok(Value::Object(out))
}

fn run_replace(st: &mut State, op: &str, step: &Value) -> Res<Option<Value>> {
    let version = st.doc.version.clone();
    let value = match op {
        "add" => {
            let record = msp(st)?;
            let id = factories::add(&mut st.doc.tables.db, &version, record, &format!("add_{}", s(step, "type")), &args_of(step, "args")?, &attribs_of(step)?)?;
            st.names.insert(s(step, "as").to_string(), id);
            Value::Null
        }
        "virtual" => {
            let id = factories::new_virtual(&mut st.doc.tables.db, s(step, "type"), &attribs_of(step)?)?;
            st.names.insert(s(step, "as").to_string(), id);
            Value::Null
        }
        "add_entity" => {
            let record = msp(st)?;
            let id = named(st, s(step, "ref"))?;
            replace::add_entity(&mut st.doc.tables.db, id, record)?;
            Value::Null
        }
        "replace_entity" => {
            let record = msp(st)?;
            let (source, target) = (named(st, s(step, "source"))?, named(st, s(step, "target"))?);
            replace::replace_entity(&mut st.doc.tables.db, source, target, record)?;
            Value::Null
        }
        "db_add" => {
            st.doc.tables.db.add(named(st, s(step, "ref"))?)?;
            Value::Null
        }
        "to_ellipse" | "to_spline" => {
            let source = named(st, s(step, "ref"))?;
            let replace_flag = step["replace"].as_bool().unwrap_or(false);
            let db = &mut st.doc.tables.db;
            let id = if op == "to_ellipse" { replace::to_ellipse(db, source, replace_flag)? } else { replace::to_spline(db, source, replace_flag)? };
            st.names.insert(s(step, "as").to_string(), id);
            Value::Null
        }
        "same_handle" => {
            let db = &st.doc.tables.db;
            json!(db.handle_of(named(st, s(step, "a"))?)? == db.handle_of(named(st, s(step, "b"))?)?)
        }
        "msp_types" => {
            let record = msp(st)?;
            let db = &st.doc.tables.db;
            json!(layout_core::entities(db, record).into_iter().map(|e| db.records[e].entity.dxftype.clone()).collect::<Vec<_>>())
        }
        "info" => {
            let id = named(st, s(step, "ref"))?;
            let record = msp(st)?;
            let db = &st.doc.tables.db;
            if !db.records[id].entity.alive {
                json!({"alive": false})
            } else {
                let handle = db.handle_of(id)?;
                json!({
                    "alive": true,
                    "type": db.records[id].entity.dxftype,
                    "in_msp": layout_core::entities(db, record).contains(&id),
                    "in_db": handle.as_deref().is_some_and(|h| db.get(h).is_some()),
                    "handle_none": handle.is_none(),
                })
            }
        }
        "data" => data_of(st, named(st, s(step, "ref"))?)?,
        _ => return Ok(None),
    };
    Ok(Some(value))
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    if let Some(v) = run_xclip(st, op, step)? {
        return Ok(v);
    }
    if let Some(v) = run_limits(st, op, step)? {
        return Ok(v);
    }
    if let Some(v) = run_replace(st, op, step)? {
        return Ok(v);
    }
    Err(PyErr::Unsupported)
}

fn run_case(case: &Value) -> Res<Vec<Value>> {
    let doc = Drawing::new(s(case, "version"))?;
    let mut st = State { doc, names: HashMap::new(), clips: HashMap::new() };
    let steps = case["steps"].as_array().expect("steps");
    if steps.iter().any(|step| step["op"] == "clip") {
        setup_xclip(&mut st)?;
    }
    let mut out = Vec::new();
    for step in steps {
        out.push(match run_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(out)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: misc_doc_runner <input.json> <output.json>");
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
