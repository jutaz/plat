//! Canonical JSON form for entity content and write-back into a copied record.
//!
//! The JSON shape matches what `dxf_entity::explode::transform_entity` reads and
//! writes: `{"type", "attribs", ...}` plus type-specific content fields.

use crate::entitydb::{EntityDb, Id, Res};
use crate::hatch::{Edge, Gradient, Path, PatternLine, Spline};
use serde_json::{json, Map, Value};

fn v3(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    let z = match a.get(2).and_then(Value::as_f64) {
        Some(z) => z,
        None => 0.0,
    };
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, z])
}

fn v2(v: &Value) -> Option<[f64; 2]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
}

fn json_v3(v: [f64; 3]) -> Value {
    json!([v[0], v[1], v[2]])
}

fn json_v2(v: [f64; 2]) -> Value {
    json!([v[0], v[1]])
}

pub fn dump_entity(db: &EntityDb, id: Id) -> Res<Value> {
    let record = db.alive(id)?;
    let attribs: Map<String, Value> = record
        .entity
        .ns
        .ordered_items()
        .into_iter()
        .filter(|(k, _)| k != "handle" && k != "owner")
        .collect();
    let mut out = json!({"type": record.entity.dxftype, "attribs": attribs});
    match record.entity.dxftype.as_str() {
        "LWPOLYLINE" => {
            out["points"] = json!(record.extra.lw);
        }
        "MTEXT" => {
            let text = match record.extra.text.clone() {
                Some(t) => t,
                None => String::new(),
            };
            out["text"] = json!(text);
        }
        "SPLINE" => {
            if let Some(s) = &record.extra.spline {
                out["control_points"] = Value::Array(s.control_points.iter().copied().map(json_v3).collect());
                out["fit_points"] = Value::Array(s.fit_points.iter().copied().map(json_v3).collect());
                out["knots"] = json!(s.knots);
                out["weights"] = json!(s.weights);
            } else {
                out["control_points"] = json!([]);
                out["fit_points"] = json!([]);
                out["knots"] = json!([]);
                out["weights"] = json!([]);
            }
        }
        "POLYLINE" => {
            let mut verts = Vec::new();
            for &v in &record.extra.subs {
                let vr = db.alive(v)?;
                if vr.entity.dxftype != "VERTEX" {
                    continue;
                }
                let vattribs: Map<String, Value> = vr
                    .entity
                    .ns
                    .ordered_items()
                    .into_iter()
                    .filter(|(k, _)| k != "handle" && k != "owner")
                    .collect();
                verts.push(json!({"attribs": vattribs}));
            }
            out["vertices"] = Value::Array(verts);
            if let Some(seqend) = record.extra.seqend {
                let sr = db.alive(seqend)?;
                let sattribs: Map<String, Value> = sr
                    .entity
                    .ns
                    .ordered_items()
                    .into_iter()
                    .filter(|(k, _)| k != "handle" && k != "owner")
                    .collect();
                out["seqend"] = json!({"attribs": sattribs});
            }
        }
        "HATCH" | "MPOLYGON" => {
            if let Some(h) = &record.extra.hatch {
                out["paths"] = hatch_paths_to_json(&h.paths);
                out["pattern"] = match &h.pattern { Some(lines) => pattern_to_json(lines), None => Value::Null };
                out["gradient"] = match &h.gradient {
                    Some(g) => json!({
                        "kind": g.kind, "colors": g.number_of_colors, "color1": g.color1, "aci1": g.aci1,
                        "color2": g.color2, "aci2": g.aci2, "one_color": g.one_color, "rotation": g.rotation,
                        "centered": g.centered, "tint": g.tint, "name": g.name,
                    }),
                    None => Value::Null,
                };
                out["seeds"] = json!(h.seeds);
            }
        }
        "MESH" => {
            if let Some(m) = &record.extra.mesh {
                out["vertices"] = Value::Array(m.vertices.iter().copied().map(json_v3).collect());
                out["faces"] = json!(m.faces);
                out["edges"] = json!(m.edges);
                out["creases"] = json!(m.creases);
            }
        }
        "LEADER" => {
            out["vertices"] = Value::Array(record.extra.vertices.iter().map(|v| Value::Array(v.iter().map(|n| json!(n)).collect())).collect());
        }
        "INSERT" => {
            let mut attribs_out = Vec::new();
            for &sid in &record.extra.subs {
                let sr = db.alive(sid)?;
                if sr.entity.dxftype != "ATTRIB" {
                    continue;
                }
                let mut a = dump_entity(db, sid)?;
                let text = match sr.extra.text.clone() {
                    Some(text) => Some(text),
                    None => {
                        let v = sr.entity.ns.get("text", Value::Null).map_err(crate::entitydb::ns_err)?;
                        v.as_str().map(|s| s.to_string())
                    }
                };
                if let Some(text) = text {
                    a["text"] = json!(text);
                }
                attribs_out.push(a);
            }
            if !attribs_out.is_empty() {
                out["attrib_entities"] = Value::Array(attribs_out);
            }
            if let Some(seqend) = record.extra.seqend {
                let sr = db.alive(seqend)?;
                let sattribs: Map<String, Value> = sr
                    .entity
                    .ns
                    .ordered_items()
                    .into_iter()
                    .filter(|(k, _)| k != "handle" && k != "owner")
                    .collect();
                out["seqend"] = json!({"attribs": sattribs});
            }
        }
        "MULTILEADER" | "MLEADER" => {
            if let Some(ml) = &record.extra.mleader {
                out["context"] = mleader_context_to_json(&ml.context);
                out["arrow_heads"] = Value::Array(ml.arrow_heads.iter().map(|(i,h)| json!([i,h])).collect());
            }
        }
        _ => {}
    }
    Ok(out)
}

fn mleader_context_to_json(c: &crate::mleader::Context) -> Value {
    let mut o = Map::new();
    o.insert("scale".into(), json!(c.scale));
    o.insert("base_point".into(), json!(c.base_point));
    o.insert("char_height".into(), json!(c.char_height));
    o.insert("arrow_head_size".into(), json!(c.arrow_head_size));
    o.insert("landing_gap_size".into(), json!(c.landing_gap_size));
    o.insert("plane_origin".into(), json!(c.plane_origin));
    o.insert("plane_x_axis".into(), json!(c.plane_x_axis));
    o.insert("plane_y_axis".into(), json!(c.plane_y_axis));
    o.insert("plane_normal_reversed".into(), json!(c.plane_normal_reversed));
    o.insert("text_attachment_direction".into(), json!(c.attachment_type));
    // leaders
    let leaders = c.leaders.iter().map(|ld| {
        let lines = ld.lines.iter().map(|l| {
            let breaks = l.breaks.iter().map(|b| match b {
                crate::mleader::Break::Index(i) => json!(i),
                crate::mleader::Break::Vertex(p) => json!(p),
            }).collect::<Vec<_>>();
            json!({
                "vertices": l.vertices,
                "breaks": breaks,
                "index": l.index,
                "color": l.color,
            })
        }).collect::<Vec<_>>();
        json!({
            "lines": lines,
            "last_leader_point": ld.last_leader_point,
            "dogleg_vector": ld.dogleg_vector,
            "dogleg_length": ld.dogleg_length,
            "index": ld.index,
            "attachment_direction": ld.attachment_direction,
            "breaks": ld.breaks,
        })
    }).collect::<Vec<_>>();
    o.insert("leaders".into(), Value::Array(leaders));
    if let Some(mt) = &c.mtext {
        o.insert("mtext".into(), json!({
            "default_content": mt.default_content,
            "extrusion": mt.extrusion,
            "style_handle": mt.style_handle,
            "insert": mt.insert,
            "text_direction": mt.text_direction,
            "rotation": mt.rotation,
            "width": mt.width,
            "defined_height": mt.defined_height,
            "line_spacing_factor": mt.line_spacing_factor,
            "line_spacing_style": mt.line_spacing_style,
            "color": mt.color,
            "alignment": mt.alignment,
            "flow_direction": mt.flow_direction,
            "bg_color": mt.bg_color,
            "bg_scale_factor": mt.bg_scale_factor,
            "bg_transparency": mt.bg_transparency,
            "use_window_bg_color": mt.use_window_bg_color,
            "has_bg_fill": mt.has_bg_fill,
            "column_type": mt.column_type,
            "use_auto_height": mt.use_auto_height,
            "column_width": mt.column_width,
            "column_gutter_width": mt.column_gutter_width,
            "column_flow_reversed": mt.column_flow_reversed,
            "column_sizes": mt.column_sizes,
            "use_word_break": mt.use_word_break,
        }));
    }
    if let Some(b) = &c.block {
        o.insert("block".into(), json!({
            "block_record_handle": b.block_record_handle,
            "extrusion": b.extrusion,
            "insert": b.insert,
            "scale": b.scale,
            "rotation": b.rotation,
            "color": b.color,
            "matrix": b.matrix,
        }));
    }
    Value::Object(o)
}

fn pattern_to_json(lines: &[PatternLine]) -> Value {
    Value::Array(lines.iter().map(|l| json!([l.angle, [l.base_point[0], l.base_point[1]], [l.offset[0], l.offset[1]], l.dashes])).collect())
}

fn hatch_paths_to_json(paths: &[Path]) -> Value {
    Value::Array(paths.iter().map(|p| match p {
        Path::Polyline { is_closed, vertices, .. } => {
            json!({
                "type": "polyline",
                "vertices": vertices.iter().map(|v| json!([v[0], v[1], v[2]])).collect::<Vec<_>>(),
                "is_closed": *is_closed != 0,
            })
        }
        Path::Edges { edges, .. } => {
            let edges = edges.iter().map(|e| match e {
                Edge::Line { start, end } => json!({"type":"line","start": json_v2(*start),"end": json_v2(*end)}),
                Edge::Arc { center, radius, start_angle, end_angle, ccw } => json!({"type":"arc","center": json_v2(*center),"radius": radius,"start_angle": start_angle,"end_angle": end_angle,"ccw": ccw}),
                Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw } => json!({"type":"ellipse","center": json_v2(*center),"major_axis": json_v2(*major_axis),"ratio": ratio,"start_angle": start_angle,"end_angle": end_angle,"ccw": ccw}),
                Edge::Spline(s) => json!({
                    "type":"spline",
                    "degree": s.degree,
                    "rational": s.rational != 0,
                    "periodic": s.periodic != 0,
                    "knots": s.knots,
                    "control_points": s.control_points.iter().copied().map(json_v2).collect::<Vec<_>>(),
                    "weights": s.weights,
                    "fit_points": s.fit_points.iter().copied().map(json_v2).collect::<Vec<_>>(),
                    "start_tangent": s.start_tangent.map(json_v2),
                    "end_tangent": s.end_tangent.map(json_v2),
                }),
            }).collect::<Vec<_>>();
            json!({"type":"edge","edges": edges})
        }
    }).collect())
}

/// Write the transformed JSON form back into the copy it was dumped from.
///
/// A transformation can also remove attributes, e.g. `MTEXT.rotation`.
pub fn write_back_entity(db: &mut EntityDb, id: Id, ent: &Value) -> Res<()> {
    let attribs = ent
        .get("attribs")
        .and_then(|v| v.as_object())
        .ok_or(crate::pyval::PyErr::TypeError)?;
    let removed: Vec<String> = db
        .alive(id)?
        .entity
        .ns
        .ordered_items()
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| k != "handle" && k != "owner" && !attribs.contains_key(k))
        .collect();

    for k in removed {
        db.alive_mut(id)?.entity.ns.discard(&k);
    }

    apply_entity_json(db, id, ent)
}

pub fn apply_entity_json(db: &mut EntityDb, id: Id, ent: &Value) -> Res<()> {
    let ty = ent
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or(crate::pyval::PyErr::TypeError)?
        .to_string();
    if let Some(attribs) = ent.get("attribs").and_then(|v| v.as_object()) {
        for (k, v) in attribs {
            if k == "handle" || k == "owner" {
                continue;
            }
            db.set_ns(id, k, v.clone())?;
        }
    }
    match ty.as_str() {
        "LWPOLYLINE" => {
            if let Some(pts) = ent.get("points").and_then(|v| v.as_array()) {
                let mut out = Vec::new();
                for p in pts {
                    let a = p.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
                    if a.len() != 5 {
                        return Err(crate::pyval::PyErr::TypeError);
                    }
                    out.push([
                        req_f64(a.first())?,
                        req_f64(a.get(1))?,
                        req_f64(a.get(2))?,
                        req_f64(a.get(3))?,
                        req_f64(a.get(4))?,
                    ]);
                }
                db.records[id].extra.lw = out;
            }
        }
        "MTEXT" => {
            if let Some(text) = ent.get("text").and_then(|v| v.as_str()) {
                db.records[id].extra.text = Some(text.to_string());
            }
        }
        "SPLINE" => {
            let mut s = match db.records[id].extra.spline.clone() {
                Some(s) => s,
                None => Default::default(),
            };
            if let Some(arr) = ent.get("control_points").and_then(|v| v.as_array()) {
                let mut pts = Vec::new();
                for v in arr {
                    pts.push(v3(v).ok_or(crate::pyval::PyErr::TypeError)?);
                }
                s.control_points = pts;
            }
            if let Some(arr) = ent.get("fit_points").and_then(|v| v.as_array()) {
                let mut pts = Vec::new();
                for v in arr {
                    pts.push(v3(v).ok_or(crate::pyval::PyErr::TypeError)?);
                }
                s.fit_points = pts;
            }
            if let Some(arr) = ent.get("knots").and_then(|v| v.as_array()) {
                s.knots = f64_array(arr)?;
            }
            if let Some(arr) = ent.get("weights").and_then(|v| v.as_array()) {
                s.weights = f64_array(arr)?;
            }
            db.records[id].extra.spline = Some(s);
        }
        "POLYLINE" => {
            // update existing vertex sub-entities in place
            if let Some(verts) = ent.get("vertices").and_then(|v| v.as_array()) {
                let mut vi = 0usize;
                let subs: Vec<Id> = db.records[id].extra.subs.clone();
                for sid in subs {
                    let sr = db.alive(sid)?;
                    if sr.entity.dxftype != "VERTEX" {
                        continue;
                    }
                    let Some(vj) = verts.get(vi) else { break };
                    if let Some(attribs) = vj.get("attribs").and_then(|v| v.as_object()) {
                        for (k, v) in attribs {
                            if k == "handle" || k == "owner" { continue; }
                            db.set_ns(sid, k, v.clone())?;
                        }
                    }
                    vi += 1;
                }
            }
        }
        "HATCH" | "MPOLYGON" => {
            if db.records[id].extra.hatch.is_none() {
                db.records[id].extra.hatch = Some(crate::hatch::Hatch::default());
            }
            if let Some(h) = db.records[id].extra.hatch.as_mut() {
                if let Some(paths) = ent.get("paths").and_then(|v| v.as_array()) {
                    h.paths = json_to_hatch_paths(paths)?;
                }
                if let Some(lines) = ent.get("pattern").and_then(|v| v.as_array()) {
                    h.pattern = Some(json_to_pattern(lines)?);
                }
                if let Some(g) = ent.get("gradient").filter(|v| !v.is_null()) {
                    h.gradient = Some(json_to_gradient(g)?);
                }
                if let Some(seeds) = ent.get("seeds").and_then(|v| v.as_array()) {
                    let mut out = Vec::new();
                    for s in seeds {
                        let a = s.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
                        out.push([req_f64(a.first())?, req_f64(a.get(1))?]);
                    }
                    h.seeds = out;
                }
            }
        }
        "MESH" => {
            if db.records[id].extra.mesh.is_none() {
                db.records[id].extra.mesh = Some(Default::default());
            }
            let m = db.records[id].extra.mesh.as_mut().ok_or(crate::pyval::PyErr::Unsupported)?;
            if let Some(arr) = ent.get("vertices").and_then(|v| v.as_array()) {
                let mut pts = Vec::new();
                for v in arr {
                    pts.push(v3(v).ok_or(crate::pyval::PyErr::TypeError)?);
                }
                m.vertices = pts;
            }
            if let Some(arr) = ent.get("faces").and_then(|v| v.as_array()) {
                let mut faces = Vec::new();
                for f in arr {
                    let a = f.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
                    let mut face = Vec::new();
                    for n in a {
                        face.push(n.as_i64().ok_or(crate::pyval::PyErr::TypeError)?);
                    }
                    faces.push(face);
                }
                m.faces = faces;
            }
            if let Some(arr) = ent.get("edges").and_then(|v| v.as_array()) {
                let mut edges = Vec::new();
                for e in arr {
                    let a = e.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
                    for n in a {
                        edges.push(n.as_i64().ok_or(crate::pyval::PyErr::TypeError)?);
                    }
                }
                m.edges = edges;
            }
            if let Some(arr) = ent.get("creases").and_then(|v| v.as_array()) {
                let mut creases = Vec::new();
                for n in arr {
                    creases.push(n.as_f64().ok_or(crate::pyval::PyErr::TypeError)? as f32);
                }
                m.creases = creases;
            }
        }
        "LEADER" => {
            if let Some(arr) = ent.get("vertices").and_then(|v| v.as_array()) {
                let mut verts = Vec::new();
                for p in arr {
                    let a = p.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
                    let mut pt = Vec::new();
                    for n in a {
                        pt.push(n.as_f64().ok_or(crate::pyval::PyErr::TypeError)?);
                    }
                    verts.push(pt);
                }
                db.records[id].extra.vertices = verts;
            }
        }
        "MULTILEADER" | "MLEADER" => {
            if let Some(ctx) = ent.get("context") {
                if let Some(ml) = db.records[id].extra.mleader.as_mut() {
                    apply_mleader_context(&mut ml.context, ctx)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn jv3(v: &Value, key: &str) -> Option<[f64;3]> {
    let a = v.get(key)?.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(Value::as_f64).unwrap_or(0.0)])
}
fn jf(v: &Value, key: &str) -> Option<f64> { v.get(key)?.as_f64() }
fn ji(v: &Value, key: &str) -> Option<i64> { v.get(key)?.as_i64() }
fn jvec3(v: &Value) -> Option<[f64;3]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(Value::as_f64).unwrap_or(0.0)])
}

fn req_v3v(v: &Value) -> Res<[f64;3]> {
    jvec3(v).ok_or(crate::pyval::PyErr::TypeError)
}
fn req_f64v(v: &Value) -> Res<f64> { v.as_f64().ok_or(crate::pyval::PyErr::TypeError) }
fn req_i64v(v: &Value) -> Res<i64> { v.as_i64().ok_or(crate::pyval::PyErr::TypeError) }
fn req_strv(v: &Value) -> Res<String> { v.as_str().map(|s| s.to_string()).ok_or(crate::pyval::PyErr::TypeError) }
fn req_arrv(v: &Value) -> Res<&Vec<Value>> { v.as_array().ok_or(crate::pyval::PyErr::TypeError) }

fn mtext_from_json(v: &Value) -> Res<crate::mleader::MTextData> {
    let mut m = crate::mleader::MTextData::default();
    if let Some(x) = v.get("default_content") { m.default_content = req_strv(x)?; }
    if let Some(x) = v.get("extrusion") { m.extrusion = req_v3v(x)?; }
    if let Some(x) = v.get("style_handle") { m.style_handle = req_strv(x)?; }
    if let Some(x) = v.get("insert") { m.insert = req_v3v(x)?; }
    if let Some(x) = v.get("text_direction") { m.text_direction = req_v3v(x)?; }
    if let Some(x) = v.get("rotation") { m.rotation = req_f64v(x)?; }
    if let Some(x) = v.get("width") { m.width = req_f64v(x)?; }
    if let Some(x) = v.get("defined_height") { m.defined_height = req_f64v(x)?; }
    if let Some(x) = v.get("line_spacing_factor") { m.line_spacing_factor = req_f64v(x)?; }
    if let Some(x) = v.get("line_spacing_style") { m.line_spacing_style = req_i64v(x)?; }
    if let Some(x) = v.get("color") { m.color = req_i64v(x)?; }
    if let Some(x) = v.get("alignment") { m.alignment = req_i64v(x)?; }
    if let Some(x) = v.get("flow_direction") { m.flow_direction = req_i64v(x)?; }
    if let Some(x) = v.get("bg_color") { m.bg_color = req_i64v(x)?; }
    if let Some(x) = v.get("bg_scale_factor") { m.bg_scale_factor = req_f64v(x)?; }
    if let Some(x) = v.get("bg_transparency") { m.bg_transparency = req_i64v(x)?; }
    if let Some(x) = v.get("use_window_bg_color") { m.use_window_bg_color = req_i64v(x)?; }
    if let Some(x) = v.get("has_bg_fill") { m.has_bg_fill = req_i64v(x)?; }
    if let Some(x) = v.get("column_type") { m.column_type = req_i64v(x)?; }
    if let Some(x) = v.get("use_auto_height") { m.use_auto_height = req_i64v(x)?; }
    if let Some(x) = v.get("column_width") { m.column_width = req_f64v(x)?; }
    if let Some(x) = v.get("column_gutter_width") { m.column_gutter_width = req_f64v(x)?; }
    if let Some(x) = v.get("column_flow_reversed") { m.column_flow_reversed = req_i64v(x)?; }
    if let Some(x) = v.get("column_sizes") {
        m.column_sizes = req_arrv(x)?.iter().map(req_f64v).collect::<Res<Vec<_>>>()?;
    }
    if let Some(x) = v.get("use_word_break") { m.use_word_break = req_i64v(x)?; }
    Ok(m)
}

fn block_from_json(v: &Value) -> Res<crate::mleader::BlockData> {
    let mut b = crate::mleader::BlockData::default();
    if let Some(x) = v.get("block_record_handle") {
        b.block_record_handle = if x.is_null() { None } else { Some(req_strv(x)?) };
    }
    if let Some(x) = v.get("extrusion") { b.extrusion = req_v3v(x)?; }
    if let Some(x) = v.get("insert") { b.insert = req_v3v(x)?; }
    if let Some(x) = v.get("scale") { b.scale = req_v3v(x)?; }
    if let Some(x) = v.get("rotation") { b.rotation = if x.is_null() { None } else { Some(req_f64v(x)?) }; }
    if let Some(x) = v.get("color") { b.color = req_i64v(x)?; }
    if let Some(x) = v.get("matrix") {
        b.matrix = req_arrv(x)?.iter().map(req_f64v).collect::<Res<Vec<_>>>()?;
    }
    Ok(b)
}

fn leader_line_from_json(v: &Value) -> Res<crate::mleader::LeaderLine> {
    let mut l = crate::mleader::LeaderLine {
        vertices: Vec::new(),
        breaks: Vec::new(),
        index: 0,
        color: -1056964608,
    };
    if let Some(x) = v.get("vertices") {
        l.vertices = req_arrv(x)?.iter().map(req_v3v).collect::<Res<Vec<_>>>()?;
    }
    if let Some(x) = v.get("breaks") {
        let mut out = Vec::new();
        for b in req_arrv(x)? {
            if let Some(i) = b.as_i64() { out.push(crate::mleader::Break::Index(i)); }
            else { out.push(crate::mleader::Break::Vertex(req_v3v(b)?)); }
        }
        l.breaks = out;
    }
    if let Some(x) = v.get("index") { l.index = req_i64v(x)?; }
    if let Some(x) = v.get("color") { l.color = req_i64v(x)?; }
    Ok(l)
}

fn leader_from_json(v: &Value) -> Res<crate::mleader::LeaderData> {
    let mut ld = crate::mleader::LeaderData::default();
    if let Some(x) = v.get("lines") {
        ld.lines = req_arrv(x)?.iter().map(leader_line_from_json).collect::<Res<Vec<_>>>()?;
    }
    if let Some(x) = v.get("last_leader_point") { ld.last_leader_point = req_v3v(x)?; }
    if let Some(x) = v.get("dogleg_vector") { ld.dogleg_vector = req_v3v(x)?; }
    if let Some(x) = v.get("dogleg_length") { ld.dogleg_length = req_f64v(x)?; }
    if let Some(x) = v.get("index") { ld.index = req_i64v(x)?; }
    if let Some(x) = v.get("attachment_direction") { ld.attachment_direction = req_i64v(x)?; }
    if let Some(x) = v.get("breaks") {
        ld.breaks = req_arrv(x)?.iter().map(req_v3v).collect::<Res<Vec<_>>>()?;
    }
    Ok(ld)
}

fn context_from_json(v: &Value) -> Res<crate::mleader::Context> {
    let mut c = crate::mleader::Context::default();
    if let Some(x) = v.get("leaders") {
        c.leaders = req_arrv(x)?.iter().map(leader_from_json).collect::<Res<Vec<_>>>()?;
    }
    if let Some(x) = v.get("scale") { c.scale = req_f64v(x)?; }
    if let Some(x) = v.get("base_point") { c.base_point = req_v3v(x)?; }
    if let Some(x) = v.get("char_height") { c.char_height = req_f64v(x)?; }
    if let Some(x) = v.get("arrow_head_size") { c.arrow_head_size = req_f64v(x)?; }
    if let Some(x) = v.get("landing_gap_size") { c.landing_gap_size = req_f64v(x)?; }
    if let Some(x) = v.get("plane_origin") { c.plane_origin = req_v3v(x)?; }
    if let Some(x) = v.get("plane_x_axis") { c.plane_x_axis = req_v3v(x)?; }
    if let Some(x) = v.get("plane_y_axis") { c.plane_y_axis = req_v3v(x)?; }
    if let Some(x) = v.get("plane_normal_reversed") { c.plane_normal_reversed = req_i64v(x)?; }
    if let Some(x) = v.get("text_attachment_direction") { c.attachment_type = req_i64v(x)?; }
    if let Some(x) = v.get("top_attachment") { c.top_attachment = req_i64v(x)?; }
    if let Some(x) = v.get("bottom_attachment") { c.bottom_attachment = req_i64v(x)?; }
    if let Some(mt) = v.get("mtext") { c.mtext = Some(mtext_from_json(mt)?); }
    if let Some(bv) = v.get("block") { c.block = Some(block_from_json(bv)?); }
    Ok(c)
}

pub fn transform_mleader_entity_json(e: &mut Value, m: &dxf_math::Matrix44) -> Res<()> {
    let ctx_val = e.get("context").cloned().ok_or(crate::pyval::PyErr::DxfStructureError)?;
    let mut ctx = context_from_json(&ctx_val)?;
    let wcs = dxf_math::ocs::WcsTransform::new(m).map_err(|e| crate::pyval::PyErr::Named(e.name()))?;
    if !wcs.has_uniform_xy_scaling {
        return Err(crate::pyval::PyErr::Named("NonUniformScalingError"));
    }
    let px = ctx.plane_x_axis;
    let py = ctx.plane_y_axis;
    if px[2].abs() > 1e-12 || py[2].abs() > 1e-12 {
        if !wcs.has_uniform_xyz_scaling {
            return Err(crate::pyval::PyErr::Named("NonUniformScalingError"));
        }
    }
    let scale = wcs.uniform_scale;
    ctx.transform(&wcs)?;
    // copy redundant attributes from sub-structures
    let attribs = e.get_mut("attribs").and_then(|v| v.as_object_mut()).ok_or(crate::pyval::PyErr::DxfStructureError)?;
    attribs.insert("arrow_head_size".into(), json!(ctx.arrow_head_size));
    attribs.insert("scale".into(), json!(ctx.scale));
    let dogleg = attribs.get("dogleg_length").and_then(|v| v.as_f64()).unwrap_or(8.0);
    attribs.insert("dogleg_length".into(), json!(dogleg * scale));
    if let Some(block) = &ctx.block {
        if let Some(rot) = block.rotation {
            attribs.insert("block_rotation".into(), json!(rot));
        }
        attribs.insert("block_scale_vector".into(), json!([block.scale[0], block.scale[1], block.scale[2]]));
    }
    if let Some(obj) = e.as_object_mut() { obj.remove("proxy_graphic"); }
    e["context"] = mleader_context_to_json(&ctx);
    Ok(())
}

fn apply_mleader_context(c: &mut crate::mleader::Context, v: &Value) -> Res<()> {
    if let Some(x) = v.get("scale") { c.scale = x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?; }
    if let Some(x) = v.get("base_point") { c.base_point = req_v3v(x)?; }
    if let Some(x) = v.get("char_height") { c.char_height = x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?; }
    if let Some(x) = v.get("arrow_head_size") { c.arrow_head_size = x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?; }
    if let Some(x) = v.get("landing_gap_size") { c.landing_gap_size = x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?; }
    if let Some(x) = v.get("plane_origin") { c.plane_origin = req_v3v(x)?; }
    if let Some(x) = v.get("plane_x_axis") { c.plane_x_axis = req_v3v(x)?; }
    if let Some(x) = v.get("plane_y_axis") { c.plane_y_axis = req_v3v(x)?; }
    if let Some(x) = v.get("plane_normal_reversed") { c.plane_normal_reversed = x.as_i64().ok_or(crate::pyval::PyErr::TypeError)?; }
    if let Some(leaders) = v.get("leaders") {
        let leaders = leaders.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
        for (i, lv) in leaders.iter().enumerate() {
            let ld = c.leaders.get_mut(i).ok_or(crate::pyval::PyErr::TypeError)?;
            if let Some(x) = lv.get("last_leader_point") { ld.last_leader_point = req_v3v(x)?; }
            if let Some(x) = lv.get("dogleg_vector") { ld.dogleg_vector = req_v3v(x)?; }
            if let Some(x) = lv.get("dogleg_length") { ld.dogleg_length = x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?; }
            if let Some(arr) = lv.get("breaks") {
                let arr = arr.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
                ld.breaks = arr.iter().map(req_v3v).collect::<Res<Vec<_>>>()?;
            }
            if let Some(lines) = lv.get("lines") {
                let lines = lines.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
                for (j, linev) in lines.iter().enumerate() {
                    let line = ld.lines.get_mut(j).ok_or(crate::pyval::PyErr::TypeError)?;
                    if let Some(arr) = linev.get("vertices") {
                        let arr = arr.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
                        line.vertices = arr.iter().map(req_v3v).collect::<Res<Vec<_>>>()?;
                    }
                    if let Some(arr) = linev.get("breaks") {
                        let arr = arr.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
                        let mut out = Vec::new();
                        for b in arr {
                            if let Some(idx) = b.as_i64() { out.push(crate::mleader::Break::Index(idx)); }
                            else { out.push(crate::mleader::Break::Vertex(req_v3v(b)?)); }
                        }
                        line.breaks = out;
                    }
                }
            }
        }
    }
    if let Some(mt) = v.get("mtext") {
        let m = c.mtext.as_mut().ok_or(crate::pyval::PyErr::TypeError)?;
        if let Some(x) = mt.get("extrusion") { m.extrusion = req_v3v(x)?; }
        if let Some(x) = mt.get("insert") { m.insert = req_v3v(x)?; }
        if let Some(x) = mt.get("text_direction") { m.text_direction = req_v3v(x)?; }
        if let Some(x) = mt.get("rotation") { m.rotation = x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?; }
        if let Some(x) = mt.get("width") { m.width = x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?; }
        if let Some(x) = mt.get("defined_height") { m.defined_height = x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?; }
        if let Some(x) = mt.get("column_width") { m.column_width = x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?; }
        if let Some(x) = mt.get("column_gutter_width") { m.column_gutter_width = x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?; }
        if let Some(arr) = mt.get("column_sizes") {
            let arr = arr.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
            m.column_sizes = arr.iter().map(|n| n.as_f64().ok_or(crate::pyval::PyErr::TypeError)).collect::<Res<Vec<_>>>()?;
        }
        if let Some(s) = mt.get("default_content") { m.default_content = s.as_str().ok_or(crate::pyval::PyErr::TypeError)?.to_string(); }
    }
    if let Some(bv) = v.get("block") {
        let b = c.block.as_mut().ok_or(crate::pyval::PyErr::TypeError)?;
        if let Some(x) = bv.get("extrusion") { b.extrusion = req_v3v(x)?; }
        if let Some(x) = bv.get("insert") { b.insert = req_v3v(x)?; }
        if let Some(x) = bv.get("scale") { b.scale = req_v3v(x)?; }
        if let Some(x) = bv.get("rotation") { b.rotation = Some(x.as_f64().ok_or(crate::pyval::PyErr::TypeError)?); }
        if let Some(arr) = bv.get("matrix") {
            let arr = arr.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
            b.matrix = arr.iter().map(|n| n.as_f64().ok_or(crate::pyval::PyErr::TypeError)).collect::<Res<Vec<_>>>()?;
        }
    }
    Ok(())
}

fn req_f64(v: Option<&Value>) -> Res<f64> {
    v.and_then(Value::as_f64).ok_or(crate::pyval::PyErr::TypeError)
}
fn req_i64(v: Option<&Value>) -> Res<i64> {
    v.and_then(Value::as_i64).ok_or(crate::pyval::PyErr::TypeError)
}
fn req_bool(v: Option<&Value>) -> Res<bool> {
    v.and_then(Value::as_bool).ok_or(crate::pyval::PyErr::TypeError)
}
fn req_v2(v: Option<&Value>) -> Res<[f64; 2]> {
    v2(v.ok_or(crate::pyval::PyErr::TypeError)?).ok_or(crate::pyval::PyErr::TypeError)
}
fn req_arr(v: Option<&Value>) -> Res<&Vec<Value>> {
    v.and_then(Value::as_array).ok_or(crate::pyval::PyErr::TypeError)
}
fn f64_array(arr: &[Value]) -> Res<Vec<f64>> {
    let mut out = Vec::new();
    for n in arr {
        out.push(n.as_f64().ok_or(crate::pyval::PyErr::TypeError)?);
    }
    Ok(out)
}
fn v2_array(arr: &[Value]) -> Res<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    for n in arr {
        out.push(v2(n).ok_or(crate::pyval::PyErr::TypeError)?);
    }
    Ok(out)
}
fn source_array(v: Option<&Value>) -> Res<Vec<String>> {
    let Some(arr) = v.and_then(Value::as_array) else { return Ok(Vec::new()); };
    let mut out = Vec::new();
    for n in arr {
        out.push(n.as_str().ok_or(crate::pyval::PyErr::TypeError)?.to_string());
    }
    Ok(out)
}

fn json_to_pattern(lines: &[Value]) -> Res<Vec<PatternLine>> {
    let mut out = Vec::new();
    for l in lines {
        let a = l.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
        let angle = req_f64(a.first())?;
        let base_point = req_v2(a.get(1))?;
        let offset = req_v2(a.get(2))?;
        let dashes = match a.get(3).and_then(Value::as_array) {
            Some(d) => {
                let mut out_d = Vec::new();
                for n in d {
                    out_d.push(n.as_f64().ok_or(crate::pyval::PyErr::TypeError)?);
                }
                out_d
            }
            None => Vec::new(),
        };
        out.push(PatternLine { angle, base_point, offset, dashes });
    }
    Ok(out)
}

fn json_to_gradient(v: &Value) -> Res<Gradient> {
    let o = v.as_object().ok_or(crate::pyval::PyErr::TypeError)?;
    let kind = o.get("kind").and_then(|x| x.as_i64()).unwrap_or(1);
    let number_of_colors = match o.get("colors").or_else(|| o.get("number_of_colors")).and_then(|x| x.as_i64()) {
        Some(v) => v,
        None => 2,
    };
    let color1 = req_i64_array(o.get("color1"))?;
    let aci1 = o.get("aci1").and_then(|x| x.as_i64());
    let color2 = req_i64_array(o.get("color2"))?;
    let aci2 = o.get("aci2").and_then(|x| x.as_i64());
    let one_color = o.get("one_color").and_then(|x| x.as_i64()).unwrap_or(0);
    let rotation = o.get("rotation").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let centered = o.get("centered").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let tint = o.get("tint").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let name = o.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let mut c1 = [0i64; 3];
    let mut c2 = [0i64; 3];
    for i in 0..3 {
        c1[i] = *color1.get(i).unwrap_or(&0);
        c2[i] = *color2.get(i).unwrap_or(&0);
    }
    Ok(Gradient {
        kind,
        number_of_colors,
        color1: c1,
        aci1,
        color2: c2,
        aci2,
        one_color,
        rotation,
        centered,
        tint,
        name,
    })
}

fn req_i64_array(v: Option<&Value>) -> Res<Vec<i64>> {
    let arr = v.and_then(|x| x.as_array()).ok_or(crate::pyval::PyErr::TypeError)?;
    let mut out = Vec::new();
    for n in arr {
        out.push(n.as_i64().ok_or(crate::pyval::PyErr::TypeError)?);
    }
    Ok(out)
}

fn json_to_hatch_paths(paths: &[Value]) -> Res<Vec<Path>> {
    let mut out = Vec::new();
    for p in paths {
        let ty = p.get("type").and_then(|v| v.as_str()).ok_or(crate::pyval::PyErr::TypeError)?;
        let flags = match p.get("flags") {
            Some(v) => req_i64(Some(v))?,
            None => 0,
        };
        let source = source_array(p.get("source"))?;
        if ty == "polyline" {
            let is_closed = match p.get("is_closed") {
                Some(v) => if req_bool(Some(v))? { 1 } else { 0 },
                None => 0,
            };
            let mut vertices = Vec::new();
            for v in req_arr(p.get("vertices"))? {
                let a = v.as_array().ok_or(crate::pyval::PyErr::TypeError)?;
                let x = req_f64(a.first())?;
                let y = req_f64(a.get(1))?;
                let z = match a.get(2) {
                    Some(n) => n.as_f64().ok_or(crate::pyval::PyErr::TypeError)?,
                    None => 0.0,
                };
                vertices.push([x, y, z]);
            }
            out.push(Path::Polyline { flags, is_closed, vertices, source });
        } else if ty == "edge" {
            let mut edges = Vec::new();
            for e in req_arr(p.get("edges"))? {
                let et = e.get("type").and_then(|v| v.as_str()).ok_or(crate::pyval::PyErr::TypeError)?;
                match et {
                    "line" => {
                        let start = req_v2(e.get("start"))?;
                        let end = req_v2(e.get("end"))?;
                        edges.push(Edge::Line { start, end });
                    }
                    "arc" => {
                        let center = req_v2(e.get("center"))?;
                        let radius = req_f64(e.get("radius"))?;
                        let start_angle = req_f64(e.get("start_angle"))?;
                        let end_angle = req_f64(e.get("end_angle"))?;
                        let ccw = req_bool(e.get("ccw"))?;
                        edges.push(Edge::Arc { center, radius, start_angle, end_angle, ccw });
                    }
                    "ellipse" => {
                        let center = req_v2(e.get("center"))?;
                        let major_axis = req_v2(e.get("major_axis"))?;
                        let ratio = req_f64(e.get("ratio"))?;
                        let start_angle = req_f64(e.get("start_angle"))?;
                        let end_angle = req_f64(e.get("end_angle"))?;
                        let ccw = req_bool(e.get("ccw"))?;
                        edges.push(Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw });
                    }
                    "spline" => {
                        let degree = req_i64(e.get("degree"))?;
                        let rational = if req_bool(e.get("rational"))? { 1 } else { 0 };
                        let periodic = if req_bool(e.get("periodic"))? { 1 } else { 0 };
                        let knots = f64_array(req_arr(e.get("knots"))?)?;
                        let control_points = v2_array(req_arr(e.get("control_points"))?)?;
                        let weights = match e.get("weights") {
                            Some(v) => f64_array(req_arr(Some(v))?)?,
                            None => Vec::new(),
                        };
                        let fit_points = match e.get("fit_points") {
                            Some(v) => v2_array(req_arr(Some(v))?)?,
                            None => Vec::new(),
                        };
                        let start_tangent = match e.get("start_tangent") {
                            Some(Value::Null) | None => None,
                            Some(v) => Some(v2(v).ok_or(crate::pyval::PyErr::TypeError)?),
                        };
                        let end_tangent = match e.get("end_tangent") {
                            Some(Value::Null) | None => None,
                            Some(v) => Some(v2(v).ok_or(crate::pyval::PyErr::TypeError)?),
                        };
                        edges.push(Edge::Spline(Spline { degree, rational, periodic, knots, control_points, fit_points, weights, start_tangent, end_tangent }));
                    }
                    _ => return Err(crate::pyval::PyErr::TypeError),
                }
            }
            out.push(Path::Edges { flags, edges, source });
        } else {
            return Err(crate::pyval::PyErr::TypeError);
        }
    }
    Ok(out)
}

fn apply_dimension_post_transform(db: &mut EntityDb, id: Id, m: &dxf_math::Matrix44) -> Res<()> {
    if m != &dxf_math::Matrix44::identity() {
        let record = db.alive_mut(id)?;
        if record.extra.proxy_graphic.is_some() {
            record.extra.proxy_graphic = None;
        }
    }
    let mut xdata = dxf_entity::xdata_api::XData {
        data: db.alive(id)?.entity.xdata.clone(),
    };
    xdata
        .transform(m)
        .map_err(|name| crate::tables::py_err(&name))?;
    db.alive_mut(id)?.entity.xdata = xdata.data;
    Ok(())
}

/// Transform an entity in place through the shared entity transformation code.
pub fn transform_entity(db: &mut crate::entitydb::EntityDb, id: crate::entitydb::Id, m: &dxf_math::Matrix44) -> Res<()> {
    let mut e = dump_entity(db, id)?;
    dxf_entity::explode::transform_entity(&mut e, m).map_err(|name| crate::tables::py_err(&name))?;
    write_back_entity(db, id, &e)?;
    // Upstream DXFGraphic.post_transform after a successful Dimension transform.
    let dxftype = db.alive(id)?.entity.dxftype.clone();
    if matches!(dxftype.as_str(), "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION") {
        apply_dimension_post_transform(db, id, m)?;
    }
    Ok(())
}

#[cfg(test)]
mod loaded_dimension_post_transform_tests {
    use super::*;
    use crate::entitydb::{EntityDb, Id};
    use crate::pyval::PyErr;
    use dxf_codec::tag::{DxfTag, DxfVertex, TagValue};
    use dxf_codec::text::CompiledItem;
    use dxf_math::Matrix44;
    use serde_json::{json, Value};

    const UNIFORM: [f64; 16] = [
        2.0, 0.0, 0.0, 0.0,
        0.0, 2.0, 0.0, 0.0,
        0.0, 0.0, 2.0, 0.0,
        3.0, -4.0, 6.0, 1.0,
    ];
    const NONUNIFORM: [f64; 16] = [
        2.0, 0.0, 0.0, 0.0,
        0.0, 3.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];

    fn dimension_db() -> (EntityDb, Id) {
        let mut db = EntityDb::new("1").unwrap();
        let id = crate::explode_doc::materialize_new_entity_from_json(
            &mut db,
            &json!({
                "type": "DIMENSION",
                "attribs": {
                    "layer": "0",
                    "version": 0,
                    "dimstyle": "Standard",
                    "dimtype": 0,
                    "geometry": "*D1",
                    "defpoint": [0.0, 0.0, 0.0],
                    "defpoint2": [4.0, 0.0, 0.0],
                    "defpoint3": [4.0, 2.0, 0.0],
                    "text_midpoint": [2.0, 1.0, 0.0],
                    "extrusion": [0.0, 0.0, 1.0]
                }
            }),
        )
        .unwrap();
        (db, id)
    }

    fn standard_xdata() -> Vec<CompiledItem> {
        vec![
            CompiledItem::Tag(DxfTag::new(1001, TagValue::Str("APP".into()))),
            CompiledItem::Tag(DxfTag::new(1000, TagValue::Str("tag".into()))),
            CompiledItem::Vertex(DxfVertex::new(1011, vec![1.0, 2.0, 3.0])),
            CompiledItem::Vertex(DxfVertex::new(1012, vec![1.0, 0.0, 0.0])),
            CompiledItem::Tag(DxfTag::new(1041, TagValue::Float(2.0))),
            CompiledItem::Tag(DxfTag::new(1042, TagValue::Float(3.0))),
        ]
    }

    fn install_xdata(db: &mut EntityDb, id: Id, tags: Vec<CompiledItem>, proxy: Option<Vec<u8>>) {
        db.records[id].entity.xdata = vec![("APP".to_string(), tags)];
        db.records[id].extra.proxy_graphic = proxy;
    }

    fn snapshot(db: &EntityDb, id: Id) -> Value {
        let rec = db.alive(id).unwrap();
        json!({
            "dump": dump_entity(db, id).unwrap(),
            "xdata": rec
                .entity
                .xdata
                .iter()
                .map(|(k, group)| json!([k, group.iter().map(|item| item.to_json()).collect::<Vec<_>>()]))
                .collect::<Vec<_>>(),
            "proxy": rec.extra.proxy_graphic,
        })
    }

    #[test]
    fn identity_preserves_proxy_and_transforms_metadata_like_upstream() {
        let (mut db, id) = dimension_db();
        install_xdata(&mut db, id, standard_xdata(), Some(vec![1, 2, 3, 4]));
        let before = snapshot(&db, id);
        let identity = Matrix44::identity();
        assert_eq!(transform_entity(&mut db, id, &identity), Ok(()));
        let after = snapshot(&db, id);
        assert_eq!(before, after);
    }

    #[test]
    fn non_identity_drops_proxy_and_transforms_xdata_once() {
        let (mut db, id) = dimension_db();
        install_xdata(&mut db, id, standard_xdata(), Some(vec![1, 2, 3, 4]));
        let m = Matrix44::from_slice(&UNIFORM).unwrap();
        assert_eq!(transform_entity(&mut db, id, &m), Ok(()));
        let after = snapshot(&db, id);
        assert_eq!(after["proxy"], Value::Null);
        assert_eq!(
            after["xdata"][0][1],
            json!([
                ["tag", 1001, "APP"],
                ["tag", 1000, "tag"],
                ["vertex", 1011, [5.0, 0.0, 12.0]],
                ["vertex", 1012, [2.0, 0.0, 0.0]],
                ["tag", 1041, 4.0],
                ["tag", 1042, 6.0]
            ])
        );
        assert_eq!(after["dump"]["attribs"]["defpoint"], json!([3.0, -4.0, 6.0]));
    }

    #[test]
    fn non_uniform_fails_before_any_mutation() {
        let (mut db, id) = dimension_db();
        install_xdata(&mut db, id, standard_xdata(), Some(vec![1, 2, 3, 4]));
        let before = snapshot(&db, id);
        let m = Matrix44::from_slice(&NONUNIFORM).unwrap();
        assert_eq!(
            transform_entity(&mut db, id, &m),
            Err(PyErr::Named("NonUniformScalingError"))
        );
        assert_eq!(snapshot(&db, id), before);
    }

    #[test]
    fn post_transform_failure_keeps_upstream_mutation_order() {
        let (mut db, id) = dimension_db();
        let mut tags = standard_xdata();
        tags.push(CompiledItem::Tag(DxfTag::new(
            1041,
            TagValue::Str("bad".into()),
        )));
        install_xdata(&mut db, id, tags, Some(vec![1, 2, 3, 4]));
        let before = snapshot(&db, id);
        let m = Matrix44::from_slice(&UNIFORM).unwrap();
        assert_eq!(transform_entity(&mut db, id, &m), Err(PyErr::TypeError));
        let after = snapshot(&db, id);
        assert_eq!(after["dump"]["attribs"]["defpoint"], json!([3.0, -4.0, 6.0]));
        assert_eq!(after["proxy"], Value::Null);
        assert_eq!(after["xdata"], before["xdata"]);
    }
}
