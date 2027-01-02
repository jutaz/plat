//! Small oracle-parity helpers.

use crate::construct2d::MathError;
use crate::geom_more::v3_spatial_angle;
use crate::Vec3;

/// `math.degrees(Vec3.spatial_angle)`.
pub fn v3_spatial_angle_deg(v: Vec3) -> Result<f64, MathError> {
    Ok(v3_spatial_angle(v)?.to_degrees())
}
