//! Entity-level `transform(m)` (DXFGraphic.transform overrides) and INSERT
//! explode (`ezdxf.explode.virtual_block_reference_entities`) on canonical
//! entity dumps `{"type", "attribs", ...}` with vectors as `[x, y, z]`.
//! Errors are Python exception names.

use crate::graphic;
use crate::graphic::transform_thickness_and_extrusion;
use crate::xdata_api;
use dxf_codec::tag::{cast_tag_value, is_binary_data, is_point_code, DxfBinaryTag, DxfTag, DxfVertex, TagValue};
use dxf_codec::text::CompiledItem;
use dxf_math::ellipse::{self, EllipseGeom};
use dxf_math::ocs::{arc_angle_span_deg, transform_extrusion, InsertSystem, OcsTransform};
use dxf_math::{Matrix44, Ocs, Vec3};
use serde_json::{json, Map, Value};

pub type Res = Result<Value, String>;
type Attribs = Map<String, Value>;

const Z_AXIS: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
const X_AXIS: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
const DEG2RAD: f64 = std::f64::consts::PI / 180.0;
const TAU: f64 = std::f64::consts::TAU;
const NON_UNIFORM: &str = "NonUniformScalingError";
const ZERO_DIV: &str = "ZeroDivisionError";

fn ge(e: dxf_math::constructions::GeoError) -> String {
    e.name().to_string()
}

fn num(v: &Value) -> Result<f64, String> {
    if let Some(n) = v.as_f64() {
        return Ok(n);
    }
    if let Some(s) = v.as_str() {
        match s {
            "inf" => return Ok(f64::INFINITY),
            "-inf" => return Ok(f64::NEG_INFINITY),
            "nan" => return Ok(f64::NAN),
            _ => return Err("TypeError".to_string()),
        }
    }
    Err("TypeError".to_string())
}

fn vec3(v: &Value) -> Result<Vec3, String> {
    let a = v.as_array().ok_or("TypeError")?;
    let n: Vec<f64> = a.iter().map(num).collect::<Result<_, _>>()?;
    match n.len() {
        2 => Ok(Vec3::from_xyz(n[0], n[1], 0.0)),
        3 => Ok(Vec3::from_xyz(n[0], n[1], n[2])),
        _ => Err("ValueError".into()),
    }
}

fn vj(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}


fn gv(a: &Attribs, k: &str) -> Result<Option<Vec3>, String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => vec3(v).map(Some),
    }
}

fn gvd(a: &Attribs, k: &str, d: Vec3) -> Result<Vec3, String> {
    Ok(gv(a, k)?.unwrap_or(d))
}

fn gf(a: &Attribs, k: &str) -> Result<Option<f64>, String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => num(v).map(Some),
    }
}

fn gfd(a: &Attribs, k: &str, d: f64) -> Result<f64, String> {
    Ok(gf(a, k)?.unwrap_or(d))
}

fn sv(a: &mut Attribs, k: &str, v: Vec3) {
    a.insert(k.into(), vj(v));
}

fn sf(a: &mut Attribs, k: &str, v: f64) {
    // Canonical string encoding for nonfinite f64 (wire convention): serde_json
    // serializes nonfinite f64 as null, so encode them as strings instead.
    let val = if v.is_infinite() {
        if v.is_sign_positive() {
            Value::String("inf".into())
        } else {
            Value::String("-inf".into())
        }
    } else if v.is_nan() {
        Value::String("nan".into())
    } else {
        json!(v)
    };
    a.insert(k.into(), val);
}

fn has(a: &Attribs, k: &str) -> bool {
    matches!(a.get(k), Some(v) if !v.is_null())
}

fn mt(m: &Matrix44, v: Vec3) -> Vec3 {
    let r = m.transform(v.x, v.y, v.z);
    Vec3::from_xyz(r[0], r[1], r[2])
}

fn md(m: &Matrix44, v: Vec3) -> Vec3 {
    let r = m.transform_direction(v.x, v.y, v.z);
    Vec3::from_xyz(r[0], r[1], r[2])
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// `Vec3.normalize(length)`: ZeroDivisionError on a null vector.
fn normalize(v: Vec3, length: f64) -> Result<Vec3, String> {
    if v.magnitude() == 0.0 {
        return Err(ZERO_DIV.into());
    }
    Ok(v.normalize(length))
}

fn angle_between(a: Vec3, b: Vec3) -> Result<f64, String> {
    let c = normalize(a, 1.0)?.dot(normalize(b, 1.0)?).clamp(-1.0, 1.0);
    Ok(c.acos())
}

fn from_deg(angle: f64) -> Vec3 {
    Vec3::from_angle(angle * DEG2RAD, 1.0)
}

fn py_isclose(a: f64, b: f64, rel: f64, abs: f64) -> bool {
    (a - b).abs() <= (rel * a.abs().max(b.abs())).max(abs)
}

fn isclose(a: f64, b: f64) -> bool {
    py_isclose(a, b, 1e-9, 0.0)
}

pub(crate) fn py_mod(a: f64, b: f64) -> f64 {
    let mut r = a % b;
    if r != 0.0 {
        if (b < 0.0) != (r < 0.0) {
            r += b;
        }
    } else {
        r = 0.0f64.copysign(b);
    }
    r
}

fn ocs_of(extrusion: Vec3, m: &Matrix44) -> Result<OcsTransform, String> {
    OcsTransform::from_extrusion(extrusion, m).map_err(|e| e.name().to_string())
}

fn new_extrusion_of(extrusion: Vec3, m: &Matrix44) -> Result<Vec3, String> {
    // Not `OcsTransform::new_extrusion`: that is the z-axis of the new OCS,
    // which normalizes the vector a second time.
    let (new_extrusion, _) = transform_extrusion(extrusion, m).map_err(|e| e.name().to_string())?;
    Ok(new_extrusion)
}

// ---------------------------------------------------------------------
// number formatting helpers
// ---------------------------------------------------------------------

/// Python `round(x, 10)`.
fn round10(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{:.10}", x).parse().unwrap_or(x)
}

// ---------------------------------------------------------------------
// per type transforms
// ---------------------------------------------------------------------

fn tx_line_point(a: &mut Attribs, m: &Matrix44, keys: &[&str]) -> Result<(), String> {
    for k in keys {
        let v = gvd(a, k, Vec3::new())?;
        sv(a, k, mt(m, v));
    }
    let thickness = gf(a, "thickness")?;
    let ext = gv(a, "extrusion")?;
    let (t, e) = transform_thickness_and_extrusion(thickness, ext, m);
    if let Some(t) = t {
        sf(a, "thickness", t);
    }
    sv(a, "extrusion", e);
    Ok(())
}

fn tx_circle(a: &mut Attribs, m: &Matrix44) -> Result<OcsTransform, String> {
    let ocs = ocs_of(gvd(a, "extrusion", Z_AXIS)?, m)?;
    if !ocs.scale_uniform {
        return Err(NON_UNIFORM.into());
    }
    sv(a, "extrusion", ocs.new_extrusion());
    let c = gvd(a, "center", Vec3::new())?;
    sv(a, "center", ocs.transform_vertex(c));
    let r = gfd(a, "radius", 1.0)?;
    sf(a, "radius", ocs.transform_length(Vec3::from_xyz(r, 0.0, 0.0), 1.0));
    if let Some(t) = gf(a, "thickness")? {
        sf(a, "thickness", ocs.transform_thickness(t));
    }
    Ok(ocs)
}

fn tx_arc(a: &mut Attribs, m: &Matrix44) -> Result<(), String> {
    let ocs = tx_circle(a, m)?;
    let s = gfd(a, "start_angle", 0.0)?;
    let e = gfd(a, "end_angle", 360.0)?;
    if !isclose(arc_angle_span_deg(s, e), 360.0) {
        let (ns, ne) = ocs.transform_ccw_arc_angles_deg(s, e);
        sf(a, "start_angle", ns);
        sf(a, "end_angle", ne);
    }
    Ok(())
}

fn ell_vertex(p: f64, major: Vec3, minor: Vec3, center: Vec3, ratio: f64) -> Result<Vec3, String> {
    let x = normalize(major, 1.0)?;
    let y = normalize(minor, 1.0)?;
    let rx = major.magnitude();
    let ry = rx * ratio;
    Ok(center.add(x.mul(p.cos() * rx)).add(y.mul(p.sin() * ry)))
}

fn ell_minor(major: Vec3, ext: Vec3, ratio: f64) -> Result<Vec3, String> {
    ellipse::ellipse_minor_axis(major, ext, ratio).map_err(ge)
}

/// Port of `ConstructionEllipse.transform`. dxf-math's version maps the old
/// start/end vertices as directions (no translation), which diverges from
/// the oracle for matrices with a translation.

fn tx_ellipse(a: &mut Attribs, m: &Matrix44) -> Result<(), String> {
    let mut e = EllipseGeom::new(
        gvd(a, "center", Vec3::new())?,
        gvd(a, "major_axis", X_AXIS)?,
        gvd(a, "extrusion", Z_AXIS)?,
        gfd(a, "ratio", 1.0)?,
        gfd(a, "start_param", 0.0)?,
        gfd(a, "end_param", TAU)?,
        true,
    )
    .map_err(ge)?;
    e.transform(m).map_err(|e| e.name().to_string())?;
    let e = e.dxfattribs().map_err(ge)?;
    write_ellipse(a, &e);
    Ok(())
}

fn write_ellipse(a: &mut Attribs, e: &EllipseGeom) {
    sv(a, "center", e.center);
    sv(a, "major_axis", e.major_axis);
    sv(a, "extrusion", e.extrusion);
    sf(a, "ratio", e.ratio);
    sf(a, "start_param", e.start_param);
    sf(a, "end_param", e.end_param);
}

fn tx_text(a: &mut Attribs, m: &Matrix44) -> Result<(), String> {
    // Canonical TEXT transform lives in graphic::transform_text (mirrors
    // upstream Text.transform line by line). This runner only translates
    // between the JSON attribute map and TextState.
    let insert = gvd(a, "insert", Vec3::new())?;
    let align_point = gv(a, "align_point")?;
    let rotation = gfd(a, "rotation", 0.0)?;
    let had_oblique = a.contains_key("oblique");
    let extrusion = gvd(a, "extrusion", Z_AXIS)?;
    let ocs = ocs_of(extrusion, m)?;
    let non_uniform = !ocs.scale_uniform;
    let oblique = gfd(a, "oblique", 0.0)?;
    let width = gfd(a, "width", 1.0)?;
    let height = gfd(a, "height", 2.5)?;
    let thickness = gf(a, "thickness")?;
    let state = graphic::TextState {
        insert,
        align_point,
        rotation,
        oblique,
        width,
        height,
        extrusion,
        thickness,
    };
    let out = graphic::transform_text(state, m).map_err(|e| e.name().to_string())?;
    sv(a, "insert", out.insert);
    if let Some(p) = out.align_point {
        sv(a, "align_point", p);
    }
    sf(a, "rotation", out.rotation);
    if had_oblique || non_uniform {
        sf(a, "oblique", out.oblique);
    }
    sf(a, "width", out.width);
    sf(a, "height", out.height);
    if let Some(t) = out.thickness {
        sf(a, "thickness", t);
    }
    sv(a, "extrusion", out.extrusion);
    Ok(())
}

fn tx_solid(a: &mut Attribs, m: &Matrix44) -> Result<(), String> {
    let ocs = ocs_of(gvd(a, "extrusion", Z_AXIS)?, m)?;
    for k in ["vtx0", "vtx1", "vtx2", "vtx3"] {
        if let Some(v) = gv(a, k)? {
            sv(a, k, ocs.transform_vertex(v));
        }
    }
    if let Some(t) = gf(a, "thickness")? {
        sf(a, "thickness", ocs.transform_thickness(t));
    }
    sv(a, "extrusion", ocs.new_extrusion());
    Ok(())
}

fn tx_insert(e: &mut Value, m: &Matrix44) -> Result<(), String> {
    let mut a = e["attribs"].as_object().cloned().unwrap_or_default();
    let insert = gv(&a, "insert")?.ok_or("TypeError")?;
    let sys = InsertSystem {
        insert,
        scale: [gfd(&a, "xscale", 1.0)?, gfd(&a, "yscale", 1.0)?, gfd(&a, "zscale", 1.0)?],
        rotation: gfd(&a, "rotation", 0.0)?,
        extrusion: gvd(&a, "extrusion", Z_AXIS)?,
    };
    let n = sys.transform(m, 1e-9).map_err(|x| x.name().to_string())?;

    // _transformed_grid_spacing
    let row_spacing = gfd(&a, "row_spacing", 0.0)?;
    let col_spacing = gfd(&a, "column_spacing", 0.0)?;
    let has_row = row_spacing.abs() > 1e-9;
    let has_col = col_spacing.abs() > 1e-9;
    let row_count = gfd(&a, "row_count", 1.0)? as i64;
    let col_count = gfd(&a, "column_count", 1.0)? as i64;
    let use_rows = row_count > 1 && has_row;
    let use_cols = col_count > 1 && has_col;

    let ocs = Ocs::new(gvd(&a, "extrusion", Z_AXIS)?);
    let rotation = gfd(&a, "rotation", 0.0)?;
    // spacing step helper
    let spacing_step = |along_x: f64, along_y: f64| -> Vec3 {
        let mut offset = Vec3::from_xyz(along_x, along_y, 0.0);
        if rotation != 0.0 {
            let r = rotation.to_radians();
            let mag = Vec3::from_xyz(offset.x, offset.y, 0.0).magnitude();
            let a = offset.y.atan2(offset.x) + r;
            offset = Vec3::from_xyz(a.cos() * mag, a.sin() * mag, offset.z);
        }
        let w = ocs.to_wcs(offset);
        let t = m.transform_direction(w.x, w.y, w.z);
        Vec3::from_xyz(t[0], t[1], t[2])
    };
    // We'll compute new spacings
    let mut new_row: Option<f64> = None;
    let mut new_col: Option<f64> = None;
    if has_row || has_col {
        let new_ocs = Ocs::new(n.extrusion);
        let new_rotation = n.rotation;
        let axis_spacing = |step: Vec3, axis: i32, used: bool| -> Result<Option<f64>, String> {
            let mut local = new_ocs.from_wcs(step);
            if new_rotation != 0.0 {
                let r = (-new_rotation).to_radians();
                let mag = Vec3::from_xyz(local.x, local.y, 0.0).magnitude();
                let a = local.y.atan2(local.x) + r;
                local = Vec3::from_xyz(a.cos() * mag, a.sin() * mag, local.z);
            }
            let (value, projected) = if axis == 0 {
                (local.x, Vec3::from_xyz(local.x, 0.0, 0.0))
            } else {
                (local.y, Vec3::from_xyz(0.0, local.y, 0.0))
            };
            let tol = 1e-9 * step.magnitude().max(1.0);
            if !local.isclose(projected, 1e-9, tol) {
                if used {
                    return Err("InsertTransformationError".into());
                }
                return Ok(None);
            }
            Ok(Some(value))
        };
        if has_row {
            let step = spacing_step(0.0, row_spacing);
            new_row = axis_spacing(step, 1, use_rows)?;
        }
        if has_col {
            let step = spacing_step(col_spacing, 0.0);
            new_col = axis_spacing(step, 0, use_cols)?;
        }
    }

    sv(&mut a, "insert", n.insert);
    sf(&mut a, "rotation", n.rotation);
    sv(&mut a, "extrusion", n.extrusion);
    sf(&mut a, "xscale", n.scale[0]);
    sf(&mut a, "yscale", n.scale[1]);
    sf(&mut a, "zscale", n.scale[2]);
    if let Some(v) = new_row {
        sf(&mut a, "row_spacing", v);
    }
    if let Some(v) = new_col {
        sf(&mut a, "column_spacing", v);
    }
    e["attribs"] = Value::Object(a);
    if let Some(list) = e.get_mut("attrib_entities").and_then(|v| v.as_array_mut()) {
        for at in list.iter_mut() {
            let nested = at.get("attribs").and_then(|v| v.as_object()).is_some();
            let mut aa = if nested {
                at.get("attribs").and_then(|v| v.as_object()).cloned().ok_or("TypeError")?
            } else {
                at.as_object().cloned().ok_or("TypeError")?
            };
            tx_text(&mut aa, m)?;
            if nested {
                if let Some(obj) = at.as_object_mut() {
                    obj.insert("attribs".into(), Value::Object(aa));
                }
            } else {
                *at = Value::Object(aa);
            }
        }
    }
    Ok(())
}

fn tx_lwpolyline(e: &mut Value, a: &mut Attribs, m: &Matrix44) -> Result<(), String> {
    let ocs = ocs_of(gvd(a, "extrusion", Z_AXIS)?, m)?;
    let mut pts: Vec<[f64; 5]> = Vec::new();
    for p in e["points"].as_array().ok_or("TypeError")? {
        let v = p.as_array().ok_or("TypeError")?;
        let n: Vec<f64> = v.iter().map(num).collect::<Result<_, _>>()?;
        if n.len() != 5 {
            return Err("ValueError".into());
        }
        pts.push([n[0], n[1], n[2], n[3], n[4]]);
    }
    if !ocs.scale_uniform && pts.iter().any(|p| p[4] != 0.0) {
        return Err(NON_UNIFORM.into());
    }
    let elevation = gfd(a, "elevation", 0.0)?;
    let mut out = Vec::new();
    let mut first_z = None;
    for p in &pts {
        let v = ocs.transform_vertex(Vec3::from_xyz(p[0], p[1], elevation));
        first_z.get_or_insert(v.z);
        out.push(json!([v.x, v.y, ocs.transform_width(p[2]), ocs.transform_width(p[3]), p[4]]));
    }
    e["points"] = Value::Array(out);
    if let Some(z) = first_z {
        sf(a, "elevation", z);
    }
    if let Some(w) = gf(a, "const_width")? {
        sf(a, "const_width", ocs.transform_width(w));
    }
    if let Some(t) = gf(a, "thickness")? {
        sf(a, "thickness", ocs.transform_thickness(t));
    }
    sv(a, "extrusion", ocs.new_extrusion());
    Ok(())
}

fn tx_polyline(e: &mut Value, a: &mut Attribs, m: &Matrix44) -> Result<(), String> {
    let flags = gfd(a, "flags", 0.0)? as i64;
    let verts = e["vertices"].as_array().cloned().unwrap_or_default();
    let mut vattrs: Vec<Attribs> = verts
        .iter()
        .map(|v| v.get("attribs").and_then(|x| x.as_object()).cloned().unwrap_or_default())
        .collect();
    if flags & (8 | 16 | 64) == 0 {
        let ocs = ocs_of(gvd(a, "extrusion", Z_AXIS)?, m)?;
        let mut has_arc = false;
        for va in &vattrs {
            if gfd(va, "bulge", 0.0)? != 0.0 {
                has_arc = true;
            }
        }
        if !ocs.scale_uniform && has_arc {
            return Err(NON_UNIFORM.into());
        }
        let z = gv(a, "elevation")?.map(|v| v.z);
        let mut locs = Vec::new();
        for va in &vattrs {
            let mut l = gvd(va, "location", Vec3::new())?;
            if let Some(z) = z {
                l.z = z;
            }
            locs.push(ocs.transform_vertex(l));
        }
        if let Some(l0) = locs.first() {
            sv(a, "elevation", Vec3::from_xyz(0.0, 0.0, l0.z));
        }
        for (va, l) in vattrs.iter_mut().zip(&locs) {
            sv(va, "location", *l);
            for k in ["start_width", "end_width"] {
                if let Some(w) = gf(va, k)? {
                    sf(va, k, ocs.transform_width(w));
                }
            }
        }
        for k in ["default_start_width", "default_end_width"] {
            if let Some(w) = gf(a, k)? {
                sf(a, k, ocs.transform_width(w));
            }
        }
        if let Some(t) = gf(a, "thickness")? {
            sf(a, "thickness", ocs.transform_thickness(t));
        }
        sv(a, "extrusion", ocs.new_extrusion());
    } else {
        for va in vattrs.iter_mut() {
            if gfd(va, "flags", 0.0)? as i64 & 192 == 128 {
                continue;
            }
            let l = gvd(va, "location", Vec3::new())?;
            sv(va, "location", mt(m, l));
        }
    }
    e["vertices"] = Value::Array(vattrs.into_iter().map(|v| json!({"attribs": v})).collect());
    Ok(())
}

fn tx_point_list(e: &mut Value, key: &str, m: &Matrix44) -> Result<(), String> {
    let list = e[key].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for p in &list {
        out.push(vj(mt(m, vec3(p)?)));
    }
    e[key] = Value::Array(out);
    Ok(())
}

fn tx_mtext(a: &mut Attribs, text: &mut String, m: &Matrix44) -> Result<(), String> {
    let old_ext = gvd(a, "extrusion", Z_AXIS)?;
    let new_ext = new_extrusion_of(old_ext, m)?;
    if has(a, "rotation") {
        if !has(a, "text_direction") {
            let rot = gfd(a, "rotation", 0.0)?;
            if old_ext.magnitude() == 0.0 {
                return Err(ZERO_DIV.into());
            }
            sv(a, "text_direction", Ocs::new(old_ext).to_wcs(from_deg(rot)));
        }
        a.remove("rotation");
    }
    let old_td = gvd(a, "text_direction", X_AXIS)?;
    let new_td = md(m, old_td);
    let old_vert = old_ext.cross(old_td);
    let old_ch = gfd(a, "char_height", 2.5)?;
    let new_vec = md(m, normalize(old_vert, old_ch)?);
    let oblique = angle_between(new_td, new_vec)?;
    let new_ch = new_vec.magnitude() * oblique.sin();
    sf(a, "char_height", new_ch);
    if !isclose(old_ch, new_ch) && old_ch.abs() > 1e-12 {
        *text = dxf_tools::texthelp::scale_mtext_inline_commands(text, new_ch / old_ch);
    }
    if let Some(w) = gf(a, "width")? {
        sf(a, "width", md(m, normalize(old_td, w)?).magnitude());
    }
    let insert = gvd(a, "insert", Vec3::new())?;
    sv(a, "insert", mt(m, insert));
    sv(a, "text_direction", new_td);
    sv(a, "extrusion", new_ext);
    Ok(())
}

fn tx_dimension(a: &mut Attribs, m: &Matrix44, arc: bool) -> Result<(), String> {
    let extrusion = gvd(a, "extrusion", Z_AXIS)?;
    let ocs = ocs_of(extrusion, m)?;
    if !ocs.scale_uniform {
        return Err("NonUniformScalingError".into());
    }
    if !has(a, "insert") && !has(a, "text_midpoint") {
        return Err("DXFStructureError".into());
    }
    // Common base DIMENSION transform shared with graphic::transform_dimension.
    let state = graphic::DimensionState {
        text_midpoint: gv(a, "text_midpoint")?,
        defpoint5: gv(a, "defpoint5")?,
        insert: gv(a, "insert")?,
        text_rotation: gf(a, "text_rotation")?,
        horizontal_direction: gf(a, "horizontal_direction")?,
        angle: gf(a, "angle")?,
        defpoint: gv(a, "defpoint")?,
        defpoint2: gv(a, "defpoint2")?,
        defpoint3: gv(a, "defpoint3")?,
        defpoint4: gv(a, "defpoint4")?,
        extrusion,
    };
    let out = graphic::transform_dimension(state, m)?;
    if let Some(v) = out.text_midpoint {
        sv(a, "text_midpoint", v);
    }
    if let Some(v) = out.defpoint5 {
        sv(a, "defpoint5", v);
    }
    if let Some(v) = out.insert {
        sv(a, "insert", v);
    }
    if let Some(v) = out.text_rotation {
        sf(a, "text_rotation", v);
    }
    if let Some(v) = out.horizontal_direction {
        sf(a, "horizontal_direction", v);
    }
    if let Some(v) = out.angle {
        sf(a, "angle", v);
    }
    if let Some(v) = out.defpoint {
        sv(a, "defpoint", v);
    }
    if let Some(v) = out.defpoint2 {
        sv(a, "defpoint2", v);
    }
    if let Some(v) = out.defpoint3 {
        sv(a, "defpoint3", v);
    }
    if let Some(v) = out.defpoint4 {
        sv(a, "defpoint4", v);
    }
    sv(a, "extrusion", out.extrusion);
    if arc {
        for k in ["leader_point1", "leader_point2"] {
            if let Some(v) = gv(a, k)? {
                sv(a, k, mt(m, v));
            }
        }
    }
    Ok(())
}

pub fn tx_shape(a: &mut Attribs, m: &Matrix44) -> Result<(), String> {
    // Canonical SHAPE transform lives in graphic::transform_shape (mirrors
    // upstream Shape.transform line by line). This runner only translates
    // between the JSON attribute map and ShapeState.
    let insert = gvd(a, "insert", Vec3::new())?;
    let rotation = gfd(a, "rotation", 0.0)?;
    let had_oblique = a.contains_key("oblique");
    let extrusion_for_ocs = gvd(a, "extrusion", Z_AXIS)?;
    let ocs = ocs_of(extrusion_for_ocs, m)?;
    let non_uniform = !ocs.scale_uniform;
    let oblique = gfd(a, "oblique", 0.0)?;
    let size = gfd(a, "size", 1.0)?;
    let xscale = match a.get("xscale") {
        // Missing attribute: Python uses the default 1.0.
        None => 1.0,
        // Explicit null: Python raises TypeError (must be real number).
        Some(Value::Null) => return Err("TypeError".to_string()),
        Some(v) => {
            if let Some(n) = v.as_f64() {
                n
            } else if let Some(s) = v.as_str() {
                dxf_codec::pynum::py_float_parse(s).ok_or_else(|| "ValueError".to_string())?
            } else {
                return Err("TypeError".to_string());
            }
        }
    };
    let extrusion = gvd(a, "extrusion", Z_AXIS)?;
    let thickness = gf(a, "thickness")?;
    let state = graphic::ShapeState {
        insert,
        rotation,
        oblique,
        size,
        xscale,
        extrusion,
        thickness,
    };
    let out = graphic::transform_shape(state, m).map_err(|e| e.name().to_string())?;
    sv(a, "insert", out.insert);
    sf(a, "rotation", out.rotation);
    if had_oblique || non_uniform {
        sf(a, "oblique", out.oblique);
    }
    sf(a, "size", out.size);
    sf(a, "xscale", out.xscale);
    if let Some(t) = out.thickness {
        sf(a, "thickness", t);
    }
    sv(a, "extrusion", out.extrusion);
    Ok(())
}

// ---------------------------------------------------------------------
// HATCH
// ---------------------------------------------------------------------

fn v2(v: &Value) -> Result<(f64, f64), String> {
    let a = v.as_array().ok_or("TypeError")?;
    if a.len() < 2 {
        return Err("ValueError".into());
    }
    Ok((num(&a[0])?, num(&a[1])?))
}

fn tx_edge(edge: &mut Value, ocs: &OcsTransform, elevation: f64) -> Result<(), String> {
    let ty = edge["type"].as_str().unwrap_or("").to_string();
    match ty.as_str() {
        "line" => {
            for k in ["start", "end"] {
                let (x, y) = v2(&edge[k])?;
                let v = ocs.transform_2d_vertex(Vec3::from_xyz(x, y, 0.0), elevation);
                edge[k] = json!([v.x, v.y]);
            }
        }
        "arc" => {
            let (x, y) = v2(&edge["center"])?;
            let c = ocs.transform_2d_vertex(Vec3::from_xyz(x, y, 0.0), elevation);
            edge["center"] = json!([c.x, c.y]);
            let r = num(&edge["radius"])?;
            edge["radius"] = json!(ocs.transform_length(Vec3::from_xyz(r, 0.0, 0.0), 1.0));
            let s = num(&edge["start_angle"])?;
            let e = num(&edge["end_angle"])?;
            if !isclose(arc_angle_span_deg(s, e), 360.0) {
                edge["start_angle"] = json!(ocs.transform_deg_angle(s));
                edge["end_angle"] = json!(ocs.transform_deg_angle(e));
            } else {
                let ns = ocs.transform_deg_angle(s);
                edge["start_angle"] = json!(ns);
                edge["end_angle"] = json!(ns + 360.0);
            }
        }
        "ellipse" => {
            let (cx, cy) = v2(&edge["center"])?;
            let (mx, my) = v2(&edge["major_axis"])?;
            let ratio = num(&edge["ratio"])?;
            let sa = num(&edge["start_angle"])?;
            let ea = num(&edge["end_angle"])?;
            let sp = ellipse::angle_to_param(ratio, sa.to_radians()).map_err(ge)?;
            let ep = ellipse::angle_to_param(ratio, ea.to_radians()).map_err(ge)?;
            let c = ocs.old_ocs.to_wcs(Vec3::from_xyz(cx, cy, elevation));
            let major = ocs.old_ocs.to_wcs(Vec3::from_xyz(mx, my, 0.0));
            let mut e =
                EllipseGeom::new(c, major, ocs.old_ocs.uz(), ratio, sp, ep, true).map_err(ge)?;
            e.transform(&ocs.m).map_err(|e| e.name().to_string())?;
            let nc = ocs.new_ocs.from_wcs(e.center);
            let nm = ocs.new_ocs.from_wcs(e.major_axis);
            edge["center"] = json!([nc.x, nc.y]);
            edge["major_axis"] = json!([nm.x, nm.y]);
            edge["ratio"] = json!(e.ratio);
            let deg = |p: f64| py_mod(ellipse::param_to_angle(e.ratio, p).to_degrees(), 360.0);
            let ns = deg(e.start_param);
            let mut ne = deg(e.end_param);
            if isclose(ne, 0.0) {
                ne = 360.0;
            }
            edge["start_angle"] = json!(ns);
            edge["end_angle"] = json!(ne);
        }
        "spline" => {
            for k in ["control_points", "fit_points"] {
                let list = edge[k].as_array().cloned().unwrap_or_default();
                let mut out = Vec::new();
                for p in &list {
                    let (x, y) = v2(p)?;
                    let v = ocs.transform_2d_vertex(Vec3::from_xyz(x, y, 0.0), elevation);
                    out.push(json!([v.x, v.y]));
                }
                edge[k] = Value::Array(out);
            }
            for k in ["start_tangent", "end_tangent"] {
                if edge[k].is_null() {
                    continue;
                }
                let (x, y) = v2(&edge[k])?;
                let v = ocs.transform_direction(Vec3::from_xyz(x, y, elevation));
                edge[k] = json!([v.x, v.y]);
            }
        }
        _ => return Err("AttributeError".into()),
    }
    Ok(())
}

fn arc_to_ellipse(e: &mut Value) -> Result<(), String> {
    let r = num(&e["radius"])?;
    *e = json!({
        "type": "ellipse", "center": e["center"], "ratio": 1.0,
        "major_axis": [r, 0.0],
        "start_angle": e["start_angle"], "end_angle": e["end_angle"],
        "ccw": e["ccw"],
    });
    Ok(())
}

fn tx_hatch(e: &mut Value, a: &mut Attribs, m: &Matrix44) -> Result<(), String> {
    let extrusion = gvd(a, "extrusion", Z_AXIS)?;
    let elevation = gvd(a, "elevation", Vec3::new())?.z;
    // Shared typed path transform (no JSON roundtrip in transform_hatch).
    let paths_json = e["paths"].as_array().cloned().unwrap_or_default();
    let mut paths = Vec::with_capacity(paths_json.len());
    for p in &paths_json {
        paths.push(crate::graphic::json_to_hatch_path(p)?);
    }
    let seeds_in = e.get("seeds").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut seeds = Vec::new();
    for s in &seeds_in {
        let (sx, sy) = v2(s)?;
        seeds.push((sx, sy));
    }
    let hd = crate::graphic::HatchData { paths, seeds };
    let out = crate::graphic::transform_hatch(&hd, elevation, extrusion, m)?;
    // Merge transformed geometry into the original path objects so that
    // optional keys (flags, handles, closed, ...) keep their presence.
    let mut merged: Vec<Value> = paths_json.clone();
    for (orig, tp) in merged.iter_mut().zip(&out.paths) {
        let mut tj = crate::graphic::hatch_path_to_json(tp);
        if orig.get("type") == tj.get("type") {
            if let Some(v) = tj.get("vertices") { orig["vertices"] = v.clone(); }
            if let Some(v) = tj.get("edges") { orig["edges"] = v.clone(); }
        } else {
            // Preserve absence of optional keys from the original path.
            if !orig.get("flags").is_some() { tj.as_object_mut().unwrap().remove("flags"); }
            if !orig.get("handles").is_some() { tj.as_object_mut().unwrap().remove("handles"); }
            *orig = tj;
        }
    }
    e["paths"] = Value::Array(merged);
    if e.get("seeds").is_some() {
        e["seeds"] = Value::Array(out.seeds.iter().map(|(x,y)| json!([x,y])).collect());
    }
    sv(a, "elevation", Vec3::from_xyz(0.0, 0.0, out.elevation));
    sv(a, "extrusion", out.extrusion);
    let ocs = ocs_of(extrusion, m)?;
    // MPOLYGON offset vector
    if let Some(ov) = a.get("offset_vector").cloned() {
        let (ox, oy) = v2(&ov)?;
        let toff = ocs.transform_direction(Vec3::from_xyz(ox, oy, 0.0));
        a.insert("offset_vector".into(), json!([toff.x, toff.y, 0.0]));
    }
    // gradient rotation
    if let Some(g) = e.get_mut("gradient") {
        if let Some(rot) = g.get("rotation").and_then(|v| v.as_f64()) {
            let color_line_angle = rot + 90.0;
            let new_angle = ocs.transform_deg_angle(color_line_angle) - 90.0;
            g["rotation"] = json!(new_angle.rem_euclid(360.0));
        }
    }
    if let Some(lines) = e.get("pattern").and_then(|p| p.as_array()).cloned() {
        let factor = ocs.transform_length(X_AXIS, 1.0);
        let rotation = ocs.transform_deg_angle(0.0);
        let mut scaled = lines.clone();
        for (n, o) in scaled.iter_mut().zip(&lines) {
            let ang = o.get(0).and_then(|v| v.as_f64()).ok_or("TypeError")?;
            let dir = ocs.transform_direction(Vec3::from_deg_angle(ang, 1.0));
            let stretch = dxf_math::Vec2 { x: dir.x, y: dir.y }.magnitude();
            if stretch > 1e-12 {
                n[0] = json!(dir.y.atan2(dir.x).to_degrees().rem_euclid(360.0));
            }
            let off = o.get(2).cloned().ok_or("TypeError")?;
            let (ox, oy) = v2(&off)?;
            let toff = ocs.transform_direction(Vec3::from_xyz(ox, oy, 0.0));
            n[2] = json!([toff.x, toff.y]);
            let (bx, by) = v2(&o[1])?;
            let t = ocs.transform_vertex(Vec3::from_xyz(bx, by, elevation));
            n[1] = json!([t.x, t.y]);
            if let Some(dashes) = n.get_mut(3).and_then(|v| v.as_array_mut()) {
                for d in dashes.iter_mut() {
                    if let Some(x) = d.as_f64() {
                        *d = json!(x * stretch);
                    }
                }
            }
        }
        e["pattern"] = Value::Array(scaled);
        let ps = gfd(a, "pattern_scale", 1.0)?;
        sf(a, "pattern_scale", ps * factor);
        let pa = gfd(a, "pattern_angle", 0.0)?;
        sf(a, "pattern_angle", pa + rotation);
    }
    Ok(())
}

/// Transform numeric top-level XDATA tags (1011/1012/1013/1041/1042) in place
/// through the canonical `xdata_api` implementation.
fn tx_top_level_xdata(e: &mut Value, m: &Matrix44) -> Result<(), String> {
    if let Some(xd) = e.get_mut("xdata") {
        if let Some(arr) = xd.as_array().cloned() {
            // Parse flat [code, value] pairs into CompiledItem, mirroring
            // xdata items_from_pairs, so malformed input surfaces real errors.
            let mut compiled: Vec<CompiledItem> = Vec::with_capacity(arr.len());
            for pair in &arr {
                let pair = pair.as_array().ok_or("TypeError")?;
                if pair.len() < 2 {
                    return Err("TypeError".into());
                }
                let code = pair[0].as_i64().ok_or("TypeError")? as i32;
                let value = &pair[1];
                if is_binary_data(code) {
                    let hex = value.as_str().ok_or("TypeError")?;
                    compiled.push(CompiledItem::Binary(
                        DxfBinaryTag::from_hex(code, hex).map_err(|e| e.to_string())?,
                    ));
                } else if is_point_code(code) {
                    let coords: Vec<f64> = value
                        .as_array()
                        .ok_or("TypeError")?
                        .iter()
                        .map(|x| x.as_f64().ok_or("TypeError".to_string()))
                        .collect::<Result<_, _>>()?;
                    compiled.push(CompiledItem::Vertex(DxfVertex::new(code, coords)));
                } else {
                    compiled.push(CompiledItem::Tag(DxfTag::new(
                        code,
                        cast_tag_value(code, value).map_err(|e| e.to_string())?,
                    )));
                }
            }
            let transformed = xdata_api::transform_xdata_tags(&compiled, m)?;
            let mut out = Vec::with_capacity(transformed.len());
            for item in &transformed {
                match item {
                    CompiledItem::Tag(t) => out.push(json!([t.code, t.value.to_json()])),
                    CompiledItem::Vertex(v) => out.push(json!([v.code, v.coords])),
                    CompiledItem::Binary(b) => out.push(json!([b.code, b.to_hex_string()])),
                }
            }
            *xd = Value::Array(out);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------
// dispatch
// ---------------------------------------------------------------------

pub type MLeaderTx<'a> = &'a mut dyn FnMut(&mut Value, &Matrix44) -> Result<(), String>;

pub fn transform_entity(e: &mut Value, m: &Matrix44) -> Result<(), String> {
    transform_entity_with(e, m, &mut None)
}

pub fn transform_entity_with(e: &mut Value, m: &Matrix44, mleader_tx: &mut Option<MLeaderTx<'_>>) -> Result<(), String> {
    let ty = e["type"].as_str().unwrap_or("").to_string();
    if ty == "INSERT" {
        return tx_insert(e, m);
    }
    let mut a = e.get("attribs").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    match ty.as_str() {
        "LINE" => tx_line_point(&mut a, m, &["start", "end"])?,
        "POINT" => tx_line_point(&mut a, m, &["location"])?,
        "CIRCLE" => {
            tx_circle(&mut a, m)?;
        }
        "ARC" => tx_arc(&mut a, m)?,
        "ELLIPSE" => tx_ellipse(&mut a, m)?,
        "LWPOLYLINE" => tx_lwpolyline(e, &mut a, m)?,
        "POLYLINE" => tx_polyline(e, &mut a, m)?,
        "SPLINE" => {
            tx_point_list(e, "control_points", m)?;
            tx_point_list(e, "fit_points", m)?;
            for k in ["start_tangent", "end_tangent", "extrusion"] {
                if let Some(v) = gv(&a, k)? {
                    sv(&mut a, k, md(m, v));
                }
            }
        }
        "TEXT" | "ATTRIB" | "ATTDEF" => tx_text(&mut a, m)?,
        "MTEXT" => {
            let mut text = e.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string();
            tx_mtext(&mut a, &mut text, m)?;
            e["text"] = Value::String(text);
        }
        "SOLID" | "TRACE" => tx_solid(&mut a, m)?,
        "3DFACE" => {
            for k in ["vtx0", "vtx1", "vtx2", "vtx3"] {
                let v = gvd(&a, k, Vec3::new())?;
                sv(&mut a, k, mt(m, v));
            }
        }
        "HATCH" | "MPOLYGON" => tx_hatch(e, &mut a, m)?,
        "MESH" => tx_point_list(e, "vertices", m)?,
        "LEADER" => {
            tx_point_list(e, "vertices", m)?;
            let nv = gvd(&a, "normal_vector", Z_AXIS)?;
            sv(&mut a, "normal_vector", new_extrusion_of(nv, m)?);
            let hd = gvd(&a, "horizontal_direction", X_AXIS)?;
            let nhd = md(m, hd);
            // DXFAttr validator is_not_null_vector with RETURN_DEFAULT fixer.
            sv(&mut a, "horizontal_direction", if nhd.is_null() { X_AXIS } else { nhd });
        }
        "DIMENSION" => tx_dimension(&mut a, m, false)?,
        "ARC_DIMENSION" => tx_dimension(&mut a, m, true)?,
        "LARGE_RADIAL_DIMENSION" => { tx_dimension(&mut a, m, false)?; for name in ["chord_point", "override_center", "Jog_point"] { if let Some(p) = gv(&a, name)? { sv(&mut a, name, mt(m, p)); } } } ,
        "XLINE" | "RAY" => {
            let s = gvd(&a, "start", Vec3::new())?;
            sv(&mut a, "start", mt(m, s));
            let u = gvd(&a, "unit_vector", Z_AXIS)?;
            sv(&mut a, "unit_vector", normalize(md(m, u), 1.0)?);
        }
        "SHAPE" => tx_shape(&mut a, m)?,
        "MULTILEADER" | "MLEADER" => {
            e["attribs"] = Value::Object(a);
            if let Some(f) = mleader_tx.as_mut() {
                return f(e, m);
            }
            return Err("MissingMLeaderVirtualEntitiesHook".into());
        }
        _ => return Err("NotImplementedError".into()),
    }
    e["attribs"] = Value::Object(a);
    // post_transform: drop proxy_graphic unless identity matrix, then transform XDATA once.
    if m != &Matrix44::default() {
        if let Some(obj) = e.as_object_mut() {
            if obj.contains_key("proxy_graphic") {
                obj.insert("proxy_graphic".into(), Value::Null);
            }
        }
    }
    tx_top_level_xdata(e, m)?;
    Ok(())
}

// ---------------------------------------------------------------------
// INSERT explode: ezdxf.explode.virtual_block_reference_entities
// ---------------------------------------------------------------------

const ABS_TOL: f64 = 1e-12;
const IGNORE_FROM_ATTRIB: [&str; 7] =
    ["version", "prompt", "tag", "flags", "field_length", "lock_position", "attribute_type"];
const Y_AXIS: Vec3 = Vec3 { x: 0.0, y: 1.0, z: 0.0 };

fn type_of(e: &Value) -> String {
    e["type"].as_str().unwrap_or("").to_string()
}

/// `Insert.matrix44()`; `base_point` is None when the block is missing.
fn insert_matrix(a: &Attribs, base_point: Option<Vec3>) -> Result<Matrix44, String> {
    let ext = gvd(a, "extrusion", Z_AXIS)?;
    if ext.magnitude() == 0.0 {
        return Err(ZERO_DIV.into());
    }
    let ocs = Ocs::new(ext);
    let (sx, sy, sz) = (gfd(a, "xscale", 1.0)?, gfd(a, "yscale", 1.0)?, gfd(a, "zscale", 1.0)?);
    let uz = ocs.uz();
    let ux = ocs.to_wcs(X_AXIS).mul(sx);
    let uy = ocs.to_wcs(Y_AXIS).mul(sy);
    let uzs = uz.mul(sz);
    let mut m = Matrix44::ucs([ux.x, ux.y, ux.z], [uy.x, uy.y, uy.z], [uzs.x, uzs.y, uzs.z], [0.0; 3]);
    let angle = gfd(a, "rotation", 0.0)?.to_radians();
    if angle != 0.0 {
        m = m.mul(dxf_math::ucs::axis_rotate(uz, angle).map_err(ge)?);
    }
    let mut insert = ocs.to_wcs(gvd(a, "insert", Vec3::new())?);
    if let Some(bp) = base_point {
        insert = insert.sub(md(&m, bp));
    }
    for (i, v) in [insert.x, insert.y, insert.z].into_iter().enumerate() {
        m.set(3, i as i64, v).map_err(|e| e.to_string())?;
    }
    Ok(m)
}

fn ellipse_from_arc(ent: &Value) -> Result<Value, String> {
    let mut a = ent["attribs"].as_object().cloned().unwrap_or_default();
    for k in ["owner", "handle", "thickness"] {
        a.remove(k);
    }
    let radius = gfd(&a, "radius", 1.0)?;
    let start = gfd(&a, "start_angle", 0.0)?;
    let end = gfd(&a, "end_angle", 360.0)?;
    for k in ["radius", "start_angle", "end_angle"] {
        a.remove(k);
    }
    let e = EllipseGeom::from_arc(
        gvd(&a, "center", Vec3::new())?,
        radius,
        gvd(&a, "extrusion", Z_AXIS)?,
        start,
        end,
        true,
    )
    .map_err(ge)?;
    let e = e.dxfattribs().map_err(ge)?;
    write_ellipse(&mut a, &e);
    Ok(json!({"type": "ELLIPSE", "attribs": a}))
}

pub type PartsOf<'a> = &'a mut dyn FnMut(&Value) -> Result<Vec<Value>, String>;

pub fn transform_virtual_entity(e: &mut Value, m: &Matrix44) -> Result<(), String> {
    let mut mleader_tx: Option<MLeaderTx<'_>> = None;
    transform_virtual_entity_with(e, m, &mut mleader_tx)
}

fn virtual_child_mut<'a>(root: &'a mut Value, path: &[usize]) -> Option<&'a mut Value> {
    let mut node = root;
    for &index in path {
        node = node.get_mut("virtual_entities")?.as_array_mut()?.get_mut(index)?;
    }
    Some(node)
}

fn transform_virtual_entity_with(e: &mut Value, m: &Matrix44, mleader_tx: &mut Option<MLeaderTx<'_>>) -> Result<(), String> {
    transform_entity_with(e, m, mleader_tx)?;
    let ty = type_of(e);
    if !matches!(ty.as_str(), "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION") {
        return Ok(());
    }
    let mut stack: Vec<Vec<usize>> = Vec::new();
    if let Some(children) = e.get("virtual_entities").and_then(Value::as_array) {
        for i in (0..children.len()).rev() {
            stack.push(vec![i]);
        }
    }
    while let Some(path) = stack.pop() {
        let node = virtual_child_mut(e, &path).ok_or_else(|| "DXFStructureError".to_string())?;
        let snapshot = node.clone();
        match transform_entity_with(node, m, mleader_tx) {
            Ok(()) => {
                let ty = type_of(node);
                if matches!(ty.as_str(), "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION") {
                    if let Some(children) = node.get("virtual_entities").and_then(Value::as_array) {
                        for i in (0..children.len()).rev() {
                            let mut child_path = path.clone();
                            child_path.push(i);
                            stack.push(child_path);
                        }
                    }
                }
            }
            Err(err) if err == "NotImplementedError" || err == NON_UNIFORM => {
                *node = snapshot;
            }
            Err(err) => {
                *node = snapshot;
                return Err(err);
            }
        }
    }
    Ok(())
}

fn transform_virtual_parts(parts: &mut [Value], m: &Matrix44, mleader_tx: &mut Option<MLeaderTx<'_>>) -> Result<(), String> {
    for p in parts.iter_mut() {
        let mut c = p.clone();
        match transform_virtual_entity_with(&mut c, m, mleader_tx) {
            Ok(()) => *p = c,
            Err(e) if e == "NotImplementedError" || e == NON_UNIFORM => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn transform_into(
    ent: Value,
    m: &Matrix44,
    blocks: &Value,
    skipped: &mut Vec<Value>,
    out: &mut Vec<Value>,
    parts_of: PartsOf<'_>,
    mleader_tx: &mut Option<MLeaderTx<'_>>,
) -> Result<(), String> {
    let ty = type_of(&ent);
    if matches!(ty.as_str(), "OLE2FRAME" | "OLEFRAME") {
        skipped.push(json!([ty, "non copyable"]));
        return Ok(());
    }
    let mut c = ent.clone();
    let err = match transform_entity_with(&mut c, m, mleader_tx) {
        Ok(()) => {
            if ty == "DIMENSION" || ty == "ARC_DIMENSION" || ty == "LARGE_RADIAL_DIMENSION" {
                if c.get("virtual_entities").and_then(|v| v.as_array()).is_some() {
                    if let Some(parts) = c.get_mut("virtual_entities").and_then(|v| v.as_array_mut()) {
                        transform_virtual_parts(parts, m, mleader_tx)?;
                    }
                } else {
                    let mut parts = parts_of(&ent)?;
                    if !parts.is_empty() {
                        transform_virtual_parts(&mut parts, m, mleader_tx)?;
                        c["virtual_entities"] = Value::Array(parts);
                    }
                }
                if let Some(a) = c.get_mut("attribs").and_then(|v| v.as_object_mut()) {
                    a.remove("geometry");
                    // `Dimension.copy_data` discards insert on virtual copies:
                    // the virtual content is already translated to insert.
                    a.remove("insert");
                }
            }
            out.push(c);
            return Ok(());
        }
        Err(e) => e,
    };
    match err.as_str() {
        "NotImplementedError" => skipped.push(json!([ty, "non transformable"])),
        NON_UNIFORM => match ty.as_str() {
            "ARC" | "CIRCLE" => {
                let radius = gfd(ent["attribs"].as_object().ok_or("TypeError")?, "radius", 1.0)?;
                if radius.abs() > ABS_TOL {
                    let mut e = ellipse_from_arc(&ent)?;
                    let mut a = e["attribs"].as_object().cloned().unwrap_or_default();
                    tx_ellipse(&mut a, m)?;
                    e["attribs"] = Value::Object(a);
                    out.push(e);
                } else {
                    skipped.push(json!([ty, format!("Invalid radius in entity {}(#None).", ty)]));
                }
            }
            "LWPOLYLINE" | "POLYLINE" => {
                let parts = if ty == "LWPOLYLINE" {
                    crate::ops::virtual_lwpolyline(&ent)?
                } else {
                    crate::ops::virtual_polyline(&ent)?
                };
                for p in parts.as_array().cloned().unwrap_or_default() {
                    transform_into(p, m, blocks, skipped, out, &mut *parts_of, mleader_tx)?;
                }
            }
            "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" | "MULTILEADER" | "MLEADER" => {
                let parts = parts_of(&ent)?;
                for p in parts {
                    transform_into(p, m, blocks, skipped, out, &mut *parts_of, mleader_tx)?;
                }
            }
            _ => skipped.push(json!([ty, "unsupported non-uniform scaling"])),
        },
        "InsertTransformationError" => {
            let aa = ent["attribs"].as_object().cloned().unwrap_or_default();
            let mcount = (if gfd(&aa, "row_spacing", 0.0)?.abs() > 1e-9 { gfd(&aa, "row_count", 1.0)? } else { 1.0 })
                * (if gfd(&aa, "column_spacing", 0.0)?.abs() > 1e-9 { gfd(&aa, "column_count", 1.0)? } else { 1.0 });
            let singles = if mcount > 1.0 {
                multi_insert(&ent)?
            } else {
                vec![ent.clone()]
            };
            for s in singles {
                for p in virtual_block_ref_with(&s, blocks, skipped, &mut *parts_of, mleader_tx)? {
                    transform_into(p, m, blocks, skipped, out, &mut *parts_of, mleader_tx)?;
                }
            }
        }
        _ => return Err(err),
    }
    Ok(())
}

/// Default parts provider for JSON explode: reads embedded `virtual_entities`.
pub fn json_parts_of(ent: &Value) -> Result<Vec<Value>, String> {
    let ty = ent["type"].as_str().unwrap_or("");
    if let Some(parts) = ent.get("virtual_entities").and_then(|v| v.as_array()) {
        return Ok(parts.clone());
    }
    if ty == "MULTILEADER" {
        return Err("MissingMLeaderVirtualEntitiesHook".into());
    }
    if ty == "DIMENSION" || ty == "ARC_DIMENSION" || ty == "LARGE_RADIAL_DIMENSION" {
        let a = ent.get("attribs").and_then(|v| v.as_object());
        let has_text_midpoint = a
            .and_then(|m| m.get("text_midpoint"))
            .is_some_and(|v| !v.is_null());
        // `Dimension.copy_data` calls `virtual_entities()` on the source, which
        // reads `text_midpoint` before the geometry block content.
        if !has_text_midpoint {
            return Err("DXFStructureError".into());
        }
        return Ok(Vec::new());
    }
    Err("DXFStructureError".into())
}

fn get_block<'a>(blocks: &'a Value, name: &str) -> Option<&'a Value> {
    if let Some(v) = blocks.get(name) {
        return Some(v);
    }
    let name_lc = name.to_ascii_lowercase();
    blocks.as_object().and_then(|m| {
        m.iter()
            .find(|(k, _)| k.to_ascii_lowercase() == name_lc)
            .map(|(_, v)| v)
    })
}

pub fn virtual_block_ref(ins: &Value, blocks: &Value, skipped: &mut Vec<Value>, parts_of: PartsOf<'_>) -> Result<Vec<Value>, String> {
    let mut no_mleader: Option<MLeaderTx<'_>> = None;
    virtual_block_ref_with(ins, blocks, skipped, parts_of, &mut no_mleader)
}

pub fn virtual_block_ref_with(ins: &Value, blocks: &Value, skipped: &mut Vec<Value>, parts_of: PartsOf<'_>, mleader_tx: &mut Option<MLeaderTx<'_>>) -> Result<Vec<Value>, String> {
    let a = ins["attribs"].as_object().cloned().unwrap_or_default();
    let name = a.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let block = get_block(blocks, name);
    let base = match block {
        Some(b) => Some(gvd(&b.as_object().cloned().unwrap_or_default(), "base_point", Vec3::new())?),
        None => None,
    };
    let m = insert_matrix(&a, base)?;
    let block = block.ok_or("DXFStructureError")?;
    let mut out = Vec::new();
    for ent in block["entities"].as_array().cloned().unwrap_or_default() {
        let ty = type_of(&ent);
        if ty == "ATTDEF" {
            continue;
        }
        let mut copy = ent;
        if ty == "HATCH" {
            let ea = copy["attribs"].as_object().cloned().unwrap_or_default();
            let assoc = ea.get("associative").map(|v| v.as_f64().unwrap_or(1.0) != 0.0).unwrap_or(false);
            if assoc {
                copy["attribs"]["associative"] = json!(0);
            }
        }
        transform_into(copy, &m, blocks, skipped, &mut out, &mut *parts_of, mleader_tx)?;
    }
    Ok(out)
}

fn multi_insert(ins: &Value) -> Result<Vec<Value>, String> {
    let a = ins["attribs"].as_object().cloned().unwrap_or_default();
    let rows = gfd(&a, "row_count", 1.0)? as i64;
    let cols = gfd(&a, "column_count", 1.0)? as i64;
    let row_spacing = gfd(&a, "row_spacing", 0.0)?;
    let col_spacing = gfd(&a, "column_spacing", 0.0)?;
    let rotation = gfd(&a, "rotation", 0.0)?;
    let mut done: Vec<Vec3> = Vec::new();
    let mut out = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            let mut offset = Vec3::from_xyz(col as f64 * col_spacing, row as f64 * row_spacing, 0.0);
            if done.iter().any(|d| d.x == offset.x && d.y == offset.y && d.z == offset.z) {
                continue;
            }
            done.push(offset);
            if rotation != 0.0 {
                offset = dxf_math::geom_more::v3_rotate(offset, rotation * DEG2RAD);
            }
            let mut copy = ins.clone();
            let mut ca = a.clone();
            let ni = gv(&ca, "insert")?.ok_or("TypeError")?.add(offset);
            sv(&mut ca, "insert", ni);
            for k in ["row_count", "column_count", "row_spacing", "column_spacing"] {
                ca.remove(k);
            }
            copy["attribs"] = Value::Object(ca);
            if let Some(list) = copy.get_mut("attrib_entities").and_then(|v| v.as_array_mut()) {
                let ocs = Ocs::new(gvd(&a, "extrusion", Z_AXIS)?);
                for at in list.iter_mut() {
                    let nested = at.get("attribs").and_then(|v| v.as_object()).is_some();
                    let mut aa = if nested {
                        at.get("attribs").and_then(|v| v.as_object()).cloned().ok_or("TypeError")?
                    } else {
                        at.as_object().cloned().ok_or("TypeError")?
                    };
                    let ae = gvd(&aa, "extrusion", Z_AXIS)?;
                    let aocs = Ocs::new(ae);
                    let old_insert = gvd(&aa, "insert", Vec3::new())?;
                    let delta = ocs.to_wcs(offset);
                    let new_insert = aocs.from_wcs(delta.add(aocs.to_wcs(old_insert)));
                    sv(&mut aa, "insert", new_insert);
                    if nested {
                        if let Some(obj) = at.as_object_mut() {
                            obj.insert("attribs".into(), Value::Object(aa));
                        }
                    } else {
                        *at = Value::Object(aa);
                    }
                }
            }
            out.push(copy);
        }
    }
    Ok(out)
}

fn attrib_to_text(at: &Value) -> Result<Value, String> {
    let mut a = if let Some(a) = at.get("attribs").and_then(|v| v.as_object()) {
        a.clone()
    } else {
        at.as_object().cloned().ok_or("TypeError")?
    };
    if let Some(text) = at.get("text").and_then(|v| v.as_str()) {
        a.insert("text".into(), Value::String(text.to_string()));
    }
    for k in IGNORE_FROM_ATTRIB.iter().chain(["handle", "owner"].iter()) {
        a.remove(*k);
    }
    Ok(json!({"type": "TEXT", "attribs": a}))
}

pub fn virtual_block_ref_values(case: &Value, parts_of: PartsOf<'_>) -> Result<(Vec<Value>, Vec<Value>), String> {
    let mut no_mleader: Option<MLeaderTx<'_>> = None;
    virtual_block_ref_values_with(case, parts_of, &mut no_mleader)
}

pub fn virtual_block_ref_values_with(case: &Value, parts_of: PartsOf<'_>, mleader_tx: &mut Option<MLeaderTx<'_>>) -> Result<(Vec<Value>, Vec<Value>), String> {
    let mut skipped = Vec::new();
    let entities = virtual_block_ref_with(&case["insert"], &case["blocks"], &mut skipped, &mut *parts_of, mleader_tx)?;
    Ok((entities, skipped))
}

pub fn explode_block_ref_values(case: &Value, parts_of: PartsOf<'_>) -> Result<(Vec<Value>, Vec<Value>), String> {
    let mut no_mleader: Option<MLeaderTx<'_>> = None;
    explode_block_ref_values_with(case, parts_of, &mut no_mleader)
}

pub fn explode_block_ref_values_with(case: &Value, parts_of: PartsOf<'_>, mleader_tx: &mut Option<MLeaderTx<'_>>) -> Result<(Vec<Value>, Vec<Value>), String> {
    let ins = &case["insert"];
    let a = ins["attribs"].as_object().cloned().unwrap_or_default();
    let mcount = (if gfd(&a, "row_spacing", 0.0)?.abs() > 1e-9 { gfd(&a, "row_count", 1.0)? } else { 1.0 })
        * (if gfd(&a, "column_spacing", 0.0)?.abs() > 1e-9 { gfd(&a, "column_count", 1.0)? } else { 1.0 });
    let singles = if mcount > 1.0 { multi_insert(ins)? } else { vec![ins.clone()] };
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for s in &singles {
        out.extend(virtual_block_ref_with(s, &case["blocks"], &mut skipped, &mut *parts_of, mleader_tx)?);
        for at in s.get("attrib_entities").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            out.push(attrib_to_text(&at)?);
        }
    }
    Ok((out, skipped))
}

fn virtual_case(case: &Value, parts_of: PartsOf<'_>) -> Res {
    let (entities, skipped) = virtual_block_ref_values(case, parts_of)?;
    Ok(json!({"entities": entities, "skipped": skipped}))
}

fn explode_case(case: &Value, parts_of: PartsOf<'_>) -> Res {
    let (out, _skipped) = explode_block_ref_values(case, parts_of)?;
    Ok(json!({"entities": out}))
}

pub fn run_with_parts(case: &Value, parts_of: PartsOf<'_>) -> Value {
    let id = case.get("id").cloned().unwrap_or(Value::Null);
    let r: Res = match case.get("ty").and_then(|v| v.as_str()).unwrap_or("") {
        "transform" => transform_case(case),
        "virtual_block_ref" => virtual_case(case, parts_of),
        "explode_block_ref" => explode_case(case, parts_of),
        _ => Err("ValueError".into()),
    };
    let value = match r {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    };
    json!({"id": id, "value": value})
}

fn matrix_of(case: &Value) -> Result<Matrix44, String> {
    let vals: Vec<f64> = case["matrix"]
        .as_array()
        .ok_or("TypeError")?
        .iter()
        .map(num)
        .collect::<Result<_, _>>()?;
    Matrix44::from_slice(&vals).map_err(|e| e.to_string())
}

fn transform_case(case: &Value) -> Res {
    let m = matrix_of(case)?;
    let mut e = case["entity"].clone();
    transform_entity(&mut e, &m)?;
    Ok(e)
}

pub fn run(case: &Value) -> Value {
    run_with_parts(case, &mut json_parts_of)
}

#[cfg(test)]
mod text_raw_zero_extrusion_tests {
    use super::*;
    use serde_json::json;

    fn attribs(extrusion: Option<[f64; 3]>) -> Attribs {
        let mut a = Attribs::new();
        a.insert("insert".into(), json!([1.0, -2.0, 0.5]));
        a.insert("text".into(), json!("x"));
        a.insert("height".into(), json!(1.0));
        a.insert("tag".into(), json!("T"));
        if let Some(e) = extrusion {
            a.insert("extrusion".into(), json!(e));
        }
        a
    }

    #[test]
    fn tx_text_explode_omitted_identity_succeeds() {
        let mut a = attribs(None);
        assert!(tx_text(&mut a, &Matrix44::identity()).is_ok());
    }

    #[test]
    fn tx_text_explode_zero_identity_errors() {
        let mut a = attribs(Some([0.0, 0.0, 0.0]));
        assert!(tx_text(&mut a, &Matrix44::identity()).is_err());
    }

    #[test]
    fn tx_text_explode_omitted_degenerate_errors() {
        let mut a = attribs(None);
        let m = Matrix44::scale(0.0, Some(1.0), Some(1.0));
        assert!(tx_text(&mut a, &m).is_err());
    }

    #[test]
    fn tx_text_explode_zero_degenerate_errors() {
        let mut a = attribs(Some([0.0, 0.0, 0.0]));
        let m = Matrix44::scale(0.0, Some(1.0), Some(1.0));
        assert!(tx_text(&mut a, &m).is_err());
    }
}

#[cfg(test)]
mod shape_xscale_none_tests {
    use super::*;
    use serde_json::json;

    fn base_attrs() -> Attribs {
        let mut a = Attribs::new();
        a.insert("insert".into(), json!([0.0, 0.0, 0.0]));
        a.insert("size".into(), json!(1.0));
        a.insert("name".into(), json!("X"));
        a
    }

    #[test]
    fn missing_xscale_defaults() {
        let mut a = base_attrs();
        assert!(tx_shape(&mut a, &Matrix44::identity()).is_ok());
        assert_eq!(a.get("xscale").and_then(|v| v.as_f64()).unwrap_or(f64::NAN), 1.0);
    }

    #[test]
    fn null_xscale_errors_typeerror() {
        let mut a = base_attrs();
        a.insert("xscale".into(), json!(null));
        assert_eq!(tx_shape(&mut a, &Matrix44::identity()), Err("TypeError".to_string()));
    }

    #[test]
    fn invalid_string_xscale_errors_valueerror() {
        let mut a = base_attrs();
        a.insert("xscale".into(), json!("abc"));
        assert_eq!(tx_shape(&mut a, &Matrix44::identity()), Err("ValueError".to_string()));
    }

    #[test]
    fn list_xscale_errors_typeerror() {
        let mut a = base_attrs();
        a.insert("xscale".into(), json!([1, 2]));
        assert_eq!(tx_shape(&mut a, &Matrix44::identity()), Err("TypeError".to_string()));
    }

    #[test]
    fn valid_string_xscale_parses() {
        let mut a = base_attrs();
        a.insert("xscale".into(), json!("NaN"));
        assert!(tx_shape(&mut a, &Matrix44::identity()).is_ok());
    }
}

#[cfg(test)]
mod dimension_virtual_copy_tests {
    use super::*;
    use serde_json::json;

    fn block_ref_case(ty: &str) -> Value {
        json!({
            "ty": ty,
            "insert": {
                "type": "INSERT",
                "attribs": {"layer": "0", "name": "B", "insert": [1.0, 2.0, 0.0]}
            },
            "blocks": {
                "B": {
                    "base_point": [0.0, 0.0, 0.0],
                    "entities": [
                        {
                            "type": "DIMENSION",
                            "attribs": {
                                "layer": "0",
                                "dimtype": 0,
                                "defpoint": [5.0, 4.0, 0.0],
                                "text_midpoint": [3.5, 4.0, 0.0],
                                "insert": [4.0, 5.0, 6.0],
                                "extrusion": [0.0, 0.0, 1.0]
                            }
                        }
                    ]
                }
            }
        })
    }

    #[test]
    fn virtual_block_ref_dimension_copy_drops_insert_not_source() {
        let case = block_ref_case("virtual_block_ref");
        let source_insert = case["blocks"]["B"]["entities"][0]["attribs"]["insert"].clone();
        let (entities, skipped) = virtual_block_ref_values(&case, &mut json_parts_of).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0]["type"], "DIMENSION");
        assert!(
            entities[0]["attribs"].get("insert").is_none(),
            "virtual DIMENSION copy must not retain insert"
        );
        assert_eq!(case["blocks"]["B"]["entities"][0]["attribs"]["insert"], source_insert);
    }

    #[test]
    fn explode_block_ref_dimension_copy_drops_insert_not_source() {
        let case = block_ref_case("explode_block_ref");
        let source_insert = case["blocks"]["B"]["entities"][0]["attribs"]["insert"].clone();
        let (entities, skipped) = explode_block_ref_values(&case, &mut json_parts_of).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0]["type"], "DIMENSION");
        assert!(
            entities[0]["attribs"].get("insert").is_none(),
            "exploded virtual DIMENSION copy must not retain insert"
        );
        assert_eq!(case["blocks"]["B"]["entities"][0]["attribs"]["insert"], source_insert);
    }

    fn dimension_entity(geometry: &str, with_midpoint: bool, with_insert: bool) -> Value {
        let mut attribs = Map::new();
        attribs.insert("layer".into(), json!("0"));
        attribs.insert("dimtype".into(), json!(0));
        attribs.insert("defpoint".into(), json!([5.0, 4.0, 0.0]));
        attribs.insert("defpoint2".into(), json!([1.0, 4.0, 0.0]));
        attribs.insert("defpoint3".into(), json!([6.0, 4.0, 0.0]));
        attribs.insert("extrusion".into(), json!([0.0, 0.0, 1.0]));
        attribs.insert("geometry".into(), json!(geometry));
        if with_midpoint {
            attribs.insert("text_midpoint".into(), json!([3.5, 4.0, 0.0]));
        }
        if with_insert {
            attribs.insert("insert".into(), json!([2.0, 3.0, 4.0]));
        }
        json!({"type": "DIMENSION", "attribs": attribs})
    }

    fn block_ref_case_with_dim(ty: &str, dim: Value) -> Value {
        json!({
            "ty": ty,
            "insert": {
                "type": "INSERT",
                "attribs": {"layer": "0", "name": "B", "insert": [1.0, 2.0, 0.0]}
            },
            "blocks": {
                "B": {
                    "base_point": [0.0, 0.0, 0.0],
                    "entities": [dim]
                }
            }
        })
    }

    #[test]
    fn virtual_missing_midpoint_with_insert_errors_structure() {
        for geometry in ["NO_SUCH_BLOCK", "G"] {
            let case = block_ref_case_with_dim(
                "virtual_block_ref",
                dimension_entity(geometry, false, true),
            );
            let before = case.clone();
            let err = virtual_block_ref_values(&case, &mut json_parts_of).unwrap_err();
            assert_eq!(err, "DXFStructureError");
            assert_eq!(case, before);
        }
    }

    #[test]
    fn explode_missing_midpoint_with_insert_errors_structure() {
        for geometry in ["NO_SUCH_BLOCK", "G"] {
            let case = block_ref_case_with_dim(
                "explode_block_ref",
                dimension_entity(geometry, false, true),
            );
            let before = case.clone();
            let err = explode_block_ref_values(&case, &mut json_parts_of).unwrap_err();
            assert_eq!(err, "DXFStructureError");
            assert_eq!(case, before);
        }
    }

    #[test]
    fn ordinary_transform_insert_without_midpoint_still_succeeds() {
        let mut entity = dimension_entity("NO_SUCH_BLOCK", false, true);
        let m = Matrix44::translate(1.0, 2.0, 3.0);
        assert!(transform_entity(&mut entity, &m).is_ok());
        let insert: Vec<f64> = entity["attribs"]["insert"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        assert_eq!(insert, vec![3.0, 5.0, 7.0]);
        assert!(entity["attribs"].get("text_midpoint").is_none());
    }

    #[test]
    fn missing_geometry_block_with_midpoint_virtual_copy_is_ok() {
        let case = block_ref_case_with_dim(
            "virtual_block_ref",
            dimension_entity("NO_SUCH_BLOCK", true, false),
        );
        let (entities, skipped) = virtual_block_ref_values(&case, &mut json_parts_of).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0]["type"], "DIMENSION");
        assert!(entities[0]["attribs"].get("geometry").is_none());
        assert!(entities[0]["attribs"].get("insert").is_none());
    }
}

#[cfg(test)]
mod direct_dimension_xdata_post_transform_tests {
    use super::*;
    use serde_json::{json, Value};

    const UNIFORM: [f64; 16] = [
        1.25, 0.0, 0.0, 0.0,
        0.0, 1.25, 0.0, 0.0,
        0.0, 0.0, 1.25, 0.0,
        1.5, -2.5, 0.75, 1.0,
    ];
    const NONUNIFORM: [f64; 16] = [
        0.75, 0.0, 0.0, 0.0,
        0.0, 1.5, 0.0, 0.0,
        0.0, 0.0, 1.25, 0.0,
        0.5, -1.25, 2.0, 1.0,
    ];

    fn uniform() -> Matrix44 {
        Matrix44::from_slice(&UNIFORM).unwrap()
    }

    fn nonuniform() -> Matrix44 {
        Matrix44::from_slice(&NONUNIFORM).unwrap()
    }

    fn dimension_base() -> Value {
        json!({
            "type": "DIMENSION",
            "attribs": {
                "layer": "0",
                "dimtype": 0,
                "defpoint": [10.5, -7.25, 1.75],
                "defpoint2": [14.0, -7.25, 1.75],
                "defpoint3": [14.0, -4.0, 1.75],
                "text_midpoint": [12.25, -5.625, 1.75],
                "geometry": "*D8"
            },
            "xdata": [
                [1001, "APP"],
                [1000, "fresh2"],
                [1010, [1.25, -2.5, 3.75]],
                [1011, [2.5, 1.75, -3.25]],
                [1012, [0.0, 1.5, 0.0]],
                [1013, [0.0, 0.0, 3.0]],
                [1041, 2.75],
                [1042, -1.5],
                [1004, "cafe01"],
                [1001, "ALT"],
                [1070, 9],
                [1000, "alt-fresh2"]
            ],
            "proxy_graphic": "10203040"
        })
    }

    fn dimension_identity() -> Value {
        json!({
            "type": "DIMENSION",
            "attribs": {
                "layer": "0",
                "dimtype": 0,
                "defpoint": [7.5, 3.25, -2.5],
                "defpoint2": [12.0, 3.25, -2.5],
                "defpoint3": [12.0, 6.5, -2.5],
                "text_midpoint": [9.75, 4.875, -2.5],
                "geometry": "*D9"
            },
            "xdata": [
                [1001, "APP"],
                [1000, "ident2"],
                [1010, [2.25, -1.5, 0.5]],
                [1011, [-3.5, 4.25, 2.0]],
                [1012, [1.0, 0.0, 0.0]],
                [1013, [1.0, 1.0, 0.0]],
                [1041, -2.25],
                [1042, -4.75],
                [1004, "beef02"],
                [1001, "ALT"],
                [1070, 5],
                [1000, "alt-ident2"]
            ],
            "proxy_graphic": "55667788"
        })
    }

    fn dimension_order() -> Value {
        json!({
            "type": "DIMENSION",
            "attribs": {
                "layer": "0",
                "dimtype": 0,
                "defpoint": [11.0, -8.0, 2.0],
                "defpoint2": [15.0, -8.0, 2.0],
                "defpoint3": [15.0, -5.0, 2.0],
                "text_midpoint": [13.0, -6.5, 2.0],
                "geometry": "*D11"
            },
            "xdata": [
                [1001, "APP"],
                [1000, "order2"],
                [1011, [2.0, -1.0, 4.0]],
                [1041, [1, 2]]
            ],
            "proxy_graphic": "deadbeef"
        })
    }

    fn hatch_entity() -> Value {
        json!({
            "type": "HATCH",
            "attribs": {
                "layer": "0",
                "extrusion": [0.0, 0.0, 1.0],
                "elevation": [0.0, 0.0, 2.5]
            },
            "paths": [{
                "type": "polyline",
                "vertices": [
                    [1.0, 2.0, 0.0],
                    [4.0, 2.0, 0.0],
                    [4.0, 5.0, 0.0],
                    [1.0, 5.0, 0.0]
                ],
                "closed": true
            }],
            "xdata": [
                [1001, "APP"],
                [1000, "hatch2"],
                [1011, [1.5, -2.0, 2.5]],
                [1012, [0.0, 1.0, 0.0]],
                [1041, 2.0],
                [1042, -3.0]
            ],
            "proxy_graphic": "0a0b0c0d"
        })
    }

    #[test]
    fn direct_dimension_identity_preserves_proxy_and_transforms_xdata() {
        let mut e = dimension_identity();
        assert_eq!(transform_entity(&mut e, &Matrix44::identity()), Ok(()));
        assert_eq!(e["attribs"]["defpoint"], json!([7.5, 3.25, -2.5]));
        assert_eq!(e["attribs"]["extrusion"], json!([0.0, 0.0, 1.0]));
        assert_eq!(e["proxy_graphic"], json!("55667788"));
        let binary = DxfBinaryTag::from_hex(1004, "beef02").unwrap().to_hex_string();
        assert_eq!(e["xdata"][3], json!([1011, [-3.5, 4.25, 2.0]]));
        assert_eq!(e["xdata"][6], json!([1041, 2.25]));
        assert_eq!(e["xdata"][7], json!([1042, 4.75]));
        assert_eq!(e["xdata"][8], json!([1004, binary]));
    }

    #[test]
    fn direct_dimension_non_identity_transforms_xdata_once() {
        let mut e = dimension_base();
        assert_eq!(transform_entity(&mut e, &uniform()), Ok(()));
        assert_eq!(e["attribs"]["defpoint"], json!([14.625, -11.5625, 2.9375]));
        assert_eq!(e["attribs"]["extrusion"], json!([0.0, 0.0, 1.0]));
        assert_eq!(e["proxy_graphic"], Value::Null);
        let binary = DxfBinaryTag::from_hex(1004, "cafe01").unwrap().to_hex_string();
        assert_eq!(e["xdata"][3], json!([1011, [4.625, -0.3125, -3.3125]]));
        assert_eq!(e["xdata"][4], json!([1012, [0.0, 1.875, 0.0]]));
        assert_eq!(e["xdata"][5], json!([1013, [0.0, 0.0, 3.0]]));
        assert_eq!(e["xdata"][6], json!([1041, 3.4375]));
        assert_eq!(e["xdata"][7], json!([1042, 1.875]));
        assert_eq!(e["xdata"][8], json!([1004, binary]));
    }

    #[test]
    fn direct_dimension_non_uniform_fails_before_mutation() {
        let mut e = dimension_base();
        let before = e.clone();
        assert_eq!(
            transform_entity(&mut e, &nonuniform()),
            Err("NonUniformScalingError".to_string())
        );
        assert_eq!(e, before);
    }

    #[test]
    fn direct_dimension_post_transform_failure_keeps_upstream_mutation_order() {
        let mut e = dimension_order();
        let xdata_before = e["xdata"].clone();
        assert_eq!(
            transform_entity(&mut e, &uniform()),
            Err("TypeError".to_string())
        );
        assert_eq!(e["attribs"]["defpoint"], json!([15.25, -12.5, 3.25]));
        assert_eq!(e["attribs"]["defpoint2"], json!([20.25, -12.5, 3.25]));
        assert_eq!(e["attribs"]["defpoint3"], json!([20.25, -8.75, 3.25]));
        assert_eq!(e["attribs"]["text_midpoint"], json!([17.75, -10.625, 3.25]));
        assert_eq!(e["attribs"]["extrusion"], json!([0.0, 0.0, 1.0]));
        assert_eq!(e["proxy_graphic"], Value::Null);
        assert_eq!(e["xdata"], xdata_before);
    }

    #[test]
    fn hatch_xdata_transforms_once() {
        let mut e = hatch_entity();
        assert_eq!(transform_entity(&mut e, &uniform()), Ok(()));
        assert_eq!(e["proxy_graphic"], Value::Null);
        assert_eq!(e["xdata"][2], json!([1011, [3.375, -5.0, 3.875]]));
        assert_eq!(e["xdata"][3], json!([1012, [0.0, 1.25, 0.0]]));
        assert_eq!(e["xdata"][4], json!([1041, 2.5]));
        assert_eq!(e["xdata"][5], json!([1042, 3.75]));
    }

    #[test]
    fn hatch_xdata_failure_keeps_upstream_mutation_order() {
        let mut e = hatch_entity();
        e["xdata"] = json!([
            [1001, "APP"],
            [1000, "orderh"],
            [1041, [1, 2]]
        ]);
        let xdata_before = e["xdata"].clone();
        assert_eq!(
            transform_entity(&mut e, &uniform()),
            Err("TypeError".to_string())
        );
        assert_eq!(e["attribs"]["elevation"], json!([0.0, 0.0, 3.875]));
        assert_eq!(e["proxy_graphic"], Value::Null);
        assert_eq!(e["xdata"], xdata_before);
    }
}
