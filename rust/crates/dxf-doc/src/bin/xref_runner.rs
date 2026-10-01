//! Fixture runner for `ezdxf.xref`: builds a source and a target document
//! from op scripts, runs Loader passes and returns the written target
//! document plus a summary, or the Python exception type name.
//!
//! Usage: xref_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{DIMSTYLE, LTYPE, STYLE};
use dxf_doc::xref::{self, ConflictPolicy, Loader};
use serde_json::{json, Value};
use std::fs;

const VERSION: &str = "AC1027";

fn s(v: &Value) -> String {
    v.as_str().expect("string").to_string()
}

fn pv(v: &str) -> PyVal {
    PyVal::Str(v.to_string())
}

fn model(doc: &Drawing) -> Id {
    doc.layouts.iter().find(|(k, _)| k == "MODEL").map(|(_, l)| l.block_record).expect("MODEL")
}

fn set(doc: &mut Drawing, id: Id, key: &str, value: Value) -> Res<()> {
    doc.tables.db.set_ns(id, key, value)
}

fn add_entity(doc: &mut Drawing, op: &str, args: Args, attribs: Attribs) -> Res<()> {
    let version = doc.version.clone();
    let record = model(doc);
    factories::add(&mut doc.tables.db, &version, record, op, &args, &attribs)?;
    Ok(())
}

fn build(doc: &mut Drawing, ops: &[Value]) -> Res<()> {
    for op in ops {
        let name = op[0].as_str().expect("op");
        let a = |i: usize| &op[i + 1];
        match name {
            "layer" => {
                let color = Some(PyVal::Int(a(1).as_i64().expect("color")));
                doc.tables.add_layer(&pv(&s(a(0))), color, None, None, None, None, Vec::new())?;
            }
            "ltype" => {
                let pattern = PyVal::List(vec![PyVal::Float(0.0)]);
                doc.tables.add_ltype(&pv(&s(a(0))), pattern, Some(pv(&s(a(1)))), Vec::new())?;
            }
            "style" => {
                doc.tables.add_style(&pv(&s(a(0))), &pv(&s(a(1))), Vec::new())?;
            }
            "shx" => {
                doc.tables.add_shx(&pv(&s(a(0))), Vec::new())?;
            }
            "complex_ltype" => {
                doc.tables.add_shx(&pv("ltypeshp.shx"), Vec::new())?;
                add_complex_ltype(doc)?;
            }
            "dimstyle" => {
                let attribs = vec![("dimpost".to_string(), pv(&s(a(1))))];
                doc.tables.add_generic(DIMSTYLE, &pv(&s(a(0))), attribs)?;
            }
            "material" => {
                let id = xref::collection_new(doc, xref::ACAD_MATERIAL, "MATERIAL", &s(a(0)))?;
                set(doc, id, "description", json!(s(a(1))))?;
            }
            "mline" => {
                let id = xref::collection_new(doc, xref::ACAD_MLINESTYLE, "MLINESTYLE", &s(a(0)))?;
                set(doc, id, "description", json!(s(a(1))))?;
                xref::mline_append_element(doc, id, 1.0)?;
            }
            "mleader" => {
                let id = xref::collection_new(doc, xref::ACAD_MLEADERSTYLE, "MLEADERSTYLE", &s(a(0)))?;
                set(doc, id, "default_text_content", json!(s(a(1))))?;
            }
            "text" => {
                let args = Args { positional: vec![pv(&s(a(0)))], ..Args::default() };
                add_entity(doc, "add_text", args, vec![("style".to_string(), pv(&s(a(1))))])?;
            }
            "line" => {
                let pos = vec![
                    PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]),
                    PyVal::List(vec![PyVal::Int(1), PyVal::Int(0)]),
                ];
                let attribs = match a(0).as_str() {
                    Some(lt) => vec![("linetype".to_string(), pv(lt))],
                    None => Vec::new(),
                };
                add_entity(doc, "add_line", Args { positional: pos, ..Args::default() }, attribs)?;
            }
            "line_material" => {
                let mat = xref::collection_get(doc, xref::ACAD_MATERIAL, &s(a(0)))?.ok_or(PyErr::KeyError)?;
                let handle = doc.tables.db.handle_of(mat)?.expect("handle");
                let pos = vec![
                    PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]),
                    PyVal::List(vec![PyVal::Int(1), PyVal::Int(0)]),
                ];
                let attribs = vec![("material_handle".to_string(), PyVal::Str(handle))];
                add_entity(doc, "add_line", Args { positional: pos, ..Args::default() }, attribs)?;
            }
            _ => panic!("unknown op {name}"),
        }
    }
    Ok(())
}

/// `linetypes.add("SQUARE", pattern="A,.25,-.1,[132,ltypeshp.shx,x=-.1,s=.1],-.1,1", ...)`.
fn add_complex_ltype(doc: &mut Drawing) -> Res<()> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let shx = doc.tables.find_shx(&pv("ltypeshp.shx"))?.ok_or(PyErr::KeyError)?;
    let handle = doc.tables.db.handle_of(shx)?.expect("handle");
    let id = doc.tables.add_ltype(
        &pv("SQUARE"),
        PyVal::List(vec![PyVal::Float(0.0)]),
        Some(pv("Square -[]-----[]-----[]-----[]----[]----")),
        Vec::new(),
    )?;
    let tag = |code: i32, value: TagValue| CompiledItem::Tag(DxfTag::new(code, value));
    let f = TagValue::Float;
    let tags = vec![
        tag(72, TagValue::Int(65)),
        tag(73, TagValue::Int(4)),
        tag(40, f(1.45)),
        tag(49, f(0.25)),
        tag(74, TagValue::Int(0)),
        tag(49, f(-0.1)),
        tag(74, TagValue::Int(4)),
        tag(75, TagValue::Int(132)),
        tag(340, TagValue::Str(handle)),
        tag(46, f(0.1)),
        tag(50, f(0.0)),
        tag(44, f(-0.1)),
        tag(45, f(0.0)),
        tag(49, f(-0.1)),
        tag(74, TagValue::Int(0)),
        tag(49, f(1.0)),
        tag(74, TagValue::Int(0)),
    ];
    doc.tables.db.alive_mut(id)?.pattern = Some(tags);
    Ok(())
}

fn names(v: &Value) -> Vec<String> {
    v.as_array().expect("names").iter().map(s).collect()
}

fn run_step(sdoc: &mut Drawing, tdoc: &mut Drawing, policy: ConflictPolicy, filename: &Option<String>, step: &Value) -> Res<()> {
    let mut loader = Loader::new(policy, filename.clone());
    for cmd in step["commands"].as_array().expect("commands") {
        let name = cmd[0].as_str().expect("cmd");
        match name {
            "load_modelspace" => loader.load_modelspace(sdoc, tdoc)?,
            "load_layers" => loader.load_layers(sdoc, &names(&cmd[1])),
            "load_linetypes" => loader.load_linetypes(sdoc, &names(&cmd[1])),
            "load_text_styles" => loader.load_text_styles(sdoc, &names(&cmd[1])),
            "load_dim_styles" => loader.load_dim_styles(sdoc, &names(&cmd[1])),
            "load_materials" => loader.load_materials(sdoc, &names(&cmd[1]))?,
            "load_mline_styles" => loader.load_mline_styles(sdoc, &names(&cmd[1]))?,
            "load_mleader_styles" => loader.load_mleader_styles(sdoc, &names(&cmd[1]))?,
            _ => panic!("unknown command {name}"),
        }
    }
    let prefix = step.get("xref_prefix").and_then(|p| p.get(0)).and_then(Value::as_str).unwrap_or("");
    loader.execute(sdoc, tdoc, prefix)
}

fn opt(doc: &Drawing, id: Id, key: &str) -> Res<Value> {
    doc.tables.db.alive(id)?.entity.ns.get(key, Value::Null).map_err(dxf_doc::entitydb::ns_err)
}

fn summary(doc: &mut Drawing) -> Res<Value> {
    let mut msp = Vec::new();
    for id in dxf_doc::layout_core::entities(&doc.tables.db, model(doc)) {
        let dxftype = doc.tables.db.alive(id)?.entity.dxftype.clone();
        let style = if dxftype == "TEXT" { opt(doc, id, "style")? } else { Value::Null };
        msp.push(json!([dxftype, opt(doc, id, "layer")?, opt(doc, id, "linetype")?, style, opt(doc, id, "material_handle")?]));
    }
    Ok(json!({
        "layers": doc.tables.len(0),
        "linetypes": doc.tables.len(LTYPE),
        "styles": doc.tables.len(STYLE),
        "dimstyles": doc.tables.len(DIMSTYLE),
        "materials": xref::collection_len(doc, xref::ACAD_MATERIAL)?,
        "mline_styles": xref::collection_len(doc, xref::ACAD_MLINESTYLE)?,
        "mleader_styles": xref::collection_len(doc, xref::ACAD_MLEADERSTYLE)?,
        "msp": msp,
    }))
}

fn run(case: &Value) -> Res<Value> {
    let policy = match case["policy"].as_str().expect("policy") {
        "keep" => ConflictPolicy::Keep,
        "xref" => ConflictPolicy::XrefPrefix,
        "num" => ConflictPolicy::NumPrefix,
        other => panic!("unknown policy {other}"),
    };
    let filename = case.get("sdoc_filename").and_then(Value::as_str).map(str::to_string);
    let mut sdoc = Drawing::new(VERSION)?;
    let mut tdoc = Drawing::new(VERSION)?;
    build(&mut sdoc, case["sdoc_ops"].as_array().expect("sdoc_ops"))?;
    build(&mut tdoc, case["tdoc_ops"].as_array().expect("tdoc_ops"))?;
    for step in case["steps"].as_array().expect("steps") {
        run_step(&mut sdoc, &mut tdoc, policy, &filename, step)?;
    }
    let summary = summary(&mut tdoc)?;
    Ok(json!({"text": tdoc.write_string()?, "summary": summary}))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: xref_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases
        .iter()
        .map(|c| {
            let value = match run(c) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
