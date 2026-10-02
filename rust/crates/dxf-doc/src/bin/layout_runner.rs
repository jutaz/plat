//! Fixture runner for the layout core: replays an op-script against the
//! stand-in drawing (TABLES, BLOCKS, ENTITIES) and reports every step plus the
//! final state as `{ok: ...} | {error: ExcTypeName}`.
//!
//! Entities are addressed by reference: `$name` (bound by an `as` key of a
//! creating step), `$name#k` (k-th sub-entity), `$name#s` (SEQEND),
//! `@record` (a BLOCK_RECORD) or a plain handle. Layouts are BLOCK_RECORD names.
//!
//! Usage: layout_runner <input.json> <output.json>

use dxf_codec::text::compile_text;
use dxf_codec::xtags::XTags;
use dxf_doc::blockref;
use dxf_doc::entities::new_tag_storage;
use dxf_doc::tables::to_json;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::layout_core;
use dxf_doc::query::{self, Cmp, GroupKey, Query, SetOp};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use dxf_doc::world::{entity_view, layout_view, new_world, state, World};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;

type Names = HashMap<String, Id>;

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_else(|| panic!("case needs {key}"))
}

fn outcome(result: Res<Value>) -> Value {
    match result {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e.to_string()}),
    }
}

fn pyval(v: &Value) -> Res<PyVal> {
    PyVal::from_json(v)
}

fn opt(step: &Value, key: &str) -> Res<Option<PyVal>> {
    step.get(key).map(pyval).transpose()
}

fn req(step: &Value, key: &str) -> Res<PyVal> {
    opt(step, key)?.ok_or(PyErr::Unsupported)
}

fn attribs_of(step: &Value) -> Res<Attribs> {
    let Some(Value::Object(map)) = step.get("dxfattribs") else {
        return Ok(Vec::new());
    };
    map.iter().map(|(k, v)| Ok((k.clone(), pyval(v)?))).collect()
}

fn string_values(step: &Value) -> Vec<(String, String)> {
    let Some(Value::Object(map)) = step.get("values") else {
        return Vec::new();
    };
    map.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string())).collect()
}

fn resolve(world: &World, names: &Names, reference: &str) -> Res<Id> {
    let db = &world.tables.db;
    if let Some(record) = reference.strip_prefix('@') {
        return Ok(world.tables.get(BLOCK_RECORD, &PyVal::Str(record.to_string()))?[0]);
    }
    let Some(spec) = reference.strip_prefix('$') else {
        return db.get(reference).ok_or(PyErr::KeyError);
    };
    let (name, sub) = spec.split_once('#').map_or((spec, None), |(n, s)| (n, Some(s)));
    let id = *names.get(name).ok_or(PyErr::KeyError)?;
    let Some(sub) = sub else { return Ok(id) };
    // a destroyed entity lost its sub-entities and SEQEND
    db.alive(id)?;
    let extra = &db.records[id].extra;
    if sub == "s" {
        return extra.seqend.ok_or(PyErr::AttributeError);
    }
    extra.subs.get(sub.parse::<usize>().expect("sub index")).copied().ok_or(PyErr::IndexError)
}

fn layout(world: &World, s: &Value, key: &str) -> Res<Id> {
    let name = req(s, key)?;
    Ok(world.tables.get(BLOCK_RECORD, &name)?[0])
}

fn export_text(world: &mut World, record: Id, version: &str) -> Res<String> {
    let mut out = String::new();
    layout_core::export_entities(&mut world.tables, record, version, &mut out)?;
    Ok(out)
}

fn digest(text: &str) -> Value {
    let hash = Sha256::digest(text.as_bytes());
    json!([text.chars().count(), format!("{hash:x}")])
}

/// A second document (`world: "b"` steps address it, `new_world_b` creates it).
struct Docs {
    a: World,
    names_a: Names,
    b: Option<World>,
    names_b: Names,
    /// Names of B entities that were moved into A (`copy=False`): the same
    /// Python object now belongs to document A.
    moved: Vec<String>,
    queries: HashMap<String, Query>,
    /// Entity spaces of the `VirtualLayout`s (entities of world A, never bound).
    virtuals: HashMap<String, Vec<Id>>,
}

fn do_docs_step(docs: &mut Docs, s: &Value) -> Res<Value> {
    if let Some(result) = query_step(docs, s) {
        return result;
    }
    match str_of(s, "op") {
        "new_world_b" => {
            docs.b = Some(new_world(str_of(s, "version"), str_of(s, "seed"))?);
            return Ok(Value::Null);
        }
        "new_layer" => {
            let world = if s.get("world").and_then(Value::as_str) == Some("b") { docs.b.as_mut() } else { Some(&mut docs.a) };
            let tables = &mut world.ok_or(PyErr::Unsupported)?.tables;
            let id = tables.new_op(dxf_doc::tables::LAYER, &req(s, "name")?, attribs_of(s)?)?;
            return Ok(tables.db.records[id].entity.ns.attr("handle").map_err(dxf_doc::entitydb::ns_err)?);
        }
        "rename_layer" => {
            let tables = &mut docs.a.tables;
            let ids = tables.get(dxf_doc::tables::LAYER, &req(s, "name")?)?;
            tables.rename_layer(ids[0], &req(s, "new")?)?;
            return Ok(Value::Null);
        }
        "layer_names" => {
            let tables = &docs.a.tables;
            let mut out = Vec::new();
            for id in tables.iter_entries(dxf_doc::tables::LAYER) {
                out.push(tables.db.records[id].entity.ns.attr("name").map_err(dxf_doc::entitydb::ns_err)?);
            }
            return Ok(Value::Array(out));
        }
        "add_foreign_entity" => return add_foreign(docs, s),
        "new_linetype" => {
            let world = if s.get("world").and_then(Value::as_str) == Some("b") { docs.b.as_mut() } else { Some(&mut docs.a) };
            let tables = &mut world.ok_or(PyErr::Unsupported)?.tables;
            tables.new_op(dxf_doc::tables::LTYPE, &req(s, "name")?, Vec::new())?;
            return Ok(Value::Null);
        }
        _ => {}
    }
    if s.get("world").and_then(Value::as_str) == Some("b") {
        let world = docs.b.as_mut().ok_or(PyErr::Unsupported)?;
        return do_step(world, &mut docs.names_b, s);
    }
    do_step(&mut docs.a, &mut docs.names_a, s)
}

/// `layout.add_foreign_entity(entity, copy)`: `handle` addresses an entity of
/// world `src` (default `b`), the layout belongs to world A.
fn add_foreign(docs: &mut Docs, s: &Value) -> Res<Value> {
    let record = layout(&docs.a, s, "layout")?;
    let copy = s.get("copy").and_then(Value::as_bool).unwrap_or(true);
    let reference = str_of(s, "handle");
    let moved = reference.strip_prefix('$').is_some_and(|n| docs.moved.iter().any(|m| m == n));
    if s.get("src").and_then(Value::as_str) == Some("a") || moved {
        let id = match moved {
            true => *docs.names_b.get(&reference[1..]).ok_or(PyErr::KeyError)?,
            false => resolve(&docs.a, &docs.names_a, reference)?,
        };
        let db = if moved { &docs.b.as_ref().ok_or(PyErr::Unsupported)?.tables.db } else { &docs.a.tables.db };
        layout_core::check_foreign_type(db, id)?;
        return Err(PyErr::DxfValueError);
    }
    let other = docs.b.as_mut().ok_or(PyErr::Unsupported)?;
    let id = resolve(other, &docs.names_b, reference)?;
    let added = layout_core::add_foreign_entity(&mut docs.a.tables, record, &mut other.tables.db, id, copy)?;
    if let Some(name) = s.get("as").and_then(Value::as_str) {
        docs.names_a.insert(name.to_string(), added);
    }
    if !copy {
        docs.moved.extend(reference.strip_prefix('$').map(str::to_string));
    }
    entity_view(&docs.a.tables, added)
}

fn do_step(world: &mut World, names: &mut Names, s: &Value) -> Res<Value> {
    let op = str_of(s, "op");
    let entity = |world: &World, names: &Names| resolve(world, names, str_of(s, "handle"));
    let keep = |world: &World, names: &mut Names, id: Id| -> Res<Value> {
        if let Some(name) = s.get("as").and_then(Value::as_str) {
            names.insert(name.to_string(), id);
        }
        entity_view(&world.tables, id)
    };
    match op {
        "state" => return state(world),
        "layout_view" => {
            let record = layout(world, s, "layout")?;
            return layout_view(&world.tables, record);
        }
        "new_block" => {
            let World { tables, blocks, .. } = world;
            let record = blocks.new_block(tables, &req(s, "name")?, &PyVal::List(vec![PyVal::Float(0.0); 3]), Vec::new())?;
            return layout_view(tables, record);
        }
        "add_tag_storage" => {
            let tags = match s.get("text").and_then(Value::as_str) {
                Some(text) => {
                    let items = compile_text(text).map_err(|_| PyErr::Unsupported)?;
                    Some(XTags::split(items).map_err(|_| PyErr::Unsupported)?)
                }
                None => None,
            };
            let id = world.tables.db.push(new_tag_storage(tags.as_ref())?);
            return keep(world, names, id);
        }
        "units" | "set_units" => {
            let record = layout(world, s, "layout")?;
            let db = &mut world.tables.db;
            if op == "units" {
                return Ok(db.alive(record)?.entity.ns.attr("units").map_err(dxf_doc::entitydb::ns_err)?);
            }
            db.set_ns(record, "units", to_json(&req(s, "value")?)?)?;
            return Ok(Value::Null);
        }
        "layout_for_entity" => {
            let id = entity(world, names)?;
            let owner = world.tables.db.alive(id)?.entity.ns.attr("owner").map_err(dxf_doc::entitydb::ns_err)?;
            let Value::String(owner) = owner else { return Err(PyErr::DxfKeyError) };
            let db = &world.tables.db;
            let record = db.get(&owner).filter(|&r| db.records[r].entity.alive).ok_or(PyErr::DxfKeyError)?;
            let is_space = db.records[record].entity.dxftype == "BLOCK_RECORD"
                && db.records[record].entity.ns.attr("name").ok().and_then(|n| n.as_str().map(str::to_lowercase)).is_some_and(|n| n == "*model_space" || n == "*paper_space");
            if !is_space {
                return Err(PyErr::DxfKeyError);
            }
            return Ok(json!(owner));
        }
        "db_len" => return Ok(json!(world.tables.db.map_len())),
        "purge" => {
            world.tables.db.purge();
            return Ok(Value::Null);
        }
        "entity" => {
            let id = entity(world, names)?;
            return entity_view(&world.tables, id);
        }
        "alive" => {
            let id = entity(world, names)?;
            return Ok(json!(world.tables.db.records[id].entity.alive));
        }
        "attribs_follow" | "add_attrib" | "delete_attrib" | "delete_all_attribs" => {
            let id = entity(world, names)?;
            let db = &mut world.tables.db;
            return match op {
                "attribs_follow" => Ok(json!(factories::attribs_follow(db, id)?)),
                "delete_attrib" => {
                    let ignore = s.get("ignore").and_then(Value::as_bool).unwrap_or(false);
                    factories::delete_attrib(db, id, &req(s, "tag")?, ignore)?;
                    Ok(Value::Null)
                }
                "delete_all_attribs" => {
                    factories::delete_all_attribs(db, id)?;
                    Ok(Value::Null)
                }
                _ => {
                    let insert = opt(s, "insert")?;
                    let attrib =
                        factories::add_attrib(db, id, &req(s, "tag")?, &req(s, "text")?, insert.as_ref(), &attribs_of(s)?)?;
                    keep(world, names, attrib)
                }
            };
        }
        "has_attrib" => {
            let id = entity(world, names)?;
            let search_const = s.get("search_const").and_then(Value::as_bool).unwrap_or(false);
            let found = blockref::get_attrib(&world.tables, &world.blocks, id, &req(s, "tag")?, search_const)?;
            return Ok(json!(found.is_some()));
        }
        "get_attrib" | "get_attrib_text" | "place" | "grid" | "add_auto_attribs" => {
            let id = entity(world, names)?;
            let search_const = s.get("search_const").and_then(Value::as_bool).unwrap_or(false);
            let World { tables, blocks, .. } = world;
            return match op {
                "get_attrib" => match blockref::get_attrib(tables, blocks, id, &req(s, "tag")?, search_const)? {
                    Some(found) => entity_view(tables, found),
                    None => Ok(Value::Null),
                },
                "get_attrib_text" => {
                    let default = opt(s, "default")?.unwrap_or(PyVal::Str(String::new()));
                    blockref::get_attrib_text(tables, blocks, id, &req(s, "tag")?, &default, search_const)
                }
                "place" => {
                    blockref::place(&mut tables.db, id, opt(s, "insert")?.as_ref(), opt(s, "scale")?.as_ref(), opt(s, "rotation")?.as_ref())?;
                    Ok(Value::Null)
                }
                "grid" => {
                    let size = opt(s, "size")?.unwrap_or(PyVal::List(vec![PyVal::Int(1), PyVal::Int(1)]));
                    let spacing = opt(s, "spacing")?.unwrap_or(PyVal::List(vec![PyVal::Int(1), PyVal::Int(1)]));
                    blockref::grid(&mut tables.db, id, &size, &spacing)?;
                    Ok(Value::Null)
                }
                _ => {
                    blockref::add_auto_attribs(tables, blocks, id, &string_values(s))?;
                    Ok(Value::Null)
                }
            };
        }
        "new_xdict" => {
            let id = entity(world, names)?;
            layout_core::new_extension_dict(&mut world.tables.db, &mut world.objects, id)?;
            return Ok(Value::Null);
        }
        "xdict_add" => {
            let id = entity(world, names)?;
            let key = str_of(s, "name");
            let added = layout_core::xdict_add(&mut world.tables.db, &mut world.objects, id, key, str_of(s, "kind"))?;
            return keep(world, names, added);
        }
        "objects" => {
            let db = &world.tables.db;
            let mut out = Vec::new();
            for &id in world.objects.ids() {
                let mut item = dxf_doc::view::view(db, id)?;
                if let (Value::Object(map), Value::Object(more)) = (&mut item, dxf_doc::objects::object_view(db, id)) {
                    map.extend(more);
                }
                out.push(item);
            }
            return Ok(Value::Array(out));
        }
        "entity_move" => {
            let id = entity(world, names)?;
            let target = layout(world, s, "target")?;
            let source = s.get("source").map(|_| layout(world, s, "source")).transpose()?;
            layout_core::entity_move_to_layout(&mut world.tables.db, id, target, source)?;
            return Ok(Value::Null);
        }
        "copy_to_layout" => {
            let id = entity(world, names)?;
            let target = layout(world, s, "target")?;
            let copy = layout_core::copy_to_layout(&mut world.tables.db, id, target)?;
            return keep(world, names, copy);
        }
        "duplicate" => {
            let id = entity(world, names)?;
            let copy = layout_core::duplicate_entity(&mut world.tables.db, id)?;
            return keep(world, names, copy);
        }
        "move" => {
            let source = layout(world, s, "layout")?;
            let id = entity(world, names)?;
            let target = layout(world, s, "target")?;
            layout_core::move_to_layout(&mut world.tables.db, source, id, target)?;
            return Ok(Value::Null);
        }
        _ => {}
    }
    let record = layout(world, s, "layout")?;
    let version = world.tables.version.clone();
    match op {
        "len" => Ok(json!(layout_core::len(&world.tables.db, record))),
        "contains" => {
            let id = entity(world, names)?;
            Ok(json!(layout_core::entities(&world.tables.db, record).contains(&id)))
        }
        "handles" => {
            let db = &world.tables.db;
            let mut out = Vec::new();
            for id in layout_core::entities(db, record) {
                out.push(json!([db.handle_of(id)?, db.records[id].entity.dxftype]));
            }
            Ok(Value::Array(out))
        }
        "export" => Ok(json!(export_text(world, record, str_of(s, "version"))?)),
        "digest" => Ok(digest(&export_text(world, record, str_of(s, "version"))?)),
        "add" => {
            let id = factories::new_entity(&mut world.tables.db, record, str_of(s, "type"), &attribs_of(s)?)?;
            keep(world, names, id)
        }
        "add_existing" => {
            let id = entity(world, names)?;
            layout_core::add_entity(&mut world.tables.db, record, id)?;
            Ok(Value::Null)
        }
        "unlink" => {
            let id = entity(world, names)?;
            layout_core::unlink_entity(&mut world.tables.db, record, id)?;
            Ok(Value::Null)
        }
        "delete" => {
            let id = entity(world, names)?;
            layout_core::delete_entity(&mut world.tables.db, record, id)?;
            Ok(Value::Null)
        }
        "set_redraw_order" => {
            let mut pairs = Vec::new();
            for p in s.get("pairs").and_then(Value::as_array).into_iter().flatten() {
                let handle_of = |v: &Value| -> Res<String> {
                    let text = v.as_str().unwrap_or_default();
                    if text.starts_with('$') {
                        let id = resolve(world, names, text)?;
                        return world.tables.db.handle_of(id)?.ok_or(PyErr::Unsupported);
                    }
                    Ok(text.to_string())
                };
                pairs.push((handle_of(&p[0])?, handle_of(&p[1])?));
            }
            let World { tables, objects, .. } = world;
            layout_core::set_redraw_order(&mut tables.db, objects, record, pairs)?;
            Ok(Value::Null)
        }
        "get_redraw_order" => {
            let pairs = layout_core::get_redraw_order(&world.tables.db, record)?;
            Ok(json!(pairs))
        }
        "has_attdef" | "get_attdef" | "get_attdef_text" | "attdefs" => {
            let db = &world.tables.db;
            match op {
                "attdefs" => {
                    let mut out = Vec::new();
                    for id in blockref::attdefs(db, record) {
                        out.push(json!(db.handle_of(id)?));
                    }
                    Ok(Value::Array(out))
                }
                "has_attdef" => Ok(json!(blockref::get_attdef(db, record, &req(s, "tag")?)?.is_some())),
                "get_attdef" => match blockref::get_attdef(db, record, &req(s, "tag")?)? {
                    Some(found) => entity_view(&world.tables, found),
                    None => Ok(Value::Null),
                },
                _ => {
                    let default = opt(s, "default")?.unwrap_or(PyVal::Str(String::new()));
                    blockref::get_attdef_text(db, record, &req(s, "tag")?, &default)
                }
            }
        }
        "add_auto_blockref" => {
            let World { tables, blocks, .. } = world;
            let id = blockref::add_auto_blockref(tables, blocks, record, &req(s, "a")?, &req(s, "b")?, &string_values(s), &attribs_of(s)?)?;
            keep(world, names, id)
        }
        "delete_all" => {
            layout_core::delete_all_entities(&mut world.tables.db, record)?;
            Ok(Value::Null)
        }
        _ if op.starts_with("add_") => {
            let mut args = Args::default();
            for key in ["a", "b", "c", "d", "e"] {
                if let Some(v) = opt(s, key)? {
                    args.positional.push(v);
                }
            }
            args.height = opt(s, "height")?;
            args.rotation = opt(s, "rotation")?;
            args.close = opt(s, "close")?;
            let id = factories::add(&mut world.tables.db, &version, record, op, &args, &attribs_of(s)?)?;
            keep(world, names, id)
        }
        _ => Err(PyErr::Unsupported),
    }
}

fn run_case(case: &Value) -> Value {
    let init = &case["init"];
    let value = match new_world(str_of(init, "version"), str_of(init, "seed")) {
        Err(e) => json!({"error": e.to_string()}),
        Ok(world) => {
            let mut docs = Docs { a: world, names_a: Names::new(), b: None, names_b: Names::new(), moved: Vec::new(), queries: HashMap::new(), virtuals: HashMap::new() };
            let steps: Vec<Value> = case["steps"]
                .as_array()
                .expect("steps")
                .iter()
                .map(|s| {
                    let out = outcome(do_docs_step(&mut docs, s));
                    if let Some(b) = docs.b.as_mut() {
                        for id in std::mem::take(&mut b.tables.db.pending_objects) {
                            b.objects.add_object(id);
                        }
                    }
                    for id in std::mem::take(&mut docs.a.tables.db.pending_objects) {
                        docs.a.objects.add_object(id);
                    }
                    out
                })
                .collect();
            json!({"ok": {"steps": steps, "state": outcome(state(&docs.a))}})
        }
    };
    json!({"id": case["id"], "value": value})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: layout_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize"))
        .expect("write output");
}

// -- EntityQuery / groupby / VirtualLayout ------------------------------------

/// Name of an entity for reports: the smallest `$name` bound to it.
fn name_of(names: &Names, id: Id) -> Value {
    names.iter().filter(|(_, &v)| v == id).map(|(k, _)| k).min().map_or(Value::Null, |n| json!(n))
}

fn describe(docs: &Docs, id: Id) -> Value {
    let db = &docs.a.tables.db;
    let record = &db.records[id];
    let handle = if record.entity.alive { json!(db.handle_of(id).ok().flatten()) } else { json!("<dead>") };
    json!([record.entity.dxftype, handle, name_of(&docs.names_a, id)])
}

fn describe_all(docs: &Docs, ids: &[Id], sorted: bool) -> Value {
    let mut items: Vec<Value> = ids.iter().map(|&id| describe(docs, id)).collect();
    if sorted {
        items.sort_by_key(|v| v.to_string());
    }
    Value::Array(items)
}

fn query_named<'a>(docs: &'a Docs, s: &Value, key: &str) -> Res<&'a Query> {
    docs.queries.get(str_of(s, key)).ok_or(PyErr::KeyError)
}

fn store(docs: &mut Docs, s: &Value, query: Query) -> Res<Value> {
    let out = describe_all(docs, &query.entities, false);
    if let Some(name) = s.get("as").and_then(Value::as_str) {
        docs.queries.insert(name.to_string(), query);
    }
    Ok(out)
}

/// The entities of `src`: `{"layout": name}`, `{"vl": name}`, `{"refs": [..]}` or `{"q": name}`.
fn source(docs: &Docs, s: &Value) -> Res<Vec<Id>> {
    let src = s.get("src").ok_or(PyErr::Unsupported)?;
    if let Some(name) = src.get("layout") {
        let record = docs.a.tables.get(BLOCK_RECORD, &pyval(name)?)?[0];
        return Ok(layout_core::entities(&docs.a.tables.db, record));
    }
    if let Some(name) = src.get("vl").and_then(Value::as_str) {
        let space = docs.virtuals.get(name).ok_or(PyErr::KeyError)?;
        return Ok(space.iter().copied().filter(|&id| docs.a.tables.db.records[id].entity.alive).collect());
    }
    if let Some(name) = src.get("q").and_then(Value::as_str) {
        return Ok(docs.queries.get(name).ok_or(PyErr::KeyError)?.entities.clone());
    }
    let mut out = Vec::new();
    for r in src.get("refs").and_then(Value::as_array).ok_or(PyErr::Unsupported)? {
        out.push(resolve(&docs.a, &docs.names_a, r.as_str().unwrap_or_default())?);
    }
    Ok(out)
}

fn json_value(s: &Value, key: &str) -> Res<Value> {
    to_json(&req(s, key)?)
}

fn query_step(docs: &mut Docs, s: &Value) -> Option<Res<Value>> {
    let op = str_of(s, "op");
    if !(op.starts_with("q_") || op.starts_with("v_") || op == "q" || op == "destroy") {
        return None;
    }
    Some(query_op(docs, s, op))
}

fn query_op(docs: &mut Docs, s: &Value, op: &str) -> Res<Value> {
    match op {
        "destroy" => {
            let id = resolve(&docs.a, &docs.names_a, str_of(s, "handle"))?;
            docs.a.tables.db.destroy_tree(id);
            Ok(Value::Null)
        }
        "q" => {
            let entities = source(docs, s)?;
            let query_text = s.get("query").and_then(Value::as_str).unwrap_or("*");
            let found = query::build(&docs.a.tables.db, &entities, query_text)?;
            store(docs, s, Query::plain(found))
        }
        "q_get" => {
            let q = query_named(docs, s, "q")?;
            let out = query::supported(&docs.a.tables.db, q, str_of(s, "attr"))?;
            store(docs, s, out)
        }
        "q_cmp" => {
            let q = query_named(docs, s, "q")?;
            let cmp = Cmp::from_name(str_of(s, "cmp")).ok_or(PyErr::Unsupported)?;
            let value = json_value(s, "value")?;
            let out = query::select_by_operator(&docs.a.tables.db, q, &value, cmp, matches!(cmp, Cmp::Eq | Cmp::Ne))?;
            store(docs, s, out)
        }
        "q_match" => {
            let q = query_named(docs, s, "q")?;
            let out = query::match_pattern(&docs.a.tables.db, q, str_of(s, "pattern"))?;
            store(docs, s, out)
        }
        "q_ignore_case" => {
            let flag = s.get("value").and_then(Value::as_bool).unwrap_or(true);
            docs.queries.get_mut(str_of(s, "q")).ok_or(PyErr::KeyError)?.ignore_case = flag;
            Ok(Value::Null)
        }
        "q_setitem" | "q_delitem" => {
            let q = query_named(docs, s, "q")?.clone();
            let db = &mut docs.a.tables.db;
            if op == "q_delitem" {
                query::discard_attribute(db, &q, str_of(s, "key"))?;
            } else {
                query::set_attribute(db, &q, str_of(s, "key"), &json_value(s, "value")?)?;
            }
            Ok(Value::Null)
        }
        "q_set_op" => {
            let a = query_named(docs, s, "q")?;
            let b = query_named(docs, s, "other")?;
            let kind = SetOp::from_name(str_of(s, "kind")).ok_or(PyErr::Unsupported)?;
            let out = query::set_operation(a, b, kind);
            let described = describe_all(docs, &out.entities, true);
            if let Some(name) = s.get("as").and_then(Value::as_str) {
                docs.queries.insert(name.to_string(), out);
            }
            Ok(described)
        }
        "q_query" => {
            let q = query_named(docs, s, "q")?;
            let found = query::build(&docs.a.tables.db, &q.entities, str_of(s, "query"))?;
            store(docs, s, Query::plain(found))
        }
        "q_extend" | "q_remove" => {
            let q = query_named(docs, s, "q")?.clone();
            let query_text = s.get("query").and_then(Value::as_str).unwrap_or("*");
            let db = &docs.a.tables.db;
            let other = if op == "q_extend" {
                query::build(db, &source(docs, s)?, query_text)?
            } else {
                query::build(db, &q.entities, query_text)?
            };
            let kind = if op == "q_extend" { SetOp::Union } else { SetOp::Difference };
            let mut out = query::set_operation(&q, &Query::plain(other), kind);
            out.selected = q.selected.clone();
            out.ignore_case = q.ignore_case;
            docs.queries.insert(str_of(s, "q").to_string(), out.clone());
            Ok(describe_all(docs, &out.entities, true))
        }
        "q_purge" => {
            let mut q = query_named(docs, s, "q")?.clone();
            query::purge(&docs.a.tables.db, &mut q);
            docs.queries.insert(str_of(s, "q").to_string(), q);
            Ok(Value::Null)
        }
        "q_list" => {
            let q = query_named(docs, s, "q")?;
            let sorted = s.get("sorted").and_then(Value::as_bool).unwrap_or(false);
            Ok(describe_all(docs, &q.entities, sorted))
        }
        "q_len" => Ok(json!(query_named(docs, s, "q")?.entities.len())),
        "q_first" | "q_last" => {
            let q = query_named(docs, s, "q")?;
            let id = if op == "q_first" { q.entities.first() } else { q.entities.last() };
            Ok(id.map_or(Value::Null, |&id| describe(docs, id)))
        }
        "q_selected" => Ok(json!(query_named(docs, s, "q")?.selected)),
        "q_filter" => {
            let q = query_named(docs, s, "q")?;
            let dxftype = str_of(s, "dxftype");
            let db = &docs.a.tables.db;
            let found = q.entities.iter().copied().filter(|&id| db.records[id].entity.dxftype == dxftype).collect();
            store(docs, s, Query::plain(found))
        }
        "q_groupby" => {
            let entities = source(docs, s)?;
            let attrib = s.get("dxfattrib").and_then(Value::as_str).unwrap_or("");
            let names: Vec<String> = s
                .get("key")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(|v| v.as_str().unwrap_or_default().to_string()).collect())
                .unwrap_or_default();
            let key = s.get("key").map(|_| GroupKey::Tuple(&names));
            let groups = query::groupby(&docs.a.tables.db, &entities, attrib, key)?;
            Ok(Value::Array(
                groups.iter().map(|(k, ids)| json!([k.to_typed_json(), describe_all(docs, ids, false)])).collect(),
            ))
        }
        "v_new" => {
            docs.virtuals.insert(str_of(s, "name").to_string(), Vec::new());
            Ok(Value::Null)
        }
        _ => virtual_op(docs, s, op),
    }
}

fn virtual_op(docs: &mut Docs, s: &Value, op: &str) -> Res<Value> {
    let vl = str_of(s, "vl").to_string();
    if !docs.virtuals.contains_key(&vl) {
        return Err(PyErr::KeyError);
    }
    let db_alive = |docs: &Docs, id: Id| docs.a.tables.db.records[id].entity.alive;
    let bind_name = |docs: &mut Docs, id: Id| {
        if let Some(name) = s.get("as").and_then(Value::as_str) {
            docs.names_a.insert(name.to_string(), id);
        }
    };
    match op {
        "v_len" => Ok(json!(docs.virtuals[&vl].len())),
        "v_list" => {
            let ids: Vec<Id> = docs.virtuals[&vl].iter().copied().filter(|&id| db_alive(docs, id)).collect();
            Ok(describe_all(docs, &ids, false))
        }
        "v_new_entity" => {
            let id = query::new_virtual(&mut docs.a.tables.db, str_of(s, "type"), &attribs_of(s)?)?;
            docs.virtuals.get_mut(&vl).ok_or(PyErr::KeyError)?.push(id);
            bind_name(docs, id);
            entity_view(&docs.a.tables, id)
        }
        "v_add_entity" => {
            let id = resolve(&docs.a, &docs.names_a, str_of(s, "handle"))?;
            if !db_alive(docs, id) {
                return Err(PyErr::AssertionError);
            }
            docs.virtuals.get_mut(&vl).ok_or(PyErr::KeyError)?.push(id);
            Ok(Value::Null)
        }
        "v_delete" => {
            let id = resolve(&docs.a, &docs.names_a, str_of(s, "handle"))?;
            let space = docs.virtuals.get_mut(&vl).ok_or(PyErr::KeyError)?;
            let pos = space.iter().position(|&e| e == id).ok_or(PyErr::ValueError)?;
            space.remove(pos);
            Ok(Value::Null)
        }
        "v_delete_all" => {
            docs.virtuals.get_mut(&vl).ok_or(PyErr::KeyError)?.clear();
            Ok(Value::Null)
        }
        "v_purge" => {
            let alive: Vec<Id> = docs.virtuals[&vl].iter().copied().filter(|&id| db_alive(docs, id)).collect();
            docs.virtuals.insert(vl, alive);
            Ok(Value::Null)
        }
        "v_copy_all" | "v_move_all" => {
            let target = layout(&docs.a, s, "target")?;
            let mut space = docs.virtuals.remove(&vl).ok_or(PyErr::KeyError)?;
            let result = query::virtual_to_layout(&mut docs.a.tables.db, &mut space, target, op == "v_copy_all");
            docs.virtuals.insert(vl, space);
            result?;
            Ok(Value::Null)
        }
        _ if op.starts_with("v_add_") => {
            let mut args = Args::default();
            for key in ["a", "b", "c", "d", "e"] {
                if let Some(v) = opt(s, key)? {
                    args.positional.push(v);
                }
            }
            args.height = opt(s, "height")?;
            args.rotation = opt(s, "rotation")?;
            args.close = opt(s, "close")?;
            let factory_op = &op[2..];
            let id = factories::add_virtual(&mut docs.a.tables.db, "AC1032", factory_op, &args, &attribs_of(s)?)?;
            docs.virtuals.get_mut(&vl).ok_or(PyErr::KeyError)?.push(id);
            bind_name(docs, id);
            entity_view(&docs.a.tables, id)
        }
        _ => Err(PyErr::Unsupported),
    }
}
