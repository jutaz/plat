//! Fixture runner for the DXF file front end: reads the case list, runs the
//! Rust taggers/structure loader, writes `{ok: ...} | {error: ExcTypeName}`.
//!
//! Usage: file_runner <input.json> <output.json>

use dxf_codec::info::{detect_dxf_info, dxf_file_info, dxf_info, is_dxf_stream, DxfInfo};
use dxf_codec::structure::{read_structure, structure_of_binary, structure_of_text, summarize};
use dxf_codec::tagger::{BinaryLoader, LoadError};
use serde_json::{json, Value};
use std::fs;

const BINARY_SIGNATURE: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\x00";

fn outcome(result: Result<Value, LoadError>) -> Value {
    match result {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e.to_string()}),
    }
}

fn info_json(info: &DxfInfo) -> Value {
    json!({
        "release": info.release,
        "version": info.version,
        "encoding": info.encoding,
        "handseed": info.handseed,
        "insert_units": info.insert_units,
        "insert_base": info.insert_base,
    })
}

fn str_of<'a>(case: &'a Value, key: &str) -> &'a str {
    case.get(key).and_then(|v| v.as_str()).unwrap_or_else(|| panic!("case needs {key}"))
}

fn flag(case: &Value, key: &str) -> bool {
    case.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn run_case(case: &Value) -> Value {
    let id = str_of(case, "id");
    let value = match str_of(case, "op") {
        "file_structure" => {
            let data = fs::read(str_of(case, "path")).expect("read corpus file");
            outcome(read_structure(&data).map(|s| summarize(&s)))
        }
        "file_info" => {
            let data = fs::read(str_of(case, "path")).expect("read corpus file");
            let info = if data.starts_with(BINARY_SIGNATURE) {
                detect_dxf_info(&mut BinaryLoader::new(&data))
            } else {
                dxf_file_info(&data)
            };
            outcome(info.map(|i| info_json(&i)))
        }
        "dump_section" => {
            let data = fs::read(str_of(case, "path")).expect("read corpus file");
            let name = str_of(case, "section");
            outcome(read_structure(&data).map(|sections| {
                let text: String = sections
                    .iter()
                    .filter(|(n, _)| n == name)
                    .flat_map(|(_, entities)| entities.iter().flatten())
                    .map(|item| item.dxfstr())
                    .collect();
                json!(text)
            }))
        }
        "text_structure" => outcome(
            structure_of_text(str_of(case, "text"), flag(case, "ignore_missing_eof"))
                .map(|s| summarize(&s)),
        ),
        "text_info" => outcome(dxf_info(str_of(case, "text")).map(|i| info_json(&i))),
        "is_dxf_text" => outcome(Ok(json!(is_dxf_stream(str_of(case, "text"))))),
        "binary_structure" => {
            let data = decode_hex(str_of(case, "hex"));
            outcome(
                structure_of_binary(&data, flag(case, "ignore_missing_eof")).map(|s| summarize(&s)),
            )
        }
        other => panic!("unknown op {other}"),
    };
    json!({"id": id, "value": value})
}

fn decode_hex(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).expect("ascii hex"), 16).expect("hex"))
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: file_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(|v| v.as_array()).expect("cases");
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize"))
        .expect("write output");
}
