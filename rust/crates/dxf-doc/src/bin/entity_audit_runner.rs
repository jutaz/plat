//! Fixture runner for entity-level audits (`Mesh.audit`) on a new drawing.
//!
//! Usage: entity_audit_runner <input.json> <output.json>

use dxf_doc::audit::Auditor;
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories;
use dxf_doc::pyval::PyVal;
use dxf_doc::tables::BLOCK_RECORD;
use serde_json::{json, Value};
use std::fs;

fn run_mesh(case: &Value) -> Res<Value> {
    let mut doc = Drawing::new(case["version"].as_str().expect("version"))?;
    let record: Id = doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".to_string()))?[0];
    let id = factories::new_entity(&mut doc.tables.db, record, "MESH", &Vec::new())?;
    let mesh = doc.tables.db.records[id].extra.mesh.get_or_insert_with(Default::default);
    let d = &case["data"];
    let list = |k: &str| d[k].as_array().cloned().unwrap_or_default();
    mesh.vertices = list("vertices").iter().map(|v| [v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0), v[2].as_f64().unwrap_or(0.0)]).collect();
    mesh.faces = list("faces").iter().map(|f| f.as_array().expect("face").iter().map(|i| i.as_i64().expect("index")).collect()).collect();
    mesh.edges = list("edges").iter().flat_map(|e| e.as_array().expect("edge").iter().map(|i| i.as_i64().expect("index")).collect::<Vec<_>>()).collect();
    mesh.creases = list("creases").iter().map(|c| c.as_f64().expect("crease") as f32).collect();
    let mut auditor = Auditor::new(&doc)?;
    auditor.audit_entity(&mut doc.tables, id)?;
    auditor.empty_trashcan(&mut doc.tables);
    let record = &doc.tables.db.records[id];
    let creases: Vec<f64> = record.extra.mesh.as_ref().map(|m| m.creases.iter().map(|c| *c as f64).collect()).unwrap_or_default();
    let entries = |l: &[dxf_doc::audit::ErrorEntry]| json!(l.iter().map(|e| json!([e.code, e.message])).collect::<Vec<_>>());
    Ok(json!({
        "alive": record.entity.alive,
        "creases": creases,
        "fixes": entries(&auditor.fixes),
        "errors": entries(&auditor.errors),
    }))
}

fn run_entity(case: &Value) -> Res<Value> {
    let mut doc = Drawing::new(case["version"].as_str().expect("version"))?;
    let record: Id = doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".to_string()))?[0];
    let dxftype = case["dxftype"].as_str().expect("dxftype");
    let id = factories::new_entity(&mut doc.tables.db, record, dxftype, &Vec::new())?;
    match &case["vertices"] {
        Value::Array(list) => {
            doc.tables.db.records[id].extra.vertices = list
                .iter()
                .map(|v| v.as_array().expect("vertex").iter().map(|c| c.as_f64().expect("coord")).collect())
                .collect();
        }
        Value::String(_) => doc.tables.db.set_ns(id, "tag", json!("T"))?,
        _ => {}
    }
    let mut auditor = Auditor::new(&doc)?;
    auditor.audit_entity(&mut doc.tables, id)?;
    auditor.empty_trashcan(&mut doc.tables);
    let entries = |l: &[dxf_doc::audit::ErrorEntry]| json!(l.iter().map(|e| json!([e.code, e.message])).collect::<Vec<_>>());
    Ok(json!({
        "alive": doc.tables.db.records[id].entity.alive,
        "fixes": entries(&auditor.fixes),
        "errors": entries(&auditor.errors),
    }))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: entity_audit_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let results: Vec<Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let value = match if c["op"] == "entity" { run_entity(c) } else { run_mesh(c) } {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
