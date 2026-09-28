//! Object coordinate system mirroring `src/ezdxf/math/ucs.py` (`class OCS`).
//!
//! Only the extrusion-vector path CIRCLE/ARC need: construction from an
//! extrusion vector, `to_wcs` / `from_wcs`, and the axis accessors.

use crate::{Matrix44, Vec3};

const ONE_OVER_64: f64 = 1.0 / 64.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ocs {
    pub transform: bool,
    pub matrix: Matrix44,
}

impl Ocs {
    /// Mirrors `OCS(extrusion)`.
    pub fn new(extrusion: Vec3) -> Self {
        let az = extrusion.normalize(1.0);
        let z = Vec3::from_xyz(0.0, 0.0, 1.0);
        if az.isclose(z, 1e-9, 1e-12) {
            return Self {
                transform: false,
                matrix: Matrix44::identity(),
            };
        }
        let ax = if az.x.abs() < ONE_OVER_64 && az.y.abs() < ONE_OVER_64 {
            Vec3::from_xyz(0.0, 1.0, 0.0).cross(az).normalize(1.0)
        } else {
            Vec3::from_xyz(0.0, 0.0, 1.0).cross(az).normalize(1.0)
        };
        let ay = az.cross(ax).normalize(1.0);
        Self {
            transform: true,
            matrix: Matrix44::ucs(ax.as_tuple().into(), ay.as_tuple().into(), az.as_tuple().into(), [0.0, 0.0, 0.0]),
        }
    }

    pub fn ux(&self) -> Vec3 {
        if self.transform {
            let u = self.matrix.ux();
            Vec3::from_xyz(u[0], u[1], u[2])
        } else {
            Vec3::from_xyz(1.0, 0.0, 0.0)
        }
    }

    pub fn uy(&self) -> Vec3 {
        if self.transform {
            let u = self.matrix.uy();
            Vec3::from_xyz(u[0], u[1], u[2])
        } else {
            Vec3::from_xyz(0.0, 1.0, 0.0)
        }
    }

    pub fn uz(&self) -> Vec3 {
        if self.transform {
            let u = self.matrix.uz();
            Vec3::from_xyz(u[0], u[1], u[2])
        } else {
            Vec3::from_xyz(0.0, 0.0, 1.0)
        }
    }

    /// Mirrors `to_wcs` (aliased to the matrix direction transform).
    pub fn to_wcs(&self, p: Vec3) -> Vec3 {
        if self.transform {
            let w = self.matrix.transform_direction(p.x, p.y, p.z);
            Vec3::from_xyz(w[0], w[1], w[2])
        } else {
            p
        }
    }

    /// Mirrors `from_wcs`.
    pub fn from_wcs(&self, p: Vec3) -> Vec3 {
        if self.transform {
            let o = self.matrix.ucs_direction_from_wcs(p.x, p.y, p.z);
            Vec3::from_xyz(o[0], o[1], o[2])
        } else {
            p
        }
    }
}

/// Mirrors `arc_segment_count(radius, angle, sagitta)` in `math/arc.py`.
pub fn arc_segment_count(radius: f64, angle: f64, sagitta: f64) -> i64 {    let chord = arc_chord_length(radius, sagitta);
    let ratio = chord / 2.0 / radius;
    if !ratio.is_finite() || ratio.abs() > 1.0 || radius == 0.0 {
        return 1;
    }
    (angle / (ratio.asin() * 2.0)).ceil() as i64
}

fn arc_chord_length(radius: f64, sagitta: f64) -> f64 {
    // Mirrors the oracle: negative roots become 0.0 via ValueError, not NaN.
    let inner = 2.0 * radius * sagitta - sagitta * sagitta;
    if inner < 0.0 {
        0.0
    } else {
        2.0 * inner.sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn z_extrusion_is_identity() {
        let ocs = Ocs::new(Vec3::from_xyz(0.0, 0.0, 1.0));
        assert!(!ocs.transform);
        let p = Vec3::from_xyz(1.0, 2.0, 3.0);
        assert_eq!(ocs.to_wcs(p).as_tuple(), (1.0, 2.0, 3.0));
        assert_eq!(ocs.from_wcs(p).as_tuple(), (1.0, 2.0, 3.0));
    }

    #[test]
    fn y_extrusion_roundtrip() {
        let ocs = Ocs::new(Vec3::from_xyz(0.0, 1.0, 0.0));
        assert!(ocs.transform);
        let p = Vec3::from_xyz(1.0, 2.0, 3.0);
        let back = ocs.from_wcs(ocs.to_wcs(p));
        assert!(back.isclose(p, 1e-9, 1e-9));
    }

    #[test]
    fn segment_counts() {
        // Oracle: arc_segment_count(1, tau, 0.1) == 7 (ceil of 6.965...).
        assert_eq!(arc_segment_count(1.0, std::f64::consts::TAU, 0.1), 7);
        assert_eq!(arc_segment_count(0.0, std::f64::consts::TAU, 0.1), 1);
    }

    #[test]
    fn angle_spans_match_oracle() {
        // (30, 60) -> 30; (0, 360) -> 360; (0, 0) -> 0; (270, 90) -> 180.
        assert_eq!(arc_angle_span_deg(30.0, 60.0), 30.0);
        assert_eq!(arc_angle_span_deg(0.0, 360.0), 360.0);
        assert_eq!(arc_angle_span_deg(0.0, 0.0), 0.0);
        assert_eq!(arc_angle_span_deg(270.0, 90.0), 180.0);
        assert_eq!(arc_angle_span_rad(0.0, std::f64::consts::TAU), std::f64::consts::TAU);
    }
}

/// Degrees tolerance mirror for angle-span code (`DEG_ABS_TOL = 1e-13`).
pub const DEG_ABS_TOL: f64 = 1e-13;

/// Mirrors `arc_angle_span_deg` in `math/_construct.py`: counter-clockwise
/// span in [0, 360], with the full-circle and equal-input special cases.
pub fn arc_angle_span_deg(start: f64, end: f64) -> f64 {
    if (start - end).abs() <= DEG_ABS_TOL {
        return 0.0;
    }
    let start_n = start % 360.0;
    if (start_n - end % 360.0).abs() <= DEG_ABS_TOL {
        return 360.0;
    }
    let mut end_n = end;
    if (end - 360.0).abs() > DEG_ABS_TOL {
        end_n = end % 360.0;
    }
    let start_n = start % 360.0;
    if (start_n - end % 360.0).abs() <= DEG_ABS_TOL {
        return 360.0;
    }
    let mut end_n = end;
    if (end - 360.0).abs() > DEG_ABS_TOL {
        end_n = end % 360.0;
    }
    if end_n < start_n {
        end_n += 360.0;
    }
    end_n - start_n
}

/// Mirrors `arc_angle_span_rad` (same shape, radians, `RAD_ABS_TOL=1e-15`).
pub fn arc_angle_span_rad(start: f64, end: f64) -> f64 {
    const TAU: f64 = std::f64::consts::TAU;
    const RAD_ABS_TOL: f64 = 1e-15;
    if (start - end).abs() <= RAD_ABS_TOL {
        return 0.0;
    }
    let start_n = start % TAU;
    if (start_n - end % TAU).abs() <= RAD_ABS_TOL {
        return TAU;
    }
    let mut end_n = end;
    if (end - TAU).abs() > RAD_ABS_TOL {
        end_n = end % TAU;
    }
    if end_n < start_n {
        end_n += TAU;
    }
    end_n - start_n
}
