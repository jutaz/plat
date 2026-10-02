//! Fixture runner for `DXFGraphic.unlink_from_layout` of an entity bound to a
//! document (`test_112a_dxfgfx.py::test_unlink_from_layout`).
//!
//! Usage: gfx_api_doc_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, Res};
use dxf_doc::factories::{self, Args};
use dxf_doc::layout_core;
use dxf_doc::pyval::PyVal;
use serde_json::{json, Value};
use std::fs;

fn run_case(case: &Value) -> Res<Value> {
    let mut doc = Drawing::new(case["version"].as_str().expect("version"))?;
    let version = doc.version.clone();
    let msp = doc.layouts_get("Model")?;
    let location = PyVal::Tuple(vec![PyVal::Float(0.0), PyVal::Float(0.0)]);
    let args = Args { positional: vec![location], ..Args::default() };
    let point = factories::add(&mut doc.tables.db, &version, msp.block_record, "add_point", &args, &Vec::new())?;

    let db = &mut doc.tables.db;
    let owner_set = !db.alive(point)?.entity.ns.attr("owner").map_err(ns_err)?.is_null();
    let handle = db.handle_of(point)?.expect("handle");

    let mut unlink = |db: &mut dxf_doc::entitydb::EntityDb| -> Res<()> {
        if let Some(layout) = layout_core::get_layout(db, point)? {
            layout_core::unlink_entity(db, layout, point)?;
        }
        Ok(())
    };
    unlink(db)?;
    let owner_after = db.alive(point)?.entity.ns.attr("owner").map_err(ns_err)?;
    let in_entitydb = db.get(&handle).is_some();
    // unlinking an already unlinked entity passes silently
    unlink(db)?;
    Ok(json!({"owner_set": owner_set, "owner_after": owner_after, "in_entitydb": in_entitydb}))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: gfx_api_doc_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let results: Vec<Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let value = match run_case(c) {
                Ok(v) => v,
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
