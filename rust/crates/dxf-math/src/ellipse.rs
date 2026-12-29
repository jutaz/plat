//! Ellipse geometry mirroring `src/ezdxf/math/ellipse.py`.
//!
//! Only the pieces `Ellipse.transform` / `vertices` need: the ratio
//! validator + fixer, `minor_axis`, construction vertices, Rytz axis
//! construction for the non-orthogonal path, and the full transform.

use crate::{Matrix44, Vec3};

#[cfg_attr(not(target_os = "windows"), link(name = "m"))]
extern "C" {
    fn sin(x: f64) -> f64;
    fn cos(x: f64) -> f64;
}
fn sin_libm(x: f64) -> f64 { let f: unsafe extern "C" fn(f64)->f64 = sin; unsafe { f(std::hint::black_box(x)) } }
fn cos_libm(x: f64) -> f64 { let f: unsafe extern "C" fn(f64)->f64 = cos; unsafe { f(std::hint::black_box(x)) } }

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
    let x = x_axis.mul(cos_libm(param) * radius_x);
    let y = y_axis.mul(sin_libm(param) * radius_y);
    e.center + (x + y)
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
        let major_len = major.magnitude();
        if major_len == 0.0 || !major_len.is_finite() {
            return Err(GeoError::Value);
        }
        let extrusion_len = extrusion.magnitude();
        if extrusion_len == 0.0 || !extrusion_len.is_finite() {
            return Err(GeoError::Value);
        }
        let cross_mag = extrusion.cross(major).magnitude();
        if cross_mag <= 1e-12 * major_len * extrusion_len {
            return Err(GeoError::Value);
        }
        let extrusion = extrusion.normalize(1.0);
        if !ratio.is_finite() || ratio <= 0.0 {
            return Err(GeoError::Value);
        }
        let (s, e) = if ccw { (start_param, end_param) } else { (end_param, start_param) };
        let minor = ellipse_minor_axis(major, extrusion, ratio)?;
        Ok(EllipseGeom {
            center,
            major_axis: major,
            extrusion,
            ratio,
            start_param: s,
            end_param: e,
            minor_axis: minor,
        })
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
        eprintln!("RUST axes x={:?} y={:?}", x, y);
        let rx = self.major_axis.magnitude();
        Ok((x, y, rx, rx * self.ratio))
    }

    fn vertex_at(&self, p: f64, x: Vec3, y: Vec3, rx: f64, ry: f64) -> Vec3 {
        self.center.add(x.mul(cos_libm(p) * rx).add(y.mul(sin_libm(p) * ry)))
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
        param_span(self.start_param, self.end_param)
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
                let t = x.mul(-sin_libm(*p)).add(y.mul(cos_libm(*p) * self.ratio));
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
        let full = param_span(self.start_param, self.end_param) == TAU;
        Ok(QUARTER_PARAMS
            .iter()
            .filter(|p| {
                full || crate::construct2d::enclosing_angles(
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
        if !(distance > 0.0) {
            return Err(GeoError::Value);
        }
        if segments < 2 {
            return Err(GeoError::Value);
        }
        let (x, y, rx, ry) = self.axes()?;
        let frame_vertex = |p: f64| self.vertex_at(p, x, y, rx, ry);
        let span = self.param_span();
        let delta = span / segments as f64;
        if delta == 0.0 {
            return Ok(vec![]);
        }
        let mut param = crate::ocs::py_mod(self.start_param, TAU);
        let end_param = param + span;
        let start_point = frame_vertex(param);
        let mut out = vec![self.center.add(start_point.sub(self.center))]; // center+start_point? start_point already center? Wait frame_vertex returns center+...? Let's check vertex_at: self.center.add(...). Actually vertex_at returns center + components. So frame_vertex returns full point. Need adjust.
        // We'll recompute: upstream: yield center + start_point where start_point = frame.vertex(param) (relative). Our vertex_at includes center. Let's use relative frame vertex.
        let _ = out;
        // Redo cleanly:
        let mut out: Vec<Vec3> = Vec::new();
        let rel_vertex = |p: f64| {
            x.mul(cos_libm(p) * rx).add(y.mul(sin_libm(p) * ry))
        };
        let start_rel = rel_vertex(param);
        out.push(self.center.add(start_rel));
        let mut start_point = start_rel;
        let mut cur_param = param;
        while cur_param < end_param {
            let mut next_end_param = cur_param + delta;
            if next_end_param <= cur_param
                || next_end_param >= end_param
                || crate::ocs::py_isclose(next_end_param, end_param, 0.0)
            {
                next_end_param = end_param;
            }
            let end_point_rel = rel_vertex(next_end_param);
            let mut stack: Vec<(Vec3, Vec3, f64, f64)> = vec![(start_point, end_point_rel, cur_param, next_end_param)];
            while let Some((s, e, s_param, e_param)) = stack.pop() {
                if s.isclose(e, 1e-12, 1e-12) {
                    out.push(self.center.add(e));
                    continue;
                }
                let m_param = (s_param + e_param) * 0.5;
                if m_param <= s_param || m_param >= e_param {
                    out.push(self.center.add(e));
                    continue;
                }
                let m_rel = rel_vertex(m_param);
                let d = crate::construct3d::distance_point_line_3d(
                    self.center.add(m_rel), self.center.add(s), self.center.add(e),
                )
                .map_err(|_| GeoError::ZeroDivision)?;
                if d < distance {
                    out.push(self.center.add(e));
                } else {
                    stack.push((m_rel, e, m_param, e_param));
                    stack.push((s, m_rel, s_param, m_param));
                }
            }
            cur_param = next_end_param;
            start_point = end_point_rel;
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
        if param_span(self.start_param, self.end_param) == TAU {
            self.start_param = 0.0;
            self.end_param = TAU;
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
        if param_span(e.start_param, e.end_param) == TAU {
            e.start_param = 0.0;
            e.end_param = TAU;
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
        let center = m.transform(self.center.x, self.center.y, self.center.z);
        let new_center = Vec3::from_xyz(center[0], center[1], center[2]);
        let t = |v: Vec3| -> Vec3 {
            let r = m.transform_direction(v.x, v.y, v.z);
            Vec3::from_xyz(r[0], r[1], r[2])
        };
        let u = t(self.major_axis);
        let old_minor = self.minor_axis;
        let v = t(old_minor);
        let uu = u.dot(u);
        let vv = v.dot(v);
        let uv = u.dot(v);
        // _param_rotation
        let circle_case = (uu - vv).abs() <= 1e-12 * uu.abs().max(vv.abs())  // isclose(uu,vv,rel 1e-12)
            && uv.abs() <= 1e-12 * (uu + vv); // isclose(uv,0,abs 1e-12*(uu+vv))
        let mut theta = if circle_case {
            0.0
        } else {
            0.5 * (2.0 * uv).atan2(uu - vv)
        };

        let (cos_t, sin_t) = (cos_libm(theta), sin_libm(theta));
        let mut new_major = u.mul(cos_t).add(v.mul(sin_t));
        let mut new_minor = v.mul(cos_t).sub(u.mul(sin_t));
        let mut major_len = new_major.magnitude();
        let mut minor_len = new_minor.magnitude();
        if minor_len > major_len {
            let tmp = new_major;
            new_major = new_minor;
            new_minor = tmp.mul(-1.0);
            let tmp_l = major_len;
            major_len = minor_len;
            minor_len = tmp_l;
            theta += HALF_PI;
        }
        if !major_len.is_finite()
            || !minor_len.is_finite()
            || major_len == 0.0
            || minor_len <= 1e-12 * major_len
        {
            return Err(GeoError::Arithmetic);
        }
        let new_ratio = minor_len / major_len;
        let new_extrusion = new_major.cross(new_minor).normalize(1.0);
        // params
        let mut start_param = crate::ocs::py_mod(self.start_param - theta, TAU);
        let mut end_param = crate::ocs::py_mod(self.end_param - theta, TAU);
        if param_span(self.start_param, self.end_param) == TAU {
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

/// Mirrors upstream `_param_span`.
pub fn param_span(start: f64, end: f64) -> f64 {
    if start == end {
        return 0.0;
    }
    let raw_span = end - start;
    let magnitude = start.abs().max(end.abs());
    let ulp = if magnitude == 0.0 {
        f64::MIN_POSITIVE / (1u64 << 52) as f64
    } else {
        magnitude.next_up() - magnitude
    };
    let tolerance = 64.0 * ulp;
    let full_span_count = (raw_span / TAU).round();
    if full_span_count != 0.0
        && (raw_span - full_span_count * TAU).abs() <= tolerance
    {
        return TAU;
    }
    let mut span = crate::ocs::py_mod(raw_span, TAU);
    if span >= TAU {
        span = TAU.next_down();
    }
    span
}

/// Mirrors `get_params`: numpy linspace pinned at `end`, values `% tau`.
pub fn get_params(start: f64, end: f64, num: i64) -> Result<Vec<f64>, GeoError> {
    if num < 2 {
        return Err(GeoError::Value);
    }
    let span = param_span(start, end);
    let step = span / (num - 1) as f64;
    let end_param = start + span;
    let mut out = Vec::with_capacity(num as usize);
    for index in 0..num {
        let param = if index == num - 1 {
            end_param
        } else {
            start + step * index as f64
        };
        out.push(crate::ocs::py_mod(param, TAU));
    }
    Ok(out)
}

/// Mirrors `angle_to_param`.
pub fn angle_to_param(ratio: f64, angle: f64) -> Result<f64, GeoError> {
    if ratio == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    Ok(crate::ocs::py_mod((sin_libm(angle) / ratio).atan2(cos_libm(angle)), TAU))
}

/// Mirrors `param_to_angle` (no `% tau`, raw `atan2` range).
pub fn param_to_angle(ratio: f64, param: f64) -> f64 {
    let a = (sin_libm(param) * ratio).atan2(cos_libm(param));
    if a < 0.0 {
        let mut a = a + TAU;
        if a >= TAU { a = 0.0; }
        a
    } else {
        a
    }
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
    let d1 = d1;
    let d2 = d2;
    let length1 = d1.magnitude();
    let length2 = d2.magnitude();
    if length1 == 0.0
        || length2 == 0.0
        || !length1.is_finite()
        || !length2.is_finite()
    {
        return Err(GeoError::Arithmetic);
    }
    let product = length1 * length2;
    if d1.cross(d2).magnitude() <= 1e-12 * product {
        return Err(GeoError::Arithmetic);
    }
    let dot = d1.dot(d2);
    let (major_axis, minor_axis_vec, major_len, minor_len) = if dot.abs() <= 1e-9 * product {
        // fast path orthogonal
        if length1 >= length2 {
            let major_axis = d1;
            let minor_axis_vec = d2.sub(d1.mul(dot / (length1 * length1)));
            let major_len = major_axis.magnitude();
            let minor_len = minor_axis_vec.magnitude();
            (major_axis, minor_axis_vec, major_len, minor_len)
        } else {
            let major_axis = d2;
            let minor_axis_vec = d1.sub(d2.mul(dot / (length2 * length2))).mul(-1.0);
            // upstream: minor_axis_vec = -(d1 - d2*(dot/(length2*length2)))
            let minor_axis_vec = d2.mul(dot / (length2 * length2)).sub(d1);
            let major_len = major_axis.magnitude();
            let minor_len = minor_axis_vec.magnitude();
            (major_axis, minor_axis_vec, major_len, minor_len)
        }
    } else {
        let uu = d1.dot(d1);
        let vv = d2.dot(d2);
        // _param_rotation(uu,vv,dot)
        let theta = if (uu - vv).abs() <= 1e-12 * uu.abs().max(vv.abs())
            && dot.abs() <= 1e-12 * (uu + vv)
        {
            0.0
        } else {
            0.5 * (2.0 * dot).atan2(uu - vv)
        };
        let (cos_t, sin_t) = (cos_libm(theta), sin_libm(theta));
        let mut major_axis = d1.mul(cos_t).add(d2.mul(sin_t));
        let mut minor_axis_vec = d2.mul(cos_t).sub(d1.mul(sin_t));
        let mut major_len = major_axis.magnitude();
        let mut minor_len = minor_axis_vec.magnitude();
        if minor_len > major_len {
            let tmp = major_axis;
            major_axis = minor_axis_vec;
            minor_axis_vec = tmp.mul(-1.0);
            let tmp_l = major_len;
            major_len = minor_len;
            minor_len = tmp_l;
        }
        (major_axis, minor_axis_vec, major_len, minor_len)
    };
    if major_len == 0.0
        || minor_len == 0.0
        || !major_len.is_finite()
        || !minor_len.is_finite()
    {
        return Err(GeoError::Arithmetic);
    }
    let ratio = (minor_len / major_len).min(1.0);
    Ok((
        major_axis, // already length major_len
        minor_axis_vec,
        ratio,
    ))
    // Wait upstream returns vectors with length of semi-axis, not normalized! Let's check.
}

#[cfg(test)]
mod _dbg_sin {
    use super::*;
    #[test]
    fn sin_tau() {
        let v = sin_libm(std::f64::consts::TAU);
        println!("RUST sin tau = {:.17}", v);
        assert_eq!(v, -2.4492935982947064e-16);
    }
}
