//! Port of `ezdxf.math.bulge`.

use std::f64::consts::PI;

pub type Point = (f64, f64);

fn polar(p: Point, angle: f64, distance: f64) -> Point {
    (p.0 + angle.cos() * distance, p.1 + angle.sin() * distance)
}

fn angle(p1: Point, p2: Point) -> f64 {
    (p2.1 - p1.1).atan2(p2.0 - p1.0)
}

/// Python `float / float` raises `ZeroDivisionError` for a zero divisor.
#[derive(Debug, PartialEq)]
pub struct ZeroDivision;

fn div(a: f64, b: f64) -> Result<f64, ZeroDivision> {
    if b == 0.0 {
        Err(ZeroDivision)
    } else {
        Ok(a / b)
    }
}

/// `arc_to_bulge` -> (start_point, end_point, bulge)
pub fn arc_to_bulge(center: Point, start_angle: f64, end_angle: f64, radius: f64) -> Result<(Point, Point, f64), ZeroDivision> {
    let start = polar(center, start_angle, radius);
    let end = polar(center, end_angle, radius);
    let pi2 = PI * 2.0;
    let a = (pi2 + (end_angle - start_angle)) % pi2 / 4.0;
    Ok((start, end, div(a.sin(), a.cos())?))
}

pub fn bulge_3_points(start: Point, end: Point, point: Point) -> Result<f64, ZeroDivision> {
    let a = (PI - angle(point, start) + angle(point, end)) / 2.0;
    div(a.sin(), a.cos())
}

fn distance(a: Point, b: Point) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

pub fn signed_bulge_radius(start: Point, end: Point, bulge: f64) -> Result<f64, ZeroDivision> {
    div(distance(start, end) * (1.0 + bulge * bulge) / 4.0, bulge)
}

pub fn bulge_radius(start: Point, end: Point, bulge: f64) -> Result<f64, ZeroDivision> {
    Ok(signed_bulge_radius(start, end, bulge)?.abs())
}

pub fn bulge_center(start: Point, end: Point, bulge: f64) -> Result<Point, ZeroDivision> {
    let a = angle(start, end) + (PI / 2.0 - bulge.atan() * 2.0);
    Ok(polar(start, a, signed_bulge_radius(start, end, bulge)?))
}

/// `bulge_to_arc` -> (center, start_angle, end_angle, radius)
pub fn bulge_to_arc(start: Point, end: Point, bulge: f64) -> Result<(Point, f64, f64, f64), ZeroDivision> {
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
    let x = chord / (2.0 * radius);
    let root = 1.0 - x * x;
    if root < 0.0 {
        return 0.0;
    }
    x / (1.0 + root.sqrt())
}

pub fn bulge_from_arc_angle(angle: f64) -> f64 {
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
        assert_eq!(bulge_radius((0.0, 0.0), (1.0, 0.0), 0.0), Err(ZeroDivision));
    }
}
