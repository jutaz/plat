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
