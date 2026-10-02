//! Pure logic for the remaining entity-level behaviour of
//! `tests/test_02_dxf_graphics`: MESH edit data, SPLINE set_* builders,
//! MTEXT content chunk export and TEXT alignment names.

use crate::graphic::{MeshData, SplineData};
use crate::Namespace;
use dxf_codec::tag::{DxfTag, TagValue};
use dxf_codec::text::CompiledItem;
use dxf_math::bspline::{open_uniform_knot_vector, uniform_knot_vector};
use dxf_math::Vec3;
use serde_json::{json, Value};
use std::collections::HashMap;

pub const SPLINE_PERIODIC_CLOSED: i64 = 3;
pub const SPLINE_RATIONAL: i64 = 4;
pub const MTEXT_TEXT_FRAME: i64 = 16;
pub const MTEXT_BG_COLOR: i64 = 1;
pub const MTEXT_BG_CANVAS_COLOR: i64 = 3;
pub const MTEXT_CHUNK_SIZE: usize = 250;

fn f32_round(v: f64) -> f64 {
    (v as f32) as f64
}

pub fn round_creases(values: &[f64]) -> Vec<f64> {
    values.iter().map(|c| f32_round(*c)).collect()
}

// ------------------------------------------------------------------ MESH

/// Mirrors `Mesh.set_data`: state is mutated step by step, so a failing
/// step leaves the earlier assignments in place.
pub fn mesh_set_data(mesh: &mut MeshData, data: MeshData) -> Result<(), &'static str> {
    mesh.vertices = data.vertices;
    if data.faces.iter().any(|f| f.is_empty()) {
        return Err("ValueError");
    }
    mesh.faces = data.faces;
    mesh.edges = data.edges;
    mesh.creases = round_creases(&data.creases);
    if mesh.edges.len() != mesh.creases.len() {
        return Err("DXFValueError");
    }
    Ok(())
}

fn mesh_add_vertex(data: &mut MeshData, vertex: &Value) -> Result<i64, &'static str> {
    let coords: Vec<f64> = vertex
        .as_array()
        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
        .unwrap_or_default();
    if coords.len() != 3 {
        return Err("DXFValueError");
    }
    let index = data.vertices.len() as i64;
    data.vertices.push([coords[0], coords[1], coords[2]]);
    Ok(index)
}

fn mesh_optimize(data: &mut MeshData) -> Result<(), &'static str> {
    let mut original: Vec<(usize, [f64; 3])> = data.vertices.iter().copied().enumerate().collect();
    let cmp = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal);
    original.sort_by(|a, b| {
        cmp(a.1[0], b.1[0])
            .then(cmp(a.1[1], b.1[1]))
            .then(cmp(a.1[2], b.1[2]))
            .then(a.0.cmp(&b.0))
    });
    let mut vertices: Vec<[f64; 3]> = Vec::new();
    let mut index_map: HashMap<i64, i64> = HashMap::new();
    let mut prev: Option<Vec3> = None;
    let mut index = 0i64;
    for (orig, v) in original {
        let vec = Vec3::from_xyz(v[0], v[1], v[2]);
        match prev {
            Some(p) if vec.isclose(p, 1e-9, 1e-12) => {
                index_map.insert(orig as i64, index);
            }
            _ => {
                index = vertices.len() as i64;
                vertices.push(v);
                index_map.insert(orig as i64, index);
                prev = Some(vec);
            }
        }
    }
    data.vertices = vertices;
    let remap = |i: &i64| index_map.get(i).copied().ok_or("KeyError");
    let mut faces = Vec::new();
    for face in &data.faces {
        faces.push(face.iter().map(remap).collect::<Result<Vec<_>, _>>()?);
    }
    data.faces = faces;
    let mut edges = Vec::new();
    for (a, b) in &data.edges {
        edges.push((remap(a)?, remap(b)?));
    }
    data.edges = edges;
    Ok(())
}

/// Mirrors `with mesh.edit_data() as data: ...`: `set_data` only runs if
/// every action succeeded.
pub fn mesh_edit(mesh: &mut MeshData, actions: &[Value]) -> Result<(), &'static str> {
    let mut data = mesh.clone();
    for action in actions {
        let parts = action.as_array().ok_or("TypeError")?;
        let name = parts.first().and_then(|v| v.as_str()).unwrap_or("");
        match name {
            "add_vertex" => {
                mesh_add_vertex(&mut data, &parts[1])?;
            }
            "add_face" => {
                let mut face = Vec::new();
                for v in parts[1].as_array().ok_or("TypeError")? {
                    face.push(mesh_add_vertex(&mut data, v)?);
                }
                data.faces.push(face);
            }
            "add_edge_crease" => {
                let v1 = parts[1].as_i64().unwrap_or(0);
                let v2 = parts[2].as_i64().unwrap_or(0);
                let crease = parts[3].as_f64().unwrap_or(0.0);
                let n = data.vertices.len() as i64;
                if v1 < 0 || v1 > n || v2 < 0 || v2 > n {
                    return Err("DXFIndexError");
                }
                data.edges.push((v1, v2));
                data.creases.push(crease);
            }
            "optimize" => mesh_optimize(&mut data)?,
            _ => return Err("AssertionError"),
        }
    }
    mesh_set_data(mesh, data)
}

/// Mesh export tags: the 95 count is the raw crease count, the 140 values
/// are fixed up to the edge count (`Mesh._fixed_crease_values`).
pub fn mesh_export_tags(mesh: &MeshData) -> Vec<Value> {
    let mut tags = crate::graphic::mesh_data_to_tags(mesh);
    let raw = CompiledItem::Tag(DxfTag::new(95, TagValue::Int(mesh.creases.len() as i64))).to_json();
    for tag in tags.iter_mut() {
        let is95 = tag.as_array().map(|a| a.get(1).and_then(|v| v.as_i64()) == Some(95)).unwrap_or(false);
        if is95 {
            *tag = raw.clone();
        }
    }
    tags
}

// ---------------------------------------------------------------- SPLINE

#[derive(Clone, Copy, PartialEq)]
pub enum SplineKind {
    Open,
    Uniform,
    Closed,
}

pub fn spline_set(
    ns: &mut Namespace,
    data: &mut SplineData,
    kind: SplineKind,
    points: &[Vec3],
    degree: i64,
) -> Result<(), String> {
    let flags = if kind == SplineKind::Closed { SPLINE_PERIODIC_CLOSED } else { 0 };
    ns.set("flags", json!(flags)).map_err(|e| e.to_string())?;
    ns.set("degree", json!(degree)).map_err(|e| e.to_string())?;
    data.control_points = points.to_vec();
    let order = degree + 1;
    let knots = match kind {
        SplineKind::Open => open_uniform_knot_vector(points.len() as i64, order, false),
        SplineKind::Uniform => uniform_knot_vector(points.len() as i64, order, false),
        SplineKind::Closed => {
            let take = (degree.max(0) as usize).min(points.len());
            data.control_points.extend_from_slice(&points[..take]);
            uniform_knot_vector(data.control_points.len() as i64, order, false)
        }
    };
    data.knots = knots.map_err(|e| e.name().to_string())?;
    Ok(())
}

pub fn spline_set_rational(
    ns: &mut Namespace,
    data: &mut SplineData,
    kind: SplineKind,
    points: &[Vec3],
    weights: &[f64],
    degree: i64,
) -> Result<(), String> {
    spline_set(ns, data, kind, points, degree)?;
    let flags = ns.attr("flags").map_err(|e| e.to_string())?.as_i64().unwrap_or(0);
    ns.set("flags", json!(flags | SPLINE_RATIONAL)).map_err(|e| e.to_string())?;
    let mut w = weights.to_vec();
    if kind == SplineKind::Closed {
        let take = (degree.max(0) as usize).min(weights.len());
        w.extend_from_slice(&weights[..take]);
    }
    if w.len() != data.control_points.len() {
        return Err("DXFValueError".to_string());
    }
    data.weights = w;
    Ok(())
}

// ----------------------------------------------------------------- MTEXT

/// Mirrors `export_mtext_content`: tag 3 chunks, then the final tag 1.
pub fn mtext_content_chunks(content: &str) -> Vec<Value> {
    let escaped = dxf_tools::texthelp::escape_dxf_line_endings(content);
    let mut chunks = dxf_tools::texthelp::split_mtext_string(&escaped, MTEXT_CHUNK_SIZE);
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    let last = chunks.len() - 1;
    chunks
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let code = if i == last { 1 } else { 3 };
            CompiledItem::Tag(DxfTag::new(code, TagValue::Str(c))).to_json()
        })
        .collect()
}

// ------------------------------------------------------------------ TEXT

pub fn text_align_name(halign: i64, valign: i64) -> &'static str {
    match (halign, valign) {
        (1, 0) => "CENTER",
        (2, 0) => "RIGHT",
        (3, 0) => "ALIGNED",
        (4, 0) => "MIDDLE",
        (5, 0) => "FIT",
        (0, 1) => "BOTTOM_LEFT",
        (1, 1) => "BOTTOM_CENTER",
        (2, 1) => "BOTTOM_RIGHT",
        (0, 2) => "MIDDLE_LEFT",
        (1, 2) => "MIDDLE_CENTER",
        (2, 2) => "MIDDLE_RIGHT",
        (0, 3) => "TOP_LEFT",
        (1, 3) => "TOP_CENTER",
        (2, 3) => "TOP_RIGHT",
        _ => "LEFT",
    }
}
