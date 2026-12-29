//! Port of `ezdxf.math.line` (ConstructionRay/Line), `ezdxf.math.circle`
//! (ConstructionCircle) and `ezdxf.math.offset2d`.

use crate::construct::intersection_line_line_2d;
use crate::construct2d::{is_point_left_of_line, MathError, TOLERANCE};
use crate::ocs::{arc_segment_count, py_isclose};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

pub type V = (f64, f64);

/// Python exception classes raised by the oracle, compared by name.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum GeoError {
    ZeroDivision,
    Transform,
    Value,
    Arithmetic,
    ParallelRays,
    Recursion,
    Type,
    Index,
    DxfValue,
    Assertion,
    Unsupported,
}

impl GeoError {
    pub fn name(self) -> &'static str {
        match self {
            GeoError::ZeroDivision => "ZeroDivisionError",
            GeoError::Transform => "TransformError",
            GeoError::Value => "ValueError",
            GeoError::Arithmetic => "ArithmeticError",
            GeoError::ParallelRays => "ParallelRaysError",
            GeoError::Recursion => "RecursionError",
            GeoError::Type => "TypeError",
            GeoError::Index => "IndexError",
            GeoError::DxfValue => "DXFValueError",
            GeoError::Assertion => "AssertionError",
            GeoError::Unsupported => "Unsupported",
        }
    }
}

const ABS_TOL: f64 = 1e-12;

/// `math.hypot(x, y)` of CPython >= 3.10: (nearly) correctly rounded, unlike
/// libm `hypot`. Uses an fma two-product residual and one Newton correction.
/// CPython 3.12+ `sum()` on floats: Neumaier-compensated summation
/// (gh-100425 made `sum` exact-ish). Bit-identical to `math.fsum` on the
/// probed inputs; naive left-to-right `+` differs by 1 ulp.
pub fn py_sum(v: &[f64]) -> f64 {
    let mut sum = 0.0;
    let mut comp = 0.0;
    for &x in v {
        let t = sum + x;
        comp += if sum.abs() >= x.abs() { (sum - t) + x } else { (x - t) + sum };
        sum = t;
    }
    sum + comp
}

pub fn py_hypot(x: f64, y: f64) -> f64 {
    let (ax, ay) = (x.abs(), y.abs());
    if !ax.is_finite() || !ay.is_finite() {
        return if ax.is_infinite() || ay.is_infinite() { f64::INFINITY } else { f64::NAN };
    }
    let (big, small) = if ax >= ay { (ax, ay) } else { (ay, ax) };
    if big == 0.0 {
        return 0.0;
    }
    let exp = big.log2().floor() as i32;
    let scale = 2f64.powi(-exp);
    let (a, b) = (big * scale, small * scale);
    let (a2, a2e) = (a * a, a.mul_add(a, -(a * a)));
    let (b2, b2e) = (b * b, b.mul_add(b, -(b * b)));
    let sum = a2 + b2;
    let sum_err = (a2 - sum) + b2 + a2e + b2e;
    let h = sum.sqrt();
    let h2 = h * h;
    let h2e = h.mul_add(h, -h2);
    let resid = (sum - h2) + (sum_err - h2e);
    (h + resid / (2.0 * h)) / scale
}

fn sub(a: V, b: V) -> V {
    (a.0 - b.0, a.1 - b.1)
}

fn mul(a: V, s: f64) -> V {
    (a.0 * s, a.1 * s)
}

fn dot(a: V, b: V) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn add(a: V, b: V) -> V {
    (a.0 + b.0, a.1 + b.1)
}

fn mag(a: V) -> f64 {
    let (ax, ay) = (a.0.abs(), a.1.abs());
    let m = ax.max(ay);
    if m == 0.0 { return 0.0; }
    if m.is_infinite() { return m; }
    m * ((a.0 / m) * (a.0 / m) + (a.1 / m) * (a.1 / m)).sqrt()
}

fn angle_of(a: V) -> f64 {
    a.1.atan2(a.0)
}

fn dist(a: V, b: V) -> f64 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    let (ax, ay) = (dx.abs(), dy.abs());
    let m = ax.max(ay);
    if m == 0.0 { return 0.0; }
    if m.is_infinite() { return m; }
    m * ((dx / m) * (dx / m) + (dy / m) * (dy / m)).sqrt()
}

fn lerp(a: V, b: V, f: f64) -> V {
    (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
}

fn from_angle(angle: f64, length: f64) -> V {
    (angle.cos() * length, angle.sin() * length)
}

fn normalize(a: V, length: f64) -> Result<V, GeoError> {
    let m = mag(a);
    if m == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    let ratio = length / m;
    Ok((a.0 * ratio, a.1 * ratio))
}

#[derive(Debug, Clone, Copy)]
pub struct Ray {
    pub location: V,
    pub direction: V,
    angle: f64,
    pub slope: Option<f64>,
    yof0: f64,
    pub is_vertical: bool,
    pub is_horizontal: bool,
}

impl Ray {
    pub fn new(p1: V, p2: Option<V>, angle: Option<f64>) -> Result<Ray, GeoError> {
        let (direction, angle) = if let Some(p2) = p2 {
            let offset = sub(p2, p1);
            let m = mag(offset);
            if m == 0.0 {
                return Err(GeoError::Value);
            }
            let ratio = 1.0 / m;
            let d = (offset.0 * ratio, offset.1 * ratio);
            (d, angle_of(d))
        } else if let Some(a) = angle {
            (from_angle(a, 1.0), a)
        } else {
            return Err(GeoError::Value);
        };
        let slope = if direction.0.abs() <= ABS_TOL {
            None
        } else {
            Some(direction.1 / direction.0)
        };
        Ok(Ray {
            location: p1,
            direction,
            angle,
            slope,
            yof0: 0.0,
            is_vertical: slope.is_none(),
            is_horizontal: direction.1.abs() <= ABS_TOL,
        })
    }

    pub fn angle(&self) -> f64 {
        self.angle
    }

    pub fn is_parallel(&self, other: &Ray) -> bool {
        let d1 = self.direction;
        let d2 = other.direction;
        (d1.0 * d2.1 - d1.1 * d2.0).abs() <= 2.0 * ABS_TOL
    }

    pub fn yof(&self, x: f64) -> Result<f64, GeoError> {
        if self.is_vertical {
            return Err(GeoError::Arithmetic);
        }
        Ok(self.location.1 + (x - self.location.0) * self.slope.unwrap())
    }

    pub fn xof(&self, y: f64) -> Result<f64, GeoError> {
        if self.is_vertical {
            Ok(self.location.0)
        } else if self.is_horizontal {
            Err(GeoError::Arithmetic)
        } else {
            Ok(self.location.0 + (y - self.location.1) / self.slope.unwrap())
        }
    }

    pub fn intersect(&self, other: &Ray) -> Result<V, GeoError> {
        if self.is_parallel(other) {
            return Err(GeoError::ParallelRays);
        }
        let (x, y);
        if self.is_vertical {
            x = self.location.0;
            y = if other.is_horizontal { other.location.1 } else { other.yof(x)? };
        } else if other.is_vertical {
            x = other.location.0;
            y = if self.is_horizontal { self.location.1 } else { self.yof(x)? };
        } else if self.is_horizontal {
            y = self.location.1;
            x = other.xof(y)?;
        } else if other.is_horizontal {
            y = other.location.1;
            x = self.xof(y)?;
        } else {
            let o = sub(other.location, self.location);
            let (d1, d2) = (self.direction, other.direction);
            let denom = d1.0 * d2.1 - d1.1 * d2.0;
            if denom == 0.0 {
                return Err(GeoError::ZeroDivision);
            }
            let t = (o.0 * d2.1 - o.1 * d2.0) / denom;
            x = self.location.0 + d1.0 * t;
            y = self.location.1 + d1.1 * t;
        }
        Ok((x, y))
    }

    pub fn orthogonal(&self, location: V) -> Result<Ray, GeoError> {
        Ray::new(location, None, Some(self.angle() + FRAC_PI_2))
    }

    pub fn bisectrix(&self, other: &Ray) -> Result<Ray, GeoError> {
        let i = self.intersect(other)?;
        let direction = add(self.direction, other.direction);
        Ray::new(i, None, Some(angle_of(direction)))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub start: V,
    pub end: V,
}

fn vless(a: V, b: V) -> bool {
    if a.0 == b.0 {
        a.1 < b.1
    } else {
        a.0 < b.0
    }
}

impl Line {
    pub fn sorted_points(&self) -> (V, V) {
        if vless(self.end, self.start) {
            (self.end, self.start)
        } else {
            (self.start, self.end)
        }
    }

    pub fn ray(&self) -> Result<Ray, GeoError> {
        Ray::new(self.start, Some(self.end), None)
    }

    pub fn length(&self) -> f64 {
        mag(sub(self.end, self.start))
    }

    pub fn midpoint(&self) -> V {
        lerp(self.start, self.end, 0.5)
    }

    pub fn is_vertical(&self) -> bool {
        (self.start.0 - self.end.0).abs() <= crate::construct2d::TOLERANCE
    }

    pub fn is_horizontal(&self) -> bool {
        (self.start.1 - self.end.1).abs() <= crate::construct2d::TOLERANCE
    }

    pub fn inside_bounding_box(&self, p: V) -> bool {
        let (lx, hx) = (self.start.0.min(self.end.0), self.start.0.max(self.end.0));
        let (ly, hy) = (self.start.1.min(self.end.1), self.start.1.max(self.end.1));
        lx <= p.0 && p.0 <= hx && ly <= p.1 && p.1 <= hy
    }

    pub fn intersect(&self, other: &Line, abs_tol: f64) -> Option<V> {
        intersection_line_line_2d([self.start, self.end], [other.start, other.end], false, abs_tol)
    }

    pub fn is_point_left_of_line(&self, p: V, colinear: bool) -> Result<bool, MathError> {
        is_point_left_of_line(p, self.start, self.end, colinear)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Circle {
    pub center: V,
    pub radius: f64,
}

fn point_in_line_range(start: V, end: V, point: V, abs_tol: f64) -> bool {
    let line_vector = sub(end, start);
    let length_squared = dot(line_vector, line_vector);
    let start_offset = sub(point, start);
    let end_offset = sub(point, end);
    let start_dist_sq = dot(start_offset, start_offset);
    let end_dist_sq = dot(end_offset, end_offset);
    if start_dist_sq <= length_squared && end_dist_sq <= length_squared {
        return true;
    }
    start_dist_sq.min(end_dist_sq) <= abs_tol * abs_tol
}

impl Circle {
    pub fn new(center: V, radius: f64) -> Result<Circle, GeoError> {
        if !radius.is_finite() || radius <= 0.0 {
            return Err(GeoError::Value);
        }
        Ok(Circle { center, radius })
    }

    pub fn from_3p(p1: V, p2: V, p3: V) -> Result<Circle, GeoError> {
        let a = p1;
        let b = sub(p2, a);
        let c = sub(p3, a);
        if mag(b) == 0.0 || mag(c) == 0.0 {
            return Err(GeoError::Value);
        }
        let cross = b.0 * c.1 - b.1 * c.0;
        if cross.abs() <= ABS_TOL * mag(b) * mag(c) {
            return Err(GeoError::Value);
        }
        let b_len_sq = b.0 * b.0 + b.1 * b.1;
        let c_len_sq = c.0 * c.0 + c.1 * c.1;
        let ux = (b_len_sq * c.1 - b.1 * c_len_sq) / (2.0 * cross);
        let uy = (b.0 * c_len_sq - b_len_sq * c.0) / (2.0 * cross);
        let center = add(a, (ux, uy));
        Circle::new(center, dist(center, a))
    }

    pub fn bounding_box(&self) -> (V, V) {
        (sub(self.center, (self.radius, self.radius)), add(self.center, (self.radius, self.radius)))
    }

    pub fn point_at(&self, angle: f64) -> V {
        add(self.center, from_angle(angle, self.radius))
    }

    pub fn flattening(&self, sagitta: f64) -> Vec<V> {
        let count = arc_segment_count(self.radius, TAU, sagitta).max(3);
        linspace(0.0, TAU, count + 1).into_iter().map(|a| self.point_at(a)).collect()
    }

    pub fn inside(&self, p: V) -> bool {
        self.radius >= dist(self.center, p)
    }

    pub fn tangent(&self, angle: f64) -> Result<Ray, GeoError> {
        let p = self.point_at(angle);
        Ray::new(p, None, Some(angle + (std::f64::consts::PI / 2.0)))
    }

    pub fn intersect_ray(&self, ray: &Ray, abs_tol: f64) -> Result<Vec<V>, GeoError> {
        let direction = ray.direction;
        let offset = sub(self.center, ray.location);
        let normal_offset = sub(offset, mul(direction, dot(offset, direction)));
        let distance = mag(normal_offset);
        let closest = sub(self.center, normal_offset);
        let mut out = vec![];
        if (distance - self.radius).abs() <= abs_tol {
            if distance == 0.0 {
                out.push(self.point_at(ray.angle()));
            } else {
                out.push(self.point_at(angle_of(sub(closest, self.center))));
            }
            return Ok(out);
        }
        if distance > self.radius {
            return Ok(out);
        }
        let half_chord = ((self.radius - distance) * (self.radius + distance)).sqrt();
        out.push(sub(closest, mul(direction, half_chord)));
        out.push(add(closest, mul(direction, half_chord)));
        Ok(out)
    }

    pub fn intersect_line(&self, line: &Line, abs_tol: f64) -> Result<Vec<V>, GeoError> {
        Ok(self
            .intersect_ray(&line.ray()?, abs_tol)?
            .into_iter()
            .filter(|p| point_in_line_range(line.start, line.end, *p, abs_tol))
            .collect())
    }

    pub fn intersect_circle(&self, other: &Circle, abs_tol: f64) -> Vec<V> {
        let r1 = self.radius;
        let r2 = other.radius;
        let offset = sub(other.center, self.center);
        let distance = mag(offset);
        if distance <= abs_tol {
            return vec![];
        }
        let d_max = r1 + r2;
        let d_min = (r1 - r2).abs();
        let external_tangent = py_isclose(distance, d_max, abs_tol);
        let internal_tangent = py_isclose(distance, d_min, abs_tol);
        if !(d_min <= distance && distance <= d_max || external_tangent || internal_tangent) {
            return vec![];
        }
        let angle = angle_of(offset);
        if external_tangent {
            return vec![self.point_at(angle)];
        }
        if internal_tangent {
            if r1 >= r2 {
                return vec![self.point_at(angle)];
            }
            return vec![self.point_at(angle + PI)];
        }
        let base_distance = (distance * distance + (r1 - r2) * (r1 + r2)) / (2.0 * distance);
        let half_chord_squared = (r1 - base_distance) * (r1 + base_distance);
        let unit = (offset.0 / distance, offset.1 / distance);
        let base = add(self.center, mul(unit, base_distance));
        if half_chord_squared <= 0.0 {
            return vec![self.point_at(angle_of(sub(base, self.center)))];
        }
        let half_chord = half_chord_squared.sqrt();
        let normal = (-unit.1, unit.0);
        vec![
            add(base, mul(normal, half_chord)),
            sub(base, mul(normal, half_chord)),
        ]
    }
}

/// `np.linspace(start, stop, num)` for num >= 2.
pub fn linspace(start: f64, stop: f64, num: i64) -> Vec<f64> {
    if num <= 1 {
        return vec![start; num.max(0) as usize];
    }
    let div = (num - 1) as f64;
    let step = (stop - start) / div;
    let mut v: Vec<f64> = (0..num).map(|i| i as f64 * step + start).collect();
    *v.last_mut().unwrap() = stop;
    v
}

pub fn offset_vertices_2d(vertices: &[V], offset: f64, closed: bool) -> Result<Vec<V>, GeoError> {
    if vertices.len() < 2 {
        return Err(GeoError::Value);
    }
    // localize
    let origin = vertices[0];
    let mut local: Vec<V> = vertices.iter().map(|p| sub(*p, origin)).collect();
    // prepare
    let mut unique: Vec<V> = vec![local[0]];
    for v in local.iter().skip(1) {
        if !close(*v, *unique.last().unwrap()) {
            unique.push(*v);
        }
    }
    if closed {
        if unique.len() > 1 && close(unique[0], *unique.last().unwrap()) {
            unique.pop();
        }
        if unique.len() < 2 {
            return Err(GeoError::Value);
        }
        unique.push(unique[0]);
    } else {
        if unique.len() < 2 {
            return Err(GeoError::Value);
        }
    }
    local = unique;

    // offset segments
    let mut offset_segments: Vec<(V, V)> = vec![];
    for w in local.windows(2) {
        let d = sub(w[1], w[0]);
        if d.0 == 0.0 && d.1 == 0.0 {
            continue;
        }
        let ortho = (-d.1, d.0);
        let off_vec = normalize(ortho, offset)?;
        let os = add(w[0], off_vec);
        let oe = add(w[1], off_vec);
        if close(os, oe) {
            return Err(GeoError::Value);
        }
        offset_segments.push((os, oe));
    }
    if offset_segments.is_empty() {
        return Err(GeoError::Value);
    }
    if closed {
        offset_segments.insert(0, *offset_segments.last().unwrap());
    }

    // intersection points
    let mut points: Vec<V> = vec![];
    if !closed {
        points.push(offset_segments[0].0);
    }
    if offset_segments.len() > 1 {
        for pair in offset_segments.windows(2) {
            let (s1, e1) = pair[0];
            let (s2, e2) = pair[1];
            let r1 = Ray::new(s1, Some(e1), None)?;
            let r2 = Ray::new(s2, Some(e2), None)?;
            match r1.intersect(&r2) {
                Ok(p) => points.push(p),
                Err(GeoError::ParallelRays) => {
                    points.push(e1);
                    if !close(e1, s2) {
                        points.push(s2);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
    if !closed {
        points.push(offset_segments[offset_segments.len() - 1].1);
    }
    // translate back
    let out: Vec<V> = points.into_iter().map(|p| add(p, origin)).collect();
    Ok(out)
}

fn close(a: V, b: V) -> bool {
    py_isclose(a.0, b.0, ABS_TOL) && py_isclose(a.1, b.1, ABS_TOL)
}

pub const DEFAULT_TOL: f64 = TOLERANCE;

const DEG2RAD: f64 = PI / 180.0;

fn math_ulp(x: f64) -> f64 {
    let a = x.abs();
    if a.is_infinite() {
        return f64::INFINITY;
    }
    if a == 0.0 {
        return f64::MIN_POSITIVE;
    }
    (a.next_up() - a).abs()
}

fn ulp_tolerance(value: f64) -> f64 {
    4.0 * math_ulp(value.abs().max(1.0))
}

fn axis_tolerance(dimension: f64, axis: V, x_scale: f64, y_scale: f64) -> f64 {
    let coord_tol = axis.0.abs() * ulp_tolerance(x_scale) + axis.1.abs() * ulp_tolerance(y_scale);
    ABS_TOL * (1.0f64).max(dimension.abs()) + coord_tol
}

/// `ezdxf.math.ConstructionBox`; corners are recomputed on demand.
#[derive(Debug, Clone, Copy)]
pub struct BBox {
    pub center: V,
    pub width: f64,
    pub height: f64,
    pub angle: f64,
}

impl BBox {
    pub fn new(center: V, width: f64, height: f64, angle: f64) -> BBox {
        BBox { center, width: width.abs(), height: height.abs(), angle }
    }

    pub fn from_points(p1: V, p2: V) -> BBox {
        BBox::new(lerp(p1, p2, 0.5), (p2.0 - p1.0).abs(), (p2.1 - p1.1).abs(), 0.0)
    }

    pub fn corners(&self) -> [V; 4] {
        let u = self.axis_u();
        let v = self.axis_v();
        let w2 = mul(u, self.width * 0.5);
        let h2 = mul(v, self.height * 0.5);
        let c = self.center;
        [sub(sub(c, w2), h2), sub(add(c, w2), h2), add(add(c, w2), h2), add(sub(c, w2), h2)]
    }

    pub fn incircle_radius(&self) -> f64 {
        self.width.min(self.height) * 0.5
    }

    pub fn circumcircle_radius(&self) -> f64 {
        py_hypot(self.width, self.height) * 0.5
    }

    pub fn bounding_box(&self) -> (V, V) {
        let c = self.corners();
        let lo = c.iter().fold((f64::INFINITY, f64::INFINITY), |a, p| (a.0.min(p.0), a.1.min(p.1)));
        let hi = c.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| (a.0.max(p.0), a.1.max(p.1)));
        (lo, hi)
    }

    pub fn apply(&mut self, op: &str, x: f64, y: f64) {
        match op {
            "translate" => self.center = add(self.center, (x, y)),
            "expand" => {
                self.width = (self.width + x).max(0.0);
                self.height = (self.height + y).max(0.0);
            }
            "scale" => {
                self.width = (self.width * x).abs();
                self.height = (self.height * y).abs();
            }
            "rotate" => self.angle += x,
            "set_center" => self.center = (x, y),
            "set_width" => self.width = x.abs(),
            "set_height" => self.height = x.abs(),
            "set_angle" => self.angle = x,
            other => panic!("box op {other}"),
        }
    }

    pub fn axis_u(&self) -> V {
        let a = self.angle.to_radians();
        (a.cos(), a.sin())
    }

    pub fn axis_v(&self) -> V {
        let a = self.angle.to_radians();
        (-a.sin(), a.cos())
    }

    pub fn is_inside(&self, point: V) -> bool {
        let u = self.axis_u();
        let v = self.axis_v();
        let center = self.center;
        let offset = sub(point, center);
        let x_scale = point.0.abs().max(center.0.abs());
        let y_scale = point.1.abs().max(center.1.abs());
        let tol_u = axis_tolerance(self.width, u, x_scale, y_scale);
        let tol_v = axis_tolerance(self.height, v, x_scale, y_scale);
        let du = dot(offset, u);
        let dv = dot(offset, v);
        du.abs() <= self.width * 0.5 + tol_u && dv.abs() <= self.height * 0.5 + tol_v
    }

    pub fn is_any_corner_inside(&self, other: &BBox) -> bool {
        other.corners().iter().any(|p| self.is_inside(*p))
    }

    pub fn is_overlapping(&self, other: &BBox) -> bool {
        let u1 = self.axis_u();
        let v1 = self.axis_v();
        let u2 = other.axis_u();
        let v2 = other.axis_v();
        let delta = sub(other.center, self.center);
        let x_scale = self.center.0.abs().max(other.center.0.abs());
        let y_scale = self.center.1.abs().max(other.center.1.abs());
        let axes = [u1, v1, u2, v2];
        for axis in axes {
            let radius = dot(axis, u1).abs() * self.width * 0.5
                + dot(axis, v1).abs() * self.height * 0.5
                + dot(axis, u2).abs() * other.width * 0.5
                + dot(axis, v2).abs() * other.height * 0.5;
            let tol = axis_tolerance(radius, axis, x_scale, y_scale);
            if dot(axis, delta).abs() > radius + tol {
                return false;
            }
        }
        true
    }

    pub fn border_lines(&self) -> [Line; 4] {
        let [p1, p2, p3, p4] = self.corners();
        [Line { start: p1, end: p2 }, Line { start: p2, end: p3 }, Line { start: p3, end: p4 }, Line { start: p4, end: p1 }]
    }

    pub fn intersect(&self, line: &Line) -> Vec<V> {
        let u = self.axis_u();
        let v = self.axis_v();
        let center = self.center;
        let start = line.start;
        let end = line.end;
        let start_offset = sub(start, center);
        let end_offset = sub(end, center);
        let p0 = (dot(start_offset, u), dot(start_offset, v));
        let p1 = (dot(end_offset, u), dot(end_offset, v));
        let w2 = self.width * 0.5;
        let h2 = self.height * 0.5;
        let x_scale = start.0.abs().max(end.0.abs()).max(center.0.abs());
        let y_scale = start.1.abs().max(end.1.abs()).max(center.1.abs());
        let tol_u = axis_tolerance(self.width, u, x_scale, y_scale);
        let tol_v = axis_tolerance(self.height, v, x_scale, y_scale);
        let dx = p1.0 - p0.0;
        let dy = p1.1 - p0.1;
        let mut local_points: Vec<V> = vec![];

        let is_on_border = |pt: V| -> bool {
            let on_vertical = (pt.0.abs() - w2).abs() <= tol_u && (-h2 - tol_v <= pt.1 && pt.1 <= h2 + tol_v);
            let on_horizontal = (pt.1.abs() - h2).abs() <= tol_v && (-w2 - tol_u <= pt.0 && pt.0 <= w2 + tol_u);
            on_vertical || on_horizontal
        };

        if dx == 0.0 && dy == 0.0 {
            if is_on_border(p0) {
                return vec![start];
            }
            return vec![];
        }

        let seg_xmin = p0.0.min(p1.0) - tol_u;
        let seg_xmax = p0.0.max(p1.0) + tol_u;
        let seg_ymin = p0.1.min(p1.1) - tol_v;
        let seg_ymax = p0.1.max(p1.1) + tol_v;

        // vertical borders
        if dx.abs() > tol_u {
            for &x in &[-w2, w2] {
                if !(seg_xmin <= x && x <= seg_xmax) { continue; }
                let t = (x - p0.0) / dx;
                let y = p0.1 + t * dy;
                if seg_ymin <= y && y <= seg_ymax && -h2 - tol_v <= y && y <= h2 + tol_v {
                    local_points.push((x, y.max(-h2).min(h2)));
                }
            }
        } else {
            for &x in &[-w2, w2] {
                if (p0.0 - x).abs() <= tol_u && (p1.0 - x).abs() <= tol_u {
                    // clip interval y
                    let lo = p0.1.min(p1.1);
                    let hi = p0.1.max(p1.1);
                    // _clip_interval(lo,hi,-h2,h2,tol_v)
                    let mut a = lo.max(-h2);
                    let mut b = hi.min(h2);
                    // handle tolerance
                    if a > b {
                        if a - b > tol_v { continue; }
                        let y = a.min(b).max(-h2).min(h2);
                        local_points.push((x, y));
                    } else {
                        // produce endpoints? Python yields lo,hi clipped? Actually _clip_interval returns (lo,hi) possibly single.
                        // For collinear overlap, intersection points are the clipped endpoints.
                        local_points.push((x, lo.max(-h2).min(h2)));
                        if (hi.min(h2) - lo.max(-h2)).abs() > tol_v {
                            local_points.push((x, hi.max(-h2).min(h2)));
                        }
                    }
                }
            }
        }

        // horizontal borders
        if dy.abs() > tol_v {
            for &y in &[-h2, h2] {
                if !(seg_ymin <= y && y <= seg_ymax) { continue; }
                let t = (y - p0.1) / dy;
                let x = p0.0 + t * dx;
                if seg_xmin <= x && x <= seg_xmax && -w2 - tol_u <= x && x <= w2 + tol_u {
                    local_points.push((x.max(-w2).min(w2), y));
                }
            }
        } else {
            for &y in &[-h2, h2] {
                if (p0.1 - y).abs() <= tol_v && (p1.1 - y).abs() <= tol_v {
                    let lo = p0.0.min(p1.0);
                    let hi = p0.0.max(p1.0);
                    let mut a = lo.max(-w2);
                    let mut b = hi.min(w2);
                    if a > b {
                        if a - b > tol_u { continue; }
                        let x = a.min(b).max(-w2).min(w2);
                        local_points.push((x, y));
                    } else {
                        local_points.push((lo.max(-w2).min(w2), y));
                        if (hi.min(w2) - lo.max(-w2)).abs() > tol_u {
                            local_points.push((hi.max(-w2).min(w2), y));
                        }
                    }
                }
            }
        }

        // unique
        let mut unique: Vec<V> = vec![];
        for lp in &local_points {
            if !unique.iter().any(|q| (lp.0 - q.0).abs() <= tol_u && (lp.1 - q.1).abs() <= tol_v) {
                unique.push(*lp);
            }
        }
        let mut result: Vec<V> = unique.iter().map(|lp| add(center, add(mul(u, lp.0), mul(v, lp.1)))).collect();
        result.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.partial_cmp(&b.1).unwrap()));
        result
    }
}

const RAD2DEG: f64 = 180.0 / PI;
const QUARTER_ANGLES: [f64; 4] = [0.0, PI * 0.5, PI, PI * 1.5];

/// `ezdxf.math.ConstructionArc`.
#[derive(Debug, Clone, Copy)]
pub struct Arc {
    pub center: V,
    pub radius: f64,
    pub start_angle: f64,
    pub end_angle: f64,
}

impl Arc {
    pub fn new(center: V, radius: f64, start: f64, end: f64, ccw: bool) -> Arc {
        if ccw {
            Arc { center, radius, start_angle: start, end_angle: end }
        } else {
            Arc { center, radius, start_angle: end, end_angle: start }
        }
    }

    pub fn start_point(&self) -> V {
        add(self.center, from_angle(self.start_angle * DEG2RAD, self.radius))
    }

    pub fn end_point(&self) -> V {
        add(self.center, from_angle(self.end_angle * DEG2RAD, self.radius))
    }

    pub fn is_passing_zero(&self) -> bool {
        let span = self.angle_span();
        if span >= 360.0 - 1e-12 {
            return true;
        }
        let start = crate::ocs::py_mod(self.start_angle, 360.0);
        start + span >= 360.0 - 1e-12
    }

    pub fn angle_span(&self) -> f64 {
        crate::ocs::arc_angle_span_deg(self.start_angle, self.end_angle)
    }

    pub fn start_angle_rad(&self) -> f64 {
        self.start_angle.to_radians()
    }

    pub fn end_angle_rad(&self) -> f64 {
        self.end_angle.to_radians()
    }

    pub fn circle(&self) -> Result<Circle, GeoError> {
        Circle::new(self.center, self.radius)
    }

    pub fn main_axis_points(&self) -> Vec<V> {
        let span = self.angle_span();
        QUARTER_ANGLES
            .iter()
            .filter(|a| self.is_angle_in_arc_range(a.to_degrees(), Some(span)))
            .map(|a| add(self.center, from_angle(*a, self.radius)))
            .collect()
    }

    pub fn bounding_box(&self) -> (V, V) {
        let mut pts = vec![self.start_point(), self.end_point()];
        pts.extend(self.main_axis_points());
        let lo = pts.iter().fold((f64::INFINITY, f64::INFINITY), |a, p| (a.0.min(p.0), a.1.min(p.1)));
        let hi = pts.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| (a.0.max(p.0), a.1.max(p.1)));
        (lo, hi)
    }

    pub fn angles(&self, num: i64) -> Result<Vec<f64>, GeoError> {
        if num < 2 {
            return Err(GeoError::Value);
        }
        let start = crate::ocs::py_mod(self.start_angle, 360.0);
        let span = self.angle_span();
        let stop = start + span;
        Ok(linspace(start, stop, num).into_iter().map(|a| crate::ocs::py_mod(a, 360.0)).collect())
    }

    pub fn vertices(&self, angles: &[f64]) -> Vec<V> {
        angles.iter().map(|a| add(self.center, from_angle(a * DEG2RAD, self.radius))).collect()
    }

    pub fn flattening(&self, sagitta: f64) -> Vec<V> {
        let radius = self.radius.abs();
        if radius <= 0.0 {
            return vec![];
        }
        let span = self.angle_span();
        if span == 0.0 {
            return vec![];
        }
        let start = crate::ocs::py_mod(self.start_angle, 360.0);
        let stop = start + span;
        let span_rad = span.to_radians();
        let count = arc_segment_count(radius, span_rad, sagitta);
        self.vertices(&linspace(start, stop, count + 1))
    }

    pub fn tangents(&self, angles: &[f64]) -> Vec<V> {
        angles
            .iter()
            .map(|a| {
                let r = a.to_radians();
                (-r.sin(), r.cos())
            })
            .collect()
    }

    fn validate(start: V, end: V) -> Result<(), GeoError> {
        if start.0 == end.0 && start.1 == end.1 {
            return Err(GeoError::Value);
        }
        Ok(())
    }

    pub fn from_2p_angle(start: V, end: V, angle: f64, ccw: bool) -> Result<Arc, GeoError> {
        Arc::validate(start, end)?;
        let mut angle = crate::ocs::py_mod(angle, 360.0);
        if angle <= 1e-12 || angle >= 360.0 - 1e-12 {
            return Err(GeoError::Value);
        }
        angle = angle.to_radians();
        let (s, e) = if ccw { (start, end) } else { (end, start) };
        let alpha2 = angle / 2.0;
        let distance2 = dist(e, s) / 2.0;
        let sin = alpha2.sin();
        let tan = alpha2.tan();
        if sin == 0.0 || tan == 0.0 {
            return Err(GeoError::ZeroDivision);
        }
        let radius = distance2 / sin;
        let height = distance2 / tan;
        let mid = lerp(s, e, 0.5);
        let d = sub(e, s);
        let hv = normalize((-d.1, d.0), height)?;
        let center = add(mid, hv);
        Ok(Arc::new(center, radius, angle_of(sub(s, center)) * RAD2DEG, angle_of(sub(e, center)) * RAD2DEG, true))
    }

    pub fn from_2p_radius(start: V, end: V, radius: f64, ccw: bool, center_is_left: bool) -> Result<Arc, GeoError> {
        Arc::validate(start, end)?;
        let radius = radius;
        if radius <= 0.0 {
            return Err(GeoError::Value);
        }
        let (s, e) = if ccw { (start, end) } else { (end, start) };
        let mid = lerp(s, e, 0.5);
        let distance2 = dist(e, s) / 2.0;
        let distance = dist(e, s);
        if distance > 2.0 * radius && !crate::ocs::py_isclose(distance, 2.0 * radius, 1e-12) {
            return Err(GeoError::Value);
        }
        let inner = (radius * radius - distance2 * distance2).max(0.0);
        let height = inner.sqrt();
        let d = sub(e, s);
        let ortho = if center_is_left { (-d.1, d.0) } else { (d.1, -d.0) };
        let center = add(mid, normalize(ortho, height)?);
        Ok(Arc::new(center, radius, angle_of(sub(s, center)) * RAD2DEG, angle_of(sub(e, center)) * RAD2DEG, true))
    }

    pub fn from_3p(start: V, end: V, def: V, ccw: bool) -> Result<Arc, GeoError> {
        Arc::validate(start, end)?;
        if (def.0 == start.0 && def.1 == start.1) || (def.0 == end.0 && def.1 == end.1) {
            return Err(GeoError::Value);
        }
        let c = Circle::from_3p(start, end, def)?;
        Ok(Arc::new(c.center, c.radius, angle_of(sub(start, c.center)) * RAD2DEG, angle_of(sub(end, c.center)) * RAD2DEG, ccw))
    }

    pub fn in_range(&self, p: V) -> bool {
        let angle = crate::ocs::py_mod(angle_of(sub(p, self.center)) * RAD2DEG, 360.0);
        self.is_angle_in_arc_range(angle, None)
    }

    pub fn is_angle_in_arc_range(&self, angle: f64, span: Option<f64>) -> bool {
        let span = span.unwrap_or_else(|| self.angle_span());
        if span >= 360.0 - 1e-12 {
            return true;
        }
        let start = crate::ocs::py_mod(self.start_angle, 360.0);
        let offset = crate::ocs::py_mod(angle - start, 360.0);
        if offset <= span + 1e-12 {
            return true;
        }
        offset >= 360.0 - 1e-12
    }

    pub fn intersect_ray(&self, ray: &Ray, abs_tol: f64) -> Result<Vec<V>, GeoError> {
        Ok(self.circle()?.intersect_ray(ray, abs_tol)?.into_iter().filter(|p| self.in_range(*p)).collect())
    }

    pub fn intersect_line(&self, line: &Line, abs_tol: f64) -> Result<Vec<V>, GeoError> {
        Ok(self.circle()?.intersect_line(line, abs_tol)?.into_iter().filter(|p| self.in_range(*p)).collect())
    }

    pub fn intersect_circle(&self, other: &Circle, abs_tol: f64) -> Result<Vec<V>, GeoError> {
        Ok(self.circle()?.intersect_circle(other, abs_tol).into_iter().filter(|p| self.in_range(*p)).collect())
    }

    pub fn intersect_arc(&self, other: &Arc, abs_tol: f64) -> Result<Vec<V>, GeoError> {
        Ok(self
            .circle()?
            .intersect_circle(&other.circle()?, abs_tol)
            .into_iter()
            .filter(|p| self.in_range(*p) && other.in_range(*p))
            .collect())
    }
}
