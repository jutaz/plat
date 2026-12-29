//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use dxf_addons5::{dwg, text2path, text2path_align as t2a, text2path_entities as t2e};
use dxf_fonts::fonts::Measurements;
use dxf_fonts::lff::fl;
use dxf_math::bbox::BBox;
use dxf_math::Matrix44;
use dxf_path::Path;
use dxf_tools::binstream::BitStream;
use serde_json::{json, Value};
use std::fs;

fn err(e: &str) -> Value {
    json!({ "error": e })
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn build(spec: &Value) -> Vec<u8> {
    if let Some(h) = spec.get("hex").and_then(Value::as_str) {
        return unhex(h);
    }
    let mut data = fs::read(spec["file"].as_str().expect("file")).expect("read file");
    if let Some(patch) = spec.get("patch").and_then(Value::as_array) {
        for p in patch {
            let off = p[0].as_u64().unwrap() as usize;
            if off < data.len() {
                data[off] = p[1].as_u64().unwrap() as u8;
            }
        }
    }
    if let Some(cut) = spec.get("cut").and_then(Value::as_u64) {
        data.truncate(cut as usize);
    }
    data
}

fn file_fn(name: &str, args: &[Value]) -> Result<Value, &'static str> {
    let data = build(&args[0]);
    let crc = args[1].as_bool().unwrap_or(false);
    match name {
        "file_header" => Ok(dwg::FileHeader::new(&data, crc)?.json()),
        "header_vars" => {
            let specs = dwg::document_specs(&data, crc)?;
            Ok(dwg::load_header_vars(&specs, &data, crc)?.json())
        }
        "classes" => {
            let specs = dwg::document_specs(&data, crc)?;
            Ok(dwg::classes_json(&dwg::load_classes(&specs, &data)?))
        }
        _ => dwg::load(&data, crc),
    }
}

fn f64s(v: &Value) -> Vec<f64> {
    v.as_array().expect("array").iter().map(|x| x.as_f64().expect("float")).collect()
}

fn opt_matrix(v: &Value) -> Option<Matrix44> {
    if v.is_null() {
        return None;
    }
    Some(Matrix44::from_slice(&f64s(v)).expect("16 floats"))
}

fn vec3_json(x: f64, y: f64, z: f64) -> Value {
    json!([fl(x), fl(y), fl(z)])
}

fn path_json(p: &Path) -> Value {
    let s = p.start();
    let verts: Vec<Value> = p.control_vertices().iter().map(|v| vec3_json(v.x, v.y, v.z)).collect();
    json!({"start": vec3_json(s.x, s.y, s.z), "codes": p.command_codes(), "vertices": verts})
}

fn text_fn(name: &str, a: &[Value]) -> Result<Value, &'static str> {
    let font = a[1].as_str().unwrap();
    let s = a[0].as_str().unwrap();
    let (size, align, length) = (a[2].as_f64().unwrap(), a[3].as_str().unwrap(), a[4].as_f64().unwrap());
    let m = opt_matrix(&a[5]);
    if name == "make_hatches_from_str" || name == "make_hatch_dumps_from_str" {
        let h = text2path::make_hatches_from_str(s, font, size, align, length, m.as_ref())?;
        return Ok(if name == "make_hatches_from_str" { json!(h.len()) } else { Value::Array(h) });
    }
    if name == "make_path_from_str" {
        return text2path::make_path_from_str(s, font, size, align, length, m.as_ref()).map(|p| path_json(&p));
    }
    text2path::make_paths_from_str(s, font, size, align, length, m.as_ref())
        .map(|v| Value::Array(v.iter().map(path_json).collect()))
}

fn entity_fn(name: &str, a: &[Value]) -> Result<Value, &'static str> {
    if name == "check_entity_type" {
        return t2e::check_entity_type(a[0].as_str()).map(|_| Value::Null);
    }
    let e = t2e::TextEntity::from_json(&a[0])?;
    match name {
        "make_path_from_entity" => t2e::make_path_from_entity(&e).map(|p| path_json(&p)),
        "make_paths_from_entity" => t2e::make_paths_from_entity(&e).map(|v| Value::Array(v.iter().map(path_json).collect())),
        "make_hatches_from_entity" => t2e::make_hatches_from_entity(&e).map(Value::Array),
        _ => t2e::virtual_entities(&e, a[1].as_i64().unwrap()).map(Value::Array),
    }
}

fn alignment_fn(a: &[Value]) -> Result<Value, &'static str> {
    let fm = f64s(&a[0]);
    let fm = Measurements { baseline: fm[0], cap_height: fm[1], x_height: fm[2], descender_height: fm[3] };
    let (lo, hi) = (f64s(&a[1]), f64s(&a[2]));
    let bb = BBox { dim: 3, min: [lo[0], lo[1], lo[2]], max: [hi[0], hi[1], hi[2]] };
    let m = text2path::alignment_transformation(&fm, &bb, a[3].as_str().unwrap(), a[4].as_f64().unwrap())?;
    Ok(Value::Array(m.as_array().iter().map(|&x| fl(x)).collect()))
}

fn run(c: &Value) -> Value {
    let args = c["args"].as_array().expect("args");
    let f = c["fn"].as_str().expect("fn");
    let r: Result<Value, &str> = match f {
        "file_header" | "header_vars" | "classes" | "load" => file_fn(f, args),
        "make_path_from_str" | "make_paths_from_str" | "make_hatches_from_str" | "make_hatch_dumps_from_str" => text_fn(f, args),
        "check_entity_type" | "make_path_from_entity" | "make_paths_from_entity" | "make_hatches_from_entity" | "virtual_entities" => entity_fn(f, args),
        "alignment_transformation" => alignment_fn(args),
        "align_bbox" => t2e::TextEntity::from_json(&args[0]).and_then(|e| t2a::align_bbox(&e, args[1].as_str().unwrap())),
        "explode_count" => t2e::TextEntity::from_json(&args[0]).and_then(|e| t2a::explode_count(&e, args[1].as_i64().unwrap())),
        "load_commands" => dwg::load_commands(args[0].as_str().unwrap()).map(|c| dwg::commands_json(&c)),
        "header_description" => Ok(json!(dwg::HEADER_DESCRIPTION)),
        "parse_bitstream" => (|| {
            let cmds = dwg::load_commands(args[0].as_str().unwrap())?;
            let mut bs = BitStream::new(unhex(args[2].as_str().unwrap()), args[1].as_str().unwrap(), args[3].as_str().unwrap());
            let vars = dwg::parse_bitstream(&mut bs, &cmds)?;
            Ok(json!({ "vars": vars.json(), "bit_index": bs.bit_index }))
        })(),
        "parse_hex_dump" => dwg::parse_hex_dump(args[0].as_str().unwrap()).map(|b| json!(hex(&b))),
        f => panic!("unknown fn {f}"),
    };
    r.unwrap_or_else(err)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(|c| json!({"id": c["id"], "value": run(c)})).collect();
    fs::write(&args[2], serde_json::to_string_pretty(&json!({"results": results})).expect("serialize")).expect("write output");
}
