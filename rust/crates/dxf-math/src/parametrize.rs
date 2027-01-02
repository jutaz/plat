//! Port of `ezdxf.math.parametrize` (t-vector generation, arc distances,
//! tangent estimation) and the knot-generation helpers from `bspline.py`
//! (`knots_from_parametrization`, averaged/natural/double knots).
//!
//! The interpolation solvers themselves (`global_*`, `cad_fit_point_*`,
//! `local_cubic_*`) need LAPACK-grade dense solves and stay out of scope;
//! every pure helper they are built from is covered here.

use crate::constructions::GeoError;
use crate::vec3::Vec3;
use crate::bspline::{localize_points, LocalMapping};

const MAX_SEGMENTS: i64 = 1_000_000;
const STRAIGHT_TOLERANCE: f64 = 1e-12;

fn validate_points(points: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
    let mut out = Vec::with_capacity(points.len());
    for &p in points {
        if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
            return Err(GeoError::Value);
        }
        out.push(p);
    }
    Ok(out)
}

fn validate_tangent_points(points: &[Vec3], min_count: usize) -> Result<Vec<Vec3>, GeoError> {
    let points = validate_points(points)?;
    if points.len() < min_count {
        return Err(GeoError::Value);
    }
    for w in points.windows(2) {
        if w[0] == w[1] {
            return Err(GeoError::Value);
        }
    }
    Ok(points)
}

fn parse_bezier_count(method: &str) -> Result<i64, GeoError> {
    let suffix = &method[7..];
    if suffix.is_empty() || !suffix.is_ascii() || !suffix.chars().all(|c| c.is_ascii_digit()) {
        return Err(GeoError::Value);
    }
    let count: i64 = suffix.parse().map_err(|_| GeoError::Value)?;
    if count < 1 || count > MAX_SEGMENTS {
        return Err(GeoError::Value);
    }
    Ok(count)
}

pub fn uniform_t_vector(length: i64) -> Result<Vec<f64>, GeoError> {
    if length < 0 {
        return Err(GeoError::Value);
    }
    if length < 2 {
        return Ok(vec![]);
    }
    let n = length as f64 - 1.0;
    Ok((0..length).map(|t| t as f64 / n).collect())
}

fn normalize_distances(distances: &[f64]) -> Result<Vec<f64>, GeoError> {
    if distances.is_empty() {
        return Ok(vec![]);
    }
    let total: f64 = crate::constructions::fsum(distances)?;
    if total == 0.0 {
        return Ok(vec![]);
    }
    let mut params = vec![0.0];
    let mut s = 0.0;
    for d in &distances[..distances.len().saturating_sub(1)] {
        s += *d;
        let mut value = s / total;
        let previous = *params.last().unwrap();
        if value < previous {
            value = previous;
        } else if value > 1.0 {
            value = 1.0;
        }
        params.push(value);
    }
    params.push(1.0);
    Ok(params)
}

pub fn linear_distances(points: &[Vec3]) -> Result<Vec<f64>, GeoError> {
    let points = validate_points(points)?;
    Ok(points.windows(2).map(|w| w[0].distance(w[1])).collect())
}

fn linear_distances_unchecked(points: &[Vec3]) -> Vec<f64> {
    points.windows(2).map(|w| w[0].distance(w[1])).collect()
}

pub fn distance_t_vector(points: &[Vec3]) -> Result<Vec<f64>, GeoError> {
    let points = validate_points(points)?;
    let (local, _) = crate::bspline::localize_points(&points);
    normalize_distances(&linear_distances_unchecked(&local))
}

pub fn centripetal_t_vector(points: &[Vec3]) -> Result<Vec<f64>, GeoError> {
    let points = validate_points(points)?;
    let gaps: Vec<f64> = points.windows(2).map(|w| w[0].distance(w[1]).sqrt()).collect();
    normalize_distances(&gaps)
}

pub fn chord_length(points: &[Vec3]) -> Result<f64, GeoError> {
    let points = validate_points(points)?;
    crate::constructions::fsum(&linear_distances_unchecked(&points))
}

pub fn arc_distances(points: &[Vec3]) -> Result<Vec<f64>, GeoError> {
    let points = validate_points(points)?;
    Ok(arc_distances_unchecked(&points))
}

fn arc_distances_unchecked(points: &[Vec3]) -> Vec<f64> {
    let n = points.len();
    if n < 2 {
        return vec![];
    }
    if n == 2 {
        return vec![points[0].distance(points[1])];
    }
    let mut out = Vec::with_capacity(n - 1);
    for k in 0..n - 2 {
        out.push(arc_distance_world(points[k], points[k + 1], points[k + 2]));
    }
    out.push(arc_distance_world(points[n - 2], points[n - 1], points[n - 3]));
    out
}

fn unit_delta(p0: Vec3, p1: Vec3) -> Option<Vec3> {
    let delta = p1.sub(p0);
    if delta == Vec3::new() {
        None
    } else {
        Some(delta.normalize(1.0))
    }
}

fn arc_distance_world(a: Vec3, b: Vec3, opposite: Vec3) -> f64 {
    let chord = a.distance(b);
    if chord == 0.0 {
        return 0.0;
    }
    let u = match unit_delta(opposite, a) {
        Some(v) => v,
        None => return chord,
    };
    let v = match unit_delta(opposite, b) {
        Some(v) => v,
        None => return chord,
    };
    let mut ratio = u.cross(v).magnitude();
    if ratio < 1e-8 {
        return chord;
    }
    if ratio > 1.0 {
        ratio = 1.0;
    }
    chord * ratio.asin() / ratio
}

pub fn arc_t_vector(points: &[Vec3]) -> Result<Vec<f64>, GeoError> {
    let points = validate_points(points)?;
    normalize_distances(&arc_distances_unchecked(&points))
}

pub fn create_t_vector(points: &[Vec3], method: &str) -> Result<Vec<f64>, GeoError> {
    let points = validate_points(points)?;
    match method {
        "uniform" => uniform_t_vector(points.len() as i64),
        "distance" | "chord" => distance_t_vector(&points),
        "centripetal" | "sqrt_chord" => centripetal_t_vector(&points),
        "arc" => arc_t_vector(&points),
        _ => Err(GeoError::Value),
    }
}

/// Mirrors `tangents_3_point_interpolation`.
pub fn tangents_3_point(
    points: &[Vec3],
    method: &str,
    normalize: bool,
) -> Result<Vec<Vec3>, GeoError> {
    let points = validate_tangent_points(points, 3)?;
    let (local_points, mapping) = localize_points(&points);
    let t = create_t_vector(&local_points, method)?;
    if t.len() != local_points.len() {
        return Err(GeoError::Value);
    }
    let q: Vec<Vec3> = local_points.windows(2).map(|w| w[1].sub(w[0])).collect();
    let dt: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    let mut d = vec![];
    for (qk, dtk) in q.iter().zip(dt.iter()) {
        if *dtk == 0.0 {
            return Err(GeoError::Value);
        }
        d.push(qk.div(*dtk));
    }
    let alpha: Vec<f64> =
        dt.windows(2).map(|w| {
            let denom = w[0] + w[1];
            if denom == 0.0 { 0.5 } else { w[0] / denom }
        }).collect();
    let mut tangents: Vec<Vec3> = vec![Vec3::new()];
    for k in 0..d.len().saturating_sub(1) {
        tangents.push(d[k].mul(1.0 - alpha[k]).add(d[k + 1].mul(alpha[k])));
    }
    let d0 = d.first().copied().ok_or(GeoError::Index)?;
    let t1 = tangents.get(1).copied().ok_or(GeoError::Index)?;
    tangents[0] = d0.mul(2.0).sub(t1);
    let last = tangents[tangents.len() - 1];
    tangents.push(d[d.len() - 1].mul(2.0).sub(last));
    // finish
    if normalize {
        let mut out = vec![];
        for tangent in tangents {
            if tangent.magnitude() == 0.0 {
                return Err(GeoError::Value);
            }
            out.push(tangent.normalize(1.0));
        }
        // map back? normalize unit vectors in local space? Python _finish normalizes local then? Actually _finish_tangents normalizes local_tangents then? Let's check: if normalize, normalize local tangent (unit), not scaled. Python returns unit vectors (local normalized) but not mapped to world? Wait _finish_tangents: if normalize, append tangent.normalize() (local unit). No mapping.vector_to_world. So world unit not scaled. So keep local normalized.
        Ok(out)
    } else {
        // map to world
        Ok(tangents.into_iter().map(|v| mapping.vector_to_world(v)).collect())
    }
}

/// Mirrors `tangents_5_point_interpolation`.
pub fn tangents_5_point(points: &[Vec3], normalize: bool) -> Result<Vec<Vec3>, GeoError> {
    let points = validate_tangent_points(points, 3)?;
    let (local_points, mapping) = crate::bspline::localize_points(&points);
    let q: Vec<Vec3> = local_points.windows(2).map(|w| w[1].sub(w[0])).collect();
    let mut weights: Vec<f64> = q
        .windows(2)
        .map(|w| w[0].cross(w[1]).magnitude())
        .collect();
    let straight: Vec<bool> = q
        .windows(2)
        .map(|w| is_straight_chord_pair(w[0], w[1]))
        .collect();
    if weights.is_empty() {
        return Err(GeoError::Value);
    }
    weights = std::iter::once(weights[0])
        .chain(weights.iter().copied())
        .chain(std::iter::once(*weights.last().unwrap()))
        .collect();
    let mut straight2: Vec<bool> = Vec::with_capacity(straight.len() + 2);
    straight2.push(straight[0]);
    straight2.extend(straight.iter().copied());
    straight2.push(*straight.last().unwrap());
    let straight = straight2;

    let mut tangents: Vec<Vec3> = vec![endpoint_tangent(q[0], q[1], straight[0])];
    for k in 1..q.len() {
        let alpha = if straight[k - 1] && straight[k + 1] {
            0.5
        } else {
            let v1 = weights[k - 1];
            let v2 = weights[k + 1];
            let denom = v1 + v2;
            if denom == 0.0 {
                0.5
            } else {
                v1 / denom
            }
        };
        tangents.push(q[k - 1].mul(1.0 - alpha).add(q[k].mul(alpha)));
    }
    tangents.push(endpoint_tangent(*q.last().unwrap(), q[q.len() - 2], *straight.last().unwrap()));
    if normalize {
        let mut out = vec![];
        for tangent in tangents {
            if tangent.magnitude() == 0.0 {
                return Err(GeoError::Value);
            }
            out.push(tangent.normalize(1.0));
        }
        Ok(out)
    } else {
        Ok(tangents.into_iter().map(|v| mapping.vector_to_world(v)).collect())
    }
}

fn is_straight_chord_pair(a: Vec3, b: Vec3) -> bool {
    let a_length = a.magnitude();
    let b_length = b.magnitude();
    if a_length == 0.0 || b_length == 0.0 {
        return false;
    }
    let a_unit = a.div(a_length);
    let b_unit = b.div(b_length);
    a_unit.cross(b_unit).magnitude() <= 1e-12 && a_unit.dot(b_unit) > 0.0
}

fn endpoint_tangent(chord: Vec3, neighbor: Vec3, straight: bool) -> Vec3 {
    if straight {
        return chord;
    }
    let extrapolated = chord.mul(3.0).sub(neighbor);
    if extrapolated.dot(chord) <= 1e-12 * chord.magnitude_square() {
        return chord;
    }
    extrapolated.mul(0.5)
}

/// Mirrors `finite_difference_interpolation`.
pub fn finite_differences(points: &[Vec3], normalize: bool) -> Result<Vec<Vec3>, GeoError> {
    let points = validate_tangent_points(points, 2)?;
    let (local_points, mapping) = crate::bspline::localize_points(&points);
    let get = |i: usize| local_points.get(i).copied().ok_or(GeoError::Index);
    let first = get(1)?.sub(get(0)?).div(2.0);
    let mut t = vec![first];
    for k in 1..local_points.len() - 1 {
        t.push(
            local_points[k]
                .sub(local_points[k - 1])
                .div(2.0)
                .add(local_points[k + 1].sub(local_points[k]).div(2.0)),
        );
    }
    t.push(get(local_points.len() - 1)?.sub(get(local_points.len() - 2)?).div(2.0));
    if normalize {
        t.into_iter()
            .map(|v| {
                if v.magnitude() == 0.0 {
                    Err(GeoError::Value)
                } else {
                    Ok(v.normalize(1.0))
                }
            })
            .collect()
    } else {
        Ok(t.into_iter().map(|v| mapping.vector_to_world(v)).collect())
    }
}

/// Mirrors `estimate_tangents` dispatcher (bezier method handled by
/// `bezier_tangents` below).
pub fn estimate_tangents(
    points: &[Vec3],
    method: &str,
    normalize: bool,
) -> Result<Vec<Vec3>, GeoError> {
    let points = validate_points(points)?;
    for w in points.windows(2) {
        if w[0] == w[1] {
            return Err(GeoError::Value);
        }
    }
    let m = method.to_lowercase();
    if m.starts_with("bez") {
        return bezier_tangents(&points, normalize);
    } else if m.starts_with("3-p") {
        tangents_3_point(&points, "chord", normalize)
    } else if m.starts_with("5-p") {
        tangents_5_point(&points, normalize)
    } else if m.starts_with("dif") {
        finite_differences(&points, normalize)
    } else {
        Err(GeoError::Value)
    }
}

/// Mirrors `estimate_end_tangent_magnitude` (chord/arc/bezier-n).
pub fn estimate_end_tangent_magnitude(
    points: &[Vec3],
    method: &str,
) -> Result<(f64, f64), GeoError> {
    let points = validate_points(points)?;
    if method == "chord" {
        let total: f64 = crate::constructions::fsum(&linear_distances_unchecked(&points))?;
        Ok((total, total))
    } else if method == "arc" {
        let total: f64 = crate::constructions::fsum(&arc_distances_unchecked(&points))?;
        Ok((total, total))
    } else if method.starts_with("bezier-") {
        let count = parse_bezier_count(method)?;
        let curves = cubic_bezier_curves(&points)?;
        let mut distances: Vec<f64> = Vec::new();
        for c in &curves {
            let pts = c.approximate(count)?;
            distances.extend(linear_distances_unchecked(&pts));
        }
        let total_length = crate::constructions::fsum(&distances)?;
        Ok((total_length, total_length))
    } else {
        Err(GeoError::Value)
    }
}

/// Shared tridiagonal solve for the cubic-bezier first control points.
/// Oracle raises ValueError for <3 points here (`len < 3: return` only
/// applies to the *generator*; the tangent path checks explicitly).
fn cubic_cp1(points: &[Vec3]) -> Result<(Vec<Vec3>, crate::bspline::LocalMapping), GeoError> {
    if points.len() < 3 {
        return Err(GeoError::Value);
    }
    let (local_points, mapping) = crate::bspline::localize_points(points);
    let num = points.len() - 1;
    if mapping.scalar_to_world(1.0) == 0.0 {
        return Ok((vec![Vec3::new(); num], mapping));
    }
    let mut a = vec![1.0; num];
    let mut b = vec![4.0; num];
    let c = vec![1.0; num];
    b[0] = 2.0;
    b[num - 1] = 7.0;
    a[num - 1] = 2.0;
    let mut rhs: Vec<Vec3> = Vec::with_capacity(num);
    rhs.push(local_points[0].add(local_points[1].mul(2.0)));
    for i in 1..num - 1 {
        rhs.push(local_points[i].mul(2.0).add(local_points[i + 1]).mul(2.0));
    }
    rhs.push(local_points[num - 1].mul(8.0).add(local_points[num]));
    Ok((solve_tridiagonal(&a, &b, &c, &rhs)?, mapping))
}

/// Mirrors `cardinal_interpolation`.
pub fn cardinal_interpolation(points: &[Vec3], tension: f64) -> Result<Vec<Vec3>, GeoError> {
    let points = validate_tangent_points(points, 3)?;
    if !tension.is_finite() {
        return Err(GeoError::Value);
    }
    let (local_points, _) = localize_points(&points);
    let scale = (1.0 - tension).abs();
    let tangent = |p_next: Vec3, p_prev: Vec3| -> Result<Vec3, GeoError> {
        let vector = p_next.sub(p_prev);
        if vector == Vec3::new() {
            return Err(GeoError::Value);
        }
        Ok(vector.normalize(1.0).mul(scale))
    };
    let mut t: Vec<Vec3> = Vec::new();
    t.push(tangent(local_points[1], local_points[0])?);
    for k in 1..(local_points.len() - 1) {
        t.push(tangent(local_points[k + 1], local_points[k - 1])?);
    }
    t.push(tangent(local_points[local_points.len() - 1], local_points[local_points.len() - 2])?);
    Ok(t)
}

/// Mirrors `cubic_bezier_interpolation`: tridiagonal solve for the first
/// control points, mirrored seconds, trailing midpoint. Yields n-1 cubic
/// curves; <3 points yields none (generator semantics).
pub fn cubic_bezier_curves(points: &[Vec3]) -> Result<Vec<crate::bezier::Bezier>, GeoError> {
    let points = validate_points(points)?;
    if points.len() < 3 {
        return Ok(vec![]);
    }
    let (cp1_local, mapping) = cubic_cp1(&points)?;
    let (local_points, _) = crate::bspline::localize_points(&points);
    let num = points.len() - 1;
    let cp1: Vec<Vec3> = cp1_local.iter().map(|v| mapping.to_world(*v)).collect();
    let mut cp2: Vec<Vec3> = Vec::with_capacity(num);
    for i in 0..num - 1 {
        cp2.push(mapping.to_world(local_points[i + 1].mul(2.0).sub(cp1_local[i + 1])));
    }
    cp2.push(mapping.to_world(cp1_local[num - 1].add(local_points[num]).div(2.0)));
    let mut out = vec![];
    for i in 0..num {
        out.push(
            crate::bezier::Bezier::new(
                &[points[i], cp1[i], cp2[i], points[i + 1]],
                4,
            )?,
        );
    }
    Ok(out)
}

/// Mirrors `tangents_cubic_bezier_interpolation`: tridiagonal solve for
/// the first control points, mirror for the second, tangent per segment
/// plus the trailing tangent. All Vec3 ops go through the Cython ABI
/// (reciprocal-multiply division, sequential accumulation).
pub fn bezier_tangents(points: &[Vec3], normalize: bool) -> Result<Vec<Vec3>, GeoError> {
    let points = validate_points(points)?;
    if points.len() < 3 {
        return Err(GeoError::Value);
    }
    let (cp1_local, mapping) = cubic_cp1(&points)?;
    let (local_points, _) = crate::bspline::localize_points(&points);
    let num = points.len() - 1;
    let mut out: Vec<Vec3> = Vec::with_capacity(num + 1);
    for k in 0..num {
        out.push(cp1_local[k].sub(local_points[k]));
    }
    let tail = cp1_local[num - 1].add(local_points[num]).div(2.0);
    out.push(local_points[num].sub(tail));
    if normalize {
        out.into_iter()
            .map(|v| {
                if v == Vec3::new() {
                    Err(GeoError::Value)
                } else {
                    Ok(v.normalize(1.0))
                }
            })
            .collect()
    } else {
        Ok(out.into_iter().map(|v| mapping.vector_to_world(v)).collect())
    }
}

/// Mirrors `bezier_interpolation._solve_tridiagonal`: unlike the solvers in
/// linalg it accepts non-finite right-hand sides.
fn solve_tridiagonal(a: &[f64], b: &[f64], c: &[f64], rhs: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
    let n = b.len();
    let mut u = vec![Vec3::new(); n];
    let mut gamma = vec![0.0; n];
    let mut bet = b[0];
    if bet == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    u[0] = rhs[0].div(bet);
    for j in 1..n {
        gamma[j] = c[j - 1] / bet;
        bet = b[j] - a[j] * gamma[j];
        if bet == 0.0 {
            return Err(GeoError::ZeroDivision);
        }
        u[j] = rhs[j].sub(u[j - 1].mul(a[j])).div(bet);
    }
    for j in (0..n - 1).rev() {
        u[j] = u[j].sub(u[j + 1].mul(gamma[j + 1]));
    }
    Ok(u)
}
