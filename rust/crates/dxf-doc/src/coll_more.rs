//! Table API stragglers of test_410: standalone `Table.load` and the VPORT
//! multi-configuration lifecycle (`new`, `get_config`, `delete_config`).

use crate::entitydb::{EntityDb, Kind, Res};
use crate::pyval::{PyErr, PyVal};
use crate::tabledefs::index_of;
use crate::tables::{load_record, TablesSection, VPORT};
use dxf_codec::structure::load_dxf_structure;
use dxf_codec::text::compile_text_partial;
use dxf_codec::xtags::XTags;
use dxf_codec::tagger::LoadError;

use serde_json::{json, Value};

fn text_of<'a>(case: &'a Value, key: &str) -> &'a str {
    case.get(key).and_then(Value::as_str).unwrap_or_else(|| panic!("case needs {key}"))
}

/// `Table.load(doc, iter(entities[1:-1]))` for a table of `table_type`
/// (`UNKNOWN` is the base `Table`, which accepts no entry type).
fn table_load(case: &Value) -> Res<Value> {
    let version = text_of(case, "version");
    let table_type = text_of(case, "table_type");
    let (items, _) = compile_text_partial(text_of(case, "text"));
    let stream = items.into_iter().map(Ok::<_, LoadError>);
    let sections = load_dxf_structure(stream, true)?;
    let raw = sections
        .into_iter()
        .rev()
        .find(|(name, _)| name == "TABLES")
        .map(|(_, e)| e)
        .ok_or(PyErr::KeyError)?;
    
    let mut records = Vec::new();
    for items in raw {
        records.push(load_record(version, &XTags::split(items)?)?);
    }
    let last = records.len().saturating_sub(1);
    let mut count = 0;
    let mut head_seen = false;
    for (i, record) in records.into_iter().enumerate() {
        if i == 0 || i == last {
            continue;
        }
        if !head_seen {
            if record.kind != Kind::Head {
                return Err(PyErr::DxfStructureError);
            }
            head_seen = true;
            continue;
        }
        
        if record.entity.dxftype == table_type {
            count += 1;
        }
    }
    if !head_seen {
        return Err(PyErr::StopIteration);
    }
    Ok(json!(count))
}

fn name_of(v: &Value) -> PyVal {
    PyVal::Str(v.as_str().unwrap_or_default().to_string())
}

fn step(section: &mut TablesSection, s: &Value) -> Res<Value> {
    let name = name_of(&s["name"]);
    match text_of(s, "op") {
        "new" => {
            section.new_op(VPORT, &name, Vec::new())?;
            Ok(Value::Null)
        }
        "len" => Ok(json!(section.len(VPORT))),
        "has" => Ok(json!(section.has(VPORT, &name)?)),
        "get_config" => Ok(json!(section.get(VPORT, &name)?.len())),
        "delete_config" => {
            section.remove(VPORT, &name)?;
            Ok(Value::Null)
        }
        _ => Err(PyErr::Unsupported),
    }
}

fn vport_config(case: &Value) -> Res<Value> {
    let mut section = TablesSection::new("AC1027", EntityDb::new("1")?, None)?;
    section.new_op(VPORT, &PyVal::Str("*Active".into()), Vec::new())?;
    let _ = index_of("VPORT");
    let steps: Vec<Value> = case["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .map(|s| match step(&mut section, s) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        })
        .collect();
    Ok(json!(steps))
}

pub fn run(case: &Value) -> Value {
    let id = case.get("id").cloned().unwrap_or(Value::Null);
    let r = match text_of(case, "ty") {
        "table_load" => table_load(case),
        "vport_config" => vport_config(case),
        _ => Err(PyErr::ValueError),
    };
    let value = match r {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e.to_string()}),
    };
    json!({"id": id, "value": value})
}
