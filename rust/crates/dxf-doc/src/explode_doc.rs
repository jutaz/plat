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
use std::collections::{HashMap, HashSet};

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
fn entities_in_block_order(doc: &Drawing, record: Id, redraw_order: bool) -> Res<Vec<Id>> {
    if redraw_order {
        doc.entities_in_redraw_order(record, false)
    } else {
        Ok(layout_core::entities(&doc.tables.db, record))
    }
}

fn run_block_ref_case(
    doc: &mut Drawing,
    insert: Id,
    case_ty: &str,
    redraw_order: bool,
    mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>,
) -> Res<(Vec<(Id, Option<Vec<Value>>)>, Vec<Value>)> {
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
        let content: Vec<Id> = entities_in_block_order(doc, record, redraw_order)?;
        for id in content {
            let mut item = dump(doc, id)?;
            item["src"] = json!(id);
            entities.push(item);
        }
        let real = match doc.tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)? {
            Value::String(real) => real,
            _ => block_name,
        };
        blocks.insert(real, json!({"base_point": base_point, "entities": entities}));
    }
    let case = json!({"id": 0, "ty": case_ty, "insert": dump(doc, insert)?, "blocks": blocks});
    let mut parts = |ent: &Value| -> Result<Vec<Value>, String> {
        let ty = ent.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if ty == "MULTILEADER" || ty == "MLEADER" {
            let Some(provider) = mleader_ve.as_mut() else {
                return Err("MissingMLeaderVirtualEntitiesHook".to_string());
            };
            if let Some(src) = ent.get("src").and_then(Value::as_u64) {
                return provider(doc, src as Id).map_err(|e| e.to_string());
            }
            return Err("MissingMLeaderVirtualEntitiesHook".to_string());
        }
        if is_dimension_type(ty) {
            return dimension_virtual_parts_from_json(doc, ent).map_err(|e| e.to_string());
        }
        dxf_entity::explode::json_parts_of(ent)
    };
    let mut mleader_tx_fn = |e: &mut Value, m: &dxf_math::Matrix44| -> Result<(), String> {
        crate::entity_json::transform_mleader_entity_json(e, m).map_err(|e| e.to_string())
    };
    let mut mleader_tx: Option<dxf_entity::explode::MLeaderTx<'_>> = Some(&mut mleader_tx_fn);
    let (entities, skipped) = if case_ty == "explode_block_ref" {
        dxf_entity::explode::explode_block_ref_values_with(&case, &mut parts, &mut mleader_tx).map_err(|e| py_err(&e))?
    } else {
        dxf_entity::explode::virtual_block_ref_values_with(&case, &mut parts, &mut mleader_tx).map_err(|e| py_err(&e))?
    };
    let mut out = Vec::new();
    for entity in entities {
        let item = materialize_entity(doc, &entity)?;
        out.push(item);
    }
    Ok((out, skipped))
}

pub fn explode_block_reference(
    doc: &mut Drawing,
    insert: Id,
    target_layout: Option<Id>,
    redraw_order: bool,
    render_dimension: &mut RenderDimensionFn<'_>,
    mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>,
) -> Res<ExplodeBlockRefResult> {
    let source_layout = layout_core::get_layout(&doc.tables.db, insert)?.ok_or(PyErr::DxfStructureError)?;
    let layout = target_layout.unwrap_or(source_layout);
    let (items, skipped) = run_block_ref_case(doc, insert, "explode_block_ref", redraw_order, mleader_ve)?;
    let mut entity_ids = Vec::new();
    for (id, parts) in &items {
        let ty = doc.tables.db.records[*id].entity.dxftype.clone();
        if is_dimension_type(&ty) {
            let has_geom = matches!(
                doc.tables.db.alive(*id)?.entity.ns.attr("geometry").map_err(ns_err)?,
                Value::String(ref s) if !s.is_empty()
            );
            if !has_geom {
                if let Some(parts) = parts {
                    ensure_dimension_geometry(doc, *id, parts)?;
                }
            }
            let has_geom = matches!(
                doc.tables.db.alive(*id)?.entity.ns.attr("geometry").map_err(ns_err)?,
                Value::String(ref s) if !s.is_empty()
            );
            layout_core::add_entity(&mut doc.tables.db, layout, *id)?;
            if ty == "DIMENSION" && !has_geom {
                let Some(render) = render_dimension.as_mut() else {
                    return Err(py_err("MissingDimensionRenderHook"));
                };
                render(doc, *id)?;
            }
        } else {
            layout_core::add_entity(&mut doc.tables.db, layout, *id)?;
        }
        entity_ids.push(*id);
    }
    if doc.tables.db.records[insert].entity.alive {
        if let Some(src_layout) = layout_core::get_layout(&doc.tables.db, insert)? {
            layout_core::delete_entity(&mut doc.tables.db, src_layout, insert)?;
        } else {
            doc.tables.db.destroy_tree(insert);
        }
    }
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

    /// `Insert.explode()` into the layout of the insert (or target_layout).
    fn explode(&mut self, insert: Id, target_layout: Option<Id>, redraw_order: bool, render_dimension: &mut RenderDimensionFn<'_>, mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>) -> Res<Value> {
        let r = explode_block_reference(&mut self.doc, insert, target_layout, redraw_order, render_dimension, mleader_ve)?;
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
                let key = PyVal::Str(name.to_string());
                if tables.has(crate::tabledefs::index_of("BLOCK_RECORD").ok_or(PyErr::Unsupported)?, &key)? {
                    panic!("block already exists: {name}");
                }
                let record = blocks.new_block(tables, &key, &base, Vec::new())?;
                for item in step["entities"].as_array().into_iter().flatten() {
                    self.add(record, item)?;
                }
            }
            "block_raw" => {
                let name = s(step, "name");
                let base = PyVal::List(vec![PyVal::Float(0.0); 3]);
                let Drawing { tables, blocks, .. } = &mut self.doc;
                let key = PyVal::Str(name.to_string());
                if tables.has(crate::tabledefs::index_of("BLOCK_RECORD").ok_or(PyErr::Unsupported)?, &key)? {
                    panic!("block_raw already exists: {name}");
                }
                let record = blocks.new_block(tables, &key, &base, Vec::new())?;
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
            "explode" => {
                let target = match step.get("target_layout").and_then(Value::as_str) {
                    Some(name) => Some(self.record(name)?),
                    None => None,
                };
                let redraw = step.get("redraw_order").and_then(Value::as_bool).unwrap_or(false);
                return self.explode(self.id(s(step, "ref"))?, target, redraw, render_dimension, mleader_ve);
            }
            "explode_full" => {
                let insert = self.id(s(step, "ref"))?;
                let target = match step.get("target_layout").and_then(Value::as_str) {
                    Some(name) => Some(self.record(name)?),
                    None => None,
                };
                let redraw = step.get("redraw_order").and_then(Value::as_bool).unwrap_or(false);
                let r = explode_block_reference(&mut self.doc, insert, target, redraw, render_dimension, mleader_ve)?;
                let mut dumps = Vec::new();
                for id in &r.entity_ids {
                    self.block_ref.remove(id);
                    dumps.push(dump(&self.doc, *id)?);
                }
                self.block_ref.remove(&insert);
                return Ok(json!({"entities": dumps, "skipped": r.skipped}));
            }
            "layout_dump" => {
                let layout = self.record(s(step, "name"))?;
                let ids = layout_core::entities(&self.doc.tables.db, layout);
                let mut out = Vec::new();
                for id in ids { out.push(dump(&self.doc, id)?); }
                return Ok(Value::Array(out));
            }
            "msp_len" => return Ok(json!(layout_core::entities(&self.doc.tables.db, self.record(MODEL_SPACE)?).len())),
            _ => return Err(PyErr::Unsupported),
        }
        Ok(Value::Null)
    }
}

fn get_text_midpoint(db: &crate::entitydb::EntityDb, dim: Id) -> Res<Value> {
    let v = db.alive(dim)?.entity.ns.attr("text_midpoint").map_err(ns_err)?;
    if v.is_null() {
        return Err(PyErr::DxfStructureError);
    }
    Ok(v)
}

fn dimension_virtual_parts(doc: &Drawing, dim: Id) -> Res<Vec<Value>> {
    let db = &doc.tables.db;
    // `Dimension.__virtual_entities__` reads text_midpoint before touching
    // the geometry block, even when that block is missing or empty.
    let _ = get_text_midpoint(db, dim)?;
    let geom_name = match db.alive(dim)?.entity.ns.attr("geometry").map_err(ns_err)? {
        Value::String(s) if !s.is_empty() => s,
        _ => return Ok(Vec::new()),
    };
    // `Dimension.get_geometry_block` returns None for a missing block.
    let Some(record) = doc.blocks.get(&doc.tables, &PyVal::Str(geom_name))? else {
        return Ok(Vec::new());
    };
    let content: Vec<Id> = layout_core::entities(db, record);
    if content.is_empty() {
        return Ok(Vec::new());
    }
    let mut tmp = crate::entitydb::EntityDb::new("1")?;
    let copies = crate::xref_more::dimension_virtual_content(&doc.tables.db, &mut tmp, dim, &content)?;
    let mut out = Vec::new();
    for copy in &copies {
        out.push(dump_virtual_copy(&tmp, copy)?);
    }
    Ok(out)
}

fn dimension_virtual_parts_from_json(doc: &mut Drawing, entity: &Value) -> Res<Vec<Value>> {
    // A nested virtual DIMENSION copy discards `geometry` during copy_data()
    // and carries its WCS virtual block content in embedded `virtual_entities`
    // (see `dump_virtual_copy`), so return those parts like `json_parts_of`.
    if let Some(parts) = entity.get("virtual_entities").and_then(Value::as_array) {
        return Ok(parts.clone());
    }
    let id = materialize_new_entity_from_json(&mut doc.tables.db, entity)?;
    let res = dimension_virtual_parts(doc, id);
    let _ = doc.tables.db.destroy_tree(id);
    res
}

fn vec3_from_json(v: &Value) -> Res<dxf_math::Vec3> {
    let arr = v.as_array().ok_or(PyErr::TypeError)?;
    let x = arr.first().and_then(|n| n.as_f64()).ok_or(PyErr::TypeError)?;
    let y = arr.get(1).and_then(|n| n.as_f64()).ok_or(PyErr::TypeError)?;
    let z = arr.get(2).and_then(|n| n.as_f64()).ok_or(PyErr::TypeError)?;
    Ok(dxf_math::Vec3::from_xyz(x, y, z))
}

fn is_dimension_type(ty: &str) -> bool {
    ty == "DIMENSION" || ty == "ARC_DIMENSION" || ty == "LARGE_RADIAL_DIMENSION"
}

fn wcs_to_ocs_matrix(ocs: &dxf_math::Ocs) -> Option<dxf_math::Matrix44> {
    if !ocs.transform {
        return None;
    }
    Some(ocs.matrix.transpose())
}

fn dump_virtual_copy(
    db: &crate::entitydb::EntityDb,
    copy: &crate::xref_more::VirtualCopy,
) -> Res<Value> {
    struct Frame<'a> {
        copy: &'a crate::xref_more::VirtualCopy,
        out: Value,
        next: usize,
        parts: Vec<Value>,
    }
    let mut stack = vec![Frame { copy, out: dump_db(db, copy.id)?, next: 0, parts: Vec::new() }];
    loop {
        let child = {
            let frame = stack.last_mut().ok_or(PyErr::AssertionError)?;
            if frame.next < frame.copy.children.len() {
                let child = &frame.copy.children[frame.next];
                frame.next += 1;
                Some(child)
            } else {
                None
            }
        };
        if let Some(child) = child {
            let out = dump_db(db, child.id)?;
            stack.push(Frame { copy: child, out, next: 0, parts: Vec::new() });
            continue;
        }
        let mut done = stack.pop().ok_or(PyErr::AssertionError)?;
        if !done.parts.is_empty() {
            done.out["virtual_entities"] = Value::Array(done.parts);
        }
        if stack.is_empty() {
            return Ok(done.out);
        }
        let parent = stack.last_mut().ok_or(PyErr::AssertionError)?;
        parent.parts.push(done.out);
    }
}

fn add_bound_virtual_part(doc: &mut Drawing, parent_record: Id, part: &Value) -> Res<Id> {
    enum Task {
        Enter {
            parent_record: Id,
            part: Value,
            to_ocs: Option<dxf_math::Matrix44>,
            is_root: bool,
        },
        Finish {
            parent_record: Id,
            id: Id,
            block_name: String,
        },
    }
    let mut root_id = None;
    let mut stack = vec![Task::Enter {
        parent_record,
        part: part.clone(),
        to_ocs: None,
        is_root: true,
    }];
    while let Some(task) = stack.pop() {
        match task {
            Task::Enter { parent_record, mut part, to_ocs, is_root } => {
                if let Some(m) = &to_ocs {
                    let original = part.clone();
                    match dxf_entity::explode::transform_virtual_entity(&mut part, m) {
                        Ok(()) => {}
                        Err(e) if e == "NotImplementedError" || e == "NonUniformScalingError" => {
                            part = original;
                        }
                        Err(e) => return Err(py_err(&e)),
                    }
                }
                let ty = part["type"].as_str().unwrap_or("");
                let nested = if is_dimension_type(ty) {
                    part.get("virtual_entities").and_then(Value::as_array).cloned()
                } else {
                    None
                };
                let id = materialize_new_entity_from_json(&mut doc.tables.db, &part)?;
                crate::entities::bind(&mut doc.tables.db, id)?;
                if is_root {
                    root_id = Some(id);
                }
                if let Some(children) = nested {
                    if !children.is_empty() {
                        let extrusion = doc.tables.db.alive(id)?.entity.ns.attr("extrusion").map_err(ns_err)?;
                        let ext = vec3_from_json(&extrusion)?;
                        let ocs = dxf_math::Ocs::try_new(ext).map_err(|e| py_err(e.name()))?;
                        let to_ocs = wcs_to_ocs_matrix(&ocs);
                        let base = PyVal::List(vec![PyVal::Float(0.0); 3]);
                        let record = doc.blocks.new_anonymous_block(&mut doc.tables, "D", &base)?;
                        let block_name = match doc.tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)? {
                            Value::String(name) => name,
                            _ => return Err(PyErr::DxfStructureError),
                        };
                        stack.push(Task::Finish { parent_record, id, block_name });
                        for child in children.into_iter().rev() {
                            stack.push(Task::Enter {
                                parent_record: record,
                                part: child,
                                to_ocs,
                                is_root: false,
                            });
                        }
                        continue;
                    }
                }
                layout_core::add_entity(&mut doc.tables.db, parent_record, id)?;
            }
            Task::Finish { parent_record, id, block_name } => {
                doc.tables.db.set_ns(id, "geometry", Value::String(block_name))?;
                layout_core::add_entity(&mut doc.tables.db, parent_record, id)?;
            }
        }
    }
    root_id.ok_or(PyErr::AssertionError)
}

fn ensure_dimension_geometry(doc: &mut Drawing, dim: Id, virtual_parts: &[Value]) -> Res<()> {
    let ty = doc.tables.db.alive(dim)?.entity.dxftype.clone();
    if !is_dimension_type(&ty) {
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
    let ext = vec3_from_json(&extrusion)?;
    let ocs = dxf_math::Ocs::try_new(ext).map_err(|e| py_err(e.name()))?;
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
            let original = p.clone();
            match dxf_entity::explode::transform_virtual_entity(&mut p, m) {
                Ok(()) => {}
                Err(e) if e == "NotImplementedError" || e == "NonUniformScalingError" => {
                    p = original;
                }
                Err(e) => return Err(py_err(&e)),
            }
        }
        add_bound_virtual_part(doc, record, &p)?;
    }
    doc.tables.db.set_ns(dim, "geometry", Value::String(block_name))?;
    Ok(())
}

fn dump_db(db: &crate::entitydb::EntityDb, id: Id) -> Res<Value> {
    crate::entity_json::dump_entity(db, id)
}

fn dump(doc: &Drawing, id: Id) -> Res<Value> {
    struct Frame {
        id: Id,
        out: Value,
        content: Vec<Id>,
        next: usize,
        parts: Vec<Value>,
        has_geometry_block: bool,
    }
    fn start_frame(doc: &Drawing, id: Id) -> Res<Frame> {
        let out = crate::entity_json::dump_entity(&doc.tables.db, id)?;
        let record = doc.tables.db.alive(id)?;
        let mut content = Vec::new();
        let mut has_geometry_block = false;
        if is_dimension_type(&record.entity.dxftype) {
            if let Some(geom) = out.get("attribs").and_then(|a| a.get("geometry")).and_then(|v| v.as_str()) {
                if !geom.is_empty() {
                    if let Some(wanted) = doc.blocks.get(&doc.tables, &PyVal::Str(geom.to_string()))? {
                        content = layout_core::entities(&doc.tables.db, wanted);
                        has_geometry_block = true;
                    }
                }
            }
        }
        Ok(Frame {
            id,
            out,
            content,
            next: 0,
            parts: Vec::new(),
            has_geometry_block,
        })
    }
    let mut active: HashSet<Id> = HashSet::new();
    active.insert(id);
    let mut stack = vec![start_frame(doc, id)?];
    loop {
        let child = {
            let frame = stack.last_mut().ok_or(PyErr::AssertionError)?;
            if frame.next < frame.content.len() {
                let child = frame.content[frame.next];
                frame.next += 1;
                Some(child)
            } else {
                None
            }
        };
        if let Some(child) = child {
            if active.contains(&child) {
                return Err(PyErr::Named("RecursionError"));
            }
            active.insert(child);
            stack.push(start_frame(doc, child)?);
            continue;
        }
        let mut done = stack.pop().ok_or(PyErr::AssertionError)?;
        active.remove(&done.id);
        if done.has_geometry_block {
            done.out["geometry_block"] = Value::Array(done.parts);
        }
        if stack.is_empty() {
            return Ok(done.out);
        }
        let parent = stack.last_mut().ok_or(PyErr::AssertionError)?;
        parent.parts.push(done.out);
    }
}

pub(crate) fn materialize_new_entity_from_json(db: &mut crate::entitydb::EntityDb, entity: &Value) -> Res<Id> {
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
        if (ty == "DIMENSION" || ty == "ARC_DIMENSION" || ty == "LARGE_RADIAL_DIMENSION")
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
    run_block_ref_case(doc, insert, "virtual_block_ref", false, mleader_ve)
}

pub fn run_session(case: &Value) -> Value {
    let mut render_dimension: RenderDimensionFn<'_> = None;
    let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
    let mut setup: Option<&mut dyn FnMut(&mut Drawing) -> Res<()>> = None;
    run_session_with_hooks(case, &mut render_dimension, &mut mleader_ve, &mut setup)
}

pub fn run_session_with_hooks(
    case: &Value,
    render_dimension: &mut RenderDimensionFn<'_>,
    mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>,
    setup: &mut Option<&mut dyn FnMut(&mut Drawing) -> Res<()>>,
) -> Value {
    let mut doc = match Drawing::new(case.get("version").and_then(Value::as_str).unwrap_or("AC1027")) {
        Ok(doc) => doc,
        Err(e) => return json!({"error": e.to_string()}),
    };
    if case.get("setup").and_then(Value::as_bool).unwrap_or(false) {
        if let Some(setup_fn) = setup.as_mut() {
            if let Err(e) = setup_fn(&mut doc) {
                return json!({"error": e.to_string()});
            }
        }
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

fn find_by_handle(doc: &Drawing, handle: &str) -> Res<Id> {
    let want = handle.trim().to_ascii_uppercase();
    for (id, rec) in doc.tables.db.records.iter().enumerate() {
        if !rec.entity.alive { continue; }
        let h = rec.entity.ns.attr("handle").unwrap_or(Value::Null);
        let hs = match h {
            Value::String(s) => s,
            Value::Number(n) => n.to_string(),
            _ => continue,
        };
        if hs.trim().to_ascii_uppercase() == want {
            return Ok(id);
        }
    }
    Err(PyErr::KeyError)
}

fn layout_dump_json(doc: &Drawing, name: &str) -> Res<Value> {
    // try layout by name (modelspace/paperspace/layout name)
    if let Some((_, layout)) = doc.layouts.iter().find(|(n, _)| n.eq_ignore_ascii_case(name) || n == name) {
        let ids = layout_core::entities(&doc.tables.db, layout.block_record);
        let mut out = Vec::new();
        for id in ids { out.push(dump(doc, id)?); }
        return Ok(Value::Array(out));
    }
    // try block record
    let ids = doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?;
    let record = ids[0];
    let content = layout_core::entities(&doc.tables.db, record);
    let mut out = Vec::new();
    for id in content { out.push(dump(doc, id)?); }
    Ok(Value::Array(out))
}

fn geometry_blocks_dump(doc: &Drawing) -> Res<Value> {
    let mut map = Map::new();
    let mut names = doc.blocks.block_names(&doc.tables);
    names.sort();
    for name in names {
        if !(name.starts_with("*D") || name.starts_with("*U")) { continue; }
        let ids = doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.clone()))?;
        let record = ids[0];
        let content = layout_core::entities(&doc.tables.db, record);
        let mut out = Vec::new();
        for id in content { out.push(dump(doc, id)?); }
        map.insert(name, Value::Array(out));
    }
    Ok(Value::Object(map))
}

fn run_block_parts_case_inner(
    case: &Value,
    render_dimension: &mut RenderDimensionFn<'_>,
    mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>,
    setup: &mut Option<&mut dyn FnMut(&mut Drawing) -> Res<()>>,
) -> Res<Value> {
    let dxf = case.get("dxf").and_then(Value::as_str).expect("case needs dxf");
    let mut doc = Drawing::load(dxf.as_bytes())?;
    if case.get("setup").and_then(Value::as_bool).unwrap_or(false) {
        if let Some(setup_fn) = setup.as_mut() {
            setup_fn(&mut doc)?;
        }
    }
    let handle = case.get("insert_handle").and_then(Value::as_str).unwrap_or_else(|| panic!("case needs insert_handle"));
    let insert = match find_by_handle(&doc, handle) { Ok(id) => id, Err(_) => panic!("missing insert handle {handle}") };
    let function = case.get("function").and_then(Value::as_str).expect("case needs function");
    let redraw_order = case.get("redraw_order").and_then(Value::as_bool).unwrap_or(false);
    let target_layout_name = case.get("target_layout").and_then(Value::as_str);

    let mut result = Map::new();
    match function {
        "virtual_block_reference_entities" => {
            let (items, skipped) = run_block_ref_case(&mut doc, insert, "virtual_block_ref", redraw_order, mleader_ve)?;
            let mut entities = Vec::new();
            for (id, _parts) in &items {
                entities.push(dump(&doc, *id)?);
            }
            result.insert("entities".to_string(), Value::Array(entities));
            result.insert("skipped".to_string(), Value::Array(skipped));
        }
        "explode_block_reference" => {
            let target = if let Some(name) = target_layout_name {
                if let Some((_, layout)) = doc.layouts.iter().find(|(n, _)| n == name || n.eq_ignore_ascii_case(name)) {
                    Some(layout.block_record)
                } else {
                    let ids = match doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string())) {
                        Ok(ids) => ids,
                        Err(_) => panic!("unknown target layout {name}"),
                    };
                    Some(ids[0])
                }
            } else {
                None
            };
            let r = explode_block_reference(&mut doc, insert, target, redraw_order, render_dimension, mleader_ve)?;
            let mut entities = Vec::new();
            for id in &r.entity_ids {
                entities.push(dump(&doc, *id)?);
            }
            result.insert("entities".to_string(), Value::Array(entities));
        }
        _ => panic!("unknown function {function}"),
    }

    let mut layouts = Map::new();
    let mut layout_names: Vec<String> = Vec::new();
    for (_, layout) in doc.layouts.iter() {
        layout_names.push(layout.name.clone());
    }
    if let Some(t) = target_layout_name {
        if !layout_names.iter().any(|n| n == t) { layout_names.push(t.to_string()); }
    }
    for name in layout_names {
        let v = layout_dump_json(&doc, &name)?;
        layouts.insert(name, v);
    }
    result.insert("layouts".to_string(), Value::Object(layouts));
    result.insert("geometry_blocks".to_string(), geometry_blocks_dump(&doc)?);
    Ok(json!({"ok": Value::Object(result)}))
}

pub fn run_block_parts_case_with_hooks(
    case: &Value,
    render_dimension: &mut RenderDimensionFn<'_>,
    mleader_ve: &mut MLeaderVirtualEntitiesFn<'_>,
    setup: &mut Option<&mut dyn FnMut(&mut Drawing) -> Res<()>>,
) -> Value {
    match run_block_parts_case_inner(case, render_dimension, mleader_ve, setup) {
        Ok(v) => v,
        Err(e) => json!({"error": e.to_string()}),
    }
}

#[cfg(test)]
mod dimension_virtual_copy_tests {
    use super::*;
    use serde_json::json;

    fn build_doc() -> (Drawing, Id, Id, Id) {
        let mut doc = Drawing::new("AC1027").unwrap();
        let msp = doc.tables.get(BLOCK_RECORD, &PyVal::Str(MODEL_SPACE.to_string())).unwrap()[0];
        let g_record;
        let source_dim;
        let line;
        let insert;
        {
            let Drawing { tables, blocks, .. } = &mut doc;
            let null = PyVal::List(vec![PyVal::Float(0.0); 3]);
            g_record = blocks.new_block(tables, &PyVal::Str("G".to_string()), &null, Vec::new()).unwrap();
            line = materialize_new_entity_from_json(
                &mut tables.db,
                &json!({
                    "type": "LINE",
                    "attribs": {"layer": "0", "start": [0.0, 0.0, 0.0], "end": [1.0, 0.0, 0.0]}
                }),
            )
            .unwrap();
            layout_core::add_entity(&mut tables.db, g_record, line).unwrap();
            let b_record = blocks.new_block(tables, &PyVal::Str("B".to_string()), &null, Vec::new()).unwrap();
            source_dim = materialize_new_entity_from_json(
                &mut tables.db,
                &json!({
                    "type": "DIMENSION",
                    "attribs": {
                        "layer": "0",
                        "geometry": "G",
                        "dimtype": 0,
                        "defpoint": [5.0, 4.0, 0.0],
                        "defpoint2": [1.0, 4.0, 0.0],
                        "defpoint3": [6.0, 4.0, 0.0],
                        "text_midpoint": [3.5, 4.0, 0.0],
                        "insert": [2.0, 3.0, 4.0],
                        "extrusion": [0.0, 0.0, 1.0]
                    }
                }),
            )
            .unwrap();
            layout_core::add_entity(&mut tables.db, b_record, source_dim).unwrap();
            insert = materialize_new_entity_from_json(
                &mut tables.db,
                &json!({
                    "type": "INSERT",
                    "attribs": {"layer": "0", "name": "B", "insert": [1.0, 2.0, 0.0]}
                }),
            )
            .unwrap();
            layout_core::add_entity(&mut tables.db, msp, insert).unwrap();
        }
        (doc, source_dim, insert, line)
    }

    fn assert_source_untouched(doc: &Drawing, source_dim: Id, line: Id) {
        let src = dump(doc, source_dim).unwrap();
        let insert = src["attribs"]["insert"].as_array().expect("source DIMENSION keeps insert");
        let vals: Vec<f64> = insert.iter().map(|v| v.as_f64().unwrap()).collect();
        assert_eq!(vals, vec![2.0, 3.0, 4.0]);
        assert_eq!(src["attribs"]["geometry"], "G");
        let line_dump = dump(doc, line).unwrap();
        assert_eq!(line_dump["type"], "LINE");
    }

    #[test]
    fn virtual_dimension_copy_drops_insert_and_keeps_source() {
        let (mut doc, source_dim, insert, line) = build_doc();
        let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
        let (items, skipped) =
            run_block_ref_case(&mut doc, insert, "virtual_block_ref", false, &mut mleader_ve).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(items.len(), 1);
        let copy_dump = dump(&doc, items[0].0).unwrap();
        assert_eq!(copy_dump["type"], "DIMENSION");
        assert!(
            copy_dump["attribs"].get("insert").is_none(),
            "yielded virtual DIMENSION copy must not retain insert"
        );
        assert_source_untouched(&doc, source_dim, line);
    }

    #[test]
    fn exploded_dimension_copy_drops_insert_and_keeps_source() {
        let (mut doc, source_dim, insert, line) = build_doc();
        let mut render_dimension: RenderDimensionFn<'_> = None;
        let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
        let result = explode_block_reference(
            &mut doc,
            insert,
            None,
            false,
            &mut render_dimension,
            &mut mleader_ve,
        )
        .unwrap();
        assert_eq!(result.entity_ids.len(), 1);
        let copy_dump = dump(&doc, result.entity_ids[0]).unwrap();
        assert_eq!(copy_dump["type"], "DIMENSION");
        assert!(
            copy_dump["attribs"].get("insert").is_none(),
            "exploded virtual DIMENSION copy must not retain insert"
        );
        assert_source_untouched(&doc, source_dim, line);
    }

    fn build_dimension_doc(
        geometry: &str,
        geom_line: bool,
        with_midpoint: bool,
        with_insert: bool,
    ) -> (Drawing, Id, Id, Id, Option<Id>) {
        let mut doc = Drawing::new("AC1027").unwrap();
        let msp = doc.tables.get(BLOCK_RECORD, &PyVal::Str(MODEL_SPACE.to_string())).unwrap()[0];
        let source_dim;
        let line;
        let insert;
        {
            let Drawing { tables, blocks, .. } = &mut doc;
            let null = PyVal::List(vec![PyVal::Float(0.0); 3]);
            let g_record =
                blocks.new_block(tables, &PyVal::Str("G".to_string()), &null, Vec::new()).unwrap();
            line = if geom_line {
                let id = materialize_new_entity_from_json(
                    &mut tables.db,
                    &json!({
                        "type": "LINE",
                        "attribs": {"layer": "0", "start": [0.0, 0.0, 0.0], "end": [1.0, 0.0, 0.0]}
                    }),
                )
                .unwrap();
                layout_core::add_entity(&mut tables.db, g_record, id).unwrap();
                Some(id)
            } else {
                None
            };
            let b_record =
                blocks.new_block(tables, &PyVal::Str("B".to_string()), &null, Vec::new()).unwrap();
            let mut dim_attribs = Map::new();
            dim_attribs.insert("layer".into(), json!("0"));
            dim_attribs.insert("dimtype".into(), json!(0));
            dim_attribs.insert("defpoint".into(), json!([5.0, 4.0, 0.0]));
            dim_attribs.insert("defpoint2".into(), json!([1.0, 4.0, 0.0]));
            dim_attribs.insert("defpoint3".into(), json!([6.0, 4.0, 0.0]));
            dim_attribs.insert("extrusion".into(), json!([0.0, 0.0, 1.0]));
            dim_attribs.insert("geometry".into(), json!(geometry));
            if with_midpoint {
                dim_attribs.insert("text_midpoint".into(), json!([3.5, 4.0, 0.0]));
            }
            if with_insert {
                dim_attribs.insert("insert".into(), json!([2.0, 3.0, 4.0]));
            }
            source_dim = materialize_new_entity_from_json(
                &mut tables.db,
                &json!({"type": "DIMENSION", "attribs": dim_attribs}),
            )
            .unwrap();
            layout_core::add_entity(&mut tables.db, b_record, source_dim).unwrap();
            insert = materialize_new_entity_from_json(
                &mut tables.db,
                &json!({
                    "type": "INSERT",
                    "attribs": {"layer": "0", "name": "B", "insert": [1.0, 2.0, 0.0]}
                }),
            )
            .unwrap();
            layout_core::add_entity(&mut tables.db, msp, insert).unwrap();
        }
        (doc, msp, source_dim, insert, line)
    }

    fn snapshot(doc: &Drawing, msp: Id, source_dim: Id, insert: Id) -> (Value, Value, Vec<Id>) {
        (
            dump(doc, source_dim).unwrap(),
            dump(doc, insert).unwrap(),
            layout_core::entities(&doc.tables.db, msp),
        )
    }

    #[test]
    fn missing_geometry_block_virtual_copy_succeeds_without_geometry() {
        let (mut doc, msp, source_dim, insert, _line) =
            build_dimension_doc("NO_SUCH_BLOCK", false, true, false);
        let before = snapshot(&doc, msp, source_dim, insert);
        let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
        let (items, skipped) =
            run_block_ref_case(&mut doc, insert, "virtual_block_ref", false, &mut mleader_ve)
                .unwrap();
        assert!(skipped.is_empty());
        assert_eq!(items.len(), 1);
        let copy = dump(&doc, items[0].0).unwrap();
        assert_eq!(copy["type"], "DIMENSION");
        assert!(copy["attribs"].get("geometry").is_none());
        assert!(copy["attribs"].get("insert").is_none());
        assert_eq!(snapshot(&doc, msp, source_dim, insert), before);
    }

    #[test]
    fn missing_geometry_block_explode_requests_render_and_keeps_source() {
        let (mut doc, _msp, source_dim, insert, _line) =
            build_dimension_doc("NO_SUCH_BLOCK", false, true, false);
        let before_source = dump(&doc, source_dim).unwrap();
        let mut render_calls = 0usize;
        let mut render: RenderDimensionFn<'_> = Some(&mut |doc: &mut Drawing, dim: Id| -> Res<()> {
            render_calls += 1;
            doc.tables.db.set_ns(dim, "geometry", Value::String("*D_RENDERED".into()))?;
            Ok(())
        });
        let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
        let result =
            explode_block_reference(&mut doc, insert, None, false, &mut render, &mut mleader_ve)
                .unwrap();
        drop(render);
        assert_eq!(render_calls, 1);
        assert_eq!(result.entity_ids.len(), 1);
        let copy = dump(&doc, result.entity_ids[0]).unwrap();
        assert_eq!(copy["type"], "DIMENSION");
        assert!(copy["attribs"].get("insert").is_none());
        assert_eq!(copy["attribs"]["geometry"], "*D_RENDERED");
        assert_eq!(dump(&doc, source_dim).unwrap(), before_source);
    }

    #[test]
    fn missing_midpoint_empty_geometry_errors_before_copy_and_preserves_source() {
        for explode in [false, true] {
            let (mut doc, msp, source_dim, insert, _line) =
                build_dimension_doc("G", false, false, true);
            let before = snapshot(&doc, msp, source_dim, insert);
            let err = if explode {
                let mut render: RenderDimensionFn<'_> = None;
                let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
                explode_block_reference(
                    &mut doc,
                    insert,
                    None,
                    false,
                    &mut render,
                    &mut mleader_ve,
                )
                .err()
                .unwrap()
            } else {
                let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
                run_block_ref_case(&mut doc, insert, "virtual_block_ref", false, &mut mleader_ve)
                    .unwrap_err()
            };
            assert_eq!(err, PyErr::DxfStructureError);
            assert_eq!(snapshot(&doc, msp, source_dim, insert), before);
        }
    }

    #[test]
    fn missing_midpoint_geometry_content_errors_structure_not_value() {
        for explode in [false, true] {
            let (mut doc, msp, source_dim, insert, _line) =
                build_dimension_doc("G", true, false, true);
            let before = snapshot(&doc, msp, source_dim, insert);
            let err = if explode {
                let mut render: RenderDimensionFn<'_> = None;
                let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
                explode_block_reference(
                    &mut doc,
                    insert,
                    None,
                    false,
                    &mut render,
                    &mut mleader_ve,
                )
                .err()
                .unwrap()
            } else {
                let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
                run_block_ref_case(&mut doc, insert, "virtual_block_ref", false, &mut mleader_ve)
                    .unwrap_err()
            };
            assert_eq!(err, PyErr::DxfStructureError);
            assert_eq!(snapshot(&doc, msp, source_dim, insert), before);
        }
    }

    #[test]
    fn missing_midpoint_precedes_missing_geometry_block() {
        let (mut doc, msp, source_dim, insert, _line) =
            build_dimension_doc("NO_SUCH_BLOCK", false, false, true);
        let before = snapshot(&doc, msp, source_dim, insert);
        let mut mleader_ve: MLeaderVirtualEntitiesFn<'_> = None;
        let err = run_block_ref_case(&mut doc, insert, "virtual_block_ref", false, &mut mleader_ve)
            .unwrap_err();
        assert_eq!(err, PyErr::DxfStructureError);
        assert_eq!(snapshot(&doc, msp, source_dim, insert), before);
    }

    fn new_test_block(doc: &mut Drawing, name: &str) -> Id {
        let null = PyVal::List(vec![PyVal::Float(0.0); 3]);
        let Drawing { tables, blocks, .. } = doc;
        blocks
            .new_block(tables, &PyVal::Str(name.to_string()), &null, Vec::new())
            .unwrap()
    }

    fn add_json_entity(doc: &mut Drawing, block: Id, entity: Value) -> Id {
        let id = materialize_new_entity_from_json(&mut doc.tables.db, &entity).unwrap();
        layout_core::add_entity(&mut doc.tables.db, block, id).unwrap();
        id
    }

    fn build_nested_doc(
        inner_geometry: &str,
        inner_midpoint: bool,
        inner_insert: bool,
        inner_content: bool,
    ) -> (Drawing, Id, Id, Id, Id, Option<Id>) {
        let mut doc = Drawing::new("AC1027").unwrap();
        let msp = doc.tables.get(BLOCK_RECORD, &PyVal::Str(MODEL_SPACE.to_string())).unwrap()[0];
        let mut inner_line = None;
        if inner_content {
            let inner_g = new_test_block(&mut doc, "INNER_G");
            add_json_entity(
                &mut doc,
                inner_g,
                json!({
                    "type": "LINE",
                    "attribs": {"layer": "0", "start": [0.0, 0.0, 0.0], "end": [0.75, 0.25, 0.0]}
                }),
            );
            let circle = add_json_entity(
                &mut doc,
                inner_g,
                json!({
                    "type": "CIRCLE",
                    "attribs": {"layer": "0", "center": [0.25, 0.25, 0.0], "radius": 0.125}
                }),
            );
            inner_line = Some(circle);
        }
        let nest = new_test_block(&mut doc, "NEST_OUTER2");
        let mut inner_attribs = Map::new();
        inner_attribs.insert("layer".into(), json!("0"));
        inner_attribs.insert("geometry".into(), json!(inner_geometry));
        inner_attribs.insert("dimtype".into(), json!(32));
        inner_attribs.insert("defpoint".into(), json!([1.0, 0.5, 0.0]));
        inner_attribs.insert("defpoint2".into(), json!([0.25, 0.0, 0.0]));
        inner_attribs.insert("defpoint3".into(), json!([2.0, 0.0, 0.0]));
        inner_attribs.insert("extrusion".into(), json!([0.0, 0.0, 1.0]));
        if inner_midpoint {
            inner_attribs.insert("text_midpoint".into(), json!([0.75, 0.75, 0.25]));
        }
        if inner_insert {
            inner_attribs.insert("insert".into(), json!([0.5, 0.75, 0.25]));
        }
        let inner = add_json_entity(
            &mut doc,
            nest,
            json!({"type": "DIMENSION", "attribs": inner_attribs}),
        );
        add_json_entity(
            &mut doc,
            nest,
            json!({
                "type": "LINE",
                "attribs": {"layer": "0", "start": [0.0, 0.0, 0.0], "end": [1.25, 0.75, 0.0]}
            }),
        );
        let b = new_test_block(&mut doc, "B");
        let source_outer = add_json_entity(
            &mut doc,
            b,
            json!({
                "type": "DIMENSION",
                "attribs": {
                    "layer": "0",
                    "geometry": "NEST_OUTER2",
                    "dimtype": 32,
                    "defpoint": [2.25, -1.75, 0.5],
                    "defpoint2": [0.75, 0.5, 0.25],
                    "defpoint3": [4.25, -0.25, 0.75],
                    "text_midpoint": [2.25, 3.25, 0.75],
                    "extrusion": [0.0, 0.0, 1.0]
                }
            }),
        );
        let insert = add_json_entity(
            &mut doc,
            msp,
            json!({
                "type": "INSERT",
                "attribs": {
                    "layer": "0",
                    "name": "B",
                    "insert": [1.25, -0.75, 0.5],
                    "rotation": 10.0
                }
            }),
        );
        (doc, msp, inner, source_outer, insert, inner_line)
    }

    #[test]
    fn nested_valid_geometry_copy_creates_block_and_transforms_exact() {
        let (mut doc, msp, inner, source_outer, insert, _) =
            build_nested_doc("INNER_G", true, false, true);
        let before_inner = dump(&doc, inner).unwrap();
        let before_outer = dump(&doc, source_outer).unwrap();
        let mut render: RenderDimensionFn<'_> = None;
        let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
        let result =
            explode_block_reference(&mut doc, insert, None, false, &mut render, &mut mleader)
                .unwrap();
        assert_eq!(result.entity_ids.len(), 1);
        let outer = dump(&doc, result.entity_ids[0]).unwrap();
        assert_eq!(outer["attribs"]["geometry"], "*D1");
        let geom_block = outer["geometry_block"].as_array().unwrap();
        assert_eq!(geom_block.len(), 2);
        let nested = &geom_block[0];
        assert_eq!(nested["type"], "DIMENSION");
        assert_eq!(nested["attribs"]["geometry"], "*D2");
        assert!(nested["attribs"].get("insert").is_none());
        let nested_block = nested["geometry_block"].as_array().unwrap();
        assert_eq!(nested_block.len(), 2);
        assert_eq!(nested_block[0]["type"], "LINE");
        assert_eq!(
            nested_block[0]["attribs"]["start"],
            json!([1.25, -0.75, 0.5])
        );
        assert_eq!(
            nested_block[0]["attribs"]["end"],
            json!([1.9451937703424234, -0.37356192849675024, 0.5])
        );
        assert_eq!(nested_block[0]["attribs"]["extrusion"], json!([0.0, 0.0, 1.0]));
        assert_eq!(nested_block[1]["type"], "CIRCLE");
        assert_eq!(
            nested_block[1]["attribs"]["center"],
            json!([1.4527898938363195, -0.4603860173302154, 0.5])
        );
        assert_eq!(nested_block[1]["attribs"]["radius"], json!(0.12499999999999999));
        assert_eq!(nested_block[1]["attribs"]["extrusion"], json!([0.0, 0.0, 1.0]));
        let mut d_blocks: Vec<String> = doc
            .blocks
            .block_names(&doc.tables)
            .into_iter()
            .filter(|n| n.to_ascii_lowercase().starts_with("*d"))
            .collect();
        d_blocks.sort();
        assert_eq!(d_blocks, vec!["*d1", "*d2"]);
        let block_record = |doc: &Drawing, name: &str| {
            doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string())).unwrap()[0]
        };
        let d1_record = block_record(&doc, "*d1");
        let d2_record = block_record(&doc, "*d2");
        let d1_handle = doc.tables.db.alive(d1_record).unwrap().entity.ns.attr("handle").unwrap();
        let d2_handle = doc.tables.db.alive(d2_record).unwrap().entity.ns.attr("handle").unwrap();
        let owner_of = |id: Id| doc.tables.db.alive(id).unwrap().entity.ns.attr("owner").unwrap();
        let result_id = result.entity_ids[0];
        let msp_handle = doc.tables.db.alive(msp).unwrap().entity.ns.attr("handle").unwrap();
        assert_eq!(owner_of(result_id), msp_handle);
        let d1_entities = layout_core::entities(&doc.tables.db, d1_record);
        assert_eq!(d1_entities.len(), 2);
        let nested_id = d1_entities[0];
        assert_eq!(owner_of(nested_id), d1_handle);
        assert_eq!(
            doc.tables.db.alive(nested_id).unwrap().entity.ns.attr("geometry").unwrap(),
            json!("*D2")
        );
        let d2_entities = layout_core::entities(&doc.tables.db, d2_record);
        assert_eq!(d2_entities.len(), 2);
        for entity in d2_entities {
            assert_eq!(owner_of(entity), d2_handle);
        }
        assert_eq!(dump(&doc, inner).unwrap(), before_inner);
        assert_eq!(dump(&doc, source_outer).unwrap(), before_outer);
    }

    #[test]
    fn nested_missing_geometry_copy_discards_geometry() {
        let (mut doc, _msp, inner, source_outer, insert, _) =
            build_nested_doc("NO_SUCH_BLOCK", true, false, false);
        let before_inner = dump(&doc, inner).unwrap();
        let before_outer = dump(&doc, source_outer).unwrap();
        let mut render: RenderDimensionFn<'_> = None;
        let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
        let result =
            explode_block_reference(&mut doc, insert, None, false, &mut render, &mut mleader)
                .unwrap();
        assert_eq!(result.entity_ids.len(), 1);
        let outer = dump(&doc, result.entity_ids[0]).unwrap();
        assert_eq!(outer["attribs"]["geometry"], "*D1");
        let geom_block = outer["geometry_block"].as_array().unwrap();
        assert_eq!(geom_block.len(), 2);
        let nested = &geom_block[0];
        assert_eq!(nested["type"], "DIMENSION");
        assert!(nested["attribs"].get("geometry").is_none());
        assert!(nested.get("geometry_block").is_none());
        assert_eq!(dump(&doc, inner).unwrap(), before_inner);
        assert_eq!(dump(&doc, source_outer).unwrap(), before_outer);
    }

    fn set_nonuniform_scale(doc: &mut Drawing, insert: Id) {
        doc.tables.db.set_ns(insert, "xscale", json!(2.0)).unwrap();
        doc.tables.db.set_ns(insert, "yscale", json!(3.0)).unwrap();
    }

    fn assert_nonuniform_nested_entities(entities: &[Value]) {
        assert_eq!(entities.len(), 3);
        assert_eq!(entities[0]["type"], "LINE");
        assert_eq!(entities[1]["type"], "ELLIPSE");
        assert_eq!(entities[2]["type"], "LINE");
        assert_eq!(
            entities[0]["attribs"]["start"],
            json!([1.25, -0.75, 0.5])
        );
        assert_eq!(
            entities[0]["attribs"]["end"],
            json!([2.596975496268114, 0.24907808125955144, 0.5])
        );
        assert_eq!(
            entities[1]["attribs"]["center"],
            json!([1.6121677432559063, 0.07542990359262114, 0.5])
        );
        assert_eq!(
            entities[1]["attribs"]["major_axis"],
            json!([0.06511806662509889, -0.369302907379578, 0.0])
        );
        assert_eq!(entities[1]["attribs"]["ratio"], json!(0.6666666666666667));
        assert_eq!(entities[1]["attribs"]["start_param"], json!(0.0));
        assert_eq!(
            entities[1]["attribs"]["end_param"],
            json!(6.283185307179586)
        );
        assert_eq!(
            entities[2]["attribs"]["start"],
            json!([1.25, -0.75, 0.5])
        );
        assert_eq!(
            entities[2]["attribs"]["end"],
            json!([3.3213109827799268, 1.8999378884447937, 0.5])
        );
    }

    #[test]
    fn nested_nonuniform_scale_explode_expands_virtual_children_exact() {
        let (mut doc, _msp, inner, source_outer, insert, _) =
            build_nested_doc("INNER_G", true, false, true);
        let before_inner = dump(&doc, inner).unwrap();
        let before_outer = dump(&doc, source_outer).unwrap();
        set_nonuniform_scale(&mut doc, insert);
        let mut render: RenderDimensionFn<'_> = None;
        let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
        let result =
            explode_block_reference(&mut doc, insert, None, false, &mut render, &mut mleader)
                .unwrap();
        let entities: Vec<Value> = result
            .entity_ids
            .iter()
            .map(|id| dump(&doc, *id).unwrap())
            .collect();
        assert_nonuniform_nested_entities(&entities);
        assert_eq!(dump(&doc, inner).unwrap(), before_inner);
        assert_eq!(dump(&doc, source_outer).unwrap(), before_outer);
    }

    #[test]
    fn nested_nonuniform_scale_virtual_expands_virtual_children_exact() {
        let (mut doc, _msp, inner, source_outer, insert, _) =
            build_nested_doc("INNER_G", true, false, true);
        let before_inner = dump(&doc, inner).unwrap();
        let before_outer = dump(&doc, source_outer).unwrap();
        set_nonuniform_scale(&mut doc, insert);
        let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
        let ids = virtual_entities(&mut doc, insert, &mut mleader).unwrap();
        let entities: Vec<Value> = ids.iter().map(|id| dump(&doc, *id).unwrap()).collect();
        assert_nonuniform_nested_entities(&entities);
        assert_eq!(dump(&doc, inner).unwrap(), before_inner);
        assert_eq!(dump(&doc, source_outer).unwrap(), before_outer);
    }

    #[test]
    fn nested_inner_insert_without_midpoint_errors_before_output() {
        for explode in [false, true] {
            let (mut doc, msp, inner, source_outer, insert, _) =
                build_nested_doc("INNER_G", false, true, true);
            let before_msp = layout_core::entities(&doc.tables.db, msp);
            let before_inner = dump(&doc, inner).unwrap();
            let before_outer = dump(&doc, source_outer).unwrap();
            let err = if explode {
                let mut render: RenderDimensionFn<'_> = None;
                let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
                explode_block_reference(&mut doc, insert, None, false, &mut render, &mut mleader)
                    .err()
                    .unwrap()
            } else {
                let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
                run_block_ref_case(&mut doc, insert, "virtual_block_ref", false, &mut mleader)
                    .unwrap_err()
            };
            assert_eq!(err, PyErr::DxfStructureError);
            assert_eq!(layout_core::entities(&doc.tables.db, msp), before_msp);
            assert_eq!(dump(&doc, inner).unwrap(), before_inner);
            assert_eq!(dump(&doc, source_outer).unwrap(), before_outer);
        }
    }

    fn build_cyclic_doc() -> (Drawing, Id, Id, Id) {
        let mut doc = Drawing::new("AC1027").unwrap();
        let msp = doc.tables.get(BLOCK_RECORD, &PyVal::Str(MODEL_SPACE.to_string())).unwrap()[0];
        let cyc = new_test_block(&mut doc, "CYC");
        add_json_entity(
            &mut doc,
            cyc,
            json!({
                "type": "DIMENSION",
                "attribs": {
                    "layer": "0",
                    "geometry": "CYC",
                    "dimtype": 32,
                    "defpoint": [1.0, 0.5, 0.0],
                    "defpoint2": [0.25, 0.0, 0.0],
                    "defpoint3": [2.0, 0.0, 0.0],
                    "text_midpoint": [0.75, 0.75, 0.25],
                    "extrusion": [0.0, 0.0, 1.0],
                    "insert": [0.1, 0.2, 0.3]
                }
            }),
        );
        let host = new_test_block(&mut doc, "CYC_HOST");
        add_json_entity(
            &mut doc,
            host,
            json!({
                "type": "DIMENSION",
                "attribs": {
                    "layer": "0",
                    "geometry": "CYC",
                    "dimtype": 32,
                    "defpoint": [2.0, -1.0, 0.4],
                    "defpoint2": [0.7, 0.4, 0.2],
                    "defpoint3": [4.0, -0.2, 0.6],
                    "text_midpoint": [1.6, 2.3, 0.5],
                    "extrusion": [0.0, 0.0, 1.0],
                    "insert": [0.2, -0.1, 0.05]
                }
            }),
        );
        let insert = add_json_entity(
            &mut doc,
            msp,
            json!({
                "type": "INSERT",
                "attribs": {
                    "layer": "0",
                    "name": "CYC_HOST",
                    "insert": [1.25, -0.75, 0.5],
                    "rotation": 10.0
                }
            }),
        );
        (doc, msp, cyc, insert)
    }

    #[test]
    fn dimension_virtual_content_rejects_active_ancestor_reentry() {
        let (doc, _msp, cyc, _insert) = build_cyclic_doc();
        let origin = layout_core::entities(&doc.tables.db, cyc)[0];
        let mut tdb = crate::entitydb::EntityDb::new("1").unwrap();
        let err = crate::xref_more::dimension_virtual_content(
            &doc.tables.db,
            &mut tdb,
            origin,
            &[origin],
        )
        .err()
        .unwrap();
        assert_eq!(err, PyErr::Named("RecursionError"));
    }

    #[test]
    fn cyclic_dimension_geometry_copy_errors_recursion() {
        for explode in [false, true] {
            let (mut doc, msp, cyc, insert) = build_cyclic_doc();
            let before_msp = layout_core::entities(&doc.tables.db, msp);
            let before_cyc = layout_core::entities(&doc.tables.db, cyc);
            let err = if explode {
                let mut render: RenderDimensionFn<'_> = None;
                let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
                explode_block_reference(&mut doc, insert, None, false, &mut render, &mut mleader)
                    .err()
                    .unwrap()
            } else {
                let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
                run_block_ref_case(&mut doc, insert, "virtual_block_ref", false, &mut mleader)
                    .err()
                    .unwrap()
            };
            assert_eq!(err, PyErr::Named("RecursionError"));
            assert_eq!(layout_core::entities(&doc.tables.db, msp), before_msp);
            assert_eq!(layout_core::entities(&doc.tables.db, cyc), before_cyc);
        }
    }

    fn build_deep_doc(depth: usize) -> (Drawing, Id, Id, Id) {
        let mut doc = Drawing::new("AC1027").unwrap();
        let msp = doc.tables.get(BLOCK_RECORD, &PyVal::Str(MODEL_SPACE.to_string())).unwrap()[0];
        let leaf = new_test_block(&mut doc, "DEEP_LEAF");
        add_json_entity(
            &mut doc,
            leaf,
            json!({
                "type": "LINE",
                "attribs": {"layer": "0", "start": [0.0, 0.0, 0.0], "end": [0.5, 0.25, 0.0]}
            }),
        );
        let mut prev = "DEEP_LEAF".to_string();
        for level in 0..depth {
            let name = format!("DEEP_{level:03}");
            let block = new_test_block(&mut doc, &name);
            add_json_entity(
                &mut doc,
                block,
                json!({
                    "type": "DIMENSION",
                    "attribs": {
                        "layer": "0",
                        "geometry": prev,
                        "dimtype": 32,
                        "defpoint": [1.0, 0.5, 0.0],
                        "defpoint2": [0.25, 0.0, 0.0],
                        "defpoint3": [2.0, 0.0, 0.0],
                        "text_midpoint": [0.75, 0.75, 0.25],
                        "extrusion": [0.0, 0.0, 1.0]
                    }
                }),
            );
            prev = name;
        }
        let host = new_test_block(&mut doc, "DEEP_HOST");
        let outer = add_json_entity(
            &mut doc,
            host,
            json!({
                "type": "DIMENSION",
                "attribs": {
                    "layer": "0",
                    "geometry": prev,
                    "dimtype": 32,
                    "defpoint": [2.0, -1.0, 0.4],
                    "defpoint2": [0.7, 0.4, 0.2],
                    "defpoint3": [4.0, -0.2, 0.6],
                    "text_midpoint": [1.6, 2.3, 0.5],
                    "extrusion": [0.0, 0.0, 1.0]
                }
            }),
        );
        let insert = add_json_entity(
            &mut doc,
            msp,
            json!({
                "type": "INSERT",
                "attribs": {
                    "layer": "0",
                    "name": "DEEP_HOST",
                    "insert": [1.25, -0.75, 0.5],
                    "rotation": 10.0
                }
            }),
        );
        (doc, msp, outer, insert)
    }

    fn count_d_blocks(doc: &Drawing) -> usize {
        doc.blocks
            .block_names(&doc.tables)
            .into_iter()
            .filter(|n| n.to_ascii_lowercase().starts_with("*d"))
            .count()
    }

    #[test]
    fn deep_finite_dimension_chain_expands_without_depth_cutoff() {
        const DEPTH: usize = 32;
        for explode in [false, true] {
            let (mut doc, _msp, _outer, insert) = build_deep_doc(DEPTH);
            if explode {
                let mut render: RenderDimensionFn<'_> = None;
                let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
                let result =
                    explode_block_reference(&mut doc, insert, None, false, &mut render, &mut mleader)
                        .unwrap();
                assert_eq!(result.entity_ids.len(), 1);
                assert_eq!(count_d_blocks(&doc), DEPTH + 1);
            } else {
                let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
                let ids = virtual_entities(&mut doc, insert, &mut mleader).unwrap();
                assert_eq!(ids.len(), 1);
            }
        }
    }

    fn build_shared_sibling_doc() -> (Drawing, Id, Id, Id) {
        let mut doc = Drawing::new("AC1027").unwrap();
        let msp = doc.tables.get(BLOCK_RECORD, &PyVal::Str(MODEL_SPACE.to_string())).unwrap()[0];
        let inner = new_test_block(&mut doc, "SIB_INNER");
        add_json_entity(
            &mut doc,
            inner,
            json!({
                "type": "LINE",
                "attribs": {"layer": "0", "start": [0.0, 0.0, 0.0], "end": [0.75, 0.25, 0.0]}
            }),
        );
        let outer_geom = new_test_block(&mut doc, "SIB_OUTER_GEOM");
        add_json_entity(
            &mut doc,
            outer_geom,
            json!({
                "type": "DIMENSION",
                "attribs": {
                    "layer": "0",
                    "geometry": "SIB_INNER",
                    "dimtype": 32,
                    "defpoint": [1.0, 0.5, 0.0],
                    "defpoint2": [0.25, 0.0, 0.0],
                    "defpoint3": [2.0, 0.0, 0.0],
                    "text_midpoint": [0.75, 0.75, 0.25],
                    "extrusion": [0.0, 0.0, 1.0]
                }
            }),
        );
        let host = new_test_block(&mut doc, "SIB_HOST");
        for (x, y) in [(0.0, 0.0), (1.5, 0.5)] {
            add_json_entity(
                &mut doc,
                host,
                json!({
                    "type": "DIMENSION",
                    "attribs": {
                        "layer": "0",
                        "geometry": "SIB_OUTER_GEOM",
                        "dimtype": 32,
                        "defpoint": [x + 2.0, y - 1.0, 0.4],
                        "defpoint2": [x + 0.7, y + 0.4, 0.2],
                        "defpoint3": [x + 4.0, y - 0.2, 0.6],
                        "text_midpoint": [x + 1.6, y + 2.3, 0.5],
                        "extrusion": [0.0, 0.0, 1.0]
                    }
                }),
            );
        }
        let insert = add_json_entity(
            &mut doc,
            msp,
            json!({
                "type": "INSERT",
                "attribs": {
                    "layer": "0",
                    "name": "SIB_HOST",
                    "insert": [1.25, -0.75, 0.5],
                    "rotation": 10.0
                }
            }),
        );
        (doc, msp, host, insert)
    }

    #[test]
    fn shared_sibling_dimension_copies_expand_independently() {
        let (mut doc, _msp, _host, insert) = build_shared_sibling_doc();
        let mut render: RenderDimensionFn<'_> = None;
        let mut mleader: MLeaderVirtualEntitiesFn<'_> = None;
        let result =
            explode_block_reference(&mut doc, insert, None, false, &mut render, &mut mleader)
                .unwrap();
        assert_eq!(result.entity_ids.len(), 2);
        for id in result.entity_ids {
            let dumped = dump(&doc, id).unwrap();
            let geom = dumped["attribs"]["geometry"].as_str().unwrap();
            assert!(geom.to_ascii_lowercase().starts_with("*d"));
            let geom_block = dumped["geometry_block"].as_array().unwrap();
            assert_eq!(geom_block.len(), 1);
            let nested = &geom_block[0];
            assert_eq!(nested["type"], "DIMENSION");
            assert_eq!(nested["geometry_block"][0]["type"], "LINE");
        }
        assert_eq!(count_d_blocks(&doc), 4);
    }
}
