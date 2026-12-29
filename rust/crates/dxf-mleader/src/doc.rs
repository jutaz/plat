//! Drawing-backed MLINE / MLEADERSTYLE logic of `src/ezdxf/entities/mline.py`,
//! `src/ezdxf/render/mline.py` and `MLeaderStyle.audit`: `add_mline`,
//! `set_style`, `MLine.audit`, `MLineStyle.ordered_indices`, `virtual_entities`
//! and the MLEADERSTYLE audit, all working on the `dxf-doc` entity records.

use crate::mline::{MLine, Style, Vertex};
use dxf_doc::audit::{Auditor, ErrorEntry, UNDEFINED_BLOCK, UNDEFINED_TEXT_STYLE};
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, EntityDb, Id, MlineVertex, Obj, Res};
use dxf_doc::factories::{self, Attribs};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::STYLE;
use dxf_doc::xref;
use dxf_math::ocs::Ocs;
use dxf_math::Vec3;
use dxf_codec::tag::TagValue;
use serde_json::{json, Value};

const MLINE_STYLES: &str = "ACAD_MLINESTYLE";
const DXF2000: &str = "AC1015";
const RESET_MLINE_STYLE: i64 = 113;
const INVALID_MLINESTYLE_HANDLE: i64 = 206;
const INVALID_MLINE_VERTEX: i64 = 215;
const CLOSED: i64 = 2;

const STYLE_FILL: i64 = 1;
const STYLE_MITER: i64 = 2;
const START_SQUARE: i64 = 16;
const START_INNER_ARC: i64 = 32;
const START_ROUND: i64 = 64;
const END_SQUARE: i64 = 256;
const END_INNER_ARC: i64 = 512;
const END_ROUND: i64 = 1024;

pub fn fail(name: &str) -> PyErr {
    match name {
        "DXFStructureError" => PyErr::DxfStructureError,
        "DXFValueError" => PyErr::DxfValueError,
        "ZeroDivisionError" => PyErr::Named("ZeroDivisionError"),
        _ => PyErr::Unsupported,
    }
}

fn attr(db: &EntityDb, id: Id, key: &str) -> Res<Value> {
    db.alive(id)?.entity.ns.attr(key).map_err(ns_err)
}

fn int(db: &EntityDb, id: Id, key: &str) -> Res<i64> {
    attr(db, id, key)?.as_i64().ok_or(PyErr::Unsupported)
}

fn float(db: &EntityDb, id: Id, key: &str) -> Res<f64> {
    attr(db, id, key)?.as_f64().ok_or(PyErr::Unsupported)
}

fn string(db: &EntityDb, id: Id, key: &str) -> Res<Option<String>> {
    Ok(attr(db, id, key)?.as_str().map(str::to_string))
}

fn vec3_of(value: &Value) -> Res<Vec3> {
    let a = value.as_array().ok_or(PyErr::Unsupported)?;
    let f = |i: usize| a.get(i).and_then(Value::as_f64).ok_or(PyErr::Unsupported);
    Ok(Vec3::from_xyz(f(0)?, f(1)?, f(2)?))
}

fn jv(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn v3(a: [f64; 3]) -> Vec3 {
    Vec3::from_xyz(a[0], a[1], a[2])
}

pub fn entity_str(db: &EntityDb, id: Id) -> String {
    let handle = db.handle_of(id).ok().flatten().unwrap_or_else(|| "None".to_string());
    format!("{}(#{handle})", db.records[id].entity.dxftype)
}

fn element_offset(e: &[TagValue; 3]) -> f64 {
    match &e[0] {
        TagValue::Float(f) => *f,
        TagValue::Int(i) => *i as f64,
        TagValue::Str(_) => 0.0,
    }
}

/// `MLineStyleElements.append(offset, color, linetype)`.
pub fn append_element(db: &mut EntityDb, style: Id, offset: f64, color: i64, linetype: &str) -> Res<()> {
    let Some(Obj::MLine(elements)) = &mut db.alive_mut(style)?.extra.obj else { return Err(PyErr::Unsupported) };
    elements.push([TagValue::Float(offset), TagValue::Int(color), TagValue::Str(linetype.to_string())]);
    Ok(())
}

pub fn elements(db: &EntityDb, style: Id) -> Res<&Vec<[TagValue; 3]>> {
    match &db.alive(style)?.extra.obj {
        Some(Obj::MLine(e)) => Ok(e),
        _ => Err(PyErr::Unsupported),
    }
}

/// `MLineElements.ordered_indices`: index of the first element with the value.
pub fn ordered_indices(offsets: &[f64]) -> Vec<usize> {
    let mut sorted = offsets.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).expect("comparable offsets"));
    sorted.iter().map(|v| offsets.iter().position(|o| o == v).expect("offset")).collect()
}

fn style_data(db: &EntityDb, style: Id) -> Res<Style> {
    Ok(Style {
        offsets: elements(db, style)?.iter().map(element_offset).collect(),
        start_angle: float(db, style, "start_angle")?,
        end_angle: float(db, style, "end_angle")?,
    })
}

/// `MLine.style`: `None` for an unbound entity.
pub fn style_of(doc: &mut Drawing, id: Id) -> Res<Option<Id>> {
    if doc.tables.db.handle_of(id)?.is_none() {
        return Ok(None);
    }
    if let Some(handle) = string(&doc.tables.db, id, "style_handle")? {
        if let Some(style) = doc.tables.db.get(&handle) {
            return Ok(Some(style));
        }
    }
    let name = string(&doc.tables.db, id, "style_name")?.unwrap_or_default();
    xref::collection_get(doc, MLINE_STYLES, &name)
}

fn load(doc: &mut Drawing, id: Id) -> Res<MLine> {
    let style = match style_of(doc, id)? {
        Some(style) => style_data(&doc.tables.db, style)?,
        None => Style { offsets: Vec::new(), start_angle: 90.0, end_angle: 90.0 },
    };
    let db = &doc.tables.db;
    let vertices = db.alive(id)?.extra.mline.iter().map(|v| Vertex {
        location: v3(v.location),
        line_direction: v3(v.line_direction),
        miter_direction: v3(v.miter_direction),
        line_params: v.line_params.clone(),
        fill_params: v.fill_params.clone(),
    });
    Ok(MLine {
        vertices: vertices.collect(),
        extrusion: vec3_of(&attr(db, id, "extrusion")?)?,
        scale_factor: float(db, id, "scale_factor")?,
        justification: int(db, id, "justification")?,
        flags: int(db, id, "flags")?,
        style,
    })
}

fn store(db: &mut EntityDb, id: Id, mline: &MLine) -> Res<()> {
    db.alive_mut(id)?.extra.mline = mline
        .vertices
        .iter()
        .map(|v| MlineVertex {
            location: arr(v.location),
            line_direction: arr(v.line_direction),
            miter_direction: arr(v.miter_direction),
            line_params: v.line_params.clone(),
            fill_params: v.fill_params.clone(),
        })
        .collect();
    let updates = [
        ("justification", json!(mline.justification), attr(db, id, "justification")?),
        ("scale_factor", json!(mline.scale_factor), attr(db, id, "scale_factor")?),
        ("flags", json!(mline.flags), attr(db, id, "flags")?),
        ("extrusion", jv(mline.extrusion), attr(db, id, "extrusion")?),
    ];
    for (key, value, current) in updates {
        if value != current {
            db.set_ns(id, key, value)?;
        }
    }
    Ok(())
}

fn with_mline(doc: &mut Drawing, id: Id, op: impl FnOnce(&mut MLine) -> Result<(), &'static str>) -> Res<()> {
    let mut mline = load(doc, id)?;
    op(&mut mline).map_err(fail)?;
    store(&mut doc.tables.db, id, &mline)
}

pub fn extend(doc: &mut Drawing, id: Id, vertices: Vec<Vec3>) -> Res<()> {
    with_mline(doc, id, |m| m.extend(vertices))
}

pub fn update_geometry(doc: &mut Drawing, id: Id) -> Res<()> {
    with_mline(doc, id, |m| {
        let locations = m.vertices.iter().map(|v| v.location).collect();
        m.generate_geometry(locations)
    })
}

/// `MLine.set_style(name)`.
pub fn set_style(doc: &mut Drawing, id: Id, name: &str) -> Res<()> {
    if doc.tables.db.handle_of(id)?.is_none() {
        return Ok(());
    }
    let style = xref::collection_get(doc, MLINE_STYLES, name)?.ok_or(PyErr::DxfValueError)?;
    let old = style_of(doc, id)?;
    let db = &mut doc.tables.db;
    let count = elements(db, style)?.len();
    let reset = match old {
        Some(old) => elements(db, old)?.len() != count,
        None => false,
    };
    let handle = db.handle_of(style)?;
    db.set_ns(id, "style_name", json!(name))?;
    db.set_ns(id, "style_handle", json!(handle))?;
    db.set_ns(id, "style_element_count", json!(count))?;
    if reset {
        update_geometry(doc, id)?;
    }
    Ok(())
}

/// `layout.add_mline(vertices, close=..., dxfattribs=...)`.
pub fn add_mline(doc: &mut Drawing, layout: Id, vertices: Vec<Vec3>, close: bool, mut attribs: Attribs) -> Res<Id> {
    if doc.version.as_str() < DXF2000 {
        return Err(PyErr::Named("DXFVersionError"));
    }
    let style_name = match attribs.iter().position(|(k, _)| k == "style_name") {
        Some(pos) => attribs.remove(pos).1.py_str(),
        None => "Standard".to_string(),
    };
    let id = factories::new_entity(&mut doc.tables.db, layout, "MLINE", &attribs)?;
    let flags = doc.tables.db.alive(id)?.entity.ns.get("flags", json!(0)).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
    let flags = if close { flags | CLOSED } else { flags & !CLOSED };
    doc.tables.db.set_ns(id, "flags", json!(flags))?;
    set_style(doc, id, &style_name)?;
    if !vertices.is_empty() {
        extend(doc, id, vertices)?;
    }
    Ok(id)
}

/// MULTILEADER virtual entities (RenderEngine port).
pub fn virtual_mleader_entities(doc: &mut Drawing, id: Id) -> Res<Vec<Value>> {
    crate::render::virtual_mleader_entities(doc, id)
}

/// `MLine.audit(auditor)`.
pub fn audit_mline(auditor: &mut Auditor, doc: &mut Drawing, id: Id) -> Res<()> {
    auditor.audit_entity(&mut doc.tables, id)?;
    let name = entity_str(&doc.tables.db, id);
    let mut fixed = |auditor: &mut Auditor, code: i64, message: String| {
        auditor.fixes.push(ErrorEntry { code, message, entity: Some(id) });
    };

    let by_handle = string(&doc.tables.db, id, "style_handle")?
        .and_then(|h| doc.tables.db.get(&h))
        .filter(|&s| doc.tables.db.records[s].entity.dxftype == "MLINESTYLE");
    match by_handle {
        Some(style) => {
            let style_name = attr(&doc.tables.db, style, "name")?;
            doc.tables.db.set_ns(id, "style_name", style_name)?;
        }
        None => {
            let style_name = string(&doc.tables.db, id, "style_name")?.unwrap_or_default();
            match xref::collection_get(doc, MLINE_STYLES, &style_name)? {
                None => {
                    fixed(auditor, RESET_MLINE_STYLE, format!("Reset MLINESTYLE to \"Standard\" in {name}."));
                    let standard = xref::collection_get(doc, MLINE_STYLES, "Standard")?.ok_or(PyErr::AttributeError)?;
                    let handle = doc.tables.db.handle_of(standard)?;
                    doc.tables.db.set_ns(id, "style_name", json!("Standard"))?;
                    doc.tables.db.set_ns(id, "style_handle", json!(handle))?;
                }
                Some(style) => {
                    fixed(auditor, INVALID_MLINESTYLE_HANDLE, format!("Fixed invalid style handle in {name}."));
                    let handle = doc.tables.db.handle_of(style)?;
                    doc.tables.db.set_ns(id, "style_handle", json!(handle))?;
                }
            }
        }
    }

    let style = style_of(doc, id)?.ok_or(PyErr::AssertionError)?;
    let count = elements(&doc.tables.db, style)?.len();
    doc.tables.db.set_ns(id, "style_element_count", json!(count))?;

    let null = Vec3::from_xyz(0.0, 0.0, 0.0);
    let invalid = doc.tables.db.alive(id)?.extra.mline.iter().any(|v| {
        v3(v.line_direction).isclose(null, 1e-9, 1e-12) || v3(v.miter_direction).isclose(null, 1e-9, 1e-12) || v.line_params.len() != count
    });
    if invalid {
        fixed(auditor, INVALID_MLINE_VERTEX, format!("Execute geometry update for {name}."));
        update_geometry(doc, id)?;
    }
    Ok(())
}

/// `MLeaderStyle.audit(auditor)`.
pub fn audit_mleader_style(auditor: &mut Auditor, doc: &mut Drawing, id: Id) -> Res<()> {
    if !doc.tables.db.records[id].entity.alive {
        return Ok(());
    }
    let name = entity_str(&doc.tables.db, id);
    let get = |doc: &Drawing, key: &str| doc.tables.db.records[id].entity.ns.get(key, Value::Null).map_err(ns_err);

    if let Some(handle) = get(doc, "text_style_handle")?.as_str().map(str::to_string) {
        if doc.tables.db.get(&handle).is_none() {
            let standard = doc.tables.get(STYLE, &PyVal::Str("Standard".into())).ok().map(|ids| ids[0]);
            match standard {
                Some(standard) => {
                    let new_handle = doc.tables.db.handle_of(standard)?;
                    doc.tables.db.set_ns(id, "text_style_handle", json!(new_handle))?;
                    let message = format!("{name}: text_style_handle={handle} is not valid, replaced by 'Standard' text style");
                    auditor.fixes.push(ErrorEntry { code: UNDEFINED_TEXT_STYLE, message, entity: Some(id) });
                }
                None => {
                    doc.tables.db.alive_mut(id)?.entity.ns.discard("text_style_handle");
                    let message = format!("{name}: removed invalid text_style_handle={handle}");
                    auditor.fixes.push(ErrorEntry { code: UNDEFINED_TEXT_STYLE, message, entity: Some(id) });
                }
            }
        }
    }
    for key in ["arrow_head_handle", "block_record_handle"] {
        let Some(handle) = get(doc, key)?.as_str().map(str::to_string) else { continue };
        if handle == "0" || doc.tables.db.get(&handle).is_some() {
            continue;
        }
        doc.tables.db.alive_mut(id)?.entity.ns.discard(key);
        let message = format!("{name}: removed invalid {key}={handle}");
        auditor.fixes.push(ErrorEntry { code: UNDEFINED_BLOCK, message, entity: Some(id) });
    }
    Ok(())
}

/// `ezdxf.render.mline.virtual_entities`: LINE, ARC and HATCH primitives
/// as dumps (`type`, geometry, `color`, `linetype`).
pub fn virtual_entities(doc: &mut Drawing, id: Id) -> Res<Vec<Value>> {
    let mut out: Vec<Value> = Vec::new();
    let mline = load(doc, id)?;
    let style = style_of(doc, id)?;
    if !doc.tables.db.records[id].entity.alive || doc.tables.db.handle_of(id)?.is_none() || mline.vertices.len() < 2 {
        return Ok(out);
    }
    let Some(style) = style else { return Ok(out) };
    let db = &doc.tables.db;
    let elems: Vec<(i64, String)> = elements(db, style)?
        .iter()
        .map(|e| {
            let color = match &e[1] {
                TagValue::Int(i) => *i,
                _ => 0,
            };
            let linetype = match &e[2] {
                TagValue::Str(s) => s.clone(),
                _ => String::new(),
            };
            (color, linetype)
        })
        .collect();
    let style_flags = int(db, style, "flags")?;
    let flag = |f: i64| style_flags & f != 0;
    let ocs = Ocs::new(mline.extrusion);
    let count = elems.len();
    let closed = mline.is_closed();
    let ordered = ordered_indices(&mline.style.offsets);
    let (bottom_index, top_index) = (ordered[0], ordered[ordered.len() - 1]);

    let mut miter_points: Vec<Vec<Vec3>> = Vec::new();
    let mut top_border: Vec<Vec3> = Vec::new();
    let mut bottom_border: Vec<Vec3> = Vec::new();
    for vertex in &mline.vertices {
        if vertex.line_params.len() != count {
            return Ok(out);
        }
        let miter: Vec<Vec3> = vertex
            .line_params
            .iter()
            .map(|p| vertex.location.add(vertex.miter_direction.mul(p.first().copied().unwrap_or(0.0))))
            .collect();
        top_border.push(miter[top_index]);
        bottom_border.push(miter[bottom_index]);
        miter_points.push(miter);
    }
    if closed {
        miter_points.push(miter_points[0].clone());
        top_border.push(top_border[0]);
        bottom_border.push(bottom_border[0]);
    }

    let line = |start: Vec3, end: Vec3, color: i64, linetype: &str| {
        json!({"type": "LINE", "start": jv(start), "end": jv(end), "color": color, "linetype": linetype})
    };
    let create_miter = |miter: &[Vec3]| -> Vec<Value> {
        let (top, bottom) = (miter[top_index], miter[bottom_index]);
        let zero = bottom.lerp(top, 0.5);
        let (top_e, bottom_e) = (&elems[top_index], &elems[bottom_index]);
        vec![line(top, zero, top_e.0, &top_e.1), line(bottom, zero, bottom_e.0, &bottom_e.1)]
    };
    let arc_caps = |start: Vec3, end: Vec3, color1: i64, color2: i64| -> Vec<Value> {
        let center = start.lerp(end, 0.5);
        let radius = end.sub(start).magnitude() / 2.0;
        let angle = start.sub(center).angle_deg();
        let arc = |color: i64, from: f64, to: f64| {
            json!({"type": "ARC", "center": jv(center), "radius": radius, "color": color, "start_angle": from, "end_angle": to})
        };
        if color1 == color2 {
            return vec![arc(color1, angle, angle + 180.0)];
        }
        vec![arc(color1, angle, angle + 90.0), arc(color2, angle + 90.0, angle + 180.0)]
    };
    let round_caps = |miter_index: usize, start_index: usize, end_index: usize| -> Vec<Value> {
        let start = ocs.from_wcs(miter_points[miter_index][start_index]);
        let end = ocs.from_wcs(miter_points[miter_index][end_index]);
        arc_caps(start, end, elems[start_index].0, elems[end_index].0)
    };
    let last = miter_points.len() - 1;

    if !closed {
        if flag(START_SQUARE) {
            out.extend(create_miter(&miter_points[0]));
        }
        if flag(START_ROUND) {
            out.extend(round_caps(0, top_index, bottom_index));
        }
        if flag(START_INNER_ARC) && count > 3 {
            out.extend(round_caps(0, ordered[ordered.len() - 2], ordered[1]));
        }
    }
    for pair in miter_points.windows(2) {
        for (index, (color, linetype)) in elems.iter().enumerate() {
            out.push(line(pair[0][index], pair[1][index], *color, linetype));
        }
    }
    if flag(STYLE_MITER) {
        for (index, miter) in miter_points.iter().enumerate() {
            if index != last && (closed || index != 0) {
                out.extend(create_miter(miter));
            }
        }
    }
    if !closed {
        if flag(END_SQUARE) {
            out.extend(create_miter(&miter_points[last]));
        }
        if flag(END_ROUND) {
            out.extend(round_caps(last, bottom_index, top_index));
        }
        if flag(END_INNER_ARC) && count > 3 {
            out.extend(round_caps(last, ordered[1], ordered[ordered.len() - 2]));
        }
    }
    if flag(STYLE_FILL) {
        let n = bottom_border.len();
        let mut bulges = vec![0.0; n * 2];
        if !closed {
            if flag(END_ROUND) {
                bulges[n - 1] = 1.0;
            }
            if flag(START_ROUND) {
                let end = bulges.len() - 1;
                bulges[end] = 1.0;
            }
        }
        let points: Vec<Vec3> = bottom_border
            .iter()
            .map(|p| ocs.from_wcs(*p))
            .chain(top_border.iter().rev().map(|p| ocs.from_wcs(*p)))
            .collect();
        let elevation = ocs.from_wcs(bottom_border[0]).z;
        let vertices: Vec<Value> = points.iter().zip(&bulges).map(|(p, b)| json!([p.x, p.y, b])).collect();
        let hatch = json!({
            "type": "HATCH", "color": int(db, style, "fill_color")?, "elevation": [0.0, 0.0, elevation],
            "extrusion": jv(mline.extrusion), "vertices": vertices,
        });
        out.insert(0, hatch);
    }
    Ok(out)
}
