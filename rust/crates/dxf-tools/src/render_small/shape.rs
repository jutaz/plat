//! Port of `ezdxf.math.shape.Shape2d` (vertex list over Vec2 tuples).

use dxf_math::construct2d::convex_hull_2d;
use dxf_math::constructions::offset_vertices_2d;
use dxf_math::Matrix44;

pub type P = (f64, f64);

#[derive(Debug, Clone, Default)]
pub struct Shape2d {
    pub vertices: Vec<P>,
}

impl Shape2d {
    pub fn new(vertices: &[P]) -> Self {
        Shape2d { vertices: vertices.to_vec() }
    }

    fn transform(&mut self, m: &Matrix44) {
        let a = m.as_array();
        for v in self.vertices.iter_mut() {
            let (x, y) = *v;
            *v = (x * a[0] + y * a[4] + a[12], x * a[1] + y * a[5] + a[13]);
        }
    }

    pub fn translate(&mut self, v: P) -> Result<(), &'static str> {
        if !v.0.is_finite() || !v.1.is_finite() {
            return Err("ValueError");
        }
        self.transform(&Matrix44::translate(v.0, v.1, 0.0));
        Ok(())
    }

    pub fn scale(&mut self, sx: f64, sy: f64) -> Result<(), &'static str> {
        if !sx.is_finite() || !sy.is_finite() {
            return Err("ValueError");
        }
        self.transform(&Matrix44::scale(sx, Some(sy), Some(1.0)));
        Ok(())
    }

    pub fn scale_uniform(&mut self, s: f64) -> Result<(), &'static str> {
        if !s.is_finite() {
            return Err("ValueError");
        }
        self.transform(&Matrix44::scale(s, Some(s), Some(1.0)));
        Ok(())
    }

    pub fn rotate(&mut self, angle: f64, center: Option<P>) -> Result<(), &'static str> {
        if !angle.is_finite() {
            return Err("ValueError");
        }
        if let Some(c) = center {
            if !c.0.is_finite() || !c.1.is_finite() {
                return Err("ValueError");
            }
        }
        self.rotate_rad(angle.to_radians(), center)
    }

    pub fn rotate_rad(&mut self, angle: f64, center: Option<P>) -> Result<(), &'static str> {
        if !angle.is_finite() {
            return Err("ValueError");
        }
        let rotation = Matrix44::z_rotate(angle);
        if let Some(c) = center {
            if !c.0.is_finite() || !c.1.is_finite() {
                return Err("ValueError");
            }
            self.transform(&Matrix44::translate(-c.0, -c.1, 0.0));
            self.transform(&rotation);
            self.transform(&Matrix44::translate(c.0, c.1, 0.0));
        } else {
            self.transform(&rotation);
        }
        Ok(())
    }

    pub fn bounding_box(&self) -> Result<(P, P), &'static str> {
        if self.vertices.is_empty() {
            return Err("EmptyShapeError");
        }
        let lo = self.vertices.iter().fold((f64::INFINITY, f64::INFINITY), |a, p| (a.0.min(p.0), a.1.min(p.1)));
        let hi = self.vertices.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| (a.0.max(p.0), a.1.max(p.1)));
        Ok((lo, hi))
    }

    /// Err carries the Python exception type name.
    pub fn offset(&self, offset: f64, closed: bool) -> Result<Shape2d, &'static str> {
        if !offset.is_finite() {
            return Err("ValueError");
        }
        offset_vertices_2d(&self.vertices, offset, closed)
            .map(|v| Shape2d { vertices: v })
            .map_err(|e| e.name())
    }

    pub fn convex_hull(&self) -> Result<Shape2d, &'static str> {
        convex_hull_2d(&self.vertices)
            .map(|v| Shape2d { vertices: v })
            .map_err(|_| "ValueError")
    }

    pub fn append(&mut self, vertex: P) -> Result<(), &'static str> {
        if !vertex.0.is_finite() || !vertex.1.is_finite() {
            return Err("ValueError");
        }
        self.vertices.push(vertex);
        Ok(())
    }

    pub fn extend(&mut self, vertices: &[P]) -> Result<(), &'static str> {
        for v in vertices {
            if !v.0.is_finite() || !v.1.is_finite() {
                return Err("ValueError");
            }
        }
        self.vertices.extend_from_slice(vertices);
        Ok(())
    }

    pub fn get(&self, index: i64) -> Result<P, &'static str> {
        let n = self.vertices.len() as i64;
        let i = if index < 0 { index + n } else { index };
        if i < 0 || i >= n {
            return Err("IndexError");
        }
        Ok(self.vertices[i as usize])
    }

    /// Python `list[start:stop:step]` semantics.
    pub fn slice(&self, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Result<Vec<P>, &'static str> {
        let step = step.unwrap_or(1);
        if step == 0 {
            return Err("ValueError");
        }
        let n = self.vertices.len() as i64;
        let (lo, hi) = if step > 0 { (0, n) } else { (-1, n - 1) };
        let clamp = |v: i64| {
            let v = if v < 0 { v + n } else { v };
            v.clamp(lo, hi)
        };
        let (mut i, end) = if step > 0 {
            (start.map_or(0, clamp), stop.map_or(n, clamp))
        } else {
            (start.map_or(n - 1, clamp), stop.map_or(-1, |s| if s < 0 && s + n < 0 { -1 } else { clamp(s) }))
        };
        let mut out = vec![];
        while (step > 0 && i < end) || (step < 0 && i > end) {
            out.push(self.vertices[i as usize]);
            i += step;
        }
        Ok(out)
    }
}
