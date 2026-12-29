//! Port of `ezdxf.math.bbox` (`BoundingBox` / `BoundingBox2d`).
//!
//! 2D boxes keep z at 0 so the mixed 2D/3D comparisons of the oracle
//! (`Vec3(other.extmin)`) fall out naturally.

use crate::constructions::GeoError;

pub type P = [f64; 3];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BBox {
    pub dim: usize,
    pub min: P,
    pub max: P,
}

impl BBox {
    pub fn empty(dim: usize) -> BBox {
        let inf = if dim == 2 { [f64::INFINITY, f64::INFINITY, 0.0] } else { [f64::INFINITY; 3] };
        BBox { dim, min: inf, max: inf }
    }

    pub fn new(dim: usize, vertices: &[P]) -> BBox {
        let mut b = BBox::empty(dim);
        b.set_extents(vertices);
        b
    }

    fn set_extents(&mut self, vertices: &[P]) {
        if vertices.is_empty() {
            return;
        }
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for v in vertices {
            for i in 0..self.dim {
                let x = v[i];
                // Match Python: nan comparisons keep the current inf/-inf bound,
                // so a non-finite coordinate leaves the box empty.
                if x < lo[i] || lo[i].is_nan() {
                    lo[i] = x;
                }
                if x > hi[i] || hi[i].is_nan() {
                    hi[i] = x;
                }
            }
        }
        if self.dim == 2 {
            lo[2] = 0.0;
            hi[2] = 0.0;
        }
        // A non-finite coordinate makes the box invalid/empty, like Python.
        if (0..self.dim).any(|i| !lo[i].is_finite() || !hi[i].is_finite()) {
            return;
        }
        self.min = lo;
        self.max = hi;
    }

    pub fn has_data(&self) -> bool {
        (0..self.dim).all(|i| self.min[i].is_finite())
    }

    pub fn size(&self) -> P {
        [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]]
    }

    pub fn center(&self) -> P {
        let (a, b) = (self.min, self.max);
        [a[0] + (b[0] - a[0]) * 0.5, a[1] + (b[1] - a[1]) * 0.5, a[2] + (b[2] - a[2]) * 0.5]
    }

    pub fn is_empty(&self) -> bool {
        if !self.has_data() {
            return true;
        }
        let s = self.size();
        (0..self.dim).any(|i| s[i] == 0.0)
    }

    pub fn extend(&mut self, vertices: &[P]) -> Result<(), GeoError> {
        if vertices.is_empty() {
            return Ok(());
        }
        // Validate all vertices first; a failed call leaves the box unchanged.
        for v in vertices {
            for i in 0..self.dim {
                if !v[i].is_finite() {
                    return Err(GeoError::Value);
                }
            }
        }
        let mut v = vertices.to_vec();
        if self.has_data() {
            v.push(self.min);
            v.push(self.max);
        }
        // compute new corners first
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for pt in &v {
            for i in 0..self.dim {
                lo[i] = lo[i].min(pt[i]);
                hi[i] = hi[i].max(pt[i]);
            }
        }
        if self.dim == 2 {
            lo[2] = 0.0;
            hi[2] = 0.0;
        }
        self.min = lo;
        self.max = hi;
        Ok(())
    }

    pub fn inside(&self, v: P) -> Result<bool, GeoError> {
        for i in 0..self.dim {
            if !v[i].is_finite() {
                return Err(GeoError::Value);
            }
        }
        if !self.has_data() {
            return Ok(false);
        }
        Ok((0..self.dim).all(|i| self.min[i] <= v[i] && v[i] <= self.max[i]))
    }

    pub fn has_intersection(&self, o: &BBox) -> bool {
        if !self.has_data() || !o.has_data() {
            return false;
        }
        (0..self.dim).all(|i| !(self.min[i] >= o.max[i] || self.max[i] <= o.min[i]))
    }

    pub fn has_overlap(&self, o: &BBox) -> bool {
        if !self.has_data() || !o.has_data() {
            return false;
        }
        (0..self.dim).all(|i| !(self.min[i] > o.max[i] || self.max[i] < o.min[i]))
    }

    pub fn intersection(&self, o: &BBox) -> BBox {
        let mut b = BBox::empty(self.dim);
        if !self.has_intersection(o) {
            return b;
        }
        let mut lo = [0.0; 3];
        let mut hi = [0.0; 3];
        for i in 0..self.dim {
            lo[i] = self.min[i].max(o.min[i]);
            hi[i] = self.max[i].min(o.max[i]);
        }
        b.min = lo;
        b.max = hi;
        b
    }

    pub fn contains(&self, o: &BBox) -> bool {
        if !self.has_data() || !o.has_data() {
            return false;
        }
        (0..self.dim).all(|i| self.min[i] <= o.min[i] && o.min[i] <= self.max[i]
            && self.min[i] <= o.max[i] && o.max[i] <= self.max[i])
    }

    pub fn any_inside(&self, vs: &[P]) -> Result<bool, GeoError> {
        if !self.has_data() {
            return Ok(false);
        }
        for v in vs {
            if self.inside(*v)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn all_inside(&self, vs: &[P]) -> Result<bool, GeoError> {
        if !self.has_data() {
            return Ok(false);
        }
        let mut has_any = false;
        for v in vs {
            has_any = true;
            if !self.inside(*v)? {
                return Ok(false);
            }
        }
        Ok(has_any)
    }

    pub fn union(&self, o: &BBox) -> BBox {
        let mut v = vec![];
        if self.has_data() {
            v.push(self.min);
            v.push(self.max);
        }
        if o.has_data() {
            v.push(o.min);
            v.push(o.max);
        }
        BBox::new(self.dim, &v)
    }

    pub fn rect_vertices(&self) -> Result<Vec<P>, GeoError> {
        if !self.has_data() {
            return Err(GeoError::Value);
        }
        let (a, b) = (self.min, self.max);
        Ok(vec![[a[0], a[1], 0.0], [b[0], a[1], 0.0], [b[0], b[1], 0.0], [a[0], b[1], 0.0]])
    }

    pub fn cube_vertices(&self) -> Result<Vec<P>, GeoError> {
        if !self.has_data() {
            return Err(GeoError::Value);
        }
        let (a, b) = (self.min, self.max);
        Ok(vec![
            [a[0], a[1], a[2]],
            [b[0], a[1], a[2]],
            [b[0], b[1], a[2]],
            [a[0], b[1], a[2]],
            [a[0], a[1], b[2]],
            [b[0], a[1], b[2]],
            [b[0], b[1], b[2]],
            [a[0], b[1], b[2]],
        ])
    }

    pub fn grow(&mut self, value: f64) -> Result<(), GeoError> {
        if !value.is_finite() {
            return Err(GeoError::Value);
        }
        if !self.has_data() {
            return Ok(());
        }
        let delta = value;
        let mut new_min = self.min;
        let mut new_max = self.max;
        for i in 0..self.dim {
            new_max[i] += delta;
            new_min[i] -= delta;
        }
        if value < 0.0 && !(0..self.dim).all(|i| new_min[i] < new_max[i]) {
            return Err(GeoError::Value);
        }
        self.min = new_min;
        self.max = new_max;
        Ok(())
    }
}
