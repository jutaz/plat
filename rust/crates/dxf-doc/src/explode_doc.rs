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

pub type RenderDimensionFn<'a> = Option<&'a mut dyn FnMut(&mut Drawing, Id) -> Res<()>>;
pub type MLeaderVirtualEntitiesFn<'a> = Option<&'a mut dyn FnMut(&mut Drawing, Id) -> Res<Vec<Value>>>;

pub struct ExplodeBlockRefResult {
    pub entity_ids: Vec<Id>,
    pub skipped: Vec<Value>,
    pub insert_alive: bool,
}

/// Explode a block reference (INSERT) into DXF primitives, following
/// `explode_block_reference` in `explode.py` step by step.
pub fn explode_block_reference(
    doc: &mut Drawing,
    insert: Id,
    render_dimension: &mut RenderDimensionFn<'_>,
    mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>,
) -> Res<ExplodeBlockRefResult> {
    let layout = layout_core::get_layout(&doc.tables.db, insert)?.ok_or(PyErr::DxfStructureError)?;
    let (items, skipped) = virtual_entities_full_inner(doc, insert, mleader_ve)?;
    let mut entity_ids = Vec::new();
    for (id, parts) in &items {
        let ty = doc.tables.db.records[*id].entity.dxftype.clone();
        if ty == "DIMENSION" || ty == "ARC_DIMENSION" {
            let has_geom = matches!(
                doc.tables.db.alive(*id)?.entity.ns.attr("geometry").map_err(ns_err)?,
                Value::String(ref s) if !s.is_empty()
            );
            if !has_geom {
                let has_parts = parts.as_ref().is_some_and(|p| !p.is_empty());
                if has_parts {
                    if let Some(parts) = parts {
                        ensure_dimension_geometry(doc, *id, parts)?;
                    }
                    layout_core::add_entity(&mut doc.tables.db, layout, *id)?;
                } else {
                    // No virtual_block_content: add to layout, then render.
                    layout_core::add_entity(&mut doc.tables.db, layout, *id)?;
                    let Some(render) = render_dimension.as_mut() else {
                        return Err(py_err("MissingDimensionRenderHook"));
                    };
                    render(doc, *id)?;
                }
            } else {
                layout_core::add_entity(&mut doc.tables.db, layout, *id)?;
            }
        } else {
            layout_core::add_entity(&mut doc.tables.db, layout, *id)?;
        }
        entity_ids.push(*id);
    }
    layout_core::delete_entity(&mut doc.tables.db, layout, insert)?;
    Ok(ExplodeBlockRefResult {
        entity_ids,
        skipped,
        insert_alive: doc.tables.db.records[insert].entity.alive,
    })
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

    fn virtual_entities(&mut self, insert: Id, mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>) -> Res<Vec<Id>> {
        let ids = virtual_entities(&mut self.doc, insert, mleader_ve)?;
        for &id in &ids {
            self.block_ref.entry(id).or_insert(insert);
        }
        Ok(ids)
    }

    fn virtual_entities_full(&mut self, insert: Id, mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>) -> Res<(Vec<Id>, Vec<Value>)> {
        let (ids, skipped) = virtual_entities_full(&mut self.doc, insert, mleader_ve)?;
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
    fn explode(&mut self, insert: Id, render_dimension: &mut RenderDimensionFn<'_>, mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>) -> Res<Value> {
        let r = explode_block_reference(&mut self.doc, insert, render_dimension, mleader_ve)?;
        let mut types = Vec::new();
        for id in &r.entity_ids {
            self.block_ref.remove(id);
            types.push(self.doc.tables.db.records[*id].entity.dxftype.clone());
        }
        self.block_ref.remove(&insert);
        Ok(json!({"types": types, "insert_alive": r.insert_alive}))
    }

    fn step(&mut self, step: &Value, render_dimension: &mut RenderDimensionFn<'_>, mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>) -> Res<Value> {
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
                let items = step["entities"].as_array().ok_or(PyErr::TypeError)?;
                for item in items {
                    let id = materialize_new_entity_from_json(&mut tables.db, item)?;
                    layout_core::add_entity(&mut tables.db, record, id)?;
                }
            }
            "add_raw" => {
                let ty = s(step, "kind");
                let mut obj = step.clone();
                if let Some(map) = obj.as_object_mut() {
                    map.insert("type".to_string(), Value::String(ty.to_string()));
                }
                let id = materialize_new_entity_from_json(&mut self.doc.tables.db, &obj)?;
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
                let ids = self.virtual_entities(insert, mleader_ve)?;
                for (i, id) in ids.iter().enumerate() {
                    self.bind(&format!("{}{i}", s(step, "as")), *id);
                }
                return Ok(json!(ids.iter().map(|&id| self.info(id)).collect::<Res<Vec<_>>>()?));
            }
            "virtual_full" => {
                let insert = self.id(s(step, "ref"))?;
                let (ids, skipped) = self.virtual_entities_full(insert, mleader_ve)?;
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
            "explode" => return self.explode(self.id(s(step, "ref"))?, render_dimension, mleader_ve),
            "explode_full" => {
                let insert = self.id(s(step, "ref"))?;
                let r = explode_block_reference(&mut self.doc, insert, render_dimension, mleader_ve)?;
                let mut dumps = Vec::new();
                for id in &r.entity_ids {
                    self.block_ref.remove(id);
                    dumps.push(dump(&self.doc, *id)?);
                }
                self.block_ref.remove(&insert);
                return Ok(json!({"entities": dumps, "skipped": r.skipped}));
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
    crate::entity_json::dump_entity(db, id)
}

fn dump(doc: &Drawing, id: Id) -> Res<Value> {
    let mut out = crate::entity_json::dump_entity(&doc.tables.db, id)?;
    let record = doc.tables.db.alive(id)?;
    if record.entity.dxftype == "DIMENSION" || record.entity.dxftype == "ARC_DIMENSION" {
        if let Some(geom) = out.get("attribs").and_then(|a| a.get("geometry")).and_then(|v| v.as_str()) {
            if !geom.is_empty() {
                let ids = doc.tables.get(BLOCK_RECORD, &PyVal::Str(geom.to_string()))?;
                let content = layout_core::entities(&doc.tables.db, ids[0]);
                let mut ents = Vec::new();
                for eid in content {
                    let d = dump(doc, eid)?;
                    ents.push(d);
                }
                out["geometry_block"] = Value::Array(ents);
            }
        }
    }
    Ok(out)
}

fn wcs_to_ocs_matrix(ocs: &dxf_math::Ocs) -> Option<dxf_math::Matrix44> {
    if !ocs.transform {
        return None;
    }
    let m = ocs.matrix;
    m.transpose();
    Some(m)
}

fn ensure_dimension_geometry(doc: &mut Drawing, dim: Id, virtual_parts: &[Value]) -> Res<()> {
    let ty = doc.tables.db.alive(dim)?.entity.dxftype.clone();
    if ty != "DIMENSION" && ty != "ARC_DIMENSION" {
        return Ok(());
    }
    let geom = doc.tables.db.alive(dim)?.entity.ns.attr("geometry").map_err(ns_err)?;
    if matches!(geom, Value::String(ref s) if !s.is_empty()) {
        return Ok(());
    }
    if virtual_parts.is_empty() {
        return Ok(());
    }
    let extrusion = doc.tables.db.alive(dim)?.entity.ns.attr("extrusion").map_err(ns_err)?;
    let arr = extrusion.as_array().ok_or(PyErr::TypeError)?;
    let ex = arr.first().and_then(|v| v.as_f64()).ok_or(PyErr::TypeError)?;
    let ey = arr.get(1).and_then(|v| v.as_f64()).ok_or(PyErr::TypeError)?;
    let ez = arr.get(2).and_then(|v| v.as_f64()).ok_or(PyErr::TypeError)?;
    let ocs = dxf_math::Ocs::new(dxf_math::Vec3::from_xyz(ex, ey, ez));
    let to_ocs = wcs_to_ocs_matrix(&ocs);
    let base = PyVal::List(vec![PyVal::Float(0.0); 3]);
    let Drawing { tables, blocks, .. } = doc;
    let record = blocks.new_anonymous_block(tables, "D", &base)?;
    let block_name = match tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)? {
        Value::String(s) => s,
        _ => return Err(PyErr::DxfStructureError),
    };
    for part in virtual_parts {
        let mut p = part.clone();
        if let Some(m) = &to_ocs {
            match dxf_entity::explode::transform_entity(&mut p, m) {
                Ok(()) => {}
                Err(e) if e == "NotImplementedError" || e == "NonUniformScalingError" => {}
                Err(e) => return Err(crate::tables::py_err(&e)),
            }
        }
        let pid = materialize_new_entity_from_json(&mut tables.db, &p)?;
        layout_core::add_entity(&mut tables.db, record, pid)?;
    }
    doc.tables.db.set_ns(dim, "geometry", Value::String(block_name))?;
    Ok(())
}

fn materialize_new_entity_from_json(db: &mut crate::entitydb::EntityDb, entity: &Value) -> Res<Id> {
    let ty = entity["type"].as_str().unwrap_or("");
    let attribs: Attribs = entity["attribs"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| *k != "handle" && *k != "owner")
        .map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?)))
        .collect::<Res<_>>()?;
    let id = factories::new_virtual(db, ty, &attribs)?;
    crate::entity_json::apply_entity_json(db, id, entity)?;
    // handle INSERT attrib_entities
    if ty == "INSERT" {
        if let Some(attribs_arr) = entity.get("attrib_entities").and_then(|v| v.as_array()) {
            let mut subs = Vec::new();
            for at in attribs_arr {
                let aid = materialize_new_entity_from_json(db, at)?;
                subs.push(aid);
            }
            if !subs.is_empty() {
                db.records[id].extra.subs = subs;
            }
        }
        if let Some(seq) = entity.get("seqend").and_then(|v| v.get("attribs")).and_then(|v| v.as_object()) {
            let sattribs: Attribs = seq.iter().filter(|(k,_)| k.as_str()!="handle" && k.as_str()!="owner")
                .map(|(k,val)| Ok((k.clone(), PyVal::from_json(val)?))).collect::<Res<_>>()?;
            let sid = factories::new_virtual(db, "SEQEND", &sattribs)?;
            db.records[id].extra.seqend = Some(sid);
        }
    }
    // handle POLYLINE vertices
    if ty == "POLYLINE" {
        if let Some(verts) = entity.get("vertices").and_then(|v| v.as_array()) {
            let mut subs = Vec::new();
            for v in verts {
                let vattribs: Attribs = v.get("attribs").and_then(|x| x.as_object()).into_iter().flatten()
                    .filter(|(k,_)| *k!="handle" && *k!="owner")
                    .map(|(k,val)| Ok((k.clone(), PyVal::from_json(val)?))).collect::<Res<_>>()?;
                let vid = factories::new_virtual(db, "VERTEX", &vattribs)?;
                subs.push(vid);
            }
            if !subs.is_empty() {
                db.records[id].extra.subs = subs;
            }
        }
        if let Some(seq) = entity.get("seqend").and_then(|v| v.get("attribs")).and_then(|v| v.as_object()) {
            let sattribs: Attribs = seq.iter().filter(|(k,_)| k.as_str()!="handle" && k.as_str()!="owner")
                .map(|(k,val)| Ok((k.clone(), PyVal::from_json(val)?))).collect::<Res<_>>()?;
            let sid = factories::new_virtual(db, "SEQEND", &sattribs)?;
            db.records[id].extra.seqend = Some(sid);
        }
    }
    Ok(id)
}

fn materialize_entity(doc: &mut Drawing, entity: &Value) -> Res<(Id, Option<Vec<Value>>)> {
    let ty = entity["type"].as_str().unwrap_or("");
    let id = if let Some(src) = entity.get("src").and_then(Value::as_u64) {
        let src = src as Id;
        let copy = layout_core::copy_entity(&mut doc.tables.db, src)?;
        // clear geometry when JSON removed it (dimension uniform-scale path)
        if (ty == "DIMENSION" || ty == "ARC_DIMENSION")
            && entity.get("attribs").and_then(|a| a.get("geometry")).is_none()
        {
            doc.tables.db.alive_mut(copy)?.entity.ns.discard("geometry");
        }
        crate::entity_json::write_back_entity(&mut doc.tables.db, copy, entity)?;
        // for INSERT attrib_entities may have changed; rebuild simple case
        if ty == "INSERT" {
            if let Some(attribs_arr) = entity.get("attrib_entities").and_then(|v| v.as_array()) {
                // remove old subs
                let old = std::mem::take(&mut doc.tables.db.records[copy].extra.subs);
                for s in old { doc.tables.db.destroy_tree(s); }
                let mut subs = Vec::new();
                for at in attribs_arr {
                    let aid = materialize_new_entity_from_json(&mut doc.tables.db, at)?;
                    subs.push(aid);
                }
                doc.tables.db.records[copy].extra.subs = subs;
            }
        }
        copy
    } else {
        materialize_new_entity_from_json(&mut doc.tables.db, entity)?
    };

    Ok((id, entity.get("virtual_entities").and_then(|v| v.as_array()).cloned()))
}

/// `virtual_block_reference_entities` + `Insert.virtual_entities`.
pub(crate) fn virtual_entities(doc: &mut Drawing, insert: Id, mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>) -> Res<Vec<Id>> {
    Ok(virtual_entities_full(doc, insert, mleader_ve)?.0)
}

pub(crate) fn virtual_entities_full(doc: &mut Drawing, insert: Id, mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>) -> Res<(Vec<Id>, Vec<Value>)> {
    let (items, skipped) = virtual_entities_full_inner(doc, insert, mleader_ve)?;
    Ok((items.into_iter().map(|(id, _)| id).collect(), skipped))
}

fn virtual_entities_full_inner(doc: &mut Drawing, insert: Id, mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>) -> Res<(Vec<(Id, Option<Vec<Value>>)>, Vec<Value>)> {
    if doc.tables.db.records[insert].entity.dxftype != "INSERT" {
        return Err(PyErr::AttributeError);
    }
    let mut blocks = Map::new();
    let block_names = doc.blocks.block_names(&doc.tables);
    for block_name in block_names {
        let Ok(ids) = doc.tables.get(BLOCK_RECORD, &PyVal::Str(block_name.clone())) else { continue };
        let record = ids[0];
        let Some(block) = doc.tables.db.records[record].extra.block else { continue };
        let base_point = doc.tables.db.alive(block)?.entity.ns.attr("base_point").map_err(ns_err)?;
        let mut entities = Vec::new();
        let content: Vec<Id> = layout_core::entities(&doc.tables.db, record);
        for id in content {
            let mut item = dump(doc, id)?;
            let ty = doc.tables.db.records[id].entity.dxftype.clone();
            if ty == "DIMENSION" || ty == "ARC_DIMENSION" {
                let parts = dimension_virtual_parts(doc, id)?;
                if !parts.is_empty() {
                    item["virtual_entities"] = Value::Array(parts);
                }
            } else if ty == "MULTILEADER" {
                let Some(provider) = mleader_ve.as_mut() else {
                    return Err(py_err("MissingMLeaderVirtualEntitiesHook"));
                };
                let parts = provider(doc, id)?;
                if !parts.is_empty() {
                    item["virtual_entities"] = Value::Array(parts);
                }
            }
            item["src"] = json!(id);
            entities.push(item);
        }
        let real = match doc.tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)? {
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
        let item = materialize_entity(doc, &entity)?;
        out.push(item);
    }
    Ok((out, skipped))
}

pub fn run_session(case: &Value) -> Value {
    let mut render_dimension: RenderDimensionFn<'_> = None;
    let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
    run_session_with_hooks(case, &mut render_dimension, &mut mleader_ve)
}

fn ensure_setup(doc: &mut Drawing) -> Res<()> {
    use crate::tabledefs::index_of;
    let style = index_of("STYLE").ok_or(PyErr::Unsupported)?;
    let name = PyVal::Str("OpenSansCondensed-Light".to_string());
    if !doc.tables.has(style, &name)? {
        doc.tables.new_op(style, &name, vec![("font".to_string(), PyVal::Str("OpenSansCondensed-Light.ttf".to_string()))])?;
    }
    let dimstyle = index_of("DIMSTYLE").ok_or(PyErr::Unsupported)?;
    let ez = PyVal::Str("EZDXF".to_string());
    if !doc.tables.has(dimstyle, &ez)? {
        doc.tables.new_op(dimstyle, &ez, vec![
            ("dimtxsty".to_string(), PyVal::Str("OpenSansCondensed-Light".to_string())),
            ("dimasz".to_string(), PyVal::Float(0.175)),
            ("dimtxt".to_string(), PyVal::Float(0.25)),
            ("dimtad".to_string(), PyVal::Int(1)),
            ("dimgap".to_string(), PyVal::Float(0.1)),
            ("dimblk".to_string(), PyVal::Str("ARCHTICK".to_string())),
            ("dimblk1".to_string(), PyVal::Str("".to_string())),
            ("dimblk2".to_string(), PyVal::Str("".to_string())),
            ("dimlfac".to_string(), PyVal::Float(100.0)),
            ("dimdec".to_string(), PyVal::Int(2)),
            ("dimtdec".to_string(), PyVal::Int(2)),
            ("dimadec".to_string(), PyVal::Int(2)),
            ("dimdsep".to_string(), PyVal::Int(46)),
            ("dimdle".to_string(), PyVal::Float(0.0)),
            ("dimexe".to_string(), PyVal::Float(0.375)),
            ("dimexo".to_string(), PyVal::Float(0.125)),
            ("dimtfac".to_string(), PyVal::Float(0.5)),
            ("dimtih".to_string(), PyVal::Int(0)),
            ("dimtoh".to_string(), PyVal::Int(0)),
            ("dimtix".to_string(), PyVal::Int(0)),
            ("dimtmove".to_string(), PyVal::Int(2)),
            ("dimtsz".to_string(), PyVal::Float(0.0)),
            ("dimupt".to_string(), PyVal::Int(1)),
            ("dimsah".to_string(), PyVal::Int(0)),
            ("dimazin".to_string(), PyVal::Int(3)),
            ("dimzin".to_string(), PyVal::Int(12)),
        ])?;
    }
    let ezr = PyVal::Str("EZ_RADIUS".to_string());
    if !doc.tables.has(dimstyle, &ezr)? {
        doc.tables.new_op(dimstyle, &ezr, vec![
            ("dimtxsty".to_string(), PyVal::Str("OpenSansCondensed-Light".to_string())),
            ("dimasz".to_string(), PyVal::Float(0.25)),
            ("dimtxt".to_string(), PyVal::Float(0.25)),
            ("dimtad".to_string(), PyVal::Int(1)),
            ("dimgap".to_string(), PyVal::Float(0.1)),
            ("dimblk".to_string(), PyVal::Str("CLOSEDBLANK".to_string())),
            ("dimblk1".to_string(), PyVal::Str("".to_string())),
            ("dimblk2".to_string(), PyVal::Str("".to_string())),
            ("dimcen".to_string(), PyVal::Float(0.0)),
            ("dimlfac".to_string(), PyVal::Float(100.0)),
            ("dimdec".to_string(), PyVal::Int(2)),
            ("dimtdec".to_string(), PyVal::Int(2)),
            ("dimadec".to_string(), PyVal::Int(2)),
            ("dimdsep".to_string(), PyVal::Int(46)),
            ("dimdle".to_string(), PyVal::Float(0.0)),
            ("dimexe".to_string(), PyVal::Float(0.375)),
            ("dimexo".to_string(), PyVal::Float(0.125)),
            ("dimtfac".to_string(), PyVal::Float(0.5)),
            ("dimtih".to_string(), PyVal::Int(0)),
            ("dimtoh".to_string(), PyVal::Int(0)),
            ("dimtix".to_string(), PyVal::Int(0)),
            ("dimtmove".to_string(), PyVal::Int(1)),
            ("dimtofl".to_string(), PyVal::Int(0)),
            ("dimtsz".to_string(), PyVal::Float(0.0)),
            ("dimupt".to_string(), PyVal::Int(1)),
            ("dimsah".to_string(), PyVal::Int(0)),
            ("dimazin".to_string(), PyVal::Int(3)),
            ("dimzin".to_string(), PyVal::Int(12)),
        ])?;
    }
    let ezc = PyVal::Str("EZ_CURVED".to_string());
    if !doc.tables.has(dimstyle, &ezc)? {
        doc.tables.new_op(dimstyle, &ezc, vec![
            ("dimtxsty".to_string(), PyVal::Str("OpenSansCondensed-Light".to_string())),
            ("dimasz".to_string(), PyVal::Float(0.25)),
            ("dimtxt".to_string(), PyVal::Float(0.25)),
            ("dimtad".to_string(), PyVal::Int(1)),
            ("dimgap".to_string(), PyVal::Float(0.1)),
            ("dimblk".to_string(), PyVal::Str("".to_string())),
            ("dimblk1".to_string(), PyVal::Str("".to_string())),
            ("dimblk2".to_string(), PyVal::Str("".to_string())),
            ("dimlfac".to_string(), PyVal::Float(100.0)),
            ("dimdec".to_string(), PyVal::Int(2)),
            ("dimtdec".to_string(), PyVal::Int(2)),
            ("dimadec".to_string(), PyVal::Int(2)),
            ("dimdsep".to_string(), PyVal::Int(46)),
            ("dimdle".to_string(), PyVal::Float(0.0)),
            ("dimexe".to_string(), PyVal::Float(0.375)),
            ("dimexo".to_string(), PyVal::Float(0.125)),
            ("dimtfac".to_string(), PyVal::Float(0.5)),
            ("dimtih".to_string(), PyVal::Int(0)),
            ("dimtoh".to_string(), PyVal::Int(0)),
            ("dimtix".to_string(), PyVal::Int(0)),
            ("dimtmove".to_string(), PyVal::Int(2)),
            ("dimtsz".to_string(), PyVal::Float(0.0)),
            ("dimupt".to_string(), PyVal::Int(1)),
            ("dimsah".to_string(), PyVal::Int(0)),
            ("dimazin".to_string(), PyVal::Int(2)),
            ("dimzin".to_string(), PyVal::Int(12)),
            ("dimarcsym".to_string(), PyVal::Int(2)),
            ("dimaunit".to_string(), PyVal::Int(0)),
        ])?;
    }
    Ok(())
}

pub fn run_session_with_hooks(
    case: &Value,
    render_dimension: &mut RenderDimensionFn<'_>,
    mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>,
) -> Value {
    let mut doc = match Drawing::new(case.get("version").and_then(Value::as_str).unwrap_or("AC1027")) {
        Ok(doc) => doc,
        Err(e) => return json!({"error": e.to_string()}),
    };
    if let Err(e) = ensure_setup(&mut doc) {
        return json!({"error": e.to_string()});
    }
    let mut st = Session { doc, names: Vec::new(), block_ref: HashMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match st.step(step, render_dimension, mleader_ve) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    json!({"ok": out})
}
