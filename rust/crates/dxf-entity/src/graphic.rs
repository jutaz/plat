//! Graphic-entity transforms shared by LINE/CIRCLE/etc., mirroring
//! `src/ezdxf/math/transformtools.py` and the per-entity `transform` /
//! `translate` methods (`src/ezdxf/entities/line.py`).
//!
//! Only the pieces `test_200_line.py` exercises: point transform,
//! `transform_thickness_and_extrusion_without_ocs`, and LINE translate.

use dxf_math::{Matrix44, Vec3};
use dxf_math::constructions::GeoError;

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
    // Z_AXIS default reads; null extrusion resets to Z_AXIS.
    let mut extrusion = extrusion.unwrap_or(Vec3::from_xyz(0.0, 0.0, 1.0));
    if extrusion.x.abs() <= 1e-12 && extrusion.y.abs() <= 1e-12 && extrusion.z.abs() <= 1e-12 {
        extrusion = Vec3::from_xyz(0.0, 0.0, 1.0);
    } else {
        // normalize (unit vector) before multiplying with thickness.
        extrusion = extrusion.normalize(1.0);
    }
    let new_thickness = match thickness {
        Some(t) if t != 0.0 => {
            let dir = m.transform_direction(extrusion.x * t, extrusion.y * t, extrusion.z * t);
            let mag = Vec3::from_xyz(dir[0], dir[1], dir[2]).magnitude();
            let reflection = if t > 0.0 { 1.0 } else { -1.0 };
            Some(mag * reflection)
        }
        _ => thickness,
    };
    let dir = m.transform_direction(extrusion.x, extrusion.y, extrusion.z);
    let v = Vec3::from_xyz(dir[0], dir[1], dir[2]);
    let mag = v.magnitude();
    let new_extrusion = if mag == 0.0 {
        Vec3::from_xyz(0.0, 0.0, 1.0)
    } else {
        Vec3::from_xyz(dir[0], dir[1], dir[2]).normalize(1.0)
    };
    let new_extrusion = if new_extrusion.x.is_finite()
        && new_extrusion.y.is_finite()
        && new_extrusion.z.is_finite()
    {
        new_extrusion
    } else {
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
    use dxf_math::ellipse::EllipseGeom;
    let mut g = EllipseGeom::new(state.center, state.major_axis, state.extrusion, state.ratio, state.start_param, state.end_param, true).unwrap_or(EllipseGeom {
        center: state.center, major_axis: state.major_axis, extrusion: state.extrusion, ratio: state.ratio, start_param: state.start_param, end_param: state.end_param, minor_axis: state.major_axis,
    });
    let _ = g.transform(m);
    EllipseState {
        center: g.center,
        major_axis: g.major_axis,
        extrusion: g.extrusion,
        ratio: g.ratio,
        start_param: g.start_param,
        end_param: g.end_param,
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

/// SHAPE state for transform/translate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeState {
    pub insert: Vec3,
    pub rotation: f64,
    pub oblique: f64,
    pub size: f64,
    pub xscale: f64,
    pub extrusion: Vec3,
    pub thickness: Option<f64>,
}

/// Mirrors `Shape.transform(m)` in upstream `entities/shape.py`: WCS insert
/// remap, OCS direction remap for rotation/oblique, size/xscale rescale,
/// thickness + extrusion update. Typed errors match the Python exception
/// names.
pub fn transform_shape(state: ShapeState, m: &Matrix44) -> Result<ShapeState, GeoError> {
    use dxf_math::OcsTransform;
    let insert = m.transform(state.insert.x, state.insert.y, state.insert.z);
    let insert = Vec3::from_xyz(insert[0], insert[1], insert[2]);
    let ocs = OcsTransform::from_extrusion(state.extrusion, m)?;
    let x_axis_vec = ocs.transform_direction(Vec3::from_deg_angle(state.rotation, 1.0));
    let y_axis_vec = ocs.transform_direction(Vec3::from_deg_angle(state.rotation + 90.0, 1.0));
    let x_axis = (x_axis_vec.x, x_axis_vec.y);
    let y_axis = (y_axis_vec.x, y_axis_vec.y);
    let width_factor = dxf_math::Vec2 { x: x_axis.0, y: x_axis.1 }.magnitude();
    if width_factor == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    let det = x_axis.0 * y_axis.1 - x_axis.1 * y_axis.0;
    let height_factor = det / width_factor;
    if height_factor == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    let mut oblique = state.oblique;
    if !ocs.scale_uniform {
        let slant = ocs.transform_deg_angle(state.rotation + 90.0 - state.oblique);
        let x_angle = x_axis.1.atan2(x_axis.0).to_degrees();
        let new_oblique = x_axis.1.atan2(x_axis.0).to_degrees() + 90.0 - slant;
        // math.remainder(x, 360)
        oblique = dxf_math::remainder(new_oblique, 360.0)?;
        let _ = x_angle;
    }
    let rotation = x_axis.1.atan2(x_axis.0).to_degrees();
    let size = state.size * height_factor;
    let mut xscale = state.xscale * (width_factor / height_factor);
    // Python DXF attribute assignment validates xscale with is_not_zero,
    // i.e. `not math.isclose(value, 0.0, abs_tol=1e-12)` with the default
    // rel_tol=1e-9, and applies RETURN_DEFAULT (1) when the computed value
    // is (near) zero. Mirror math.isclose exactly (short-circuit equality,
    // non-finite handling, max(rel_tol * max(|a|, |b|), abs_tol)).
    let is_close_zero = if xscale == 0.0 {
        true
    } else if !xscale.is_finite() {
        false
    } else {
        let diff = xscale.abs();
        let tol = (1e-9 * xscale.abs()).max(1e-12);
        diff <= tol
    };
    if is_close_zero {
        xscale = 1.0;
    }
    let thickness = state.thickness.map(|t| ocs.transform_thickness(t));
    Ok(ShapeState {
        insert,
        rotation,
        oblique,
        size,
        xscale,
        extrusion: ocs.new_extrusion(),
        thickness,
    })
}

/// Mirrors `Text.transform(m)`: defaulted align_point, OCS vertex remap,
/// rotation/oblique/width/height rescale, thickness + extrusion update.
pub fn transform_text(state: TextState, m: &Matrix44) -> Result<TextState, GeoError> {
    use dxf_math::OcsTransform;
    let align = state.align_point.unwrap_or(state.insert);
    let ocs = OcsTransform::from_extrusion(state.extrusion, m)?;
    let insert = ocs.transform_vertex(state.insert);
    let align_point = Some(ocs.transform_vertex(align));
    let old_rotation = state.rotation;
    let new_rotation = ocs.transform_deg_angle(old_rotation);
    let x_scale = ocs.transform_length(Vec3::from_deg_angle(old_rotation, 1.0), 1.0);
    let mut y_scale = ocs.transform_length(Vec3::from_deg_angle(old_rotation + 90.0, 1.0), 1.0);
    let old_oblique = state.oblique;
    let (mut oblique, mut width, mut height) = (state.oblique, state.width, state.height);
    if !ocs.scale_uniform {
        let oblique_vec = Vec3::from_deg_angle(old_rotation + 90.0 - old_oblique, 1.0);
        let new_oblique_deg = new_rotation + 90.0 - ocs.transform_direction(oblique_vec).angle_deg();
        // The text height is the distance between the baseline and the top of
        // the text, the oblique side is longer: height / cos(oblique).
        y_scale = ocs.transform_length(oblique_vec, 1.0)
            * new_oblique_deg.to_radians().cos()
            / old_oblique.to_radians().cos();
        oblique = new_oblique_deg;
    }
    width *= x_scale / y_scale;
    height *= y_scale;
    let thickness = state.thickness.map(|t| ocs.transform_thickness(t));
    Ok(TextState {
        insert,
        align_point,
        rotation: new_rotation,
        oblique,
        width,
        height,
        extrusion: ocs.new_extrusion(),
        thickness,
    })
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
pub fn transform_solid(state: SolidState, m: &Matrix44) -> Result<SolidState, String> {
    use dxf_math::OcsTransform;
    if let Some(e) = state.extrusion {
        if e.x.abs() <= 1e-12 && e.y.abs() <= 1e-12 && e.z.abs() <= 1e-12 {
            return Err("ValueError".to_string());
        }
    }
    let extrusion = state.extrusion.unwrap_or(Vec3::from_xyz(0.0, 0.0, 1.0));
    let ocs = OcsTransform::from_extrusion(extrusion, m).map_err(|e| e.name().to_string())?;
    let mut vtx = state.vtx;
    for i in 0..4 {
        if state.present[i] {
            vtx[i] = ocs.transform_vertex(state.vtx[i]);
        }
    }
    let (thickness, new_extrusion) =
        transform_thickness_and_extrusion(state.thickness, state.extrusion, m);
    Ok(SolidState {
        vtx,
        present: state.present,
        thickness,
        extrusion: Some(new_extrusion),
    })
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
    use dxf_math::InsertSystem;
    let is = InsertSystem {
        insert: state.insert,
        scale: state.scale,
        rotation: state.rotation,
        extrusion: state.extrusion,
    };
    let tol = 1e-9;
    let res = is.transform(m, tol).map_err(|e| e.name().to_string())?;
    Ok(InsertState {
        insert: res.insert,
        scale: res.scale,
        rotation: res.rotation,
        extrusion: res.extrusion,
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

/// Mirrors Python `math.isclose(a, b)` defaults: rel_tol 1e-9, abs_tol 0.
fn math_isclose(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    if !a.is_finite() || !b.is_finite() {
        return false;
    }
    let diff = (a - b).abs();
    diff <= 1e-9 * a.abs() || diff <= 1e-9 * b.abs()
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
    let (new_extrusion, _) = transform_extrusion(state.extrusion, m).map_err(|e| e.name().to_string())?;
    let t = m.transform_direction(old_dir.x, old_dir.y, old_dir.z);
    let new_dir = Vec3::from_xyz(t[0], t[1], t[2]);
    // Vertical = extrusion x direction; char height along it.
    let vert = |e: Vec3, d: Vec3| e.cross(d);
    let old_vert = vert(state.extrusion, old_dir).normalize(state.char_height);
    let ht = m.transform_direction(old_vert.x, old_vert.y, old_vert.z);
    let new_vert = Vec3::from_xyz(ht[0], ht[1], ht[2]);
    let oblique = angle_between(new_dir, new_vert);
    let new_height = new_vert.magnitude() * oblique.sin();
    let new_content = if !math_isclose(state.char_height, new_height)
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

/// Mirrors `scale_mtext_inline_commands` by delegating to the canonical
/// `dxf_tools::texthelp::scale_mtext_inline_commands` implementation.
pub fn scale_mtext_content(content: &str, factor: f64) -> String {
    dxf_tools::texthelp::scale_mtext_inline_commands(content, factor)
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

/// HATCH boundary path: polyline loop or edge loop.
#[derive(Debug, Clone, PartialEq)]
pub enum HatchPath {
    Polyline {
        flags: i64,
        closed: bool,
        vertices: Vec<(f64, f64, f64)>,
        handles: Vec<String>,
    },
    Edge {
        flags: i64,
        edges: Vec<HatchEdge>,
        handles: Vec<String>,
    },
}

/// HATCH edge: line or arc (ellipse/spline edges are out of scope).
#[derive(Debug, Clone, PartialEq)]
pub enum HatchEdge {
    Line { start: (f64, f64), end: (f64, f64) },
    Arc { center: (f64, f64), radius: f64, start: f64, end: f64, ccw: bool },
    Ellipse { center: (f64, f64), major_axis: (f64, f64), ratio: f64, start: f64, end: f64, ccw: bool },
    Spline { data: serde_json::Value },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct HatchData {
    pub paths: Vec<HatchPath>,
    pub seeds: Vec<(f64, f64)>,
}

fn hatch_num(v: &dxf_codec::tag::TagValue) -> f64 {
    use dxf_codec::tag::TagValue;
    match v {
        TagValue::Int(n) => *n as f64,
        TagValue::Float(x) => *x,
        TagValue::Str(s) => s.parse().unwrap_or(0.0),
    }
}

fn hatch_str(v: &dxf_codec::tag::TagValue) -> String {
    use dxf_codec::tag::TagValue;
    match v {
        TagValue::Str(s) => s.clone(),
        TagValue::Int(n) => n.to_string(),
        TagValue::Float(x) => x.to_string(),
    }
}

/// Partition AcDbHatch items into (scalars, paths, seeds). Paths start at
/// the first 92 tag; each path consumes its shape tags plus trailing
/// 97/330 handle tags. Seeds start at the first 98 tag (98/10/20 runs).
/// Unknown edge types bail the path back into scalars (documented gap).
pub fn hatch_partition(
    items: &[dxf_codec::text::CompiledItem],
) -> (Vec<dxf_codec::text::CompiledItem>, HatchData) {
    hatch_partition_impl(items, true)
}

/// Partition AcDbMPolygon items into (scalars, paths). Same path layout
/// as HATCH, but MPOLYGON has no seeds: group code 98 (`n_seed_points`)
/// stays a scalar.
pub fn mpolygon_partition(
    items: &[dxf_codec::text::CompiledItem],
) -> (Vec<dxf_codec::text::CompiledItem>, HatchData) {
    hatch_partition_impl(items, false)
}

fn hatch_partition_impl(
    items: &[dxf_codec::text::CompiledItem],
    parse_seeds: bool,
) -> (Vec<dxf_codec::text::CompiledItem>, HatchData) {
    use dxf_codec::text::CompiledItem;
    let mut scalars = Vec::new();
    let mut data = HatchData::default();
    let mut i = 0;
    // Scalars run until the first path marker (92); HATCH seeds (98)
    // fold out of the tail below, MPOLYGON keeps 98 as a scalar.
    while i < items.len() {
        match &items[i] {
            CompiledItem::Tag(t) if t.code == 92 || (parse_seeds && t.code == 98) => break,
            _ => {
                scalars.push(items[i].clone());
                i += 1;
            }
        }
    }
    // Path region: 92-led groups until a tag that starts no path.
    while i < items.len() {
        let is_92 = matches!(&items[i], CompiledItem::Tag(t) if t.code == 92);
        if !is_92 {
            break;
        }
        let start = i;
        match hatch_parse_path(&items[i..]) {
            Some((path, len)) => {
                data.paths.push(path);
                i += len;
            }
            None => {
                // Unknown shape: leave the 92 tag and everything after
                // for the scalar stream.
                for item in &items[start..] {
                    scalars.push(item.clone());
                }
                // Seeds may still follow, but without path structure we
                // cannot delimit them; stop here.
                return (scalars, data);
            }
        }
    }
    // Tail scalars with seeds folded out (HATCH only).
    let mut j = i;
    while j < items.len() {
        match &items[j] {
            CompiledItem::Tag(t) if parse_seeds && t.code == 98 => {
                // 98 count, then 10/20 seed vertices.
                j += 1;
                let mut pending_x: Option<f64> = None;
                while j < items.len() {
                    match &items[j] {
                        CompiledItem::Tag(st) if st.code == 10 => {
                            if let Some(x) = pending_x.take() {
                                data.seeds.push((x, 0.0));
                            }
                            pending_x = Some(hatch_num(&st.value));
                            j += 1;
                        }
                        CompiledItem::Tag(st) if st.code == 20 => {
                            let x = pending_x.take().unwrap_or(0.0);
                            data.seeds.push((x, hatch_num(&st.value)));
                            j += 1;
                        }
                        CompiledItem::Vertex(v) if v.code == 10 => {
                            data.seeds.push((
                                v.coords.first().copied().unwrap_or(0.0),
                                v.coords.get(1).copied().unwrap_or(0.0),
                            ));
                            j += 1;
                        }
                        _ => break,
                    }
                }
                if let Some(x) = pending_x.take() {
                    data.seeds.push((x, 0.0));
                }
            }
            _ => {
                scalars.push(items[j].clone());
                j += 1;
            }
        }
    }
    (scalars, data)
}

/// Parse one 92-led path; returns the path and item count consumed,
/// or None for unsupported shapes.
fn hatch_parse_path(items: &[dxf_codec::text::CompiledItem]) -> Option<(HatchPath, usize)> {
    use dxf_codec::text::CompiledItem;
    let flags = match &items.first()? {
        CompiledItem::Tag(t) if t.code == 92 => hatch_num(&t.value) as i64,
        _ => return None,
    };
    let is_polyline = flags & 2 != 0;
    let mut i = 1usize;
    if is_polyline {
        // 72 has_bulge, 73 closed, 93 count, then 93×(10,20[,42]).
        let mut closed = false;
        let mut count: Option<usize> = None;
        while i < items.len() {
            match &items[i] {
                CompiledItem::Tag(t) if t.code == 72 => i += 1,
                CompiledItem::Tag(t) if t.code == 73 => {
                    closed = hatch_num(&t.value) != 0.0;
                    i += 1;
                }
                CompiledItem::Tag(t) if t.code == 93 => {
                    count = Some(hatch_num(&t.value) as usize);
                    i += 1;
                    break;
                }
                _ => break,
            }
        }
        let n = count?;
        let mut vertices = Vec::new();
        let mut k = 0;
        while k < n && i < items.len() {
            let (x, y) = match &items[i] {
                CompiledItem::Tag(t) if t.code == 10 => (hatch_num(&t.value), None),
                CompiledItem::Vertex(v) if v.code == 10 => (
                    v.coords.first().copied().unwrap_or(0.0),
                    Some((
                        v.coords.get(1).copied().unwrap_or(0.0),
                        0.0,
                        1usize,
                    )),
                ),
                _ => return None,
            };
            match y {
                Some((yy, bulge, adv)) => {
                    vertices.push((x, yy, bulge));
                    i += adv;
                }
                None => {
                    i += 1;
                    let yy = match &items.get(i) {
                        Some(CompiledItem::Tag(t)) if t.code == 20 => {
                            let v = hatch_num(&t.value);
                            i += 1;
                            v
                        }
                        _ => 0.0,
                    };
                    let mut bulge = 0.0;
                    if let Some(CompiledItem::Tag(t)) = items.get(i) {
                        if t.code == 42 {
                            bulge = hatch_num(&t.value);
                            i += 1;
                        }
                    }
                    vertices.push((x, yy, bulge));
                }
            }
            k += 1;
        }
        let (handles, adv) = hatch_take_handles(&items[i..]);
        i += adv;
        Some((HatchPath::Polyline { flags, closed, vertices, handles }, i))
    } else {
        // Edge path: 93 edge count when present; otherwise consecutive
        // 72-led groups (old-style data omits 93).
        let mut edges = Vec::new();
        match &items.get(i) {
            Some(CompiledItem::Tag(t)) if t.code == 93 => {
                let n = hatch_num(&t.value) as usize;
                i += 1;
                for _ in 0..n {
                    let (edge, adv) = hatch_parse_edge(&items[i..])?;
                    edges.push(edge);
                    i += adv;
                }
            }
            _ => {
                while let Some((edge, adv)) = hatch_parse_edge(&items[i..]) {
                    edges.push(edge);
                    i += adv;
                }
                if edges.is_empty() {
                    return None;
                }
            }
        }
        let (handles, adv) = hatch_take_handles(&items[i..]);
        i += adv;
        Some((HatchPath::Edge { flags, edges, handles }, i))
    }
}

/// Parse one 72-led edge; None for unsupported edge types.
fn hatch_parse_edge(items: &[dxf_codec::text::CompiledItem]) -> Option<(HatchEdge, usize)> {
    use dxf_codec::text::CompiledItem;
    let kind = match items.first()? {
        CompiledItem::Tag(t) if t.code == 72 => hatch_num(&t.value) as i64,
        _ => return None,
    };
    let mut i = 1usize;
    let take = |i: &mut usize, code: i32| -> Option<f64> {
        match items.get(*i) {
            Some(CompiledItem::Tag(t)) if t.code == code => {
                let v = hatch_num(&t.value);
                *i += 1;
                Some(v)
            }
            Some(CompiledItem::Vertex(v)) if v.code == code => {
                let val = v.coords.first().copied().unwrap_or(0.0);
                *i += 1;
                Some(val)
            }
            _ => None,
        }
    };
    // 2D point pairs may arrive as Vertex items; read x then y.
    let take_xy = |i: &mut usize, xcode: i32, ycode: i32| -> Option<(f64, f64)> {
        let x = match items.get(*i) {
            Some(CompiledItem::Tag(t)) if t.code == xcode => {
                let v = hatch_num(&t.value);
                *i += 1;
                v
            }
            Some(CompiledItem::Vertex(v)) if v.code == xcode => {
                let vv = (v.coords.first().copied().unwrap_or(0.0), v.coords.get(1).copied().unwrap_or(0.0));
                *i += 1;
                return Some(vv);
            }
            _ => return None,
        };
        let y = take(i, ycode)?;
        Some((x, y))
    };
    match kind {
        1 => {
            // Missing tags keep oracle defaults (start/end origin).
            let start = take_xy(&mut i, 10, 20).unwrap_or((0.0, 0.0));
            let end = take_xy(&mut i, 11, 21).unwrap_or((0.0, 0.0));
            Some((HatchEdge::Line { start, end }, i))
        }
        2 => {
            let center = take_xy(&mut i, 10, 20).unwrap_or((0.0, 0.0));
            let radius = take(&mut i, 40).unwrap_or(1.0);
            let s = take(&mut i, 50).unwrap_or(0.0);
            let e = take(&mut i, 51).unwrap_or(0.0);
            let ccw = match items.get(i) {
                Some(CompiledItem::Tag(t)) if t.code == 73 => {
                    let v = hatch_num(&t.value) != 0.0;
                    i += 1;
                    v
                }
                _ => true,
            };
            // Clockwise-stored angles convert to ccw like the oracle.
            let (start, end) = if ccw {
                (s, e)
            } else {
                (360.0 - e, 360.0 - s)
            };
            Some((HatchEdge::Arc { center, radius, start, end, ccw }, i))
        }
        _ => None,
    }
}

/// Take trailing 97 count + 330 handle tags.
fn hatch_take_handles(items: &[dxf_codec::text::CompiledItem]) -> (Vec<String>, usize) {
    use dxf_codec::text::CompiledItem;
    let mut i = 0usize;
    if !matches!(items.first(), Some(CompiledItem::Tag(t)) if t.code == 97) {
        return (Vec::new(), 0);
    }
    i += 1;
    let mut handles = Vec::new();
    while let Some(CompiledItem::Tag(t)) = items.get(i) {
        if t.code != 330 {
            break;
        }
        handles.push(hatch_str(&t.value));
        i += 1;
    }
    (handles, i)
}

/// Mirrors `BoundaryPaths.export_dxf`: 91 count then each path.
pub fn hatch_paths_to_tags(data: &HatchData) -> Vec<serde_json::Value> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let tag = |code: i32, v: TagValue| CompiledItem::Tag(DxfTag::new(code, v)).to_json();
    let mut out = vec![tag(91, TagValue::Int(data.paths.len() as i64))];
    for path in &data.paths {
        match path {
            HatchPath::Polyline { flags, closed, vertices, handles } => {
                let has_bulge = vertices.iter().any(|(_, _, b)| *b != 0.0);
                out.push(tag(92, TagValue::Int(*flags)));
                out.push(tag(72, TagValue::Int(has_bulge as i64)));
                out.push(tag(73, TagValue::Int(*closed as i64)));
                out.push(tag(93, TagValue::Int(vertices.len() as i64)));
                for (x, y, b) in vertices {
                    out.push(tag(10, TagValue::Float(*x)));
                    out.push(tag(20, TagValue::Float(*y)));
                    if has_bulge {
                        out.push(tag(42, TagValue::Float(*b)));
                    }
                }
                out.push(tag(97, TagValue::Int(handles.len() as i64)));
                for h in handles {
                    out.push(tag(330, TagValue::Str(h.clone())));
                }
            }
            HatchPath::Edge { flags, edges, handles } => {
                out.push(tag(92, TagValue::Int(*flags)));
                out.push(tag(93, TagValue::Int(edges.len() as i64)));
                for edge in edges {
                    match edge {
                        HatchEdge::Line { start, end } => {
                            out.push(tag(72, TagValue::Int(1)));
                            out.push(tag(10, TagValue::Float(start.0)));
                            out.push(tag(20, TagValue::Float(start.1)));
                            out.push(tag(11, TagValue::Float(end.0)));
                            out.push(tag(21, TagValue::Float(end.1)));
                        }
                        HatchEdge::Arc { center, radius, start, end, ccw } => {
                            out.push(tag(72, TagValue::Int(2)));
                            out.push(tag(10, TagValue::Float(center.0)));
                            out.push(tag(20, TagValue::Float(center.1)));
                            out.push(tag(40, TagValue::Float(*radius)));
                            let (s, e) = if *ccw {
                                (*start, *end)
                            } else {
                                (360.0 - end, 360.0 - start)
                            };
                            out.push(tag(50, TagValue::Float(s)));
                            out.push(tag(51, TagValue::Float(e)));
                            out.push(tag(73, TagValue::Int(*ccw as i64)));
                        }
                        _ => {}
                    }
                }
                out.push(tag(97, TagValue::Int(handles.len() as i64)));
                for h in handles {
                    out.push(tag(330, TagValue::Str(h.clone())));
                }
            }
        }
    }
    out
}

/// Mirrors `BoundaryPaths.export_dxf` for MPOLYGON: 91 count then each
/// polyline path as 92, 73 (closed), 72 (has_bulge), 93, vertices.
/// Unlike HATCH there are no 97/330 source handles.
pub fn mpolygon_paths_to_tags(data: &HatchData) -> Vec<serde_json::Value> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let tag = |code: i32, v: TagValue| CompiledItem::Tag(DxfTag::new(code, v)).to_json();
    let mut out = vec![tag(91, TagValue::Int(data.paths.len() as i64))];
    for path in &data.paths {
        match path {
            HatchPath::Polyline { flags, closed, vertices, .. } => {
                let has_bulge = vertices.iter().any(|(_, _, b)| *b != 0.0);
                out.push(tag(92, TagValue::Int(*flags)));
                out.push(tag(73, TagValue::Int(*closed as i64)));
                out.push(tag(72, TagValue::Int(has_bulge as i64)));
                out.push(tag(93, TagValue::Int(vertices.len() as i64)));
                for (x, y, b) in vertices {
                    out.push(tag(10, TagValue::Float(*x)));
                    out.push(tag(20, TagValue::Float(*y)));
                    if has_bulge {
                        out.push(tag(42, TagValue::Float(*b)));
                    }
                }
            }
            // Edge paths hit the preprocess_export gate (out of scope);
            // encode them HATCH-style without handles as a fallback.
            HatchPath::Edge { flags, edges, .. } => {
                out.push(tag(92, TagValue::Int(*flags)));
                out.push(tag(93, TagValue::Int(edges.len() as i64)));
                for edge in edges {
                    match edge {
                        HatchEdge::Line { start, end } => {
                            out.push(tag(72, TagValue::Int(1)));
                            out.push(tag(10, TagValue::Float(start.0)));
                            out.push(tag(20, TagValue::Float(start.1)));
                            out.push(tag(11, TagValue::Float(end.0)));
                            out.push(tag(21, TagValue::Float(end.1)));
                        }
                        HatchEdge::Arc { center, radius, start, end, ccw } => {
                            out.push(tag(72, TagValue::Int(2)));
                            out.push(tag(10, TagValue::Float(center.0)));
                            out.push(tag(20, TagValue::Float(center.1)));
                            out.push(tag(40, TagValue::Float(*radius)));
                            let (s, e) = if *ccw {
                                (*start, *end)
                            } else {
                                (360.0 - end, 360.0 - start)
                            };
                            out.push(tag(50, TagValue::Float(s)));
                            out.push(tag(51, TagValue::Float(e)));
                            out.push(tag(73, TagValue::Int(*ccw as i64)));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    out
}

/// Mirrors `Hatch.export_seeds`: 98 count then 10/20 pairs.
pub fn hatch_seeds_to_tags(seeds: &[(f64, f64)]) -> Vec<serde_json::Value> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let tag = |code: i32, v: TagValue| CompiledItem::Tag(DxfTag::new(code, v)).to_json();
    let mut out = vec![tag(98, TagValue::Int(seeds.len() as i64))];
    for (x, y) in seeds {
        out.push(tag(10, TagValue::Float(*x)));
        out.push(tag(20, TagValue::Float(*y)));
    }
    out
}

/// Result of a HATCH transform: remapped paths, elevation, extrusion.
#[derive(Debug, Clone, PartialEq)]
pub struct HatchTransform {
    pub paths: Vec<HatchPath>,
    pub elevation: f64,
    pub extrusion: Vec3,
    pub seeds: Vec<(f64, f64)>,
}

/// Mirrors `DXFPolygon.transform` for solid-fill hatches: OCS path
/// remap at the stored elevation, elevation/extrusion update. Pattern
/// scaling is out of scope (no pattern cases).
fn json_vec(v: &serde_json::Value) -> Vec3 {
    let arr = v.as_array();
    let x = arr.and_then(|a| a.first()).and_then(|x| x.as_f64()).unwrap_or(0.0);
    let y = arr.and_then(|a| a.get(1)).and_then(|x| x.as_f64()).unwrap_or(0.0);
    let z = arr.and_then(|a| a.get(2)).and_then(|x| x.as_f64()).unwrap_or(0.0);
    Vec3::from_xyz(x, y, z)
}

pub fn transform_hatch(
    data: &HatchData,
    elevation: f64,
    extrusion: Vec3,
    m: &Matrix44,
) -> Result<HatchTransform, String> {
    use dxf_math::ocs::{arc_angle_span_deg, OcsTransform};
    use dxf_math::Ocs;
    // Finite checks: do not mask missing/nonfinite inputs.
    if !elevation.is_finite() || !extrusion.x.is_finite() || !extrusion.y.is_finite() || !extrusion.z.is_finite() {
        return Err("ValueError".into());
    }
    let ocs = OcsTransform::from_extrusion(extrusion, m).map_err(|e| e.name().to_string())?;
    // Convert bulged polylines to edges under non-uniform scaling, matching
    // explode::tx_hatch.
    let mut paths = data.paths.clone();
    if !ocs.scale_uniform {
        for p in paths.iter_mut() {
            if let HatchPath::Polyline { vertices, .. } = p {
                let has_bulge = vertices.iter().any(|v| v.2 != 0.0);
                if has_bulge {
                    let (flags, handles) = match p {
                        HatchPath::Polyline { flags, handles, .. } => (*flags, handles.clone()),
                        _ => (0, Vec::new()),
                    };
                    let j = hatch_path_to_json(p);
                    let converted = crate::ops::polyline_to_edges(&j)?;
                    let mut hp = json_to_hatch_path(&converted)?;
                    if let HatchPath::Edge { flags: f, handles: h, .. } = &mut hp {
                        *f = flags;
                        *h = handles;
                    }
                    *p = hp;
                }
            }
        }
        for p in paths.iter_mut() {
            if let HatchPath::Edge { edges, .. } = p {
                for edge in edges.iter_mut() {
                    if let HatchEdge::Arc { center, radius, start, end, ccw } = edge {
                        *edge = HatchEdge::Ellipse {
                            center: *center,
                            major_axis: (*radius, 0.0),
                            ratio: 1.0,
                            start: *start,
                            end: *end,
                            ccw: *ccw,
                        };
                    }
                }
            }
        }
    }
    for p in paths.iter_mut() {
        match p {
            HatchPath::Polyline { vertices, .. } => {
                let mut out = Vec::new();
                for v in vertices.iter() {
                    let (x, y, bulge) = *v;
                    if bulge != 0.0 && !ocs.scale_uniform {
                        return Err("NonUniformScalingError".into());
                    }
                    let t = ocs.transform_vertex(Vec3::from_xyz(x, y, elevation));
                    out.push((t.x, t.y, bulge));
                }
                if !vertices.is_empty() {
                    *vertices = out;
                }
            }
            HatchPath::Edge { edges, .. } => {
                for edge in edges.iter_mut() {
                    match edge {
                        HatchEdge::Line { start, end } => {
                            for pt in [start, end] {
                                let v = ocs.transform_2d_vertex(Vec3::from_xyz(pt.0, pt.1, 0.0), elevation);
                                *pt = (v.x, v.y);
                            }
                        }
                        HatchEdge::Arc { center, radius, start, end, .. } => {
                            let c = ocs.transform_2d_vertex(Vec3::from_xyz(center.0, center.1, 0.0), elevation);
                            *center = (c.x, c.y);
                            let r = *radius;
                            *radius = ocs.transform_length(Vec3::from_xyz(r, 0.0, 0.0), 1.0);
                            let s = *start;
                            let e = *end;
                            if (arc_angle_span_deg(s, e) - 360.0).abs() >= 1e-9 {
                                *start = ocs.transform_deg_angle(s);
                                *end = ocs.transform_deg_angle(e);
                            } else {
                                let ns = ocs.transform_deg_angle(s);
                                *start = ns;
                                *end = ns + 360.0;
                            }
                        }
                        HatchEdge::Ellipse { center, major_axis, ratio, start, end, .. } => {
                            // Mirror tx_edge ellipse transform.
                            use dxf_math::ellipse::EllipseGeom;
                            let (cx, cy) = *center;
                            let (mx, my) = *major_axis;
                            let r = *ratio;
                            let sa = *start;
                            let ea = *end;
                            let sp = dxf_math::ellipse::angle_to_param(r, sa.to_radians()).unwrap_or(0.0);
                            let ep = dxf_math::ellipse::angle_to_param(r, ea.to_radians()).unwrap_or(0.0);
                            let c = ocs.old_ocs.to_wcs(Vec3::from_xyz(cx, cy, elevation));
                            let major = ocs.old_ocs.to_wcs(Vec3::from_xyz(mx, my, 0.0));
                            let mut eg = EllipseGeom::new(c, major, ocs.old_ocs.uz(), r, sp, ep, true).map_err(|e| e.name().to_string())?;
                            eg.transform(&ocs.m).map_err(|e| e.name().to_string())?;
                            let nc = ocs.new_ocs.from_wcs(eg.center);
                            let nm = ocs.new_ocs.from_wcs(eg.major_axis);
                            *center = (nc.x, nc.y);
                            *major_axis = (nm.x, nm.y);
                            *ratio = eg.ratio;
                            let deg = |p: f64| (dxf_math::ellipse::param_to_angle(eg.ratio, p).to_degrees()).rem_euclid(360.0);
                            let ns = deg(eg.start_param);
                            let mut ne = deg(eg.end_param);
                            if ne.abs() < 1e-12 { ne = 360.0; }
                            *start = ns;
                            *end = ne;
                        }
                        HatchEdge::Spline { data } => {
                            for k in ["control_points", "fit_points"] {
                                if let Some(list) = data.get(k).and_then(|v| v.as_array()).cloned() {
                                    let mut out = Vec::new();
                                    for pt in &list {
                                        let arr = pt.as_array().ok_or("TypeError")?;
                                        let x = arr.get(0).and_then(|v| v.as_f64()).ok_or("TypeError")?;
                                        let y = arr.get(1).and_then(|v| v.as_f64()).ok_or("TypeError")?;
                                        let v = ocs.transform_2d_vertex(Vec3::from_xyz(x, y, 0.0), elevation);
                                        out.push(serde_json::json!([v.x, v.y]));
                                    }
                                    data[k] = serde_json::Value::Array(out);
                                }
                            }
                            for k in ["start_tangent", "end_tangent"] {
                                if data.get(k).map(|v| !v.is_null()).unwrap_or(false) {
                                    let arr = data[k].as_array().ok_or("TypeError")?;
                                    let x = arr.get(0).and_then(|v| v.as_f64()).ok_or("TypeError")?;
                                    let y = arr.get(1).and_then(|v| v.as_f64()).ok_or("TypeError")?;
                                    let v = ocs.transform_direction(Vec3::from_xyz(x, y, elevation));
                                    data[k] = serde_json::json!([v.x, v.y]);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let el = ocs.transform_vertex(Vec3::from_xyz(0.0, 0.0, elevation));
    let new_elev = el.z;
    let new_ext = ocs.new_extrusion();
    // seeds use old elevation
    let mut seeds = Vec::new();
    for (sx, sy) in &data.seeds {
        let t = ocs.transform_2d_vertex(Vec3::from_xyz(*sx, *sy, 0.0), elevation);
        seeds.push((t.x, t.y));
    }
    Ok(HatchTransform {
        paths,
        elevation: new_elev,
        extrusion: new_ext,
        seeds,
    })
}

pub fn hatch_path_to_json(path: &HatchPath) -> serde_json::Value {
    match path {
        HatchPath::Polyline { flags, closed, vertices, handles } => serde_json::json!({
            "type": "polyline",
            "flags": flags,
            "closed": closed,
            "vertices": vertices.iter().map(|(x, y, b)| serde_json::json!([x, y, b])).collect::<Vec<_>>(),
            "handles": handles,
        }),
        HatchPath::Edge { flags, edges, handles } => serde_json::json!({
            "type": "edge",
            "flags": flags,
            "edges": edges.iter().map(|edge| match edge {
                HatchEdge::Line { start, end } => serde_json::json!({
                    "type": "line",
                    "start": [start.0, start.1],
                    "end": [end.0, end.1],
                }),
                HatchEdge::Arc { center, radius, start, end, ccw } => serde_json::json!({
                    "type": "arc",
                    "center": [center.0, center.1],
                    "radius": radius,
                    "start_angle": start,
                    "end_angle": end,
                    "ccw": ccw,
                }),
                HatchEdge::Ellipse { center, major_axis, ratio, start, end, ccw } => serde_json::json!({
                    "type": "ellipse",
                    "center": [center.0, center.1],
                    "major_axis": [major_axis.0, major_axis.1],
                    "ratio": ratio,
                    "start_angle": start,
                    "end_angle": end,
                    "ccw": ccw,
                }),
                HatchEdge::Spline { data } => data.clone(),
            }).collect::<Vec<_>>(),
            "handles": handles,
        }),
    }
}

pub fn json_to_hatch_path(v: &serde_json::Value) -> Result<HatchPath, String> {
    match v.get("type").and_then(|t| t.as_str()) {
        Some("polyline") => {
            let flags = v.get("flags").and_then(|x| x.as_i64()).unwrap_or(0);
            let closed = v.get("closed").and_then(|x| x.as_bool()).unwrap_or(true);
            let handles = v.get("handles").and_then(|x| x.as_array()).cloned().unwrap_or_default()
                .iter().filter_map(|h| h.as_str().map(|s| s.to_string())).collect();
            let vertices = v.get("vertices").and_then(|x| x.as_array()).cloned().unwrap_or_default()
                .iter().filter_map(|vv| {
                    let a = vv.as_array()?;
                    Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(|b| b.as_f64()).unwrap_or(0.0)))
                }).collect();
            Ok(HatchPath::Polyline { flags, closed, vertices, handles })
        }
        Some("edge") => {
            let flags = v.get("flags").and_then(|x| x.as_i64()).unwrap_or(0);
            let handles = v.get("handles").and_then(|x| x.as_array()).cloned().unwrap_or_default()
                .iter().filter_map(|h| h.as_str().map(|s| s.to_string())).collect();
            let edges_json = v.get("edges").and_then(|x| x.as_array()).cloned().unwrap_or_default();
            let mut edges = Vec::new();
            for ej in &edges_json {
                let ty = ej.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match ty {
                    "line" => {
                        let start = (ej.get("start").and_then(|a| a.get(0)).and_then(|x| x.as_f64()).unwrap_or(0.0),
                                     ej.get("start").and_then(|a| a.get(1)).and_then(|x| x.as_f64()).unwrap_or(0.0));
                        let end = (ej.get("end").and_then(|a| a.get(0)).and_then(|x| x.as_f64()).unwrap_or(0.0),
                                   ej.get("end").and_then(|a| a.get(1)).and_then(|x| x.as_f64()).unwrap_or(0.0));
                        edges.push(HatchEdge::Line { start, end });
                    }
                    "arc" => {
                        let center = (ej.get("center").and_then(|a| a.get(0)).and_then(|x| x.as_f64()).unwrap_or(0.0),
                                       ej.get("center").and_then(|a| a.get(1)).and_then(|x| x.as_f64()).unwrap_or(0.0));
                        let radius = ej.get("radius").and_then(|x| x.as_f64()).unwrap_or(0.0);
                        let start = ej.get("start_angle").or_else(|| ej.get("start")).and_then(|x| x.as_f64()).unwrap_or(0.0);
                        let end = ej.get("end_angle").or_else(|| ej.get("end")).and_then(|x| x.as_f64()).unwrap_or(0.0);
                        let ccw = ej.get("ccw").and_then(|x| x.as_bool()).unwrap_or(true);
                        edges.push(HatchEdge::Arc { center, radius, start, end, ccw });
                    }
                    "ellipse" => {
                        let center = (ej.get("center").and_then(|a| a.get(0)).and_then(|x| x.as_f64()).unwrap_or(0.0),
                                       ej.get("center").and_then(|a| a.get(1)).and_then(|x| x.as_f64()).unwrap_or(0.0));
                        let major_axis = (ej.get("major_axis").and_then(|a| a.get(0)).and_then(|x| x.as_f64()).unwrap_or(0.0),
                                           ej.get("major_axis").and_then(|a| a.get(1)).and_then(|x| x.as_f64()).unwrap_or(0.0));
                        let ratio = ej.get("ratio").and_then(|x| x.as_f64()).unwrap_or(1.0);
                        let start = ej.get("start_angle").or_else(|| ej.get("start")).and_then(|x| x.as_f64()).unwrap_or(0.0);
                        let end = ej.get("end_angle").or_else(|| ej.get("end")).and_then(|x| x.as_f64()).unwrap_or(0.0);
                        let ccw = ej.get("ccw").and_then(|x| x.as_bool()).unwrap_or(true);
                        edges.push(HatchEdge::Ellipse { center, major_axis, ratio, start, end, ccw });
                    }
                    "spline" => {
                        edges.push(HatchEdge::Spline { data: ej.clone() });
                    }
                    _ => return Err("TypeError".into()),
                }
            }
            Ok(HatchPath::Edge { flags, edges, handles })
        }
        _ => Err("TypeError".into()),
    }
}

/// DIMENSION state for the OCS/WCS split transform.
#[derive(Debug, Clone, PartialEq)]
pub struct DimensionState {
    pub text_midpoint: Option<Vec3>,
    pub defpoint5: Option<Vec3>,
    pub insert: Option<Vec3>,
    pub text_rotation: Option<f64>,
    pub horizontal_direction: Option<f64>,
    pub angle: Option<f64>,
    pub defpoint: Option<Vec3>,
    pub defpoint2: Option<Vec3>,
    pub defpoint3: Option<Vec3>,
    pub defpoint4: Option<Vec3>,
    pub extrusion: Vec3,
}

/// Mirrors `Dimension.transform(m)`: OCS remap of text_midpoint,
/// defpoint5, insert + angles; WCS remap of defpoints; extrusion update.
/// Block-content transform needs a document and is out of scope.
pub fn transform_dimension(state: DimensionState, m: &Matrix44) -> Result<DimensionState, String> {
    use dxf_math::{Ocs, OcsTransform};
    let ocs = OcsTransform::from_extrusion(state.extrusion, m).map_err(|e| e.name().to_string())?;
    if !ocs.scale_uniform {
        return Err("NonUniformScalingError".to_string());
    }
    // Without `insert`, Dimension.transform requires `text_midpoint`.
    if state.insert.is_none() && state.text_midpoint.is_none() {
        return Err("DXFStructureError".to_string());
    }
    let vtx = |p: Vec3| ocs.transform_vertex(p);
    let wcs = |p: Vec3| {
        let t = m.transform(p.x, p.y, p.z);
        Vec3::from_xyz(t[0], t[1], t[2])
    };
    Ok(DimensionState {
        text_midpoint: state.text_midpoint.map(vtx),
        defpoint5: state.defpoint5.map(vtx),
        insert: state.insert.map(vtx),
        text_rotation: state.text_rotation.map(|a| ocs.transform_deg_angle(a)),
        horizontal_direction: state.horizontal_direction.map(|a| ocs.transform_deg_angle(a)),
        angle: state.angle.map(|a| ocs.transform_deg_angle(a)),
        defpoint: state.defpoint.map(wcs),
        defpoint2: state.defpoint2.map(wcs),
        defpoint3: state.defpoint3.map(wcs),
        defpoint4: state.defpoint4.map(wcs),
        extrusion: ocs.new_extrusion(),
    })
}

/// POLYLINE vertex: OCS location plus optional widths/bulge.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PolyVertex {
    pub location: Vec3,
    pub start_width: Option<f64>,
    pub end_width: Option<f64>,
    pub bulge: Option<f64>,
    pub flags: i64,
}

/// POLYLINE mode from flags, selecting the export marker.
pub fn polyline_mode(flags: i64) -> &'static str {
    if flags & 8 != 0 {
        "AcDb3dPolyline"
    } else if flags & 16 != 0 {
        "AcDbPolygonMesh"
    } else if flags & 64 != 0 {
        "AcDbPolyFaceMesh"
    } else {
        "AcDb2dPolyline"
    }
}

/// Vertex mode marker from vertex flags (2D/3D covered; mesh and face
/// records fall back to the 2D marker and are out of scope).
pub fn poly_vertex_mode(flags: i64) -> &'static str {
    if flags & 32 != 0 {
        "AcDb3dPolylineVertex"
    } else {
        "AcDb2dVertex"
    }
}

/// Mirrors `Polyline.transform` for 2D polylines: OCS vertex remap with
/// the bulge-gated uniform check, elevation fold, width/thickness/
/// extrusion update.
pub fn transform_polyline_2d(
    vertices: &[PolyVertex],
    elevation: Vec3,
    default_start_width: Option<f64>,
    default_end_width: Option<f64>,
    thickness: Option<f64>,
    extrusion: Vec3,
    m: &Matrix44,
) -> Result<Polyline2dTransform, String> {
    use dxf_math::{Ocs, OcsTransform};
    let ocs = OcsTransform::from_extrusion(extrusion, m).map_err(|e| e.name().to_string())?;
    let has_arc = vertices.iter().any(|v| v.bulge.is_some_and(|b| b != 0.0));
    if !ocs.scale_uniform && has_arc {
        return Err("NonUniformScalingError".to_string());
    }
    let z = elevation.z;
    let mut out = Vec::with_capacity(vertices.len());
    for v in vertices {
        // Older files may lack z: replace with elevation like the oracle.
        let loc = Vec3::from_xyz(v.location.x, v.location.y, z);
        let t = ocs.transform_vertex(loc);
        out.push(PolyVertex {
            location: t,
            start_width: v.start_width.map(|w| ocs.transform_width(w)),
            end_width: v.end_width.map(|w| ocs.transform_width(w)),
            bulge: v.bulge,
            flags: v.flags,
        });
    }
    let new_elevation = out.first().map(|v| Vec3::from_xyz(0.0, 0.0, v.location.z)).unwrap_or(elevation);
    Ok(Polyline2dTransform {
        vertices: out,
        elevation: new_elevation,
        default_start_width: default_start_width.map(|w| ocs.transform_width(w)),
        default_end_width: default_end_width.map(|w| ocs.transform_width(w)),
        thickness: thickness.map(|t| ocs.transform_thickness(t)),
        extrusion: ocs.new_extrusion(),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Polyline2dTransform {
    pub vertices: Vec<PolyVertex>,
    pub elevation: Vec3,
    pub default_start_width: Option<f64>,
    pub default_end_width: Option<f64>,
    pub thickness: Option<f64>,
    pub extrusion: Vec3,
}

/// MLINE vertex: location + line/miter directions + param groups.
#[derive(Debug, Clone, PartialEq)]
pub struct MLineVertex {
    pub location: Vec3,
    pub line_direction: Vec3,
    pub miter_direction: Vec3,
    pub line_params: Vec<Vec<f64>>,
    pub fill_params: Vec<Vec<f64>>,
}

/// Mirrors `MLineVertex.load`: fold an 11-split tag group.
pub fn mline_vertex_from_tags(items: &[dxf_codec::text::CompiledItem]) -> MLineVertex {
    use dxf_codec::tag::TagValue;
    use dxf_codec::text::CompiledItem;
    let num = |v: &TagValue| match v {
        TagValue::Int(n) => *n as f64,
        TagValue::Float(x) => *x,
        TagValue::Str(s) => s.parse().unwrap_or(0.0),
    };
    let mut vtx = MLineVertex {
        location: Vec3::from_xyz(0.0, 0.0, 0.0),
        line_direction: Vec3::from_xyz(1.0, 0.0, 0.0),
        miter_direction: Vec3::from_xyz(0.0, 1.0, 0.0),
        line_params: Vec::new(),
        fill_params: Vec::new(),
    };
    let pt = |items: &[CompiledItem], i: &mut usize| -> Vec3 {
        // 3D point: scalar triple or merged Vertex.
        match items.get(*i) {
            Some(CompiledItem::Vertex(v)) => {
                *i += 1;
                Vec3::from_xyz(
                    v.coords.first().copied().unwrap_or(0.0),
                    v.coords.get(1).copied().unwrap_or(0.0),
                    v.coords.get(2).copied().unwrap_or(0.0),
                )
            }
            _ => Vec3::from_xyz(0.0, 0.0, 0.0),
        }
    };
    let mut i = 0usize;
    let mut line_group: Vec<f64> = Vec::new();
    let mut line_need = 0usize;
    let mut fill_group: Vec<f64> = Vec::new();
    let mut fill_need = 0usize;
    while i < items.len() {
        match &items[i] {
            CompiledItem::Tag(t) if t.code == 11 => {
                // Location may be scalar triple or merged vertex handled below.
                i += 1;
                let mut coords = vec![hatch_num(&t.value)];
                while coords.len() < 3 {
                    match items.get(i) {
                        Some(CompiledItem::Tag(st)) if st.code == 11 + 10 * coords.len() as i32 => {
                            coords.push(hatch_num(&st.value));
                            i += 1;
                        }
                        _ => break,
                    }
                }
                // Codes 11/21/31: y code = 21, z code = 31.
                vtx.location = Vec3::from_xyz(
                    coords.first().copied().unwrap_or(0.0),
                    coords.get(1).copied().unwrap_or(0.0),
                    coords.get(2).copied().unwrap_or(0.0),
                );
                let _ = pt;
            }
            CompiledItem::Vertex(v) if v.code == 11 => {
                vtx.location = Vec3::from_xyz(
                    v.coords.first().copied().unwrap_or(0.0),
                    v.coords.get(1).copied().unwrap_or(0.0),
                    v.coords.get(2).copied().unwrap_or(0.0),
                );
                i += 1;
            }
            CompiledItem::Vertex(v) if v.code == 12 => {
                vtx.line_direction = Vec3::from_xyz(
                    v.coords.first().copied().unwrap_or(1.0),
                    v.coords.get(1).copied().unwrap_or(0.0),
                    v.coords.get(2).copied().unwrap_or(0.0),
                );
                i += 1;
            }
            CompiledItem::Vertex(v) if v.code == 13 => {
                vtx.miter_direction = Vec3::from_xyz(
                    v.coords.first().copied().unwrap_or(0.0),
                    v.coords.get(1).copied().unwrap_or(1.0),
                    v.coords.get(2).copied().unwrap_or(0.0),
                );
                i += 1;
            }
            CompiledItem::Tag(t) if t.code == 12 || t.code == 13 => {
                // Scalar direction components without merge; collect triple.
                let base = t.code;
                let mut coords = vec![num(&t.value)];
                i += 1;
                while coords.len() < 3 {
                    match items.get(i) {
                        Some(CompiledItem::Tag(st)) if st.code == base + 10 * coords.len() as i32 => {
                            coords.push(num(&st.value));
                            i += 1;
                        }
                        _ => break,
                    }
                }
                let p = Vec3::from_xyz(
                    coords.first().copied().unwrap_or(0.0),
                    coords.get(1).copied().unwrap_or(0.0),
                    coords.get(2).copied().unwrap_or(0.0),
                );
                if base == 12 {
                    vtx.line_direction = p;
                } else {
                    vtx.miter_direction = p;
                }
            }
            CompiledItem::Tag(t) if t.code == 74 => {
                line_need = hatch_num(&t.value) as usize;
                if line_need == 0 {
                    vtx.line_params.push(Vec::new());
                } else {
                    line_group = Vec::new();
                }
                i += 1;
            }
            CompiledItem::Tag(t) if t.code == 41 => {
                line_group.push(hatch_num(&t.value));
                if line_group.len() >= line_need && line_need > 0 {
                    // Oracle appends when count hits zero; extra 41s
                    // would start miscounting, but well-formed data
                    // matches counts exactly.
                    vtx.line_params.push(std::mem::take(&mut line_group));
                    line_need = 0;
                }
                i += 1;
            }
            CompiledItem::Tag(t) if t.code == 75 => {
                fill_need = hatch_num(&t.value) as usize;
                if fill_need == 0 {
                    vtx.fill_params.push(Vec::new());
                } else {
                    fill_group = Vec::new();
                }
                i += 1;
            }
            CompiledItem::Tag(t) if t.code == 42 => {
                fill_group.push(hatch_num(&t.value));
                if fill_group.len() >= fill_need && fill_need > 0 {
                    vtx.fill_params.push(std::mem::take(&mut fill_group));
                    fill_need = 0;
                }
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    vtx
}

/// Split AcDbMline items at 11 tags into per-vertex groups; returns
/// (leading scalars, vertex groups). Stops scalars at the first 11.
pub fn mline_partition(
    items: &[dxf_codec::text::CompiledItem],
) -> (Vec<dxf_codec::text::CompiledItem>, Vec<Vec<dxf_codec::text::CompiledItem>>) {
    use dxf_codec::text::CompiledItem;
    let mut scalars = Vec::new();
    let mut i = 0usize;
    while i < items.len() {
        match &items[i] {
            CompiledItem::Tag(t) if t.code == 11 => break,
            CompiledItem::Vertex(v) if v.code == 11 => break,
            _ => {
                scalars.push(items[i].clone());
                i += 1;
            }
        }
    }
    let mut groups = Vec::new();
    while i < items.len() {
        let mut g = Vec::new();
        // First item starts the vertex.
        g.push(items[i].clone());
        i += 1;
        while i < items.len() {
            match &items[i] {
                CompiledItem::Tag(t) if t.code == 11 => break,
                CompiledItem::Vertex(v) if v.code == 11 => break,
                _ => {
                    g.push(items[i].clone());
                    i += 1;
                }
            }
        }
        groups.push(g);
    }
    (scalars, groups)
}

/// Mirrors `MLineVertex.export_dxf`.
pub fn mline_vertex_to_tags(v: &MLineVertex) -> Vec<serde_json::Value> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let tag = |code: i32, x: TagValue| CompiledItem::Tag(DxfTag::new(code, x)).to_json();
    let mut out = vec![
        tag(11, TagValue::Float(v.location.x)),
        tag(21, TagValue::Float(v.location.y)),
        tag(31, TagValue::Float(v.location.z)),
        tag(12, TagValue::Float(v.line_direction.x)),
        tag(22, TagValue::Float(v.line_direction.y)),
        tag(32, TagValue::Float(v.line_direction.z)),
        tag(13, TagValue::Float(v.miter_direction.x)),
        tag(23, TagValue::Float(v.miter_direction.y)),
        tag(33, TagValue::Float(v.miter_direction.z)),
    ];
    for k in 0..v.line_params.len().max(v.fill_params.len()) {
        let lp = v.line_params.get(k).cloned().unwrap_or_default();
        let fp = v.fill_params.get(k).cloned().unwrap_or_default();
        out.push(tag(74, TagValue::Int(lp.len() as i64)));
        for x in &lp {
            out.push(tag(41, TagValue::Float(*x)));
        }
        out.push(tag(75, TagValue::Int(fp.len() as i64)));
        for x in &fp {
            out.push(tag(42, TagValue::Float(*x)));
        }
    }
    out
}

/// IMAGE boundary path: 2D pixel coordinates.
pub fn image_boundary_from_tags(items: &[dxf_codec::text::CompiledItem]) -> Vec<(f64, f64)> {
    use dxf_codec::text::CompiledItem;
    let mut out = Vec::new();
    let mut pending: Option<f64> = None;
    for item in items {
        match item {
            CompiledItem::Tag(t) if t.code == 14 => {
                if let Some(x) = pending.take() {
                    out.push((x, 0.0));
                }
                pending = Some(hatch_num(&t.value));
            }
            CompiledItem::Tag(t) if t.code == 24 => {
                let x = pending.take().unwrap_or(0.0);
                out.push((x, hatch_num(&t.value)));
            }
            CompiledItem::Vertex(v) if v.code == 14 => {
                out.push((
                    v.coords.first().copied().unwrap_or(0.0),
                    v.coords.get(1).copied().unwrap_or(0.0),
                ));
            }
            _ => {}
        }
    }
    if let Some(x) = pending.take() {
        out.push((x, 0.0));
    }
    out
}

/// Mirrors `ImageBase.export_boundary_path`: 14/24 pairs.
pub fn image_boundary_to_tags(boundary: &[(f64, f64)]) -> Vec<serde_json::Value> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let mut out = Vec::new();
    for (x, y) in boundary {
        out.push(CompiledItem::Tag(DxfTag::new(14, TagValue::Float(*x))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(24, TagValue::Float(*y))).to_json());
    }
    out
}

/// UNDERLAY boundary path: raw 3D values like the oracle stores them
/// (`tag.value` for code 11), exported as 11/21 pairs.
pub fn underlay_boundary_from_tags(items: &[dxf_codec::text::CompiledItem]) -> Vec<(f64, f64, f64)> {
    use dxf_codec::text::CompiledItem;
    let mut out = Vec::new();
    let mut cur = (0.0f64, 0.0f64, 0.0f64);
    let mut have = false;
    for item in items {
        match item {
            CompiledItem::Tag(t) if t.code == 11 => {
                if have {
                    out.push(cur);
                }
                cur = (hatch_num(&t.value), 0.0, 0.0);
                have = true;
            }
            CompiledItem::Tag(t) if t.code == 21 => {
                cur.1 = hatch_num(&t.value);
            }
            CompiledItem::Tag(t) if t.code == 31 => {
                cur.2 = hatch_num(&t.value);
            }
            CompiledItem::Vertex(v) if v.code == 11 => {
                out.push((
                    v.coords.first().copied().unwrap_or(0.0),
                    v.coords.get(1).copied().unwrap_or(0.0),
                    v.coords.get(2).copied().unwrap_or(0.0),
                ));
                have = false;
            }
            _ => {}
        }
    }
    if have {
        out.push(cur);
    }
    out
}

/// Mirrors `Underlay.export_boundary_path`: 11/21 pairs (`vertex[:2]`).
pub fn underlay_boundary_to_tags(boundary: &[(f64, f64, f64)]) -> Vec<serde_json::Value> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let mut out = Vec::new();
    for (x, y, _) in boundary {
        out.push(CompiledItem::Tag(DxfTag::new(11, TagValue::Float(*x))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(21, TagValue::Float(*y))).to_json());
    }
    out
}

/// MESH packed data: vertices (92/10s), faces (93/90 leader+index runs),
/// edges (94/90 pairs), creases (95/140 floats).
#[derive(Debug, Clone, Default)]
pub struct MeshData {
    pub vertices: Vec<[f64; 3]>,
    pub faces: Vec<Vec<i64>>,
    pub edges: Vec<(i64, i64)>,
    pub creases: Vec<f64>,
}

fn mesh_int(v: &dxf_codec::tag::TagValue) -> i64 {
    use dxf_codec::tag::TagValue;
    match v {
        TagValue::Int(n) => *n,
        TagValue::Float(x) => *x as i64,
        TagValue::Str(s) => s.parse().unwrap_or(0),
    }
}

/// Mirrors `Mesh.load_mesh_data`: consecutive-tag runs after each count.
pub fn mesh_data_from_tags(items: &[dxf_codec::text::CompiledItem]) -> MeshData {
    use dxf_codec::text::CompiledItem;
    let mut data = MeshData::default();
    // Flatten to (code, value) pairs; vertices arrive as Vertex items.
    enum Flat<'a> {
        Tag(i32, &'a dxf_codec::tag::TagValue),
        Vtx(&'a Vec<f64>),
    }
    let mut flat: Vec<Flat> = Vec::new();
    for item in items {
        match item {
            CompiledItem::Tag(t) => flat.push(Flat::Tag(t.code, &t.value)),
            CompiledItem::Vertex(v) if v.code == 10 => flat.push(Flat::Vtx(&v.coords)),
            _ => {}
        }
    }
    let mut i = 0;
    while i < flat.len() {
        match &flat[i] {
            Flat::Tag(92, v) => {
                let n = mesh_int(v) as usize;
                i += 1;
                for _ in 0..n {
                    if let Some(Flat::Vtx(c)) = flat.get(i) {
                        data.vertices.push([
                            c.first().copied().unwrap_or(0.0),
                            c.get(1).copied().unwrap_or(0.0),
                            c.get(2).copied().unwrap_or(0.0),
                        ]);
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            Flat::Tag(93, _) => {
                i += 1;
                // Face list: leader 90 (count) then index 90s, to end of run.
                let mut rest: Vec<i64> = Vec::new();
                while let Some(Flat::Tag(90, v)) = flat.get(i) {
                    rest.push(mesh_int(v));
                    i += 1;
                }
                let mut j = 0;
                while j < rest.len() {
                    let n = rest[j] as usize;
                    j += 1;
                    let mut face = Vec::new();
                    for _ in 0..n {
                        if j < rest.len() {
                            face.push(rest[j]);
                            j += 1;
                        }
                    }
                    if !face.is_empty() || n == 0 {
                        data.faces.push(face);
                    }
                }
            }
            Flat::Tag(94, _) => {
                i += 1;
                let mut cur: Vec<i64> = Vec::new();
                while let Some(Flat::Tag(90, v)) = flat.get(i) {
                    cur.push(mesh_int(v));
                    i += 1;
                }
                let mut j = 0;
                while j + 1 < cur.len() {
                    data.edges.push((cur[j], cur[j + 1]));
                    j += 2;
                }
            }
            Flat::Tag(95, _) => {
                i += 1;
                while let Some(Flat::Tag(140, v)) = flat.get(i) {
                    data.creases.push(hatch_num(v));
                    i += 1;
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    data
}

/// Mirrors `Mesh.export_mesh_data` + override count: 92/vertices,
/// 93/faces, 94/edges, 95 + edge-matched 140s, trailing 90/0.
pub fn mesh_data_to_tags(data: &MeshData) -> Vec<serde_json::Value> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let mut out = Vec::new();
    out.push(CompiledItem::Tag(DxfTag::new(92, TagValue::Int(data.vertices.len() as i64))).to_json());
    for v in &data.vertices {
        out.push(CompiledItem::Tag(DxfTag::new(10, TagValue::Float(v[0]))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(20, TagValue::Float(v[1]))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(30, TagValue::Float(v[2]))).to_json());
    }
    let tag_count: usize = data.faces.iter().map(|f| 1 + f.len()).sum();
    out.push(CompiledItem::Tag(DxfTag::new(93, TagValue::Int(tag_count as i64))).to_json());
    for face in &data.faces {
        out.push(CompiledItem::Tag(DxfTag::new(90, TagValue::Int(face.len() as i64))).to_json());
        for idx in face {
            out.push(CompiledItem::Tag(DxfTag::new(90, TagValue::Int(*idx))).to_json());
        }
    }
    out.push(CompiledItem::Tag(DxfTag::new(94, TagValue::Int(data.edges.len() as i64))).to_json());
    for (a, b) in &data.edges {
        out.push(CompiledItem::Tag(DxfTag::new(90, TagValue::Int(*a))).to_json());
        out.push(CompiledItem::Tag(DxfTag::new(90, TagValue::Int(*b))).to_json());
    }
    // Edge-matched crease fixup like `_fixed_crease_values`.
    let mut creases = data.creases.clone();
    creases.truncate(data.edges.len());
    while creases.len() < data.edges.len() {
        creases.push(0.0);
    }
    out.push(CompiledItem::Tag(DxfTag::new(95, TagValue::Int(data.edges.len() as i64))).to_json());
    for c in &creases {
        out.push(CompiledItem::Tag(DxfTag::new(140, TagValue::Float(*c))).to_json());
    }
    out.push(CompiledItem::Tag(DxfTag::new(90, TagValue::Int(0))).to_json());
    out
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
    let ocs = OcsTransform::from_extrusion(extrusion, m).map_err(|e| e.name().to_string())?;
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

/// MULTILEADER side storage: the CONTEXT_DATA block (300..301) rides
/// through as opaque triples, verbatim like the oracle re-export; the
/// arrow_heads (94/345) and block_attribs (330/177/44/302) repeat groups
/// parse into packed structs. Mirrors `MultiLeader.extract_context_data`,
/// `extract_arrow_heads` and `extract_block_attribs`
/// (`src/ezdxf/entities/mleader.py`). Transform is out of scope: the
/// geometry lives in the opaque context.
#[derive(Debug, Clone, PartialEq)]
pub struct MLeaderHead {
    pub index: i64,
    pub handle: String,
}

/// Mirrors `AttribData(handle, index, width, text)`.
#[derive(Debug, Clone, PartialEq)]
pub struct MLeaderAttrib {
    pub handle: String,
    pub index: i64,
    pub width: f64,
    pub text: String,
}

fn mleader_code(item: &dxf_codec::text::CompiledItem) -> i32 {
    use dxf_codec::text::CompiledItem;
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

fn mleader_value(item: &dxf_codec::text::CompiledItem) -> Option<dxf_codec::tag::TagValue> {
    use dxf_codec::text::CompiledItem;
    match item {
        CompiledItem::Tag(t) => Some(t.value.clone()),
        _ => None,
    }
}

fn mleader_int(value: &dxf_codec::tag::TagValue) -> i64 {
    use dxf_codec::tag::TagValue;
    match value {
        TagValue::Int(n) => *n,
        TagValue::Float(x) => *x as i64,
        TagValue::Str(s) => s.parse().unwrap_or(0),
    }
}

fn mleader_num(value: &dxf_codec::tag::TagValue) -> f64 {
    use dxf_codec::tag::TagValue;
    match value {
        TagValue::Int(n) => *n as f64,
        TagValue::Float(x) => *x,
        TagValue::Str(s) => s.parse().unwrap_or(0.0),
    }
}

fn mleader_str(value: &dxf_codec::tag::TagValue) -> String {
    use dxf_codec::tag::TagValue;
    match value {
        TagValue::Str(s) => s.clone(),
        TagValue::Int(n) => n.to_string(),
        TagValue::Float(x) => x.to_string(),
    }
}

/// Partition one AcDbMLeader group into (scalars, context triples,
/// arrow heads, block attribs), removing the side storage from the
/// generic load stream like the oracle extractors do.
pub fn mleader_partition(
    items: &[dxf_codec::text::CompiledItem],
) -> (
    Vec<dxf_codec::text::CompiledItem>,
    Vec<serde_json::Value>,
    Vec<MLeaderHead>,
    Vec<MLeaderAttrib>,
) {
    let mut scalars: Vec<dxf_codec::text::CompiledItem> = items.to_vec();
    // Context: first 300 through the next 301, verbatim. Vertices
    // expand to component tags like TagCollector.write_vertex does, so
    // the stored triples match the oracle freeze shape.
    let mut context: Vec<serde_json::Value> = Vec::new();
    if let Some(start) = scalars.iter().position(|i| mleader_code(i) == 300) {
        if let Some(rel) = scalars[start..].iter().position(|i| mleader_code(i) == 301) {
            let end = start + rel;
            context = mleader_context_triples(&scalars[start..=end]);
            scalars.drain(start..=end);
        }
    }
    // Arrow heads: consecutive {94, 345} from the first 94; each 345
    // closes one head (index defaults 0, handle defaults "0").
    let mut heads: Vec<MLeaderHead> = Vec::new();
    if let Some(start) = scalars.iter().position(|i| mleader_code(i) == 94) {
        let mut len = 0;
        while scalars
            .get(start + len)
            .is_some_and(|i| matches!(mleader_code(i), 94 | 345))
        {
            len += 1;
        }
        let mut index: i64 = 0;
        for item in &scalars[start..start + len] {
            if let Some(v) = mleader_value(item) {
                match mleader_code(item) {
                    94 => index = mleader_int(&v),
                    345 => {
                        // A 345 tag always carries the handle, like the
                        // oracle collector read at store time.
                        heads.push(MLeaderHead { index, handle: mleader_str(&v) });
                        index = 0;
                    }
                    _ => {}
                }
            }
        }
        scalars.drain(start..start + len);
    }
    // Block attribs: consecutive {330, 177, 44, 302} from the first 330;
    // a new 330 with a pending collector closes one attrib, as does the
    // end of the run.
    let mut attribs: Vec<MLeaderAttrib> = Vec::new();
    if let Some(start) = scalars.iter().position(|i| mleader_code(i) == 330) {
        let mut len = 0;
        while scalars
            .get(start + len)
            .is_some_and(|i| matches!(mleader_code(i), 330 | 177 | 44 | 302))
        {
            len += 1;
        }
        let mut pending: Option<MLeaderAttrib> = None;
        let mut store = |slot: &mut Option<MLeaderAttrib>| {
            if let Some(a) = slot.take() {
                attribs.push(a);
            }
        };
        for item in &scalars[start..start + len] {
            let code = mleader_code(item);
            let Some(v) = mleader_value(item) else { continue };
            if code == 330 && pending.is_some() {
                store(&mut pending);
            }
            let mut entry = pending.take().unwrap_or(MLeaderAttrib {
                handle: "0".to_string(),
                index: 0,
                width: 1.0,
                text: String::new(),
            });
            match code {
                330 => entry.handle = mleader_str(&v),
                177 => entry.index = mleader_int(&v),
                44 => entry.width = mleader_num(&v),
                302 => entry.text = mleader_str(&v),
                _ => {}
            }
            pending = Some(entry);
        }
        store(&mut pending);
        scalars.drain(start..start + len);
    }
    (scalars, context, heads, attribs)
}

/// Expand one context slice to freeze-shaped triples: plain tags map
/// directly, vertices expand to code/code+10/code+20 component tags like
/// `TagCollector.write_vertex` does on the oracle side.
pub fn mleader_context_triples(
    items: &[dxf_codec::text::CompiledItem],
) -> Vec<serde_json::Value> {
    use dxf_codec::text::CompiledItem;
    use serde_json::json;
    let mut out = Vec::new();
    for item in items {
        match item {
            CompiledItem::Vertex(v) => {
                for (i, x) in v.coords.iter().enumerate() {
                    out.push(json!(["tag", v.code + 10 * i as i32, x]));
                }
            }
            _ => out.push(item.to_json()),
        }
    }
    out
}

/// Default MLeaderContext export triples (no leaders, no mtext/block
/// content), matching a fresh oracle entity at the latest version; the
/// runner strips 272/273 for writers below R2010.
pub fn mleader_default_context() -> Vec<serde_json::Value> {
    use serde_json::json;
    vec![
        json!(["tag", 300, "CONTEXT_DATA{"]),
        json!(["tag", 40, 1.0]),
        json!(["tag", 10, 0.0]),
        json!(["tag", 20, 0.0]),
        json!(["tag", 30, 0.0]),
        json!(["tag", 41, 4.0]),
        json!(["tag", 140, 4.0]),
        json!(["tag", 145, 2.0]),
        json!(["tag", 174, 1]),
        json!(["tag", 175, 1]),
        json!(["tag", 176, 0]),
        json!(["tag", 177, 0]),
        json!(["tag", 290, 0]),
        json!(["tag", 296, 0]),
        json!(["tag", 110, 0.0]),
        json!(["tag", 120, 0.0]),
        json!(["tag", 130, 0.0]),
        json!(["tag", 111, 1.0]),
        json!(["tag", 121, 0.0]),
        json!(["tag", 131, 0.0]),
        json!(["tag", 112, 0.0]),
        json!(["tag", 122, 1.0]),
        json!(["tag", 132, 0.0]),
        json!(["tag", 297, 0]),
        json!(["tag", 272, 9]),
        json!(["tag", 273, 9]),
        json!(["tag", 301, "}"]),
    ]
}

/// Mirrors the R2010 gate on the context tail (`MLeaderContext.export_dxf`):
/// 272/273 stay only for R2010+ writers.
pub fn mleader_context_for_version(
    context: &[serde_json::Value],
    writer_version: &str,
) -> Vec<serde_json::Value> {
    if writer_version >= "AC1024" {
        return context.to_vec();
    }
    context
        .iter()
        .filter(|t| {
            t.as_array()
                .and_then(|a| a.get(1))
                .and_then(|c| c.as_i64())
                .is_none_or(|c| c != 272 && c != 273)
        })
        .cloned()
        .collect()
}

/// Mirrors `Material.load_matrices` + `fetch_matrix`: consecutive
/// 16-float runs at the matrix codes fold out of the load stream into
/// side storage. Code 43 holds two matrices (diffuse first, normal
/// last); only full 16-runs parse, anything shorter stays scalar.
pub fn material_matrices_from_tags(
    items: &[dxf_codec::text::CompiledItem],
    slots: &[(String, i32)],
) -> (
    Vec<dxf_codec::text::CompiledItem>,
    Vec<Option<Vec<f64>>>,
) {
    use dxf_codec::text::CompiledItem;
    const CODES: [i32; 6] = [43, 47, 49, 142, 144, 147];
    let num_of = |t: &dxf_codec::tag::DxfTag| match &t.value {
        dxf_codec::tag::TagValue::Float(x) => Some(*x),
        dxf_codec::tag::TagValue::Int(n) => Some(*n as f64),
        _ => None,
    };
    let mut scalars = Vec::new();
    let mut runs: Vec<(i32, Vec<f64>)> = Vec::new();
    let mut cur_code: Option<i32> = None;
    let mut cur_vals: Vec<f64> = Vec::new();
    let mut flush = |code: &mut Option<i32>, vals: &mut Vec<f64>| {
        if vals.len() == 16 {
            runs.push((code.unwrap_or(0), std::mem::take(vals)));
        } else {
            vals.clear();
        }
        *code = None;
    };
    for item in items {
        match item {
            CompiledItem::Tag(t) if CODES.contains(&t.code) => {
                if cur_code != Some(t.code) {
                    flush(&mut cur_code, &mut cur_vals);
                    cur_code = Some(t.code);
                }
                if let Some(x) = num_of(t) {
                    cur_vals.push(x);
                }
            }
            _ => {
                flush(&mut cur_code, &mut cur_vals);
                scalars.push(item.clone());
            }
        }
    }
    flush(&mut cur_code, &mut cur_vals);
    // Assign runs to slots in order; code-43 runs go diffuse first,
    // normal last (fetch_matrix order).
    let mut by_code: std::collections::HashMap<i32, Vec<Vec<f64>>> =
        std::collections::HashMap::new();
    for (code, vals) in runs {
        by_code.entry(code).or_default().push(vals);
    }
    let mut used_43 = 0usize;
    let mut out = vec![None; slots.len()];
    for (i, (_, code)) in slots.iter().enumerate() {
        let vals = if *code == 43 {
            let v = by_code.get(code).and_then(|r| r.get(used_43)).cloned();
            used_43 += 1;
            v
        } else {
            by_code.get(code).and_then(|r| r.first()).cloned()
        };
        out[i] = vals;
    }
    (scalars, out)
}

/// GEODATA mesh data: XML definition string (301/303 chunks),
/// 2D source/target vertices and triangular faces.
pub struct GeoDataMesh {
    pub version: i64,
    pub csd: String,
    pub source: Vec<(f64, f64)>,
    pub target: Vec<(f64, f64)>,
    pub faces: Vec<[i64; 3]>,
    pub scalars: Vec<dxf_codec::text::CompiledItem>,
}

/// Mirrors `GeoData.load_coordinate_system_definition` + `load_mesh_data`
/// (version-2 codes; version 1 is unsupported on both sides).
pub fn geodata_mesh_from_tags(items: &[dxf_codec::text::CompiledItem]) -> GeoDataMesh {
    use dxf_codec::text::CompiledItem;
    let mut version = 2i64;
    let mut lines: Vec<String> = Vec::new();
    let mut scalars = Vec::new();
    let mut source: Vec<(f64, f64)> = Vec::new();
    let mut target: Vec<(f64, f64)> = Vec::new();
    let mut faces = Vec::new();
    let mut face: Vec<i64> = Vec::new();
    let num = |v: &dxf_codec::tag::TagValue| hatch_num(v);
    let int = |v: &dxf_codec::tag::TagValue| mesh_int(v);
    let flush_face = |face: &mut Vec<i64>, faces: &mut Vec<[i64; 3]>| {
        if face.len() == 3 {
            faces.push([face[0], face[1], face[2]]);
        }
        face.clear();
    };
    for item in items {
        match item {
            CompiledItem::Tag(t) if t.code == 90 => {
                version = int(&t.value);
                scalars.push(item.clone());
            }
            CompiledItem::Tag(t) if t.code == 301 || t.code == 303 => {
                lines.push(hatch_str(&t.value).replace("^J", "\n"));
            }
            CompiledItem::Vertex(v) if v.code == 13 => {
                source.push((
                    v.coords.first().copied().unwrap_or(0.0),
                    v.coords.get(1).copied().unwrap_or(0.0),
                ));
            }
            CompiledItem::Vertex(v) if v.code == 14 => {
                target.push((
                    v.coords.first().copied().unwrap_or(0.0),
                    v.coords.get(1).copied().unwrap_or(0.0),
                ));
            }
            CompiledItem::Tag(t) if t.code == 13 || t.code == 14 => {
                // Scalar vertex components when not compiled as Vertex.
                let _ = num(&t.value);
                scalars.push(item.clone());
            }
            CompiledItem::Tag(t) if t.code == 93 || t.code == 96 => {
                // Counts regenerate at export.
            }
            CompiledItem::Tag(t) if t.code == 97 => {
                flush_face(&mut face, &mut faces);
                face.push(int(&t.value));
            }
            CompiledItem::Tag(t) if t.code == 98 || t.code == 99 => {
                face.push(int(&t.value));
            }
            _ => scalars.push(item.clone()),
        }
    }
    flush_face(&mut face, &mut faces);
    GeoDataMesh {
        version,
        csd: lines.concat(),
        source,
        target,
        faces,
        scalars,
    }
}

/// Mirrors `export_coordinate_system_definition` + `export_mesh_data`:
/// 303 chunks then 301 tail, 93 count + 2D vertex pairs, 96 + 97/98/99 faces.
pub fn geodata_mesh_to_tags(
    csd: &str,
    source: &[(f64, f64)],
    target: &[(f64, f64)],
    faces: &[[i64; 3]],
    version: i64,
) -> Vec<serde_json::Value> {
    use dxf_codec::tag::{DxfTag, TagValue};
    use dxf_codec::text::CompiledItem;
    let tag = |code: i32, v: TagValue| CompiledItem::Tag(DxfTag::new(code, v)).to_json();
    let mut out = Vec::new();
    // CSD chunks of 255 chars; empty becomes a single "" 301.
    let flat = csd.replace('\n', "^J");
    let mut chunks: Vec<String> = flat
        .chars()
        .collect::<Vec<_>>()
        .chunks(255)
        .map(|c| c.iter().collect())
        .collect();
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    let last = chunks.pop().unwrap();
    for c in &chunks {
        out.push(tag(303, TagValue::Str(c.clone())));
    }
    out.push(tag(301, TagValue::Str(last)));
    // geo_rss/observation tags (302/305/306/307) ride the generic export.
    let (src, tgt) = if version < 2 { (12, 13) } else { (13, 14) };
    out.push(tag(93, TagValue::Int(source.len() as i64)));
    for (s, t) in source.iter().zip(target.iter()) {
        out.push(tag(src, TagValue::Float(s.0)));
        out.push(tag(src + 10, TagValue::Float(s.1)));
        out.push(tag(tgt, TagValue::Float(t.0)));
        out.push(tag(tgt + 10, TagValue::Float(t.1)));
    }
    out.push(tag(96, TagValue::Int(faces.len() as i64)));
    for f in faces {
        out.push(tag(97, TagValue::Int(f[0])));
        out.push(tag(98, TagValue::Int(f[1])));
        out.push(tag(99, TagValue::Int(f[2])));
    }
    out
}

/// Mirrors `ACADProxyEntity.load_proxy_graphic` + `load_proxy_data`:
/// byte length of the 92/160-length + 310 graphic run inside the opaque
/// AcDbProxyEntity triples, or `None` when absent (an empty run is
/// falsy on the oracle side and falls through the same way).
pub fn proxy_graphic_len(raw: &[serde_json::Value]) -> Option<usize> {
    let code_of = |t: &serde_json::Value| -> Option<i64> {
        t.as_array()
            .and_then(|a| a.get(1))
            .and_then(|c| c.as_i64())
    };
    for length_code in [92, 160] {
        if let Some(pos) = raw.iter().position(|t| code_of(t) == Some(length_code)) {
            let mut hex_len = 0usize;
            for t in &raw[pos + 1..] {
                if code_of(t) != Some(310) {
                    break;
                }
                match t.as_array().and_then(|a| a.get(2)).and_then(|v| v.as_str()) {
                    Some(s) => hex_len += s.len(),
                    None => break,
                }
            }
            if hex_len > 0 {
                return Some(hex_len / 2);
            }
        }
    }
    None
}

#[cfg(test)]
mod shape_transform_threshold_tests {
    use super::*;

    fn base(xscale: f64) -> ShapeState {
        ShapeState {
            insert: Vec3::from_xyz(0.0, 0.0, 0.0),
            rotation: 0.0,
            oblique: 0.0,
            size: 1.0,
            xscale,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            thickness: None,
        }
    }

    #[test]
    fn shape_transform_zero_becomes_one() {
        let out = transform_shape(base(0.0), &Matrix44::identity()).expect("transform_shape");
        assert_eq!(out.xscale, 1.0);
    }

    #[test]
    fn shape_transform_below_threshold_positive_becomes_one() {
        let out = transform_shape(base(1e-13), &Matrix44::identity()).expect("transform_shape");
        assert_eq!(out.xscale, 1.0);
    }

    #[test]
    fn shape_transform_at_threshold_positive_becomes_one() {
        let out = transform_shape(base(1e-12), &Matrix44::identity()).expect("transform_shape");
        assert_eq!(out.xscale, 1.0);
    }

    #[test]
    fn shape_transform_above_threshold_specific_stays() {
        let v = 1.0000000000000002e-12;
        let out = transform_shape(base(v), &Matrix44::identity()).expect("transform_shape");
        assert_eq!(out.xscale, v);
    }

    #[test]
    fn shape_transform_above_threshold_stays() {
        let out = transform_shape(base(2e-12), &Matrix44::identity()).expect("transform_shape");
        assert_eq!(out.xscale, 2e-12);
    }

    #[test]
    fn shape_transform_below_threshold_negative_becomes_one() {
        let out = transform_shape(base(-1e-13), &Matrix44::identity()).expect("transform_shape");
        assert_eq!(out.xscale, 1.0);
    }

    #[test]
    fn shape_transform_at_threshold_negative_becomes_one() {
        let out = transform_shape(base(-1e-12), &Matrix44::identity()).expect("transform_shape");
        assert_eq!(out.xscale, 1.0);
    }

    #[test]
    fn shape_transform_above_threshold_negative_specific_stays() {
        let v = -1.0000000000000002e-12;
        let out = transform_shape(base(v), &Matrix44::identity()).expect("transform_shape");
        assert_eq!(out.xscale, v);
    }

    #[test]
    fn shape_transform_above_threshold_negative_stays() {
        let out = transform_shape(base(-2e-12), &Matrix44::identity()).expect("transform_shape");
        assert_eq!(out.xscale, -2e-12);
    }

    #[test]
    fn shape_transform_nonfinite_stays() {
        for v in [f64::INFINITY, f64::NEG_INFINITY] {
            let out = transform_shape(base(v), &Matrix44::identity()).expect("transform_shape");
            assert_eq!(out.xscale, v);
        }
        let out = transform_shape(base(f64::NAN), &Matrix44::identity()).expect("transform_shape");
        assert!(out.xscale.is_nan());
    }

    #[test]
    fn shape_transform_computed_scale_below_threshold_becomes_one() {
        // raw xscale 1e-12 * ratio 0.5 = 5e-13 -> computed below threshold.
        let out = transform_shape(base(1e-12), &Matrix44::scale(0.5, Some(1.0), Some(1.0))).expect("transform_shape");
        assert_eq!(out.xscale, 1.0);
    }

    #[test]
    fn shape_transform_computed_scale_at_threshold_becomes_one() {
        // raw xscale 2e-12 * ratio 0.5 = 1e-12 -> computed at threshold.
        let out = transform_shape(base(2e-12), &Matrix44::scale(0.5, Some(1.0), Some(1.0))).expect("transform_shape");
        assert_eq!(out.xscale, 1.0);
    }

    #[test]
    fn shape_transform_computed_scale_above_threshold_stays() {
        // raw xscale 4e-12 * ratio 0.5 = 2e-12 -> computed above threshold.
        let out = transform_shape(base(4e-12), &Matrix44::scale(0.5, Some(1.0), Some(1.0))).expect("transform_shape");
        assert_eq!(out.xscale, 2e-12);
    }

    #[test]
    fn shape_transform_raw_large_computed_small_stays_not_raw_based() {
        // raw xscale is huge but computed scale is tiny -> must use computed.
        let out = transform_shape(base(1e12), &Matrix44::scale(1e-24, Some(1.0), Some(1.0))).expect("transform_shape");
        assert_eq!(out.xscale, 1.0);
    }
}


#[cfg(test)]
mod text_raw_zero_extrusion_tests {
    use super::*;

    fn base_state(extrusion: Vec3) -> TextState {
        TextState {
            insert: Vec3::from_xyz(1.0, -2.0, 0.5),
            align_point: None,
            rotation: 0.0,
            oblique: 0.0,
            width: 1.0,
            height: 1.0,
            extrusion,
            thickness: None,
        }
    }

    #[test]
    fn text_transform_direct_omitted_identity_succeeds() {
        let st = base_state(Vec3::from_xyz(0.0, 0.0, 1.0));
        assert!(transform_text(st, &Matrix44::identity()).is_ok());
    }

    #[test]
    fn text_transform_direct_zero_identity_errors() {
        let st = base_state(Vec3::new());
        assert!(transform_text(st, &Matrix44::identity()).is_err());
    }

    #[test]
    fn text_transform_direct_omitted_degenerate_errors() {
        let st = base_state(Vec3::from_xyz(0.0, 0.0, 1.0));
        let m = Matrix44::scale(0.0, Some(1.0), Some(1.0));
        assert!(transform_text(st, &m).is_err());
    }

    #[test]
    fn text_transform_direct_zero_degenerate_errors() {
        let st = base_state(Vec3::new());
        let m = Matrix44::scale(0.0, Some(1.0), Some(1.0));
        assert!(transform_text(st, &m).is_err());
    }
}

#[cfg(test)]
mod dimension_transform_nonuniform_tests {
    use super::*;

    #[test]
    fn dimension_transform_nonuniform_raises() {
        let state = DimensionState {
            text_midpoint: None,
            defpoint5: None,
            insert: None,
            text_rotation: None,
            horizontal_direction: None,
            angle: None,
            defpoint: None,
            defpoint2: None,
            defpoint3: None,
            defpoint4: None,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
        };
        let m = Matrix44::scale(1.0, Some(2.0), Some(1.0));
        let err = transform_dimension(state, &m).unwrap_err();
        assert_eq!(err, "NonUniformScalingError");
    }

    #[test]
    fn dimension_transform_uniform_ok() {
        let state = DimensionState {
            text_midpoint: Some(Vec3::from_xyz(6.0, 4.0, 1.0)),
            defpoint5: None,
            insert: None,
            text_rotation: None,
            horizontal_direction: None,
            angle: None,
            defpoint: None,
            defpoint2: None,
            defpoint3: None,
            defpoint4: None,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
        };
        let m = Matrix44::scale(2.0, Some(2.0), Some(2.0));
        assert!(transform_dimension(state, &m).is_ok());
    }

    #[test]
    fn dimension_transform_insert_only_uniform_ok() {
        let state = DimensionState {
            text_midpoint: None,
            defpoint5: None,
            insert: Some(Vec3::from_xyz(2.0, 3.0, 1.0)),
            text_rotation: None,
            horizontal_direction: None,
            angle: None,
            defpoint: None,
            defpoint2: None,
            defpoint3: None,
            defpoint4: None,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
        };
        let m = Matrix44::scale(2.0, Some(2.0), Some(2.0));
        assert!(transform_dimension(state, &m).is_ok());
    }

    #[test]
    fn dimension_transform_unrendered_uniform_raises() {
        let state = DimensionState {
            text_midpoint: None,
            defpoint5: None,
            insert: None,
            text_rotation: None,
            horizontal_direction: None,
            angle: None,
            defpoint: None,
            defpoint2: None,
            defpoint3: None,
            defpoint4: None,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
        };
        let m = Matrix44::scale(2.0, Some(2.0), Some(2.0));
        let err = transform_dimension(state, &m).unwrap_err();
        assert_eq!(err, "DXFStructureError");
    }

    #[test]
    fn dimension_transform_unrendered_degenerate_raises() {
        let state = DimensionState {
            text_midpoint: None,
            defpoint5: None,
            insert: None,
            text_rotation: None,
            horizontal_direction: None,
            angle: None,
            defpoint: None,
            defpoint2: None,
            defpoint3: None,
            defpoint4: None,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
        };
        let m = Matrix44::scale(0.0, Some(1.0), Some(1.0));
        let err = transform_dimension(state, &m).unwrap_err();
        assert_eq!(err, "TransformError");
    }
}

#[cfg(test)]
mod mtext_scale_tests {
    use super::*;

    #[test]
    fn mtext_inline_height_uses_canonical_scaling() {
        assert_eq!(scale_mtext_content("\\H100;", 2.0), "\\H200;");
        assert_eq!(scale_mtext_content("\\H\u{663};", 2.0), "\\H6;");
        assert_eq!(
            scale_mtext_content("\\H1\u{662}e400;", 3.0),
            "\\H1\u{662}e400;"
        );
        assert_eq!(
            scale_mtext_content("\\\\H123; \\H2.5x \\H0.125;", 4.0),
            "\\\\H123; \\H2.5x \\H0.5;"
        );
    }

    fn near_unit_state(char_height: f64) -> MTextState {
        MTextState {
            insert: Vec3::from_xyz(0.0, 0.0, 0.0),
            char_height,
            width: None,
            text_direction: None,
            rotation: None,
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
        }
    }

    fn near_unit_scale_y(sy: f64) -> Matrix44 {
        Matrix44::from_slice(&[
            1.0, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ])
        .expect("valid matrix")
    }

    #[test]
    fn mtext_inline_height_near_unit_uses_python_isclose() {
        let large = transform_mtext(
            near_unit_state(1.0e6),
            "\\H100;".to_string(),
            &near_unit_scale_y(1.0 + 5.0e-10),
        )
        .expect("transform succeeds");
        let small = transform_mtext(
            near_unit_state(1.0e-4),
            "\\H100;".to_string(),
            &near_unit_scale_y(1.0 + 5.0e-9),
        )
        .expect("transform succeeds");
        assert_eq!(
            (large.content.as_str(), small.content.as_str()),
            ("\\H100;", "\\H100.0000005;")
        );
    }
}
