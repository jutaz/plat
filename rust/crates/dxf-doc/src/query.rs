//! `ezdxf.query.EntityQuery` / `ezdxf.groupby.groupby` and the
//! `VirtualLayout` entity space on top of the entity database. Entities are
//! addressed by id; a virtual entity is a record that was never bound.
//!
//! The `?` / `!?` relations and `EntityQuery.match` run on the Python `re`
//! subset engine of `dxf_tools::pure_tools::pyre`.

use crate::entitydb::{ns_err, EntityDb, Id, Res};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use dxf_tools::pure_tools::pyre;
use dxf_tools::pure_tools::queryparser::{self, Err as QueryErr};
use serde_json::{Map, Value};

/// An `EntityQuery`: the entities plus the operator selection state.
#[derive(Clone, Debug)]
pub struct Query {
    pub entities: Vec<Id>,
    pub selected: String,
    pub ignore_case: bool,
}

impl Query {
    pub fn plain(entities: Vec<Id>) -> Self {
        Query { entities, selected: String::new(), ignore_case: true }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl Cmp {
    pub fn from_name(name: &str) -> Option<Cmp> {
        Some(match name {
            "eq" => Cmp::Eq,
            "ne" => Cmp::Ne,
            "lt" => Cmp::Lt,
            "gt" => Cmp::Gt,
            "le" => Cmp::Le,
            "ge" => Cmp::Ge,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetOp {
    Union,
    Intersection,
    Difference,
    Symmetric,
}

impl SetOp {
    pub fn from_name(name: &str) -> Option<SetOp> {
        Some(match name {
            "union" => SetOp::Union,
            "intersection" => SetOp::Intersection,
            "difference" => SetOp::Difference,
            "symmetric_difference" => SetOp::Symmetric,
            _ => return None,
        })
    }
}

fn query_err(e: QueryErr) -> PyErr {
    match e {
        QueryErr::Parse => PyErr::Named("ParseException"),
        QueryErr::Value => PyErr::ValueError,
        QueryErr::Type => PyErr::TypeError,
        QueryErr::Unsupported => PyErr::Unsupported,
        QueryErr::Regex => PyErr::Named("error"),
    }
}

/// `DXFNamespace.get_default` of every supported attribute (point values
/// stay arrays, which the matcher reports as unsupported).
fn default_attribs(db: &EntityDb, id: Id) -> Res<Map<String, Value>> {
    let mut out = Map::new();
    // a destroyed entity has no `dxf`: every relation is false
    let Ok(record) = db.alive(id) else { return Ok(out) };
    let ns = &record.entity.ns;
    let schema = ns.schema_clone();
    for name in schema.attrs.keys() {
        if let Ok(value) = ns.get_default(name) {
            out.insert(name.clone(), value);
        }
    }
    Ok(out)
}

/// `EntityQuery(entities, query)`.
pub fn build(db: &EntityDb, entities: &[Id], query: &str) -> Res<Vec<Id>> {
    if query == "*" {
        return Ok(entities.to_vec());
    }
    let parsed = queryparser::parse(query).map_err(query_err)?;
    // Python compiles regex relations when the matcher is built
    queryparser::match_entities(query, &[]).map_err(query_err)?;
    let names = queryparser::name_matcher(&parsed.entity.join(" "));
    let mut out = Vec::new();
    for &id in entities {
        if !names(&db.records[id].entity.dxftype) {
            continue;
        }
        if parsed.attrib.is_none() {
            out.push(id);
            continue;
        }
        let entity = serde_json::json!({
            "type": db.records[id].entity.dxftype,
            "attribs": Value::Object(default_attribs(db, id)?),
        });
        let verdict = queryparser::match_entities(query, std::slice::from_ref(&entity)).map_err(query_err)?;
        if verdict[0] {
            out.push(id);
        }
    }
    Ok(out)
}

/// `EntityQuery.__getitem__(attribute)`.
pub fn supported(db: &EntityDb, query: &Query, attribute: &str) -> Res<Query> {
    let mut entities = Vec::new();
    for &id in &query.entities {
        if db.alive(id)?.entity.ns.is_supported(attribute) {
            entities.push(id);
        }
    }
    let mut out = Query::plain(entities);
    out.selected = attribute.to_string();
    Ok(out)
}

/// `EntityQuery.__setitem__`: unsupported attributes and destroyed entities
/// are ignored, invalid values are not.
pub fn set_attribute(db: &mut EntityDb, query: &Query, key: &str, value: &Value) -> Res<()> {
    for &id in &query.entities {
        let Ok(record) = db.alive_mut(id) else { continue };
        match record.entity.ns.set(key, value.clone()) {
            Ok(()) => {}
            Err(dxf_entity::ns::NsError::Attribute) => {}
            Err(e) => return Err(ns_err(e)),
        }
    }
    Ok(())
}

/// `EntityQuery.__delitem__`.
pub fn discard_attribute(db: &mut EntityDb, query: &Query, key: &str) -> Res<()> {
    for &id in &query.entities {
        db.alive_mut(id)?.entity.ns.discard(key);
    }
    Ok(())
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        _ => None,
    }
}

fn apply(op: Cmp, ordering: Option<std::cmp::Ordering>) -> bool {
    use std::cmp::Ordering::*;
    match op {
        Cmp::Eq => ordering == Some(Equal),
        Cmp::Ne => ordering != Some(Equal),
        Cmp::Lt => ordering == Some(Less),
        Cmp::Le => matches!(ordering, Some(Less | Equal)),
        Cmp::Gt => ordering == Some(Greater),
        Cmp::Ge => matches!(ordering, Some(Greater | Equal)),
    }
}

/// `op(entity_value, value)` with Python semantics for the JSON value types.
fn compare(entity: &Value, op: Cmp, value: &Value) -> Res<bool> {
    if let (Some(a), Some(b)) = (number(entity), number(value)) {
        return Ok(apply(op, a.partial_cmp(&b)));
    }
    if let (Value::String(a), Value::String(b)) = (entity, value) {
        return Ok(apply(op, Some(a.cmp(b))));
    }
    if matches!((entity, value), (Value::Null, Value::Null)) && matches!(op, Cmp::Eq | Cmp::Ne) {
        return Ok(op == Cmp::Eq);
    }
    if matches!(entity, Value::Array(_)) && !matches!(value, Value::Array(_) | Value::Object(_)) {
        return Err(PyErr::TypeError);
    }
    if matches!(entity, Value::Array(_)) || matches!(value, Value::Array(_) | Value::Object(_)) {
        return Err(PyErr::Unsupported);
    }
    match op {
        Cmp::Eq => Ok(false),
        Cmp::Ne => Ok(true),
        _ => Err(PyErr::TypeError),
    }
}

/// `EntityQuery.match(pattern)`: `re.match(pattern + "$")` on the selected
/// string attribute, `TypeError` for non-string values.
pub fn match_pattern(db: &EntityDb, query: &Query, pattern: &str) -> Res<Query> {
    let mut source = pattern.to_string();
    if !source.ends_with('$') {
        source.push('$');
    }
    let re = pyre::Regex::new(&source, query.ignore_case).map_err(|_| PyErr::Named("error"))?;
    let attribute = query.selected.clone();
    let mut out = Query::plain(Vec::new());
    out.selected = attribute.clone();
    if attribute.is_empty() {
        return Ok(out);
    }
    for &id in &query.entities {
        let Ok(value) = db.alive(id)?.entity.ns.get_default(&attribute) else { continue };
        let Value::String(text) = value else { return Err(PyErr::TypeError) };
        if re.is_match(&text) {
            out.entities.push(id);
        }
    }
    Ok(out)
}

/// `EntityQuery._select_by_operator`.
pub fn select_by_operator(db: &EntityDb, query: &Query, value: &Value, op: Cmp, vectors: bool) -> Res<Query> {
    let attribute = query.selected.clone();
    if attribute.is_empty() {
        return Err(PyErr::TypeError);
    }
    let value = match value {
        Value::String(s) if query.ignore_case => Value::String(s.to_lowercase()),
        other => other.clone(),
    };
    let mut out = Query::plain(Vec::new());
    out.selected = attribute.clone();
    for &id in &query.entities {
        let Ok(entity_value) = db.alive(id)?.entity.ns.get_default(&attribute) else { continue };
        if !vectors && matches!(entity_value, Value::Array(_)) {
            return Err(PyErr::TypeError);
        }
        let entity_value = match entity_value {
            Value::String(s) if query.ignore_case => Value::String(s.to_lowercase()),
            other => other,
        };
        if compare(&entity_value, op, &value)? {
            out.entities.push(id);
        }
    }
    Ok(out)
}

/// `EntityQuery.union/intersection/difference/symmetric_difference`: the
/// Python `set` order is arbitrary, first-seen order is used here.
pub fn set_operation(a: &Query, b: &Query, op: SetOp) -> Query {
    let contains = |list: &[Id], id: Id| list.contains(&id);
    let mut out: Vec<Id> = Vec::new();
    let mut push = |id: Id| {
        if !out.contains(&id) {
            out.push(id);
        }
    };
    match op {
        SetOp::Union => a.entities.iter().chain(&b.entities).for_each(|&id| push(id)),
        SetOp::Intersection => a.entities.iter().filter(|&&id| contains(&b.entities, id)).for_each(|&id| push(id)),
        SetOp::Difference => a.entities.iter().filter(|&&id| !contains(&b.entities, id)).for_each(|&id| push(id)),
        SetOp::Symmetric => {
            a.entities.iter().filter(|&&id| !contains(&b.entities, id)).for_each(|&id| push(id));
            b.entities.iter().filter(|&&id| !contains(&a.entities, id)).for_each(|&id| push(id));
        }
    }
    Query::plain(out)
}

/// `EntityQuery.purge`.
pub fn purge(db: &EntityDb, query: &mut Query) {
    query.entities.retain(|&id| db.records[id].entity.alive);
}

/// How `groupby` derives the key of an entity.
pub enum GroupKey<'a> {
    Attrib(&'a str),
    /// `lambda e: (e.dxf.a, e.dxf.b, ...)`
    Tuple(&'a [String]),
}

/// `ezdxf.groupby.groupby`; the keys keep the order of first appearance.
pub fn groupby(db: &EntityDb, entities: &[Id], attrib: &str, key: Option<GroupKey>) -> Res<Vec<(PyVal, Vec<Id>)>> {
    let key = match (attrib.is_empty(), key) {
        (false, Some(_)) => return Err(PyErr::DxfValueError),
        (false, None) => GroupKey::Attrib(attrib),
        (true, Some(key)) => key,
        (true, None) => return Err(PyErr::DxfValueError),
    };
    let mut groups: Vec<(PyVal, Vec<Id>)> = Vec::new();
    for &id in entities {
        if !db.records[id].entity.alive {
            continue;
        }
        let ns = &db.records[id].entity.ns;
        let group_key = match &key {
            GroupKey::Attrib(name) => match ns.get_default(name) {
                Ok(Value::Null) | Err(_) => continue,
                Ok(value) => PyVal::from_json(&value)?,
            },
            GroupKey::Tuple(names) => {
                let mut items = Vec::new();
                let mut skipped = false;
                for name in names.iter() {
                    match ns.attr(name) {
                        Ok(value) => items.push(PyVal::from_json(&value)?),
                        Err(_) => {
                            skipped = true;
                            break;
                        }
                    }
                }
                if skipped {
                    continue;
                }
                PyVal::Tuple(items)
            }
        };
        let tag = group_key.to_typed_json().to_string();
        match groups.iter_mut().find(|(k, _)| k.to_typed_json().to_string() == tag) {
            Some(slot) => slot.1.push(id),
            None => groups.push((group_key, vec![id])),
        }
    }
    Ok(groups)
}

/// `VirtualLayout.copy_all_to_layout` / `move_all_to_layout`.
pub fn virtual_to_layout(db: &mut EntityDb, space: &mut Vec<Id>, target: Id, copy: bool) -> Res<()> {
    let alive: Vec<Id> = space.iter().copied().filter(|&id| db.records[id].entity.alive).collect();
    for id in alive {
        if copy {
            layout_core::copy_to_layout(db, id, target)?;
        } else {
            layout_core::add_entity(db, target, id)?;
        }
    }
    if !copy {
        space.clear();
    }
    Ok(())
}

/// `VirtualLayout.new_entity`: `factory.new`, never bound to the database.
pub fn new_virtual(db: &mut EntityDb, dxftype: &str, attribs: &[(String, PyVal)]) -> Res<Id> {
    crate::factories::new_virtual(db, dxftype, &attribs.to_vec())
}
