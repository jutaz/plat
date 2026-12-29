//! Port of `ezdxf.math._bezier3p` / `_bezier4p` (3D curves only).

use crate::constructions::GeoError;
use crate::mat4::Matrix44;
use crate::ocs::{arc_angle_span_deg, py_isclose, py_mod};
use crate::vec3::Vec3;
use std::f64::consts::{PI, TAU};

const DEG2RAD: f64 = PI / 180.0;
const TANGENT_FACTOR: f64 = 4.0 / 3.0;

fn check_t(t: f64) -> Result<(), GeoError> {
    if (0.0..=1.0).contains(&t) {
        Ok(())
    } else {
        Err(GeoError::Value)
    }
}

const RECURSION_LIMIT: i64 = 1000;
const ABS_TOL: f64 = 1e-12;
const REL_TOL: f64 = 1e-9;

/// Mirrors the Cython `Bezier3P` / `Bezier4P` (the oracle): control points are
/// kept as given, evaluation works relative to the start point.
#[derive(Debug, Clone)]
pub struct Bezier {
    cps: Vec<Vec3>,
    rel: Vec<Vec3>,
}

impl Bezier {
    pub fn new(defpoints: &[Vec3], count: usize) -> Result<Bezier, GeoError> {
        if defpoints.len() != count {
            return Err(GeoError::Value);
        }
        let o = defpoints[0];
        Ok(Bezier { cps: defpoints.to_vec(), rel: defpoints.iter().map(|p| p.sub(o)).collect() })
    }

    fn cubic(&self) -> bool {
        self.cps.len() == 4
    }

    pub fn control_points(&self) -> Vec<Vec3> {
        self.cps.clone()
    }

    fn iadd_mul(acc: Vec3, b: Vec3, c: f64) -> Vec3 {
        Vec3::from_xyz(acc.x + b.x * c, acc.y + b.y * c, acc.z + b.z * c)
    }

    fn curve_point(&self, t: f64) -> Vec3 {
        let mut r = Vec3::new();
        if self.cubic() {
            let t2 = t * t;
            let omt = 1.0 - t;
            let b = 3.0 * omt * omt * t;
            let c = 3.0 * omt * t2;
            let d = t2 * t;
            r = Self::iadd_mul(r, self.rel[1], b);
            r = Self::iadd_mul(r, self.rel[2], c);
            r = Self::iadd_mul(r, self.rel[3], d);
        } else {
            let b = 2.0 * t * (1.0 - t);
            let c = t * t;
            r = Self::iadd_mul(r, self.rel[1], b);
            r = Self::iadd_mul(r, self.rel[2], c);
        }
        let o = self.cps[0];
        Vec3::from_xyz(r.x + o.x, r.y + o.y, r.z + o.z)
    }

    fn curve_tangent(&self, t: f64) -> Vec3 {
        let mut r = Vec3::new();
        if self.cubic() {
            let t2 = t * t;
            let b = 3.0 * (1.0 - 4.0 * t + 3.0 * t2);
            let c = 3.0 * t * (2.0 - 3.0 * t);
            let d = 3.0 * t2;
            r = Self::iadd_mul(r, self.rel[1], b);
            r = Self::iadd_mul(r, self.rel[2], c);
            r = Self::iadd_mul(r, self.rel[3], d);
        } else {
            let b = 2.0 - 4.0 * t;
            let c = 2.0 * t;
            r = Self::iadd_mul(r, self.rel[1], b);
            r = Self::iadd_mul(r, self.rel[2], c);
        }
        r
    }

    pub fn point(&self, t: f64) -> Result<Vec3, GeoError> {
        check_t(t)?;
        if t == 0.0 {
            return Ok(self.cps[0]);
        }
        if t == 1.0 {
            return Ok(*self.cps.last().unwrap());
        }
        Ok(self.curve_point(t))
    }

    pub fn tangent(&self, t: f64) -> Result<Vec3, GeoError> {
        check_t(t)?;
        Ok(self.curve_tangent(t))
    }

    pub fn approximate(&self, segments: i64) -> Result<Vec<Vec3>, GeoError> {
        if segments < 1 || segments > 1_000_000 {
            return Err(GeoError::Value);
        }
        let delta_t = 1.0 / segments as f64;
        let mut out = vec![self.cps[0]];
        for s in 1..segments {
            out.push(self.curve_point(delta_t * s as f64));
        }
        out.push(*self.cps.last().unwrap());
        Ok(out)
    }

    pub fn approximated_length(&self, segments: i64) -> Result<f64, GeoError> {
        let pts = self.approximate(segments)?;
        let mut length = 0.0;
        for w in pts.windows(2) {
            length += w[0].distance(w[1]);
        }
        Ok(length)
    }

    fn flatten(&self, out: &mut Vec<Vec3>, level: &mut i64, error: &mut bool, distance: f64, sp: Vec3, ep: Vec3, st: f64, et: f64) {
        if *error {
            return;
        }
        if *level >= RECURSION_LIMIT {
            *error = true;
            return;
        }
        *level += 1;
        let mid_t = (st + et) * 0.5;
        let mid = self.curve_point(mid_t);
        let d = mid.distance(sp.lerp(ep, 0.5));
        if d < distance {
            out.push(ep);
        } else {
            self.flatten(out, level, error, distance, sp, mid, st, mid_t);
            if !*error {
                self.flatten(out, level, error, distance, mid, ep, mid_t, et);
            }
        }
        *level -= 1;
    }

    pub fn flattening(&self, distance: f64, segments: i64) -> Result<Vec<Vec3>, GeoError> {
        if !distance.is_finite() || distance <= 0.0 {
            return Err(GeoError::Value);
        }
        if segments < 1 || segments > 1_000_000 {
            return Err(GeoError::Value);
        }
        let dt = 1.0 / segments as f64;
        let mut t0 = 0.0;
        let mut start = self.cps[0];
        let mut out = vec![start];
        while t0 < 1.0 {
            let mut t1 = t0 + dt;
            if t1 <= t0 {
                t1 = 1.0;
            }
            let end;
            if py_isclose(t1, 1.0, ABS_TOL) {
                end = *self.cps.last().unwrap();
                t1 = 1.0;
            } else {
                end = self.curve_point(t1);
            }
            let (mut level, mut error) = (0, false);
            self.flatten(&mut out, &mut level, &mut error, distance, start, end, t0, t1);
            if error {
                return Err(GeoError::Recursion);
            }
            t0 = t1;
            start = end;
        }
        Ok(out)
    }

    pub fn reverse(&self) -> Result<Bezier, GeoError> {
        let mut cp = self.cps.clone();
        cp.reverse();
        Bezier::new(&cp, cp.len())
    }

    pub fn transform(&self, m: &Matrix44) -> Result<Bezier, GeoError> {
        let cp: Vec<Vec3> = self
            .cps
            .iter()
            .map(|p| {
                let r = m.transform(p.x, p.y, p.z);
                Vec3::from_xyz(r[0], r[1], r[2])
            })
            .collect();
        Bezier::new(&cp, cp.len())
    }
}

pub fn cubic_bezier_arc_parameters(start: f64, end: f64, segments: i64) -> Result<Vec<[Vec3; 4]>, GeoError> {
    if !start.is_finite() || !end.is_finite() {
        return Err(GeoError::Value);
    }
    if segments < 1 || segments > 1_000_000 {
        return Err(GeoError::Value);
    }
    let delta = end - start;
    if !delta.is_finite() || delta <= 0.0 {
        return Err(GeoError::Value);
    }
    let arc_count = ((delta / PI * 2.0).ceil() as i64).max(segments);
    if arc_count > 1_000_000 {
        return Err(GeoError::Value);
    }
    let segment_angle = delta / arc_count as f64;
    let tangent_length = TANGENT_FACTOR * (segment_angle / 4.0).tan();
    let mut angle = start;
    let mut end_point = Vec3::from_angle(angle, 1.0);
    let mut out = vec![];
    for _ in 0..arc_count {
        let sp = end_point;
        angle += segment_angle;
        end_point = Vec3::from_angle(angle, 1.0);
        let c1 = Vec3::from_xyz(sp.x - sp.y * tangent_length, sp.y + sp.x * tangent_length, 0.0);
        let c2 = Vec3::from_xyz(
            end_point.x + end_point.y * tangent_length,
            end_point.y - end_point.x * tangent_length,
            0.0,
        );
        out.push([sp, c1, c2, end_point]);
    }
    Ok(out)
}

pub fn cubic_bezier_from_arc(center: Vec3, radius: f64, start_angle: f64, end_angle: f64, segments: i64) -> Result<Vec<Bezier>, GeoError> {
    if !radius.is_finite() {
        return Err(GeoError::Value);
    }
    if !start_angle.is_finite() || !end_angle.is_finite() {
        return Err(GeoError::Value);
    }
    if segments < 1 || segments > 1_000_000 {
        return Err(GeoError::Value);
    }
    let span = arc_angle_span_deg(start_angle, end_angle);
    if span.abs() < 1e-9 {
        return Ok(vec![]);
    }
    let s = start_angle;
    let start = py_mod(s * DEG2RAD, TAU);
    let mut end = (s + span) * DEG2RAD;
    while start > end {
        end += TAU;
    }
    cubic_bezier_arc_parameters(start, end, segments)?
        .into_iter()
        .map(|cps| {
            let pts: Vec<Vec3> = cps.iter().map(|p| center.add(p.mul(radius))).collect();
            Bezier::new(&pts, 4)
        })
        .collect()
}

pub fn cubic_bezier_from_ellipse(
    center: Vec3,
    major: Vec3,
    extrusion: Vec3,
    ratio: f64,
    start_param: f64,
    end_param: f64,
    segments: i64,
) -> Result<Vec<[Vec3; 4]>, GeoError> {
    if segments < 1 || segments > 1_000_000 {
        return Err(GeoError::Value);
    }
    use crate::ellipse::EllipseGeom;
    let e = EllipseGeom::new(center, major, extrusion, ratio, start_param, end_param, true)?;
    if e.start_param.is_infinite() || e.end_param.is_infinite() {
        return Err(GeoError::Overflow);
    }
    let span = e.param_span();
    if span.is_infinite() {
        return Err(GeoError::Overflow);
    }
    if span.abs() < 1e-9 {
        return Ok(vec![]);
    }
    let start = crate::ocs::py_mod(e.start_param, TAU);
    let mut end = start + span;
    while start > end {
        end += TAU;
    }
    let center = e.center;
    let major = e.major_axis;
    let y_axis = e.minor_axis;
    Ok(cubic_bezier_arc_parameters(start, end, segments)?
        .into_iter()
        .map(|cps| {
            cps.map(|p| {
                Vec3::from_xyz(
                    center.x + major.x * p.x + y_axis.x * p.y,
                    center.y + major.y * p.x + y_axis.y * p.y,
                    center.z + major.z * p.x + y_axis.z * p.y,
                )
            })
        })
        .collect())
}
