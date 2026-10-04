//! `dxfgfx.add_entity` / `replace_entity` and the `Circle.to_ellipse`,
//! `Circle.to_spline`, `Ellipse.to_spline` conversions.

use crate::entities::{bind, new_gfx};
use crate::entitydb::{ns_err, EntityDb, Extra, Id, Res, SplineData};
use crate::layout_core;
use crate::pyval::PyErr;
use dxf_math::bspline::rational_bspline_from_ellipse;
use dxf_math::constructions::GeoError;
use dxf_math::ellipse::EllipseGeom;
use dxf_math::vec3::Vec3;
use serde_json::{json, Value};

const GRAPHIC_PROPERTIES: [&str; 8] = ["layer", "linetype", "color", "lineweight", "ltscale", "true_color", "color_name", "transparency"];
const SPLINE_RATIONAL: i64 = 4;

pub(crate) fn geo_err(e: GeoError) -> PyErr {
    match e {
        GeoError::Value => PyErr::ValueError,
        GeoError::Type => PyErr::TypeError,
        GeoError::Assertion => PyErr::AssertionError,
        GeoError::DxfValue => PyErr::DxfValueError,
        other => PyErr::Named(other.name()),
    }
}

fn vec_of(value: &Value) -> Res<Vec3> {
    let items = value.as_array().ok_or(PyErr::TypeError)?;
    let coords: Option<Vec<f64>> = items.iter().map(Value::as_f64).collect();
    Vec3::from_seq(&coords.ok_or(PyErr::TypeError)?).map_err(|_| PyErr::TypeError)
}

fn vec_json(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn num(value: Option<&Value>, default: f64) -> Res<f64> {
    match value {
        None => Ok(default),
        Some(v) => v.as_f64().ok_or(PyErr::TypeError),
    }
}

/// `add_entity(entity, layout)`.
pub fn add_entity(db: &mut EntityDb, entity: Id, record: Id) -> Res<()> {
    if db.handle_of(entity)?.is_some() {
        return Err(PyErr::AssertionError);
    }
    bind(db, entity)?;
    layout_core::add_entity(db, record, entity)
}

/// `replace_entity(source, target, layout)`.
pub fn replace_entity(db: &mut EntityDb, source: Id, target: Id, record: Id) -> Res<()> {
    if db.handle_of(target)?.is_some() {
        return Err(PyErr::AssertionError);
    }
    let handle = db.handle_of(source)?;
    let owner = db.alive(source)?.entity.ns.attr("owner").map_err(ns_err)?;
    if let Some(handle) = &handle {
        db.set_ns(target, "handle", Value::String(handle.clone()))?;
    }
    let layout_key = db.alive(record)?.entity.ns.attr("handle").map_err(ns_err)?;
    if owner == layout_key {
        layout_core::delete_entity(db, record, source)?;
        bind(db, target)?;
        return layout_core::add_entity(db, record, target);
    }
    db.destroy_tree(source);
    Ok(())
}

struct ArcData {
    center: Vec3,
    radius: f64,
    extrusion: Vec3,
    start: f64,
    end: f64,
}

fn arc_data(db: &EntityDb, id: Id, abs_radius: bool) -> Res<ArcData> {
    let map = db.alive(id)?.entity.ns.values_clone();
    let center = map.get("center").map(vec_of).transpose()?.unwrap_or_else(Vec3::new);
    let extrusion = map.get("extrusion").map(vec_of).transpose()?.unwrap_or(Vec3::from_xyz(0.0, 0.0, 1.0));
    let radius = num(map.get("radius"), 1.0)?;
    Ok(ArcData {
        center,
        radius: if abs_radius { radius.abs() } else { radius },
        extrusion,
        start: num(map.get("start_angle"), 0.0)?,
        end: num(map.get("end_angle"), 360.0)?,
    })
}

fn ellipse_from_arc(db: &mut EntityDb, id: Id) -> Res<Id> {
    let record = db.alive(id)?;
    let dxftype = record.entity.dxftype.clone();
    let mut map = record.entity.ns.values_clone();
    for key in ["owner", "handle", "thickness", "radius", "start_angle", "end_angle"] {
        map.remove(key);
    }
    let arc = arc_data(db, id, false)?;
    let (start, end) = if dxftype == "ARC" { (arc.start, arc.end) } else { (0.0, 360.0) };
    let e = EllipseGeom::from_arc(arc.center, arc.radius, arc.extrusion, start, end, true).map_err(geo_err)?;
    let e = e.dxfattribs().map_err(geo_err)?;
    let mut attribs: Vec<(String, Value)> = map.into_iter().collect();
    attribs.retain(|(k, _)| !["center", "major_axis", "extrusion", "ratio", "start_param", "end_param"].contains(&k.as_str()));
    attribs.push(("center".into(), vec_json(e.center)));
    attribs.push(("major_axis".into(), vec_json(e.major_axis)));
    attribs.push(("extrusion".into(), vec_json(e.extrusion)));
    attribs.push(("ratio".into(), json!(e.ratio)));
    attribs.push(("start_param".into(), json!(e.start_param)));
    attribs.push(("end_param".into(), json!(e.end_param)));
    Ok(db.push(new_gfx("ELLIPSE", attribs)?))
}

fn spline_from_arc(db: &mut EntityDb, id: Id) -> Res<Id> {
    let dxftype = db.alive(id)?.entity.dxftype.clone();
    let ellipse = match dxftype.as_str() {
        "ELLIPSE" => {
            let ns = &db.alive(id)?.entity.ns;
            let get = |key: &str| ns.attr(key).map_err(ns_err);
            let ratio = get("ratio")?.as_f64().ok_or(PyErr::TypeError)?;
            EllipseGeom::new(
                vec_of(&get("center")?)?,
                vec_of(&get("major_axis")?)?,
                vec_of(&get("extrusion")?)?,
                ratio,
                get("start_param")?.as_f64().ok_or(PyErr::TypeError)?,
                get("end_param")?.as_f64().ok_or(PyErr::TypeError)?,
                true,
            )
            .map_err(geo_err)?
        }
        "CIRCLE" | "ARC" => {
            let arc = arc_data(db, id, true)?;
            let (start, end) = if dxftype == "ARC" { (arc.start, arc.end) } else { (0.0, 360.0) };
            EllipseGeom::from_arc(arc.center, arc.radius, arc.extrusion, start, end, true).map_err(geo_err)?
        }
        _ => return Err(PyErr::TypeError),
    };
    let ns = &db.alive(id)?.entity.ns;
    let mut attribs = Vec::new();
    for key in GRAPHIC_PROPERTIES {
        if ns.hasattr(key) {
            attribs.push((key.to_string(), ns.attr(key).map_err(ns_err)?));
        }
    }
    let spline = rational_bspline_from_ellipse(ellipse.center, ellipse.major_axis, ellipse.minor_axis, ellipse.start_param, ellipse.end_param, 1).map_err(geo_err)?;
    let mut record = new_gfx("SPLINE", attribs)?;
    record.entity.ns.set("degree", json!(spline.degree())).map_err(ns_err)?;
    record.entity.ns.set("flags", json!(SPLINE_RATIONAL)).map_err(ns_err)?;
    record.extra = Extra {
        spline: Some(SplineData {
            fit_points: Vec::new(),
            control_points: spline.control_points().iter().map(|p| [p.x, p.y, p.z]).collect(),
            knots: spline.knot_list(),
            weights: spline.weight_list(),
        }),
        ..Extra::default()
    }
    .into();
    Ok(db.push(record))
}

fn layout_of(db: &EntityDb, id: Id) -> Res<Option<Id>> {
    layout_core::get_layout(db, id)
}

fn finish(db: &mut EntityDb, source: Id, new: Id, record: Id, replace: bool) -> Res<Id> {
    if replace {
        replace_entity(db, source, new, record)?;
    } else {
        add_entity(db, new, record)?;
    }
    Ok(new)
}

/// `Circle.to_ellipse` (CIRCLE and ARC only).
pub fn to_ellipse(db: &mut EntityDb, source: Id, replace: bool) -> Res<Id> {
    if !matches!(db.records[source].entity.dxftype.as_str(), "CIRCLE" | "ARC") {
        return Err(PyErr::AttributeError);
    }
    let record = layout_of(db, source)?.ok_or(PyErr::DxfValueError)?;
    let new = ellipse_from_arc(db, source)?;
    finish(db, source, new, record, replace)
}

/// `Circle.to_spline` and `Ellipse.to_spline`.
pub fn to_spline(db: &mut EntityDb, source: Id, replace: bool) -> Res<Id> {
    let is_ellipse = match db.records[source].entity.dxftype.as_str() {
        "CIRCLE" | "ARC" => false,
        "ELLIPSE" => true,
        _ => return Err(PyErr::AttributeError),
    };
    if is_ellipse {
        let new = spline_from_arc(db, source)?;
        let record = layout_of(db, source)?.ok_or(PyErr::AssertionError)?;
        return finish(db, source, new, record, replace);
    }
    let record = layout_of(db, source)?.ok_or(PyErr::DxfValueError)?;
    let new = spline_from_arc(db, source)?;
    finish(db, source, new, record, replace)
}
