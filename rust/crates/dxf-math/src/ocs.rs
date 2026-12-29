//! Object coordinate system mirroring `src/ezdxf/math/ucs.py` (`class OCS`).
//!
//! Only the extrusion-vector path CIRCLE/ARC need: construction from an
//! extrusion vector, `to_wcs` / `from_wcs`, and the axis accessors.

use crate::{Matrix44, Vec3};
use crate::constructions::GeoError;

/// Mirrors `sign()` in `construct2d.py`: -1 only for negative, else +1.
pub fn sign(f: f64) -> f64 {
    if f < 0.0 {
        -1.0
    } else {
        1.0
    }
}

const ONE_OVER_64: f64 = 1.0 / 64.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ocs {
    pub transform: bool,
    pub matrix: Matrix44,
}

impl Ocs {
    /// Mirrors `OCS(extrusion)`.
    pub fn new(extrusion: Vec3) -> Self {
        let az = extrusion.normalize(1.0);
        let z = Vec3::from_xyz(0.0, 0.0, 1.0);
        if az.isclose(z, 1e-9, 1e-12) {
            return Self {
                transform: false,
                matrix: Matrix44::identity(),
            };
        }
        let ax = if az.x.abs() < ONE_OVER_64 && az.y.abs() < ONE_OVER_64 {
            Vec3::from_xyz(0.0, 1.0, 0.0).cross(az).normalize(1.0)
        } else {
            Vec3::from_xyz(0.0, 0.0, 1.0).cross(az).normalize(1.0)
        };
        let ay = az.cross(ax).normalize(1.0);
        Self {
            transform: true,
            matrix: Matrix44::ucs(ax.as_tuple().into(), ay.as_tuple().into(), az.as_tuple().into(), [0.0, 0.0, 0.0]),
        }
    }

    pub fn ux(&self) -> Vec3 {
        if self.transform {
            let u = self.matrix.ux();
            Vec3::from_xyz(u[0], u[1], u[2])
        } else {
            Vec3::from_xyz(1.0, 0.0, 0.0)
        }
    }

    pub fn uy(&self) -> Vec3 {
        if self.transform {
            let u = self.matrix.uy();
            Vec3::from_xyz(u[0], u[1], u[2])
        } else {
            Vec3::from_xyz(0.0, 1.0, 0.0)
        }
    }

    pub fn uz(&self) -> Vec3 {
        if self.transform {
            let u = self.matrix.uz();
            Vec3::from_xyz(u[0], u[1], u[2])
        } else {
            Vec3::from_xyz(0.0, 0.0, 1.0)
        }
    }

    /// Mirrors `to_wcs` (aliased to the matrix direction transform).
    pub fn to_wcs(&self, p: Vec3) -> Vec3 {
        if self.transform {
            let w = self.matrix.transform_direction(p.x, p.y, p.z);
            Vec3::from_xyz(w[0], w[1], w[2])
        } else {
            p
        }
    }

    /// Mirrors `from_wcs`.
    pub fn from_wcs(&self, p: Vec3) -> Vec3 {
        if self.transform {
            let o = self.matrix.ucs_direction_from_wcs(p.x, p.y, p.z);
            Vec3::from_xyz(o[0], o[1], o[2])
        } else {
            p
        }
    }

    /// An OCSTransform over this OCS as the old system and a matrix.
    pub fn ocs_transform(&self, m: &Matrix44) -> OcsTransform {
        OcsTransform::new(*self, m)
    }
}

/// Mirrors `OCSTransform(extrusion, m)` in `transformtools.py`: old/new OCS
/// pair plus the matrix, with the uniform-scale flag from
/// `transform_extrusion`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OcsTransform {
    pub old_ocs: Ocs,
    pub new_ocs: Ocs,
    pub m: Matrix44,
    pub scale_uniform: bool,
    matrix: Matrix44,
    world_transform: Matrix44,
    scale_vector_axes_cache: Option<(f64, f64, f64)>,
    combined: bool,
}

impl OcsTransform {
    /// Legacy entity-lane constructor: takes an already-built OCS, so the
    /// extrusion is normalized twice (a rare 1-ulp deviation from the oracle,
    /// preserved to keep entity-lane output byte-identical). Degenerate input
    /// yields NaN, as before.
    pub fn new(old_ocs: Ocs, m: &Matrix44) -> Self {
        let (new_extrusion, scale_uniform) = transform_extrusion(old_ocs.uz(), m);
        let new_ocs = Ocs::new(new_extrusion);
        Self {
            old_ocs,
            new_ocs,
            m: *m,
            scale_uniform,
            matrix: Matrix44::identity(),
            world_transform: Matrix44::identity(),
            scale_vector_axes_cache: None,
            combined: false,
        }
    }

    /// Exact port of `OCSTransform(extrusion, m)`: the raw extrusion vector
    /// is used throughout (no double normalization), and degenerate input
    /// raises like the oracle instead of producing NaN.
    pub fn from_extrusion(extrusion: Vec3, m: &Matrix44) -> Result<Self, GeoError> {
        // Oracle: `OCS(null)` raises ValueError via as_non_null_vec3.
        if extrusion.magnitude() == 0.0 {
            return Err(GeoError::Value);
        }
        let old_ocs = Ocs::new(extrusion);
        let ux = old_ocs.ux();
        let uy = old_ocs.uy();
        let xt = m.transform_direction(ux.x, ux.y, ux.z);
        let yt = m.transform_direction(uy.x, uy.y, uy.z);
        let x_axis = Vec3::from_xyz(xt[0], xt[1], xt[2]);
        let y_axis = Vec3::from_xyz(yt[0], yt[1], yt[2]);
        let mag_x = x_axis.magnitude();
        let mag_y = y_axis.magnitude();
        if mag_x == 0.0 || mag_y == 0.0 {
            return Err(GeoError::Transform);
        }
        let unit_x = x_axis.normalize(1.0);
        let unit_y = y_axis.normalize(1.0);
        // _magnitudes_close(mag_x, mag_y): math.isclose(mag_x^2, mag_y^2, rel=1e-9, abs=1e-12*scale^2)
        let scale = if mag_x > mag_y { mag_x } else { mag_y };
        let magnitudes_close = py_isclose(mag_x * mag_x, mag_y * mag_y, 1e-12 * scale * scale);
        let orthogonal = (unit_x.dot(unit_y)).abs() <= 1e-9;
        let scale_uniform = magnitudes_close && orthogonal;
        let normal = unit_x.cross(unit_y);
        let normal_magnitude = normal.magnitude();
        if normal_magnitude == 0.0 || normal_magnitude <= 1e-12 {
            // degenerate cross (Oracle _is_degenerate_cross uses isclose 0 abs_tol 1e-12)
            if normal_magnitude.abs() <= 1e-12 {
                return Err(GeoError::Transform);
            }
        }
        let new_extrusion = normal.normalize(1.0);
        let new_ocs = Ocs::new(new_extrusion);
        // Combined matrices as in Python _reset_ocs.
        let world_transform = old_ocs.matrix.mul(*m);
        let new_inverse = new_ocs.matrix.transpose();
        let matrix = world_transform.mul(new_inverse);
        Ok(Self {
            old_ocs,
            new_ocs,
            m: *m,
            scale_uniform,
            matrix,
            world_transform,
            scale_vector_axes_cache: None,
            combined: true,
        })
    }

    /// Mirrors `transform_vertex`: old-OCS to WCS, matrix, WCS to new OCS.
    pub fn transform_vertex(&self, v: Vec3) -> Vec3 {
        if self.combined {
            let t = self.matrix.transform(v.x, v.y, v.z);
            Vec3::from_xyz(t[0], t[1], t[2])
        } else {
            let wcs = self.old_ocs.to_wcs(v);
            let t = self.m.transform(wcs.x, wcs.y, wcs.z);
            self.new_ocs.from_wcs(Vec3::from_xyz(t[0], t[1], t[2]))
        }
    }

    /// Mirrors `transform_direction` (aliased `transform_ocs_direction`).
    pub fn transform_direction(&self, v: Vec3) -> Vec3 {
        if self.combined {
            let t = self.matrix.transform_direction(v.x, v.y, v.z);
            Vec3::from_xyz(t[0], t[1], t[2])
        } else {
            let wcs = self.old_ocs.to_wcs(v);
            let t = self.m.transform_direction(wcs.x, wcs.y, wcs.z);
            self.new_ocs.from_wcs(Vec3::from_xyz(t[0], t[1], t[2]))
        }
    }

    /// Mirrors `transform_length`: magnitude of the direction remap,
    /// times the sign of `reflection`.
    pub fn transform_length(&self, v: Vec3, reflection: f64) -> f64 {
        if self.combined {
            let t = self.world_transform.transform_direction(v.x, v.y, v.z);
            Vec3::from_xyz(t[0], t[1], t[2]).magnitude() * sign(reflection)
        } else {
            let w = self.old_ocs.to_wcs(v);
            let t = self.m.transform_direction(w.x, w.y, w.z);
            Vec3::from_xyz(t[0], t[1], t[2]).magnitude() * sign(reflection)
        }
    }

    /// Mirrors `transform_angle` (radians): angle of the remapped direction.
    pub fn transform_angle(&self, angle: f64) -> f64 {
        if self.combined {
            let d = Vec3::from_angle(angle, 1.0);
            let t = self.matrix.transform_direction(d.x, d.y, d.z);
            Vec3::from_xyz(t[0], t[1], t[2]).angle()
        } else {
            self.transform_direction(Vec3::from_angle(angle, 1.0)).angle()
        }
    }

    /// Mirrors `transform_deg_angle`.
    pub fn transform_deg_angle(&self, angle_deg: f64) -> f64 {
        self.transform_angle(angle_deg.to_radians()).to_degrees()
    }

    /// Mirrors `transform_thickness`: z of the remapped (0,0,thickness).
    pub fn transform_thickness(&self, thickness: f64) -> f64 {
        if self.combined {
            self.matrix.transform_direction(0.0, 0.0, thickness)[2]
        } else {
            self.transform_direction(Vec3::from_xyz(0.0, 0.0, thickness)).z
        }
    }

    /// Mirrors `transform_width`: max of the two axis remaps for widths
    /// above the 1e-12 noise floor, else 0.0.
    pub fn transform_width(&self, width: f64) -> f64 {
        if width.abs() <= 1e-12 {
            return 0.0;
        }
        let ax = self.transform_length(Vec3::from_xyz(width.abs(), 0.0, 0.0), 1.0);
        let ay = self.transform_length(Vec3::from_xyz(0.0, width.abs(), 0.0), 1.0);
        ax.max(ay)
    }

    pub fn new_extrusion(&self) -> Vec3 {
        self.new_ocs.uz()
    }

    /// Mirrors `transform_2d_vertex(vertex, elevation)`.
    pub fn transform_2d_vertex(&self, vertex: Vec3, elevation: f64) -> Vec3 {
        if self.combined {
            self.transform_vertex(Vec3::from_xyz(vertex.x, vertex.y, elevation))
        } else {
            self.transform_vertex(Vec3::from_xyz(vertex.x, vertex.y, elevation))
        }
    }

    /// Mirrors `transform_scale_vector`.
    pub fn transform_scale_vector(&self, vec: Vec3) -> Result<Vec3, GeoError> {
        let world = if self.combined {
            self.world_transform
        } else {
            self.old_ocs.matrix.mul(self.m)
        };
        let uxv = world.ux();
        let uyv = world.uy();
        let uzv = world.uz();
        let ux = Vec3::from_xyz(uxv[0], uxv[1], uxv[2]);
        let uy = Vec3::from_xyz(uyv[0], uyv[1], uyv[2]);
        let uz = Vec3::from_xyz(uzv[0], uzv[1], uzv[2]);
        let (mut x_scale, mut y_scale, z_scale) =
            (ux.magnitude() * vec.x, uy.magnitude() * vec.y, uz.magnitude() * vec.z);
        if ux.magnitude() == 0.0 || uy.magnitude() == 0.0 || uz.magnitude() == 0.0 {
            return Err(GeoError::Transform);
        }
        let cross = uz.cross(ux);
        if cross.magnitude().abs() <= 1e-12 {
            return Err(GeoError::Transform);
        }
        let expected_uy = cross.normalize(1.0);
        if !expected_uy.isclose(uy.normalize(1.0), 1e-9, 1e-12) {
            y_scale = -y_scale;
        }
        Ok(Vec3::from_xyz(x_scale, y_scale, z_scale))
    }

    /// Mirrors `transform_ccw_arc_angles` (radians).
    pub fn transform_ccw_arc_angles(&self, start: f64, end: f64) -> (f64, f64) {
        // Oracle: old span via arc_angle_span_rad (full circle -> tau).
        let old_span = arc_angle_span_rad(start, end);
        let (new_start, new_end) = (self.transform_angle(start), self.transform_angle(end));
        if py_isclose(old_span, std::f64::consts::PI, 0.0) {
            // Oracle: semicircle uses an arbitrary 1.0 checkpoint span.
            let check = self.transform_angle(start + 1.0);
            let new_span = arc_angle_span_rad(new_start, check);
            let diff = (1.0 - new_span).abs();
            if !(diff <= 1e-8 * new_span.abs() || diff <= 1e-8) {
                return (new_end, new_start);
            }
        } else if py_isclose(old_span, std::f64::consts::TAU, 0.0) {
            return (new_start, new_start + std::f64::consts::TAU);
        } else {
            let new_span = arc_angle_span_rad(new_start, new_end);
            // Oracle: math.isclose(old, new, rel_tol=1e-8).
            let diff = (old_span - new_span).abs();
            if !(diff <= 1e-8 * new_span.abs() || diff <= 1e-8 * old_span.abs()) {
                return (new_end, new_start);
            }
        }
        (new_start, new_end)
    }

    /// Mirrors `transform_ccw_arc_angles_deg`.
    pub fn transform_ccw_arc_angles_deg(&self, start: f64, end: f64) -> (f64, f64) {
        const DEG: f64 = 180.0 / std::f64::consts::PI;
        let (s, e) = self.transform_ccw_arc_angles(start / DEG, end / DEG);
        (s * DEG, e * DEG)
    }
}

/// Mirrors `transform_extrusion(extrusion, m)`: new extrusion from the
/// transformed OCS axes plus the uniform-xy-scale flag.
pub fn transform_extrusion(extrusion: Vec3, m: &Matrix44) -> (Vec3, bool) {
    let ocs = Ocs::new(extrusion);
    let xa = ocs.ux();
    let ya = ocs.uy();
    let xt = m.transform_direction(xa.x, xa.y, xa.z);
    let yt = m.transform_direction(ya.x, ya.y, ya.z);
    let x_axis = Vec3::from_xyz(xt[0], xt[1], xt[2]);
    let y_axis = Vec3::from_xyz(yt[0], yt[1], yt[2]);
    let mag_x = x_axis.magnitude();
    let mag_y = y_axis.magnitude();
    if mag_x == 0.0 || mag_y == 0.0 {
        // Degenerate; Python raises TransformError. Rust returns best-effort.
    }
    let unit_x = if mag_x == 0.0 {
        x_axis
    } else {
        Vec3::from_xyz(x_axis.x / mag_x, x_axis.y / mag_x, x_axis.z / mag_x)
    };
    let unit_y = if mag_y == 0.0 {
        y_axis
    } else {
        Vec3::from_xyz(y_axis.x / mag_y, y_axis.y / mag_y, y_axis.z / mag_y)
    };
    let scale = mag_x.max(mag_y);
    let abs_tol = 1e-12 * scale;
    let mags_close = py_isclose(mag_x, mag_y, abs_tol);
    let dot = unit_x.x * unit_y.x + unit_x.y * unit_y.y + unit_x.z * unit_y.z;
    let orth = dot.abs() <= 1e-9;
    let uniform = mags_close && orth;
    let normal = unit_x.cross(unit_y);
    let nm = normal.magnitude();
    let new_extrusion = if nm == 0.0 {
        Vec3::from_xyz(0.0, 0.0, 1.0)
    } else {
        Vec3::from_xyz(normal.x / nm, normal.y / nm, normal.z / nm)
    };
    (new_extrusion, uniform)
}

/// Mirrors `arc_segment_count(radius, angle, sagitta)` in `math/arc.py`.
pub fn arc_segment_count(radius: f64, angle: f64, sagitta: f64) -> i64 {
    if radius <= 0.0 || sagitta <= 0.0 || angle <= 0.0 {
        return 1;
    }
    let radicand = sagitta * (2.0 * radius - sagitta);
    if radicand < 0.0 {
        return 1;
    }
    let half_chord = radicand.sqrt();
    let alpha = 2.0 * half_chord.atan2(radius - sagitta);
    if alpha == 0.0 {
        return 1;
    }
    (angle / alpha).ceil().max(1.0) as i64
}

pub fn arc_chord_length(radius: f64, sagitta: f64) -> f64 {
    // Mirrors the oracle: negative roots become 0.0 via ValueError, not NaN.
    let inner = 2.0 * radius * sagitta - sagitta * sagitta;
    if inner < 0.0 {
        0.0
    } else {
        2.0 * inner.sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn z_extrusion_is_identity() {
        let ocs = Ocs::new(Vec3::from_xyz(0.0, 0.0, 1.0));
        assert!(!ocs.transform);
        let p = Vec3::from_xyz(1.0, 2.0, 3.0);
        assert_eq!(ocs.to_wcs(p).as_tuple(), (1.0, 2.0, 3.0));
        assert_eq!(ocs.from_wcs(p).as_tuple(), (1.0, 2.0, 3.0));
    }

    #[test]
    fn y_extrusion_roundtrip() {
        let ocs = Ocs::new(Vec3::from_xyz(0.0, 1.0, 0.0));
        assert!(ocs.transform);
        let p = Vec3::from_xyz(1.0, 2.0, 3.0);
        let back = ocs.from_wcs(ocs.to_wcs(p));
        assert!(back.isclose(p, 1e-9, 1e-9));
    }

    #[test]
    fn segment_counts() {
        // Oracle: arc_segment_count(1, tau, 0.1) == 7 (ceil of 6.965...).
        assert_eq!(arc_segment_count(1.0, std::f64::consts::TAU, 0.1), 7);
        assert_eq!(arc_segment_count(0.0, std::f64::consts::TAU, 0.1), 1);
    }

    #[test]
    fn angle_spans_match_oracle() {
        // (30, 60) -> 30; (0, 360) -> 360; (0, 0) -> 0; (270, 90) -> 180.
        assert_eq!(arc_angle_span_deg(30.0, 60.0), 30.0);
        assert_eq!(arc_angle_span_deg(0.0, 360.0), 360.0);
        assert_eq!(arc_angle_span_deg(0.0, 0.0), 0.0);
        assert_eq!(arc_angle_span_deg(270.0, 90.0), 180.0);
        assert_eq!(arc_angle_span_rad(0.0, std::f64::consts::TAU), std::f64::consts::TAU);
    }

    #[test]
    fn width_remap_matches_oracle() {
        use crate::Matrix44;
        // Uniform scale(2,2,2): width 3 -> 6 on both axes.
        let ocs = OcsTransform::new(Ocs::new(Vec3::from_xyz(0.0, 0.0, 1.0)), &Matrix44::scale(2.0, Some(2.0), Some(2.0)));
        assert_eq!(ocs.transform_width(3.0), 6.0);
        assert_eq!(ocs.transform_width(0.0), 0.0);
        // Non-uniform scale(2,4,1): max axis wins.
        let ocs2 = OcsTransform::new(Ocs::new(Vec3::from_xyz(0.0, 0.0, 1.0)), &Matrix44::scale(2.0, Some(4.0), Some(1.0)));
        assert_eq!(ocs2.transform_width(1.0), 4.0);
    }
}

/// Degrees tolerance mirror for angle-span code (`DEG_ABS_TOL = 1e-13`).
pub const DEG_ABS_TOL: f64 = 1e-13;
const REL_TOL: f64 = 1e-9;

/// `math.isclose(a, b, rel_tol=1e-9, abs_tol=abs_tol)`.
pub(crate) fn py_isclose(a: f64, b: f64, abs_tol: f64) -> bool {
    if a == b {
        return true;
    }
    if a.is_infinite() || b.is_infinite() {
        return false;
    }
    let diff = (b - a).abs();
    diff <= REL_TOL * b.abs() || diff <= REL_TOL * a.abs() || diff <= abs_tol
}

/// Python float `%`: the result takes the sign of the divisor.
pub(crate) fn py_mod(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r != 0.0 && (r < 0.0) != (b < 0.0) {
        r + b
    } else {
        r
    }
}

fn arc_angle_span(start: f64, end: f64, full: f64, abs_tol: f64) -> f64 {
    if py_isclose(start, end, abs_tol) {
        return 0.0;
    }
    let start_n = py_mod(start, full);
    if py_isclose(start_n, py_mod(end, full), abs_tol) {
        return full;
    }
    let mut end_n = end;
    if !py_isclose(end, full, abs_tol) {
        end_n = py_mod(end, full);
    }
    if end_n < start_n {
        end_n += full;
    }
    end_n - start_n
}

/// Mirrors `arc_angle_span_deg` in `math/_construct.py`: counter-clockwise
/// span in [0, 360], with the full-circle and equal-input special cases.
pub fn arc_angle_span_deg(start: f64, end: f64) -> f64 {
    arc_angle_span(start, end, 360.0, DEG_ABS_TOL)
}

/// Mirrors `arc_angle_span_rad` (same shape, radians, `RAD_ABS_TOL=1e-15`).
pub fn arc_angle_span_rad(start: f64, end: f64) -> f64 {
    arc_angle_span(start, end, std::f64::consts::TAU, 1e-15)
}

/// Mirrors `_magnitudes_close`.
fn magnitudes_close(a: f64, b: f64) -> bool {
    let scale = if a > b { a } else { b };
    py_isclose(a, b, 1e-12 * scale)
}

/// Mirrors `transformtools.WCSTransform`.
#[derive(Debug, Clone, Copy)]
pub struct WcsTransform {
    pub m: Matrix44,
    pub has_uniform_xy_scaling: bool,
    pub has_uniform_xyz_scaling: bool,
    pub uniform_scale: f64,
    pub axis_magnitudes: (f64, f64, f64),
}

impl WcsTransform {
    pub fn new(m: &Matrix44) -> Result<WcsTransform, GeoError> {
        let t = |v: Vec3| {
            let r = m.transform_direction(v.x, v.y, v.z);
            Vec3::from_xyz(r[0], r[1], r[2])
        };
        let (nx, ny, nz) = (
            t(Vec3::from_xyz(1.0, 0.0, 0.0)),
            t(Vec3::from_xyz(0.0, 1.0, 0.0)),
            t(Vec3::from_xyz(0.0, 0.0, 1.0)),
        );
        let magnitudes = (nx.magnitude(), ny.magnitude(), nz.magnitude());
        if magnitudes.0 == 0.0 || magnitudes.1 == 0.0 || magnitudes.2 == 0.0 {
            return Err(GeoError::Transform);
        }
        let (ux, uy, uz) = (nx.normalize(1.0), ny.normalize(1.0), nz.normalize(1.0));
        let determinant = ux.cross(uy).dot(uz).abs();
        if determinant <= 1e-12 {
            return Err(GeoError::Transform);
        }
        let dot_xy = ux.dot(uy);
        let dot_xz = ux.dot(uz);
        let dot_yz = uy.dot(uz);
        let has_uniform_xy_scaling = magnitudes_close(magnitudes.0, magnitudes.1)
            && dot_xy.abs() <= 1e-9;
        let has_uniform_xyz_scaling = has_uniform_xy_scaling
            && magnitudes_close(magnitudes.0, magnitudes.2)
            && dot_xz.abs() <= 1e-9
            && dot_yz.abs() <= 1e-9;
        let uniform_scale = magnitudes.0;
        Ok(WcsTransform {
            m: *m,
            has_uniform_xy_scaling,
            has_uniform_xyz_scaling,
            uniform_scale,
            axis_magnitudes: magnitudes,
        })
    }

    /// Mirrors `transform_length(value, axis)`; invalid axis is ValueError.
    pub fn transform_length(&self, value: f64, axis: &str) -> Result<f64, GeoError> {
        let scale = match axis {
            "x" => self.axis_magnitudes.0,
            "y" => self.axis_magnitudes.1,
            "z" => self.axis_magnitudes.2,
            _ => return Err(GeoError::Value),
        };
        Ok(value.abs() * scale)
    }
}

impl OcsTransform {
    /// Mirrors `OCSTransform.from_ocs(old, new, m, scale_uniform)`.
    pub fn from_ocs(old: Ocs, new: Ocs, m: &Matrix44, scale_uniform: bool) -> OcsTransform {
        let world_transform = old.matrix.mul(*m);
        let new_inverse = new.matrix.transpose();
        let matrix = world_transform.mul(new_inverse);
        OcsTransform {
            old_ocs: old,
            new_ocs: new,
            m: *m,
            scale_uniform,
            matrix,
            world_transform,
            scale_vector_axes_cache: None,
            combined: true,
        }
    }
}

/// Mirrors `transformtools.InsertCoordinateSystem`.
#[derive(Debug, Clone, Copy)]
pub struct InsertSystem {
    pub insert: Vec3,
    pub scale: [f64; 3],
    pub rotation: f64,
    pub extrusion: Vec3,
}

impl InsertSystem {
    /// Mirrors `transform(m, tol)`. The non-orthogonal error has no
    /// `GeoError` counterpart; the runner renders it by name.
    pub fn transform(&self, m: &Matrix44, tol: f64) -> Result<InsertSystem, TransformSystemError> {
        // Oracle: `OCS(null)` raises ZeroDivisionError via normalize().
        if self.extrusion.magnitude() == 0.0 {
            return Err(TransformSystemError::Value);
        }
        let ocs = Ocs::new(self.extrusion);
        // rotation handling: if rotation != 0, rotate source OCS x/y axes
        let (ux0, uy0) = if self.rotation != 0.0 {
            let rotx = Vec3::from_deg_angle(self.rotation, 1.0);
            let roty = Vec3::from_deg_angle(self.rotation + 90.0, 1.0);
            (ocs.to_wcs(rotx), ocs.to_wcs(roty))
        } else {
            (ocs.ux(), ocs.uy())
        };
        let t = |v: Vec3| {
            let r = m.transform_direction(v.x, v.y, v.z);
            Vec3::from_xyz(r[0], r[1], r[2])
        };
        let (raw_ux, raw_uy, raw_uz) = (t(ux0), t(uy0), t(ocs.uz()));

        let (x_scale, mut y_scale, z_scale) =
            (raw_ux.magnitude() * self.scale[0], raw_uy.magnitude() * self.scale[1], raw_uz.magnitude() * self.scale[2]);
        if raw_ux.magnitude() == 0.0 || raw_uy.magnitude() == 0.0 || raw_uz.magnitude() == 0.0 {
            return Err(TransformSystemError::NonOrthogonal);
        }
        let (ux, uy, uz) = (raw_ux.normalize(1.0), raw_uy.normalize(1.0), raw_uz.normalize(1.0));
        if ux.dot(uz).abs() > tol || ux.dot(uy).abs() > tol || uz.dot(uy).abs() > tol {
            return Err(TransformSystemError::NonOrthogonal);
        }
        let expected_uy = uz.cross(ux);
        if expected_uy.magnitude().abs() <= 1e-12 {
            return Err(TransformSystemError::NonOrthogonal);
        }
        let expected_uy = expected_uy.normalize(1.0);
        if !expected_uy.isclose(uy, 0.0, tol) {
            y_scale = -y_scale;
        }
        let ot = OcsTransform::from_ocs(ocs, Ocs::new(uz), m, true);
        // Check transformed rotation direction doesn't collapse.
        let rot_dir = if self.rotation == 0.0 {
            Vec3::from_xyz(1.0, 0.0, 0.0)
        } else {
            Vec3::from_angle(self.rotation.to_radians(), 1.0)
        };
        let wcs_rot = ocs.to_wcs(rot_dir);
        let t_rot = m.transform_direction(wcs_rot.x, wcs_rot.y, wcs_rot.z);
        let new_rot = Ocs::new(uz).from_wcs(Vec3::from_xyz(t_rot[0], t_rot[1], t_rot[2]));
        if new_rot.x == 0.0 && new_rot.y == 0.0 && new_rot.z == 0.0 {
            return Err(TransformSystemError::NonOrthogonal);
        }
        Ok(InsertSystem {
            insert: ot.transform_vertex(self.insert),
            scale: [x_scale, y_scale, z_scale],
            rotation: ot.transform_deg_angle(self.rotation),
            extrusion: uz,
        })
    }
}

/// Error space of `InsertSystem::transform`: oracle exception names.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransformSystemError {
    ZeroDivision,
    Value,
    NonOrthogonal,
}

impl TransformSystemError {
    pub fn name(self) -> &'static str {
        match self {
            TransformSystemError::ZeroDivision => "ZeroDivisionError",
            TransformSystemError::Value => "ValueError",
            TransformSystemError::NonOrthogonal => "InsertTransformationError",
        }
    }
}
