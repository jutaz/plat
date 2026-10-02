//! Fixture runner for the 04/05 leftovers lane (new() versions, safe block
//! deletion, objects-section audit, load round trip): replays an op-script
//! on `Drawing::new(version)`.
//!
//! Usage: misc_doc2_runner <input.json> <output.json>

use dxf_doc::audit::Auditor;
use dxf_doc::dict_api::{dict_add_entity, dict_keys};
use dxf_doc::drawing::Drawing;
use dxf_doc::entities::new_gfx;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories::{self, Args};
use dxf_doc::layout_core;
use dxf_doc::misc_doc;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

struct State {
    doc: Drawing,
    names: HashMap<String, Id>,
    auditor: Option<Auditor>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn named(st: &State, step: &Value, key: &str) -> Res<Id> {
    st.names.get(s(step, key)).copied().ok_or(PyErr::KeyError)
}

fn msp(st: &State) -> Res<Id> {
    Ok(st.doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".to_string()))?[0])
}

fn bind(st: &mut State, step: &Value, id: Id) {
    if let Some(name) = step.get("as").and_then(Value::as_str) {
        st.names.insert(name.to_string(), id);
    }
}

fn point(x: i64, y: i64) -> PyVal {
    PyVal::Tuple(vec![PyVal::Int(x), PyVal::Int(y)])
}

fn layout_summary(st: &State, record: Id) -> Value {
    let db = &st.doc.tables.db;
    json!(layout_core::entities(db, record).into_iter().map(|e| db.records[e].entity.dxftype.clone()).collect::<Vec<_>>())
}

fn roundtrip(st: &mut State, version: &str) -> Res<Value> {
    let version_key = st.doc.version.clone();
    let record = msp(st)?;
    let mut args = Args::default();
    args.positional.extend([point(0, 0), point(1, 0)]);
    factories::add(&mut st.doc.tables.db, &version_key, record, "add_line", &args, &Vec::new())?;
    let psp = st.doc.layout_api_get("")?.block_record;
    let mut args = Args::default();
    args.positional.extend([point(0, 0), PyVal::Int(1)]);
    factories::add(&mut st.doc.tables.db, &version_key, psp, "add_circle", &args, &Vec::new())?;
    let resolved = Drawing::new(version)?.version;
    st.doc.header.set_item("$ACADVER", &PyVal::Str(resolved.clone()))?;
    st.doc.version = resolved;
    let text = st.doc.write_string()?;
    let mut loaded = Drawing::load(text.as_bytes())?;
    let msp = loaded.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".to_string()))?[0];
    let psp = loaded.layout_api_get("")?.block_record;
    let st2 = State { doc: loaded, names: HashMap::new(), auditor: None };
    Ok(json!({"msp": layout_summary(&st2, msp), "psp": layout_summary(&st2, psp)}))
}

fn gfx_err(e: &'static str) -> PyErr {
    match e {
        "DXFValueError" => PyErr::DxfValueError,
        "ValueError" => PyErr::ValueError,
        _ => PyErr::TypeError,
    }
}

fn gfx_of(v: &Value) -> Res<dxf_tools::gfxattribs::GfxAttribs> {
    let Value::Object(map) = v else { return Err(PyErr::TypeError) };
    dxf_tools::gfxattribs::GfxAttribs::from_dict(map).map_err(gfx_err)
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    let version = st.doc.version.clone();
    let value = match op {
        "dxfversion" => json!(st.doc.version),
        "new_block" => {
            let Drawing { tables, blocks, .. } = &mut st.doc;
            blocks.new_block(tables, &PyVal::Str(s(step, "name").to_string()), &point(0, 0), Vec::new())?;
            Value::Null
        }
        "add_insert" => {
            let record = msp(st)?;
            let mut args = Args::default();
            args.positional.extend([PyVal::Str(s(step, "block").to_string()), point(0, 0)]);
            factories::add(&mut st.doc.tables.db, &version, record, "add_blockref", &args, &Vec::new())?;
            Value::Null
        }
        "block_count" => json!(st.doc.blocks.len(&st.doc.tables)),
        "block_names" => {
            let mut names = st.doc.blocks.block_names(&st.doc.tables);
            names.sort();
            json!(names)
        }
        "delete_block" => {
            st.doc.blocks_delete_block(s(step, "name"), step["safe"].as_bool().unwrap_or(true))?;
            Value::Null
        }
        "delete_all_blocks" => {
            st.doc.blocks_delete_all_blocks()?;
            Value::Null
        }
        "roundtrip" => roundtrip(st, s(step, "to"))?,
        "stray_point" => {
            let id = st.doc.tables.db.push(new_gfx("POINT", Vec::new())?);
            st.doc.objects.add_object(id);
            Value::Null
        }
        "objects_len" => json!(st.doc.objects.len()),
        "audit" => {
            let mut auditor = Auditor::new(&st.doc)?;
            auditor.run(&mut st.doc)?;
            let fixes = auditor.fixes.len();
            st.auditor = Some(auditor);
            json!(fixes)
        }
        "root" => {
            let root = st.doc.rootdict;
            bind(st, step, root);
            Value::Null
        }
        "add_new_dict" => {
            let d = named(st, step, "d")?;
            let id = st.doc.dict_add_new_dict(d, s(step, "key"), true)?;
            bind(st, step, id);
            Value::Null
        }
        "required_dict" => {
            let d = named(st, step, "d")?;
            let id = st.doc.dict_get_required_dict(d, s(step, "key"), true)?;
            bind(st, step, id);
            Value::Null
        }
        "add_dict_var" => {
            let d = named(st, step, "d")?;
            let id = st.doc.dict_add_dict_var(d, s(step, "key"), s(step, "value"))?;
            bind(st, step, id);
            Value::Null
        }
        "objects_add_dictionary" => {
            let id = st.doc.objects_add_dictionary("0", true)?;
            bind(st, step, id);
            Value::Null
        }
        "set_entry" => {
            let (d, e) = (named(st, step, "d")?, named(st, step, "ref")?);
            dict_add_entity(&mut st.doc.tables.db, d, s(step, "key"), e)?;
            Value::Null
        }
        "dict_len" => {
            let d = named(st, step, "d")?;
            json!(dict_keys(&mut st.doc.tables.db, d)?.len())
        }
        "discard_owner" => {
            let id = named(st, step, "ref")?;
            st.doc.tables.db.records[id].entity.ns.discard("owner");
            Value::Null
        }
        "owner_is_root" => {
            let id = named(st, step, "ref")?;
            let owner = st.doc.tables.db.alive(id)?.entity.ns.get("owner", Value::Null).map_err(dxf_doc::entitydb::ns_err)?;
            json!(owner == json!(st.doc.tables.db.handle_of(st.doc.rootdict)?))
        }
        "revcloud" => {
            let record = msp(st)?;
            let verts: Vec<(f64, f64)> = step["vertices"].as_array().expect("vertices").iter().map(|v| (v[0].as_f64().unwrap(), v[1].as_f64().unwrap())).collect();
            let id = misc_doc::revcloud_add_entity(&mut st.doc, record, &verts, step["segment_length"].as_f64().unwrap(), true)?;
            bind(st, step, id);
            Value::Null
        }
        "is_revcloud" => json!(misc_doc::is_revcloud(&st.doc, named(st, step, "ref")?)),
        "has_appid" => json!(st.doc.tables.has(dxf_doc::tables::APPID, &PyVal::Str(s(step, "name").to_string()))?),
        "lw_points" => json!(st.doc.tables.db.records[named(st, step, "ref")?].extra.lw),
        "add_attdef" => {
            let block = st.doc.blocks.get(&st.doc.tables, &PyVal::Str(s(step, "block").to_string()))?.ok_or(PyErr::KeyError)?;
            let id = dxf_doc::factories_more::add_attdef(&mut st.doc, block, s(step, "tag"))?;
            bind(st, step, id);
            Value::Null
        }
        "embed_mtext" => {
            let attdef = named(st, step, "ref")?;
            misc_doc::attdef_embed_mtext(&mut st.doc, attdef, &step["insert"], s(step, "text"))?;
            Value::Null
        }
        "add_blockref" => {
            let record = msp(st)?;
            let mut args = Args::default();
            args.positional.extend([PyVal::Str(s(step, "block").to_string()), PyVal::from_json(&step["at"])?]);
            let id = factories::add(&mut st.doc.tables.db, &version, record, "add_blockref", &args, &Vec::new())?;
            bind(st, step, id);
            Value::Null
        }
        "auto_attribs" => {
            let insert = named(st, step, "ref")?;
            let values: Vec<(String, String)> = step["values"].as_object().expect("values").iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect();
            misc_doc::add_auto_attribs_embedded(&mut st.doc, insert, &values)?;
            Value::Null
        }
        "attrib_info" => {
            let insert = named(st, step, "ref")?;
            let attrib = st.doc.tables.db.alive(insert)?.extra.subs[step["index"].as_u64().unwrap_or(0) as usize];
            misc_doc::text_info(&st.doc, attrib)?
        }
        "text_info" => misc_doc::text_info(&st.doc, named(st, step, "ref")?)?,
        "gfx_load_header" => misc_doc::gfx_load_from_header(&st.doc).map_err(gfx_err)?.snapshot(),
        "gfx_write_header" => {
            let g = gfx_of(&step["attribs"])?;
            misc_doc::gfx_write_to_header(&mut st.doc, &g)?;
            let get = |var: &str| st.doc.header.get_item(var).and_then(|v| dxf_doc::tables::to_json(&v));
            json!({"CLAYER": get("$CLAYER")?, "CECOLOR": get("$CECOLOR")?, "CELTYPE": get("$CELTYPE")?, "CELWEIGHT": get("$CELWEIGHT")?, "CELTSCALE": get("$CELTSCALE")?})
        }
        "new_layer" | "new_linetype" => {
            let idx = if op == "new_layer" { dxf_doc::tables::LAYER } else { dxf_doc::tables::LTYPE };
            st.doc.tables.new_op(idx, &PyVal::Str(s(step, "name").to_string()), Vec::new())?;
            Value::Null
        }
        "gfx_entity" => {
            let attribs = gfx_of(&step["attribs"])?;
            let items: Vec<(String, Value)> = attribs.items(false).into_iter().map(|(k, v)| (k.to_string(), v)).collect();
            let id = st.doc.tables.db.push(new_gfx(s(step, "type"), items)?);
            bind(st, step, id);
            Value::Null
        }
        "gfx_from_entity" => misc_doc::gfx_from_entity(&st.doc, named(st, step, "ref")?).map_err(gfx_err)?.snapshot(),
        "update_from_gfx" => {
            let id = named(st, step, "ref")?;
            for (k, v) in gfx_of(&step["attribs"])?.items(false) {
                st.doc.tables.db.set_ns(id, k, v)?;
            }
            let ns = &st.doc.tables.db.alive(id)?.entity.ns;
            let mut out = serde_json::Map::new();
            for key in ["layer", "color", "true_color", "transparency", "linetype", "lineweight", "ltscale"] {
                out.insert(key.to_string(), ns.get(key, Value::Null).map_err(dxf_doc::entitydb::ns_err)?);
            }
            Value::Object(out)
        }
        "alive" => json!(st.doc.tables.db.records[named(st, step, "ref")?].entity.alive),
        _ => return Err(PyErr::Unsupported),
    };
    Ok(value)
}

fn run_case(case: &Value) -> Res<Vec<Value>> {
    let mut st = State { doc: Drawing::new(s(case, "version"))?, names: HashMap::new(), auditor: None };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match run_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(out)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: misc_doc2_runner <input.json> <output.json>");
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
