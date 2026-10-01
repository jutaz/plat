//! Fixture runner for the Drawing-backed parts of upstream test_236 / test_237
//! (MLEADERSTYLE audit, MLINE styles, `add_mline`, `set_style`, `MLine.audit`,
//! `virtual_entities`, unbound entities).
//!
//! Case: `{"id", "version", "steps": [...]}`; after every step the runner
//! reports `result`, `fixes`, `errors` (`[code, message]`) and a `state` dump of
//! every named entity.
//!
//! Usage: mline_doc_runner <input.json> <output.json>

use dxf_doc::audit::{Auditor, ErrorEntry};
use dxf_doc::docops;
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, Id, Res};
use dxf_doc::factories::{self, Attribs};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use dxf_doc::xref;
use dxf_math::Vec3;
use dxf_mleader::doc;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;

struct State {
    doc: Drawing,
    auditor: Auditor,
    names: BTreeMap<String, Id>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn vec3(v: &Value) -> Vec3 {
    let a = v.as_array().expect("vec");
    let f = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    Vec3::from_xyz(f(0), f(1), f(2))
}

fn attribs_of(step: &Value) -> Res<Attribs> {
    let Some(Value::Object(map)) = step.get("attribs") else { return Ok(Vec::new()) };
    map.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect()
}

fn entries(list: &[ErrorEntry]) -> Value {
    json!(list.iter().map(|e| json!([e.code, e.message])).collect::<Vec<_>>())
}

fn id_of(st: &State, step: &Value) -> Res<Id> {
    st.names.get(s(step, "ref")).copied().ok_or(PyErr::KeyError)
}

fn jv(v: [f64; 3]) -> Value {
    json!(v)
}

fn dump(st: &State, id: Id) -> Value {
    let db = &st.doc.tables.db;
    let record = &db.records[id];
    if !record.entity.alive {
        return json!({"alive": false});
    }
    let ns = &record.entity.ns;
    let mut out = Map::new();
    out.insert("alive".into(), json!(true));
    out.insert("type".into(), json!(record.entity.dxftype));
    let keys: &[&str] = match record.entity.dxftype.as_str() {
        "MLINE" => &["style_name", "style_handle", "style_element_count", "scale_factor", "justification", "flags", "extrusion"],
        "MLINESTYLE" => &["name", "flags", "start_angle", "end_angle"],
        "MLEADERSTYLE" => &["text_style_handle", "arrow_head_handle", "block_record_handle"],
        _ => &["style_handle"],
    };
    for key in keys {
        out.insert((*key).into(), ns.attr(key).unwrap_or(Value::Null));
    }
    if record.entity.dxftype == "MLINE" {
        out.insert("count".into(), json!(record.extra.mline.len()));
        let start = record.extra.mline.first().map_or([0.0; 3], |v| v.location);
        out.insert("start_location".into(), jv(start));
        let vertices: Vec<Value> = record
            .extra
            .mline
            .iter()
            .map(|v| {
                json!({
                    "location": jv(v.location), "line_direction": jv(v.line_direction),
                    "miter_direction": jv(v.miter_direction),
                    "line_params": v.line_params, "fill_params": v.fill_params,
                })
            })
            .collect();
        out.insert("vertices".into(), json!(vertices));
    }
    if record.entity.dxftype == "MLINESTYLE" {
        let elements = doc::elements(db, id).map(|e| e.clone()).unwrap_or_default();
        let rows: Vec<Value> = elements
            .iter()
            .map(|e| {
                let value = |t: &dxf_codec::tag::TagValue| match t {
                    dxf_codec::tag::TagValue::Str(s) => json!(s),
                    dxf_codec::tag::TagValue::Int(i) => json!(i),
                    dxf_codec::tag::TagValue::Float(f) => json!(f),
                };
                json!([value(&e[0]), value(&e[1]), value(&e[2])])
            })
            .collect();
        out.insert("elements".into(), json!(rows));
    }
    Value::Object(out)
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    match s(step, "op") {
        "mline_style" => {
            let id = xref::collection_new(&mut st.doc, "ACAD_MLINESTYLE", "MLINESTYLE", s(step, "name"))?;
            for offset in step["offsets"].as_array().cloned().unwrap_or_default() {
                doc::append_element(&mut st.doc.tables.db, id, offset.as_f64().expect("offset"), 0, "BYLAYER")?;
            }
            st.names.insert(s(step, "as").into(), id);
        }
        "get_mline_style" => {
            let id = xref::collection_get(&mut st.doc, "ACAD_MLINESTYLE", s(step, "name"))?.ok_or(PyErr::Unsupported)?;
            st.names.insert(s(step, "as").into(), id);
        }
        "mleader_style" => {
            let id = docops::new_mleader_style(&mut st.doc, s(step, "name"), &[])?;
            st.names.insert(s(step, "as").into(), id);
        }
        "add_mline" => {
            let record = st.doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".into()))?[0];
            let vertices = step["vertices"].as_array().cloned().unwrap_or_default().iter().map(vec3).collect();
            let close = step["close"].as_bool().unwrap_or(false);
            let id = doc::add_mline(&mut st.doc, record, vertices, close, attribs_of(step)?)?;
            st.names.insert(s(step, "as").into(), id);
        }
        "new_virtual" => {
            let id = factories::new_virtual(&mut st.doc.tables.db, s(step, "type"), &attribs_of(step)?)?;
            st.names.insert(s(step, "as").into(), id);
        }
        "set_style" => {
            let id = id_of(st, step)?;
            doc::set_style(&mut st.doc, id, s(step, "name"))?
        }
        "set_attr" => {
            let id = id_of(st, step)?;
            st.doc.tables.db.set_ns(id, s(step, "key"), step["value"].clone())?;
        }
        "set_vertex" => {
            let id = id_of(st, step)?;
            let index = step["index"].as_u64().expect("index") as usize;
            let vertex = &mut st.doc.tables.db.alive_mut(id)?.extra.mline[index];
            match s(step, "field") {
                "line_direction" => vertex.line_direction = [vec3(&step["value"]).x, vec3(&step["value"]).y, vec3(&step["value"]).z],
                "miter_direction" => vertex.miter_direction = [vec3(&step["value"]).x, vec3(&step["value"]).y, vec3(&step["value"]).z],
                "line_params" => vertex.line_params = serde_json::from_value(step["value"].clone()).expect("params"),
                other => panic!("unknown vertex field {other}"),
            }
        }
        "new_auditor" => st.auditor = Auditor::new(&st.doc)?,
        "audit" => {
            let id = id_of(st, step)?;
            match st.doc.tables.db.records[id].entity.dxftype.as_str() {
                "MLINE" => doc::audit_mline(&mut st.auditor, &mut st.doc, id)?,
                "MLEADERSTYLE" => doc::audit_mleader_style(&mut st.auditor, &mut st.doc, id)?,
                _ => st.auditor.audit_entity(&mut st.doc.tables, id)?,
            }
        }
        "style_is_none" => {
            let id = id_of(st, step)?;
            return Ok(json!(doc::style_of(&mut st.doc, id)?.is_none()));
        }
        "ordered_indices" => {
            let offsets: Vec<f64> = step["offsets"].as_array().expect("offsets").iter().map(|v| v.as_f64().expect("f")).collect();
            return Ok(json!(doc::ordered_indices(&offsets)));
        }
        "virtual_entities" => {
            let id = id_of(st, step)?;
            let source = st.doc.tables.db.handle_of(id)?;
            let mut list = doc::virtual_entities(&mut st.doc, id)?;
            for e in &mut list {
                e["source"] = json!(source);
            }
            return Ok(json!(list));
        }
        other => panic!("unknown op {other}"),
    }
    Ok(Value::Null)
}

fn run_case(case: &Value) -> Res<Value> {
    let doc = Drawing::new(s(case, "version"))?;
    let auditor = Auditor::new(&doc)?;
    let mut st = State { doc, auditor, names: BTreeMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        let result = match run_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        };
        let state: Map<String, Value> = st.names.iter().map(|(k, id)| (k.clone(), dump(&st, *id))).collect();
        out.push(json!({
            "result": result,
            "fixes": entries(&st.auditor.fixes),
            "errors": entries(&st.auditor.errors),
            "state": state,
        }));
    }
    let _ = ns_err;
    Ok(json!(out))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("input")).expect("json");
    let results: Vec<Value> = input["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let value = match run_case(c) {
                Ok(v) => v,
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).expect("output");
}
