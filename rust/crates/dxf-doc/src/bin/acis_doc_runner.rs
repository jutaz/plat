//! Fixture runner for document level ACIS parity (upstream test_232a..e).
//!
//! Usage: acis_doc_runner <input.json> <output.json>

use dxf_doc::acis_doc::{self, AcisState, Source};
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, Id, Res};
use dxf_doc::factories::{self, Args};
use dxf_doc::layout_core;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

struct State {
    doc: Drawing,
    st: AcisState,
    names: HashMap<String, Id>,
    handles: HashMap<String, String>,
    builder_id: String,
    date: Option<[i64; 6]>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn msp(st: &State) -> Res<Id> {
    Ok(st.doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".to_string()))?[0])
}

fn target(st: &State, step: &Value, key: &str) -> Res<Id> {
    st.names.get(s(step, key)).copied().ok_or(PyErr::KeyError)
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().expect("array").iter().map(|n| n.as_f64().expect("num")).collect()
}

fn matrix(v: &Value) -> acis_doc::Matrix {
    let mut m = [0.0; 16];
    m.copy_from_slice(&floats(v));
    m
}

fn hex_decode(text: &str) -> Vec<u8> {
    (0..text.len() / 2).map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).expect("hex")).collect()
}

fn hex_encode(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn lines(v: &Value) -> Vec<String> {
    v.as_array().expect("lines").iter().map(|l| l.as_str().expect("line").to_string()).collect()
}

fn dxftype_of(op: &str) -> &'static str {
    match op {
        "add_body" => "BODY",
        "add_region" => "REGION",
        "add_3dsolid" => "3DSOLID",
        "add_surface" => "SURFACE",
        "add_extruded_surface" => "EXTRUDEDSURFACE",
        "add_lofted_surface" => "LOFTEDSURFACE",
        "add_revolved_surface" => "REVOLVEDSURFACE",
        "add_swept_surface" => "SWEPTSURFACE",
        _ => "BODY",
    }
}

fn attribs_of(step: &Value) -> Vec<(String, Value)> {
    match step.get("dxfattribs") {
        Some(Value::Object(map)) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => Vec::new(),
    }
}

fn last_insert(st: &State) -> Res<Value> {
    let layout = msp(st)?;
    let db = &st.doc.tables.db;
    let insert = *db.records[layout].extra.space.last().ok_or(PyErr::IndexError)?;
    let ns = &db.alive(insert)?.entity.ns;
    let attr = |key: &str| ns.attr(key).map_err(ns_err);
    let name = attr("name")?.as_str().unwrap_or_default().to_string();
    let block0 = match st.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.clone())) {
        Ok(ids) if !ids.is_empty() => match db.records[ids[0]].extra.space.first() {
            Some(first) => json!(st.names.iter().find(|(_, id)| *id == first).map_or("?", |(n, _)| n.as_str())),
            None => Value::Null,
        },
        _ => Value::Null,
    };
    Ok(json!({
        "dxftype": db.records[insert].entity.dxftype,
        "name_u": name.starts_with("*U"),
        "insert": attr("insert")?,
        "scale": [attr("xscale")?, attr("yscale")?, attr("zscale")?],
        "rotation": attr("rotation")?,
        "extrusion": attr("extrusion")?,
        "block0": block0,
    }))
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        "add_body" | "add_region" | "add_3dsolid" | "add_surface" | "add_extruded_surface" | "add_lofted_surface" | "add_revolved_surface" | "add_swept_surface" => {
            let layout = msp(st)?;
            let id = acis_doc::add_acis(&mut st.doc, &mut st.st, layout, dxftype_of(op), attribs_of(step))?;
            register(st, step, id)?;
        }
        "add_line" => {
            let layout = msp(st)?;
            let mut args = Args::default();
            for key in ["a", "b"] {
                args.positional.push(PyVal::from_json(&step[key])?);
            }
            let version = st.doc.version.clone();
            let id = factories::add(&mut st.doc.tables.db, &version, layout, op, &args, &Vec::new())?;
            register(st, step, id)?;
        }
        "new_entity" => {
            let layout = msp(st)?;
            let id = acis_doc::new_entity(&mut st.doc, &mut st.st, layout, s(step, "type"), attribs_of(step))?;
            register(st, step, id)?;
        }
        "virtual_body" => {
            let id = acis_doc::virtual_body(&mut st.doc, &mut st.st)?;
            register(st, step, id)?;
        }
        "get_dxf" => {
            let id = target(st, step, "ref")?;
            return Ok(st.doc.tables.db.alive(id)?.entity.ns.attr(s(step, "key")).map_err(ns_err)?);
        }
        "has_dxf" => {
            let id = target(st, step, "ref")?;
            return Ok(json!(st.doc.tables.db.alive(id)?.entity.ns.hasattr(s(step, "key"))));
        }
        "set_dxf" => {
            let id = target(st, step, "ref")?;
            st.doc.tables.db.alive_mut(id)?.entity.ns.set(s(step, "key"), step["value"].clone()).map_err(ns_err)?;
        }
        "set_sat" => {
            let id = target(st, step, "ref")?;
            acis_doc::set_sat(&mut st.doc, id, lines(&step["lines"]))?;
        }
        "get_sat" => {
            let id = target(st, step, "ref")?;
            return Ok(json!(acis_doc::get_sat(&st.doc, id)?));
        }
        "tostring" => {
            let id = target(st, step, "ref")?;
            return Ok(json!(acis_doc::tostring(&st.doc, &mut st.st, id)?));
        }
        "set_sab" => {
            let id = target(st, step, "ref")?;
            acis_doc::set_sab(&mut st.st, id, hex_decode(s(step, "hex")));
        }
        "get_sab" => {
            let id = target(st, step, "ref")?;
            return Ok(json!(hex_encode(&acis_doc::get_sab(&st.doc, &mut st.st, id)?)));
        }
        "has_binary" => {
            let id = target(st, step, "ref")?;
            return Ok(json!(acis_doc::has_binary(&st.doc, &mut st.st, id)));
        }
        "copy" => {
            let id = target(st, step, "ref")?;
            let new = acis_doc::copy(&mut st.doc, &mut st.st, id)?;
            st.names.insert(s(step, "as").to_string(), new);
        }
        "uid_check" => {
            let id = target(st, step, "ref")?;
            let uid = |id: Id, st: &State| -> Res<Value> { st.doc.tables.db.alive(id)?.entity.ns.attr("uid").map_err(ns_err) };
            let value = uid(id, st)?;
            let text = value.as_str();
            let shape = text.is_some_and(|t| t.len() == 38 && t.starts_with('{') && t.ends_with('}'));
            let other = match step.get("other") {
                Some(o) => {
                    let other = *st.names.get(o.as_str().expect("other")).ok_or(PyErr::KeyError)?;
                    json!(value != uid(other, st)?)
                }
                None => Value::Null,
            };
            return Ok(json!([text.is_some(), shape, other]));
        }
        "get_matrix" => {
            let id = target(st, step, "ref")?;
            return Ok(json!(acis_doc::get_matrix(&st.doc, id, s(step, "name"))?.to_vec()));
        }
        "set_matrix" => {
            let id = target(st, step, "ref")?;
            acis_doc::set_matrix(&mut st.doc, id, s(step, "name"), matrix(&step["m"]))?;
        }
        "tt_get" => {
            let id = target(st, step, "ref")?;
            return Ok(match st.st.body(id).tt {
                Some(m) => json!(m.to_vec()),
                None => Value::Null,
            });
        }
        "tt_set" => {
            let id = target(st, step, "ref")?;
            acis_doc::tt_set(&mut st.st, id, Some(matrix(&step["m"])));
        }
        "tt_transform" => {
            let id = target(st, step, "ref")?;
            acis_doc::tt_add(&mut st.st, id, matrix(&step["m"]));
        }
        "tt_apply" => {
            let id = target(st, step, "ref")?;
            return Ok(json!(acis_doc::tt_apply(&mut st.doc, &mut st.st, id)?));
        }
        "last_insert" => return last_insert(st),
        "msp_len" => return Ok(json!(layout_core::len(&st.doc.tables.db, msp(st)?))),
        "blocks_u" => {
            let mut out = Vec::new();
            for id in st.doc.tables.iter_entries(BLOCK_RECORD) {
                if let Value::String(name) = st.doc.tables.db.alive(id)?.entity.ns.attr("name").map_err(ns_err)? {
                    if name.starts_with("*U") {
                        out.push(name);
                    }
                }
            }
            return Ok(json!(out));
        }
        "export_dxf" => {
            let id = target(st, step, "ref")?;
            let source = if s(step, "src") == "sab" { Source::Sab(hex_decode(s(step, "data"))) } else { Source::Sat(lines(&step["data"])) };
            let (mut model, bodies) = acis_doc::load_source(&source, &st.builder_id)?;
            acis_doc::export_dxf(&mut st.doc, &mut st.st, id, &mut model, &bodies, &st.builder_id, st.date)?;
        }
        "render_3dsolid" => {
            // MeshBuilder.render_3dsolid(msp, dxfattribs): add_3dsolid, body_from_mesh, acis.export_dxf
            let layout = msp(st)?;
            let id = acis_doc::add_acis(&mut st.doc, &mut st.st, layout, "3DSOLID", attribs_of(step))?;
            let mesh = if let Some(center) = step.get("cube").and_then(Value::as_bool) {
                dxf_render::mesh::cube(center)
            } else {
                let vs = step["vertices"].as_array().expect("vertices").iter().map(|v| {
                    let a = floats(v);
                    dxf_math::Vec3::from_xyz(a[0], a[1], a[2])
                });
                let faces = step["faces"].as_array().expect("faces").iter().map(|f| f.as_array().expect("face").iter().map(|i| i.as_u64().expect("index") as usize).collect()).collect();
                dxf_render::mesh::MeshBuilder::from_parts(vs.collect(), faces)
            };
            let mut model = dxf_acis::entities::Model::default();
            let body = dxf_acis::mesh::body_from_mesh(&mut model, &mesh, 6).map_err(|_| PyErr::Unsupported)?;
            acis_doc::export_dxf(&mut st.doc, &mut st.st, id, &mut model, &[body], &st.builder_id, st.date)?;
            register(st, step, id)?;
        }
        "trace_entities" => {
            // LinearTrace.virtual_entities(dxftype, dxfattribs, doc) + msp.add_entity of the first `add` entities
            let dxftype = s(step, "dxftype");
            if !matches!(dxftype, "SOLID" | "TRACE" | "3DFACE") {
                return Err(PyErr::TypeError);
            }
            let mut trace = dxf_tools::render_small::trace::LinearTrace::default();
            for sta in step["stations"].as_array().expect("stations") {
                let p = floats(&sta[0]);
                trace.add_station(dxf_math::Vec2::from_xy(p[0], p[1]), sta[1].as_f64().expect("width"), sta.get(2).and_then(Value::as_f64));
            }
            let faces = trace.faces().map_err(|_| PyErr::Unsupported)?;
            let layout = msp(st)?;
            let mut handles = Vec::new();
            for (n, face) in faces.iter().enumerate() {
                let mut attribs = attribs_of(step);
                for i in 0..4 {
                    let src = if dxftype != "3DFACE" && i >= 2 { 5 - i } else { i };
                    attribs.retain(|(k, _)| k != &format!("vtx{i}"));
                    attribs.push((format!("vtx{i}"), json!([face[src].x, face[src].y, 0.0])));
                }
                let id = dxf_doc::entities::create_db_entry(&mut st.doc.tables.db, dxftype, attribs)?;
                handles.push(json!({"type": dxftype, "in_db": st.doc.tables.db.handle_of(id)?.is_some()}));
                if step.get("add").and_then(Value::as_u64).map_or(false, |a| (n as u64) < a) {
                    layout_core::add_entity(&mut st.doc.tables.db, layout, id)?;
                }
            }
            return Ok(json!({"entities": handles, "msp_len": layout_core::len(&st.doc.tables.db, layout)}));
        }
        "load_dxf" => {
            let id = target(st, step, "ref")?;
            return Ok(json!(acis_doc::load_dxf(&mut st.doc, &mut st.st, id, &st.builder_id)?));
        }
        "acds_data" => {
            return Ok(match st.handles.get(s(step, "ref")) {
                Some(handle) => json!(hex_encode(&acis_doc::acds_data(&st.doc, handle))),
                None => json!(""),
            });
        }
        "delete" => {
            let id = target(st, step, "ref")?;
            let layout = msp(st)?;
            acis_doc::delete(&mut st.doc, &mut st.st, layout, id)?;
        }
        "write" => {
            acis_doc::prepare_write(&mut st.doc, &mut st.st)?;
            return Ok(json!(st.doc.write_string()?));
        }
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn register(st: &mut State, step: &Value, id: Id) -> Res<()> {
    let name = s(step, "as").to_string();
    if let Some(handle) = st.doc.tables.db.handle_of(id)? {
        st.handles.insert(name.clone(), handle);
    }
    st.names.insert(name, id);
    Ok(())
}

fn run_case(case: &Value) -> Res<Value> {
    let doc = Drawing::new(s(case, "version"))?;
    let date = case.get("date").and_then(Value::as_array).map(|d| {
        let mut out = [0i64; 6];
        for (slot, v) in out.iter_mut().zip(d) {
            *slot = v.as_i64().unwrap_or(0);
        }
        out
    });
    let mut st = State { doc, st: AcisState::default(), names: HashMap::new(), handles: HashMap::new(), builder_id: s(case, "builder_id").to_string(), date };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match run_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: acis_doc_runner <input.json> <output.json>");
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
