//! Fixture runner for `LayerOverrides` (upstream test_141) and
//! `ezdxf.tools.standards` setup (upstream test_138): replays an op-script on
//! `Drawing::new(version)` and reports one result per step.
//!
//! Usage: layer_ovr_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::layer_ovr::{self, standards, LayerOverrides};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::LAYER;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

struct State {
    doc: Drawing,
    ids: HashMap<String, Id>,
    ovrs: HashMap<String, LayerOverrides>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn layer_of(st: &State, name: &str) -> Res<Id> {
    Ok(st.doc.tables.get(LAYER, &PyVal::Str(name.to_string()))?[0])
}

/// Resolves `{"$vp": name}` to the handle of a viewport created by `vp_add`.
fn vp_handle(st: &State, v: &Value) -> Res<String> {
    if let Some(name) = v.get("$vp").and_then(Value::as_str) {
        let id = *st.ids.get(name).ok_or(PyErr::KeyError)?;
        return st.doc.tables.db.handle_of(id)?.ok_or(PyErr::Unsupported);
    }
    Ok(v.as_str().expect("vp handle").to_string())
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().expect("array").iter().map(|n| n.as_f64().expect("num")).collect()
}

fn run_ovr(st: &mut State, step: &Value) -> Res<Value> {
    let name = s(step, "ovr");
    let method = s(step, "m");
    let args = step["args"].as_array().cloned().unwrap_or_default();
    let mut ovr = st.ovrs.remove(name).ok_or(PyErr::KeyError)?;
    let result = (|| -> Res<Value> {
        if method == "discard" || method == "has_overrides" {
            let vp = match args.first() {
                Some(v) if !v.is_null() => Some(vp_handle(st, v)?),
                _ => None,
            };
            if method == "discard" {
                ovr.discard(vp.as_deref());
                return Ok(Value::Null);
            }
            return Ok(json!(ovr.has_overrides(vp.as_deref())));
        }
        if method == "commit" {
            ovr.commit(&mut st.doc)?;
            return Ok(Value::Null);
        }
        let vp = vp_handle(st, &args[0])?;
        let doc = &st.doc;
        let int = |i: usize| args[i].as_i64().ok_or(PyErr::TypeError);
        match method {
            "set_color" => ovr.set_color(doc, &vp, int(1)?).map(|_| Value::Null),
            "get_color" => ovr.get_color(doc, &vp).map(|v| json!(v)),
            "set_rgb" => {
                let rgb = if args[1].is_null() { None } else { Some(args[1].as_array().expect("rgb").iter().map(|n| n.as_i64().expect("int")).collect()) };
                ovr.set_rgb(doc, &vp, rgb).map(|_| Value::Null)
            }
            "get_rgb" => ovr.get_rgb(doc, &vp).map(|v| json!(v)),
            "set_transparency" => ovr.set_transparency(doc, &vp, args[1].as_f64().ok_or(PyErr::TypeError)?).map(|_| Value::Null),
            "get_transparency" => ovr.get_transparency(doc, &vp).map(|v| json!(v)),
            "set_linetype" => ovr.set_linetype(doc, &vp, args[1].as_str().ok_or(PyErr::TypeError)?).map(|_| Value::Null),
            "get_linetype" => ovr.get_linetype(doc, &vp).map(|v| json!(v)),
            "set_lineweight" => ovr.set_lineweight(doc, &vp, int(1)?).map(|_| Value::Null),
            "get_lineweight" => ovr.get_lineweight(doc, &vp).map(|v| json!(v)),
            _ => Err(PyErr::Unsupported),
        }
    })();
    st.ovrs.insert(name.to_string(), ovr);
    result
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        "layer_add" => {
            let color = step.get("color").map(PyVal::from_json).transpose()?;
            st.doc.tables.add_layer(&PyVal::Str(s(step, "name").into()), color, None, None, None, None, Vec::new())?;
        }
        "layer_rgb" => {
            let id = layer_of(st, s(step, "layer"))?;
            let rgb = floats(&step["rgb"]);
            let value = dxf_tools::colors::rgb2int([rgb[0] as i64, rgb[1] as i64, rgb[2] as i64]);
            st.doc.tables.db.set_ns(id, "true_color", json!(value))?;
        }
        "layer_discard" => st.doc.tables.discard(LAYER, &PyVal::Str(s(step, "name").into()))?,
        "vp_add" => {
            let id = layer_ovr::add_viewport(
                &mut st.doc,
                s(step, "layout"),
                &floats(&step["center"]),
                [step["size"][0].as_f64().expect("w"), step["size"][1].as_f64().expect("h")],
                &floats(&step["view_center_point"]),
                step["view_height"].as_f64().expect("vh"),
                step["status"].as_i64().expect("status"),
            )?;
            st.ids.insert(s(step, "as").to_string(), id);
            return Ok(json!(st.doc.tables.db.handle_of(id)?));
        }
        "get_ovr" => {
            let id = layer_of(st, s(step, "layer"))?;
            st.ovrs.insert(s(step, "as").to_string(), LayerOverrides::load(&st.doc, id)?);
            return Ok(json!("LayerOverrides"));
        }
        "ovr" => return run_ovr(st, step),
        "layer_prop" => {
            let id = layer_of(st, s(step, "layer"))?;
            let db = &st.doc.tables.db;
            return Ok(match s(step, "p") {
                "has_extension_dict" => json!(layer_ovr::has_extension_dict(db, id)?),
                "color" => json!(layer_ovr::layer_color(db, id)?),
                "xdict_contains" => json!(layer_ovr::xdict_contains(db, id, s(step, "key"))?),
                _ => return Err(PyErr::Unsupported),
            });
        }
        "setup_visual_styles" => standards::setup_visual_styles(&mut st.doc)?,
        "new_object" => {
            let attribs: Vec<(String, Value)> = step["dxfattribs"].as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
            let id = layer_ovr::objects_new_entity(&mut st.doc, s(step, "dxftype"), &attribs)?;
            st.ids.insert(s(step, "as").to_string(), id);
        }
        "object_attrs" => {
            let id = *st.ids.get(s(step, "ref")).ok_or(PyErr::KeyError)?;
            let entity = &st.doc.tables.db.alive(id)?.entity;
            let mut out = vec![json!(entity.dxftype)];
            for key in step["attrs"].as_array().expect("attrs") {
                out.push(entity.ns.attr(key.as_str().expect("attr")).map_err(dxf_doc::entitydb::ns_err)?);
            }
            return Ok(json!(out));
        }
        "visualstyle_dict" => {
            let dict = dxf_doc::drawing::required_dict_pub(&mut st.doc.tables.db, st.doc.rootdict, "ACAD_VISUALSTYLE")?;
            let keys = layer_ovr::dict_keys(&mut st.doc, dict)?;
            return Ok(json!({"len": keys.len(), "wireframe": keys.iter().any(|k| k == "Wireframe"), "keys": keys}));
        }
        "write" => return Ok(json!(st.doc.write_string()?)),
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn run_case(case: &Value) -> Res<Value> {
    let mut doc = Drawing::new(s(case, "version"))?;
    for topic in case["setup"].as_array().cloned().unwrap_or_default() {
        match topic.as_str() {
            Some("linetypes") => standards::setup_linetypes(&mut doc)?,
            Some("visualstyles") => standards::setup_visual_styles(&mut doc)?,
            _ => return Err(PyErr::Unsupported),
        }
    }
    let mut st = State { doc, ids: HashMap::new(), ovrs: HashMap::new() };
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
        eprintln!("usage: layer_ovr_runner <input.json> <output.json>");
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
