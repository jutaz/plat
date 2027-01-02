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
    Intersection,
    Unsupported,
    Overflow,
    NotImplemented,
}

impl From<MathError> for GeoError {
    fn from(e: MathError) -> Self {
        match e {
            MathError::ZeroDivision => GeoError::ZeroDivision,
            MathError::Value => GeoError::Value,
            MathError::Assertion => GeoError::Assertion,
            MathError::Intersection => GeoError::Intersection,
        }
    }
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
            GeoError::Intersection => "IntersectionError",
            GeoError::Unsupported => "Unsupported",
            GeoError::Overflow => "OverflowError",
            GeoError::NotImplemented => "NotImplementedError",
        }
    }
}

const ABS_TOL: f64 = 1e-12;

/// `math.fsum`, a port of CPython's `math_fsum` (Shewchuk exact summation).
/// Finite values whose partial sum leaves the float range are an error, even
/// if the exact total would fit.
pub fn fsum(values: &[f64]) -> Result<f64, GeoError> {
    let mut partials: Vec<f64> = Vec::new();
    let mut special_sum = 0.0f64;
    let mut inf_sum = 0.0f64;
    for &value in values {
        let mut x = value;
        let mut kept = 0usize;
        for j in 0..partials.len() {
            let mut y = partials[j];
            if x.abs() < y.abs() {
                std::mem::swap(&mut x, &mut y);
            }
            let hi = x + y;
            let lo = y - (hi - x);
            if lo != 0.0 {
                partials[kept] = lo;
                kept += 1;
            }
            x = hi;
        }
        partials.truncate(kept);
        if x == 0.0 {
            continue;
        }
        if x.is_finite() {
            partials.push(x);
            continue;
        }
        if value.is_finite() {
            return Err(GeoError::Overflow);
        }
        if value.is_infinite() {
            inf_sum += value;
        }
        special_sum += value;
        partials.clear();
    }
    if special_sum != 0.0 {
        return if inf_sum.is_nan() { Err(GeoError::Value) } else { Ok(special_sum) };
    }

    let Some(mut hi) = partials.pop() else {
        return Ok(0.0);
    };
    let mut lo = 0.0f64;
    while let Some(y) = partials.pop() {
        let x = hi;
        hi = x + y;
        lo = y - (hi - x);
        if lo != 0.0 {
            break;
        }
    }
    // Round half to even across the remaining partials.
    if let Some(&next) = partials.last() {
        if (lo < 0.0 && next < 0.0) || (lo > 0.0 && next > 0.0) {
            let y = lo * 2.0;
            let x = hi + y;
            if y == x - hi {
                hi = x;
            }
        }
    }
    Ok(hi)
}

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
    if comp.is_finite() {
        sum + comp
    } else {
        sum
    }
}

/// `2^exp` for `-1024 <= exp <= 1023`, exact also where the result is subnormal.
fn pow2(exp: i32) -> f64 {
    let half = exp / 2;
    2f64.powi(half) * 2f64.powi(exp - half)
}

/// Exponent of C's `frexp`: `x = m * 2^exp` with `0.5 <= m < 1`, for finite `x > 0`.
fn frexp_exponent(x: f64) -> i32 {
    const SUBNORMAL_SHIFT: i32 = 54;
    let biased = |v: f64| ((v.to_bits() >> 52) & 0x7ff) as i32;
    if x < f64::MIN_POSITIVE {
        return biased(x * 2f64.powi(SUBNORMAL_SHIFT)) - 1022 - SUBNORMAL_SHIFT;
    }
    biased(x) - 1022
}

/// `math.hypot`, a port of CPython's `vector_norm` (Modules/mathmodule.c), so
/// that the last digit agrees: lossless squares and sums, then one
/// differential correction of the square root.
pub fn py_hypot(values: &[f64]) -> f64 {
    let max = values.iter().fold(0.0f64, |m, v| if v.abs() > m { v.abs() } else { m });
    if max.is_infinite() {
        return max;
    }
    if values.iter().any(|v| v.is_nan()) {
        return f64::NAN;
    }
    if max == 0.0 || values.len() <= 1 {
        return max;
    }
    let max_exponent = frexp_exponent(max);
    if max_exponent < -1023 {
        // The scale factor below would overflow: lift the subnormals first.
        let lifted: Vec<f64> = values.iter().map(|v| v / f64::MIN_POSITIVE).collect();
        return f64::MIN_POSITIVE * py_hypot(&lifted);
    }

    let square = |x: f64, y: f64| {
        let hi = x * y;
        (hi, x.mul_add(y, -hi))
    };
    let fast_sum = |a: f64, b: f64| {
        let hi = a + b;
        (hi, (a - hi) + b)
    };
    let scale = pow2(-max_exponent);
    let (mut csum, mut frac1, mut frac2) = (1.0, 0.0, 0.0);
    for v in values {
        let x = v.abs() * scale;
        let (product, product_error) = square(x, x);
        let (sum, sum_error) = fast_sum(csum, product);
        csum = sum;
        frac1 += product_error;
        frac2 += sum_error;
    }
    let h = (csum - 1.0 + (frac1 + frac2)).sqrt();
    let (product, product_error) = square(-h, h);
    let (sum, sum_error) = fast_sum(csum, product);
    frac1 += product_error;
    frac2 += sum_error;
    let rest = sum - 1.0 + (frac1 + frac2);
    (h + rest / (2.0 * h)) / scale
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

/// Port of `_clip_interval`: returns 0, 1, or 2 values.
fn clip_interval(seg_min: f64, seg_max: f64, border_min: f64, border_max: f64, tol: f64) -> Vec<f64> {
    let lo = seg_min.max(border_min);
    let hi = seg_max.min(border_max);
    if lo > hi {
        if lo - hi > tol {
            return vec![];
        }
        return vec![lo.min(border_max).max(border_min)];
    }
    vec![lo, hi]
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
        py_hypot(&[self.width, self.height]) * 0.5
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
                    let ys = clip_interval(p0.1.min(p1.1), p0.1.max(p1.1), -h2, h2, tol_v);
                    for y in ys {
                        local_points.push((x, y));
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
                    let xs = clip_interval(p0.0.min(p1.0), p0.0.max(p1.0), -w2, w2, tol_u);
                    for x in xs {
                        local_points.push((x, y));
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
        let mut result: Vec<V> = unique.iter().map(|lp| add(add(center, mul(u, lp.0)), mul(v, lp.1))).collect();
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

#[cfg(test)]
mod tests {
    use super::fsum;

    #[test]
    fn fsum_matches_python_hex_cases() {
        // 20 seeded random cases (seed 20260329), values from ~1e-300 to ~1e300 with cancellation.
        // Expected values are Python math.fsum(...) packed as f64 bits.
        let cases: &[(&[f64], u64)] = &[
            (&[4.653928515996614e+143, -4.653928515996614e+143, -4.653928515996614e+143, 7.201462391470845e-16, 4.722037161298945e-23, 4.947676101519642e+238, -9.094265856135948e-166, 5.648438339396424e+19, -4.0074739690309286e+142, 1.2244366705508246e+28, 4.091252955564295e-284, 2.378592938909127e-50, 2.4207907571133716e-60, 1.2639631250273089e+272, -1.2193822669709387e-101, -2.59582689007358e-39, 3.494554929981556e-09, 1.9675472140742137e-204, -2.139874658265602e-148, 1.1518576678748523e+234, -6.69009586326606e-160, 2.2222510296529654e+215, 2.552178843586996e+210, 1.5260594212408286e-14, -6.7893635479220555e-193, -2.3864299003347364e-151, -1.0008746222975319e-258, -7.084712738576783e-201], 0x786de81c9fb77e0eu64),
            (&[2.469820807846321e-247, 2.657538505943058e-202, 8.148688196422764e-88, 5.872207557582802e-228, 7.195626957254945e-170, -8.832743153147239e-114, 2.4907757834929455e+283, 1.4697936406350568e+249, 1.3032751141715979e+66, -3.6392863424862016e-277, 2.551188100492666e-113, 1.3024852986584574e+78, 2.2965213733768542e-265, -3.1924230137625205e+296, -1.753843245503666e-228, -1.992368031042774e-166, 1.0887331203842355e+247, -1.5161911013340538e+149, 2.552834244360036e+153, 6.700892649817042e+189, 3.0885669781036245e+177, -5.564951476048168e-118, 2.0200733127313167e+275, 1.6701980330077534e-128], 0xfd7f3db105cfdceau64),
            (&[0.027682640884999585, 4.413427654327352e+182, 2.556915262404428e-276, 8.260234813740706e-224, -2.0526723956916516e-206, -8.737606378064307e-215, -1.182665828712654e-289, 7.685516822756244e-152, 3.465488686255379e+112, -9.911792375560422e+279, 2.989301106266008e-187, -2.6787332525990776e-203, -5.9255458313179816e-182, -2.6340467413216115e-191, -1.2255889021723949e-48, -1.2386340236104004e-238, 8.0566397854968e+95, -5.267970012731945e-289, 2.413989843919765e+130], 0xfa11792d8ef7ec38u64),
            (&[-9.414342661001888e-290, 2.51100885271597e+148, 9.414342661001888e-290, -8.230219241200583e-274, -73398667234.09924, -1.9353793026120245e+19, 2.3559408292150333e+17, 9.245332704375818e-42, -3.7431398071522635e-16, -6.735638823056427e-63, -3.253671922971404e-87, 3.283308055170999e-26, 8.355036727417312e+290], 0x7c556ef80ade0599u64),
            (&[-4.908814147559472e+156, 6.719431825398136e+244, -3.896434725140346e-11, -1.2720653593639131e-16, -4.598801805066319e+190, 3.081514733024114e+33, -1.776306563939498e+100, -8.977597403307869e-78, -1.300011369044726e+65], 0x72c3ae8e24dafd83u64),
            (&[1.9064035548165214e+225, -1.0216122355422254e-61, -1.4359638482740712e-273, 3.621250357743647e+270, 3.089889431608171e-171], 0x781b6b1d95a8c4bau64),
            (&[-174332200668581.88, 2.0581057441707844e+216, 174332200668581.88, -9.023798487767296e+251, -7.270046805228622e+275, 3.2780707771898075e-262, 4.570432947359202e+189, 2.743307464521127e-144, 1.4592773951326127e+81, -5.94489238920442e+192, -1.7497220045757277e-193, 6.978132168010196e-42, -2.988935757780921e+27, 2.522000699472604e-37, -7.0150424377601975e+78, 5.599486089219615e-199, -123440511.98247351, 9.57279324991096e-71], 0xf934ff8729a25c5fu64),
            (&[5.751909921772184e-141, 3.0351755615159913e+151, -9.627788432630369e+182, 7.196617742955596e-267, -1.5908719777714638e-78, 9.79011306076534, -1.405984093294909e+177, -1.230243488608337e-143, -9.140385119352295e+155, -9.373915849879289e+218, -8.31636691759017e+218, -4.1625165156847835e+71, 0.005379831765461751, 3.6151453542734243e-109, 7.200631967671127e-221], 0xed740ba8f9bf023du64),
            (&[-5.824128348458905e-241, -1.2180658245738846e-08, -3.764608507871971e-235, 3.072961506135342e+218, 2.333914483441713e-28, -2.652420525020095e-102, 1.718056219813361e+27, -2.459361531622928e+218, 1.3535123367187603e-52, 6.24358662576491e-178, 2.2996024434907015e+196], 0x6d263fd92bb846ecu64),
            (&[-6.022908723587086e-182, -2.7324916577809546e-265, 6.022908723587086e-182, -1.774288490265099e+273, -1.0688219163769262e-97, -1.6823337210538416e+50, -2.1446970542374932e+291, -2.046097482515602e+72, -152.92582064650696, 1.0446654420689404e-281, -2.9201966064454373e-61, -1.5135084894419337e-50, -8.643457242508641e-299, -5.379416625612061e-290, -2.1703481482977535e-60], 0xfc6b8263f08f577cu64),
            (&[9.629744444608734e-233, -3.052651196534003e-71, 3.7797110875237615e-55, -1.5699871134892254e-173, 3.650432512761516e+111, 9.70404230664586e-38, 1.3544735336093875e-30, -1.2084297606951921e+296, -1417.6877217069125, 2.593371763284891e-287, 6.514735848145015e-236, 1.0511171429506427e+184, 1528717150402.617, 1.2076150021425303e+144, -5.642031065798672e-161, -2.686888333148353e+35, -4.4898240736506805e+63, 6.333706520532639e-185, 2.4002714491786036e+290, 5.735019819377206e-90, -1.7263554739339718e+244, -9.403201004990616e-102], 0xfd67a6bacdcdedbcu64),
            (&[-4.420807091136154e+165, -3.58136064172159e-135, 1.9777392446106603e-297, 2.7448600738851083e-177, -9.8405245043851e+264, -2.7911495571750993e-180, 3.008575396281652e-137, 3.959885635796009e-12, 8.621011238083247e+289, 1.8934122143434632e-255, 1.6841077323632661e-59, -1.8639124603652057e-122, -5.4337686056490064e-213, -1.130027365624864e-29, -6.488613413504358e+125], 0x7c21b150216d7136u64),
            (&[-3.969823544340128e-165, -5.43345083522165e+32, 3.969823544340128e-165, -2.1403445687782157e+54, 8.362491871112384e+285, -49639923.7732264, -1.787862549357508e-282, 4.135404636610319e-295, 9.105385738441684e+104, 4.887864743301836e+104, -6.506993607042099e-39, -1.8068717319453825e+123, 5.497573269884588e-34, 0.000257003455884634, 1.4053856641606195e+137, -2.833616232367331e+248, -1.2061895201151348e-163, -5.66025972194e-283, 5.9894951378532684e+38, 3.096117220151764e+151, 2.4669344349253463e-250], 0x7b4c1e4c12ef9457u64),
            (&[6.225716238140649e-46, 2.071563085108265e-37, -5.04896053236128e-122, -2.7928012533788053e-297, -1.7126302020317325e-186, -2.564664047547697e+71], 0xcec2946f0f785a41u64),
            (&[-8.423277553257554e-25, 8.423277553257554e-25, -3.02785809750837e-295, 5.80109001262979e-286, -7.568573365811602e-163, 5.03796946808448e+29, 5.58231162576173e+254, -1.0370059408497807e-29, -8.640351573753558e-135, 1.6396074675904203e-294, -4.18284024115605e+203, -5.4080998048540165e-186, 3.7036905122138986e-137, 1.4530490945952126e+29, 8.954693046856105e+270, -2.421241325918177e-217, -1.4379163373010128e+202, 5.660806745286336e-155, 1.828128560593618e+128, 1.8667237933242942e+66, 2.0677550330128957e+39, 1.5502647512682593e+236, -2.947023062451826e-205, 2.6141761972101054e-211], 0x7830f33fb28ff6b0u64),
            (&[9.307057857499349e+264, -1.2141907218621782e-212, -9.307057857499349e+264, 2.0712076091358712e+91, -6.1381297425606835e-298, 1.0074284648596324e-76, -1.2068696723388388e-159, -8.817031866150998e-42, 1.5597466479648695e-162, 1.4515304633513734e-280, -3.707358724551282e+290, -2.0427472588140313e-172, -8.940938884813298e+39, 8.201843385200906e-293, 9.277648809167986e+273, -1.1046018847339143e-276, -2.757093861550217e-207, -8.947289321697433e+224, -1.567132272784097e-185, -9.111016534167767e+197, 4.094344685475502e-217, -4.651747394632057e+134, 1.084167998797301e-42, -3.8036219851137984e+226, 1.0927084252675965e-131, 8.383967573492537e-74], 0xfc43056fd8d8cf52u64),
            (&[-2.0970785694178536e-264, -2.851499906517312e-81, 6.222686831255116e+180, -2.2714963534803397e+213, -1.832816709993432e-28, 4.2474577196714947e-13, -1.2325119305534184e-195, -3.0116492070129486e-223, -2.2592901383143764e+19, -2.8995029786530635e+194, 7.018334043374225e-189, 1.0007306209943828e-140, -3.486948850717813e+150, 7.423079157898655e+92, 4.330449699886906e-190], 0xec3afd50ebb787c7u64),
            (&[-3.08274934519339e-93, 3.899462450219657e-223, -2.486495977399753e+100, -8.71225621424717e-199, -1.1984447563749484e+184, -3.1511474083898076e+165, 72844.72744663412, 8.735931251687833e+239, 1.5711875373239335e+194, -1.0637015735249036e-91, 6.271635400965983e-143, 9.433734566726745e+140, 1.4349701933169988e+149, 5.0720656072140685e+271, -2.895970669359047e+253, -9.175125887294713e-28, -7.172170546440212e+211, -5.1567050935138046e+95, 7.427196401067355e+279, -7.786121040522201e+293, -7.617992559764584e+48, 2.9260075324747517e-89, -4.280538753399173e+43, -4.03246673345854e-268, -6.434953217965495e+59, -4.0785918950230915e+238, -3.4621122868690805e+180], 0xfcf38180d062cb1au64),
            (&[-9.587809004637738e+151, 9.587809004637738e+151, 9.587809004637738e+151, -6.446766204239468e-118, -1.029971124701748e-283], 0x5f7d4a470865c63au64),
            (&[-1.6883733364346556e+107, 6.062963278607302e+55, -1.2683670100400224e-140, -3.456528308047814e+120, 2.352162954453294e+226, -2.9162347561381144e-255, 6.132870881553865e+197, -3.7029420818953044e-177, 0.027584216712874633, -1.5913975830662944e-177, -2.7663906097620927e+112, 5.2177494026233395e-251, 3.678267287667701e+62, 3.7403669404198815e+70], 0x6eefc5eef0c784afu64),
        ];
        for (i, (vals, expected_bits)) in cases.iter().enumerate() {
            let got = match fsum(vals) {
                Ok(v) => v,
                Err(e) => panic!("case {i}: {e:?}"),
            };
            let expected = f64::from_bits(*expected_bits);
            assert_eq!(got.to_bits(), expected.to_bits(), "case {i}: got {got:?} expected {expected:?}");
        }
    }
}
