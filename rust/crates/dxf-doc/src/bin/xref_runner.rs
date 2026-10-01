//! Fixture runner for `ezdxf.xref`: builds a source and a target document
//! from op scripts, runs Loader passes and returns the written target
//! document plus a summary, or the Python exception type name.
//!
//! Usage: xref_runner <input.json> <output.json>

use dxf_codec::tag::{DxfTag, TagValue};
use dxf_codec::text::CompiledItem;
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::factories_more as fm;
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

fn add_line_to(doc: &mut Drawing, record: Id, linetype: &Value, layer: &Value) -> Res<()> {
    let pos = vec![
        PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]),
        PyVal::List(vec![PyVal::Int(1), PyVal::Int(1)]),
    ];
    let mut attribs = Vec::new();
    if let Some(lt) = linetype.as_str() {
        attribs.push(("linetype".to_string(), pv(lt)));
    }
    if let Some(l) = layer.as_str() {
        attribs.push(("layer".to_string(), pv(l)));
    }
    let version = doc.version.clone();
    factories::add(&mut doc.tables.db, &version, record, "add_line", &Args { positional: pos, ..Args::default() }, &attribs)?;
    Ok(())
}

fn add_blockref(doc: &mut Drawing, name: &str, tag: Option<&str>) -> Res<()> {
    let version = doc.version.clone();
    let record = model(doc);
    let args = Args { positional: vec![pv(name), PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)])], ..Args::default() };
    let insert = factories::add(&mut doc.tables.db, &version, record, "add_blockref", &args, &Vec::new())?;
    if let Some(tag) = tag {
        factories::add_attrib(&mut doc.tables.db, insert, &pv(tag), &pv("Content"), None, &Vec::new())?;
    }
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
            "block" => {
                // ["block", name, linetype, layer]: a block with one LINE
                let record = doc.blocks.new_block(&mut doc.tables, &pv(&s(a(0))), &PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]), Vec::new())?;
                add_line_to(doc, record, a(1), a(2))?;
            }
            "anon_block" => {
                let base = PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]);
                let record = doc.blocks.new_anonymous_block(&mut doc.tables, &s(a(0)), &base)?;
                let name = match doc.tables.db.alive(record)?.entity.ns.attr("name").map_err(dxf_doc::entitydb::ns_err)? {
                    Value::String(n) => n,
                    _ => panic!("name"),
                };
                add_blockref(doc, &name, None)?;
            }
            "bump_anon" => {
                for _ in 0..a(1).as_i64().expect("count") {
                    doc.blocks.anonymous_block_name(&doc.tables, &s(a(0)))?;
                }
            }
            "blockref" => add_blockref(doc, &s(a(0)), a(1).as_str())?,
            "polyline" => {
                let pos = PyVal::List(vec![
                    PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]),
                    PyVal::List(vec![PyVal::Int(1), PyVal::Int(0)]),
                    PyVal::List(vec![PyVal::Int(1), PyVal::Int(1)]),
                ]);
                let version = doc.version.clone();
                let record = model(doc);
                let args = Args { positional: vec![pos], ..Args::default() };
                let id = factories::add(&mut doc.tables.db, &version, record, "add_polyline2d", &args, &Vec::new())?;
                let vertex = doc.tables.db.records[id].extra.subs[0];
                set(doc, vertex, "linetype", json!(s(a(0))))?;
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
            "point" => {
                add_point(doc, a(0).as_str())?;
            }
            "xdata_points" => {
                let p0 = add_point(doc, Some("Layer0"))?;
                let p1 = add_point(doc, Some("Layer0"))?;
                let handle = doc.tables.db.handle_of(p1)?.expect("handle");
                let tags = json!([["tag", 1000, "some text"], ["tag", 1005, handle], ["tag", 1005, "FEFE"]]);
                dxf_doc::docops::set_xdata(doc, p0, "TEST_ID", &tags)?;
            }
            "xdict_var" => {
                let p = add_point(doc, Some("Layer0"))?;
                xref::add_xdict_entry(doc, p, "Test0", None, Some("Content0"))?;
            }
            "xrec_appdata" => {
                let line = add_line_model(doc)?;
                let xrec = xref::add_owned_xrecord(doc, line, Vec::new())?;
                let handle = doc.tables.db.handle_of(xrec)?.expect("handle");
                dxf_doc::docops::set_app_data(doc, line, "EZDXF", &json!([["tag", 360, handle]]))?;
            }
            "xrec_xdict" => {
                let line = add_line_model(doc)?;
                let tags = vec![CompiledItem::Tag(DxfTag::new(3, TagValue::Str("Content".to_string())))];
                xref::add_xdict_entry(doc, line, "EZDXF", Some(tags), None)?;
            }
            "reactor_points" => {
                let p0 = add_point(doc, Some("Layer0"))?;
                let p1 = add_point(doc, Some("Layer0"))?;
                let handle = doc.tables.db.handle_of(p1)?.expect("handle");
                let reactors = &mut doc.tables.db.alive_mut(p0)?.entity.reactors;
                reactors.insert(handle);
                reactors.insert("FEFE".to_string());
            }
            "mtext" => {
                let record = model(doc);
                fm::add_mtext(doc, record, &s(a(0)), &s(a(1)))?;
            }
            "attdef_embedded" => {
                let record = model(doc);
                let attdef = fm::add_attdef(doc, record, "TEST")?;
                let mtext = fm::add_mtext(doc, record, "TEST", &s(a(0)))?;
                fm::embed_mtext(doc, attdef, mtext)?;
                set(doc, attdef, "style", json!("Standard"))?;
            }
            "polyface" => {
                let record = model(doc);
                fm::add_polyface(doc, record, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]])?;
            }
            "tolerance" => {
                let record = model(doc);
                fm::add_tolerance(doc, record, &s(a(0)))?;
            }
            "leader" => {
                let record = model(doc);
                let text = fm::add_placed_text(doc, record, "LEADER")?;
                fm::add_leader_with_annotation(doc, record, &s(a(0)), text)?;
            }
            "hatch_assoc" => {
                let mut lines = Vec::new();
                for (p, q) in [((0, 0), (2, 1)), ((2, 1), (1, 2)), ((1, 2), (0, 0))] {
                    let pos = vec![
                        PyVal::List(vec![PyVal::Int(p.0), PyVal::Int(p.1)]),
                        PyVal::List(vec![PyVal::Int(q.0), PyVal::Int(q.1)]),
                    ];
                    let version = doc.version.clone();
                    let record = model(doc);
                    lines.push(factories::add(&mut doc.tables.db, &version, record, "add_line", &Args { positional: pos, ..Args::default() }, &Vec::new())?);
                }
                let record = model(doc);
                fm::add_associative_hatch(doc, record, &lines)?;
            }
            "empty_polyline" => {
                let record = doc.blocks.new_block(&mut doc.tables, &pv("TEST"), &PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]), Vec::new())?;
                fm::add_empty_polyline(doc, record)?;
                add_blockref(doc, "TEST", None)?;
            }
            "layer_material" => {
                let mat = xref::collection_get(doc, xref::ACAD_MATERIAL, &s(a(1)))?.ok_or(PyErr::KeyError)?;
                let handle = doc.tables.db.handle_of(mat)?.expect("handle");
                let attribs = vec![("material_handle".to_string(), PyVal::Str(handle))];
                doc.tables.add_layer(&pv(&s(a(0))), None, None, None, None, None, attribs)?;
            }
            _ => panic!("unknown op {name}"),
        }
    }
    Ok(())
}

fn add_line_model(doc: &mut Drawing) -> Res<Id> {
    let version = doc.version.clone();
    let record = model(doc);
    let pos = vec![PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]), PyVal::List(vec![PyVal::Int(1), PyVal::Int(0)])];
    factories::add(&mut doc.tables.db, &version, record, "add_line", &Args { positional: pos, ..Args::default() }, &Vec::new())
}

fn add_point(doc: &mut Drawing, layer: Option<&str>) -> Res<Id> {
    let version = doc.version.clone();
    let record = model(doc);
    let args = Args { positional: vec![PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)])], ..Args::default() };
    let attribs = match layer {
        Some(l) => vec![("layer".to_string(), pv(l))],
        None => Vec::new(),
    };
    factories::add(&mut doc.tables.db, &version, record, "add_point", &args, &attribs)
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
            "load_block_layout" => {
                let record = sdoc.blocks.get(&sdoc.tables, &pv(&s(&cmd[1])))?;
                loader.load_block_layout(sdoc, record)?
            }
            "load_block_layout_into" => {
                let record = sdoc.blocks.get(&sdoc.tables, &pv(&s(&cmd[1])))?.expect("block");
                let target = tdoc.blocks.get(&tdoc.tables, &pv(&s(&cmd[2])))?.expect("target block");
                loader.load_block_layout_into(sdoc, tdoc, record, target)?
            }
            "load_block_layout_modelspace" => loader.load_block_layout(sdoc, Some(model(sdoc)))?,
            "load_block_layout_none" => loader.load_block_layout(sdoc, None)?,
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
        let name = if dxftype == "INSERT" { opt(doc, id, "name")? } else { Value::Null };
        let subs = doc.tables.db.records[id].extra.subs.len();
        msp.push(json!([dxftype, opt(doc, id, "layer")?, opt(doc, id, "linetype")?, style, opt(doc, id, "material_handle")?, name, subs]));
    }
    let mut blocks = Vec::new();
    for record in doc.tables.iter_entries(dxf_doc::tables::BLOCK_RECORD) {
        let name = opt(doc, record, "name")?;
        let content: Vec<Value> = dxf_doc::layout_core::entities(&doc.tables.db, record)
            .into_iter()
            .map(|e| {
                let rec = &doc.tables.db.records[e];
                json!([rec.entity.dxftype, rec.entity.ns.get("layer", Value::Null).ok(), rec.entity.ns.get("linetype", Value::Null).ok()])
            })
            .collect();
        blocks.push(json!([name, doc.tables.db.records[record].extra.has_layout, content]));
    }
    Ok(json!({
        "blocks": blocks,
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
    let mut summary = summary(&mut tdoc)?;
    if !case.get("blocks").and_then(Value::as_bool).unwrap_or(false) {
        summary.as_object_mut().expect("summary").remove("blocks");
        for entry in summary["msp"].as_array_mut().expect("msp") {
            entry.as_array_mut().expect("entry").truncate(5);
        }
    }
    let text = tdoc.write_string()?;
    let mut value = json!({"text": text, "summary": summary});
    if case.get("audit").and_then(Value::as_bool).unwrap_or(false) {
        let mut auditor = dxf_doc::audit::Auditor::new(&tdoc)?;
        auditor.run(&mut tdoc)?;
        value["no_issues"] = json!(auditor.errors.is_empty() && auditor.fixes.is_empty());
    }
    Ok(value)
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
