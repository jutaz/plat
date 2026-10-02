//! Fixture runner for `ezdxf.xref`: builds a source and a target document
//! from op scripts, runs Loader passes and returns the written target
//! document plus a summary, or the Python exception type name.
//!
//! Usage: xref_runner <input.json> <output.json>

use dxf_codec::tag::{DxfTag, TagValue};
use dxf_codec::text::CompiledItem;
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, MlineVertex, Obj, Res};
use dxf_doc::image_doc;
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::factories_more as fm;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{DIMSTYLE, LTYPE, STYLE};

const UCS: usize = 5;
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
            "group" => {
                let first = add_line_model(doc)?;
                let version = doc.version.clone();
                let record = model(doc);
                let pos = vec![PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]), PyVal::List(vec![PyVal::Int(2), PyVal::Int(1)])];
                let second = factories::add(&mut doc.tables.db, &version, record, "add_line", &Args { positional: pos, ..Args::default() }, &Vec::new())?;
                let group = doc.groups_new(&s(a(0)), "", true)?;
                doc.group_extend(group, &[first, second])?;
            }
            "xdict_nested" => {
                let p = add_point(doc, Some("Layer0"))?;
                xref::add_xdict_entry(doc, p, "Test0", None, Some("Content0"))?;
                let tags = vec![CompiledItem::Tag(DxfTag::new(3, TagValue::Str("Content".to_string())))];
                xref::add_xdict_entry(doc, p, "Rec", Some(tags), None)?;
                xref::add_xdict_sub_dictionary(doc, p, "Sub", "Inner", "X")?;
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
            "mtext_columns" => {
                let record = model(doc);
                let mtext = fm::add_mtext_static_columns_r2000(doc, record, &["mtext0", "column1", "column2"], 5.0, 1.0, 5.0, &s(a(0)))?;
                let second = doc.tables.db.records[mtext].extra.columns.as_ref().expect("columns").linked[1];
                set(doc, second, "style", json!(s(a(1))))?;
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
            "image_def" => {
                doc.add_image_def(&s(a(0)), a(1).clone(), None)?;
            }
            "image" => {
                let def = doc.add_image_def(&s(a(0)), a(1).clone(), None)?;
                let record = model(doc);
                image_doc::add_image(doc, record, def, &json!([4, 5]), &json!([3.2, 1.8]), 30.0, &[])?;
                image_doc::add_image(doc, record, def, &json!([10, 5]), &json!([6.4, 3.6]), 0.0, &[])?;
            }
            "raster_vars" => {
                doc.set_raster_variables(a(0).clone(), a(1).clone(), &s(a(2)))?;
            }
            "wipeout" => {
                let record = model(doc);
                image_doc::add_wipeout(doc, record, &[json!([0, 0]), json!([2, 1]), json!([1, 1])], &[])?;
            }
            "wipeout_vars" => {
                doc.set_wipeout_variables(a(0).as_i64().expect("frame"))?;
            }
            "underlay" | "underlay_def" => {
                let mut counter = 1;
                let def = doc.add_underlay_def(&s(a(0)), &s(a(1)), Some("1"), &mut counter)?;
                if name == "underlay" {
                    let record = model(doc);
                    image_doc::add_underlay(doc, record, def, &json!([0, 0, 0]), &json!(1.0), 0.0, &[])?;
                    image_doc::add_underlay(doc, record, def, &json!([10, 0, 0]), &json!(2.0), 0.0, &[])?;
                }
            }
            "mline_entity" => {
                let style = xref::collection_get(doc, xref::ACAD_MLINESTYLE, &s(a(0)))?.ok_or(PyErr::KeyError)?;
                let handle = doc.tables.db.handle_of(style)?.expect("handle");
                let record = model(doc);
                let attribs = vec![
                    ("style_name".to_string(), pv(&s(a(0)))),
                    ("style_handle".to_string(), PyVal::Str(handle)),
                    ("justification".to_string(), PyVal::Int(2)),
                ];
                let id = factories::new_entity(&mut doc.tables.db, record, "MLINE", &attribs)?;
                let count = match &doc.tables.db.records[style].extra.obj {
                    Some(Obj::MLine(elements)) => elements.len(),
                    _ => 0,
                };
                doc.tables.db.records[id].extra.mline = (0..3)
                    .map(|x| MlineVertex {
                        location: [f64::from(x * 5), 0.0, 0.0],
                        line_params: vec![vec![0.5, -0.5]; count],
                        fill_params: vec![vec![]; count],
                        ..MlineVertex::default()
                    })
                    .collect();
            }
            "dimension" => {
                let record = model(doc);
                let mut attribs = vec![("dimstyle".to_string(), pv(&s(a(0)))), ("geometry".to_string(), pv(&s(a(1)))), ("text_midpoint".to_string(), PyVal::List(vec![PyVal::Int(0), PyVal::Int(0), PyVal::Int(0)]))];
                for (key, value) in a(3).as_object().into_iter().flatten() {
                    let point = PyVal::List(value.as_array().expect("point").iter().map(|n| PyVal::Int(n.as_i64().expect("int"))).collect());
                    match attribs.iter_mut().find(|(k, _)| k == key) {
                        Some(slot) => slot.1 = point,
                        None => attribs.push((key.clone(), point)),
                    }
                }
                let id = factories::new_entity(&mut doc.tables.db, record, "DIMENSION", &attribs)?;
                if let Some(name) = a(2).as_str() {
                    let block = *doc.tables.get(dxf_doc::tables::BLOCK_RECORD, &pv(name))?.first().ok_or(PyErr::KeyError)?;
                    let handle = doc.tables.db.handle_of(block)?.expect("handle");
                    let tags = json!([["tag", 1000, "DSTYLE"], ["tag", 1002, "{"], ["tag", 1070, 342], ["tag", 1005, handle], ["tag", 1002, "}"]]);
                    dxf_doc::docops::set_xdata(doc, id, "ACAD", &tags)?;
                }
            }
            "mleader_entity" => {
                use dxf_doc::mleader::{Attrib, BlockData, Context, MLeader, MTextData};
                let handle_in = |doc: &Drawing, table: usize, name: &str| -> Res<String> {
                    let id = *doc.tables.get(table, &pv(name))?.first().ok_or(PyErr::KeyError)?;
                    Ok(doc.tables.db.handle_of(id)?.expect("handle"))
                };
                let style = xref::collection_get(doc, xref::ACAD_MLEADERSTYLE, &s(a(0)))?.ok_or(PyErr::KeyError)?;
                let style_handle = doc.tables.db.handle_of(style)?.expect("handle");
                let text_style = handle_in(doc, STYLE, &s(a(1)))?;
                let linetype = handle_in(doc, LTYPE, "CONTINUOUS")?;
                let block_handle = match a(2).as_str() {
                    Some(name) => Some(handle_in(doc, dxf_doc::tables::BLOCK_RECORD, name)?),
                    None => None,
                };
                let record = model(doc);
                let attribs = vec![
                    ("style_handle".to_string(), PyVal::Str(style_handle)),
                    ("text_style_handle".to_string(), PyVal::Str(text_style.clone())),
                    ("leader_linetype_handle".to_string(), PyVal::Str(linetype)),
                ];
                let id = factories::new_entity(&mut doc.tables.db, record, "MULTILEADER", &attribs)?;
                let mut context = Context::default();
                let mut arrow_heads = Vec::new();
                if let Some(handle) = &block_handle {
                    set(doc, id, "arrow_head_handle", json!(handle))?;
                    arrow_heads.push((0, handle.clone()));
                }
                if a(3).as_str() == Some("mtext") {
                    context.mtext = Some(MTextData { style_handle: text_style, default_content: "TEXT".to_string(), ..MTextData::default() });
                } else {
                    context.block = Some(BlockData { block_record_handle: block_handle.clone(), ..BlockData::default() });
                    set(doc, id, "block_record_handle", json!(block_handle))?;
                }
                let attribs = vec![Attrib { handle: "FEFE".to_string(), index: 0, width: 1.0, text: "x".to_string() }];
                doc.tables.db.records[id].extra.mleader = Some(Box::new(MLeader { context, arrow_heads, attribs }));
            }
            "layout" => {
                doc.new_layout(&s(a(0)))?;
            }
            "psp_line" => {
                let record = doc.layouts_get(&s(a(0)))?.block_record;
                add_line_ends(doc, record, [1, 0])?;
            }
            "psp_setup" => {
                let setup = dxf_doc::layout_api::PageSetup {
                    size: (297.0, 210.0),
                    margins: [0.0; 4],
                    units: "mm".to_string(),
                    offset: (0.0, 0.0),
                    rotation: 0.0,
                    rotation_value: json!(0),
                    scale: dxf_doc::layout_api::PageScale::Standard(16),
                    name: "ezdxf".to_string(),
                    device: "DWG to PDF.pc3".to_string(),
                };
                doc.page_setup(&s(a(0)), &setup)?;
            }
            "psp_viewport" => {
                let vp = dxf_doc::layer_ovr::add_viewport(doc, &s(a(0)), &[5.0, 5.0], [4.0, 3.0], &[0.0, 0.0], 10.0, 2)?;
                // upstream `get_next_viewport_id` also counts the new viewport (default id 2)
                let mut max = 2;
                for other in doc.layout_viewports(&s(a(0)))? {
                    if other != vp {
                        max = max.max(doc.tables.db.alive(other)?.entity.ns.attr("id").map_err(dxf_doc::entitydb::ns_err)?.as_i64().unwrap_or(0));
                    }
                }
                set(doc, vp, "id", json!(max + 1))?;
            }
            "ucs" => {
                doc.tables.new_op(UCS, &pv(&s(a(0))), Vec::new())?;
            }
            "vp_link" => {
                let layout = doc.layouts_get(&s(a(0)))?;
                let vp = *doc.layout_viewports(&s(a(0)))?.last().expect("viewport");
                let handle_of = |doc: &Drawing, id: Id| doc.tables.db.handle_of(id).map(|h| h.expect("handle"));
                match s(a(1)).as_str() {
                    "ucs" => {
                        let entry = doc.tables.get(UCS, &pv(&s(a(2))))?[0];
                        let handle = handle_of(doc, entry)?;
                        set(doc, vp, "ucs_handle", json!(handle))?;
                        set(doc, layout.object, "ucs_handle", json!(handle))?;
                    }
                    "visualstyle" => {
                        dxf_doc::layer_ovr::standards::setup_visual_styles(doc)?;
                        let dict = dxf_doc::drawing::required_dict_pub(&mut doc.tables.db, doc.rootdict, "ACAD_VISUALSTYLE")?;
                        let style = doc.dict_getitem(dict, "Basic")?;
                        let style = handle_of(doc, style)?;
                        set(doc, vp, "visual_style_handle", json!(style))?;
                    }
                    "sun" => {
                        let owner = handle_of(doc, doc.rootdict)?;
                        let sun = dxf_doc::layer_ovr::objects_new_entity(doc, "SUN", &[("owner".to_string(), json!(owner))])?;
                        let handle = handle_of(doc, sun)?;
                        set(doc, vp, "sun_handle", json!(handle))?;
                    }
                    "frozen" => doc.tables.db.records[vp].extra.frozen = vec![s(a(2))],
                    "clip" => {
                        let line = add_line_ends(doc, layout.block_record, [2, 2])?;
                        let handle = handle_of(doc, line)?;
                        set(doc, vp, "clipping_boundary_handle", json!(handle))?;
                    }
                    other => panic!("unknown link {other}"),
                }
            }
            "style_ext" => {
                // ["style_ext", name, font, family, italic, bold]
                let id = doc.tables.add_style(&pv(&s(a(0))), &pv(&s(a(1))), Vec::new())?;
                let mut flags: i64 = 34;
                if a(3).as_bool().unwrap_or(false) {
                    flags += 1 << 24;
                }
                if a(4).as_bool().unwrap_or(false) {
                    flags += 1 << 25;
                }
                let tags = json!([["tag", 1000, s(a(2))], ["tag", 1071, flags]]);
                dxf_doc::docops::set_xdata(doc, id, "ACAD", &tags)?;
            }
            "xref_def" => {
                dxf_doc::xref_ops::define(doc, &s(a(1)), &s(a(0)), false)?;
                add_blockref(doc, &s(a(1)), None)?;
            }
            "fwd" => {
                for _ in 0..a(0).as_i64().expect("count") {
                    doc.tables.db.next_handle();
                }
            }
            "ltype_pat" => {
                let length = a(3).as_f64().expect("length");
                doc.tables.add_ltype_len(&pv(&s(a(0))), pv(&s(a(1))), Some(pv(&s(a(2)))), length, Vec::new())?;
            }
            "layer_lt" => {
                doc.tables.add_layer(&pv(&s(a(0))), None, Some(pv(&s(a(1)))), None, None, None, Vec::new())?;
            }
            "dimstyle_full" => {
                let attribs = vec![
                    ("dimtxsty".to_string(), pv(&s(a(1)))),
                    ("dimltype".to_string(), pv(&s(a(2)))),
                    ("dimblk".to_string(), pv(&s(a(3)))),
                ];
                doc.tables.add_generic(DIMSTYLE, &pv(&s(a(0))), attribs)?;
            }
            _ => panic!("unknown op {name}"),
        }
    }
    Ok(())
}

fn add_line_ends(doc: &mut Drawing, record: Id, end: [i64; 2]) -> Res<Id> {
    let pos = vec![PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]), PyVal::List(vec![PyVal::Int(end[0]), PyVal::Int(end[1])])];
    let version = doc.version.clone();
    factories::add(&mut doc.tables.db, &version, record, "add_line", &Args { positional: pos, ..Args::default() }, &Vec::new())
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
            "load_paperspace" => loader.load_paperspace_layout(sdoc, &s(&cmd[1]))?,
            "load_paperspace_into" => {
                let target = tdoc.layouts_get(&s(&cmd[2]))?.block_record;
                loader.load_paperspace_layout_into(sdoc, tdoc, &s(&cmd[1]), target)?
            }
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

fn columns_summary(doc: &mut Drawing) -> Res<Value> {
    let mut out = Vec::new();
    for id in dxf_doc::layout_core::entities(&doc.tables.db, model(doc)) {
        let Some(cols) = doc.tables.db.records[id].extra.columns.clone() else { continue };
        let mut linked = Vec::new();
        for column in cols.linked {
            let alive = doc.tables.db.records[column].entity.alive;
            linked.push(json!([opt(doc, column, "style")?, opt(doc, column, "owner")? == Value::Null, alive]));
        }
        out.push(json!([cols.count, linked]));
    }
    Ok(Value::Array(out))
}

fn run(case: &Value) -> Res<Value> {
    let policy = match case["policy"].as_str().expect("policy") {
        "keep" => ConflictPolicy::Keep,
        "xref" => ConflictPolicy::XrefPrefix,
        "num" => ConflictPolicy::NumPrefix,
        other => panic!("unknown policy {other}"),
    };
    let filename = case.get("sdoc_filename").and_then(Value::as_str).map(str::to_string);
    let version = case.get("version").and_then(Value::as_str).unwrap_or(VERSION);
    let mut sdoc = Drawing::new(version)?;
    let mut tdoc = Drawing::new(version)?;
    build(&mut sdoc, case["sdoc_ops"].as_array().expect("sdoc_ops"))?;
    build(&mut tdoc, case["tdoc_ops"].as_array().expect("tdoc_ops"))?;
    if case.get("roundtrip").and_then(Value::as_bool).unwrap_or(false) {
        sdoc = Drawing::load(sdoc.write_string()?.as_bytes())?;
    }
    for step in case["steps"].as_array().expect("steps") {
        run_step(&mut sdoc, &mut tdoc, policy, &filename, step)?;
    }
    let text = tdoc.write_string()?;
    let mut summary = summary(&mut tdoc)?;
    if !case.get("blocks").and_then(Value::as_bool).unwrap_or(false) {
        summary.as_object_mut().expect("summary").remove("blocks");
        for entry in summary["msp"].as_array_mut().expect("msp") {
            entry.as_array_mut().expect("entry").truncate(5);
        }
    }
    let mut value = json!({"text": text, "summary": summary});
    if case.get("columns").and_then(Value::as_bool).unwrap_or(false) {
        value["columns"] = columns_summary(&mut tdoc)?;
    }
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
