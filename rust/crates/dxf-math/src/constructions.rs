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

fn add(a: V, b: V) -> V {
    (a.0 + b.0, a.1 + b.1)
}

fn mag(a: V) -> f64 {
    a.0.hypot(a.1)
}

fn angle_of(a: V) -> f64 {
    a.1.atan2(a.0)
}

fn dist(a: V, b: V) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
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
    let f = length / m;
    Ok((a.0 * f, a.1 * f))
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
            let d = if p1.0 < p2.0 { normalize(sub(p2, p1), 1.0)? } else { normalize(sub(p1, p2), 1.0)? };
            (d, angle_of(d))
        } else if let Some(a) = angle {
            (from_angle(a, 1.0), a)
        } else {
            return Err(GeoError::Value);
        };
        let (slope, yof0) = if direction.0.abs() <= ABS_TOL {
            (None, 0.0)
        } else {
            let s = direction.1 / direction.0;
            (Some(s), p1.1 - s * p1.0)
        };
        Ok(Ray {
            location: p1,
            direction,
            angle,
            slope,
            yof0,
            is_vertical: slope.is_none(),
            is_horizontal: direction.1.abs() <= ABS_TOL,
        })
    }

    pub fn angle(&self) -> f64 {
        self.angle
    }

    pub fn is_parallel(&self, other: &Ray) -> bool {
        if self.is_vertical {
            return other.is_vertical;
        }
        if other.is_vertical {
            return false;
        }
        if self.is_horizontal {
            return other.is_horizontal;
        }
        py_isclose(self.slope.unwrap(), other.slope.unwrap(), ABS_TOL)
    }

    pub fn yof(&self, x: f64) -> Result<f64, GeoError> {
        if self.is_vertical {
            return Err(GeoError::Arithmetic);
        }
        Ok(self.yof0 + x * self.slope.unwrap())
    }

    pub fn xof(&self, y: f64) -> Result<f64, GeoError> {
        if self.is_vertical {
            Ok(self.location.0)
        } else if !self.is_horizontal {
            Ok((y - self.yof0) / self.slope.unwrap())
        } else {
            Err(GeoError::Arithmetic)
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
        Ray::new(i, None, Some((self.angle() + other.angle()) / 2.0))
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
        py_isclose(self.start.0, self.end.0, 0.0)
    }

    pub fn is_horizontal(&self) -> bool {
        py_isclose(self.start.1, self.end.1, 0.0)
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

fn point_in_line_range(start: V, end: V, point: V) -> bool {
    let length = mag(sub(end, start));
    if mag(sub(point, start)) > length {
        return false;
    }
    mag(sub(point, end)) <= length
}

impl Circle {
    pub fn new(center: V, radius: f64) -> Result<Circle, GeoError> {
        if radius <= 0.0 {
            return Err(GeoError::Value);
        }
        Ok(Circle { center, radius })
    }

    pub fn from_3p(p1: V, p2: V, p3: V) -> Result<Circle, GeoError> {
        let ray1 = Ray::new(p1, Some(p2), None)?;
        let ray2 = Ray::new(p1, Some(p3), None)?;
        let c1 = ray1.orthogonal(lerp(p1, p2, 0.5))?;
        let c2 = ray2.orthogonal(lerp(p1, p3, 0.5))?;
        let center = c1.intersect(&c2)?;
        Circle::new(center, dist(center, p1))
    }

    pub fn bounding_box(&self) -> (V, V) {
        (sub(self.center, (self.radius, self.radius)), add(self.center, (self.radius, self.radius)))
    }

    pub fn point_at(&self, angle: f64) -> V {
        add(self.center, from_angle(angle, self.radius))
    }

    pub fn flattening(&self, sagitta: f64) -> Vec<V> {
        let count = arc_segment_count(self.radius, TAU, sagitta);
        linspace(0.0, TAU, count + 1).into_iter().map(|a| self.point_at(a)).collect()
    }

    pub fn inside(&self, p: V) -> bool {
        self.radius >= dist(self.center, p)
    }

    pub fn tangent(&self, angle: f64) -> Result<Ray, GeoError> {
        let p = self.point_at(angle);
        Ray::new(self.center, Some(p), None)?.orthogonal(p)
    }

    pub fn intersect_ray(&self, ray: &Ray, abs_tol: f64) -> Result<Vec<V>, GeoError> {
        let ortho = ray.orthogonal(self.center)?;
        let ip = ray.intersect(&ortho)?;
        let d = dist(self.center, ip);
        let mut out = vec![];
        if d < self.radius {
            let (angle, alpha) = if py_isclose(d, 0.0, abs_tol) {
                (ortho.angle(), FRAC_PI_2)
            } else {
                (angle_of(sub(ip, self.center)), (dist(ip, self.center) / self.radius).acos())
            };
            out.push(self.point_at(angle + alpha));
            out.push(self.point_at(angle - alpha));
        } else if py_isclose(d, self.radius, abs_tol) {
            out.push(ip);
        }
        Ok(out)
    }

    pub fn intersect_line(&self, line: &Line, abs_tol: f64) -> Result<Vec<V>, GeoError> {
        Ok(self
            .intersect_ray(&line.ray()?, abs_tol)?
            .into_iter()
            .filter(|p| point_in_line_range(line.start, line.end, *p))
            .collect())
    }

    pub fn intersect_circle(&self, other: &Circle, abs_tol: f64) -> Vec<V> {
        let (r1, r2) = (self.radius, other.radius);
        let d = dist(self.center, other.center);
        if d < abs_tol {
            return vec![];
        }
        let d_max = r1 + r2;
        let d_min = (r1 - r2).abs();
        if d_min <= d && d <= d_max {
            let angle = angle_of(sub(other.center, self.center));
            if py_isclose(d, d_max, abs_tol) {
                return vec![self.point_at(angle)];
            }
            if py_isclose(d, d_min, abs_tol) {
                return vec![if r1 >= r2 { self.point_at(angle) } else { self.point_at(angle + PI) }];
            }
            let alpha = ((r2 * r2 - r1 * r1 - d * d) / (-2.0 * r1 * d)).acos();
            return vec![self.point_at(angle + alpha), self.point_at(angle - alpha)];
        }
        vec![]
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
    let mut v = vertices.to_vec();
    let close = |a: V, b: V| py_isclose(a.0, b.0, ABS_TOL) && py_isclose(a.1, b.1, ABS_TOL);
    if closed && !close(v[0], v[v.len() - 1]) {
        v.push(v[0]);
    }
    let mut segs: Vec<(V, V)> = vec![];
    for w in v.windows(2) {
        let d = sub(w[1], w[0]);
        let ortho = (-d.1, d.0);
        let off = normalize(ortho, offset)?;
        segs.push((add(w[0], off), add(w[1], off)));
    }
    if closed {
        segs.insert(0, *segs.last().unwrap());
    }
    let mut out = vec![];
    if !closed {
        out.push(segs[0].0);
    }
    if segs.len() > 1 {
        for pair in segs.windows(2) {
            let ((s1, e1), (s2, e2)) = (pair[0], pair[1]);
            let r1 = Ray::new(s1, Some(e1), None)?;
            let r2 = Ray::new(s2, Some(e2), None)?;
            match r1.intersect(&r2) {
                Ok(p) => out.push(p),
                Err(GeoError::ParallelRays) => {
                    out.push(e1);
                    if !close(e1, s2) {
                        out.push(s2);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
    if !closed {
        out.push(segs.last().unwrap().1);
    }
    Ok(out)
}

pub const DEFAULT_TOL: f64 = TOLERANCE;

const DEG2RAD: f64 = PI / 180.0;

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
        let w2 = from_angle(self.angle * DEG2RAD, self.width / 2.0);
        let h2 = from_angle((self.angle + 90.0) * DEG2RAD, self.height / 2.0);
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
                self.width = (self.width + x).abs();
                self.height = (self.height + y).abs();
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

    pub fn is_inside(&self, point: V) -> bool {
        let delta = sub(self.center, point);
        if self.angle.abs() < ABS_TOL {
            return delta.0.abs() <= self.width / 2.0 && delta.1.abs() <= self.height / 2.0;
        }
        let distance = mag(delta);
        if distance > self.circumcircle_radius() {
            return false;
        }
        if distance <= self.incircle_radius() {
            return true;
        }
        let [p1, p2, p3, p4] = self.corners();
        [(p1, p2), (p2, p3), (p3, p4), (p4, p1)]
            .iter()
            .all(|(a, b)| crate::construct2d::point_to_line_relation(point, *a, *b, TOLERANCE).unwrap_or(0) < 1)
    }

    pub fn is_any_corner_inside(&self, other: &BBox) -> bool {
        other.corners().iter().any(|p| self.is_inside(*p))
    }

    pub fn is_overlapping(&self, other: &BBox) -> bool {
        let distance = mag(sub(self.center, other.center));
        if distance > self.circumcircle_radius() + other.circumcircle_radius() {
            return false;
        }
        if distance <= self.incircle_radius() + other.incircle_radius() {
            return true;
        }
        if self.is_any_corner_inside(other) || other.is_any_corner_inside(self) {
            return true;
        }
        let [c1, c2, c3, c4] = self.corners();
        let diag1 = Line { start: c1, end: c3 };
        let diag2 = Line { start: c2, end: c4 };
        let [t1, t2, t3, t4] = other.corners();
        for test in [Line { start: t1, end: t3 }, Line { start: t2, end: t4 }] {
            if test.intersect(&diag1, TOLERANCE).is_some() || test.intersect(&diag2, TOLERANCE).is_some() {
                return true;
            }
        }
        false
    }

    pub fn border_lines(&self) -> [Line; 4] {
        let [p1, p2, p3, p4] = self.corners();
        [Line { start: p1, end: p2 }, Line { start: p2, end: p3 }, Line { start: p3, end: p4 }, Line { start: p4, end: p1 }]
    }

    /// Distinct intersection points sorted like `sorted(set(...))`.
    pub fn intersect(&self, line: &Line) -> Vec<V> {
        let mut out: Vec<V> = vec![];
        for border in self.border_lines() {
            if let Some(p) = line.intersect(&border, TOLERANCE) {
                if !out.iter().any(|q| q.0 == p.0 && q.1 == p.1) {
                    out.push(p);
                }
            }
        }
        out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.partial_cmp(&b.1).unwrap()));
        out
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
        self.start_angle > self.end_angle
    }

    pub fn angle_span(&self) -> f64 {
        let mut end = self.end_angle;
        if end < self.start_angle {
            end += 360.0;
        }
        end - self.start_angle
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
        let (s, e) = (self.start_angle.to_radians(), self.end_angle.to_radians());
        QUARTER_ANGLES
            .iter()
            .filter(|a| crate::construct2d::enclosing_angles(**a, s, e, true, TOLERANCE))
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
        let mut stop = crate::ocs::py_mod(self.end_angle, 360.0);
        if stop <= start {
            stop += 360.0;
        }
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
        let (mut start, mut stop) = (self.start_angle, self.end_angle);
        if py_isclose(start, stop, 0.0) {
            return vec![];
        }
        start = crate::ocs::py_mod(start, 360.0);
        stop = crate::ocs::py_mod(stop, 360.0);
        if stop <= start {
            stop += 360.0;
        }
        let span = (stop - start).to_radians();
        let count = arc_segment_count(radius, span, sagitta);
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
        let angle = angle.to_radians();
        if angle == 0.0 {
            return Err(GeoError::Value);
        }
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
        let mid = lerp(e, s, 0.5);
        let d = sub(e, s);
        let hv = normalize((-d.1, d.0), height)?;
        let center = add(mid, hv);
        Ok(Arc::new(center, radius, angle_of(sub(s, center)) * RAD2DEG, angle_of(sub(e, center)) * RAD2DEG, true))
    }

    pub fn from_2p_radius(start: V, end: V, radius: f64, ccw: bool, center_is_left: bool) -> Result<Arc, GeoError> {
        Arc::validate(start, end)?;
        if radius <= 0.0 {
            return Err(GeoError::Value);
        }
        let (s, e) = if ccw { (start, end) } else { (end, start) };
        let mid = lerp(e, s, 0.5);
        let distance2 = dist(e, s) / 2.0;
        let inner = radius * radius - distance2 * distance2;
        if inner < 0.0 {
            return Err(GeoError::Value);
        }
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
        let start = crate::ocs::py_mod(self.start_angle, 360.0);
        let end = crate::ocs::py_mod(self.end_angle, 360.0);
        let angle = crate::ocs::py_mod(angle_of(sub(p, self.center)) * RAD2DEG, 360.0);
        if start > end {
            return angle >= start || angle <= end;
        }
        start <= angle && angle <= end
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
