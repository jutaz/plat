//! Port of `ezdxf.math.line` (ConstructionRay/Line), `ezdxf.math.circle`
//! (ConstructionCircle) and `ezdxf.math.offset2d`.

use crate::construct::intersection_line_line_2d;
use crate::construct2d::{is_point_left_of_line, TOLERANCE};
use crate::ocs::{arc_segment_count, py_isclose};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

pub type V = (f64, f64);

/// Python exception classes raised by the oracle, compared by name.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum GeoError {
    ZeroDivision,
    Value,
    Arithmetic,
    ParallelRays,
}

impl GeoError {
    pub fn name(self) -> &'static str {
        match self {
            GeoError::ZeroDivision => "ZeroDivisionError",
            GeoError::Value => "ValueError",
            GeoError::Arithmetic => "ArithmeticError",
            GeoError::ParallelRays => "ParallelRaysError",
        }
    }
}

const ABS_TOL: f64 = 1e-12;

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

    pub fn is_point_left_of_line(&self, p: V, colinear: bool) -> bool {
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
fn linspace(start: f64, stop: f64, num: i64) -> Vec<f64> {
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
