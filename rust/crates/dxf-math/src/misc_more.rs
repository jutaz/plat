//! Small oracle-parity helpers: UCS point-list queries, `UCS.moveto`,
//! `Vec3.spatial_angle_deg`.

use crate::construct2d::MathError;
use crate::constructions::GeoError;
use crate::geom_more::v3_spatial_angle;
use crate::ucs::Ucs;
use crate::Vec3;

pub fn ucs_points_to_wcs(u: &Ucs, pts: &[Vec3]) -> Vec<Vec3> {
    pts.iter().map(|p| u.to_wcs(*p)).collect()
}

pub fn ucs_points_from_wcs(u: &Ucs, pts: &[Vec3]) -> Vec<Vec3> {
    pts.iter().map(|p| u.from_wcs(*p)).collect()
}

pub fn ucs_points_to_ocs(u: &Ucs, pts: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
    pts.iter().map(|p| u.to_ocs(*p)).collect()
}

/// `UCS.moveto`: replaces the origin, axes unchanged.
pub fn ucs_moveto(u: &Ucs, origin: Vec3) -> Ucs {
    let a = |v: Vec3| [v.x, v.y, v.z];
    Ucs { matrix: crate::Matrix44::ucs(a(u.ux()), a(u.uy()), a(u.uz()), a(origin)) }
}

/// `math.degrees(Vec3.spatial_angle)`.
pub fn v3_spatial_angle_deg(v: Vec3) -> Result<f64, MathError> {
    Ok(v3_spatial_angle(v)?.to_degrees())
}
