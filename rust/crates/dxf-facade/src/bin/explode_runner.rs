//! Fixture runner for explode_block_reference session cases.
//!
//! Usage: explode_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::explode_doc::RenderDimensionFn;
use serde_json::{json, Value};
use std::fs;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: explode_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value =
        serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let results: Vec<Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let mut render_dimension: RenderDimensionFn<'_> =
                Some(&mut |doc: &mut Drawing, dim: Id| -> Res<()> {
                    dxf_dimrender::doc_render::render_dimension(doc, dim)
                });
            let value = dxf_facade::run_explode_session(c, &mut render_dimension);
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(
        &args[2],
        serde_json::to_string(&json!({"results": results})).expect("serialize"),
    )
    .expect("write output");
}
