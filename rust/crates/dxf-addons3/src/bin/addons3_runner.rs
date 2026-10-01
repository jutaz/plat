//! Fixture runner of the addons3 parity tests (dxf2code, tablepainter, importer).
//!
//! Usage: addons3_runner <input.json> <output.json>

use dxf_addons3::dxf2code::{self, Code};
use dxf_addons3::importer::{style_handle, Importer};
use dxf_addons3::tablepainter::{BorderStyle, Grid, TablePainter, VisibilityMap};
use dxf_doc::factories::Args;
use dxf_doc::drawing::Drawing;
use dxf_doc::layout_core;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{BLOCK_RECORD, DIMSTYLE, LAYER, LTYPE, STYLE};
use serde_json::{json, Value};
use std::fs;

const APPID: usize = 2;

type Res<T> = Result<T, PyErr>;

fn text<'a>(case: &'a Value, key: &str) -> &'a str {
    case[key].as_str().unwrap_or_else(|| panic!("case needs {key}"))
}

fn sorted(set: &std::collections::BTreeSet<String>) -> Value {
    json!(set.iter().collect::<Vec<_>>())
}

fn code_json(code: &Code) -> Value {
    json!({
        "code": code.code_str(),
        "imports": sorted(&code.imports),
        "layers": sorted(&code.layers),
        "linetypes": sorted(&code.linetypes),
        "styles": sorted(&code.styles),
        "dimstyles": sorted(&code.dimstyles),
        "blocks": sorted(&code.blocks),
    })
}

fn record_named(doc: &Drawing, name: &str) -> Res<usize> {
    Ok(doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
}

fn run_dxf2code(case: &Value) -> Res<Value> {
    let doc = Drawing::load(text(case, "dxf").as_bytes())?;
    let db = &doc.tables.db;
    let ignore: Vec<String> = case["ignore"].as_array().map_or_else(Vec::new, |a| a.iter().map(|v| v.as_str().unwrap_or_default().to_string()).collect());
    let code = match text(case, "kind") {
        "entities" => {
            let record = record_named(&doc, "*Model_Space")?;
            dxf2code::entities_to_code(db, &layout_core::entities(db, record), text(case, "layout"), &ignore)?
        }
        "block" => {
            let record = record_named(&doc, text(case, "block"))?;
            dxf2code::block_to_code(db, record, "doc", &ignore)?
        }
        "table" => {
            let idx = match text(case, "table") {
                "layers" => LAYER,
                "linetypes" => LTYPE,
                "styles" => STYLE,
                "dimstyles" => DIMSTYLE,
                "appids" => APPID,
                _ => return Err(PyErr::Unsupported),
            };
            dxf2code::table_entries_to_code(db, &doc.tables.iter_entries(idx), "doc")?
        }
        _ => return Err(PyErr::Unsupported),
    };
    Ok(code_json(&code))
}

fn pair(v: &Value) -> (i64, i64) {
    (v[0].as_i64().unwrap_or(1), v[1].as_i64().unwrap_or(1))
}

fn dump_layout(doc: &Drawing, record: usize) -> Value {
    let db = &doc.tables.db;
    let dump = |id: usize| -> Value {
        let rec = db.alive(id).expect("alive");
        let mut attribs = serde_json::Map::new();
        for (k, v) in rec.entity.ns.ordered_items() {
            if k != "handle" && k != "owner" {
                attribs.insert(k, v);
            }
        }
        json!({"type": rec.entity.dxftype, "attribs": attribs})
    };
    let items: Vec<Value> = layout_core::entities(db, record)
        .into_iter()
        .map(|id| {
            let mut v = dump(id);
            let subs: Vec<Value> = db.records[id].extra.subs.iter().map(|s| dump(*s)).collect();
            if !subs.is_empty() {
                v["attribs_list"] = json!(subs);
            }
            v
        })
        .collect();
    json!(items)
}

fn table_op(doc: &mut Drawing, table: &mut Option<TablePainter>, op: &Value) -> Res<Value> {
    let name = text(op, "op");
    if name == "new" {
        let ins = [op["insert"][0].as_f64().unwrap_or(0.0), op["insert"][1].as_f64().unwrap_or(0.0)];
        *table = Some(TablePainter::new(
            ins,
            op["nrows"].as_i64().unwrap_or(0),
            op["ncols"].as_i64().unwrap_or(0),
            op["cell_width"].as_f64().unwrap_or(2.5),
            op["cell_height"].as_f64().unwrap_or(1.0),
            op["default_grid"].as_bool().unwrap_or(true),
        ));
        return Ok(Value::Null);
    }
    let t = table.as_mut().expect("table");
    let style_name = op["style"].as_str().unwrap_or("default");
    let span = if op["span"].is_null() { (1, 1) } else { pair(&op["span"]) };
    let (row, col) = (op["row"].as_i64().unwrap_or(0), op["col"].as_i64().unwrap_or(0));
    match name {
        "set_col_width" => t.set_col_width(op["index"].as_i64().unwrap_or(0), op["value"].as_f64().unwrap_or(0.0))?,
        "set_row_height" => t.set_row_height(op["index"].as_i64().unwrap_or(0), op["value"].as_f64().unwrap_or(0.0))?,
        "text_cell" => t.text_cell(row, col, text(op, "text"), span, style_name)?,
        "block_cell" => {
            let attribs = op["attribs"].as_object().map_or_else(Vec::new, |o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string())).collect());
            t.block_cell(row, col, text(op, "block"), span, attribs, style_name)?
        }
        "mock_cell" => t.mock_cell(row, col, span, style_name)?,
        "mock_counter" => return Ok(json!(t.mock_counter.get())),
        "mock_reset" => t.mock_counter.set(0),
        "frame" => t.frame(row, col, op["width"].as_i64().unwrap_or(1), op["height"].as_i64().unwrap_or(1), style_name),
        "new_cell_style" => t.new_cell_style(text(op, "name"), &op["kwargs"])?,
        "get_cell" => return Ok(t.get_cell(row, col)?.to_json()),
        "get_style" => return Ok(t.get_cell_style(text(op, "name"))?.to_json()),
        "set_style_item" => t.style_mut(text(op, "name"))?.set(text(op, "key"), &op["value"])?,
        "set_border_status" => {
            let f = |k: &str| op[k].as_bool().unwrap_or(true);
            t.style_mut(text(op, "name"))?.set_border_status(f("left"), f("right"), f("top"), f("bottom"))
        }
        "set_border_style" => {
            let f = |k: &str| op[k].as_bool().unwrap_or(true);
            let mut b = BorderStyle::default();
            for (k, v) in op["border"].as_object().expect("border") {
                match k.as_str() {
                    "color" => b.color = v.as_i64().unwrap_or(0),
                    "priority" => b.priority = v.as_i64().unwrap_or(0),
                    "linetype" => b.linetype = v.as_str().unwrap_or_default().to_string(),
                    "lineweight" => b.lineweight = v.as_i64().unwrap_or(0),
                    _ => return Err(PyErr::Unsupported),
                }
            }
            t.style_mut(text(op, "name"))?.set_border_style(&b, f("left"), f("right"), f("top"), f("bottom"))
        }
        "new_border_style" => return Ok(BorderStyle::from_new_args(&op["kwargs"])?.to_json()),
        "visible" => {
            let vm = VisibilityMap::new(t)?;
            return Ok(json!(vm.visible().into_iter().map(|(r, c)| json!([r, c])).collect::<Vec<_>>()));
        }
        "grid_coords" => {
            let g = Grid::new(t);
            let c = g.cell_coords(row, col, span)?;
            return Ok(json!([c.0, c.1, c.2, c.3]));
        }
        "state" => return Ok(t.state_json()),
        "render" => {
            let lname = PyVal::Str(text(op, "layout").to_string());
            let record = if doc.blocks.contains(&doc.tables, &lname)? {
                record_named(doc, text(op, "layout"))?
            } else {
                doc.blocks.new_block(&mut doc.tables, &lname, &PyVal::List(vec![PyVal::Int(0); 3]), Vec::new())?
            };
            let insert = op["insert"].as_array().map(|a| [a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0)]);
            t.render(doc, record, insert)?;
            return Ok(dump_layout(doc, record));
        }
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn run_tablepainter(case: &Value) -> Res<Value> {
    let mut doc = Drawing::new(text(case, "version"))?;
    let origin = PyVal::List(vec![PyVal::Int(0), PyVal::Int(0), PyVal::Int(0)]);
    for blk in case["blocks"].as_array().map_or(&[][..], |a| &a[..]) {
        let record = doc.blocks.new_block(&mut doc.tables, &PyVal::Str(text(blk, "name").to_string()), &origin, Vec::new())?;
        let version = doc.tables.version.clone();
        for tag in blk["attdefs"].as_array().map_or(&[][..], |a| &a[..]) {
            let args = Args { positional: vec![PyVal::Str(tag.as_str().unwrap_or_default().to_string())], ..Args::default() };
            dxf_doc::factories::add(&mut doc.tables.db, &version, record, "add_attdef", &args, &Vec::new())?;
        }
    }
    let mut table = None;
    let mut out = Vec::new();
    for op in case["ops"].as_array().expect("ops") {
        out.push(match table_op(&mut doc, &mut table, op) {
            Ok(v) => v,
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}

fn str_list(v: &Value) -> Vec<String> {
    v.as_array().map_or_else(Vec::new, |a| a.iter().map(|x| x.as_str().unwrap_or_default().to_string()).collect())
}

fn dump_entities(doc: &Drawing, record: usize) -> Value {
    let db = &doc.tables.db;
    let get = |id: usize, key: &str| db.records[id].entity.ns.get(key, Value::Null).unwrap_or(Value::Null);
    let items: Vec<Value> = layout_core::entities(db, record)
        .into_iter()
        .map(|id| {
            let ty = db.records[id].entity.dxftype.clone();
            let mut v = json!({"type": ty, "layer": get(id, "layer"), "linetype": get(id, "linetype")});
            if ty == "INSERT" {
                v["name"] = get(id, "name");
            }
            if ty == "DIMENSION" {
                v["geometry"] = get(id, "geometry");
                v["has_insert"] = json!(db.records[id].entity.ns.hasattr("insert"));
            }
            if matches!(ty.as_str(), "INSERT" | "POLYLINE") {
                v["subs"] = json!(db.records[id].extra.subs.len());
                v["seqend_layer"] = db.records[id].extra.seqend.map_or(Value::Null, |s| get(s, "layer"));
            }
            v
        })
        .collect();
    json!(items)
}

fn doc_state(doc: &Drawing) -> Res<Value> {
    let db = &doc.tables.db;
    let tables = &doc.tables;
    let name_of = |id: usize| db.records[id].entity.ns.attr("name").unwrap_or(Value::Null);
    let mut layers = serde_json::Map::new();
    for id in tables.iter_entries(LAYER) {
        layers.insert(name_of(id).as_str().unwrap_or_default().to_string(), db.records[id].entity.ns.attr("color").unwrap_or(Value::Null));
    }
    let mut linetypes = serde_json::Map::new();
    for id in tables.iter_entries(LTYPE) {
        let style = style_handle(&db.records[id]).map(|h| {
            let found = db.get(&h);
            json!({
                "name": found.map(|s| db.records[s].entity.ns.attr("name").unwrap_or(Value::Null)),
                "font": found.map(|s| db.records[s].entity.ns.attr("font").unwrap_or(Value::Null)),
                "known": found.is_some(),
            })
        });
        linetypes.insert(name_of(id).as_str().unwrap_or_default().to_string(), json!(style));
    }
    let styles: Vec<Value> = tables.iter_entries(STYLE).into_iter().map(name_of).collect();
    let shx: Vec<String> = tables.tables[STYLE].shx.iter().map(|(k, _)| k.clone()).collect();
    let mut blocks = serde_json::Map::new();
    for name in doc.blocks.block_names(tables) {
        if name.starts_with('*') {
            continue;
        }
        let record = tables.get(BLOCK_RECORD, &PyVal::Str(name.clone()))?[0];
        let display = name_of(record).as_str().unwrap_or_default().to_string();
        blocks.insert(display, dump_entities(doc, record));
    }
    let model = record_named(doc, "*Model_Space")?;
    let mut dimstyles: Vec<Value> = tables.iter_entries(DIMSTYLE).into_iter().map(name_of).collect();
    dimstyles.sort_by_key(|v| v.as_str().unwrap_or_default().to_string());
    let mut layouts = Vec::new();
    for name in doc.names_in_taborder()? {
        let layout = doc.layouts_get(&name)?;
        let ns = &db.records[layout.object].entity.ns;
        let attr = |key: &str| ns.attr(key).unwrap_or(Value::Null);
        layouts.push(json!({
            "name": name,
            "taborder": attr("taborder"),
            "plot_layout_flags": attr("plot_layout_flags"),
            "paper_width": attr("paper_width"),
            "paper_height": attr("paper_height"),
            "plot_rotation": attr("plot_rotation"),
            "entities": dump_entities(doc, layout.block_record),
        }));
    }
    Ok(json!({
        "dimstyles": dimstyles,
        "layouts": layouts,
        "modelspace": dump_entities(doc, model),
        "layers": layers,
        "linetypes": linetypes,
        "styles": styles,
        "shx": shx,
        "blocks": blocks,
    }))
}

fn import_op(imp: &mut Importer, op: &Value) -> Res<Value> {
    let rename = op["rename"].as_bool().unwrap_or(false);
    let replace = op["replace"].as_bool().unwrap_or(false);
    match text(op, "op") {
        "import_modelspace" => imp.import_modelspace(None)?,
        "import_table" => {
            let entries = op["entries"].as_array().map(|_| str_list(&op["entries"]));
            imp.import_table(text(op, "name"), entries.as_deref(), replace)?
        }
        "import_blocks" => imp.import_blocks(&str_list(&op["names"]), rename)?,
        "import_source_blocks" => {
            let names: Vec<String> = imp.source.blocks.block_names(&imp.source.tables).into_iter().filter(|n| !n.starts_with('*')).collect();
            let display: Vec<String> = names
                .iter()
                .map(|n| {
                    let record = imp.source.tables.get(BLOCK_RECORD, &PyVal::Str(n.clone()))?[0];
                    Ok(imp.source.tables.db.records[record].entity.ns.attr("name").ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default())
                })
                .collect::<Res<_>>()?;
            imp.import_blocks(&display, rename)?
        }
        "import_block" => return Ok(json!(imp.import_block(text(op, "name"), rename)?)),
        "import_entities" => {
            let record = imp.source.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".to_string()))?[0];
            let sdb = &imp.source.tables.db;
            let ids: Vec<usize> = layout_core::entities(sdb, record)
                .into_iter()
                .filter(|&id| {
                    let rec = &sdb.records[id];
                    rec.entity.dxftype == text(op, "type")
                        && op["linetype"].as_str().map_or(true, |lt| rec.entity.ns.get("linetype", json!("BYLAYER")).ok() == Some(json!(lt)))
                })
                .collect();
            imp.import_entities(&ids, None)?
        }
        "import_paperspace_layout" => return Ok(json!(imp.import_paperspace_layout(text(op, "name"))?)),
        "import_paperspace_layouts" => imp.import_paperspace_layouts()?,
        "recreate_source_layout" => return Ok(json!(imp.recreate_source_layout(text(op, "name"))?)),
        "finalize" => imp.finalize()?,
        "state" => return doc_state(imp.target),
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn run_importer(case: &Value) -> Res<Value> {
    let mut source = Drawing::load(text(case, "source").as_bytes())?;
    let mut target = Drawing::load(text(case, "target").as_bytes())?;
    let mut imp = Importer::new(&mut source, &mut target);
    let mut out = Vec::new();
    for op in case["ops"].as_array().expect("ops") {
        out.push(match import_op(&mut imp, op) {
            Ok(v) => v,
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}

fn run_case(case: &Value) -> Res<Value> {
    match text(case, "suite") {
        "dxf2code" => run_dxf2code(case),
        "tablepainter" => run_tablepainter(case),
        "importer" => run_importer(case),
        _ => Err(PyErr::Unsupported),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: addons3_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let results: Vec<Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let value = match run_case(c) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}
