//! Drawing level HATCH operations (`layout.add_hatch`, `Hatch.set_*`,
//! `Hatch.associate`, `Hatch.bgcolor`) mirroring `hatch.py` / `polygon.py`.
//! `docless` marks an entity that Python holds without a document
//! (`Hatch.new()`, `Hatch.from_text()`): no `$MEASUREMENT` lookup, no
//! gradient version check, nothing to associate.

use crate::drawing::Drawing;
use crate::entities::{self, new_gfx};
use crate::entitydb::{ns_err, Id, Res};
use crate::factories::{self, Attribs};
use crate::hatch::{int2rgb, rgb2int, Gradient, Hatch, Path, PatternLine};
use crate::pyval::{PyErr, PyVal};
use crate::tables::py_err;
use dxf_codec::xtags::XTags;
use serde_json::{json, Value};

const DXF2000: &str = "AC1015";
const DXF2004: &str = "AC1018";
const LOAD_VERSION: &str = "AC1027";
const BGCOLOR_APPID: &str = "HATCHBACKGROUNDCOLOR";
const BGCOLOR_CODE: i64 = 1071;
/// `-0b111110000000000000000000000000`
const BGCOLOR_MAGIC: i64 = -0b111110000000000000000000000000;
const HATCH_TYPE_PREDEFINED: i64 = 1;
const SOLID: &str = "SOLID";
const DEFAULT_PATTERN: &str = "ANSI31";
const IMPERIAL: i64 = 0;
const ISO: i64 = 1;
const GRADIENT_TYPES: [&str; 9] = [
    "LINEAR", "CYLINDER", "INVCYLINDER", "SPHERICAL", "INVSPHERICAL", "HEMISPHERICAL", "INVHEMISPHERICAL", "CURVED", "INVCURVED",
];

pub fn hatch_mut(doc: &mut Drawing, id: Id) -> Res<&mut Hatch> {
    doc.tables.db.alive_mut(id)?.extra.hatch.as_mut().ok_or(PyErr::Unsupported)
}

fn ns_i64(doc: &Drawing, id: Id, key: &str) -> Res<i64> {
    doc.tables.db.alive(id)?.entity.ns.attr(key).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)
}

fn ns_f64(doc: &Drawing, id: Id, key: &str) -> Res<f64> {
    doc.tables.db.alive(id)?.entity.ns.attr(key).map_err(ns_err)?.as_f64().ok_or(PyErr::Unsupported)
}

fn set(doc: &mut Drawing, id: Id, key: &str, value: Value) -> Res<()> {
    doc.tables.db.set_ns(id, key, value)
}

/// `Hatch.new()`: an entity without document and handle.
pub fn new_docless(doc: &mut Drawing) -> Res<Id> {
    let id = doc.tables.db.push(new_gfx("HATCH", Vec::new())?);
    doc.tables.db.alive_mut(id)?.extra.hatch = Some(Hatch::default());
    Ok(id)
}

/// `Hatch.from_text(text)`.
pub fn from_text(doc: &mut Drawing, text: &str) -> Res<Id> {
    let tags = XTags::from_text(text).map_err(|_| PyErr::DxfStructureError)?;
    let record = entities::load_any(LOAD_VERSION, &tags)?;
    Ok(doc.tables.db.push(record))
}

/// `layout.add_hatch(color, dxfattribs)`.
pub fn add_hatch(doc: &mut Drawing, layout: Id, color: i64, dxfattribs: Attribs) -> Res<Id> {
    if doc.version.as_str() < DXF2000 {
        return Err(PyErr::Named("DXFVersionError"));
    }
    let forced = ["solid_fill", "color", "pattern_name"];
    let mut attribs: Attribs = dxfattribs.into_iter().filter(|(k, _)| !forced.contains(&k.as_str())).collect();
    attribs.push(("solid_fill".to_string(), PyVal::Int(1)));
    attribs.push(("color".to_string(), PyVal::Int(color)));
    attribs.push(("pattern_name".to_string(), PyVal::Str(SOLID.to_string())));
    let id = factories::new_entity(&mut doc.tables.db, layout, "HATCH", &attribs)?;
    doc.tables.db.alive_mut(id)?.extra.hatch = Some(Hatch::default());
    Ok(id)
}

pub fn has_solid_fill(doc: &Drawing, id: Id) -> Res<bool> {
    Ok(ns_i64(doc, id, "solid_fill")? != 0)
}

pub fn set_seed_points(doc: &mut Drawing, id: Id, points: Vec<[f64; 2]>) -> Res<()> {
    let count = points.len();
    hatch_mut(doc, id)?.set_seeds(points)?;
    set(doc, id, "n_seed_points", json!(count))
}

fn measurement(doc: &Drawing, docless: bool) -> i64 {
    if docless {
        return ISO;
    }
    match doc.header.get("$MEASUREMENT", PyVal::Int(ISO)) {
        PyVal::Int(i) => i64::from(i != 0),
        PyVal::Bool(b) => i64::from(b),
        PyVal::Float(x) => i64::from(x != 0.0),
        _ => ISO,
    }
}

pub struct PatternFill {
    pub name: String,
    pub color: i64,
    pub angle: f64,
    pub scale: f64,
    pub double: i64,
    pub style: i64,
    pub pattern_type: i64,
    pub definition: Option<Vec<PatternLine>>,
}

/// `DXFPolygon.set_pattern_fill`.
pub fn set_pattern_fill(doc: &mut Drawing, id: Id, docless: bool, fill: PatternFill) -> Res<()> {
    hatch_mut(doc, id)?.gradient = None;
    set(doc, id, "solid_fill", json!(0))?;
    set(doc, id, "pattern_name", json!(fill.name))?;
    set(doc, id, "color", json!(fill.color))?;
    set(doc, id, "pattern_scale", json!(fill.scale))?;
    set(doc, id, "pattern_angle", json!(fill.angle))?;
    set(doc, id, "pattern_double", json!(fill.double))?;
    set(doc, id, "hatch_style", json!(fill.style))?;
    set(doc, id, "pattern_type", json!(fill.pattern_type))?;
    let lines = match fill.definition {
        Some(lines) => lines,
        None => {
            let table = dxf_tools::pattern::load(if measurement(doc, docless) != 0 { ISO } else { IMPERIAL }, None);
            let lines = table.get(&fill.name).or_else(|| table.get(DEFAULT_PATTERN)).ok_or(PyErr::KeyError)?;
            crate::hatch::pattern_lines_from(lines)
        }
    };
    let (factor, angle) = (ns_f64(doc, id, "pattern_scale")?, ns_f64(doc, id, "pattern_angle")?);
    hatch_mut(doc, id)?.set_pattern_definition(lines, factor, angle);
    Ok(())
}

/// `DXFPolygon.set_pattern_scale`.
pub fn set_pattern_scale(doc: &mut Drawing, id: Id, scale: f64) -> Res<()> {
    if has_solid_fill(doc, id)? {
        return Ok(());
    }
    let current = ns_f64(doc, id, "pattern_scale")?;
    if current == 0.0 {
        return Err(PyErr::Named("ZeroDivisionError"));
    }
    hatch_mut(doc, id)?.scale_pattern(1.0 / current * scale, 0.0)?;
    set(doc, id, "pattern_scale", json!(scale))
}

/// `DXFPolygon.set_pattern_angle`.
pub fn set_pattern_angle(doc: &mut Drawing, id: Id, angle: f64) -> Res<()> {
    if has_solid_fill(doc, id)? {
        return Ok(());
    }
    let current = ns_f64(doc, id, "pattern_angle")?;
    hatch_mut(doc, id)?.scale_pattern(1.0, angle - current)?;
    let wrapped = {
        let r = angle % 360.0;
        if r != 0.0 && r < 0.0 {
            r + 360.0
        } else {
            r
        }
    };
    set(doc, id, "pattern_angle", json!(wrapped))
}

/// `DXFPolygon.set_gradient`; `gradient.name` may be empty.
pub fn set_gradient(doc: &mut Drawing, id: Id, docless: bool, gradient: Gradient) -> Res<()> {
    if !docless && doc.version.as_str() < DXF2004 {
        return Err(PyErr::Named("DXFVersionError"));
    }
    if !gradient.name.is_empty() && !GRADIENT_TYPES.contains(&gradient.name.as_str()) {
        return Err(PyErr::DxfValueError);
    }
    let hatch = hatch_mut(doc, id)?;
    hatch.pattern = None;
    hatch.gradient = None;
    set(doc, id, "solid_fill", json!(1))?;
    set(doc, id, "pattern_name", json!(SOLID))?;
    set(doc, id, "pattern_type", json!(HATCH_TYPE_PREDEFINED))?;
    hatch_mut(doc, id)?.gradient = Some(gradient);
    Ok(())
}

/// `Hatch.set_solid_fill`.
pub fn set_solid_fill(doc: &mut Drawing, id: Id, color: i64, style: i64, rgb: Option<[i64; 3]>) -> Res<()> {
    let hatch = hatch_mut(doc, id)?;
    hatch.gradient = None;
    hatch.pattern = None;
    set(doc, id, "solid_fill", json!(1))?;
    set(doc, id, "color", json!(color))?;
    set(doc, id, "hatch_style", json!(style))?;
    set(doc, id, "pattern_name", json!(SOLID))?;
    set(doc, id, "pattern_type", json!(HATCH_TYPE_PREDEFINED))?;
    if let Some(rgb) = rgb {
        set(doc, id, "true_color", json!(rgb2int(rgb)))?;
    }
    Ok(())
}

/// `DXFPolygon.bgcolor` getter.
pub fn bgcolor(doc: &Drawing, id: Id) -> Res<Value> {
    let entity = &doc.tables.db.alive(id)?.entity;
    let tags = match entity.get_xdata(BGCOLOR_APPID) {
        Ok(tags) => tags,
        Err(e) if e == "DXFValueError" => return Ok(Value::Null),
        Err(e) => return Err(py_err(&e)),
    };
    let value = tags.iter().find(|t| t[1] == json!(BGCOLOR_CODE)).map_or(0, |t| t[2].as_i64().unwrap_or(0));
    Ok(json!(int2rgb(value)))
}

/// `DXFPolygon.bgcolor` setter.
pub fn set_bgcolor(doc: &mut Drawing, id: Id, rgb: [i64; 3]) -> Res<()> {
    let value = rgb2int(rgb) | BGCOLOR_MAGIC;
    let entity = &mut doc.tables.db.alive_mut(id)?.entity;
    entity.discard_xdata(BGCOLOR_APPID).map_err(|e| py_err(&e))?;
    entity.set_xdata(BGCOLOR_APPID, &json!([["tag", BGCOLOR_CODE, value]])).map_err(|e| py_err(&e))
}

/// `del DXFPolygon.bgcolor`.
pub fn del_bgcolor(doc: &mut Drawing, id: Id) -> Res<()> {
    doc.tables.db.alive_mut(id)?.entity.discard_xdata(BGCOLOR_APPID).map_err(|e| py_err(&e))
}

/// `Hatch.associate(path, entities)`; `is_virtual` tells entities without document.
pub fn associate(doc: &mut Drawing, hatch: Id, path: usize, entities: &[Id], is_virtual: &dyn Fn(Id) -> bool) -> Res<()> {
    let db = &mut doc.tables.db;
    if !db.records[hatch].entity.alive || is_virtual(hatch) {
        return Err(PyErr::DxfStructureError);
    }
    let owner = db.alive(hatch)?.entity.ns.attr("owner").map_err(ns_err)?;
    let handle = db.handle_of(hatch)?;
    let (true, Some(handle)) = (!owner.is_null(), handle) else {
        return Err(PyErr::DxfStructureError);
    };
    if path >= db.alive(hatch)?.extra.hatch.as_ref().ok_or(PyErr::Unsupported)?.paths.len() {
        return Err(PyErr::IndexError);
    }
    for &entity in entities {
        if !db.records[entity].entity.alive || is_virtual(entity) {
            return Err(PyErr::DxfStructureError);
        }
        if owner != db.alive(entity)?.entity.ns.attr("owner").map_err(ns_err)? {
            return Err(PyErr::DxfStructureError);
        }
        let entity_handle = db.handle_of(entity)?.ok_or(PyErr::DxfStructureError)?;
        source_mut(db.alive_mut(hatch)?.extra.hatch.as_mut().ok_or(PyErr::Unsupported)?, path)?.push(entity_handle);
        db.alive_mut(entity)?.entity.append_reactor(&handle).map_err(|e| py_err(&e))?;
    }
    let count = source_mut(db.alive_mut(hatch)?.extra.hatch.as_mut().ok_or(PyErr::Unsupported)?, path)?.len();
    db.set_ns(hatch, "associative", json!(i64::from(count > 0)))
}

fn source_mut(hatch: &mut Hatch, path: usize) -> Res<&mut Vec<String>> {
    match hatch.paths.get_mut(path).ok_or(PyErr::IndexError)? {
        Path::Polyline { source, .. } | Path::Edges { source, .. } => Ok(source),
    }
}

/// `Hatch.remove_association`.
pub fn remove_association(doc: &mut Drawing, id: Id) -> Res<()> {
    if ns_i64(doc, id, "associative")? == 0 {
        return Ok(());
    }
    set(doc, id, "associative", json!(0))?;
    for path in &mut hatch_mut(doc, id)?.paths {
        match path {
            Path::Polyline { source, .. } | Path::Edges { source, .. } => source.clear(),
        }
    }
    Ok(())
}

/// `entity.export_dxf(TagWriter(stream, dxfversion=version))`.
pub fn export_one(doc: &mut Drawing, id: Id, version: &str) -> Res<String> {
    let layer_handles = crate::blocks::layer_handles(&doc.tables);
    doc.tables.db.layer_handles = layer_handles;
    let mut out = String::new();
    entities::export_entity(&mut doc.tables.db, id, version, &mut out)?;
    Ok(out)
}

/// `path.edges[edge].export_dxf(TagWriter(stream, dxfversion=version))`.
pub fn export_edge(doc: &mut Drawing, id: Id, path: usize, edge: i64, version: &str) -> Res<String> {
    let mut out = String::new();
    hatch_mut(doc, id)?.export_edge(path, edge, version, &mut out)?;
    Ok(out)
}

/// `const.BoundaryPathState` (`None` flags: the default constructor).
pub fn boundary_state(flags: Option<i64>) -> Value {
    const EXTERNAL: i64 = 1;
    const DERIVED: i64 = 4;
    const TEXTBOX: i64 = 8;
    const OUTERMOST: i64 = 16;
    let f = flags.unwrap_or(0);
    let (external, derived, textbox, outermost) = (f & EXTERNAL != 0, f & DERIVED != 0, f & TEXTBOX != 0, f & OUTERMOST != 0);
    json!({
        "external": external, "derived": derived, "textbox": textbox, "outermost": outermost,
        "default": !(external || derived || outermost || textbox),
    })
}
