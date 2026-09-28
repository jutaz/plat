//! Graphic-entity transforms shared by LINE/CIRCLE/etc., mirroring
//! `src/ezdxf/math/transformtools.py` and the per-entity `transform` /
//! `translate` methods (`src/ezdxf/entities/line.py`).
//!
//! Only the pieces `test_200_line.py` exercises: point transform,
//! `transform_thickness_and_extrusion_without_ocs`, and LINE translate.

use dxf_math::{Matrix44, Vec3};

/// Mirrors `sign()` in `construct2d.py`: -1 only for negative, else +1.
pub fn sign(f: f64) -> f64 {
    if f < 0.0 {
        -1.0
    } else {
        1.0
    }
}

/// A triple of namespace values the LINE transform reads and writes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineState {
    pub start: Vec3,
    pub end: Vec3,
    /// `None` mirrors a missing attribute (`hasattr` false, defaults apply
    /// on read but nothing is written back unless the oracle writes).
    pub thickness: Option<f64>,
    pub extrusion: Option<Vec3>,
}

/// Mirrors `transform_thickness_and_extrusion_without_ocs`.
pub fn transform_thickness_and_extrusion(
    thickness: Option<f64>,
    extrusion: Option<Vec3>,
    m: &Matrix44,
) -> (Option<f64>, Vec3) {
    // Z_AXIS default reads, but `is_null` (abs <= 1e-12 per axis) resets.
    let mut extrusion = extrusion.unwrap_or(Vec3::from_xyz(0.0, 0.0, 1.0));
    if extrusion.x.abs() <= 1e-12 && extrusion.y.abs() <= 1e-12 && extrusion.z.abs() <= 1e-12 {
        extrusion = Vec3::from_xyz(0.0, 0.0, 1.0);
    }
    let new_thickness = match thickness {
        Some(t) if t != 0.0 => {
            let dir = m.transform_direction(extrusion.x * t, extrusion.y * t, extrusion.z * t);
            let mag = Vec3::from_xyz(dir[0], dir[1], dir[2]).magnitude();
            Some(mag * sign(t))
        }
        // Thickness 0 (or missing) is never written back by the oracle.
        _ => thickness,
    };
    let dir = m.transform_direction(extrusion.x, extrusion.y, extrusion.z);
    let new_extrusion = Vec3::from_xyz(dir[0], dir[1], dir[2]).normalize(1.0);
    let new_extrusion = if new_extrusion.x.is_finite()
        && new_extrusion.y.is_finite()
        && new_extrusion.z.is_finite()
    {
        new_extrusion
    } else {
        // ZeroDivisionError path mirrors to Z_AXIS.
        Vec3::from_xyz(0.0, 0.0, 1.0)
    };
    (new_thickness, new_extrusion)
}

/// Mirrors `Line.transform(m)`: endpoints through the matrix, then
/// thickness/extrusion handling. Always writes extrusion back.
pub fn transform_line(state: LineState, m: &Matrix44) -> LineState {
    let s = m.transform(state.start.x, state.start.y, state.start.z);
    let e = m.transform(state.end.x, state.end.y, state.end.z);
    let (thickness, extrusion) = transform_thickness_and_extrusion(state.thickness, state.extrusion, m);
    LineState {
        start: Vec3::from_xyz(s[0], s[1], s[2]),
        end: Vec3::from_xyz(e[0], e[1], e[2]),
        thickness,
        extrusion: Some(extrusion),
    }
}

/// Mirrors `Line.translate(dx, dy, dz)`: plain endpoint addition.
pub fn translate_line(state: LineState, dx: f64, dy: f64, dz: f64) -> LineState {
    let d = Vec3::from_xyz(dx, dy, dz);
    LineState {
        start: state.start + d,
        end: state.end + d,
        thickness: state.thickness,
        extrusion: state.extrusion,
    }
}

fn tuple(v: Vec3) -> serde_json::Value {
    serde_json::json!([v.x, v.y, v.z])
}

pub fn state_json(state: &LineState) -> serde_json::Value {
    serde_json::json!({
        "start": tuple(state.start),
        "end": tuple(state.end),
        "thickness": state.thickness,
        "extrusion": state.extrusion.map(tuple),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> LineState {
        LineState {
            start: Vec3::from_xyz(0.0, 0.0, 0.0),
            end: Vec3::from_xyz(1.0, 0.0, 0.0),
            thickness: None,
            extrusion: Some(Vec3::from_xyz(0.0, 1.0, 0.0)),
        }
    }

    #[test]
    fn translate_moves_endpoints() {
        let out = transform_line(state(), &Matrix44::translate(1.0, 2.0, 3.0));
        assert_eq!(out.start.as_tuple(), (1.0, 2.0, 3.0));
        assert_eq!(out.end.as_tuple(), (2.0, 2.0, 3.0));
        assert_eq!(out.extrusion.unwrap().as_tuple(), (0.0, 1.0, 0.0));
    }

    #[test]
    fn invalid_extrusion_resets_to_z() {
        let mut s = state();
        s.extrusion = Some(Vec3::new());
        let out = transform_line(s, &Matrix44::translate(1.0, 2.0, 3.0));
        assert_eq!(out.extrusion.unwrap().as_tuple(), (0.0, 0.0, 1.0));
    }

    #[test]
    fn scale_thickness() {
        let mut s = state();
        s.thickness = Some(2.0);
        let out = transform_line(s, &Matrix44::scale(2.0, Some(2.0), Some(0.0)));
        assert_eq!(out.end.as_tuple(), (2.0, 0.0, 0.0));
        assert_eq!(out.thickness, Some(4.0));
        assert_eq!(out.extrusion.unwrap().as_tuple(), (0.0, 1.0, 0.0));
    }
}
