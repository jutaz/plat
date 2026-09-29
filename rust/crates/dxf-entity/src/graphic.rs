//! Graphic-entity transforms shared by LINE/CIRCLE/etc., mirroring
//! `src/ezdxf/math/transformtools.py` and the per-entity `transform` /
//! `translate` methods (`src/ezdxf/entities/line.py`).
//!
//! Only the pieces `test_200_line.py` exercises: point transform,
//! `transform_thickness_and_extrusion_without_ocs`, and LINE translate.

use dxf_math::{Matrix44, Vec3};

/// Mirrors `sign()` in `construct2d.py`: -1 only for negative, else +1.
pub fn sign(f: f64) -> f64 {
    if f < 0.0 {
        -1.0
    } else {
        1.0
    }
}

/// A triple of namespace values the LINE transform reads and writes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineState {
    pub start: Vec3,
    pub end: Vec3,
    /// `None` mirrors a missing attribute (`hasattr` false, defaults apply
    /// on read but nothing is written back unless the oracle writes).
    pub thickness: Option<f64>,
    pub extrusion: Option<Vec3>,
}

/// Mirrors `transform_thickness_and_extrusion_without_ocs`.
pub fn transform_thickness_and_extrusion(
    thickness: Option<f64>,
    extrusion: Option<Vec3>,
    m: &Matrix44,
) -> (Option<f64>, Vec3) {
    // Z_AXIS default reads, but `is_null` (abs <= 1e-12 per axis) resets.
    let mut extrusion = extrusion.unwrap_or(Vec3::from_xyz(0.0, 0.0, 1.0));
    if extrusion.x.abs() <= 1e-12 && extrusion.y.abs() <= 1e-12 && extrusion.z.abs() <= 1e-12 {
        extrusion = Vec3::from_xyz(0.0, 0.0, 1.0);
    }
    let new_thickness = match thickness {
        Some(t) if t != 0.0 => {
            let dir = m.transform_direction(extrusion.x * t, extrusion.y * t, extrusion.z * t);
            let mag = Vec3::from_xyz(dir[0], dir[1], dir[2]).magnitude();
            Some(mag * sign(t))
        }
        // Thickness 0 (or missing) is never written back by the oracle.
        _ => thickness,
    };
    let dir = m.transform_direction(extrusion.x, extrusion.y, extrusion.z);
    let new_extrusion = Vec3::from_xyz(dir[0], dir[1], dir[2]).normalize(1.0);
    let new_extrusion = if new_extrusion.x.is_finite()
        && new_extrusion.y.is_finite()
        && new_extrusion.z.is_finite()
    {
        new_extrusion
    } else {
        // ZeroDivisionError path mirrors to Z_AXIS.
        Vec3::from_xyz(0.0, 0.0, 1.0)
    };
    (new_thickness, new_extrusion)
}

/// Mirrors `Line.transform(m)`: endpoints through the matrix, then
/// thickness/extrusion handling. Always writes extrusion back.
pub fn transform_line(state: LineState, m: &Matrix44) -> LineState {
    let s = m.transform(state.start.x, state.start.y, state.start.z);
    let e = m.transform(state.end.x, state.end.y, state.end.z);
    let (thickness, extrusion) = transform_thickness_and_extrusion(state.thickness, state.extrusion, m);
    LineState {
        start: Vec3::from_xyz(s[0], s[1], s[2]),
        end: Vec3::from_xyz(e[0], e[1], e[2]),
        thickness,
        extrusion: Some(extrusion),
    }
}

/// Mirrors `Line.translate(dx, dy, dz)`: plain endpoint addition.
pub fn translate_line(state: LineState, dx: f64, dy: f64, dz: f64) -> LineState {
    let d = Vec3::from_xyz(dx, dy, dz);
    LineState {
        start: state.start + d,
        end: state.end + d,
        thickness: state.thickness,
        extrusion: state.extrusion,
    }
}

fn tuple(v: Vec3) -> serde_json::Value {
    serde_json::json!([v.x, v.y, v.z])
}

pub fn state_json(state: &LineState) -> serde_json::Value {
    serde_json::json!({
        "start": tuple(state.start),
        "end": tuple(state.end),
        "thickness": state.thickness,
        "extrusion": state.extrusion.map(tuple),
    })
}

/// POINT state: location + optional thickness/extrusion like LINE.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointState {
    pub location: Vec3,
    pub thickness: Option<f64>,
    pub extrusion: Option<Vec3>,
}

/// Mirrors `Point.transform(m)`: location through the matrix, then the
/// shared thickness/extrusion handling. Always writes extrusion back.
pub fn transform_point(state: PointState, m: &Matrix44) -> PointState {
    let loc = m.transform(state.location.x, state.location.y, state.location.z);
    let (thickness, extrusion) =
        transform_thickness_and_extrusion(state.thickness, state.extrusion, m);
    PointState {
        location: Vec3::from_xyz(loc[0], loc[1], loc[2]),
        thickness,
        extrusion: Some(extrusion),
    }
}

/// Mirrors `Point.translate(dx, dy, dz)`: plain location addition,
/// extrusion/thickness untouched.
pub fn translate_point(state: PointState, dx: f64, dy: f64, dz: f64) -> PointState {
    let d = Vec3::from_xyz(dx, dy, dz);
    PointState {
        location: state.location + d,
        thickness: state.thickness,
        extrusion: state.extrusion,
    }
}

pub fn point_state_json(state: &PointState) -> serde_json::Value {
    serde_json::json!({
        "location": tuple(state.location),
        "thickness": state.thickness,
        "extrusion": state.extrusion.map(tuple),
    })
}

/// ARC/CIRCLE state for the uniform OCS-circle transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArcState {
    pub center: Vec3,
    pub radius: f64,
    pub extrusion: Vec3,
    pub thickness: Option<f64>,
    pub start_angle: f64,
    pub end_angle: f64,
}

/// Mirrors `Circle._transform(OCSTransform(extrusion, m))`: uniform-scale
/// check, center/radius/thickness remap, else `NonUniformScalingError`.
/// Angles are NOT remapped here; ARC adds them via `transform_arc`.
pub fn transform_circle(
    center: Vec3,
    radius: f64,
    extrusion: Vec3,
    thickness: Option<f64>,
    m: &Matrix44,
) -> Result<(Vec3, f64, Vec3, Option<f64>), String> {
    use dxf_math::Ocs;
    let ocs = Ocs::new(extrusion);
    let x_axis = {
        let w = m.transform_direction(ocs.ux().x, ocs.ux().y, ocs.ux().z);
        Vec3::from_xyz(w[0], w[1], w[2])
    };
    let y_axis = {
        let w = m.transform_direction(ocs.uy().x, ocs.uy().y, ocs.uy().z);
        Vec3::from_xyz(w[0], w[1], w[2])
    };
    if (x_axis.magnitude_square() - y_axis.magnitude_square()).abs() > 1e-9 {
        return Err("NonUniformScalingError".to_string());
    }
    let cross = x_axis.cross(y_axis);
    let new_extrusion = cross.normalize(1.0);
    if !new_extrusion.x.is_finite() {
        return Err("NonUniformScalingError".to_string());
    }
    let new_ocs = Ocs::new(new_extrusion);
    let wcs = ocs.to_wcs(center);
    let t = m.transform(wcs.x, wcs.y, wcs.z);
    let new_center = new_ocs.from_wcs(Vec3::from_xyz(t[0], t[1], t[2]));
    let rv = ocs.to_wcs(Vec3::from_xyz(radius, 0.0, 0.0));
    let tr = m.transform_direction(rv.x, rv.y, rv.z);
    let new_radius = Vec3::from_xyz(tr[0], tr[1], tr[2]).magnitude();
    let new_thickness = thickness.map(|th| {
        let tv = ocs.to_wcs(Vec3::from_xyz(0.0, 0.0, th));
        let tw = m.transform_direction(tv.x, tv.y, tv.z);
        new_ocs.from_wcs(Vec3::from_xyz(tw[0], tw[1], tw[2])).z
    });
    Ok((new_center, new_radius, new_extrusion, new_thickness))
}

/// Mirrors `Arc.transform(m)`: circle remap plus ccw angle remap, skipped
/// for full-circle spans.
pub fn transform_arc(state: ArcState, m: &Matrix44) -> Result<ArcState, String> {
    use dxf_math::ocs::arc_angle_span_deg;
    use dxf_math::Ocs;
    let (center, radius, extrusion, thickness) =
        transform_circle(state.center, state.radius, state.extrusion, state.thickness, m)?;
    let (start_angle, end_angle) = if arc_angle_span_deg(state.start_angle, state.end_angle) == 360.0 {
        (state.start_angle, state.end_angle)
    } else {
        let ocs = Ocs::new(state.extrusion);
        let new_ocs = Ocs::new(extrusion);
        transform_ccw_arc_angles_deg(&ocs, &new_ocs, m, state.start_angle, state.end_angle)
    };
    Ok(ArcState {
        center,
        radius,
        extrusion,
        thickness,
        start_angle,
        end_angle,
    })
}

fn transform_angle(ocs: &dxf_math::Ocs, new_ocs: &dxf_math::Ocs, m: &Matrix44, angle_deg: f64) -> f64 {
    let dir = Vec3::from_deg_angle(angle_deg, 1.0);
    let wcs = ocs.to_wcs(dir);
    let t = m.transform_direction(wcs.x, wcs.y, wcs.z);
    let back = new_ocs.from_wcs(Vec3::from_xyz(t[0], t[1], t[2]));
    back.y.atan2(back.x).to_degrees()
}

/// Mirrors `OCSTransform.transform_ccw_arc_angles_deg`.
pub fn transform_ccw_arc_angles_deg(
    ocs: &dxf_math::Ocs,
    new_ocs: &dxf_math::Ocs,
    m: &Matrix44,
    start: f64,
    end: f64,
) -> (f64, f64) {
    use dxf_math::ocs::arc_angle_span_rad;
    const TAU: f64 = std::f64::consts::TAU;
    const PI: f64 = std::f64::consts::PI;
    let to_rad = |d: f64| d.to_radians();
    let old_span = arc_angle_span_rad(to_rad(start), to_rad(end));
    let new_start = transform_angle(ocs, new_ocs, m, start);
    let new_end = transform_angle(ocs, new_ocs, m, end);
    let close = |a: f64, b: f64, rel: f64| (a - b).abs() <= f64::max(a.abs(), b.abs()) * rel;
    if close(old_span, PI, 1e-9) {
        // Probe with +1 rad like the oracle (`start + 1.0` in radians,
        // converted back to degrees for transform_angle).
        let probe = transform_angle(ocs, new_ocs, m, (to_rad(start) + 1.0).to_degrees());
        let new_span = arc_angle_span_rad(to_rad(new_start), to_rad(probe));
        if close(old_span, new_span, 1e-8) {
            return (new_start, new_end);
        } else {
            return (new_end, new_start);
        }
    } else if close(old_span, TAU, 1e-9) {
        return (new_start, new_start + 360.0);
    }
    let new_span = arc_angle_span_rad(to_rad(new_start), to_rad(new_end));
    if close(old_span, new_span, 1e-8) {
        (new_start, new_end)
    } else {
        (new_end, new_start)
    }
}

pub fn arc_state_json(state: &ArcState) -> serde_json::Value {
    serde_json::json!({
        "center": tuple(state.center),
        "radius": state.radius,
        "start_angle": state.start_angle,
        "end_angle": state.end_angle,
        "extrusion": tuple(state.extrusion),
        "thickness": state.thickness,
    })
}

/// ELLIPSE state for the construction transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EllipseState {
    pub center: Vec3,
    pub major_axis: Vec3,
    pub extrusion: Vec3,
    pub ratio: f64,
    pub start_param: f64,
    pub end_param: f64,
}

/// Mirrors `Ellipse.transform(m)` via the construction tool.
pub fn transform_ellipse_state(state: EllipseState, m: &Matrix44) -> EllipseState {
    use dxf_math::ellipse::{transform_ellipse, ConstructionEllipse};
    let out = transform_ellipse(
        &ConstructionEllipse {
            center: state.center,
            major_axis: state.major_axis,
            extrusion: state.extrusion,
            ratio: state.ratio,
            start_param: state.start_param,
            end_param: state.end_param,
        },
        m,
    );
    EllipseState {
        center: out.center,
        major_axis: out.major_axis,
        extrusion: out.extrusion,
        ratio: out.ratio,
        start_param: out.start_param,
        end_param: out.end_param,
    }
}

pub fn ellipse_state_json(state: &EllipseState) -> serde_json::Value {
    serde_json::json!({
        "center": tuple(state.center),
        "major_axis": tuple(state.major_axis),
        "extrusion": tuple(state.extrusion),
        "ratio": state.ratio,
        "start_param": state.start_param,
        "end_param": state.end_param,
    })
}

/// TEXT state for transform/translate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextState {
    pub insert: Vec3,
    pub align_point: Option<Vec3>,
    pub rotation: f64,
    pub oblique: f64,
    pub width: f64,
    pub height: f64,
    pub extrusion: Vec3,
    pub thickness: Option<f64>,
}

/// Mirrors `Text.transform(m)`: defaulted align_point, OCS vertex remap,
/// rotation/oblique/width/height rescale, thickness + extrusion update.
pub fn transform_text(state: TextState, m: &Matrix44) -> TextState {
    use dxf_math::OcsTransform;
    let align = state.align_point.unwrap_or(state.insert);
    let ocs = OcsTransform::new(dxf_math::Ocs::new(state.extrusion), m);
    let insert = ocs.transform_vertex(state.insert);
    let align_point = Some(ocs.transform_vertex(align));
    let old_rotation = state.rotation;
    let new_rotation = ocs.transform_deg_angle(old_rotation);
    let x_scale = ocs.transform_length(Vec3::from_deg_angle(old_rotation, 1.0), 1.0);
    let y_scale = ocs.transform_length(Vec3::from_deg_angle(old_rotation + 90.0, 1.0), 1.0);
    let (mut oblique, mut width, mut height) = (state.oblique, state.width, state.height);
    if !ocs.scale_uniform {
        let oblique_vec = Vec3::from_deg_angle(old_rotation + 90.0 - state.oblique, 1.0);
        let new_oblique = new_rotation + 90.0 - ocs.transform_direction(oblique_vec).angle_deg();
        oblique = new_oblique;
        height *= y_scale * new_oblique.to_radians().cos();
        width *= x_scale / y_scale;
    } else {
        width *= x_scale / y_scale;
        height *= y_scale;
    }
    let thickness = state.thickness.map(|t| ocs.transform_thickness(t));
    TextState {
        insert,
        align_point,
        rotation: new_rotation,
        oblique,
        width,
        height,
        extrusion: ocs.new_extrusion(),
        thickness,
    }
}

/// Mirrors `Text.translate(dx, dy, dz)` in OCS space.
pub fn translate_text(state: TextState, dx: f64, dy: f64, dz: f64) -> TextState {
    let ocs = dxf_math::Ocs::new(state.extrusion);
    let vec = Vec3::from_xyz(dx, dy, dz);
    let shift = |p: Vec3| {
        let w = ocs.to_wcs(p);
        ocs.from_wcs(Vec3::from_xyz(w.x + vec.x, w.y + vec.y, w.z + vec.z))
    };
    TextState {
        insert: shift(state.insert),
        align_point: state.align_point.map(shift),
        ..state
    }
}

pub fn text_state_json(state: &TextState) -> serde_json::Value {
    serde_json::json!({
        "insert": tuple(state.insert),
        "align_point": state.align_point.map(tuple),
        "rotation": state.rotation,
        "oblique": state.oblique,
        "width": state.width,
        "height": state.height,
        "extrusion": tuple(state.extrusion),
        "thickness": state.thickness,
    })
}

/// SOLID/TRACE/3DFACE state: four vertices + shared extrusion/thickness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolidState {
    pub vtx: [Vec3; 4],
    /// `None` per vertex mirrors a missing attribute (defaults apply on
    /// read, but the oracle only writes back what it computes).
    pub present: [bool; 4],
    pub thickness: Option<f64>,
    pub extrusion: Option<Vec3>,
}

/// Mirrors `Solid.transform` / `Face3d.transform`: OCS vertex remap plus
/// the shared thickness/extrusion handling. Always writes extrusion back.
pub fn transform_solid(state: SolidState, m: &Matrix44) -> SolidState {
    use dxf_math::OcsTransform;
    let extrusion = state.extrusion.unwrap_or(Vec3::from_xyz(0.0, 0.0, 1.0));
    let ocs = OcsTransform::new(dxf_math::Ocs::new(extrusion), m);
    let mut vtx = state.vtx;
    for i in 0..4 {
        if state.present[i] {
            vtx[i] = ocs.transform_vertex(state.vtx[i]);
        }
    }
    let (thickness, new_extrusion) =
        transform_thickness_and_extrusion(state.thickness, state.extrusion, m);
    SolidState {
        vtx,
        present: state.present,
        thickness,
        extrusion: Some(new_extrusion),
    }
}

/// Mirrors `Solid.translate` / `Face3d.translate`: plain vertex addition.
pub fn translate_solid(state: SolidState, dx: f64, dy: f64, dz: f64) -> SolidState {
    let d = Vec3::from_xyz(dx, dy, dz);
    let mut vtx = state.vtx;
    for i in 0..4 {
        if state.present[i] {
            vtx[i] = vtx[i] + d;
        }
    }
    state.with_vtx(vtx)
}

impl SolidState {
    fn with_vtx(mut self, vtx: [Vec3; 4]) -> Self {
        self.vtx = vtx;
        self
    }
}

pub fn solid_state_json(state: &SolidState) -> serde_json::Value {
    serde_json::json!({
        "vtx0": tuple(state.vtx[0]),
        "vtx1": tuple(state.vtx[1]),
        "vtx2": tuple(state.vtx[2]),
        "vtx3": state.present[3].then(|| tuple(state.vtx[3])),
        "thickness": state.thickness,
        "extrusion": state.extrusion.map(tuple),
    })
}

/// Mirrors `Solid.vertices(close)`: order 0,1,3,2 with triangle collapse
/// when vtx3 is missing or equals vtx2; `close` appends the first vertex.
pub fn solid_vertices(state: &SolidState, close: bool) -> Vec<Vec3> {
    let indexed = [0, 1, 3, 2];
    let mut out: Vec<Vec3> = indexed
        .iter()
        .filter(|&&i| state.present[i])
        .map(|&i| state.vtx[i])
        .collect();
    // Triangle collapse: drop vtx3 when it duplicates vtx2.
    if out.len() == 4 && out[2] == out[3] {
        out.pop();
    }
    if close && !out.is_empty() {
        let first = out[0];
        out.push(first);
    }
    out
}

/// Mirrors `elevation_to_z_axis(dxf, names)`: folds group-38 elevation into
/// the z-axis of the named vertices and reports whether elevation was set.
pub fn elevation_to_z_axis(z: &mut [f64; 4], present: [bool; 4], elevation: Option<f64>) -> bool {
    match elevation {
        Some(e) if e != 0.0 => {
            for i in 0..4 {
                if present[i] && z[i] == 0.0 {
                    z[i] = e;
                }
            }
            true
        }
        _ => false,
    }
}

/// INSERT state: placement plus per-axis scale factors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InsertState {
    pub insert: Vec3,
    pub scale: [f64; 3],
    pub rotation: f64,
    pub extrusion: Vec3,
}

/// Mirrors `InsertCoordinateSystem.transform(m)`: source OCS axes through
/// the matrix, per-axis scale from the axis magnitudes, orthogonality
/// check (tol 1e-9) with `InsertTransformationError`, y-axis reflection
/// sign, and the old-to-new OCS remap of insert + rotation.
///
/// The new OCS is built from the normalized transformed extrusion exactly
/// like the oracle (`OCS(uz)`), not from the cross-product path.
pub fn transform_insert(state: InsertState, m: &Matrix44) -> Result<InsertState, String> {
    use dxf_math::{Ocs, OcsTransform};
    const TOL: f64 = 1e-9;
    let ocs = Ocs::new(state.extrusion);
    let axis = |v: Vec3| {
        let t = m.transform_direction(v.x, v.y, v.z);
        Vec3::from_xyz(t[0], t[1], t[2])
    };
    let (ux, uy, uz) = (axis(ocs.ux()), axis(ocs.uy()), axis(ocs.uz()));
    let scale = [
        ux.magnitude() * state.scale[0],
        uy.magnitude() * state.scale[1],
        uz.magnitude() * state.scale[2],
    ];
    let (ux, uy, uz) = (
        ux.normalize(1.0),
        uy.normalize(1.0),
        uz.normalize(1.0),
    );
    if ux.dot(uz).abs() > TOL || ux.dot(uy).abs() > TOL || uz.dot(uy).abs() > TOL {
        return Err("InsertTransformationError".to_string());
    }
    let mut y_scale = scale[1];
    let expected_uy = uz.cross(ux);
    if !expected_uy.isclose(uy, TOL, TOL) {
        y_scale = -y_scale;
    }
    let ocs_t = OcsTransform {
        old_ocs: ocs,
        new_ocs: Ocs::new(uz),
        m: *m,
        scale_uniform: true,
    };
    Ok(InsertState {
        insert: ocs_t.transform_vertex(state.insert),
        scale: [scale[0], y_scale, scale[2]],
        rotation: ocs_t.transform_deg_angle(state.rotation),
        extrusion: uz,
    })
}

/// Mirrors `Insert.translate(dx, dy, dz)` in OCS space.
pub fn translate_insert(state: InsertState, dx: f64, dy: f64, dz: f64) -> InsertState {
    let ocs = dxf_math::Ocs::new(state.extrusion);
    let w = ocs.to_wcs(state.insert);
    let shifted = ocs.from_wcs(Vec3::from_xyz(w.x + dx, w.y + dy, w.z + dz));
    InsertState { insert: shifted, ..state }
}

pub fn insert_state_json(state: &InsertState) -> serde_json::Value {
    serde_json::json!({
        "insert": tuple(state.insert),
        "xscale": state.scale[0],
        "yscale": state.scale[1],
        "zscale": state.scale[2],
        "rotation": state.rotation,
        "extrusion": tuple(state.extrusion),
    })
}

/// MTEXT content helpers + direction-based transform state.
#[derive(Debug, Clone, PartialEq)]
pub struct MTextState {
    pub insert: Vec3,
    pub char_height: f64,
    pub width: Option<f64>,
    pub text_direction: Option<Vec3>,
    pub rotation: Option<f64>,
    pub extrusion: Vec3,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MTextTransform {
    pub insert: Vec3,
    pub char_height: f64,
    pub width: Option<f64>,
    pub text_direction: Vec3,
    pub extrusion: Vec3,
    pub content: String,
}

/// Mirrors `MText.load_mtext_content`: group-3 chunks precede the group-1
/// tail; the joined content is stored escaped (load path re-escapes).
pub fn mtext_content_from_tags(items: &[dxf_codec::text::CompiledItem]) -> String {
    use dxf_codec::tag::TagValue;
    use dxf_codec::text::CompiledItem;
    let mut parts: Vec<String> = Vec::new();
    let mut tail = String::new();
    for item in items {
        if let CompiledItem::Tag(t) = item {
            let s = match &t.value {
                TagValue::Str(s) => s.clone(),
                v => v.to_json().as_str().unwrap_or("").to_string(),
            };
            match t.code {
                1 => tail = s,
                3 => parts.push(s),
                _ => {}
            }
        }
    }
    parts.push(tail);
    escape_mtext_content(&parts.concat())
}

/// Mirrors the fresh-entity content setter: raw input stored as-is.
pub fn unescape_mtext_content(s: &str) -> String {
    s.to_string()
}

/// Mirrors the load path: stored text has DXF line endings escaped.
pub fn escape_mtext_content(s: &str) -> String {
    s.replace('\r', "").replace('\n', "\\P")
}

/// Mirrors `export_mtext_content`: escape, split into 250-char chunks
/// (never splitting after a '^'), leading chunks as (3, ...) and the
/// last as (1, ...).
pub fn mtext_content_to_tags(content: &str) -> Vec<serde_json::Value> {
    let escaped = content.replace('\n', "\\P");
    let chars: Vec<char> = escaped.chars().collect();
    let mut chunks: Vec<String> = Vec::new();
    let mut pos = 0;
    while pos < chars.len() {
        let mut end = (pos + 250).min(chars.len());
        if end < chars.len() && chars[end - 1] == '^' {
            end -= 1;
        }
        chunks.push(chars[pos..end].iter().collect());
        pos = end;
    }
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    let last = chunks.len() - 1;
    chunks
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if i == last {
                serde_json::json!(["tag", 1, c])
            } else {
                serde_json::json!(["tag", 3, c])
            }
        })
        .collect()
}

/// Mirrors `MText.get_rotation`: text_direction angle wins, else stored
/// rotation, else 0.
pub fn mtext_rotation_deg(direction: Option<Vec3>, rotation: Option<f64>) -> f64 {
    match direction {
        Some(d) => d.y.atan2(d.x).to_degrees(),
        None => rotation.unwrap_or(0.0),
    }
}

/// Mirrors `MText.transform(m)` without columns: rotation folds into
/// text_direction, char height remaps through the OCS vertical, width
/// scales along the old direction, insert/extrusion update.
pub fn transform_mtext(
    state: MTextState,
    content: String,
    m: &Matrix44,
) -> Result<MTextTransform, String> {
    use dxf_math::ocs::transform_extrusion;
    // convert_rotation_to_text_direction: rotation folds into direction
    // when no explicit text_direction is stored.
    let old_dir = match state.text_direction {
        Some(d) => d,
        None => {
            let ocs = dxf_math::Ocs::new(state.extrusion);
            let deg = state.rotation.unwrap_or(0.0);
            ocs.to_wcs(Vec3::from_deg_angle(deg, 1.0))
        }
    };
    let (new_extrusion, _) = transform_extrusion(state.extrusion, m);
    let t = m.transform_direction(old_dir.x, old_dir.y, old_dir.z);
    let new_dir = Vec3::from_xyz(t[0], t[1], t[2]);
    // Vertical = extrusion x direction; char height along it.
    let vert = |e: Vec3, d: Vec3| e.cross(d);
    let old_vert = vert(state.extrusion, old_dir).normalize(state.char_height);
    let ht = m.transform_direction(old_vert.x, old_vert.y, old_vert.z);
    let new_vert = Vec3::from_xyz(ht[0], ht[1], ht[2]);
    let oblique = angle_between(new_dir, new_vert);
    let new_height = new_vert.magnitude() * oblique.sin();
    let new_content = if (state.char_height - new_height).abs() > 1e-12
        && state.char_height.abs() > 1e-12
    {
        scale_mtext_content(&content, new_height / state.char_height)
    } else {
        content
    };
    let new_width = state.width.map(|w| {
        let n = old_dir.normalize(1.0);
        let wv = Vec3::from_xyz(n.x * w, n.y * w, n.z * w);
        let wt = m.transform_direction(wv.x, wv.y, wv.z);
        Vec3::from_xyz(wt[0], wt[1], wt[2]).magnitude()
    });
    let it = m.transform(state.insert.x, state.insert.y, state.insert.z);
    Ok(MTextTransform {
        insert: Vec3::from_xyz(it[0], it[1], it[2]),
        char_height: new_height,
        width: new_width,
        text_direction: new_dir,
        extrusion: new_extrusion,
        content: new_content,
    })
}

fn angle_between(a: Vec3, b: Vec3) -> f64 {
    let m = (a.magnitude() * b.magnitude()).max(1e-300);
    (a.dot(b) / m).clamp(-1.0, 1.0).acos()
}

/// Mirrors `scale_mtext_inline_commands`: only `\H<value>;` absolute
/// heights scale, formatted `{:.3g}`; relative `x` factors pass through.
pub fn scale_mtext_content(content: &str, factor: f64) -> String {
    if !content.contains("\\H") {
        return content.to_string();
    }
    let factor = factor.abs();
    let mut out = String::new();
    let mut parts = content.split("\\H");
    out.push_str(parts.next().unwrap_or(""));
    for part in parts {
        out.push_str("\\H");
        let mut idx = 0;
        let bytes = part.as_bytes();
        while idx < bytes.len() && (bytes[idx].is_ascii_digit() || bytes[idx] == b'.') {
            idx += 1;
        }
        if part[idx..].starts_with('x') {
            out.push_str(part);
            continue;
        }
        match part[..idx].parse::<f64>() {
            Ok(v) => out.push_str(&format!("{:.3}", v * factor)),
            Err(_) => {}
        }
        out.push_str(&part[idx..]);
    }
    out
}

/// SPLINE side storage: WCS control/fit points, knots, weights.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SplineData {
    pub control_points: Vec<Vec3>,
    pub fit_points: Vec<Vec3>,
    pub knots: Vec<f64>,
    pub weights: Vec<f64>,
}

/// Mirrors `Spline.load_spline_data`: folds 10/11/40/41 into storage;
/// null (0,0,0) tangents on codes 12/13 are dropped like the oracle.
pub fn spline_data_from_tags(items: &[dxf_codec::text::CompiledItem]) -> (SplineData, Vec<serde_json::Value>) {
    use dxf_codec::tag::TagValue;
    use dxf_codec::text::CompiledItem;
    let mut data = SplineData::default();
    let mut unprocessed = Vec::new();
    let num = |v: &TagValue| match v {
        TagValue::Int(n) => *n as f64,
        TagValue::Float(x) => *x,
        TagValue::Str(s) => s.parse().unwrap_or(0.0),
    };
    let mut pending10: Option<f64> = None;
    let mut pending11: Option<f64> = None;
    for item in items {
        match item {
            CompiledItem::Vertex(v) if v.code == 10 => {
                let c = &v.coords;
                data.control_points.push(Vec3::from_xyz(
                    c.first().copied().unwrap_or(0.0),
                    c.get(1).copied().unwrap_or(0.0),
                    c.get(2).copied().unwrap_or(0.0),
                ));
            }
            CompiledItem::Vertex(v) if v.code == 11 => {
                let c = &v.coords;
                data.fit_points.push(Vec3::from_xyz(
                    c.first().copied().unwrap_or(0.0),
                    c.get(1).copied().unwrap_or(0.0),
                    c.get(2).copied().unwrap_or(0.0),
                ));
            }
            CompiledItem::Vertex(v) if v.code == 12 || v.code == 13 => {
                // Null tangents are invalid and ignored at load.
                let c = &v.coords;
                let null = c.iter().all(|x| *x == 0.0);
                if !null {
                    unprocessed.push(item.to_json());
                }
            }
            CompiledItem::Tag(t) => match t.code {
                10 => {
                    if let Some(x) = pending10.take() {
                        // A second x without intervening y: flush bare.
                        data.control_points.push(Vec3::from_xyz(x, 0.0, 0.0));
                    }
                    pending10 = Some(num(&t.value));
                }
                20 => {
                    let x = pending10.take().unwrap_or(0.0);
                    data.control_points.push(Vec3::from_xyz(x, num(&t.value), 0.0));
                }
                30 => {
                    if let Some(p) = data.control_points.last_mut() {
                        p.z = num(&t.value);
                    } else {
                        unprocessed.push(item.to_json());
                    }
                }
                11 => {
                    if let Some(x) = pending11.take() {
                        data.fit_points.push(Vec3::from_xyz(x, 0.0, 0.0));
                    }
                    pending11 = Some(num(&t.value));
                }
                21 => {
                    let x = pending11.take().unwrap_or(0.0);
                    data.fit_points.push(Vec3::from_xyz(x, num(&t.value), 0.0));
                }
                31 => {
                    if let Some(p) = data.fit_points.last_mut() {
                        p.z = num(&t.value);
                    } else {
                        unprocessed.push(item.to_json());
                    }
                }
                40 => data.knots.push(num(&t.value)),
                41 => data.weights.push(num(&t.value)),
                _ => unprocessed.push(item.to_json()),
            },
            _ => unprocessed.push(item.to_json()),
        }
    }
    if let Some(x) = pending10.take() {
        data.control_points.push(Vec3::from_xyz(x, 0.0, 0.0));
    }
    if let Some(x) = pending11.take() {
        data.fit_points.push(Vec3::from_xyz(x, 0.0, 0.0));
    }
    (data, unprocessed)
}

/// Mirrors `Spline.export_spline_data`: knots, weights (only when
/// non-empty), control points as 10/20/30, fit points as 11/21/31.
pub fn spline_data_to_tags(data: &SplineData) -> Vec<serde_json::Value> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let mut out = Vec::new();
    for k in &data.knots {
        out.push(CompiledItem::Tag(DxfTag::new(40, TagValue::Float(*k))).to_json());
    }
    if !data.weights.is_empty() {
        for w in &data.weights {
            out.push(CompiledItem::Tag(DxfTag::new(41, TagValue::Float(*w))).to_json());
        }
    }
    for p in &data.control_points {
        out.push(CompiledItem::Tag(DxfTag::new(10, TagValue::Float(p.x))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(20, TagValue::Float(p.y))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(30, TagValue::Float(p.z))).to_json());
    }
    for p in &data.fit_points {
        out.push(CompiledItem::Tag(DxfTag::new(11, TagValue::Float(p.x))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(21, TagValue::Float(p.y))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(31, TagValue::Float(p.z))).to_json());
    }
    out
}

/// Mirrors `Spline.transform(m)`: WCS points through the matrix,
/// direction remap of stored tangents/extrusion.
pub fn transform_spline(data: &SplineData, m: &Matrix44) -> SplineData {
    let pt = |p: &Vec3| {
        let t = m.transform(p.x, p.y, p.z);
        Vec3::from_xyz(t[0], t[1], t[2])
    };
    SplineData {
        control_points: data.control_points.iter().map(pt).collect(),
        fit_points: data.fit_points.iter().map(pt).collect(),
        knots: data.knots.clone(),
        weights: data.weights.clone(),
    }
}

pub fn transform_spline_dir(v: Vec3, m: &Matrix44) -> Vec3 {
    let t = m.transform_direction(v.x, v.y, v.z);
    Vec3::from_xyz(t[0], t[1], t[2])
}

/// LEADER side storage: WCS vertices.
pub fn leader_vertices_from_tags(items: &[dxf_codec::text::CompiledItem]) -> Vec<Vec3> {
    use dxf_codec::text::CompiledItem;
    let mut out = Vec::new();
    for item in items {
        if let CompiledItem::Vertex(v) = item {
            if v.code == 10 {
                let c = &v.coords;
                out.push(Vec3::from_xyz(
                    c.first().copied().unwrap_or(0.0),
                    c.get(1).copied().unwrap_or(0.0),
                    c.get(2).copied().unwrap_or(0.0),
                ));
            }
        }
    }
    out
}

/// Mirrors `Leader.export_vertices`: 76 count then 10/20/30 triples.
pub fn leader_vertices_to_tags(vertices: &[Vec3]) -> Vec<serde_json::Value> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let mut out = vec![CompiledItem::Tag(DxfTag::new(76, TagValue::Int(vertices.len() as i64))).to_json()];
    for p in vertices {
        out.push(CompiledItem::Tag(DxfTag::new(10, TagValue::Float(p.x))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(20, TagValue::Float(p.y))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(30, TagValue::Float(p.z))).to_json());
    }
    out
}

/// Mirrors `Leader.transform(m)`: WCS vertices through the matrix.
pub fn transform_leader(vertices: &[Vec3], m: &Matrix44) -> Vec<Vec3> {
    vertices
        .iter()
        .map(|p| {
            let t = m.transform(p.x, p.y, p.z);
            Vec3::from_xyz(t[0], t[1], t[2])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> LineState {
        LineState {
            start: Vec3::from_xyz(0.0, 0.0, 0.0),
            end: Vec3::from_xyz(1.0, 0.0, 0.0),
            thickness: None,
            extrusion: Some(Vec3::from_xyz(0.0, 1.0, 0.0)),
        }
    }

    #[test]
    fn translate_moves_endpoints() {
        let out = transform_line(state(), &Matrix44::translate(1.0, 2.0, 3.0));
        assert_eq!(out.start.as_tuple(), (1.0, 2.0, 3.0));
        assert_eq!(out.end.as_tuple(), (2.0, 2.0, 3.0));
        assert_eq!(out.extrusion.unwrap().as_tuple(), (0.0, 1.0, 0.0));
    }

    #[test]
    fn invalid_extrusion_resets_to_z() {
        let mut s = state();
        s.extrusion = Some(Vec3::new());
        let out = transform_line(s, &Matrix44::translate(1.0, 2.0, 3.0));
        assert_eq!(out.extrusion.unwrap().as_tuple(), (0.0, 0.0, 1.0));
    }

    #[test]
    fn scale_thickness() {
        let mut s = state();
        s.thickness = Some(2.0);
        let out = transform_line(s, &Matrix44::scale(2.0, Some(2.0), Some(0.0)));
        assert_eq!(out.end.as_tuple(), (2.0, 0.0, 0.0));
        assert_eq!(out.thickness, Some(4.0));
        assert_eq!(out.extrusion.unwrap().as_tuple(), (0.0, 1.0, 0.0));
    }
}

/// One LWPOLYLINE packed vertex: x, y, start/end width, bulge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LwPoint {
    pub x: f64,
    pub y: f64,
    pub start_width: f64,
    pub end_width: f64,
    pub bulge: f64,
}

/// Mirrors `LWPolylinePoints.from_tags`: folds 10/20/40/41/42 groups into
/// packed 5-tuples, everything else goes to unprocessed.
pub fn lwpoints_from_tags(items: &[dxf_codec::text::CompiledItem]) -> (Vec<LwPoint>, Vec<serde_json::Value>) {
    use dxf_codec::text::CompiledItem;
    let mut vertices = Vec::new();
    let mut unprocessed = Vec::new();
    let mut point: Option<[f64; 2]> = None;
    let mut widths = [0.0; 3];
    let flush = |point: Option<[f64; 2]>, widths: [f64; 3], out: &mut Vec<LwPoint>| {
        if let Some([x, y]) = point {
            out.push(LwPoint { x, y, start_width: widths[0], end_width: widths[1], bulge: widths[2] });
        }
    };
    for item in items {
        let (code, num) = match item {
            CompiledItem::Tag(t) => (t.code, tag_num(&t.value)),
            CompiledItem::Vertex(v) if v.code == 10 => {
                flush(point.take(), widths, &mut vertices);
                point = Some([v.coords.first().copied().unwrap_or(0.0), v.coords.get(1).copied().unwrap_or(0.0)]);
                widths = [0.0; 3];
                continue;
            }
            _ => {
                unprocessed.push(item.to_json());
                continue;
            }
        };
        match code {
            10 => {
                flush(point.take(), widths, &mut vertices);
                // Plain (10, x) tags pair with a following (20, y);
                // vertices hold x until y arrives via the pending slot.
                point = Some([num, f64::NAN]);
                widths = [0.0; 3];
            }
            20 => {
                if let Some([x, _]) = point {
                    point = Some([x, num]);
                } else {
                    unprocessed.push(item.to_json());
                }
            }
            40 => widths[0] = num,
            41 => widths[1] = num,
            42 => widths[2] = num,
            _ => unprocessed.push(item.to_json()),
        }
    }
    // Drop a dangling x-without-y like the oracle would mis-parse; the
    // oracle pairs strictly, so treat NaN-y as unprocessed instead.
    if let Some([_, y]) = point {
        if y.is_nan() {
            // leave it out: malformed input, no vertex
        } else {
            vertices.push(LwPoint { x: point.unwrap()[0], y, start_width: widths[0], end_width: widths[1], bulge: widths[2] });
        }
    }
    (vertices, unprocessed)
}

fn tag_num(value: &dxf_codec::tag::TagValue) -> f64 {
    use dxf_codec::tag::TagValue;
    match value {
        TagValue::Int(n) => *n as f64,
        TagValue::Float(x) => *x,
        TagValue::Str(s) => s.parse().unwrap_or(0.0),
    }
}

/// Mirrors `LWPolylinePoints.dxftags` as collector items: vertices stay
/// packed (TagCollector does NOT expand DXFVertex into components —
/// only TagWriter does for text output).
pub fn lwpoints_to_collector(points: &[LwPoint]) -> Vec<dxf_codec::text::CompiledItem> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let mut out = Vec::new();
    for p in points {
        // LW vertices are 2D: push (10, x), (20, y) component tags
        // directly, matching TagCollector expansion of DXFVertex.
        out.push(CompiledItem::Tag(DxfTag::new(10, TagValue::Float(p.x))));
        out.push(CompiledItem::Tag(DxfTag::new(20, TagValue::Float(p.y))));
        if p.start_width != 0.0 || p.end_width != 0.0 {
            out.push(CompiledItem::Tag(DxfTag::new(40, TagValue::Float(p.start_width))));
            out.push(CompiledItem::Tag(DxfTag::new(41, TagValue::Float(p.end_width))));
        }
        if p.bulge != 0.0 {
            out.push(CompiledItem::Tag(DxfTag::new(42, TagValue::Float(p.bulge))));
        }
    }
    out
}

/// Mirrors `LWPolylinePoints.dxftags` as flat JSON: packed vertex triples
/// plus width/bulge tags.
pub fn lwpoints_to_json(points: &[LwPoint]) -> Vec<serde_json::Value> {
    lwpoints_to_collector(points).iter().map(|t| t.to_json()).collect()
}

/// A transformed LWPOLYLINE: remapped OCS vertices, elevation, extrusion.
#[derive(Debug, Clone, PartialEq)]
pub struct LwPolylineTransform {
    pub points: Vec<LwPoint>,
    pub elevation: f64,
    pub extrusion: Vec3,
    pub thickness: Option<f64>,
    pub const_width: Option<f64>,
}

/// Mirrors `LWPolyline.transform(m)`: uniform check for bulges, OCS vertex
/// remap, width/elevation/thickness/extrusion update.
pub fn transform_lwpolyline(
    points: &[LwPoint],
    elevation: f64,
    extrusion: Vec3,
    thickness: Option<f64>,
    const_width: Option<f64>,
    m: &Matrix44,
) -> Result<LwPolylineTransform, String> {
    use dxf_math::OcsTransform;
    let ocs = OcsTransform::new(dxf_math::Ocs::new(extrusion), m);
    let has_arc = points.iter().any(|p| p.bulge != 0.0);
    if !ocs.scale_uniform && has_arc {
        return Err("NonUniformScalingError".to_string());
    }
    let mut out = Vec::with_capacity(points.len());
    for p in points {
        // Vertices live in OCS at the polyline elevation.
        let v = ocs.transform_vertex(Vec3::from_xyz(p.x, p.y, elevation));
        out.push(LwPoint {
            x: v.x,
            y: v.y,
            start_width: ocs.transform_width(p.start_width),
            end_width: ocs.transform_width(p.end_width),
            bulge: p.bulge,
        });
    }
    // New elevation = z of the first remapped vertex.
    let new_elevation = out.first().map(|_| {
        let v = ocs.transform_vertex(Vec3::from_xyz(points[0].x, points[0].y, elevation));
        v.z
    }).unwrap_or(elevation);
    Ok(LwPolylineTransform {
        points: out,
        elevation: new_elevation,
        extrusion: ocs.new_extrusion(),
        thickness: thickness.map(|t| ocs.transform_thickness(t)),
        const_width: const_width.map(|w| ocs.transform_width(w)),
    })
}
