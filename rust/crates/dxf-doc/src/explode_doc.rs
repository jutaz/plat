//! Document level remainder of upstream test_414_block_reference_content:
//! `Insert.virtual_entities()` (owner/handle, `source_block_reference`, nested
//! block references), `copy()` clearing the source block reference,
//! `Insert.is_xref()` and `Insert.explode()` of an XREF reference.
//!
//! `run_session` replays an op-script on `Drawing::new`; every step yields
//! `{ok: value}` or `{error: ExcTypeName}`.
//!
//! The Rust entity record has no storage for `_source_block_reference`; the
//! session keeps it as a side table with the oracle's rules (set once by the
//! immediate INSERT, a copy does not inherit it, destroyed inserts read back
//! as `None`). Not ported: `e.doc is blockref.doc` (the Rust database has no
//! per-entity document pointer; all entities live in the session document).

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::factories::{self, Args, Attribs};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use crate::tables::{py_err, BLOCK_RECORD};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const MODEL_SPACE: &str = "*Model_Space";
const XREF_FLAGS: i64 = 12;
const ROUND: f64 = 1e9;

struct Session {
    doc: Drawing,
    names: Vec<(String, Id)>,
    block_ref: HashMap<Id, Id>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step.get(key).and_then(Value::as_str).unwrap_or_else(|| panic!("step needs {key}"))
}

fn rounded(v: &Value) -> Value {
    match v {
        Value::Array(items) => Value::Array(items.iter().map(rounded).collect()),
        Value::Number(n) => json!((n.as_f64().unwrap_or(0.0) * ROUND).round() / ROUND + 0.0),
        other => other.clone(),
    }
}

impl Session {
    fn id(&self, name: &str) -> Res<Id> {
        self.names.iter().find(|(n, _)| n == name).map(|(_, i)| *i).ok_or(PyErr::KeyError)
    }

    fn bind(&mut self, name: &str, id: Id) {
        self.names.push((name.to_string(), id));
    }

    fn name_of(&self, id: Id) -> Value {
        json!(self.names.iter().find(|(_, i)| *i == id).map_or_else(|| "?".to_string(), |(n, _)| n.clone()))
    }

    fn record(&self, name: &str) -> Res<Id> {
        Ok(self.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
    }

    fn add(&mut self, record: Id, step: &Value) -> Res<Id> {
        let mut args = Args::default();
        for key in ["a", "b"] {
            if let Some(v) = step.get(key) {
                args.positional.push(PyVal::from_json(v)?);
            }
        }
        let attribs: Attribs = match step.get("attribs") {
            Some(Value::Object(map)) => map.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect::<Res<_>>()?,
            _ => Vec::new(),
        };
        let version = self.doc.version.clone();
        factories::add(&mut self.doc.tables.db, &version, record, s(step, "kind"), &args, &attribs)
    }

    fn virtual_entities(&mut self, insert: Id) -> Res<Vec<Id>> {
        let ids = virtual_entities(&mut self.doc, insert)?;
        for &id in &ids {
            self.block_ref.entry(id).or_insert(insert);
        }
        Ok(ids)
    }

    fn virtual_entities_full(&mut self, insert: Id) -> Res<(Vec<Id>, Vec<Value>)> {
        let (ids, skipped) = virtual_entities_full(&mut self.doc, insert)?;
        for &id in &ids {
            self.block_ref.entry(id).or_insert(insert);
        }
        Ok((ids, skipped))
    }

    fn info(&self, id: Id) -> Res<Value> {
        let record = self.doc.tables.db.alive(id)?;
        let ns = &record.entity.ns;
        let source = self.block_ref.get(&id).copied().filter(|&r| self.doc.tables.db.records[r].entity.alive);
        let pos = ["start", "location", "insert"].iter().find_map(|k| ns.get(k, Value::Null).ok().filter(|v| !v.is_null()));
        Ok(json!({
            "type": record.entity.dxftype,
            "handle_none": ns.attr("handle").map_err(ns_err)?.is_null(),
            "owner_none": ns.attr("owner").map_err(ns_err)?.is_null(),
            "has_source": self.block_ref.contains_key(&id),
            "source": source.map_or(Value::Null, |r| self.name_of(r)),
            "pos": pos.map_or(Value::Null, |v| rounded(&v)),
        }))
    }

    fn is_xref(&self, insert: Id) -> Res<bool> {
        let name = match self.doc.tables.db.alive(insert)?.entity.ns.attr("name").map_err(ns_err)? {
            Value::String(name) => name,
            _ => return Ok(false),
        };
        let Ok(ids) = self.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name)) else { return Ok(false) };
        let Some(block) = self.doc.tables.db.records[ids[0]].extra.block else { return Ok(false) };
        let flags = self.doc.tables.db.alive(block)?.entity.ns.get("flags", json!(0)).map_err(ns_err)?;
        Ok(flags.as_i64().unwrap_or(0) & XREF_FLAGS != 0)
    }

    /// `Insert.explode()` into the layout of the insert (no MINSERT, no attribs).
    fn explode(&mut self, insert: Id) -> Res<Value> {
        let layout = layout_core::get_layout(&self.doc.tables.db, insert)?.ok_or(PyErr::DxfStructureError)?;
        let entities = self.virtual_entities(insert)?;
        let mut types = Vec::new();
        for id in &entities {
            self.block_ref.remove(id);
            layout_core::add_entity(&mut self.doc.tables.db, layout, *id)?;
            types.push(self.doc.tables.db.records[*id].entity.dxftype.clone());
        }
        layout_core::delete_entity(&mut self.doc.tables.db, layout, insert)?;
        self.block_ref.remove(&insert);
        Ok(json!({"types": types, "insert_alive": self.doc.tables.db.records[insert].entity.alive}))
    }

    fn step(&mut self, step: &Value) -> Res<Value> {
        match s(step, "op") {
            "block" => {
                let name = s(step, "name");
                let base = PyVal::List(vec![PyVal::Float(0.0); 3]);
                let Drawing { tables, blocks, .. } = &mut self.doc;
                let record = blocks.new_block(tables, &PyVal::Str(name.to_string()), &base, Vec::new())?;
                for item in step["entities"].as_array().into_iter().flatten() {
                    self.add(record, item)?;
                }
            }
            "block_raw" => {
                let name = s(step, "name");
                let base = PyVal::List(vec![PyVal::Float(0.0); 3]);
                let Drawing { tables, blocks, .. } = &mut self.doc;
                let record = blocks.new_block(tables, &PyVal::Str(name.to_string()), &base, Vec::new())?;
                for item in step["entities"].as_array().into_iter().flatten() {
                    let ty = item["type"].as_str().unwrap_or("");
                    let attribs: Attribs = item["attribs"].as_object().into_iter().flatten().filter(|(k,_)| *k!="handle" && *k!="owner").map(|(k,v)| Ok((k.clone(), PyVal::from_json(v)?))).collect::<Res<_>>()?;
                    let id = factories::new_virtual(&mut tables.db, ty, &attribs)?;
                    if ty == "MTEXT" { if let Some(t)=item.get("text").and_then(|v|v.as_str()) { tables.db.records[id].extra.text = Some(t.to_string()); } }
                    if ty == "LWPOLYLINE" { if let Some(pts)=item.get("points").and_then(|v|v.as_array()) {
                        let mut out = Vec::new();
                        for p in pts { if let Some(a)=p.as_array() { if a.len()==5 { out.push([a[0].as_f64().unwrap_or(0.0),a[1].as_f64().unwrap_or(0.0),a[2].as_f64().unwrap_or(0.0),a[3].as_f64().unwrap_or(0.0),a[4].as_f64().unwrap_or(0.0)]); } } }
                        tables.db.records[id].extra.lw = out;
                    }}
                    layout_core::add_entity(&mut tables.db, record, id)?;
                }
            }
            "add_raw" => {
                let ty = s(step, "kind");
                let attribs: Attribs = step["attribs"].as_object().into_iter().flatten().filter(|(k,_)| *k!="handle" && *k!="owner").map(|(k,v)| Ok((k.clone(), PyVal::from_json(v)?))).collect::<Res<_>>()?;
                let id = factories::new_virtual(&mut self.doc.tables.db, ty, &attribs)?;
                if ty == "MTEXT" { if let Some(t)=step.get("text").and_then(|v|v.as_str()) { self.doc.tables.db.records[id].extra.text = Some(t.to_string()); } }
                let layout = self.record(MODEL_SPACE)?;
                layout_core::add_entity(&mut self.doc.tables.db, layout, id)?;
                self.bind(s(step, "as"), id);
            }
            "add" => {
                let layout = self.record(MODEL_SPACE)?;
                let id = self.add(layout, step)?;
                self.bind(s(step, "as"), id);
            }
            "xref_def" => {
                crate::xref_ops::define(&mut self.doc, s(step, "name"), s(step, "file"), false)?;
            }
            "virtual" => {
                let insert = self.id(s(step, "ref"))?;
                let ids = self.virtual_entities(insert)?;
                for (i, id) in ids.iter().enumerate() {
                    self.bind(&format!("{}{i}", s(step, "as")), *id);
                }
                return Ok(json!(ids.iter().map(|&id| self.info(id)).collect::<Res<Vec<_>>>()?));
            }
            "virtual_full" => {
                let insert = self.id(s(step, "ref"))?;
                let (ids, skipped) = self.virtual_entities_full(insert)?;
                if let Some(as_name) = step.get("as").and_then(Value::as_str) {
                    for (i, id) in ids.iter().enumerate() {
                        self.bind(&format!("{as_name}{i}"), *id);
                    }
                }
                let entities = ids.iter().map(|&id| dump(&self.doc, id)).collect::<Res<Vec<_>>>()?;
                return Ok(json!({"entities": entities, "skipped": skipped}));
            }
            "info" => return self.info(self.id(s(step, "ref"))?),
            "copy" => {
                let source = self.id(s(step, "ref"))?;
                let id = layout_core::copy_entity(&mut self.doc.tables.db, source)?;
                self.bind(s(step, "as"), id);
            }
            "is_xref" => return Ok(json!(self.is_xref(self.id(s(step, "ref"))?)?)),
            "explode" => return self.explode(self.id(s(step, "ref"))?),
            "explode_full" => {
                let insert = self.id(s(step, "ref"))?;
                let layout = layout_core::get_layout(&self.doc.tables.db, insert)?.ok_or(PyErr::DxfStructureError)?;
                let (entities, skipped) = self.virtual_entities_full(insert)?;
                let mut dumps = Vec::new();
                for id in &entities {
                    self.block_ref.remove(id);
                    layout_core::add_entity(&mut self.doc.tables.db, layout, *id)?;
                    dumps.push(dump(&self.doc, *id)?);
                }
                layout_core::delete_entity(&mut self.doc.tables.db, layout, insert)?;
                self.block_ref.remove(&insert);
                return Ok(json!({"entities": dumps, "skipped": skipped}));
            }
            "msp_len" => return Ok(json!(layout_core::entities(&self.doc.tables.db, self.record(MODEL_SPACE)?).len())),
            _ => return Err(PyErr::Unsupported),
        }
        Ok(Value::Null)
    }
}

fn dimension_virtual_parts(doc: &Drawing, dim: Id) -> Res<Vec<Value>> {
    let db = &doc.tables.db;
    let geom_name = match db.alive(dim)?.entity.ns.attr("geometry").map_err(ns_err)? {
        Value::String(s) if !s.is_empty() => s,
        _ => return Ok(Vec::new()),
    };
    let record_ids = doc.tables.get(BLOCK_RECORD, &PyVal::Str(geom_name.clone()))?;
    let record = record_ids[0];
    let content: Vec<Id> = layout_core::entities(db, record);
    if content.is_empty() {
        return Ok(Vec::new());
    }
    let mut tmp = crate::entitydb::EntityDb::new("1")?;
    let copies = crate::xref_more::dimension_virtual_content(&doc.tables.db, &mut tmp, dim, &content)?;
    let mut out = Vec::new();
    for id in copies {
        out.push(dump_db(&tmp, id)?);
    }
    Ok(out)
}

fn dump_db(db: &crate::entitydb::EntityDb, id: Id) -> Res<Value> {
    let record = db.alive(id)?;
    let attribs: Map<String, Value> = record.entity.ns.ordered_items().into_iter().filter(|(k,_)| k != "handle" && k != "owner").collect();
    let mut dump = json!({"type": record.entity.dxftype, "attribs": attribs});
    match record.entity.dxftype.as_str() {
        "LWPOLYLINE" => dump["points"] = json!(record.extra.lw),
        "MTEXT" => dump["text"] = json!(record.extra.text.clone().unwrap_or_default()),
        _ => {}
    }
    Ok(dump)
}

fn dump(doc: &Drawing, id: Id) -> Res<Value> {
    let record = doc.tables.db.alive(id)?;
    let attribs: Map<String, Value> = record.entity.ns.ordered_items().into_iter().filter(|(k,_)| k != "handle" && k != "owner").collect();
    let mut dump = json!({"type": record.entity.dxftype, "attribs": attribs});
    match record.entity.dxftype.as_str() {
        "LWPOLYLINE" => dump["points"] = json!(record.extra.lw),
        "MTEXT" => dump["text"] = json!(record.extra.text.clone().unwrap_or_default()),
        _ => {}
    }
    Ok(dump)
}

/// `virtual_block_reference_entities` + `Insert.virtual_entities`.
pub(crate) fn virtual_entities(doc: &mut Drawing, insert: Id) -> Res<Vec<Id>> {
    Ok(virtual_entities_full(doc, insert)?.0)
}

pub(crate) fn virtual_entities_full(doc: &mut Drawing, insert: Id) -> Res<(Vec<Id>, Vec<Value>)> {
    let db = &doc.tables.db;
    if db.records[insert].entity.dxftype != "INSERT" {
        return Err(PyErr::AttributeError);
    }
    let mut blocks = Map::new();
    for block_name in doc.blocks.block_names(&doc.tables) {
        let Ok(ids) = doc.tables.get(BLOCK_RECORD, &PyVal::Str(block_name.clone())) else { continue };
        let record = ids[0];
        let Some(block) = db.records[record].extra.block else { continue };
        let base_point = db.alive(block)?.entity.ns.attr("base_point").map_err(ns_err)?;
        let mut entities = Vec::new();
        for id in layout_core::entities(db, record) {
            let mut item = dump(doc, id)?;
            let ty = db.records[id].entity.dxftype.as_str();
            if ty == "DIMENSION" || ty == "ARC_DIMENSION" {
                let parts = dimension_virtual_parts(doc, id)?;
                if !parts.is_empty() {
                    item["virtual_entities"] = Value::Array(parts);
                }
            }
            item["src"] = json!(id);
            entities.push(item);
        }
        let real = match db.alive(record)?.entity.ns.attr("name").map_err(ns_err)? {
            Value::String(real) => real,
            _ => block_name,
        };
        blocks.insert(real, json!({"attribs": {"base_point": base_point}, "entities": entities}));
    }
    let case = json!({"id": 0, "ty": "virtual_block_ref", "insert": dump(doc, insert)?, "blocks": blocks});
    let result = dxf_entity::explode::run(&case);
    if let Some(error) = result["value"]["error"].as_str() {
        return Err(py_err(error));
    }
    let skipped = result["value"]["ok"]["skipped"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for entity in result["value"]["ok"]["entities"].as_array().cloned().unwrap_or_default() {
        let attribs: Attribs = entity["attribs"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| *k != "handle" && *k != "owner")
            .map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?)))
            .collect::<Res<_>>()?;
        let id = factories::new_virtual(&mut doc.tables.db, entity["type"].as_str().unwrap_or(""), &attribs)?;
        if let Some(src) = entity.get("src").and_then(Value::as_u64) {
            let src = src as Id;
            if doc.tables.db.records[src].extra.xdict.is_some_and(|d| doc.tables.db.records[d].entity.alive) {
                let copy = layout_core::copy_entity(&mut doc.tables.db, src)?;
                doc.tables.db.records[id].extra.xdict = doc.tables.db.records[copy].extra.xdict;
            }
        }
        out.push(id);
    }
    Ok((out, skipped))
}

pub fn run_session(case: &Value) -> Value {
    let doc = match Drawing::new(case.get("version").and_then(Value::as_str).unwrap_or("AC1027")) {
        Ok(doc) => doc,
        Err(e) => return json!({"error": e.to_string()}),
    };
    let mut st = Session { doc, names: Vec::new(), block_ref: HashMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match st.step(step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    json!({"ok": out})
}
