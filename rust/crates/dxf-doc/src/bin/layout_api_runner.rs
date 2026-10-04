//! Fixture runner for `Drawing.layout/paperspace`, `Paperspace.page_setup` and
//! `ARROWS.create_block`: replays an op-script on `Drawing::new(version)`.
//!
//! Usage: layout_api_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, Id, Res};
use dxf_doc::layout_api::{PageScale, PageSetup};
use dxf_doc::layout_core;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use serde_json::{json, Value};
use std::fs;

const LAYOUT_ATTRS: [&str; 24] = [
    "plot_layout_flags", "page_setup_name", "plot_configuration_file", "paper_size", "left_margin", "bottom_margin",
    "right_margin", "top_margin", "paper_width", "paper_height", "scale_numerator", "scale_denominator",
    "plot_paper_units", "plot_rotation", "plot_origin_x_offset", "plot_origin_y_offset", "standard_scale_type",
    "unit_factor", "limmin", "limmax", "extmin", "extmax", "viewport_handle", "taborder",
];
const ENTITY_ATTRS: [&str; 22] = [
    "layer", "color", "linetype", "const_width", "flags", "start", "end", "center", "radius", "start_angle", "end_angle",
    "vtx0", "vtx1", "vtx2", "vtx3", "default_start_width", "default_end_width", "bulge", "location", "width", "height", "id",
];

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step.get(key).and_then(Value::as_str).unwrap_or("")
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn norm(v: Value) -> Value {
    match v {
        Value::Array(items) => Value::Array(items.into_iter().map(norm).collect()),
        Value::Number(n) => json!(n.as_f64()),
        other => other,
    }
}

fn attr_dump(doc: &mut Drawing, id: Id, keys: &[&str]) -> Res<Value> {
    let ns = &doc.tables.db.alive(id)?.entity.ns;
    let mut out = serde_json::Map::new();
    for key in keys {
        if ns.is_supported(key) {
            out.insert(key.to_string(), norm(ns.get(key, Value::Null).map_err(ns_err)?));
        }
    }
    Ok(Value::Object(out))
}

fn entity_dump(doc: &mut Drawing, id: Id) -> Res<Value> {
    let dxftype = doc.tables.db.alive(id)?.entity.dxftype.clone();
    let mut out = attr_dump(doc, id, &ENTITY_ATTRS)?;
    out["type"] = json!(dxftype);
    let extra = doc.tables.db.records[id].extra.clone().into_inner();
    if dxftype == "LWPOLYLINE" {
        out["lw"] = json!(extra.lw);
    }
    if dxftype == "POLYLINE" {
        let mut verts = Vec::new();
        for v in extra.subs {
            verts.push(attr_dump(doc, v, &ENTITY_ATTRS)?);
        }
        out["vertices"] = json!(verts);
    }
    Ok(out)
}

fn layout_info(doc: &mut Drawing, layout: dxf_doc::drawing::Layout) -> Res<Value> {
    let record = doc.tables.db.alive(layout.block_record)?.entity.ns.attr("name").map_err(ns_err)?;
    Ok(json!({"name": layout.name, "record": record}))
}

fn setup_of(step: &Value) -> Res<PageSetup> {
    let pair = |key: &str, default: [f64; 2]| -> [f64; 2] {
        step.get(key).and_then(Value::as_array).map_or(default, |a| [f(&a[0]), f(&a[1])])
    };
    let size = pair("size", [297.0, 210.0]);
    let offset = pair("offset", [0.0, 0.0]);
    let margins = step.get("margins").and_then(Value::as_array).map_or([0.0; 4], |a| [f(&a[0]), f(&a[1]), f(&a[2]), f(&a[3])]);
    let rotation_value = step.get("rotation").cloned().unwrap_or(json!(0));
    let scale = match step.get("scale") {
        None => PageScale::Standard(16),
        Some(Value::Array(a)) => PageScale::Ratio(f(&a[0]), f(&a[1])),
        Some(Value::Number(n)) if n.is_i64() => PageScale::Standard(n.as_i64().unwrap_or(16)),
        Some(_) => PageScale::Other,
    };
    Ok(PageSetup {
        size: (size[0], size[1]),
        margins,
        units: step.get("units").and_then(Value::as_str).unwrap_or("mm").to_string(),
        offset: (offset[0], offset[1]),
        rotation: f(&rotation_value),
        rotation_value,
        scale,
        name: step.get("name").and_then(Value::as_str).unwrap_or("ezdxf").to_string(),
        device: step.get("device").and_then(Value::as_str).unwrap_or("DWG to PDF.pc3").to_string(),
    })
}

fn run_step(doc: &mut Drawing, step: &Value) -> Res<Value> {
    let name = s(step, "name");
    match s(step, "op") {
        "layout" => {
            let l = doc.layout_api_get(name)?;
            layout_info(doc, l)
        }
        "paperspace" => {
            let l = doc.layout_api_paperspace(name)?;
            layout_info(doc, l)
        }
        "active_layout" => {
            let l = doc.layout_api_active()?;
            layout_info(doc, l)
        }
        "layouts_new" => Ok(json!(doc.layouts_new(name)?.name)),
        "set_active" => {
            doc.layouts_set_active(name)?;
            Ok(Value::Null)
        }
        "page_setup" => {
            let setup = setup_of(step)?;
            doc.page_setup(s(step, "layout"), &setup)?;
            Ok(Value::Null)
        }
        "layout_attrs" => {
            let l = doc.layout_api_get(name)?;
            attr_dump(doc, l.object, &LAYOUT_ATTRS)
        }
        "layout_entities" => {
            let l = doc.layout_api_get(name)?;
            let mut out = Vec::new();
            for e in layout_core::entities(&doc.tables.db, l.block_record) {
                out.push(entity_dump(doc, e)?);
            }
            Ok(json!(out))
        }
        "header" => {
            let v = doc.header.get_item(s(step, "var"))?;
            Ok(match v {
                PyVal::Tuple(items) | PyVal::List(items) => json!(items.iter().map(|i| if let PyVal::Float(x) = i { json!(x) } else { json!(null) }).collect::<Vec<_>>()),
                _ => Value::Null,
            })
        }
        "create_block" => Ok(json!(doc.arrow_create_block(name)?)),
        "arrow_handle" => {
            let handle = doc.arrow_handle(name)?;
            let record = doc.tables.get(BLOCK_RECORD, &PyVal::Str(dxf_tools::render_small::arrows::block_name(&dxf_tools::render_small::arrows::arrow_name(name))))?[0];
            Ok(json!(doc.tables.db.handle_of(record)? == Some(handle)))
        }
        "block_entities" => {
            let record = doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0];
            let mut out = Vec::new();
            for e in layout_core::entities(&doc.tables.db, record) {
                out.push(entity_dump(doc, e)?);
            }
            Ok(json!(out))
        }
        "block_names" => Ok(json!(doc.blocks.block_names(&doc.tables))),
        _ => Err(PyErr::Unsupported),
    }
}

fn run_case(case: &Value) -> Res<Value> {
    let mut doc = Drawing::new(case["version"].as_str().expect("version"))?;
    let steps = case["steps"].as_array().expect("steps");
    Ok(json!(steps
        .iter()
        .map(|step| match run_step(&mut doc, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        })
        .collect::<Vec<_>>()))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: layout_api_runner <input.json> <output.json>");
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
