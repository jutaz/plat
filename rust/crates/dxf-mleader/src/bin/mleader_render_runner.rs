//! Fixture runner for MULTILEADER virtual_entities render parity.
//! Usage: mleader_render_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::tables::{BLOCK_RECORD};
use dxf_doc::pyval::PyVal;
use dxf_mleader::doc as mdoc;
use serde_json::{json, Map, Value};
use std::fs;

fn conv_vec(v: &Value) -> Value {
    match v {
        Value::Array(a) if a.len() == 2 => {
            let x = a[0].as_f64().unwrap_or(0.0);
            let y = a[1].as_f64().unwrap_or(0.0);
            json!([x, y, 0.0])
        }
        _ => v.clone(),
    }
}

fn dump_attribs(attrs: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in attrs {
        if k == "handle" || k == "owner" || k == "source_of_copy" {
            continue;
        }
        out.insert(k.clone(), conv_vec(v));
    }
    out
}

fn dump_entity_value(v: &Value) -> Value {
    let ty = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
    let attrs = v
        .get("attribs")
        .and_then(|x| x.as_object())
        .cloned()
        .unwrap_or_default();
    let mut out = Map::new();
    out.insert("type".into(), json!(ty));
    out.insert("attribs".into(), Value::Object(dump_attribs(&attrs)));
    if ty == "MTEXT" {
        if let Some(text) = v.get("text") {
            out.insert("text".into(), text.clone());
        } else if let Some(text) = attrs.get("text") {
            out.insert("text".into(), text.clone());
        } else {
            out.insert("text".into(), json!(""));
        }
    }
    if ty == "SPLINE" {
        for key in [
            "control_points",
            "knots",
            "weights",
            "fit_points",
            "start_tangent",
            "end_tangent",
        ] {
            if let Some(val) = v.get(key) {
                out.insert(key.to_string(), val.clone());
            }
        }
    }
    if ty == "LWPOLYLINE" {
        if let Some(val) = v.get("points") {
            out.insert("points".into(), val.clone());
        }
    }
    if ty == "INSERT" {
        if let Some(val) = v.get("attrib_entities").and_then(|x| x.as_array()) {
            let dumped: Vec<Value> = val.iter().map(dump_entity_value).collect();
            out.insert("attrib_entities".into(), Value::Array(dumped));
        } else {
            out.insert("attrib_entities".into(), json!([]));
        }
        if let Some(val) = v.get("seqend") {
            out.insert("seqend".into(), val.clone());
        }
    }
    Value::Object(out)
}

fn block_entities(doc: &Drawing, name: &str) -> Option<Value> {
    let key = PyVal::Str(name.to_string());
    let ids = doc.tables.get(BLOCK_RECORD, &key).ok()?;
    let record = *ids.first()?;
    let space = doc.tables.db.records[record].extra.space.clone();
    let mut ents = Vec::new();
    for eid in space {
        if let Ok(v) = dxf_doc::entity_json::dump_entity(&doc.tables.db, eid) {
            ents.push(dump_entity_value(&v));
        }
    }
    // base point from block entity
    let mut base = vec![0.0, 0.0, 0.0];
    if let Some(block_id) = doc.tables.db.records[record].extra.block {
        if let Ok(v) = dxf_doc::entity_json::dump_entity(&doc.tables.db, block_id) {
            if let Some(bp) = v.get("attribs").and_then(|a| a.get("base_point")).and_then(|x| x.as_array()) {
                if bp.len() == 3 {
                    base = bp.iter().map(|n| n.as_f64().unwrap_or(0.0)).collect();
                }
            }
        }
    }
    // block record name
    let bname = doc.tables.db.records[record].entity.ns.get("name", json!(name))
        .ok().and_then(|v| v.as_str().map(|s| s.to_string())).unwrap_or_else(|| name.to_string());
    Some(json!({"name": bname, "base_point": base, "entities": ents}))
}

fn collect_arrow_blocks(doc: &Drawing, entities: &[Value]) -> Value {
    let mut blocks = Map::new();
    for e in entities {
        let ty = e.get("type").and_then(|x| x.as_str()).unwrap_or("");
        if ty != "INSERT" {
            continue;
        }
        let attrs = e.get("attribs").and_then(|x| x.as_object());
        let Some(name) = attrs.and_then(|a| a.get("name")).and_then(|x| x.as_str()) else { continue };
        if blocks.contains_key(name) {
            continue;
        }
        match block_entities(doc, name) {
            Some(v) => { blocks.insert(name.to_string(), v); }
            None => { blocks.insert(name.to_string(), Value::Null); }
        }
    }
    Value::Object(blocks)
}

fn run_case(case: &Value) -> Value {
    let dxf = case.get("dxf").and_then(|x| x.as_str()).unwrap_or("");
    let handle = case.get("handle").and_then(|x| x.as_str()).unwrap_or("");
    let mut doc = match Drawing::load(dxf.as_bytes()) {
        Ok(d) => d,
        Err(e) => return json!({"error": e.to_string()}),
    };
    let id = match doc.tables.db.get(handle) {
        Some(id) => id,
        None => return json!({"error": "DXFStructureError"}),
    };
    let ents = match mdoc::virtual_mleader_entities(&mut doc, id) {
        Ok(v) => v,
        Err(e) => return json!({"error": e.to_string()}),
    };
    let dumped: Vec<Value> = ents.iter().map(dump_entity_value).collect();
    let arrow_blocks = collect_arrow_blocks(&doc, &dumped);
    json!({"entities": dumped, "arrow_blocks": arrow_blocks})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("input")).expect("json");
    let results: Vec<Value> = input["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let value = run_case(c);
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).expect("output");
}
