//! Fixture runner for the remaining entity-level behaviour of
//! `tests/test_02_dxf_graphics`: MESH edit data, TEXT flags/placement,
//! MTEXT rotation/background/content and SPLINE builders.
//!
//! Usage: gfx_misc_runner <input.json> <output.json>

use dxf_entity::entity::{Entity, EntityDef};
use dxf_entity::gfx_misc::{self, SplineKind};
use dxf_entity::graphic::{MeshData, SplineData};
use dxf_entity::{pipeline, Namespace};
use dxf_math::bspline::{rational_bspline_from_ellipse};
use dxf_math::ellipse::EllipseGeom;
use dxf_math::ucs::Ucs;
use dxf_math::{Ocs, Vec3};
use serde_json::{json, Value};
use std::fs;

type StepResult = Result<Value, String>;

fn vec3_of(v: &Value) -> Vec3 {
    let n: Vec<f64> = v
        .as_array()
        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
        .unwrap_or_default();
    Vec3::from_xyz(
        n.first().copied().unwrap_or(0.0),
        n.get(1).copied().unwrap_or(0.0),
        n.get(2).copied().unwrap_or(0.0),
    )
}

fn vec_json(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn f64_list(v: Option<&Value>) -> Vec<f64> {
    v.and_then(|x| x.as_array())
        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
        .unwrap_or_default()
}

fn points_of(v: Option<&Value>) -> Vec<Vec3> {
    v.and_then(|x| x.as_array())
        .map(|a| a.iter().map(vec3_of).collect())
        .unwrap_or_default()
}

fn err<T: ToString>(e: T) -> String {
    e.to_string()
}

/// Builds the entity like `Entity.new()` / `Entity.from_text()`.
fn build_entity(case: &Value, def: &EntityDef) -> Result<Entity, Value> {
    if let Some(text) = case.get("text").and_then(|v| v.as_str()) {
        let structure = dxf_codec::text::compile_text(text)
            .map_err(|e| e.to_string())
            .and_then(|items| dxf_codec::xtags::XTags::split(items).map_err(|e| e.to_string()))
            .map_err(|e| json!({"error": e}))?;
        return Ok(Entity::load(&def.dxftype, def.schema.clone(), &def.mapping, &structure));
    }
    let mut entity = Entity::load(
        &def.dxftype,
        def.schema.clone(),
        &def.mapping,
        &dxf_codec::xtags::XTags::empty(),
    );
    entity.ns.unprotected_set("handle", json!("ABBA"));
    entity.ns.unprotected_set("owner", json!("0"));
    for key in ["default_attribs", "dxfattribs"] {
        let Some(attrs) = case.get(key).and_then(|v| v.as_object()) else {
            continue;
        };
        for (name, value) in attrs {
            if entity.ns.set(name, value.clone()).is_err() {
                return Err(json!({"error": "ValueError"}));
            }
        }
    }
    Ok(entity)
}

fn generic_step(ns: &mut Namespace, step: &Value, op: &str) -> StepResult {
    let key = step.get("key").and_then(|v| v.as_str()).unwrap_or("");
    match op {
        "get" => ns.get(key, Value::Null).map_err(err),
        "set" => {
            let value = step.get("value").cloned().unwrap_or(Value::Null);
            ns.set(key, value).map_err(err)?;
            ns.get(key, Value::Null).map_err(err)
        }
        "del" => {
            ns.discard(key);
            Ok(json!(ns.hasattr(key)))
        }
        _ => Err(format!("unknown op: {op}")),
    }
}

fn step_op(step: &Value) -> &str {
    step.get("op").and_then(|v| v.as_str()).unwrap_or("?")
}

fn wrap(outcome: StepResult) -> Value {
    match outcome {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    }
}

fn writer_version(step: &Value) -> &str {
    step.get("writer_version").and_then(|v| v.as_str()).unwrap_or(pipeline::DXF12)
}

// -------------------------------------------------------------------- MESH

fn run_mesh_case(case: &Value) -> Value {
    let def = match EntityDef::from_case(case) {
        Ok(d) => d,
        Err(e) => return json!({"error": e}),
    };
    let mut entity = match build_entity(case, &def) {
        Ok(e) => e,
        Err(v) => return v,
    };
    let mut mesh = MeshData::default();
    if let Some(md) = case.get("meshdata").and_then(|v| v.as_object()) {
        for v in md.get("vertices").and_then(|x| x.as_array()).into_iter().flatten() {
            let p = vec3_of(v);
            mesh.vertices.push([p.x, p.y, p.z]);
        }
        for f in md.get("faces").and_then(|x| x.as_array()).into_iter().flatten() {
            mesh.faces.push(
                f.as_array().map(|a| a.iter().map(|x| x.as_i64().unwrap_or(0)).collect()).unwrap_or_default(),
            );
        }
        for e in md.get("edges").and_then(|x| x.as_array()).into_iter().flatten() {
            let n: Vec<i64> = e.as_array().map(|a| a.iter().map(|x| x.as_i64().unwrap_or(0)).collect()).unwrap_or_default();
            mesh.edges.push((n.first().copied().unwrap_or(0), n.get(1).copied().unwrap_or(0)));
        }
        mesh.creases = gfx_misc::round_creases(&f64_list(md.get("creases")));
    }
    let steps = case.get("steps").and_then(|v| v.as_array()).expect("steps");
    let results: Vec<Value> = steps
        .iter()
        .map(|s| wrap(mesh_step(&mut entity, &mut mesh, &def, s)))
        .collect();
    json!(results)
}

fn mesh_step(entity: &mut Entity, mesh: &mut MeshData, def: &EntityDef, step: &Value) -> StepResult {
    let op = step_op(step);
    match op {
        "attrs" => Ok(json!({
            "n_vertices": mesh.vertices.len() as i64,
            "vertices": mesh.vertices.iter().map(|v| json!([v[0], v[1], v[2]])).collect::<Vec<_>>(),
            "faces": mesh.faces.clone(),
            "edges": mesh.edges.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
            "creases": mesh.creases.clone(),
        })),
        "export" => {
            if mesh.vertices.is_empty() || mesh.faces.is_empty() {
                return Ok(json!([]));
            }
            let mut tags = entity.export_without(&def.subclasses, &[], writer_version(step), true)?;
            if tags.is_empty() {
                return Ok(json!([]));
            }
            tags.extend(gfx_misc::mesh_export_tags(mesh));
            Ok(Value::Array(tags))
        }
        "edit" => {
            let actions = step.get("actions").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            gfx_misc::mesh_edit(mesh, &actions).map_err(err)?;
            Ok(json!(true))
        }
        _ => generic_step(&mut entity.ns, step, op),
    }
}

// -------------------------------------------------------------------- TEXT

fn text_step(entity: &mut Entity, step: &Value) -> StepResult {
    let op = step_op(step);
    let flag = |ns: &Namespace| ns.attr("text_generation_flag").ok().and_then(|v| v.as_i64()).unwrap_or(0);
    match op {
        "flags" => {
            let f = flag(&entity.ns);
            Ok(json!({"backward": f & 2 != 0, "upside_down": f & 4 != 0, "flag": f}))
        }
        "set_backward" | "set_upside_down" => {
            let bit = if op == "set_backward" { 2 } else { 4 };
            let state = step.get("state").and_then(|v| v.as_bool()).unwrap_or(false);
            let f = flag(&entity.ns);
            let new = if state { f | bit } else { f & !bit };
            entity.ns.set("text_generation_flag", json!(new)).map_err(err)?;
            Ok(json!(flag(&entity.ns)))
        }
        "get_placement" => {
            let ns = &entity.ns;
            let halign = ns.attr("halign").ok().and_then(|v| v.as_i64()).unwrap_or(0);
            let mut valign = ns.attr("valign").ok().and_then(|v| v.as_i64()).unwrap_or(0);
            if halign > 2 {
                valign = 0;
            }
            let align = gfx_misc::text_align_name(halign, valign);
            let p1 = vec_json(vec3_of(&ns.attr("insert").map_err(err)?));
            let p2 = if ns.hasattr("align_point") {
                vec_json(vec3_of(&ns.attr("align_point").map_err(err)?))
            } else {
                p1.clone()
            };
            Ok(match align {
                "LEFT" => json!({"align": align, "p1": p1, "p2": Value::Null}),
                "FIT" | "ALIGNED" => json!({"align": align, "p1": p1, "p2": p2}),
                _ => json!({"align": align, "p1": p2, "p2": Value::Null}),
            })
        }
        "dump" => {
            let mut out = serde_json::Map::new();
            for k in ["layer", "linetype", "style", "color", "text", "insert", "align_point", "halign", "valign"] {
                out.insert(k.to_string(), entity.ns.get(k, Value::Null).map_err(err)?);
            }
            Ok(Value::Object(out))
        }
        _ => generic_step(&mut entity.ns, step, op),
    }
}

fn run_text_case(case: &Value) -> Value {
    let def = match EntityDef::from_case(case) {
        Ok(d) => d,
        Err(e) => return json!({"error": e}),
    };
    let mut entity = match build_entity(case, &def) {
        Ok(e) => e,
        Err(v) => return v,
    };
    let steps = case.get("steps").and_then(|v| v.as_array()).expect("steps");
    json!(steps.iter().map(|s| wrap(text_step(&mut entity, s))).collect::<Vec<_>>())
}

// ------------------------------------------------------------------- MTEXT

const BG_NAMES: [&str; 6] = [
    "box_fill_scale", "bg_fill", "bg_fill_color", "bg_fill_true_color",
    "bg_fill_color_name", "bg_fill_transparency",
];

fn mtext_rotation(ns: &Namespace) -> Value {
    if ns.hasattr("text_direction") {
        let d = vec3_of(&ns.attr("text_direction").unwrap_or(Value::Null));
        return json!(d.y.atan2(d.x).to_degrees());
    }
    ns.get("rotation", json!(0)).unwrap_or(json!(0))
}

fn mtext_direction(ns: &Namespace) -> Result<Vec3, String> {
    if ns.hasattr("text_direction") {
        return Ok(vec3_of(&ns.attr("text_direction").map_err(err)?));
    }
    if ns.hasattr("rotation") {
        let rot = ns.attr("rotation").map_err(err)?.as_f64().unwrap_or(0.0);
        let ext = vec3_of(&ns.attr("extrusion").map_err(err)?);
        return Ok(Ocs::new(ext).to_wcs(Vec3::from_deg_angle(rot, 1.0)));
    }
    Ok(Vec3::from_xyz(1.0, 0.0, 0.0))
}

fn mtext_bg(ns: &mut Namespace, step: &Value) -> StepResult {
    let scale = step.get("scale").and_then(|v| v.as_f64()).unwrap_or(1.5);
    if !(1.0..=5.0).contains(&scale) {
        return Err("ValueError".to_string());
    }
    ns.set("box_fill_scale", json!(scale)).map_err(err)?;
    let frame = if step.get("frame").and_then(|v| v.as_bool()).unwrap_or(false) {
        gfx_misc::MTEXT_TEXT_FRAME
    } else {
        0
    };
    let color = step.get("color").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let kind = color.first().and_then(|v| v.as_str()).unwrap_or("none");
    match kind {
        "none" => {
            for k in ["bg_fill", "box_fill_scale", "bg_fill_color", "bg_fill_true_color", "bg_fill_color_name"] {
                ns.discard(k);
            }
            if frame != 0 {
                ns.set("bg_fill", json!(16)).map_err(err)?;
            }
        }
        "canvas" => {
            ns.set("bg_fill", json!(gfx_misc::MTEXT_BG_CANVAS_COLOR | frame)).map_err(err)?;
            ns.set("bg_fill_color", json!(0)).map_err(err)?;
        }
        other => {
            ns.set("bg_fill", json!(gfx_misc::MTEXT_BG_COLOR | frame)).map_err(err)?;
            match other {
                "int" => ns.set("bg_fill_color", color[1].clone()).map_err(err)?,
                "str" => {
                    ns.set("bg_fill_color", json!(0)).map_err(err)?;
                    ns.set("bg_fill_color_name", color[1].clone()).map_err(err)?;
                }
                _ => {
                    let rgb: Vec<i64> = color[1].as_array().map(|a| a.iter().map(|x| x.as_i64().unwrap_or(0)).collect()).unwrap_or_default();
                    ns.set("bg_fill_color", json!(0)).map_err(err)?;
                    let packed = dxf_tools::colors::rgb2int([rgb[0], rgb[1], rgb[2]]);
                    ns.set("bg_fill_true_color", json!(packed)).map_err(err)?;
                }
            }
        }
    }
    Ok(json!(true))
}

fn mtext_step(entity: &mut Entity, content: &mut String, def: &EntityDef, step: &Value) -> StepResult {
    let op = step_op(step);
    match op {
        "rotation" => Ok(mtext_rotation(&entity.ns)),
        "set_rotation" => {
            entity.ns.discard("text_direction");
            let angle = step.get("angle").cloned().unwrap_or(Value::Null);
            entity.ns.set("rotation", angle).map_err(err)?;
            Ok(json!({
                "rotation": mtext_rotation(&entity.ns),
                "has_text_direction": entity.ns.hasattr("text_direction"),
                "raw_rotation": entity.ns.get("rotation", Value::Null).map_err(err)?,
            }))
        }
        "text_direction" => Ok(vec_json(mtext_direction(&entity.ns)?)),
        "convert_rotation" => {
            if entity.ns.hasattr("rotation") {
                if !entity.ns.hasattr("text_direction") {
                    let d = mtext_direction(&entity.ns)?;
                    entity.ns.set("text_direction", vec_json(d)).map_err(err)?;
                }
                entity.ns.discard("rotation");
            }
            Ok(json!({
                "has_rotation": entity.ns.hasattr("rotation"),
                "text_direction": entity.ns.get("text_direction", Value::Null).map_err(err)?,
            }))
        }
        "ucs" => {
            let origin = vec3_of(&entity.ns.attr("insert").map_err(err)?);
            let dir = mtext_direction(&entity.ns)?;
            let uz = vec3_of(&entity.ns.attr("extrusion").map_err(err)?);
            let ucs = Ucs::new(origin, Some(dir), None, Some(uz)).map_err(|e| e.name().to_string())?;
            Ok(json!({
                "origin": vec_json(ucs.origin()),
                "ux": vec_json(ucs.ux()),
                "uy": vec_json(ucs.uy()),
                "uz": vec_json(ucs.uz()),
            }))
        }
        "bg" => mtext_bg(&mut entity.ns, step),
        "bgattrs" => {
            let mut out = serde_json::Map::new();
            for k in BG_NAMES {
                out.insert(k.to_string(), entity.ns.get(k, Value::Null).map_err(err)?);
            }
            Ok(Value::Object(out))
        }
        "append" | "iadd" => {
            content.push_str(step.get("text").and_then(|v| v.as_str()).unwrap_or(""));
            Ok(json!(content.clone()))
        }
        "set_text" => {
            *content = match step.get("value") {
                Some(Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            Ok(json!(content.clone()))
        }
        "text" => Ok(json!(content.clone())),
        "export" => {
            let mut tags = entity.export_without(&def.subclasses, &[], writer_version(step), true)?;
            if tags.is_empty() {
                return Ok(json!([]));
            }
            let chunks = gfx_misc::mtext_content_chunks(content);
            let code_of = |t: &Value| {
                t.as_array().and_then(|a| {
                    (a.first() == Some(&json!("tag"))).then(|| a.get(1).and_then(|v| v.as_i64())).flatten()
                })
            };
            let pos = tags
                .iter()
                .position(|t| code_of(t) == Some(72))
                .or_else(|| tags.iter().rposition(|t| code_of(t) == Some(71)));
            let mut out = Vec::new();
            match pos {
                Some(p) => {
                    out.extend(tags.drain(..=p));
                    out.extend(chunks);
                    out.extend(tags);
                }
                None => {
                    out.extend(tags);
                    out.extend(chunks);
                }
            }
            Ok(Value::Array(out))
        }
        _ => generic_step(&mut entity.ns, step, op),
    }
}

fn run_mtext_case(case: &Value) -> Value {
    let def = match EntityDef::from_case(case) {
        Ok(d) => d,
        Err(e) => return json!({"error": e}),
    };
    let mut entity = match build_entity(case, &def) {
        Ok(e) => e,
        Err(v) => return v,
    };
    let mut content = case.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let steps = case.get("steps").and_then(|v| v.as_array()).expect("steps");
    json!(steps
        .iter()
        .map(|s| wrap(mtext_step(&mut entity, &mut content, &def, s)))
        .collect::<Vec<_>>())
}

// ------------------------------------------------------------------ SPLINE

fn spline_state(entity: &Entity, data: &SplineData) -> StepResult {
    let ns = &entity.ns;
    let pts = |v: &[Vec3]| v.iter().map(|p| vec_json(*p)).collect::<Vec<_>>();
    Ok(json!({
        "flags": ns.attr("flags").map_err(err)?,
        "degree": ns.attr("degree").map_err(err)?,
        "control": pts(&data.control_points),
        "fit": pts(&data.fit_points),
        "knots": data.knots.clone(),
        "weights": data.weights.clone(),
        "n_knots": data.knots.len() as i64,
        "n_control": data.control_points.len() as i64,
        "n_fit": data.fit_points.len() as i64,
    }))
}

fn attr_vec(attrs: &Value, key: &str, default: Vec3) -> Vec3 {
    attrs.get(key).map(vec3_of).unwrap_or(default)
}

fn attr_f64(attrs: &Value, key: &str, default: f64) -> f64 {
    attrs.get(key).and_then(|v| v.as_f64()).unwrap_or(default)
}

fn spline_from_arc(step: &Value) -> StepResult {
    let kind = step.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let attrs = step.get("attrs").cloned().unwrap_or(json!({}));
    let zero = Vec3::new();
    let z_axis = Vec3::from_xyz(0.0, 0.0, 1.0);
    let geo = |e: dxf_math::constructions::GeoError| e.name().to_string();
    let ellipse = match kind {
        "CIRCLE" | "ARC" => {
            let (start, end) = if kind == "ARC" {
                (attr_f64(&attrs, "start_angle", 0.0), attr_f64(&attrs, "end_angle", 360.0))
            } else {
                (0.0, 360.0)
            };
            EllipseGeom::from_arc(
                attr_vec(&attrs, "center", zero),
                attr_f64(&attrs, "radius", 1.0).abs(),
                attr_vec(&attrs, "extrusion", z_axis),
                start,
                end,
                true,
            )
            .map_err(geo)?
        }
        "ELLIPSE" => EllipseGeom::new(
            attr_vec(&attrs, "center", zero),
            attr_vec(&attrs, "major_axis", Vec3::from_xyz(1.0, 0.0, 0.0)),
            attr_vec(&attrs, "extrusion", z_axis),
            attr_f64(&attrs, "ratio", 1.0),
            attr_f64(&attrs, "start_param", 0.0),
            attr_f64(&attrs, "end_param", std::f64::consts::TAU),
            true,
        )
        .map_err(geo)?,
        _ => return Err("TypeError".to_string()),
    };
    let s = rational_bspline_from_ellipse(
        ellipse.center,
        ellipse.major_axis,
        ellipse.minor_axis,
        ellipse.start_param,
        ellipse.end_param,
        1,
    )
    .map_err(geo)?;
    Ok(json!({
        "flags": gfx_misc::SPLINE_RATIONAL,
        "degree": s.degree(),
        "control": s.control_points().into_iter().map(vec_json).collect::<Vec<_>>(),
        "knots": s.knot_list(),
        "weights": s.weight_list(),
        "layer": attrs.get("layer").cloned().unwrap_or(json!("0")),
        "color": attrs.get("color").cloned().unwrap_or(Value::Null),
    }))
}

fn spline_step(entity: &mut Entity, data: &mut SplineData, step: &Value) -> StepResult {
    let op = step_op(step);
    match op {
        "state" => spline_state(entity, data),
        "setm" => {
            let method = step.get("method").and_then(|v| v.as_str()).unwrap_or("");
            let points = points_of(step.get("points"));
            let degree = step.get("degree").and_then(|v| v.as_i64()).unwrap_or(3);
            let kind = if method.contains("open") {
                SplineKind::Open
            } else if method.contains("closed") {
                SplineKind::Closed
            } else {
                SplineKind::Uniform
            };
            if step.get("weights").is_some() {
                let weights = f64_list(step.get("weights"));
                gfx_misc::spline_set_rational(&mut entity.ns, data, kind, &points, &weights, degree)?;
            } else {
                gfx_misc::spline_set(&mut entity.ns, data, kind, &points, degree)?;
            }
            spline_state(entity, data)
        }
        "assign" => {
            let values = step.get("values");
            match step.get("what").and_then(|v| v.as_str()).unwrap_or("") {
                "control_points" => data.control_points = points_of(values),
                "fit_points" => data.fit_points = points_of(values),
                "knots" => data.knots = f64_list(values),
                "weights" => data.weights = f64_list(values),
                _ => return Err("AttributeError".to_string()),
            }
            spline_state(entity, data)
        }
        "from_arc" => spline_from_arc(step),
        _ => generic_step(&mut entity.ns, step, op),
    }
}

fn run_spline_case(case: &Value) -> Value {
    let def = match EntityDef::from_case(case) {
        Ok(d) => d,
        Err(e) => return json!({"error": e}),
    };
    let mut entity = match build_entity(case, &def) {
        Ok(e) => e,
        Err(v) => return v,
    };
    let mut data = SplineData::default();
    let steps = case.get("steps").and_then(|v| v.as_array()).expect("steps");
    json!(steps
        .iter()
        .map(|s| wrap(spline_step(&mut entity, &mut data, s)))
        .collect::<Vec<_>>())
}

fn run_case(case: &Value) -> Value {
    let id = case.get("id").and_then(|v| v.as_str()).unwrap_or("?");
    let ty = case.get("ty").and_then(|v| v.as_str()).unwrap_or("");
    let value = match ty {
        "gmesh" => run_mesh_case(case),
        "gtext" => run_text_case(case),
        "gmtext" => run_mtext_case(case),
        "gspline" => run_spline_case(case),
        _ => json!({"error": format!("unknown case type: {ty}")}),
    };
    json!({"id": id, "value": value})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: gfx_misc_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input fixtures");
    let doc: Value = serde_json::from_str(&input).expect("parse input fixtures");
    let cases: Vec<Value> = match doc.get("cases") {
        Some(Value::Array(cases)) => cases.clone(),
        _ => vec![doc],
    };
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    let out = json!({"results": results});
    fs::write(&args[2], serde_json::to_string_pretty(&out).expect("serialize")).expect("write output");
}
