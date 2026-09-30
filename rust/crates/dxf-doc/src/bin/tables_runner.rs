//! Fixture runner for the TABLES section: builds a section against a
//! stand-in entity database from text, entity texts or a corpus file,
//! replays scripted steps and reports every step plus the final state as
//! `{ok: ...} | {error: ExcTypeName}`.
//!
//! Usage: tables_runner <input.json> <output.json>

use dxf_codec::structure::read_structure;
use dxf_codec::tagger::LoadError;
use dxf_codec::text::{compile_text, compile_text_partial, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_doc::entitydb::{EntityDb, Id, Res};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tabledefs::{index_of, ORDER};
use dxf_doc::view;
use dxf_doc::tables::{load_record, TablesSection, LAYER, LTYPE, STYLE, VPORT};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;

const STATE_ORDER: [&str; 9] =
    ["LAYER", "LTYPE", "APPID", "DIMSTYLE", "STYLE", "UCS", "VIEW", "VPORT", "BLOCK_RECORD"];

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

fn bind_all(version: &str, db: &mut EntityDb, tags: &[XTags]) -> Res<Vec<Id>> {
    let mut ids = Vec::new();
    for t in tags {
        let record = load_record(version, t)?;
        let id = db.push(record);
        db.add(id)?;
        ids.push(id);
    }
    Ok(ids)
}

fn tables_of_text(text: &str) -> Res<Option<Vec<Vec<CompiledItem>>>> {
    let (items, error) = compile_text_partial(text);
    let stream = items.into_iter().map(Ok).chain(error.map(|e| {
        Err(match e {
            dxf_codec::text::CompileError::ValueError => LoadError::Value,
            dxf_codec::text::CompileError::IndexError => LoadError::Index,
            dxf_codec::text::CompileError::Hex => LoadError::Hex,
        })
    }));
    let sections = dxf_codec::structure::load_dxf_structure(stream, true)?;
    Ok(sections.into_iter().rev().find(|(name, _)| name == "TABLES").map(|(_, e)| e))
}

fn tables_of_file(path: &str) -> Res<Option<Vec<Vec<CompiledItem>>>> {
    let data = fs::read(path).expect("read corpus file");
    let sections = read_structure(&data)?;
    Ok(sections.into_iter().rev().find(|(name, _)| name == "TABLES").map(|(_, e)| e))
}

fn build(spec: &Value) -> Res<TablesSection> {
    let version = str_of(spec, "version");
    let mut db = EntityDb::new(str_of(spec, "seed"))?;
    let raw = match str_of(spec, "kind") {
        "new" => return TablesSection::new(version, db, None),
        "entities" => {
            let mut sources = Vec::new();
            for text in spec["entities"].as_array().expect("entities") {
                sources.push(compile_text(text.as_str().expect("entity text"))?);
            }
            Some(sources)
        }
        "text" => tables_of_text(str_of(spec, "text"))?,
        "file" => tables_of_file(str_of(spec, "path"))?,
        other => panic!("unknown init kind {other}"),
    };
    let Some(raw) = raw else {
        return TablesSection::new(version, db, None);
    };
    let tags = split_all(raw)?;
    let ids = bind_all(version, &mut db, &tags)?;
    TablesSection::new(version, db, Some(ids))
}

// -- views --------------------------------------------------------------------

fn view(section: &TablesSection, id: Id) -> Res<Value> {
    view::view(&section.db, id)
}

fn views(section: &TablesSection, ids: &[Id]) -> Res<Value> {
    Ok(Value::Array(ids.iter().map(|&id| view(section, id)).collect::<Res<Vec<_>>>()?))
}

fn keys(section: &TablesSection, idx: usize) -> Value {
    Value::Array(section.tables[idx].entries.iter().map(|(k, _)| json!(k)).collect())
}

fn table_view(section: &TablesSection, idx: usize) -> Res<Value> {
    let head = view(section, section.tables[idx].head.expect("head"))?;
    let entries = views(section, &section.iter_entries(idx))?;
    let mut shx = Vec::new();
    for (key, &id) in section.tables[idx].shx.iter() {
        shx.push(json!([key, view(section, id)?]));
    }
    Ok(json!({"head": head, "keys": keys(section, idx), "entries": entries, "shx": shx}))
}

fn state(section: &TablesSection) -> Res<Value> {
    let mut tables = serde_json::Map::new();
    for name in STATE_ORDER {
        tables.insert(name.to_string(), table_view(section, index_of(name).expect("table"))?);
    }
    let db: Vec<Value> = section
        .db
        .items()
        .map(|(handle, id)| json!([handle, section.db.records[id].entity.dxftype]))
        .collect();
    Ok(json!({"tables": tables, "db": db, "seed": section.db.seed_str()}))
}

// -- steps --------------------------------------------------------------------

fn digest(text: &str) -> Value {
    let hash = Sha256::digest(text.as_bytes());
    json!([text.chars().count(), format!("{hash:x}")])
}

fn do_step(section: &mut TablesSection, s: &Value) -> Res<Value> {
    let op = str_of(s, "op");
    match op {
        "create_handles" => {
            section.create_table_handles()?;
            return Ok(Value::Null);
        }
        "export" => return Ok(json!(section.export(str_of(s, "version"))?)),
        "digest" => return Ok(digest(&section.export(str_of(s, "version"))?)),
        _ => {}
    }
    let idx = index_of(str_of(s, "table")).expect("table name");
    let name = opt(s, "name")?.unwrap_or(PyVal::None);
    let attribs = pairs(s.get("attribs"))?;
    let dxfattribs = pairs(s.get("dxfattribs"))?;
    match op {
        "export_table" => Ok(json!(section.export_table(idx, str_of(s, "version"))?)),
        "len" => Ok(json!(section.len(idx))),
        "keys" => Ok(keys(section, idx)),
        "head" => view(section, section.tables[idx].head.expect("head")),
        "has" => Ok(json!(section.has(idx, &name)?)),
        "get" => {
            let ids = section.get(idx, &name)?;
            if idx == VPORT {
                views(section, &ids)
            } else {
                view(section, ids[0])
            }
        }
        "handle_of" => Ok(section.handle_of(idx, &name)?.to_typed_json()),
        "by_handle" => {
            let handle = pyval(&s["handle"])?;
            match section.by_handle(idx, &handle)? {
                Some(id) => view(section, id),
                None => Ok(Value::Null),
            }
        }
        "new" => {
            let id = section.new_op(idx, &name, attribs)?;
            view(section, id)
        }
        "add_layer" | "add" if idx == LAYER => {
            let id = section.add_layer(
                &name,
                opt(s, "color")?,
                opt(s, "linetype")?,
                opt(s, "lineweight")?,
                opt(s, "plot")?,
                opt(s, "true_color")?,
                dxfattribs,
            )?;
            view(section, id)
        }
        "add_ltype" if idx == LTYPE => {
            let pattern = pyval(&s["pattern"])?;
            let id = section.add_ltype(&name, pattern, opt(s, "description")?, dxfattribs)?;
            view(section, id)
        }
        "add_style" if idx == STYLE => {
            let font = pyval(&s["font"])?;
            let id = section.add_style(&name, &font, dxfattribs)?;
            view(section, id)
        }
        "add" if idx == LTYPE || idx == STYLE => Err(PyErr::TypeError),
        "add" => {
            let id = section.add_generic(idx, &name, dxfattribs)?;
            view(section, id)
        }
        "add_shx" | "get_shx" | "find_shx" | "discard_shx" if idx != STYLE => Err(PyErr::AttributeError),
        "add_shx" => {
            let id = section.add_shx(&name, dxfattribs)?;
            view(section, id)
        }
        "get_shx" => {
            let id = section.get_shx(&name)?;
            view(section, id)
        }
        "find_shx" => match section.find_shx(&name)? {
            Some(id) => view(section, id),
            None => Ok(Value::Null),
        },
        "discard_shx" => {
            section.discard_shx(&name)?;
            Ok(Value::Null)
        }
        "remove" => {
            section.remove(idx, &name)?;
            Ok(Value::Null)
        }
        "discard" => {
            section.discard(idx, &name)?;
            Ok(Value::Null)
        }
        "duplicate" => {
            let new_name = pyval(&s["new_name"])?;
            let id = section.duplicate(idx, &name, &new_name)?;
            view(section, id)
        }
        "get_config" if idx == VPORT => {
            let ids = section.get(idx, &name)?;
            views(section, &ids)
        }
        "get_config" => Err(PyErr::AttributeError),
        _ => Err(PyErr::Unsupported),
    }
}

fn run_case(case: &Value) -> Value {
    let value = match build(&case["init"]) {
        Err(e) => json!({"error": e.to_string()}),
        Ok(mut section) => {
            let steps: Vec<Value> = case["steps"]
                .as_array()
                .expect("steps")
                .iter()
                .map(|s| outcome(do_step(&mut section, s)))
                .collect();
            json!({"ok": {"steps": steps, "state": outcome(state(&section))}})
        }
    };
    json!({"id": case["id"], "value": value})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: tables_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let _ = ORDER;
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize"))
        .expect("write output");
}
