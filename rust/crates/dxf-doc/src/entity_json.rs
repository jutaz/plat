//! Canonical JSON form for entity content and write-back into a copied record.
//!
//! The JSON shape matches what `dxf_entity::explode::transform_entity` reads and
//! writes: `{"type", "attribs", ...}` plus type-specific content fields.

use crate::entitydb::{EntityDb, Id, Res};
use crate::hatch::{Edge, Path, PatternLine, Spline};
use serde_json::{json, Map, Value};

fn v3(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2).and_then(Value::as_f64).unwrap_or(0.0),
    ])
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
            out["text"] = json!(record.extra.text.clone().unwrap_or_default());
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
                let Ok(vr) = db.alive(v) else { continue };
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
                if let Ok(sr) = db.alive(seqend) {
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
        }
        "HATCH" => {
            if let Some(h) = &record.extra.hatch {
                out["paths"] = hatch_paths_to_json(&h.paths);
                out["pattern"] = match &h.pattern { Some(lines) => pattern_to_json(lines), None => json!([]) };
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
                let Ok(sr) = db.alive(sid) else { continue };
                if sr.entity.dxftype != "ATTRIB" {
                    continue;
                }
                let mut a = dump_entity(db, sid)?;
                if let Some(text) = sr.extra.text.clone() {
                    a["text"] = json!(text);
                }
                attribs_out.push(a);
            }
            if !attribs_out.is_empty() {
                out["attrib_entities"] = Value::Array(attribs_out);
            }
            if let Some(seqend) = record.extra.seqend {
                if let Ok(sr) = db.alive(seqend) {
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
        }
        _ => {}
    }
    Ok(out)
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

pub fn apply_entity_json(db: &mut EntityDb, id: Id, ent: &Value) -> Res<()> {
    let ty = ent["type"].as_str().unwrap_or("").to_string();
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
                    if let Some(a) = p.as_array() {
                        if a.len() == 5 {
                            out.push([
                                a[0].as_f64().unwrap_or(0.0),
                                a[1].as_f64().unwrap_or(0.0),
                                a[2].as_f64().unwrap_or(0.0),
                                a[3].as_f64().unwrap_or(0.0),
                                a[4].as_f64().unwrap_or(0.0),
                            ]);
                        }
                    }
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
            let mut s = db.records[id].extra.spline.clone().unwrap_or_default();
            if let Some(arr) = ent.get("control_points").and_then(|v| v.as_array()) {
                s.control_points = arr.iter().filter_map(v3).collect();
            }
            if let Some(arr) = ent.get("fit_points").and_then(|v| v.as_array()) {
                s.fit_points = arr.iter().filter_map(v3).collect();
            }
            if let Some(arr) = ent.get("knots").and_then(|v| v.as_array()) {
                s.knots = arr.iter().filter_map(|v| v.as_f64()).collect();
            }
            if let Some(arr) = ent.get("weights").and_then(|v| v.as_array()) {
                s.weights = arr.iter().filter_map(|v| v.as_f64()).collect();
            }
            db.records[id].extra.spline = Some(s);
        }
        "POLYLINE" => {
            // update existing vertex sub-entities in place
            if let Some(verts) = ent.get("vertices").and_then(|v| v.as_array()) {
                let mut vi = 0usize;
                let subs: Vec<Id> = db.records[id].extra.subs.clone();
                for sid in subs {
                    let Ok(sr) = db.alive(sid) else { continue };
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
        "HATCH" => {
            if let Some(h) = db.records[id].extra.hatch.as_mut() {
                if let Some(paths) = ent.get("paths").and_then(|v| v.as_array()) {
                    h.paths = json_to_hatch_paths(paths);
                }
                if let Some(lines) = ent.get("pattern").and_then(|v| v.as_array()) {
                    h.pattern = Some(json_to_pattern(lines));
                }
            }
        }
        "MESH" => {
            if let Some(m) = db.records[id].extra.mesh.as_mut() {
                if let Some(arr) = ent.get("vertices").and_then(|v| v.as_array()) {
                    m.vertices = arr.iter().filter_map(v3).collect();
                }
                if let Some(arr) = ent.get("faces").and_then(|v| v.as_array()) {
                    m.faces = arr.iter().filter_map(|f| f.as_array().map(|a| a.iter().filter_map(|n| n.as_i64()).collect())).collect();
                }
                if let Some(arr) = ent.get("edges").and_then(|v| v.as_array()) {
                    m.edges = arr.iter().filter_map(|e| e.as_array().map(|a| a.iter().filter_map(|n| n.as_i64()).collect::<Vec<_>>())).flatten().collect();
                }
                if let Some(arr) = ent.get("creases").and_then(|v| v.as_array()) {
                    m.creases = arr.iter().filter_map(|n| n.as_f64().map(|x| x as f32)).collect();
                }
            }
        }
        "LEADER" => {
            if let Some(arr) = ent.get("vertices").and_then(|v| v.as_array()) {
                db.records[id].extra.vertices = arr.iter().filter_map(|p| p.as_array().map(|a| a.iter().filter_map(|n| n.as_f64()).collect())).collect();
            }
        }
        _ => {}
    }
    Ok(())
}

fn json_to_pattern(lines: &[Value]) -> Vec<PatternLine> {
    let mut out = Vec::new();
    for l in lines {
        let Some(a) = l.as_array() else { continue };
        let angle = a.first().and_then(|v| v.as_f64()).unwrap_or(0.0);
        let base_point = a.get(1).and_then(v2).unwrap_or([0.0, 0.0]);
        let offset = a.get(2).and_then(v2).unwrap_or([0.0, 0.0]);
        let dashes = a.get(3).and_then(|v| v.as_array()).map(|d| d.iter().filter_map(|n| n.as_f64()).collect()).unwrap_or_default();
        out.push(PatternLine { angle, base_point, offset, dashes });
    }
    out
}

fn json_to_hatch_paths(paths: &[Value]) -> Vec<Path> {
    let mut out = Vec::new();
    for p in paths {
        let ty = p.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if ty == "polyline" {
            let is_closed = if p.get("is_closed").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 };
            let vertices = p.get("vertices").and_then(|v| v.as_array()).map(|arr| {
                arr.iter().filter_map(|v| {
                    let a = v.as_array()?;
                    Some([
                        a.first()?.as_f64()?,
                        a.get(1)?.as_f64()?,
                        a.get(2).and_then(|n| n.as_f64()).unwrap_or(0.0),
                    ])
                }).collect()
            }).unwrap_or_default();
            out.push(Path::Polyline { flags: 0, is_closed, vertices, source: Vec::new() });
        } else if ty == "edge" {
            let mut edges = Vec::new();
            for e in p.get("edges").and_then(|v| v.as_array()).into_iter().flatten() {
                let et = e.get("type").and_then(|v| v.as_str()).unwrap_or("");
                match et {
                    "line" => {
                        let start = e.get("start").and_then(v2).unwrap_or([0.0,0.0]);
                        let end = e.get("end").and_then(v2).unwrap_or([0.0,0.0]);
                        edges.push(Edge::Line { start, end });
                    }
                    "arc" => {
                        let center = e.get("center").and_then(v2).unwrap_or([0.0,0.0]);
                        let radius = e.get("radius").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let start_angle = e.get("start_angle").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let end_angle = e.get("end_angle").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let ccw = e.get("ccw").and_then(|v| v.as_bool()).unwrap_or(true);
                        edges.push(Edge::Arc { center, radius, start_angle, end_angle, ccw });
                    }
                    "ellipse" => {
                        let center = e.get("center").and_then(v2).unwrap_or([0.0,0.0]);
                        let major_axis = e.get("major_axis").and_then(v2).unwrap_or([1.0,0.0]);
                        let ratio = e.get("ratio").and_then(|v| v.as_f64()).unwrap_or(1.0);
                        let start_angle = e.get("start_angle").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let end_angle = e.get("end_angle").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let ccw = e.get("ccw").and_then(|v| v.as_bool()).unwrap_or(true);
                        edges.push(Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw });
                    }
                    "spline" => {
                        let degree = e.get("degree").and_then(|v| v.as_i64()).unwrap_or(3);
                        let rational = if e.get("rational").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 };
                        let periodic = if e.get("periodic").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 };
                        let knots = e.get("knots").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|n| n.as_f64()).collect()).unwrap_or_default();
                        let control_points = e.get("control_points").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(v2).collect()).unwrap_or_default();
                        let weights = e.get("weights").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|n| n.as_f64()).collect()).unwrap_or_default();
                        let fit_points = e.get("fit_points").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(v2).collect()).unwrap_or_default();
                        let start_tangent = e.get("start_tangent").and_then(v2);
                        let end_tangent = e.get("end_tangent").and_then(v2);
                        edges.push(Edge::Spline(Spline { degree, rational, periodic, knots, control_points, fit_points, weights, start_tangent, end_tangent }));
                    }
                    _ => {}
                }
            }
            out.push(Path::Edges { flags: 0, edges, source: Vec::new() });
        }
    }
    out
}
