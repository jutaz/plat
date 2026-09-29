//! Fixture runner for the HEADER section: replays a scripted sequence of
//! `HeaderSection`/`CustomVars` operations and reports every step plus the
//! final state as `{ok: ...} | {error: ExcTypeName}`.
//!
//! Usage: header_runner <input.json> <output.json>

use dxf_codec::text::compile_text;
use dxf_doc::header::{header_validator_count, HeaderSection};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::table::version_specific_group_code;
use serde_json::{json, Value};
use std::fs;

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_else(|| panic!("case needs {key}"))
}

fn val_of(v: &Value, key: &str) -> Result<PyVal, PyErr> {
    PyVal::from_json(v.get(key).unwrap_or(&Value::Null))
}

fn outcome(result: Result<Value, PyErr>) -> Value {
    match result {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e.to_string()}),
    }
}

fn compile(text: &str) -> Result<Vec<dxf_codec::text::CompiledItem>, PyErr> {
    compile_text(text).map_err(|e| match e {
        dxf_codec::text::CompileError::ValueError => PyErr::ValueError,
        dxf_codec::text::CompileError::IndexError => PyErr::IndexError,
        // binascii.Error prints as "Error"
        dxf_codec::text::CompileError::Hex => PyErr::Unsupported,
    })
}

fn init(spec: &Value) -> Result<HeaderSection, PyErr> {
    match str_of(spec, "kind") {
        "text" => {
            let items = compile(str_of(spec, "text"))?;
            HeaderSection::load(Some(&items))
        }
        "new" => Ok(HeaderSection::new(str_of(spec, "version"))),
        "none" => HeaderSection::load(None),
        other => panic!("unknown init kind {other}"),
    }
}

fn state(header: &HeaderSection) -> Value {
    let vars: Vec<Value> = header
        .vars()
        .iter()
        .map(|(name, var)| json!([name, var.code, var.value.to_typed_json()]))
        .collect();
    let custom: Vec<Value> = header
        .custom_vars
        .properties
        .iter()
        .map(|(tag, value)| json!([tag.to_typed_json(), value.to_typed_json()]))
        .collect();
    json!({"vars": vars, "custom": custom})
}

fn step(header: &mut HeaderSection, s: &Value) -> Value {
    let result: Result<Value, PyErr> = (|| {
        Ok(match str_of(s, "op") {
            "get_item" => header.get_item(str_of(s, "key"))?.to_typed_json(),
            "get" => header.get(str_of(s, "key"), val_of(s, "default")?).to_typed_json(),
            "set_item" => {
                header.set_item(str_of(s, "key"), &val_of(s, "value")?)?;
                Value::Null
            }
            "del_item" => {
                header.del_item(str_of(s, "key"))?;
                Value::Null
            }
            "contains" => json!(header.contains(str_of(s, "key"))),
            "len" => json!(header.len()),
            "varnames" => json!(header.varnames()),
            "var_string" => json!(header.var_string(str_of(s, "key"))?),
            "reset_wcs" => {
                header.reset_wcs()?;
                Value::Null
            }
            "export" => {
                let handles = s.get("write_handles").and_then(Value::as_bool).unwrap_or(true);
                json!(header.export_dxf(str_of(s, "version"), handles)?)
            }
            "group_code" => json!(version_specific_group_code(str_of(s, "name"), str_of(s, "version"))?),
            "validator" => json!(header_validator_count(&compile(str_of(s, "text"))?)?),
            "cv_len" => json!(header.custom_vars.properties.len()),
            "cv_append" => {
                header.custom_vars.append(val_of(s, "tag")?, &val_of(s, "value")?);
                Value::Null
            }
            "cv_get" => {
                let tag = val_of(s, "tag")?;
                match header.custom_vars.get(&tag) {
                    Some(v) => v.to_typed_json(),
                    None => val_of(s, "default")?.to_typed_json(),
                }
            }
            "cv_has" => json!(header.custom_vars.has_tag(&val_of(s, "tag")?)),
            "cv_remove" => {
                let all = s.get("all").and_then(Value::as_bool).unwrap_or(false);
                header.custom_vars.remove(&val_of(s, "tag")?, all)?;
                Value::Null
            }
            "cv_replace" => {
                header.custom_vars.replace(&val_of(s, "tag")?, val_of(s, "value")?)?;
                Value::Null
            }
            "cv_clear" => {
                header.custom_vars.properties.clear();
                Value::Null
            }
            other => panic!("unknown op {other}"),
        })
    })();
    outcome(result)
}

fn run_case(case: &Value) -> Value {
    let id = case["id"].clone();
    let value = match init(&case["init"]) {
        Err(e) => json!({"error": e.to_string()}),
        Ok(mut header) => {
            let steps: Vec<Value> = case["steps"]
                .as_array()
                .map(|list| list.iter().map(|s| step(&mut header, s)).collect())
                .unwrap_or_default();
            json!({"ok": {"steps": steps, "state": state(&header)}})
        }
    };
    json!({"id": id, "value": value})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: header_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize"))
        .expect("write output");
}
