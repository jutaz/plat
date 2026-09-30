//! Fixture runner for the BLOCKS section: builds TABLES + BLOCKS against a
//! stand-in entity database from text, entity texts or a corpus file,
//! replays scripted steps and reports every step plus the final state as
//! `{ok: ...} | {error: ExcTypeName}`.
//!
//! Usage: blocks_runner <input.json> <output.json>

use dxf_codec::structure::read_structure;
use dxf_codec::tagger::LoadError;
use dxf_codec::text::{compile_text, compile_text_partial, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_doc::blocks::BlocksSection;
use dxf_doc::entities::{bind, load_any};
use dxf_doc::entity_section::EntitySection;
use dxf_doc::objects::{bind_object, load_object, object_view, ObjectsSection};
use dxf_doc::entitydb::{EntityDb, Id, Res};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{load_record, TablesSection, BLOCK_RECORD};
use dxf_doc::view::{self, typed_json};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;

type Sections = Vec<(String, Vec<Vec<CompiledItem>>)>;

struct World {
    tables: TablesSection,
    blocks: BlocksSection,
    entities: EntitySection,
    objects: ObjectsSection,
}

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

fn pairs(v: Option<&Value>) -> Res<Vec<(String, PyVal)>> {
    let Some(Value::Object(map)) = v else {
        return Ok(Vec::new());
    };
    map.iter().map(|(k, v)| Ok((k.clone(), pyval(v)?))).collect()
}

fn opt(step: &Value, key: &str) -> Res<Option<PyVal>> {
    step.get(key).map(pyval).transpose()
}

// -- building -----------------------------------------------------------------

fn split_all(sources: Vec<Vec<CompiledItem>>) -> Res<Vec<XTags>> {
    sources.into_iter().map(|items| Ok(XTags::split(items)?)).collect()
}

fn sections_of_text(text: &str) -> Res<Sections> {
    let (items, error) = compile_text_partial(text);
    let stream = items.into_iter().map(Ok).chain(error.map(|e| {
        Err(match e {
            dxf_codec::text::CompileError::ValueError => LoadError::Value,
            dxf_codec::text::CompileError::IndexError => LoadError::Index,
            dxf_codec::text::CompileError::Hex => LoadError::Hex,
        })
    }));
    Ok(dxf_codec::structure::load_dxf_structure(stream, true)?)
}

fn sections_of_file(path: &str) -> Res<Sections> {
    let data = fs::read(path).expect("read corpus file");
    Ok(read_structure(&data)?)
}

fn section(sections: &Sections, name: &str) -> Option<Vec<Vec<CompiledItem>>> {
    sections.iter().rev().find(|(n, _)| n == name).map(|(_, e)| e.clone())
}

fn bind_tables(version: &str, db: &mut EntityDb, raw: Vec<Vec<CompiledItem>>) -> Res<Vec<Id>> {
    let mut ids = Vec::new();
    for t in &split_all(raw)? {
        let record = load_record(version, t)?;
        let id = db.push(record);
        db.add(id)?;
        ids.push(id);
    }
    Ok(ids)
}

fn bind_blocks(version: &str, db: &mut EntityDb, raw: Vec<Vec<CompiledItem>>) -> Res<Vec<Id>> {
    let mut ids = Vec::new();
    for t in &split_all(raw)? {
        let record = load_any(version, t)?;
        let id = db.push(record);
        bind(db, id)?;
        ids.push(id);
    }
    Ok(ids)
}

/// `Drawing._create_required_block_records`.
fn create_required(tables: &mut TablesSection) -> Res<()> {
    for name in ["*Model_Space", "*Paper_Space"] {
        let key = PyVal::Str(name.to_string());
        if !tables.has(BLOCK_RECORD, &key)? {
            tables.new_op(BLOCK_RECORD, &key, Vec::new())?;
        }
    }
    Ok(())
}

fn bind_objects(version: &str, db: &mut EntityDb, raw: Vec<Vec<CompiledItem>>) -> Res<Vec<Id>> {
    let mut ids = Vec::new();
    for t in &split_all(raw)? {
        let record = load_object(version, t)?;
        let id = db.push(record);
        bind_object(db, id)?;
        ids.push(id);
    }
    Ok(ids)
}

fn texts(v: &Value) -> Res<Option<Vec<Vec<CompiledItem>>>> {
    let Some(list) = v.as_array() else {
        return Ok(None);
    };
    let mut out = Vec::new();
    for text in list {
        out.push(compile_text(text.as_str().expect("entity text"))?);
    }
    Ok(Some(out))
}

fn build(spec: &Value) -> Res<World> {
    let version = str_of(spec, "version");
    let mut db = EntityDb::new(str_of(spec, "seed"))?;
    let kind = str_of(spec, "kind");
    let (raw_tables, raw_blocks, raw_entities, raw_objects) = match kind {
        "new" => (None, None, None, None),
        "entities" => (texts(&spec["tables"])?, texts(&spec["blocks"])?, texts(&spec["entities"])?, texts(&spec["objects"])?),
        "text" | "file" => {
            let sections = if kind == "text" {
                sections_of_text(str_of(spec, "text"))?
            } else {
                sections_of_file(str_of(spec, "path"))?
            };
            (
                section(&sections, "TABLES"),
                section(&sections, "BLOCKS"),
                section(&sections, "ENTITIES").filter(|_| spec["load_entities"].as_bool() == Some(true)),
                section(&sections, "OBJECTS").filter(|_| spec["load_objects"].as_bool() == Some(true)),
            )
        }
        other => panic!("unknown init kind {other}"),
    };
    let table_ids = raw_tables.map(|raw| bind_tables(version, &mut db, raw)).transpose()?;
    let entity_ids = raw_entities.map(|raw| bind_blocks(version, &mut db, raw)).transpose()?;
    let block_ids = raw_blocks.map(|raw| bind_blocks(version, &mut db, raw)).transpose()?;
    let object_ids = raw_objects.map(|raw| bind_objects(version, &mut db, raw)).transpose()?;
    let mut objects = ObjectsSection::new(&db, object_ids)?;
    if spec["resolve_xdicts"].as_bool() == Some(true) {
        db.resolve_xdicts();
    }
    let mut tables = TablesSection::new(version, db, table_ids)?;
    create_required(&mut tables)?;
    let blocks = BlocksSection::new(&mut tables, block_ids)?;
    let entities = EntitySection::new(&mut tables, entity_ids)?;
    if spec["setup_objects"].as_bool() == Some(true) {
        let root = objects.rootdict(&mut tables.db)?;
        objects.setup_object_management_tables(&mut tables.db, root)?;
    }
    Ok(World { tables, blocks, entities, objects })
}

// -- views --------------------------------------------------------------------

fn alive_view(tables: &TablesSection, id: Option<Id>) -> Res<Value> {
    match id {
        Some(id) if tables.db.records[id].entity.alive => view::view(&tables.db, id),
        _ => Ok(Value::Null),
    }
}

fn entity_view(tables: &TablesSection, id: Id) -> Res<Value> {
    let mut out = view::view(&tables.db, id)?;
    let extra = &tables.db.records[id].extra;
    match tables.db.records[id].entity.dxftype.as_str() {
        "LWPOLYLINE" => out["lwpoints"] = json!(extra.lw),
        "IMAGE" | "WIPEOUT" | "PDFUNDERLAY" | "DWFUNDERLAY" | "DGNUNDERLAY" | "PDFREFERENCE" => out["boundary"] = json!(extra.boundary),
        "SPLINE" | "HELIX" => {
            let data = extra.spline.clone().unwrap_or_default();
            out["spline"] = json!({
                "fit": data.fit_points, "control": data.control_points,
                "knots": data.knots, "weights": data.weights,
            });
        }
        "BODY" | "REGION" | "3DSOLID" | "SURFACE" => out["sat"] = json!(extra.sat),
        "EXTRUDEDSURFACE" | "LOFTEDSURFACE" | "REVOLVEDSURFACE" | "SWEPTSURFACE" => {
            out["sat"] = json!(extra.sat);
            out["matrices"] = json!(extra.matrices);
        }
        "OLE2FRAME" | "ACAD_PROXY_ENTITY" => {
            out["raw"] = match &extra.raw {
                Some(tags) => json!(tags.iter().map(dxf_codec::text::CompiledItem::to_json).collect::<Vec<_>>()),
                None => Value::Null,
            };
        }
        "MLINE" => {
            out["mline"] = json!(extra.mline.iter().map(|v| json!({
                "location": v.location, "direction": v.line_direction, "miter": v.miter_direction,
                "line": v.line_params, "fill": v.fill_params,
            })).collect::<Vec<_>>());
        }
        "MULTILEADER" | "MLEADER" => {
            if let Some(m) = &extra.mleader {
                out["mleader"] = json!({
                    "heads": m.arrow_heads.iter().map(|(i, h)| json!([i, h])).collect::<Vec<_>>(),
                    "attribs": m.attribs.iter().map(|a| json!([a.handle, a.index, a.width, a.text])).collect::<Vec<_>>(),
                    "leaders": m.context.leaders.len(),
                    "lines": m.context.leaders.iter().map(|d| d.lines.len()).collect::<Vec<_>>(),
                    "mtext": m.context.mtext.is_some(),
                    "block": m.context.block.is_some(),
                });
            }
        }
        "LEADER" => out["vertices"] = json!(extra.vertices),
        "MESH" => {
            let data = extra.mesh.clone().unwrap_or_default();
            out["mesh"] = json!({
                "vertices": data.vertices, "faces": data.faces, "edges": data.edges,
                "creases": data.creases.iter().map(|c| f64::from(*c)).collect::<Vec<_>>(),
            });
        }
        "ACAD_TABLE" => {
            if let (Value::Object(map), Value::Object(more)) = (&mut out, object_view(&tables.db, id)) {
                map.extend(more);
            }
        }
        "MTEXT" => out["text"] = json!(extra.text.as_deref().unwrap_or("")),
        "VIEWPORT" => out["frozen_layers"] = json!(extra.frozen),
        "HATCH" | "MPOLYGON" => out["hatch"] = extra.hatch.as_ref().map_or(Value::Null, |h| h.to_json()),
        "ATTRIB" | "ATTDEF" => {
            out["xrecord"] = match &extra.xrecord {
                Some(tags) => json!(tags.iter().map(dxf_codec::text::CompiledItem::to_json).collect::<Vec<_>>()),
                None => Value::Null,
            };
            out["embedded"] = match &extra.embedded {
                Some(e) => json!({"attribs": view::attribs_view(&e.ns), "text": e.text}),
                None => Value::Null,
            };
        }
        _ => {}
    }
    if matches!(tables.db.records[id].entity.dxftype.as_str(), "INSERT" | "POLYLINE") {
        let mut subs = Vec::new();
        for &sub in &extra.subs {
            if tables.db.records[sub].entity.alive {
                subs.push(entity_view(tables, sub)?);
            }
        }
        out["subs"] = Value::Array(subs);
        out["seqend"] = alive_view(tables, extra.seqend)?;
    }
    Ok(out)
}

fn object_entity_view(tables: &TablesSection, id: Id) -> Res<Value> {
    let mut out = view::view(&tables.db, id)?;
    if let (Value::Object(map), Value::Object(more)) = (&mut out, object_view(&tables.db, id)) {
        map.extend(more);
    }
    Ok(out)
}

fn layout_view(tables: &TablesSection, record: Id) -> Res<Value> {
    let extra = &tables.db.records[record].extra;
    let mut space = Vec::new();
    for &id in &extra.space {
        if tables.db.records[id].entity.alive {
            space.push(entity_view(tables, id)?);
        }
    }
    Ok(json!({
        "record": view::view(&tables.db, record)?,
        "block": alive_view(tables, extra.block)?,
        "endblk": alive_view(tables, extra.endblk)?,
        "layout": extra.has_layout,
        "space": space,
    }))
}

fn state(world: &World) -> Res<Value> {
    let tables = &world.tables;
    let mut records = Vec::new();
    for id in tables.iter_entries(BLOCK_RECORD) {
        records.push(layout_view(tables, id)?);
    }
    let keys: Vec<Value> = tables.tables[BLOCK_RECORD].entries.iter().map(|(k, _)| json!(k)).collect();
    let db: Vec<Value> =
        tables.db.items().map(|(handle, id)| json!([handle, tables.db.records[id].entity.dxftype])).collect();
    Ok(json!({
        "records": records,
        "keys": keys,
        "db": db,
        "seed": tables.db.seed_str(),
        "counter": world.blocks.counter(),
    }))
}

// -- steps --------------------------------------------------------------------

fn export_text(world: &mut World, version: &str) -> Res<String> {
    let mut out = String::new();
    world.blocks.export_dxf(&mut world.tables, version, &mut out)?;
    Ok(out)
}

fn digest(text: &str) -> Value {
    let hash = Sha256::digest(text.as_bytes());
    json!([text.chars().count(), format!("{hash:x}")])
}

fn handle_name(tables: &TablesSection, id: Id) -> Res<Value> {
    let ns = &tables.db.alive(id)?.entity.ns;
    let handle = ns.attr("handle").map_err(dxf_doc::entitydb::ns_err)?;
    let name = ns.attr("name").map_err(dxf_doc::entitydb::ns_err)?;
    Ok(json!([typed_json(&handle), typed_json(&name)]))
}

fn base_point(s: &Value) -> Res<PyVal> {
    Ok(opt(s, "base_point")?.unwrap_or_else(|| PyVal::List(vec![PyVal::Float(0.0), PyVal::Float(0.0), PyVal::Float(0.0)])))
}

fn do_step(world: &mut World, s: &Value) -> Res<Value> {
    let op = str_of(s, "op");
    let name = opt(s, "name")?.unwrap_or(PyVal::None);
    match op {
        "export" => return Ok(json!(export_text(world, str_of(s, "version"))?)),
        "digest" => return Ok(digest(&export_text(world, str_of(s, "version"))?)),
        "state" => return state(world),
        "entities_export" | "entities_digest" => {
            let mut out = String::new();
            world.entities.export_dxf(&mut world.tables, str_of(s, "version"), &mut out)?;
            return Ok(if op == "entities_export" { json!(out) } else { digest(&out) });
        }
        "objects_export" | "objects_digest" => {
            let mut out = String::new();
            world.objects.export_dxf(&mut world.tables.db, str_of(s, "version"), &mut out)?;
            return Ok(if op == "objects_export" { json!(out) } else { digest(&out) });
        }
        "objects_len" => return Ok(json!(world.objects.len())),
        "objects_state" => {
            let mut views = Vec::new();
            for &id in world.objects.ids() {
                if world.tables.db.records[id].entity.alive {
                    views.push(object_entity_view(&world.tables, id)?);
                }
            }
            return Ok(Value::Array(views));
        }
        "entities_len" => return Ok(json!(world.entities.len(&world.tables))),
        _ => {}
    }
    let World { tables, blocks, .. } = world;
    match op {
        "len" => Ok(json!(blocks.len(tables))),
        "block_names" => Ok(json!(blocks.block_names(tables))),
        "contains" => Ok(json!(blocks.contains(tables, &name)?)),
        "getitem" | "get" => {
            let found = if op == "getitem" { blocks.getitem(tables, &name)? } else { blocks.get(tables, &name)? };
            match found {
                Some(record) => handle_name(tables, record),
                None => Ok(Value::Null),
            }
        }
        "new" => {
            let attribs = pairs(s.get("dxfattribs"))?;
            let record = blocks.new_block(tables, &name, &base_point(s)?, attribs)?;
            layout_view(tables, record)
        }
        "new_anonymous" => {
            let record = blocks.new_anonymous_block(tables, str_of(s, "type_char"), &base_point(s)?)?;
            layout_view(tables, record)
        }
        "anonymous_name" => Ok(json!(blocks.anonymous_block_name(tables, str_of(s, "type_char"))?)),
        "rename" => {
            let new_name = opt(s, "new_name")?.unwrap_or(PyVal::None);
            blocks.rename_block(tables, &name, &new_name)?;
            Ok(Value::Null)
        }
        "delete" => {
            blocks.delitem(tables, &name)?;
            Ok(Value::Null)
        }
        _ => Err(PyErr::Unsupported),
    }
}

fn run_case(case: &Value) -> Value {
    let value = match build(&case["init"]) {
        Err(e) => json!({"error": e.to_string()}),
        Ok(mut world) => {
            let steps: Vec<Value> =
                case["steps"].as_array().expect("steps").iter().map(|s| outcome(do_step(&mut world, s))).collect();
            json!({"ok": {"steps": steps, "state": outcome(state(&world))}})
        }
    };
    json!({"id": case["id"], "value": value})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: blocks_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize"))
        .expect("write output");
}
