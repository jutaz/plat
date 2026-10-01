//! JSON views of entity records shared by the section runners.

use crate::entitydb::{ns_err, EntityDb, Id, Record, Res};
use crate::pyval::PyVal;
use crate::tables::sorted_reactors;
use dxf_codec::text::CompiledItem;
use serde_json::{json, Value};

pub fn typed_json(v: &Value) -> Value {
    match v {
        Value::Null => PyVal::None.to_typed_json(),
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            PyVal::from_json(v).map(|p| p.to_typed_json()).unwrap_or(json!(["unsupported", ""]))
        }
        Value::Object(_) => json!(["unsupported", ""]),
    }
}

pub fn typed_attr(is_point: bool, is_point2d: bool, value: &Value) -> Value {
    if let (true, Value::Array(coords)) = (is_point, value) {
        let take = if is_point2d { 2 } else { 3 };
        let floats: Vec<PyVal> = coords
            .iter()
            .take(take)
            .map(|c| PyVal::Float(c.as_f64().unwrap_or(0.0)))
            .collect();
        return PyVal::List(floats).to_typed_json();
    }
    typed_json(value)
}

pub fn typed_opt_str(v: &Value) -> Value {
    match v {
        Value::String(s) => PyVal::Str(s.clone()).to_typed_json(),
        _ => PyVal::None.to_typed_json(),
    }
}

pub fn frozen(groups: &[(String, Vec<CompiledItem>)]) -> Value {
    Value::Array(
        groups
            .iter()
            .map(|(k, g)| json!([k, g.iter().map(CompiledItem::to_json).collect::<Vec<_>>()]))
            .collect(),
    )
}

/// Sorted `[name, typed value]` pairs of a namespace without handle/owner.
pub fn attribs_view(ns: &dxf_entity::ns::Namespace) -> Vec<Value> {
    let schema = ns.schema_clone();
    let values = ns.values_clone();
    let mut names: Vec<&String> = values.keys().collect();
    names.sort();
    let mut attribs = Vec::new();
    for name in names {
        if name == "handle" || name == "owner" {
            continue;
        }
        let (point, point2d) = schema.get(name).map(|d| (d.is_point, d.is_point2d)).unwrap_or((false, false));
        attribs.push(json!([name, typed_attr(point, point2d, &values[name])]));
    }
    attribs
}

pub fn view(db: &EntityDb, id: Id) -> Res<Value> {
    let record = db.alive(id)?;
    let entity = &record.entity;
    let schema = entity.ns.schema_clone();
    let values = entity.ns.values_clone();
    let mut names: Vec<&String> = values.keys().collect();
    names.sort();
    let mut attribs = Vec::new();
    for name in names {
        if name == "handle" || name == "owner" {
            continue;
        }
        let (point, point2d) = schema.get(name).map(|d| (d.is_point, d.is_point2d)).unwrap_or((false, false));
        attribs.push(json!([name, typed_attr(point, point2d, &values[name])]));
    }
    let mut reactors = sorted_reactors(entity)?;
    reactors.sort();
    let handle = entity.ns.attr("handle").map_err(ns_err)?;
    let owner = entity.ns.attr("owner").map_err(ns_err)?;
    Ok(json!({
        "type": entity.dxftype,
        "handle": typed_opt_str(&handle),
        "owner": typed_opt_str(&owner),
        "attribs": attribs,
        "reactors": reactors,
        "xdict": xdict_handle(db, record).map(PyVal::Str).unwrap_or(PyVal::None).to_typed_json(),
        "appdata": frozen(&entity.appdata),
        "xdata": frozen(&entity.xdata),
        "pattern": if entity.dxftype == "LTYPE" {
            Value::Array(record.pattern.as_deref().unwrap_or(&[]).iter().map(CompiledItem::to_json).collect())
        } else {
            Value::Null
        },
    }))
}


/// The unresolved handle, or the handle of the resolved extension dictionary.
fn xdict_handle(db: &EntityDb, record: &Record) -> Option<String> {
    match record.extra.xdict {
        Some(dict) => db.handle_of(dict).ok().flatten(),
        None => record.xdict.clone(),
    }
}
