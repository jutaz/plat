//! Canonical JSON form for entity content and write-back into a copied record.
//!
//! The JSON shape matches what `dxf_entity::explode::transform_entity` reads and
//! writes: `{"type", "attribs", ...}` plus type-specific content fields.

use crate::entitydb::{EntityDb, Id, Res};
use crate::hatch::{Edge, Path, PatternLine, Spline};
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
        "HATCH" => {
            if let Some(h) = &record.extra.hatch {
                out["paths"] = hatch_paths_to_json(&h.paths);
                out["pattern"] = match &h.pattern { Some(lines) => pattern_to_json(lines), None => Value::Null };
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
        "HATCH" => {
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
        _ => {}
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
