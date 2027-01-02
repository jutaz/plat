//! Fixture runner for HATCH parity (upstream test_229a/229b): replays an
//! op-script on `Drawing::new(version)` and reports one result per step.
//!
//! Usage: hatch_doc_runner <input.json> <output.json>

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories::{self, Attribs};
use dxf_doc::hatch::{Gradient, PatternLine, SplineArgs};
use dxf_doc::hatch_doc::{self, PatternFill};
use dxf_doc::hatch_geom;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::BLOCK_RECORD;
use dxf_doc::world::entity_view;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;

struct State {
    doc: Drawing,
    names: HashMap<String, Id>,
    /// Entities Python holds without document (`Hatch.new()`, `from_text`, `doc = None`).
    virtual_ids: HashSet<Id>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn pt(v: &Value) -> [f64; 2] {
    [f(&v[0]), f(&v[1])]
}

fn pts(v: &Value) -> Vec<[f64; 2]> {
    v.as_array().expect("points").iter().map(pt).collect()
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().expect("floats").iter().map(f).collect()
}

fn rgb(v: &Value) -> [i64; 3] {
    [v[0].as_i64().expect("r"), v[1].as_i64().expect("g"), v[2].as_i64().expect("b")]
}

fn opt<'a>(step: &'a Value, key: &str) -> Option<&'a Value> {
    step.get(key).filter(|v| !v.is_null())
}

fn id_of(st: &State, key: &str) -> Res<Id> {
    st.names.get(key).copied().ok_or(PyErr::KeyError)
}

fn target(st: &State, step: &Value) -> Res<Id> {
    id_of(st, s(step, "ref"))
}

fn record_of(st: &State, layout: &str) -> Res<Id> {
    let name = if layout == "msp" { "*Model_Space" } else { layout };
    Ok(st.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
}

fn to_attribs(step: &Value, key: &str) -> Res<Attribs> {
    let Some(Value::Object(map)) = step.get(key) else { return Ok(Vec::new()) };
    map.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect()
}

fn definition(v: &Value) -> Vec<PatternLine> {
    v.as_array()
        .expect("definition")
        .iter()
        .map(|l| PatternLine { angle: f(&l[0]), base_point: pt(&l[1]), offset: pt(&l[2]), dashes: floats(&l[3]) })
        .collect()
}

fn ns_set(st: &mut State, id: Id, key: &str, value: Value) -> Res<()> {
    st.doc.tables.db.set_ns(id, key, value)
}

fn add_lwpolyline(st: &mut State, layout: Id) -> Res<Id> {
    let id = factories::new_entity(&mut st.doc.tables.db, layout, "LWPOLYLINE", &Vec::new())?;
    let db = &mut st.doc.tables.db;
    db.records[id].extra.lw = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].iter().map(|p| [p[0], p[1], 0.0, 0.0, 0.0]).collect();
    db.set_ns(id, "flags", json!(1))?;
    Ok(id)
}

fn spline_args(step: &Value) -> SplineArgs {
    let mut a = SplineArgs::default();
    a.fit_points = opt(step, "fit_points").map(pts);
    a.control_points = opt(step, "control_points").map(pts);
    a.knots = opt(step, "knots").map(floats);
    a.weights = opt(step, "weights").map(floats);
    a.start_tangent = opt(step, "start_tangent").map(pt);
    a.end_tangent = opt(step, "end_tangent").map(pt);
    if let Some(v) = opt(step, "degree") {
        a.degree = v.as_i64().expect("degree");
    }
    if let Some(v) = opt(step, "periodic") {
        a.periodic = v.as_i64().expect("periodic");
    }
    a
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        "noop" => {}
        "header" => st.doc.header.set_item(s(step, "var"), &PyVal::from_json(&step["value"])?)?,
        "new" | "from_text" => {
            let id = if op == "new" { hatch_doc::new_docless(&mut st.doc)? } else { hatch_doc::from_text(&mut st.doc, s(step, "text"))? };
            st.virtual_ids.insert(id);
            st.names.insert(s(step, "as").to_string(), id);
        }
        "add_hatch" => {
            let layout = record_of(st, s(step, "layout"))?;
            let color = opt(step, "color").map_or(7, |v| v.as_i64().expect("color"));
            let id = hatch_doc::add_hatch(&mut st.doc, layout, color, to_attribs(step, "dxfattribs")?)?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "add_lwpolyline" => {
            let layout = record_of(st, s(step, "layout"))?;
            let id = add_lwpolyline(st, layout)?;
            st.names.insert(s(step, "as").to_string(), id);
        }
        "set_attr" => {
            let id = target(st, step)?;
            ns_set(st, id, s(step, "name"), step["value"].clone())?;
        }
        "detach" => {
            let id = target(st, step)?;
            st.virtual_ids.insert(id);
        }
        "destroy" => {
            let id = target(st, step)?;
            st.doc.tables.db.destroy_tree(id);
        }
        "seeds" => {
            let id = target(st, step)?;
            hatch_doc::set_seed_points(&mut st.doc, id, pts(&step["points"]))?;
        }
        "clear_paths" => {
            let id = target(st, step)?;
            hatch_doc::hatch_mut(&mut st.doc, id)?.paths.clear();
        }
        "polyline_path" => {
            let id = target(st, step)?;
            let vertices: Vec<Vec<f64>> = step["vertices"].as_array().expect("vertices").iter().map(floats).collect();
            let closed = opt(step, "closed").map_or(true, |v| v.as_bool().expect("closed"));
            let flags = opt(step, "flags").map(|v| v.as_i64().expect("flags"));
            hatch_doc::hatch_mut(&mut st.doc, id)?.add_polyline_path(&vertices, closed, flags)?;
        }
        "edge_path" => {
            let id = target(st, step)?;
            let flags = opt(step, "flags").map(|v| v.as_i64().expect("flags"));
            hatch_doc::hatch_mut(&mut st.doc, id)?.add_edge_path(flags);
        }
        "edge_line" | "edge_arc" | "edge_ellipse" | "edge_spline" | "edge_spline_frame" | "edge_set" => {
            let id = target(st, step)?;
            let path = step["path"].as_i64().expect("path");
            let path = usize::try_from(path).map_err(|_| PyErr::IndexError)?;
            edge_op(&mut st.doc, id, op, path, step)?;
        }
        "edge_export" => {
            let id = target(st, step)?;
            let path = step["path"].as_i64().expect("path") as usize;
            let text = hatch_doc::export_edge(&mut st.doc, id, path, step["edge"].as_i64().expect("edge"), s(step, "version"))?;
            return Ok(json!(text));
        }
        "export" => {
            let id = target(st, step)?;
            return Ok(json!(hatch_doc::export_one(&mut st.doc, id, s(step, "version"))?));
        }
        "view" => {
            let id = target(st, step)?;
            return entity_view(&st.doc.tables, id);
        }
        "flags" => {
            let id = target(st, step)?;
            let solid = hatch_doc::has_solid_fill(&st.doc, id)?;
            let gradient = hatch_doc::hatch_mut(&mut st.doc, id)?.gradient.is_some();
            return Ok(json!({"solid": solid, "gradient": gradient, "pattern": !solid}));
        }
        "set_pattern_fill" => {
            let id = target(st, step)?;
            let int = |key: &str, default: i64| opt(step, key).map_or(default, |v| v.as_i64().expect("int"));
            let float = |key: &str, default: f64| opt(step, key).map_or(default, f);
            let fill = PatternFill {
                name: s(step, "name").to_string(),
                color: int("color", 7),
                angle: float("angle", 0.0),
                scale: float("scale", 1.0),
                double: int("double", 0),
                style: int("style", 1),
                pattern_type: int("pattern_type", 1),
                definition: opt(step, "definition").map(definition),
            };
            let docless = st.virtual_ids.contains(&id);
            hatch_doc::set_pattern_fill(&mut st.doc, id, docless, fill)?;
        }
        "set_pattern_scale" => {
            let id = target(st, step)?;
            hatch_doc::set_pattern_scale(&mut st.doc, id, f(&step["scale"]))?;
        }
        "set_pattern_angle" => {
            let id = target(st, step)?;
            hatch_doc::set_pattern_angle(&mut st.doc, id, f(&step["angle"]))?;
        }
        "set_gradient" => {
            let id = target(st, step)?;
            let mut g = Gradient { color1: [0, 0, 0], color2: [255, 255, 255], ..Gradient::default() };
            if let Some(v) = opt(step, "color1") {
                g.color1 = rgb(v);
            }
            if let Some(v) = opt(step, "color2") {
                g.color2 = rgb(v);
            }
            g.rotation = opt(step, "rotation").map_or(0.0, f);
            g.centered = opt(step, "centered").map_or(0.0, f);
            g.tint = opt(step, "tint").map_or(0.0, f);
            g.one_color = opt(step, "one_color").map_or(0, |v| v.as_i64().expect("one_color"));
            if let Some(v) = opt(step, "name") {
                g.name = v.as_str().expect("name").to_string();
            }
            let docless = st.virtual_ids.contains(&id);
            hatch_doc::set_gradient(&mut st.doc, id, docless, g)?;
        }
        "set_solid_fill" => {
            let id = target(st, step)?;
            let color = opt(step, "color").map_or(7, |v| v.as_i64().expect("color"));
            let style = opt(step, "style").map_or(1, |v| v.as_i64().expect("style"));
            hatch_doc::set_solid_fill(&mut st.doc, id, color, style, opt(step, "rgb").map(rgb))?;
        }
        "bgcolor_set" => {
            let id = target(st, step)?;
            hatch_doc::set_bgcolor(&mut st.doc, id, rgb(&step["rgb"]))?;
        }
        "bgcolor_get" => {
            let id = target(st, step)?;
            return hatch_doc::bgcolor(&st.doc, id);
        }
        "bgcolor_del" => {
            let id = target(st, step)?;
            hatch_doc::del_bgcolor(&mut st.doc, id)?;
        }
        "associate" => {
            let id = target(st, step)?;
            let path = usize::try_from(step["path"].as_i64().expect("path")).map_err(|_| PyErr::IndexError)?;
            let entities = step["entities"].as_array().expect("entities").iter().map(|n| id_of(st, n.as_str().expect("name"))).collect::<Res<Vec<_>>>()?;
            let virtual_ids = st.virtual_ids.clone();
            hatch_doc::associate(&mut st.doc, id, path, &entities, &|e| virtual_ids.contains(&e))?;
        }
        "remove_association" => {
            let id = target(st, step)?;
            hatch_doc::remove_association(&mut st.doc, id)?;
        }
        "triangulate" => {
            let id = target(st, step)?;
            let sagitta = opt(step, "sagitta").map_or(0.01, f);
            let min_segments = opt(step, "min_segments").map_or(16, |v| v.as_i64().expect("min_segments"));
            let triangles = hatch_geom::triangulate(&mut st.doc, id, sagitta, min_segments)?;
            return Ok(json!(triangles.iter().map(|t| t.iter().map(|v| json!([v.x, v.y, v.z])).collect::<Vec<_>>()).collect::<Vec<_>>()));
        }
        "pattern_lines" => {
            let id = target(st, step)?;
            let max_intersections = opt(step, "max_intersections")
                .map_or(i64::MAX, |v| v.as_i64().expect("max_intersections"));
            let lines = hatch_geom::render_pattern_lines_with_max_intersections(&mut st.doc, id, max_intersections)?;
            let mut z: Vec<f64> = lines.iter().flat_map(|(a, b)| [a.z, b.z]).collect();
            z.dedup();
            let mut out = json!({"count": lines.len(), "z": if opt(step, "z").map_or(true, |v| v.as_bool().expect("z")) { json!(z) } else { Value::Null }});
            if opt(step, "lines").map_or(false, |v| v.as_bool().expect("lines")) {
                let jf = |x: f64| if x.is_nan() { json!("nan") } else if x.is_infinite() { if x.is_sign_positive() { json!("inf") } else { json!("-inf") } } else { json!(x) };
                out["lines"] = json!(lines.iter().map(|(a, b)| [[jf(a.x), jf(a.y), jf(a.z)], [jf(b.x), jf(b.y), jf(b.z)]]).collect::<Vec<_>>());
            }
            return Ok(out);
        }
        "boundary_path" => {
            let id = target(st, step)?;
            let index = usize::try_from(step["path"].as_i64().expect("path")).map_err(|_| PyErr::IndexError)?;
            let elevation = opt(step, "elevation").map_or(0.0, f);
            let ocs = opt(step, "extrusion").map(|v| {
                let e = floats(v);
                dxf_math::Ocs::new(dxf_math::Vec3::from_xyz(e[0], e[1], e[2]))
            });
            let offset = opt(step, "offset").map_or(dxf_math::Vec3::new(), |v| {
                let e = floats(v);
                dxf_math::Vec3::from_xyz(e[0], e[1], e[2])
            });
            let boundary = hatch_doc::hatch_mut(&mut st.doc, id)?.paths.get(index).cloned().ok_or(PyErr::IndexError)?;
            let path = hatch_geom::from_hatch_boundary_path(&boundary, ocs.as_ref(), elevation, offset)?;
            return Ok(dxf_path::path_to_json(&path));
        }
        "boundary_state" => return Ok(hatch_doc::boundary_state(opt(step, "flags").map(|v| v.as_i64().expect("flags")))),
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn edge_op(doc: &mut Drawing, id: Id, op: &str, path: usize, step: &Value) -> Res<()> {
    let hatch = hatch_doc::hatch_mut(doc, id)?;
    match op {
        "edge_line" => hatch.add_line(path, pt(&step["start"]), pt(&step["end"])),
        "edge_arc" => hatch.add_arc(
            path,
            pt(&step["center"]),
            opt(step, "radius").map_or(1.0, f),
            opt(step, "start_angle").map_or(0.0, f),
            opt(step, "end_angle").map_or(360.0, f),
            opt(step, "ccw").map_or(true, |v| v.as_bool().expect("ccw")),
        ),
        "edge_ellipse" => hatch.add_ellipse(
            path,
            pt(&step["center"]),
            pt(&step["major_axis"]),
            opt(step, "ratio").map_or(1.0, f),
            opt(step, "start_angle").map_or(0.0, f),
            opt(step, "end_angle").map_or(360.0, f),
            opt(step, "ccw").map_or(true, |v| v.as_bool().expect("ccw")),
        ),
        "edge_spline" => hatch.add_spline(path, spline_args(step)),
        "edge_spline_frame" => hatch.add_spline_control_frame(path, &pts(&step["fit_points"])),
        _ => {
            let edge = step["edge"].as_i64().expect("edge");
            let spline = hatch.spline_mut(path, edge)?;
            if let Some(v) = opt(step, "control_points") {
                spline.control_points = pts(v);
            }
            if let Some(v) = opt(step, "knots") {
                spline.knots = floats(v);
            }
            if let Some(v) = opt(step, "weights") {
                spline.weights = floats(v);
            }
            if let Some(v) = opt(step, "start_tangent") {
                spline.start_tangent = Some(pt(v));
            }
            if let Some(v) = opt(step, "end_tangent") {
                spline.end_tangent = Some(pt(v));
            }
            Ok(())
        }
    }
}

fn run_case(case: &Value) -> Res<Value> {
    let doc = Drawing::new(s(case, "version"))?;
    let mut st = State { doc, names: HashMap::new(), virtual_ids: HashSet::new() };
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
        eprintln!("usage: hatch_doc_runner <input.json> <output.json>");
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

#[cfg(test)]
mod tests {
    use super::*;

    fn run_steps(steps: Vec<Value>) -> Value {
        let case = json!({
            "id": "runner_fit_only_omitted_knots",
            "version": "AC1027",
            "steps": steps,
        });
        run_case(&case).unwrap()
    }

    #[test]
    fn fit_only_spline_omitted_knots_succeeds_and_renders() {
        let out = run_steps(vec![
            json!({"op": "add_hatch", "layout": "msp", "as": "h", "color": 7}),
            json!({
                "op": "set_pattern_fill",
                "ref": "h",
                "name": "X",
                "definition": [[0.0, [0.0, 0.0], [0.0, 0.5], [0.2, -0.2]]],
            }),
            json!({"op": "edge_path", "ref": "h", "flags": 1}),
            json!({
                "op": "edge_spline",
                "ref": "h",
                "path": 0,
                "fit_points": [[0.0, 0.0], [0.35, 0.75], [0.7, 0.6], [0.9, -0.05]],
                "degree": 3,
                "periodic": 0,
            }),
            json!({"op": "boundary_path", "ref": "h", "path": 0}),
            json!({"op": "pattern_lines", "ref": "h", "z": true}),
        ]);
        assert_eq!(out[3], json!({"ok": null}));
        assert!(out[4].get("ok").is_some());
        assert!(out[4].get("error").is_none());
        assert!(out[5]["ok"]["count"].as_i64().unwrap() > 0);
    }

    #[test]
    fn control_point_knot_validation_error_preserved_through_runner() {
        let out = run_steps(vec![
            json!({"op": "add_hatch", "layout": "msp", "as": "h", "color": 7}),
            json!({
                "op": "set_pattern_fill",
                "ref": "h",
                "name": "X",
                "definition": [[0.0, [0.0, 0.0], [0.0, 0.5], [0.2, -0.2]]],
            }),
            json!({"op": "edge_path", "ref": "h", "flags": 1}),
            json!({
                "op": "edge_spline",
                "ref": "h",
                "path": 0,
                "control_points": [[0.0, 0.0], [0.3, 0.7], [0.65, 0.55]],
                "degree": 3,
                "periodic": 0,
            }),
        ]);
        assert_eq!(out[3], json!({"error": "ValueError"}));
    }

    #[test]
    fn pattern_lines_applies_max_intersections_below_limit() {
        let out = run_steps(vec![
            json!({"op": "add_hatch", "layout": "msp", "as": "h", "color": 7}),
            json!({
                "op": "polyline_path",
                "ref": "h",
                "vertices": [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]],
                "flags": 1,
            }),
            json!({
                "op": "set_pattern_fill",
                "ref": "h",
                "name": "X",
                "definition": [[0.0, [0.0, 0.0], [0.0, 1.0], [0.5, -0.5]]],
            }),
            json!({"op": "pattern_lines", "ref": "h", "z": true, "max_intersections": 3}),
        ]);
        assert_eq!(out[3], json!({"ok": {"count": 0, "z": []}}));
    }

    #[test]
    fn pattern_lines_applies_max_intersections_partial_limit() {
        let out = run_steps(vec![
            json!({"op": "add_hatch", "layout": "msp", "as": "h", "color": 7}),
            json!({
                "op": "polyline_path",
                "ref": "h",
                "vertices": [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]],
                "flags": 1,
            }),
            json!({
                "op": "set_pattern_fill",
                "ref": "h",
                "name": "X",
                "definition": [
                    [0.0, [0.0, 0.0], [0.0, 1.0], [0.5, -0.5]],
                    [90.0, [0.0, 0.0], [-1.0, 0.0], [0.4, -0.6]],
                ],
            }),
            json!({"op": "pattern_lines", "ref": "h", "z": true, "max_intersections": 6}),
        ]);
        assert_eq!(out[3], json!({"ok": {"count": 4, "z": [0.0]}}));
    }

    #[test]
    fn pattern_lines_without_max_intersections_keeps_default() {
        let out = run_steps(vec![
            json!({"op": "add_hatch", "layout": "msp", "as": "h", "color": 7}),
            json!({
                "op": "polyline_path",
                "ref": "h",
                "vertices": [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]],
                "flags": 1,
            }),
            json!({
                "op": "set_pattern_fill",
                "ref": "h",
                "name": "X",
                "definition": [[0.0, [0.0, 0.0], [0.0, 1.0], [0.5, -0.5]]],
            }),
            json!({"op": "pattern_lines", "ref": "h", "z": true}),
        ]);
        assert_eq!(out[3], json!({"ok": {"count": 4, "z": [0.0]}}));
    }
}
