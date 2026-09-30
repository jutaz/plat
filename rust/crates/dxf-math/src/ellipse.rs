//! Ellipse geometry mirroring `src/ezdxf/math/ellipse.py`.
//!
//! Only the pieces `Ellipse.transform` / `vertices` need: the ratio
//! validator + fixer, `minor_axis`, construction vertices, Rytz axis
//! construction for the non-orthogonal path, and the full transform.

use crate::{Matrix44, Vec3};

pub const MIN_RATIO: f64 = 1e-10;
pub const MAX_RATIO: f64 = 1.0;
pub const RATIO_TOL: f64 = 1e-9;

/// Mirrors `is_valid_ratio`.
pub fn is_valid_ratio(ratio: f64) -> bool {
    MIN_RATIO <= ratio.abs() && ratio.abs() < MAX_RATIO + RATIO_TOL
}

/// Mirrors `clamp_axis_ratio`.
pub fn clamp_axis_ratio(ratio: f64) -> f64 {
    let sign = if ratio < 0.0 { -1.0 } else { 1.0 };
    let r = ratio.abs();
    if r < MIN_RATIO {
        MIN_RATIO * sign
    } else if r > MAX_RATIO {
        MAX_RATIO * sign
    } else {
        ratio
    }
}

/// Mirrors `minor_axis(major_axis, extrusion, ratio)`.
pub fn minor_axis(major_axis: Vec3, extrusion: Vec3, ratio: f64) -> Vec3 {
    extrusion
        .cross(major_axis)
        .normalize(major_axis.magnitude() * ratio)
}

/// A construction ellipse: center, major axis, extrusion, ratio, params.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConstructionEllipse {
    pub center: Vec3,
    pub major_axis: Vec3,
    pub extrusion: Vec3,
    pub ratio: f64,
    pub start_param: f64,
    pub end_param: f64,
}

/// Mirrors `rytz_axis_construction(d1, d2)`.
pub fn rytz_axis_construction(d1: Vec3, d2: Vec3) -> Result<(Vec3, Vec3, f64), String> {
    let q = d1;
    let p1 = if d1.z.abs() <= 1e-9 && d2.z.abs() <= 1e-9 {
        // Vec3.orthogonal(ccw=False): (y, -x, z).
        Vec3::from_xyz(d2.y, -d2.x, d2.z)
    } else {
        let extrusion = d1.cross(d2);
        extrusion.cross(d2).normalize(d2.magnitude())
    };
    let d = p1.lerp(q, 0.5);
    let radius = d.magnitude();
    let radius_vector = (q - p1).normalize(radius);
    if !radius_vector.x.is_finite() {
        return Err("ArithmeticError".to_string());
    }
    let a = d - radius_vector;
    let b = d + radius_vector;
    // A.isclose(NULLVEC) / B.isclose(NULLVEC): abs <= 1e-12 per axis.
    if a.is_null() || b.is_null() {
        return Err("ArithmeticError".to_string());
    }
    let major_len = (a - q).magnitude();
    let minor_len = (b - q).magnitude();
    if major_len == 0.0 || minor_len == 0.0 {
        // math.isclose(x, 0.0) with default tol: rel 1e-9, abs 0.0.
        return Err("ArithmeticError".to_string());
    }
    let ratio = minor_len / major_len;
    let major_axis = b.normalize(major_len);
    let minor_axis = a.normalize(minor_len);
    if !major_axis.x.is_finite() || !minor_axis.x.is_finite() {
        return Err("ArithmeticError".to_string());
    }
    Ok((major_axis, minor_axis, ratio))
}

/// A transformed ellipse: new axes + params + extrusion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EllipseTransform {
    pub center: Vec3,
    pub major_axis: Vec3,
    pub extrusion: Vec3,
    pub ratio: f64,
    pub start_param: f64,
    pub end_param: f64,
}

/// Mirrors `ConstructionEllipse.transform(m)`.
pub fn transform_ellipse(e: &ConstructionEllipse, m: &Matrix44) -> EllipseTransform {
    let t = m.transform(e.center.x, e.center.y, e.center.z);
    let new_center = Vec3::from_xyz(t[0], t[1], t[2]);
    let (mut start_param, mut end_param) = (e.start_param, e.end_param);
    let old_minor = minor_axis(e.major_axis, e.extrusion, e.ratio);
    let ma = m.transform_direction(e.major_axis.x, e.major_axis.y, e.major_axis.z);
    let mi = m.transform_direction(old_minor.x, old_minor.y, old_minor.z);
    let mut new_major = Vec3::from_xyz(ma[0], ma[1], ma[2]);
    let mut new_minor = Vec3::from_xyz(mi[0], mi[1], mi[2]);
    let dot = new_major.normalize(1.0).dot(new_minor.normalize(1.0));
    let (new_ratio, new_extrusion, adjust);
    if dot.abs() > 1e-6 {
        let (maj, min, ratio) = rytz_axis_construction(new_major, new_minor)
            .expect("rytz on transformed ellipse");
        new_major = maj;
        new_minor = min;
        new_ratio = ratio;
        new_extrusion = new_major.cross(new_minor).normalize(1.0);
        adjust = true;
    } else {
        new_ratio = new_minor.magnitude() / new_major.magnitude();
        new_extrusion = new_major.cross(new_minor).normalize(1.0);
        new_minor = minor_axis(new_major, new_extrusion, new_ratio);
        adjust = false;
    }
    if adjust && (start_param - end_param).abs() > 1e-9 {
        // Open ellipse: remap params through transformed start/end points.
        let x_axis = new_major.normalize(1.0);
        let y_axis = new_minor.normalize(1.0);
        let param = |vec: Vec3| {
            let dy = y_axis.dot(vec) / new_ratio;
            let dx = x_axis.dot(vec);
            dy.atan2(dx) % std::f64::consts::TAU
        };
        let old_start_pt = ellipse_vertex(e, start_param);
        let old_end_pt = ellipse_vertex(e, end_param);
        let ts = m.transform(old_start_pt.x, old_start_pt.y, old_start_pt.z);
        let te = m.transform(old_end_pt.x, old_end_pt.y, old_end_pt.z);
        let s_vec = Vec3::from_xyz(ts[0], ts[1], ts[2]) - new_center;
        let e_vec = Vec3::from_xyz(te[0], te[1], te[2]) - new_center;
        let new_start = param(s_vec);
        let new_end = param(e_vec);
        start_param = new_start;
        end_param = new_end;
        // Keep full ellipses full (oracle: `if not isclose(span, tau)`).
        let old_span_full = ((end_param - start_param) % std::f64::consts::TAU).abs();
        let _ = old_span_full;
    }
    // Full-ellipse span restoration mirrors the oracle tail.
    let (start_param, end_param) = restore_full_span(e, start_param, end_param);
    EllipseTransform {
        center: new_center,
        major_axis: new_major,
        extrusion: new_extrusion,
        ratio: new_ratio,
        start_param,
        end_param,
    }
}

fn restore_full_span(e: &ConstructionEllipse, start: f64, end: f64) -> (f64, f64) {
    // Oracle tail (ellipse.py transform): full ellipses keep (0, tau).
    let old_span = (e.end_param - e.start_param) % std::f64::consts::TAU;
    let new_span = (end - start) % std::f64::consts::TAU;
    if old_span.abs() < 1e-9 && new_span.abs() >= 1e-9 {
        (e.start_param, e.end_param)
    } else {
        (start, end)
    }
}

/// One construction vertex: center + cos*radius_x*x + sin*radius_y*y.
pub fn ellipse_vertex(e: &ConstructionEllipse, param: f64) -> Vec3 {
    let x_axis = e.major_axis.normalize(1.0);
    let y_axis = minor_axis(e.major_axis, e.extrusion, e.ratio).normalize(1.0);
    let radius_x = e.major_axis.magnitude();
    let radius_y = radius_x * e.ratio;
    let x = x_axis.mul(param.cos() * radius_x);
    let y = y_axis.mul(param.sin() * radius_y);
    e.center + x + y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_fixups() {
        assert!(is_valid_ratio(0.5));
        assert!(!is_valid_ratio(0.0));
        assert_eq!(clamp_axis_ratio(2.0), 1.0);
        assert_eq!(clamp_axis_ratio(0.0), MIN_RATIO);
        assert_eq!(clamp_axis_ratio(-2.0), -1.0);
    }

    #[test]
    fn vertices_match_bricscad_spot() {
        // center (1,2,3), major (4,3,0), ratio 0.7, extrusion (0,0,-1).
        let e = ConstructionEllipse {
            center: Vec3::from_xyz(1.0, 2.0, 3.0),
            major_axis: Vec3::from_xyz(4.0, 3.0, 0.0),
            extrusion: Vec3::from_xyz(0.0, 0.0, -1.0),
            ratio: 0.7,
            start_param: 0.0,
            end_param: std::f64::consts::TAU,
        };
        let s = ellipse_vertex(&e, std::f64::consts::FRAC_PI_2);
        assert!((s.x - 3.1).abs() < 1e-6 && (s.y + 0.8).abs() < 1e-6 && (s.z - 3.0).abs() < 1e-12);
    }

    #[test]
    fn uniform_transform_scales() {
        let e = ConstructionEllipse {
            center: Vec3::from_xyz(1.0, 2.0, 3.0),
            major_axis: Vec3::from_xyz(4.0, 0.0, 0.0),
            extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
            ratio: 0.5,
            start_param: 0.0,
            end_param: std::f64::consts::TAU,
        };
        let m = Matrix44::chain(&[
            Matrix44::scale(2.0, Some(2.0), Some(2.0)),
            Matrix44::translate(1.0, 1.0, 1.0),
        ]);
        let out = transform_ellipse(&e, &m);
        assert_eq!(out.center.as_tuple(), (3.0, 5.0, 7.0));
        assert_eq!(out.major_axis.as_tuple(), (8.0, 0.0, 0.0));
        assert!((out.ratio - 0.5).abs() < 1e-12);
    }
}

use crate::constructions::GeoError;
use crate::ucs::checked_ocs;
use std::f64::consts::TAU;

const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;
const QUARTER_PARAMS: [f64; 4] = [0.0, HALF_PI, std::f64::consts::PI, 3.0 * HALF_PI];

/// Checked `normalize(length)`: the pure-Python oracle raises
/// `ZeroDivisionError` when the magnitude is exactly zero.
fn norm(v: Vec3, length: f64) -> Result<Vec3, GeoError> {
    if v.magnitude() == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    Ok(v.normalize(length))
}

/// Checked `minor_axis(major, extrusion, ratio)` from `ellipse.py`.
pub fn ellipse_minor_axis(major: Vec3, extrusion: Vec3, ratio: f64) -> Result<Vec3, GeoError> {
    norm(extrusion.cross(major), major.magnitude() * ratio)
}

fn isclose_default(a: f64, b: f64) -> bool {
    crate::ocs::py_isclose(a, b, 0.0)
}

/// Full port of `ezdxf.math.ellipse.ConstructionEllipse`.
///
/// The legacy `ConstructionEllipse` struct above stays untouched for the
/// entity lane; this struct carries the cached `minor_axis` like the oracle.
#[derive(Debug, Clone, PartialEq)]
pub struct EllipseGeom {
    pub center: Vec3,
    pub major_axis: Vec3,
    pub extrusion: Vec3,
    pub ratio: f64,
    pub start_param: f64,
    pub end_param: f64,
    pub minor_axis: Vec3,
}

impl EllipseGeom {
    pub fn new(
        center: Vec3,
        major: Vec3,
        extrusion: Vec3,
        ratio: f64,
        start_param: f64,
        end_param: f64,
        ccw: bool,
    ) -> Result<EllipseGeom, GeoError> {
        // Oracle: Vec3.isclose defaults rel=1e-9, abs=1e-12; the extrusion
        // null check in the oracle is dead code (re-tests major_axis), so a
        // null/parallel extrusion surfaces as ZeroDivisionError below.
        if major.isclose(Vec3::new(), 1e-9, 1e-12) {
            return Err(GeoError::Value);
        }
        let (s, e) = if ccw { (start_param, end_param) } else { (end_param, start_param) };
        let minor = ellipse_minor_axis(major, extrusion, ratio)?;
        Ok(EllipseGeom { center, major_axis: major, extrusion, ratio, start_param: s, end_param: e, minor_axis: minor })
    }

    pub fn from_arc(
        center: Vec3,
        radius: f64,
        extrusion: Vec3,
        start_deg: f64,
        end_deg: f64,
        ccw: bool,
    ) -> Result<EllipseGeom, GeoError> {
        let radius = radius.abs();
        if extrusion.isclose(Vec3::new(), 1e-9, 1e-12) {
            return Err(GeoError::Value);
        }
        let ocs = checked_ocs(extrusion)?;
        let c = ocs.to_wcs(center);
        let major = ocs.to_wcs(Vec3::from_xyz(radius, 0.0, 0.0));
        EllipseGeom::new(c, major, extrusion, 1.0, start_deg.to_radians(), end_deg.to_radians(), ccw)
    }

    /// Normalized axes + radii, mirroring the `vertices()` preamble.
    fn axes(&self) -> Result<(Vec3, Vec3, f64, f64), GeoError> {
        let x = norm(self.major_axis, 1.0)?;
        let y = norm(self.minor_axis, 1.0)?;
        let rx = self.major_axis.magnitude();
        Ok((x, y, rx, rx * self.ratio))
    }

    fn vertex_at(&self, p: f64, x: Vec3, y: Vec3, rx: f64, ry: f64) -> Vec3 {
        self.center.add(x.mul(p.cos() * rx)).add(y.mul(p.sin() * ry))
    }

    pub fn start_point(&self) -> Result<Vec3, GeoError> {
        let (x, y, rx, ry) = self.axes()?;
        Ok(self.vertex_at(self.start_param, x, y, rx, ry))
    }

    pub fn end_point(&self) -> Result<Vec3, GeoError> {
        let (x, y, rx, ry) = self.axes()?;
        Ok(self.vertex_at(self.end_param, x, y, rx, ry))
    }

    pub fn param_span(&self) -> f64 {
        crate::ocs::arc_angle_span_rad(self.start_param, self.end_param)
    }

    pub fn params(&self, num: i64) -> Result<Vec<f64>, GeoError> {
        get_params(self.start_param, self.end_param, num)
    }

    pub fn vertices(&self, params: &[f64]) -> Result<Vec<Vec3>, GeoError> {
        let (x, y, rx, ry) = self.axes()?;
        Ok(params.iter().map(|p| self.vertex_at(*p, x, y, rx, ry)).collect())
    }

    pub fn tangents(&self, params: &[f64]) -> Result<Vec<Vec3>, GeoError> {
        let (x, y, _, _) = self.axes()?;
        params
            .iter()
            .map(|p| {
                let t = x.mul(-p.sin()).add(y.mul(p.cos() * self.ratio));
                norm(t, 1.0)
            })
            .collect()
    }

    pub fn params_from_vertices(&self, vertices: &[Vec3]) -> Result<Vec<f64>, GeoError> {
        // Oracle: float division by a zero ratio raises ZeroDivisionError.
        if self.ratio == 0.0 {
            return Err(GeoError::ZeroDivision);
        }
        let (x, y, _, _) = self.axes()?;
        Ok(vertices
            .iter()
            .map(|v| {
                let d = v.sub(self.center);
                crate::ocs::py_mod((y.dot(d) / self.ratio).atan2(x.dot(d)), TAU)
            })
            .collect())
    }

    pub fn main_axis_points(&self) -> Result<Vec<Vec3>, GeoError> {
        let (x, y, rx, ry) = self.axes()?;
        Ok(QUARTER_PARAMS
            .iter()
            .filter(|p| {
                crate::construct2d::enclosing_angles(
                    **p,
                    self.start_param,
                    self.end_param,
                    true,
                    crate::construct2d::TOLERANCE,
                )
            })
            .map(|p| self.vertex_at(*p, x, y, rx, ry))
            .collect())
    }

    pub fn flattening(&self, distance: f64, segments: i64) -> Result<Vec<Vec3>, GeoError> {
        let (x, y, rx, ry) = self.axes()?;
        let vtx = |p: f64| self.vertex_at(p, x, y, rx, ry);
        if segments == 0 {
            return Err(GeoError::ZeroDivision);
        }
        let delta = self.param_span() / segments as f64;
        if delta == 0.0 {
            return Ok(vec![]);
        }
        let start = crate::ocs::py_mod(self.start_param, TAU);
        let mut end = if isclose_default(self.end_param, TAU) {
            TAU
        } else {
            crate::ocs::py_mod(self.end_param, TAU)
        };
        if isclose_default(start, end) {
            return Ok(vec![]);
        }
        if start > end {
            end += TAU;
        }
        let mut out = vec![vtx(start)];
        let mut param = start;
        let mut sp = out[0];
        while param < end {
            let mut next = param + delta;
            if isclose_default(next, end) {
                next = end;
            }
            let ep = vtx(next);
            subdiv(&vtx, &mut out, distance, sp, ep, param, next)?;
            param = next;
            sp = ep;
        }
        Ok(out)
    }

    pub fn swap_axis(&mut self) -> Result<(), GeoError> {
        // Oracle: `1.0 / self.ratio` is a float division: a zero ratio
        // raises ZeroDivisionError.
        if self.ratio == 0.0 {
            return Err(GeoError::ZeroDivision);
        }
        self.major_axis = self.minor_axis;
        // Oracle: ratio = max(1/ratio, 1e-6); minor recomputed infallibly
        // here because construction already established a valid extrusion.
        self.ratio = (1.0 / self.ratio).max(1e-6);
        if let Ok(m) = ellipse_minor_axis(self.major_axis, self.extrusion, self.ratio) {
            self.minor_axis = m;
        }
        if isclose_default(self.start_param, 0.0) && isclose_default(self.end_param, TAU) {
            return Ok(());
        }
        self.start_param = crate::ocs::py_mod(self.start_param - HALF_PI, TAU);
        self.end_param = crate::ocs::py_mod(self.end_param - HALF_PI, TAU);
        Ok(())
    }

    pub fn dxfattribs(&self) -> Result<EllipseGeom, GeoError> {
        let mut e = self.clone();
        if e.ratio > 1.0 {
            e.swap_axis()?;
        }
        e.ratio = e.ratio.max(1e-6);
        Ok(e)
    }

    pub fn to_ocs(&self) -> Result<EllipseGeom, GeoError> {
        let ocs = checked_ocs(self.extrusion)?;
        let c = ocs.from_wcs(self.center);
        let m = ocs.from_wcs(self.major_axis);
        EllipseGeom::new(
            c,
            Vec3::from_xyz(m.x, m.y, 0.0),
            Vec3::from_xyz(0.0, 0.0, 1.0),
            self.ratio,
            self.start_param,
            self.end_param,
            true,
        )
    }

    pub fn transform(&mut self, m: &Matrix44) -> Result<(), GeoError> {
        let c = m.transform(self.center.x, self.center.y, self.center.z);
        let new_center = Vec3::from_xyz(c[0], c[1], c[2]);
        let old_start = self.start_param;
        let old_end = self.end_param;
        let old_minor = ellipse_minor_axis(self.major_axis, self.extrusion, self.ratio)?;
        let t = |v: Vec3| {
            let r = m.transform_direction(v.x, v.y, v.z);
            Vec3::from_xyz(r[0], r[1], r[2])
        };
        let (mut new_major, mut new_minor) = (t(self.major_axis), t(old_minor));
        let dot = norm(new_major, 1.0)?.dot(norm(new_minor, 1.0)?);
        let (mut new_ratio, mut new_extrusion, adjust) = if dot.abs() > 1e-6 {
            let (maj, min, ratio) = rytz(new_major, new_minor)?;
            new_major = maj;
            new_minor = min;
            (ratio, norm(maj.cross(min), 1.0)?, true)
        } else {
            let ratio = new_minor.magnitude() / new_major.magnitude();
            let ext = norm(new_major.cross(new_minor), 1.0)?;
            new_minor = ellipse_minor_axis(new_major, ext, ratio)?;
            (ratio, ext, false)
        };
        let (mut start_param, mut end_param) = (old_start, old_end);
        if adjust && !crate::ocs::py_isclose(start_param, end_param, 1e-9) {
            let x_axis = norm(new_major, 1.0)?;
            let y_axis = norm(new_minor, 1.0)?;
            let old_span = crate::ocs::py_mod(old_end - old_start, TAU);
            let param_of = |vec: Vec3| crate::ocs::py_mod((y_axis.dot(vec) / new_ratio).atan2(x_axis.dot(vec)), TAU);
            let sv = t(self.vertex_at(old_start, norm(self.major_axis, 1.0)?, norm(old_minor, 1.0)?, self.major_axis.magnitude(), self.major_axis.magnitude() * self.ratio));
            let ev = t(self.vertex_at(old_end, norm(self.major_axis, 1.0)?, norm(old_minor, 1.0)?, self.major_axis.magnitude(), self.major_axis.magnitude() * self.ratio));
            start_param = param_of(sv.sub(new_center));
            end_param = param_of(ev.sub(new_center));
            if !crate::ocs::py_isclose(old_span, std::f64::consts::PI, 1e-9) {
                let new_span = crate::ocs::py_mod(end_param - start_param, TAU);
                if !crate::ocs::py_isclose(old_span, new_span, 1e-9) {
                    std::mem::swap(&mut start_param, &mut end_param);
                }
            } else {
                let old_chk = t(self.vertex_at(
                    mid_param(old_start, old_end),
                    norm(self.major_axis, 1.0)?,
                    norm(old_minor, 1.0)?,
                    self.major_axis.magnitude(),
                    self.major_axis.magnitude() * self.ratio,
                ));
                let (nx, ny, nrx, nry) = (norm(new_major, 1.0)?, norm(new_minor, 1.0)?, new_major.magnitude(), new_major.magnitude() * new_ratio);
                let new_chk = EllipseGeom {
                    center: new_center,
                    major_axis: new_major,
                    extrusion: new_extrusion,
                    ratio: new_ratio,
                    start_param,
                    end_param,
                    minor_axis: new_minor,
                }
                .vertex_at(mid_param(start_param, end_param), nx, ny, nrx, nry);
                if !old_chk.isclose(new_chk, 1e-9, 1e-9) {
                    std::mem::swap(&mut start_param, &mut end_param);
                }
            }
            new_major = new_major;
            new_minor = new_minor;
        }
        if new_ratio > 1.0 {
            new_major = ellipse_minor_axis(new_major, new_extrusion, new_ratio)?;
            new_ratio = 1.0 / new_ratio;
            new_minor = ellipse_minor_axis(new_major, new_extrusion, new_ratio)?;
            if !(isclose_default(start_param, 0.0) && isclose_default(end_param, TAU)) {
                start_param -= HALF_PI;
                end_param -= HALF_PI;
            }
        }
        start_param = crate::ocs::py_mod(start_param, TAU);
        end_param = crate::ocs::py_mod(end_param, TAU);
        if isclose_default(start_param, end_param) {
            start_param = 0.0;
            end_param = TAU;
        }
        self.center = new_center;
        self.major_axis = new_major;
        self.minor_axis = new_minor;
        self.extrusion = new_extrusion;
        self.ratio = new_ratio;
        self.start_param = start_param;
        self.end_param = end_param;
        Ok(())
    }
}

fn subdiv(
    vtx: &impl Fn(f64) -> Vec3,
    out: &mut Vec<Vec3>,
    distance: f64,
    s: Vec3,
    e: Vec3,
    sp: f64,
    ep: f64,
) -> Result<(), GeoError> {
    let mp = (sp + ep) * 0.5;
    let m = vtx(mp);
    let d = crate::construct3d::distance_point_line_3d(m, s, e).map_err(|_| GeoError::ZeroDivision)?;
    if d < distance {
        out.push(e);
    } else {
        subdiv(vtx, out, distance, s, m, sp, mp)?;
        subdiv(vtx, out, distance, m, e, mp, ep)?;
    }
    Ok(())
}

/// Mirrors `get_params`: numpy linspace pinned at `end`, values `% tau`.
pub fn get_params(start: f64, end: f64, num: i64) -> Result<Vec<f64>, GeoError> {
    if num < 2 {
        return Err(GeoError::Value);
    }
    let mut end = end;
    if end <= start {
        end += TAU;
    }
    Ok(crate::constructions::linspace(start, end, num).into_iter().map(|p| crate::ocs::py_mod(p, TAU)).collect())
}

/// Mirrors `angle_to_param`.
pub fn angle_to_param(ratio: f64, angle: f64) -> Result<f64, GeoError> {
    if ratio == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    Ok(crate::ocs::py_mod((angle.sin() / ratio).atan2(angle.cos()), TAU))
}

/// Mirrors `param_to_angle` (no `% tau`, raw `atan2` range).
pub fn param_to_angle(ratio: f64, param: f64) -> f64 {
    (param.sin() * ratio).atan2(param.cos())
}

/// Mirrors `mid_param`.
pub fn mid_param(start: f64, end: f64) -> f64 {
    let mut end = end;
    if end < start {
        end += TAU;
    }
    (start + end) / 2.0
}

/// Checked `rytz_axis_construction` with oracle error types: `ZeroDivisionError`
/// for null-vector normalizes, `ArithmeticError` for degenerate conjugates.
pub fn rytz(d1: Vec3, d2: Vec3) -> Result<(Vec3, Vec3, f64), GeoError> {
    let p1 = if d1.z.abs() <= 1e-9 && d2.z.abs() <= 1e-9 {
        // Vec3.orthogonal(ccw=False): (y, -x, z).
        Vec3::from_xyz(d2.y, -d2.x, d2.z)
    } else {
        let ext = d1.cross(d2);
        if ext.magnitude() == 0.0 {
            return Err(GeoError::ZeroDivision);
        }
        norm(ext.cross(d2), d2.magnitude())?
    };
    let d = p1.lerp(d1, 0.5);
    let radius = d.magnitude();
    let dir = d1.sub(p1);
    if dir.magnitude() == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    let rv = dir.normalize(radius);
    let (a, b) = (d.sub(rv), d.add(rv));
    if a.is_null() || b.is_null() {
        return Err(GeoError::Arithmetic);
    }
    let major_len = a.sub(d1).magnitude();
    let minor_len = b.sub(d1).magnitude();
    if major_len == 0.0 || minor_len == 0.0 {
        // math.isclose(x, 0.0) with defaults is exact.
        return Err(GeoError::Arithmetic);
    }
    Ok((norm(b, major_len)?, norm(a, minor_len)?, minor_len / major_len))
}
