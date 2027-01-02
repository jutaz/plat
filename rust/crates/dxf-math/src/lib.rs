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

/// Mirrors Python `math.remainder` (`m_remainder` in CPython): the exact
/// remainder of the division rounded half to even. Raises ValueError for an
/// infinite `x` and for `y == 0`.
pub fn remainder(x: f64, y: f64) -> Result<f64, constructions::GeoError> {
    if x.is_nan() || y.is_nan() {
        return Ok(f64::NAN);
    }
    if x.is_infinite() || y == 0.0 {
        return Err(constructions::GeoError::Value);
    }
    if y.is_infinite() {
        return Ok(x);
    }
    let absx = x.abs();
    let absy = y.abs();
    let m = absx % absy;
    let c = absy - m;
    let r = if m < c {
        m
    } else if m > c {
        -c
    } else {
        m - 2.0 * ((0.5 * (absx - m)) % absy)
    };
    Ok(1.0_f64.copysign(x) * r)
}

#[cfg(test)]
mod remainder_tests {
    use super::remainder;

    #[test]
    fn matches_cpython() {
        for (x, y, want) in [
            (180.0, 360.0, 180.0),
            (-180.0, 360.0, -180.0),
            (540.0, 360.0, -180.0),
            (900.0, 360.0, 180.0),
            (1e17, 360.0, -80.0),
            (1e300, 360.0, 0.0),
            (5.0, f64::INFINITY, 5.0),
        ] {
            assert_eq!(remainder(x, y).expect("finite"), want, "{x} {y}");
        }
        assert!(remainder(-0.0, 360.0).expect("finite").is_sign_negative());
        assert!(remainder(f64::NAN, 360.0).expect("nan").is_nan());
        assert!(remainder(f64::INFINITY, 360.0).is_err());
        assert!(remainder(1.0, 0.0).is_err());
    }
}
