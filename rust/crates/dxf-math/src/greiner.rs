//! Polygon-polygon paths of `ezdxf.math.clipping`: `clip_arbitrary_polygons`,
//! `ConcaveClippingPolygon2d.clip_polygon` and `InvertedClippingPolygon2d`
//! (construction + clipping, which is the concave clipper with the outer
//! bounds as bounding box). The Greiner-Hormann core lives in `clipping.rs`.

use crate::clipping::{gh_clip, make_inverted_polygon, ConcaveClip, P2};
use crate::construct::is_point_in_polygon_2d;
use crate::constructions::GeoError;

fn close(a: P2, b: P2, abs_tol: f64) -> bool {
    crate::ocs::py_isclose(a.0, b.0, abs_tol) && crate::ocs::py_isclose(a.1, b.1, abs_tol)
}

/// Mirrors `clip_arbitrary_polygons(clipper, subject)`. The oracle's
/// `GHPolygon.__iter__` asserts on an empty polygon.
pub fn clip_arbitrary_polygons(clipper: &[P2], subject: &[P2]) -> Result<Vec<Vec<P2>>, GeoError> {
    if clipper.is_empty() || subject.is_empty() {
        return Err(GeoError::Assertion);
    }
    Ok(gh_clip(clipper, subject, true, true, crate::construct2d::TOLERANCE))
}

impl ConcaveClip {
    /// Mirrors `ConcaveClippingPolygon2d.clip_polygon`.
    pub fn clip_polygon(&self, polygon: &[P2]) -> Result<Vec<Vec<P2>>, GeoError> {
        let mut vertices = polygon.to_vec();
        let abs_tol = self.abs_tol;
        if vertices.len() > 1 && close(vertices[0], *vertices.last().unwrap(), abs_tol) {
            vertices.pop();
        }
        if vertices.len() < 3 {
            return Ok(vec![]);
        }
        let pbox = Self::bbox_of(&vertices);
        let own = self.bb();
        if !Self::bbox_has_data(&own) || !Self::bbox_intersects(&own, &pbox) {
            return Ok(vec![]);
        }
        let result = clip_arbitrary_polygons(&self.poly, &vertices)?;
        if !result.is_empty() {
            return Ok(result);
        }
        let outside = vertices.iter().any(|v| is_point_in_polygon_2d(*v, &self.poly, abs_tol) < 0);
        if outside {
            return Ok(vec![]);
        }
        Ok(vec![vertices])
    }

    /// Mirrors `InvertedClippingPolygon2d(inner, outer_bounds, abs_tol)`;
    /// `outer` is `(extmin, extmax)` of the bounds (non-finite = empty box).
    pub fn inverted(inner: &[P2], outer: (P2, P2), abs_tol: f64) -> Result<ConcaveClip, GeoError> {
        let mut clip = inner.to_vec();
        if clip.len() > 1 && !close(clip[0], *clip.last().unwrap(), abs_tol) {
            clip.push(clip[0]);
        }
        if clip.len() < 4 {
            return Err(GeoError::Value);
        }
        let poly = make_inverted_polygon(&clip, outer.0, outer.1, abs_tol)?;
        Ok(ConcaveClip { poly, abs_tol, bbox_override: Some(outer) })
    }
}
