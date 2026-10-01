//! Fixture runner for the layout core: replays an op-script against the
//! stand-in drawing (TABLES, BLOCKS, ENTITIES) and reports every step plus the
//! final state as `{ok: ...} | {error: ExcTypeName}`.
//!
//! Entities are addressed by reference: `$name` (bound by an `as` key of a
//! creating step), `$name#k` (k-th sub-entity), `$name#s` (SEQEND),
//! `@record` (a BLOCK_RECORD) or a plain handle. Layouts are BLOCK_RECORD names.
//!
//! Usage: layout_runner <input.json> <output.json>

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
        "attribs_follow" | "has_attrib" | "add_attrib" | "delete_attrib" | "delete_all_attribs" => {
            let id = entity(world, names)?;
            let db = &mut world.tables.db;
            return match op {
                "attribs_follow" => Ok(json!(factories::attribs_follow(db, id)?)),
                "has_attrib" => Ok(json!(factories::has_attrib(db, id, &req(s, "tag")?)?)),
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
        Ok(mut world) => {
            let mut names = Names::new();
            let steps: Vec<Value> = case["steps"]
                .as_array()
                .expect("steps")
                .iter()
                .map(|s| outcome(do_step(&mut world, &mut names, s)))
                .collect();
            json!({"ok": {"steps": steps, "state": outcome(state(&world))}})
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
