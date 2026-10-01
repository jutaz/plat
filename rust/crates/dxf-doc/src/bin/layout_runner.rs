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
}

fn do_docs_step(docs: &mut Docs, s: &Value) -> Res<Value> {
    match str_of(s, "op") {
        "new_world_b" => {
            docs.b = Some(new_world(str_of(s, "version"), str_of(s, "seed"))?);
            return Ok(Value::Null);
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
            let mut docs = Docs { a: world, names_a: Names::new(), b: None, names_b: Names::new(), moved: Vec::new() };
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
