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

    pub fn translate(&mut self, v: P) {
        self.transform(&Matrix44::translate(v.0, v.1, 0.0));
    }

    pub fn scale(&mut self, sx: f64, sy: f64) {
        self.transform(&Matrix44::scale(sx, Some(sy), Some(1.0)));
    }

    pub fn scale_uniform(&mut self, s: f64) {
        self.transform(&Matrix44::scale(s, Some(s), Some(1.0)));
    }

    pub fn rotate(&mut self, angle: f64, center: Option<P>) {
        self.rotate_rad(angle.to_radians(), center);
    }

    pub fn rotate_rad(&mut self, angle: f64, center: Option<P>) {
        let mut m = Matrix44::z_rotate(angle);
        if let Some(p) = center {
            m = Matrix44::translate(-p.0, -p.1, 0.0)
                .mul(m)
                .mul(Matrix44::translate(p.0, p.1, 0.0));
        }
        self.transform(&m);
    }

    /// Err carries the Python exception type name.
    pub fn offset(&self, offset: f64, closed: bool) -> Result<Shape2d, &'static str> {
        offset_vertices_2d(&self.vertices, offset, closed)
            .map(|v| Shape2d { vertices: v })
            .map_err(|e| e.name())
    }

    pub fn convex_hull(&self) -> Result<Shape2d, &'static str> {
        convex_hull_2d(&self.vertices)
            .map(|v| Shape2d { vertices: v })
            .map_err(|_| "ValueError")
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
