//! Port of `ezdxf.math.bulge`.

use std::f64::consts::{PI, TAU};

use crate::construct2d::MathError;

pub type Point = (f64, f64);

fn polar(p: Point, angle: f64, distance: f64) -> Point {
    (p.0 + angle.cos() * distance, p.1 + angle.sin() * distance)
}

fn angle(p1: Point, p2: Point) -> f64 {
    (p2.1 - p1.1).atan2(p2.0 - p1.0)
}

fn hypot2(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return x + y;
    }
    let ax = x.abs();
    let ay = y.abs();
    let m = if ax > ay { ax } else { ay };
    if m == 0.0 {
        return 0.0;
    }
    if m.is_infinite() {
        return m;
    }
    let x = x / m;
    let y = y / m;
    m * (x * x + y * y).sqrt()
}

fn distance(a: Point, b: Point) -> f64 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    hypot2(dx, dy)
}

fn isclose(a: f64, b: f64, rel_tol: f64) -> bool {
    let diff = (a - b).abs();
    let scale = rel_tol * a.abs().max(b.abs());
    diff <= scale
}

/// `arc_to_bulge` -> (start_point, end_point, bulge)
pub fn arc_to_bulge(center: Point, start_angle: f64, end_angle: f64, radius: f64) -> Result<(Point, Point, f64), MathError> {
    let start = polar(center, start_angle, radius);
    let end = polar(center, end_angle, radius);
    let sweep = (end_angle - start_angle).rem_euclid(TAU);
    Ok((start, end, (sweep / 4.0).tan()))
}

pub fn bulge_3_points(start: Point, end: Point, point: Point) -> Result<f64, MathError> {
    let a = (PI - angle(point, start) + angle(point, end)) / 2.0;
    if a.cos().abs() < 1e-12 {
        return Ok(0.0);
    }
    Ok(a.tan())
}

pub fn signed_bulge_radius(start: Point, end: Point, bulge: f64) -> Result<f64, MathError> {
    if bulge == 0.0 {
        return Err(MathError::Value);
    }
    Ok(distance(start, end) * (1.0 + bulge * bulge) / 4.0 / bulge)
}

pub fn bulge_radius(start: Point, end: Point, bulge: f64) -> Result<f64, MathError> {
    if bulge == 0.0 {
        return Err(MathError::Value);
    }
    Ok(signed_bulge_radius(start, end, bulge)?.abs())
}

pub fn bulge_center(start: Point, end: Point, bulge: f64) -> Result<Point, MathError> {
    if bulge == 0.0 {
        return Err(MathError::Value);
    }
    let a = angle(start, end) + (PI / 2.0 - bulge.atan() * 2.0);
    let r = signed_bulge_radius(start, end, bulge)?;
    Ok(polar(start, a, r))
}

/// `bulge_to_arc` -> (center, start_angle, end_angle, radius)
pub fn bulge_to_arc(start: Point, end: Point, bulge: f64) -> Result<(Point, f64, f64, f64), MathError> {
    if bulge == 0.0 {
        return Err(MathError::Value);
    }
    let r = signed_bulge_radius(start, end, bulge)?;
    let a = angle(start, end) + (PI / 2.0 - bulge.atan() * 2.0);
    let c = polar(start, a, r);
    if bulge < 0.0 {
        Ok((c, angle(c, end), angle(c, start), r.abs()))
    } else {
        Ok((c, angle(c, start), angle(c, end), r.abs()))
    }
}

pub fn bulge_from_radius_and_chord(radius: f64, chord: f64) -> f64 {
    if radius == 0.0 {
        return 0.0;
    }
    let x = chord.abs() / (2.0 * radius.abs());
    if x > 1.0 {
        return if isclose(x, 1.0, 1e-12) { 1.0 } else { 0.0 };
    }
    x / (1.0 + (1.0 - x * x).sqrt())
}

pub fn bulge_from_arc_angle(angle: f64) -> f64 {
    let angle = angle - (angle / (PI * 2.0)).trunc() * (PI * 2.0);
    (angle / 4.0).tan()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semi_circle() {
        assert!((bulge_from_radius_and_chord(5.0, 10.0) - 1.0).abs() < 1e-12);
        assert_eq!(bulge_from_radius_and_chord(1.0, 10.0), 0.0);
    }

    #[test]
    fn radius() {
        assert_eq!(bulge_radius((0.0, 0.0), (1.0, 0.0), 1.0), Ok(0.5));
        assert_eq!(bulge_radius((0.0, 0.0), (1.0, 0.0), 0.0), Err(MathError::Value));
    }
}
