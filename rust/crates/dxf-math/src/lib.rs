pub mod bezier;
pub mod bbox;
pub mod bulge;
pub mod ucs;
pub mod construct;
pub mod construct2d;
pub mod construct3d;
pub mod constructions;
pub mod ellipse;
pub mod euler;
pub mod bspline;
pub mod gbezier;
pub mod linalg;
pub mod parametrize;
pub mod perlin;
pub mod clipping;
pub mod greiner;
pub mod rtree;
pub mod clustering;
pub mod pyrandom;
pub mod earcut;
pub mod polyline;
pub mod mat4;
pub mod ocs;
pub mod vec2;
pub mod vec3;
pub mod bezier_more;
pub mod geom_more;
pub mod misc_more;

pub use ellipse::ConstructionEllipse;
pub use mat4::Matrix44;
pub use ocs::{Ocs, OcsTransform, InsertSystem};
pub use vec2::Vec2;
pub use vec3::Vec3;

/// Mirrors Python `math.remainder`: round half to even.
pub fn remainder(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if y == 0.0 {
        // Python raises ValueError; Rust has no error channel here.
        return f64::NAN;
    }
    if x.is_infinite() {
        // Python raises ValueError for remainder(inf, y).
        return f64::NAN;
    }
    if y.is_infinite() {
        return x;
    }
    let absx = x.abs();
    let absy = y.abs();
    let mut r = absx % absy;
    if r > absy / 2.0 {
        r -= absy;
    } else if r == absy / 2.0 {
        // round half to even
        let q = (absx - r) / absy;
        if q % 2.0 != 0.0 {
            r -= absy;
        }
    }
    if x < 0.0 {
        -r
    } else {
        r
    }
}

#[cfg(test)]
mod remainder_tests {
    use super::remainder;
    #[test]
    fn basic() {
        assert_eq!(remainder(180.0, 360.0), 180.0);
        assert_eq!(remainder(-180.0, 360.0), -180.0);
        assert_eq!(remainder(540.0, 360.0), -180.0);
        assert_eq!(remainder(1e17, 360.0), -80.0);
        assert_eq!(remainder(1e300, 360.0), 0.0);
    }
}
