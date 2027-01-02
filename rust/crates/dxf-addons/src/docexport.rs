//! Add-on renderers that write into a `dxf-doc` layout: `binpacking.export_dxf`
//! and `R12Spline.render`.

use crate::binpacking::BinRef;
use dxf_doc::drawing::Drawing;
use dxf_doc::entities::create_db_entry;
use dxf_doc::entitydb::{ns_err, EntityDb, Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{to_json, BLOCK_RECORD};
use dxf_entity::graphic::{transform_line, transform_text, LineState, TextState};
use dxf_math::ucs::Ucs;
use dxf_math::{Matrix44, Ocs, OcsTransform, Vec3};
use serde_json::{json, Value};

const POLYFACE_MESH: i64 = 64;
const VERTEX_POLYFACE_MESH: i64 = 192;
const VERTEX_FACE_RECORD: i64 = 128;
const POLYLINE_CLOSED: i64 = 1;
const SPLINE_FIT_VERTICES_ADDED: i64 = 4;
const QUADRATIC_BSPLINE: i64 = 5;
const CUBIC_BSPLINE: i64 = 6;
const VTX_SPLINE_VERTEX_CREATED: i64 = 8;
const VTX_SPLINE_FRAME_CONTROL_POINT: i64 = 16;
const TEXT_HEIGHT: f64 = 0.25;
const ROTATION_90: f64 = 90.0;
const VTX_NAMES: [&str; 4] = ["vtx0", "vtx1", "vtx2", "vtx3"];
/// colors.RED, GREEN, BLUE, MAGENTA, CYAN
const RGB: [i64; 5] = [1, 3, 5, 6, 4];
const ALIGN_BOTTOM_LEFT: (i64, i64) = (0, 1);
const ALIGN_TOP_LEFT: (i64, i64) = (0, 3);

pub fn modelspace(doc: &Drawing) -> Res<Id> {
    Ok(doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".to_string()))?[0])
}

fn xyz(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn pyxyz(v: Vec3) -> PyVal {
    PyVal::List(vec![PyVal::Float(v.x), PyVal::Float(v.y), PyVal::Float(v.z)])
}

fn json_vec(v: &Value) -> Res<Vec3> {
    let a = v.as_array().ok_or(PyErr::Unsupported)?;
    let at = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    Ok(Vec3::from_xyz(at(0), at(1), at(2)))
}

fn num_attr(db: &EntityDb, id: Id, key: &str) -> Res<f64> {
    db.alive(id)?.entity.ns.attr(key).map_err(ns_err)?.as_f64().ok_or(PyErr::Unsupported)
}

fn geo(e: dxf_math::constructions::GeoError) -> PyErr {
    PyErr::Named(e.name())
}

/// `str(payload)` for the JSON payload kinds the bridge can carry.
fn payload_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".to_string(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Value::Number(n) if n.is_f64() => dxf_codec::pynum::py_float_repr(n.as_f64().unwrap_or(0.0)),
        other => other.to_string(),
    }
}

fn add_line(doc: &mut Drawing, layout: Id, v1: Vec3, v2: Vec3, layer: &str, m: &Matrix44) -> Res<()> {
    let version = doc.version.clone();
    let args = Args { positional: vec![pyxyz(v1), pyxyz(v2)], ..Args::default() };
    let attribs: Attribs = vec![("layer".to_string(), PyVal::Str(layer.to_string()))];
    let id = factories::add(&mut doc.tables.db, &version, layout, "add_line", &args, &attribs)?;
    let state = LineState { start: v1, end: v2, thickness: None, extrusion: None };
    let out = transform_line(state, m);
    let db = &mut doc.tables.db;
    db.set_ns(id, "start", xyz(out.start))?;
    db.set_ns(id, "end", xyz(out.end))?;
    if let Some(t) = out.thickness {
        db.set_ns(id, "thickness", json!(t))?;
    }
    db.set_ns(id, "extrusion", xyz(out.extrusion.ok_or(PyErr::Unsupported)?))
}

/// `Text.transform(m)` of a text created by `add_text` + `set_placement`.
fn transform_text_entity(db: &mut EntityDb, id: Id, m: &Matrix44) -> Res<()> {
    let ns = &db.alive(id)?.entity.ns;
    let get = |key: &str| ns.attr(key).map_err(ns_err);
    let extrusion = json_vec(&get("extrusion")?)?;
    let state = TextState {
        insert: json_vec(&get("insert")?)?,
        align_point: if ns.hasattr("align_point") { Some(json_vec(&get("align_point")?)?) } else { None },
        rotation: num_attr(db, id, "rotation")?,
        oblique: if ns.hasattr("oblique") { num_attr(db, id, "oblique")? } else { 0.0 },
        width: num_attr(db, id, "width")?,
        height: num_attr(db, id, "height")?,
        extrusion,
        thickness: if ns.hasattr("thickness") { Some(num_attr(db, id, "thickness")?) } else { None },
    };
    let had_oblique = ns.hasattr("oblique");
    let uniform = OcsTransform::from_extrusion(extrusion, m).map_err(geo)?.scale_uniform;
    let out = transform_text(state, m).map_err(geo)?;
    db.set_ns(id, "insert", xyz(out.insert))?;
    db.set_ns(id, "align_point", xyz(out.align_point.unwrap_or(out.insert)))?;
    if had_oblique || !uniform {
        db.set_ns(id, "oblique", json!(out.oblique))?;
    }
    db.set_ns(id, "width", json!(out.width))?;
    db.set_ns(id, "height", json!(out.height))?;
    db.set_ns(id, "rotation", json!(out.rotation))?;
    if let Some(t) = out.thickness {
        db.set_ns(id, "thickness", json!(t))?;
    }
    db.set_ns(id, "extrusion", xyz(out.extrusion))
}

#[allow(clippy::too_many_arguments)]
fn add_text(
    doc: &mut Drawing,
    layout: Id,
    text: &str,
    layer: &str,
    rotation: Option<f64>,
    align: Option<(i64, i64)>,
    at: Vec3,
    m: &Matrix44,
) -> Res<()> {
    let version = doc.version.clone();
    let args = Args { positional: vec![PyVal::Str(text.to_string())], height: Some(PyVal::Float(TEXT_HEIGHT)), ..Args::default() };
    let attribs: Attribs = vec![("layer".to_string(), PyVal::Str(layer.to_string()))];
    let id = factories::add(&mut doc.tables.db, &version, layout, "add_text", &args, &attribs)?;
    let db = &mut doc.tables.db;
    if let Some(r) = rotation {
        db.set_ns(id, "rotation", json!(r))?;
    }
    if let Some((halign, valign)) = align {
        db.set_ns(id, "halign", json!(halign))?;
        db.set_ns(id, "valign", json!(valign))?;
    }
    db.set_ns(id, "insert", xyz(at))?;
    db.set_ns(id, "align_point", xyz(at))?;
    transform_text_entity(db, id, m)
}

/// `Polyface` built by `Mesh.render_polyface` (`add_polyface` + `append_faces`).
fn add_polyface(doc: &mut Drawing, layout: Id, attribs: &Attribs, vertices: &[Vec3], records: &[Vec<i64>]) -> Res<Id> {
    let db = &mut doc.tables.db;
    let mut poly_attribs = attribs.clone();
    poly_attribs.retain(|(k, _)| k != "flags");
    poly_attribs.push(("flags".to_string(), PyVal::Int(POLYFACE_MESH)));
    let polyface = factories::new_entity(db, layout, "POLYLINE", &poly_attribs)?;
    let layer = db.alive(polyface)?.entity.ns.get("layer", json!("0")).map_err(ns_err)?;
    let owner = db.alive(polyface)?.entity.ns.attr("owner").map_err(ns_err)?;
    let paperspace = db.alive(polyface)?.entity.ns.attr("paperspace").map_err(ns_err)?;
    let mut subs = Vec::new();
    for v in vertices {
        let attribs = vec![
            ("flags".to_string(), json!(VERTEX_POLYFACE_MESH)),
            ("layer".to_string(), layer.clone()),
            ("location".to_string(), xyz(*v)),
        ];
        subs.push(create_db_entry(db, "VERTEX", attribs)?);
    }
    for rec in records {
        let mut attribs: Vec<(String, Value)> = Vec::new();
        for (k, v) in attribs_json(&poly_attribs)? {
            attribs.push((k, v));
        }
        attribs.retain(|(k, _)| k != "flags");
        attribs.push(("flags".to_string(), json!(VERTEX_FACE_RECORD)));
        attribs.push(("location".to_string(), json!([0.0, 0.0, 0.0])));
        for (name, index) in VTX_NAMES.iter().zip(rec) {
            attribs.push((name.to_string(), json!(index)));
        }
        subs.push(create_db_entry(db, "VERTEX", attribs)?);
    }
    for s in &subs {
        db.set_ns(*s, "owner", owner.clone())?;
        db.set_ns(*s, "paperspace", paperspace.clone())?;
    }
    db.records[polyface].extra.subs.extend(subs);
    db.set_ns(polyface, "m_count", json!(vertices.len()))?;
    db.set_ns(polyface, "n_count", json!(records.len()))?;
    Ok(polyface)
}

fn attribs_json(a: &Attribs) -> Res<Vec<(String, Value)>> {
    a.iter().map(|(k, v)| Ok((k.clone(), to_json(v)?))).collect()
}

fn add_frame(doc: &mut Drawing, layout: Id, bin: &crate::binpacking::Bin, m: &Matrix44) -> Res<()> {
    let layer = "FRAME";
    let (x0, y0, z0) = (0.0, 0.0, 0.0);
    let (x1, y1, z1) = (bin.width, bin.height, bin.depth);
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)];
    for w in corners.windows(2) {
        let ((sx, sy), (ex, ey)) = (w[0], w[1]);
        add_line(doc, layout, Vec3::from_xyz(sx, sy, z0), Vec3::from_xyz(ex, ey, z0), layer, m)?;
        add_line(doc, layout, Vec3::from_xyz(sx, sy, z1), Vec3::from_xyz(ex, ey, z1), layer, m)?;
    }
    for (x, y) in &corners[..4] {
        add_line(doc, layout, Vec3::from_xyz(*x, *y, z0), Vec3::from_xyz(*x, *y, z1), layer, m)?;
    }
    add_text(doc, layout, &payload_str(&bin.name), layer, None, None, Vec3::from_xyz(x0 + 0.25, y1 - 0.5, z1), m)
}

fn add_mesh(doc: &mut Drawing, layout: Id, item: &crate::binpacking::Item, color: i64, m: &Matrix44) -> Res<()> {
    let mut mesh = dxf_render::forms::cube(false);
    let [sx, sy, sz] = item.dimension();
    mesh.scale(sx, sy, sz);
    let [x, y, z] = item.position;
    mesh.translate(Vec3::from_xyz(x, y, z));
    let (vertices, records) = mesh.render_polyface(Some(m), None).map_err(PyErr::Named)?;
    let attribs: Attribs = vec![
        ("layer".to_string(), PyVal::Str("ITEMS".to_string())),
        ("color".to_string(), PyVal::Int(color)),
    ];
    add_polyface(doc, layout, &attribs, &vertices, &records)?;
    let (rotation, align) = if sy > sx { (Some(ROTATION_90), ALIGN_TOP_LEFT) } else { (None, ALIGN_BOTTOM_LEFT) };
    add_text(doc, layout, &payload_str(&item.payload), "TEXT", rotation, Some(align), Vec3::from_xyz(x + 0.25, y + 0.25, z + sz), m)
}

/// `binpacking.export_dxf(layout, bins, offset)`.
pub fn export_dxf(doc: &mut Drawing, layout: Id, bins: &[BinRef], offset: [f64; 3]) -> Res<()> {
    let offset = Vec3::from_xyz(offset[0], offset[1], offset[2]);
    let mut start = Vec3::from_xyz(0.0, 0.0, 0.0);
    let mut index = 0;
    for bin in bins {
        let m = Matrix44::translate(start.x, start.y, start.z);
        let bin = bin.borrow();
        add_frame(doc, layout, &bin, &m)?;
        for item in &bin.items {
            add_mesh(doc, layout, &item.borrow(), RGB[index], &m)?;
            index += 1;
            if index >= RGB.len() {
                index = 0;
            }
        }
        start = start + offset;
    }
    Ok(())
}

fn add_spline_vertices(db: &mut EntityDb, polyline: Id, points: &[Vec3], flags: i64) -> Res<()> {
    let rec = db.alive(polyline)?;
    let layer = rec.entity.ns.attr("layer").map_err(ns_err)?;
    let owner = rec.entity.ns.attr("owner").map_err(ns_err)?;
    let paperspace = rec.entity.ns.attr("paperspace").map_err(ns_err)?;
    let linetype = rec.entity.ns.hasattr("linetype").then(|| rec.entity.ns.attr("linetype")).transpose().map_err(ns_err)?;
    for p in points {
        let mut attribs = vec![
            ("flags".to_string(), json!(flags)),
            ("owner".to_string(), db.alive(polyline)?.entity.ns.attr("handle").map_err(ns_err)?),
            ("layer".to_string(), layer.clone()),
        ];
        if let Some(lt) = &linetype {
            attribs.push(("linetype".to_string(), lt.clone()));
        }
        attribs.push(("location".to_string(), xyz(*p)));
        let v = create_db_entry(db, "VERTEX", attribs)?;
        db.set_ns(v, "owner", owner.clone())?;
        db.set_ns(v, "paperspace", paperspace.clone())?;
        db.records[polyline].extra.subs.push(v);
    }
    Ok(())
}

/// `R12Spline.render(layout, segments, ucs, dxfattribs)`.
#[allow(clippy::too_many_arguments)]
pub fn r12spline_render(
    doc: &mut Drawing,
    layout: Id,
    points: Vec<Vec3>,
    degree: i64,
    closed: bool,
    segments: i64,
    ucs: Option<&Ucs>,
    attribs: &Attribs,
) -> Res<Id> {
    let version = doc.version.clone();
    let args = Args { positional: vec![PyVal::List(vec![])], ..Args::default() };
    let polyline = factories::add(&mut doc.tables.db, &version, layout, "add_polyline2d", &args, attribs)?;
    let db = &mut doc.tables.db;
    let flags = SPLINE_FIT_VERTICES_ADDED | if closed { POLYLINE_CLOSED } else { 0 };
    db.set_ns(polyline, "flags", json!(flags))?;
    let smooth = match degree {
        2 => QUADRATIC_BSPLINE,
        3 => CUBIC_BSPLINE,
        _ => return Err(PyErr::ValueError),
    };
    db.set_ns(polyline, "smooth_type", json!(smooth))?;
    if let Some(u) = ucs {
        db.set_ns(polyline, "extrusion", xyz(u.uz()))?;
    }
    let fit = dxf_tools::render_small::curves::r12spline_approximate(points.clone(), degree, closed, segments, ucs).map_err(geo)?;
    add_spline_vertices(db, polyline, &fit, VTX_SPLINE_VERTEX_CREATED)?;
    let mut control = points;
    if let Some(u) = ucs {
        control = control.iter().map(|p| u.to_ocs(*p)).collect::<Result<_, _>>().map_err(geo)?;
        let first = control.first().ok_or(PyErr::IndexError)?;
        db.set_ns(polyline, "elevation", json!([0.0, 0.0, first.z]))?;
    }
    add_spline_vertices(db, polyline, &control, VTX_SPLINE_FRAME_CONTROL_POINT)?;
    Ok(polyline)
}
