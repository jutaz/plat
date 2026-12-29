//! Entity-level `transform(m)` (DXFGraphic.transform overrides) and INSERT
//! explode (`ezdxf.explode.virtual_block_reference_entities`) on canonical
//! entity dumps `{"type", "attribs", ...}` with vectors as `[x, y, z]`.
//! Errors are Python exception names.

use crate::graphic::transform_thickness_and_extrusion;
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
    v.as_f64().ok_or_else(|| "TypeError".to_string())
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

fn parse_vec(v: &Value) -> Option<Vec3> {
    vec3(v).ok()
}
fn vec_json(v: Vec3) -> Value { vj(v) }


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
    a.insert(k.into(), json!(v));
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
    let insert = gvd(a, "insert", Vec3::new())?;
    let align = gv(a, "align_point")?.unwrap_or(insert);
    let ocs = ocs_of(gvd(a, "extrusion", Z_AXIS)?, m)?;
    sv(a, "insert", ocs.transform_vertex(insert));
    sv(a, "align_point", ocs.transform_vertex(align));
    let old_rot = gfd(a, "rotation", 0.0)?;
    let new_rot = ocs.transform_deg_angle(old_rot);
    let x_scale = ocs.transform_length(from_deg(old_rot), 1.0);
    let mut y_scale = ocs.transform_length(from_deg(old_rot + 90.0), 1.0);
    if !ocs.scale_uniform {
        let oblique = gfd(a, "oblique", 0.0)?;
        let vec = from_deg(old_rot + 90.0 - oblique);
        let new_oblique = new_rot + 90.0 - ocs.transform_direction(vec).angle_deg();
        y_scale = ocs.transform_length(vec, 1.0) * new_oblique.to_radians().cos() / oblique.to_radians().cos();
        sf(a, "oblique", new_oblique);
    }
    let width = gfd(a, "width", 1.0)?;
    sf(a, "width", width * (x_scale / y_scale));
    let height = gfd(a, "height", 2.5)?;
    sf(a, "height", height * y_scale);
    sf(a, "rotation", new_rot);
    if let Some(t) = gf(a, "thickness")? {
        sf(a, "thickness", ocs.transform_thickness(t));
    }
    sv(a, "extrusion", ocs.new_extrusion());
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
    let ocs = ocs_of(gvd(a, "extrusion", Z_AXIS)?, m)?;
    if !ocs.scale_uniform {
        return Err("NonUniformScalingError".into());
    }
    if !has(a, "insert") && !has(a, "text_midpoint") {
        return Err("DXFStructureError".into());
    }
    for k in ["text_midpoint", "defpoint5", "insert"] {
        if let Some(v) = gv(a, k)? {
            sv(a, k, ocs.transform_vertex(v));
        }
    }
    for k in ["text_rotation", "horizontal_direction", "angle"] {
        if let Some(v) = gf(a, k)? {
            sf(a, k, ocs.transform_deg_angle(v));
        }
    }
    for k in ["defpoint", "defpoint2", "defpoint3", "defpoint4"] {
        if let Some(v) = gv(a, k)? {
            sv(a, k, mt(m, v));
        }
    }
    sv(a, "extrusion", ocs.new_extrusion());
    if arc {
        for k in ["leader_point1", "leader_point2"] {
            if let Some(v) = gv(a, k)? {
                sv(a, k, mt(m, v));
            }
        }
    }
    Ok(())
}

fn tx_multileader(e: &mut Value, a: &mut Attribs, m: &Matrix44) -> Result<(), String> {
    // uniform scaling check via WCS-like rules
    let x = md(m, Vec3::from_xyz(1.0, 0.0, 0.0));
    let y = md(m, Vec3::from_xyz(0.0, 1.0, 0.0));
    let z = md(m, Vec3::from_xyz(0.0, 0.0, 1.0));
    let sx = x.magnitude();
    let sy = y.magnitude();
    let sz = z.magnitude();
    if sx == 0.0 || sy == 0.0 || sz == 0.0 { return Err("NonUniformScalingError".into()); }
    let ux = if sx > 0.0 { x * (1.0/sx) } else { return Err("NonUniformScalingError".into()); };
    let uy = if sy > 0.0 { y * (1.0/sy) } else { return Err("NonUniformScalingError".into()); };
    let uz = if sz > 0.0 { z * (1.0/sz) } else { return Err("NonUniformScalingError".into()); };
    let det = ux.cross(uy).dot(uz).abs();
    if det <= 1e-12 { return Err("NonUniformScalingError".into()); }
    let dot_xy = ux.dot(uy).abs();
    let dot_xz = ux.dot(uz).abs();
    let dot_yz = uy.dot(uz).abs();
    let close_xy = (sx - sy).abs() <= 1e-12 * sx.max(sy) && dot_xy <= 1e-9;
    let close_xyz = close_xy && (sx - sz).abs() <= 1e-12 * sx.max(sz) && dot_xz <= 1e-9 && dot_yz <= 1e-9;
    if !close_xy { return Err(NON_UNIFORM.into()); }
    let plane_x = e.get("context").and_then(|c| c.get("plane_x_axis")).and_then(parse_vec).unwrap_or(X_AXIS);
    let plane_y = e.get("context").and_then(|c| c.get("plane_y_axis")).and_then(parse_vec).unwrap_or(Y_AXIS);
    if plane_x.z.abs() > 1e-12 || plane_y.z.abs() > 1e-12 {
        if !close_xyz { return Err(NON_UNIFORM.into()); }
    }
    let scale = sx;

    if let Some(ctx) = e.get_mut("context").and_then(|v| v.as_object_mut()) {
        // context scalars
        for key in ["scale", "char_height", "arrow_head_size", "landing_gap_size"] {
            if let Some(v) = gf(ctx, key)? { sf(ctx, key, v * scale); }
        }
        if let Some(p) = ctx.get("base_point").and_then(parse_vec) { ctx.insert("base_point".into(), vec_json(mt(m, p))); }
        if let Some(p) = ctx.get("plane_origin").and_then(parse_vec) { ctx.insert("plane_origin".into(), vec_json(mt(m, p))); }
        let px = ctx.get("plane_x_axis").and_then(parse_vec).unwrap_or(X_AXIS);
        let py = ctx.get("plane_y_axis").and_then(parse_vec).unwrap_or(Y_AXIS);
        let npx = md(m, px);
        let npy = md(m, py);
        let npxn = npx.normalize(1.0);
        let npyn = npy.normalize(1.0);
        ctx.insert("plane_x_axis".into(), vec_json(npxn));
        ctx.insert("plane_y_axis".into(), vec_json(npyn));
        let zaxis = md(m, Z_AXIS).normalize(1.0);
        let plane_z = npxn.cross(npyn).normalize(1.0);
        let rev = if (zaxis.x + plane_z.x).abs() <= 1e-9 && (zaxis.y + plane_z.y).abs() <= 1e-9 && (zaxis.z + plane_z.z).abs() <= 1e-9 { 1_i64 } else { 0_i64 };
        ctx.insert("plane_normal_reversed".into(), json!(rev));

        // leaders
        if let Some(leaders) = ctx.get_mut("leaders").and_then(|v| v.as_array_mut()) {
            for leader in leaders.iter_mut() {
                let Some(lo) = leader.as_object_mut() else { continue; };
                if let Some(p) = lo.get("last_leader_point").and_then(parse_vec) { lo.insert("last_leader_point".into(), vec_json(mt(m, p))); }
                // breaks
                if let Some(br) = lo.get_mut("breaks").and_then(|v| v.as_array_mut()) {
                    for b in br.iter_mut() {
                        if let Some(p) = parse_vec(b) { *b = vec_json(mt(m, p)); }
                    }
                }
                // dogleg
                let dogleg_len = gf(lo, "dogleg_length")?.unwrap_or(1.0);
                let dogleg_vec = lo.get("dogleg_vector").and_then(parse_vec).unwrap_or(X_AXIS);
                let base = if dogleg_vec.magnitude() > 1e-12 { dogleg_vec.normalize(1.0) * dogleg_len } else { Vec3::from_xyz(dogleg_len, 0.0, 0.0) };
                let dog = md(m, base);
                let mag = dog.magnitude();
                let dv = if mag > 1e-12 { dog * (1.0/mag) } else { X_AXIS };
                lo.insert("dogleg_vector".into(), vec_json(dv));
                sf(lo, "dogleg_length", mag);
                if let Some(lines) = lo.get_mut("lines").and_then(|v| v.as_array_mut()) {
                    for line in lines.iter_mut() {
                        let Some(lno) = line.as_object_mut() else { continue; };
                        if let Some(verts) = lno.get_mut("vertices").and_then(|v| v.as_array_mut()) {
                            for vtx in verts.iter_mut() {
                                if let Some(p) = parse_vec(vtx) { *vtx = vec_json(mt(m, p)); }
                            }
                        }
                        if let Some(br) = lno.get_mut("breaks").and_then(|v| v.as_array_mut()) {
                            for b in br.iter_mut() {
                                if let Some(p) = parse_vec(b) { *b = vec_json(mt(m, p)); }
                                // index stays as is
                            }
                        }
                    }
                }
            }
        }

        // mtext
        if let Some(mtext) = ctx.get_mut("mtext").and_then(|v| v.as_object_mut()) {
            let ext = mtext.get("extrusion").and_then(parse_vec).unwrap_or(Z_AXIS);
            let ocs = Ocs::new(ext);
            // new extrusion
            let new_ext = md(m, ext);
            let new_ocs = Ocs::new(new_ext);
            // transform point in wcs
            if let Some(p) = mtext.get("insert").and_then(parse_vec) { mtext.insert("insert".into(), vec_json(mt(m, p))); }
            // text_direction
            if let Some(td) = mtext.get("text_direction").and_then(parse_vec) {
                let t = md(m, td);
                let mag = t.magnitude();
                if mag > 1e-12 { mtext.insert("text_direction".into(), vec_json(t * (1.0/mag))); }
                else { return Err("ValueError".into()); }
            }
            // rotation via OCS angle
            let rot = gf(mtext, "rotation")?.unwrap_or(0.0);
            // map angle through old OCS -> world -> new OCS
            let dir = ocs_to_wcs(&ocs, Vec3::from_xyz(rot.cos(), rot.sin(), 0.0)) - ocs_to_wcs(&ocs, Vec3::from_xyz(0.0,0.0,0.0));
            let tdir = md(m, dir);
            let n = new_ocs;
            let new_dir = wcs_to_ocs(&n, tdir);
            let new_rot = new_dir.y.atan2(new_dir.x);
            sf(mtext, "rotation", new_rot);
            mtext.insert("extrusion".into(), vec_json(new_ext.normalize(1.0)));
            // scaling
            if !(isclose(scale, 1.0) || scale.abs() <= 1e-12) {
                if let Some(v) = gf(mtext, "width")? { sf(mtext, "width", v * scale); }
                if let Some(v) = gf(mtext, "defined_height")? { sf(mtext, "defined_height", v * scale); }
                if let Some(v) = gf(mtext, "column_width")? { sf(mtext, "column_width", v * scale); }
                if let Some(v) = gf(mtext, "column_gutter_width")? { sf(mtext, "column_gutter_width", v * scale); }
                if let Some(sizes) = mtext.get_mut("column_sizes").and_then(|v| v.as_array_mut()) {
                    for s0 in sizes.iter_mut() {
                        if let Some(n) = s0.as_f64() { *s0 = json!(n * scale); }
                    }
                }
                if let Some(dc) = mtext.get("default_content").and_then(|v| v.as_str()) {
                    mtext.insert("default_content".into(), Value::String(dxf_tools::texthelp::scale_mtext_inline_commands(dc, scale)));
                }
            }
        }

        // block
        if let Some(block) = ctx.get_mut("block").and_then(|v| v.as_object_mut()) {
            let ext = block.get("extrusion").and_then(parse_vec).unwrap_or(Z_AXIS);
            let ocs = Ocs::new(ext);
            let new_ext = md(m, ext);
            let new_ocs = Ocs::new(new_ext);
            block.insert("extrusion".into(), vec_json(new_ext.normalize(1.0)));
            if let Some(p) = block.get("insert").and_then(parse_vec) { block.insert("insert".into(), vec_json(mt(m, p))); }
            // scale vector
            let sv = block.get("scale").and_then(parse_vec).unwrap_or(Vec3::from_xyz(1.0,1.0,1.0));
            let sz = {
                // transform thickness
                let t = md(m, Vec3::from_xyz(0.0,0.0,sv.z));
                t.magnitude() * if t.dot(new_ext) < 0.0 { -1.0 } else { 1.0 }
            };
            block.insert("scale".into(), json!([sv.x * scale, sv.y * scale, sz]));
            // rotation
            let rot = gf(block, "rotation")?.unwrap_or(0.0);
            let dir = ocs_to_wcs(&ocs, Vec3::from_xyz(rot.cos(), rot.sin(), 0.0)) - ocs_to_wcs(&ocs, Vec3::from_xyz(0.0,0.0,0.0));
            let tdir = md(m, dir);
            let new_dir = wcs_to_ocs(&new_ocs, tdir);
            sf(block, "rotation", new_dir.y.atan2(new_dir.x));
        }
    }

    // copy redundant attrs from context
    if let Some(ctx) = e.get("context").and_then(|v| v.as_object()) {
        if let Some(v) = gf(ctx, "arrow_head_size")? { sf(a, "arrow_head_size", v); }
        if let Some(v) = gf(ctx, "scale")? { sf(a, "scale", v); }
        if let Some(block) = ctx.get("block").and_then(|v| v.as_object()) {
            if let Some(v) = gf(block, "rotation")? { sf(a, "block_rotation", v); }
            if let Some(v) = block.get("scale") { a.insert("block_scale_vector".into(), v.clone()); }
        }
    }
    // dogleg_length
    if let Some(dl) = gf(a, "dogleg_length")? { sf(a, "dogleg_length", dl * scale); }

    if let Some(obj) = e.as_object_mut() { obj.remove("proxy_graphic"); }
    Ok(())
}

fn ocs_to_wcs(ocs: &Ocs, p: Vec3) -> Vec3 {
    ocs.to_wcs(p)
}
fn wcs_to_ocs(ocs: &Ocs, p: Vec3) -> Vec3 {
    ocs.from_wcs(p)
}
pub fn tx_shape(a: &mut Attribs, m: &Matrix44) -> Result<(), String> {
    let insert = gvd(a, "insert", Vec3::new())?;
    sv(a, "insert", mt(m, insert));
    let ocs = ocs_of(gvd(a, "extrusion", Z_AXIS)?, m)?;
    let rot = gfd(a, "rotation", 0.0)?;
    let size = gfd(a, "size", 1.0)?;
    let xs = gfd(a, "xscale", 1.0)?;
    let oblique = gfd(a, "oblique", 0.0)?;
    let vrot = from_deg(rot);
    let vrot90 = from_deg(rot + 90.0);
    let xt = ocs.transform_direction(vrot);
    let yt = ocs.transform_direction(vrot90);
    let x_axis = (xt.x, xt.y);
    let y_axis = (yt.x, yt.y);
    let width_factor = dxf_math::Vec2 { x: x_axis.0, y: x_axis.1 }.magnitude();
    if width_factor == 0.0 {
        return Err("ZeroDivisionError".into());
    }
    let det = x_axis.0 * y_axis.1 - x_axis.1 * y_axis.0;
    let height_factor = det / width_factor;
    if height_factor == 0.0 {
        return Err("ZeroDivisionError".into());
    }
    if !ocs.scale_uniform {
        let slant = ocs.transform_deg_angle(rot + 90.0 - oblique);
        let x_angle = x_axis.1.atan2(x_axis.0).to_degrees();
        let new_oblique = x_angle + 90.0 - slant;
        sf(a, "oblique", dxf_math::remainder(new_oblique, 360.0).map_err(|e| e.name().to_string())?);
    }
    sf(a, "rotation", x_axis.1.atan2(x_axis.0).to_degrees());
    sf(a, "size", size * height_factor);
    sf(a, "xscale", xs * (width_factor / height_factor));
    if let Some(t) = gf(a, "thickness")? {
        sf(a, "thickness", ocs.transform_thickness(t));
    }
    sv(a, "extrusion", ocs.new_extrusion());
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
    let ocs = ocs_of(gvd(a, "extrusion", Z_AXIS)?, m)?;
    let elevation = gvd(a, "elevation", Vec3::new())?.z;
    let mut paths = e["paths"].as_array().cloned().unwrap_or_default();
    if !ocs.scale_uniform {
        for p in paths.iter_mut() {
            if p["type"].as_str() != Some("polyline") {
                continue;
            }
            let has_bulge = p["vertices"]
                .as_array()
                .map(|vs| vs.iter().any(|v| v.get(2).and_then(|b| b.as_f64()).unwrap_or(0.0) != 0.0))
                .unwrap_or(false);
            if has_bulge {
                *p = crate::ops::polyline_to_edges(p)?;
            }
        }
        for p in paths.iter_mut().filter(|p| p["type"].as_str() == Some("edge")) {
            for edge in p["edges"].as_array_mut().ok_or("TypeError")? {
                if let Some(o) = edge.as_object_mut() {
                    o.remove("tuple");
                }
                if edge["type"].as_str() == Some("arc") {
                    arc_to_ellipse(edge)?;
                }
            }
        }
    }
    for p in paths.iter_mut() {
        if p["type"].as_str() == Some("polyline") {
            let vs = p["vertices"].as_array().cloned().unwrap_or_default();
            let mut out = Vec::new();
            for v in &vs {
                let arr = v.as_array().ok_or("TypeError")?;
                let (x, y) = v2(v)?;
                let bulge = arr.get(2).cloned().unwrap_or(json!(0.0));
                if bulge.as_f64().unwrap_or(0.0) != 0.0 && !ocs.scale_uniform {
                    return Err(NON_UNIFORM.into());
                }
                let t = ocs.transform_vertex(Vec3::from_xyz(x, y, elevation));
                out.push(json!([t.x, t.y, bulge]));
            }
            if !vs.is_empty() {
                p["vertices"] = Value::Array(out);
            }
        } else {
            for edge in p["edges"].as_array_mut().ok_or("TypeError")? {
                tx_edge(edge, &ocs, elevation)?;
            }
        }
    }
    e["paths"] = Value::Array(paths);
    let el = ocs.transform_vertex(Vec3::from_xyz(0.0, 0.0, elevation));
    sv(a, "elevation", Vec3::from_xyz(0.0, 0.0, el.z));
    sv(a, "extrusion", ocs.new_extrusion());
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

// ---------------------------------------------------------------------
// dispatch
// ---------------------------------------------------------------------

pub fn transform_entity(e: &mut Value, m: &Matrix44) -> Result<(), String> {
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
        "HATCH" => tx_hatch(e, &mut a, m)?,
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
        "MULTILEADER" | "MLEADER" => tx_multileader(e, &mut a, m)?,
        _ => return Err("NotImplementedError".into()),
    }
    e["attribs"] = Value::Object(a);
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

fn transform_virtual_parts(parts: &mut [Value], m: &Matrix44) -> Result<(), String> {
    for p in parts.iter_mut() {
        let mut c = p.clone();
        match transform_entity(&mut c, m) {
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
) -> Result<(), String> {
    let ty = type_of(&ent);
    let mut c = ent.clone();
    let err = match transform_entity(&mut c, m) {
        Ok(()) => {
            if ty == "DIMENSION" || ty == "ARC_DIMENSION" || ty == "LARGE_RADIAL_DIMENSION" {
                if c.get("virtual_entities").and_then(|v| v.as_array()).is_some() {
                    if let Some(parts) = c.get_mut("virtual_entities").and_then(|v| v.as_array_mut()) {
                        transform_virtual_parts(parts, m)?;
                    }
                } else {
                    let mut parts = parts_of(&ent)?;
                    if !parts.is_empty() {
                        transform_virtual_parts(&mut parts, m)?;
                        c["virtual_entities"] = Value::Array(parts);
                    }
                }
                if let Some(a) = c.get_mut("attribs").and_then(|v| v.as_object_mut()) {
                    a.remove("geometry");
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
                    transform_into(p, m, blocks, skipped, out, &mut *parts_of)?;
                }
            }
            "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" | "MULTILEADER" | "MLEADER" => {
                let parts = parts_of(&ent)?;
                for p in parts {
                    transform_into(p, m, blocks, skipped, out, &mut *parts_of)?;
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
                for p in virtual_block_ref(&s, blocks, skipped, &mut *parts_of)? {
                    transform_into(p, m, blocks, skipped, out, &mut *parts_of)?;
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
    if ty == "DIMENSION" || ty == "ARC_DIMENSION" {
        let a = ent.get("attribs").and_then(|v| v.as_object());
        let has_insert = a.and_then(|m| m.get("insert")).is_some_and(|v| !v.is_null());
        let has_text_midpoint = a
            .and_then(|m| m.get("text_midpoint"))
            .is_some_and(|v| !v.is_null());
        if !has_insert && !has_text_midpoint {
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
        transform_into(copy, &m, blocks, skipped, &mut out, &mut *parts_of)?;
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
    let mut skipped = Vec::new();
    let entities = virtual_block_ref(&case["insert"], &case["blocks"], &mut skipped, &mut *parts_of)?;
    Ok((entities, skipped))
}

pub fn explode_block_ref_values(case: &Value, parts_of: PartsOf<'_>) -> Result<(Vec<Value>, Vec<Value>), String> {
    let ins = &case["insert"];
    let a = ins["attribs"].as_object().cloned().unwrap_or_default();
    let mcount = (if gfd(&a, "row_spacing", 0.0)?.abs() > 1e-9 { gfd(&a, "row_count", 1.0)? } else { 1.0 })
        * (if gfd(&a, "column_spacing", 0.0)?.abs() > 1e-9 { gfd(&a, "column_count", 1.0)? } else { 1.0 });
    let singles = if mcount > 1.0 { multi_insert(ins)? } else { vec![ins.clone()] };
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for s in &singles {
        out.extend(virtual_block_ref(s, &case["blocks"], &mut skipped, &mut *parts_of)?);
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
