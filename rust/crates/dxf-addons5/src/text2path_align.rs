//! End to end counterparts of the `get_bbox` fixture and the `explode` tests of
//! test_814_text2path: the bounding box of a text entity converted to one path
//! (`make_path_from_entity`), several paths (`make_paths_from_entity`) or
//! hatches (`make_hatches_from_entity`, measured through the HATCH boundary
//! paths like `bbox.extents(hatches, fast=True)` does).
//!
//! `explode` is `virtual_entities` plus Python object lifecycle (destroy the
//! source, `target.add_entity`), so only the created entity count is ported.

use crate::text2path::E;
use crate::text2path_entities::{make_hatches_from_entity, make_path_from_entity, make_paths_from_entity, virtual_entities, TextEntity};
use dxf_doc::hatch::{Edge, Path as BPath, Spline};
use dxf_doc::hatch_geom::from_hatch_boundary_path;
use dxf_fonts::lff::fl;
use dxf_math::bbox::BBox;
use dxf_math::{Ocs, Vec3};
use dxf_path::tools::{bbox as paths_bbox, to_multi_path};
use dxf_path::{vec_from_json, Path};
use serde_json::{json, Value};

const POLYLINE_BOUNDARY: i64 = 2;

fn bbox_json(b: &BBox) -> Value {
    if !b.has_data() {
        return json!({ "has_data": false });
    }
    let v = |p: [f64; 3]| json!([fl(p[0]), fl(p[1]), fl(p[2])]);
    json!({ "has_data": true, "min": v(b.min), "max": v(b.max) })
}

fn f64s(v: &Value) -> Vec<f64> {
    v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default()
}

fn xy(v: &Value) -> [f64; 2] {
    let p = f64s(v);
    [p[0], p[1]]
}

fn boundary_from_dump(b: &Value) -> BPath {
    let flags = b["flags"].as_i64().unwrap_or(0);
    if b["type"].as_str() == Some("polyline") {
        let vertices = b["vertices"].as_array().map(|a| a.iter().map(|v| {
            let p = f64s(v);
            [p[0], p[1], p.get(2).copied().unwrap_or(0.0)]
        }).collect()).unwrap_or_default();
        let closed = b["closed"].as_bool().unwrap_or(false) as i64;
        return BPath::Polyline { flags: flags | POLYLINE_BOUNDARY, is_closed: closed, vertices, source: vec![] };
    }
    let edges = b["edges"].as_array().expect("edges").iter().map(|e| {
        if let Some(l) = e.get("line") {
            return Edge::Line { start: xy(&l[0]), end: xy(&l[1]) };
        }
        let s = &e["spline"];
        Edge::Spline(Spline {
            degree: s["degree"].as_i64().unwrap_or(3),
            rational: 0,
            periodic: 0,
            knots: f64s(&s["knots"]),
            control_points: s["control_points"].as_array().map(|a| a.iter().map(xy).collect()).unwrap_or_default(),
            fit_points: vec![],
            weights: vec![],
            start_tangent: None,
            end_tangent: None,
        })
    }).collect();
    BPath::Edges { flags, edges, source: vec![] }
}

/// `bbox.extents(hatches, fast=True)`: every HATCH is one primitive whose
/// multi path is measured by its control vertices.
fn hatches_bbox(dumps: &[Value]) -> Result<BBox, E> {
    let mut total = BBox::empty(3);
    for h in dumps {
        let attribs = &h["attribs"];
        let extrusion = if attribs["extrusion"].is_null() { Vec3::from_xyz(0.0, 0.0, 1.0) } else { vec_from_json(&attribs["extrusion"])? };
        let elevation = if attribs["elevation"].is_null() { 0.0 } else { vec_from_json(&attribs["elevation"])?.z };
        let ocs = Ocs::new(extrusion);
        let paths: Vec<Path> = h["paths"]
            .as_array()
            .expect("paths")
            .iter()
            .map(|b| {
                from_hatch_boundary_path(&boundary_from_dump(b), Some(&ocs), elevation, Vec3::from_xyz(0.0, 0.0, 0.0))
                    .map_err(|e| -> E { Box::leak(e.to_string().into_boxed_str()) })
            })
            .collect::<Result<_, E>>()?;
        let multi = to_multi_path(&paths)?;
        if multi.len() == 0 {
            continue;
        }
        let cv: Vec<[f64; 3]> = multi.control_vertices().iter().map(|v| [v.x, v.y, v.z]).collect();
        let b = BBox::new(3, &cv);
        if b.has_data() {
            total.extend(&[b.min, b.max]).map_err(|e| e.name())?;
        }
    }
    Ok(total)
}

/// The three `get_bbox` fixture variants; `kind` is `path`, `paths` or `hatches`.
pub fn align_bbox(e: &TextEntity, kind: &str) -> Result<Value, E> {
    let b = match kind {
        "path" => paths_bbox(&[make_path_from_entity(e)?], true)?,
        "paths" => paths_bbox(&make_paths_from_entity(e)?, true)?,
        _ => hatches_bbox(&make_hatches_from_entity(e)?)?,
    };
    Ok(bbox_json(&b))
}

/// `len(text2path.explode(text, kind=..., target=...))`.
pub fn explode_count(e: &TextEntity, kind: i64) -> Result<Value, E> {
    Ok(json!(virtual_entities(e, kind)?.len()))
}
