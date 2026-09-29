//! Fixture runner for the CLASSES section: builds a section from text,
//! entity texts or a corpus file, replays scripted steps and reports every
//! step plus the final state as `{ok: ...} | {error: ExcTypeName}`.
//!
//! Usage: classes_runner <input.json> <output.json>

use dxf_codec::structure::read_structure;
use dxf_codec::tagger::LoadError;
use dxf_codec::text::{compile_text_partial, CompiledItem};
use dxf_doc::classes::{ClassesSection, DocInfo, DxfClass, EntitySource};
use dxf_doc::pyval::{PyErr, PyVal};
use serde_json::{json, Value};
use std::fs;

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_else(|| panic!("case needs {key}"))
}

fn outcome(result: Result<Value, PyErr>) -> Value {
    match result {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e.to_string()}),
    }
}

fn doc_of(spec: &Value) -> Option<DocInfo> {
    if spec.is_null() {
        return None;
    }
    Some(DocInfo {
        dxfversion: str_of(spec, "version").to_string(),
        entity_types: spec
            .get("types")
            .and_then(Value::as_array)
            .map(|list| list.iter().map(|t| t.as_str().expect("type name").to_string()).collect())
            .unwrap_or_default(),
    })
}

/// `load_dxf_structure(internal_tag_compiler(text), ignore_missing_eof=True)`
/// and the entities of its CLASSES section.
fn entities_of_text(text: &str) -> Result<Option<Vec<Vec<CompiledItem>>>, PyErr> {
    let (items, error) = compile_text_partial(text);
    let stream = items
        .into_iter()
        .map(Ok)
        .chain(error.map(|e| {
            Err(match e {
                dxf_codec::text::CompileError::ValueError => LoadError::Value,
                dxf_codec::text::CompileError::IndexError => LoadError::Index,
                dxf_codec::text::CompileError::Hex => LoadError::Hex,
            })
        }));
    let sections = dxf_codec::structure::load_dxf_structure(stream, true)?;
    Ok(sections.into_iter().find(|(name, _)| name == "CLASSES").map(|(_, e)| e))
}

fn entities_of_file(path: &str) -> Result<Option<Vec<Vec<CompiledItem>>>, PyErr> {
    let data = fs::read(path).expect("read corpus file");
    let sections = read_structure(&data)?;
    Ok(sections.into_iter().find(|(name, _)| name == "CLASSES").map(|(_, e)| e))
}

fn build(spec: &Value) -> Result<ClassesSection, PyErr> {
    let doc = doc_of(spec.get("doc").unwrap_or(&Value::Null));
    let entities = match str_of(spec, "kind") {
        "new" => None,
        "text" => entities_of_text(str_of(spec, "text"))?,
        "file" => entities_of_file(str_of(spec, "path"))?,
        "entities" => {
            let sources = spec["entities"]
                .as_array()
                .expect("entities")
                .iter()
                .map(|t| EntitySource::Text(t.as_str().expect("entity text").to_string()));
            return ClassesSection::load(doc, sources);
        }
        other => panic!("unknown init kind {other}"),
    };
    match entities {
        None => Ok(ClassesSection::new(doc)),
        Some(list) => ClassesSection::load(doc, list.into_iter().map(EntitySource::Items)),
    }
}

fn attrs_json(class: &DxfClass) -> Value {
    Value::Array(class.existing().map(|(name, value)| json!([name, value.to_typed_json()])).collect())
}

fn keys_json(section: &ClassesSection) -> Value {
    let typed = |s: &Option<String>| match s {
        Some(s) => PyVal::Str(s.clone()).to_typed_json(),
        None => PyVal::None.to_typed_json(),
    };
    Value::Array(section.classes.iter().map(|((a, b), _)| json!([typed(a), typed(b)])).collect())
}

fn classes_json(section: &ClassesSection) -> Value {
    Value::Array(section.iter().map(attrs_json).collect())
}

fn class_from(pairs: &Value) -> Result<DxfClass, PyErr> {
    let attribs: Vec<(String, PyVal)> = pairs
        .as_array()
        .expect("attrib pairs")
        .iter()
        .map(|p| Ok((p[0].as_str().expect("attrib name").to_string(), PyVal::from_json(&p[1])?)))
        .collect::<Result<_, PyErr>>()?;
    DxfClass::from_attribs(&attribs)
}

fn step(section: &mut ClassesSection, s: &Value) -> Value {
    let result: Result<Value, PyErr> = (|| {
        Ok(match str_of(s, "op") {
            "len" => json!(section.classes.len()),
            "keys" => keys_json(section),
            "classes" => classes_json(section),
            "get" => attrs_json(section.get(str_of(s, "name"))?),
            "add_class" => {
                section.add_class(str_of(s, "name"));
                Value::Null
            }
            "add_required" => {
                section.add_required_classes(str_of(s, "version"));
                Value::Null
            }
            "register" => {
                let classes = s["classes"]
                    .as_array()
                    .expect("classes")
                    .iter()
                    .map(class_from)
                    .collect::<Result<Vec<_>, _>>()?;
                section.register(classes);
                Value::Null
            }
            "register_single" => {
                section.register([class_from(&s["attrs"])?]);
                Value::Null
            }
            "register_none" => Value::Null,
            "export" => json!(section.export_dxf(str_of(s, "version"))?),
            "update_counters" => {
                section.update_instance_counters()?;
                Value::Null
            }
            other => panic!("unknown op {other}"),
        })
    })();
    outcome(result)
}

fn run_case(case: &Value) -> Value {
    let id = case["id"].clone();
    let value = match build(&case["init"]) {
        Err(e) => json!({"error": e.to_string()}),
        Ok(mut section) => {
            let steps: Vec<Value> = case["steps"]
                .as_array()
                .map(|list| list.iter().map(|s| step(&mut section, s)).collect())
                .unwrap_or_default();
            json!({"ok": {"steps": steps, "state": {
                "keys": keys_json(&section),
                "classes": classes_json(&section),
            }}})
        }
    };
    json!({"id": id, "value": value})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: classes_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize"))
        .expect("write output");
}
