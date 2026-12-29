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

pub fn uniform_t_vector(length: i64) -> Result<Vec<f64>, GeoError> {
    // Oracle: `n = float(length - 1)` raises ZeroDivisionError for length 1.
    let n = length as f64 - 1.0;
    if n == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    Ok((0..length.max(0)).map(|t| t as f64 / n).collect())
}

fn normalize_distances(distances: &[f64]) -> Vec<f64> {
    // Oracle: `sum()` then `s / total`; empty total -> [] (no error).
    let total: f64 = crate::constructions::py_sum(distances);
    if total.abs() <= 1e-12 {
        return vec![];
    }
    let mut params = vec![0.0];
    let mut s = 0.0;
    for d in &distances[..distances.len().saturating_sub(1)] {
        s += d;
        params.push(s / total);
    }
    params.push(1.0);
    params
}

pub fn linear_distances(points: &[Vec3]) -> Vec<f64> {
    points.windows(2).map(|w| w[0].distance(w[1])).collect()
}

pub fn distance_t_vector(points: &[Vec3]) -> Vec<f64> {
    normalize_distances(&linear_distances(points))
}

pub fn centripetal_t_vector(points: &[Vec3]) -> Vec<f64> {
    // Oracle: `math.sqrt(d)` per gap (C sqrt, correctly rounded).
    let gaps: Vec<f64> = points.windows(2).map(|w| w[0].distance(w[1]).sqrt()).collect();
    normalize_distances(&gaps)
}

pub fn chord_length(points: &[Vec3]) -> f64 {
    crate::constructions::py_sum(&linear_distances(points))
}

/// Mirrors `circle_radius_3p` failure mode: ZeroDivisionError for
/// degenerate triples (the construct2d port already raises MathError;
/// this returns None so callers can substitute 0.0 like the oracle).
fn radius_or_zero(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    match crate::construct2d::circle_radius_3p(a, b, c) {
        Ok(r) => r,
        Err(_) => 0.0,
    }
}

pub fn arc_distances(points: &[Vec3]) -> Vec<f64> {
    if points.len() < 3 {
        return vec![];
    }
    let mut r: Vec<f64> = (0..points.len() - 2)
        .map(|i| radius_or_zero(points[i], points[i + 1], points[i + 2]))
        .collect();
    if r.is_empty() {
        return vec![];
    }
    r.push(*r.last().unwrap());
    let mut out = vec![];
    for k in 0..points.len() - 1 {
        let distance = points[k + 1].sub(points[k]).magnitude();
        let rk = r[k];
        // Oracle: `math.isclose(rk, 0)` with DEFAULT tolerances.
        if crate::ocs::py_isclose(rk, 0.0, 0.0) {
            out.push(distance);
        } else {
            // Oracle: `asin(d / 2 / rk) * 2 * rk`, left to right.
            out.push((distance / 2.0 / rk).asin() * 2.0 * rk);
        }
    }
    out
}

pub fn arc_t_vector(points: &[Vec3]) -> Vec<f64> {
    normalize_distances(&arc_distances(points))
}

pub fn create_t_vector(points: &[Vec3], method: &str) -> Result<Vec<f64>, GeoError> {
    match method {
        "uniform" => uniform_t_vector(points.len() as i64),
        "distance" | "chord" => Ok(distance_t_vector(points)),
        "centripetal" | "sqrt_chord" => Ok(centripetal_t_vector(points)),
        "arc" => Ok(arc_t_vector(points)),
        _ => Err(GeoError::Value),
    }
}

fn delta_q(points: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
    // Oracle `_delta_q` with negative-index wrapping; short inputs raise
    // IndexError through bare indexing (q[1], q[2], q[n-1], ...).
    let n = points.len();
    let get = |v: &[Vec3], i: usize| v.get(i).copied().ok_or(GeoError::Index);
    let mut q = vec![Vec3::new()];
    for k in 0..n.saturating_sub(1) {
        q.push(points[k + 1].sub(points[k]));
    }
    // q[0] = 2*q[1] - q[2]; append q[n], q[n+1], q[-1] equivalents.
    // Oracle: bare `q[2]` (IndexError on short input, NOT clamped).
    let q1 = get(&q, 1)?;
    let q2 = get(&q, 2)?;
    q[0] = q1.mul(2.0).sub(q2);
    let qn1 = get(&q, n.checked_sub(1).ok_or(GeoError::Index)?)?;
    let qn2 = get(&q, n.checked_sub(2).ok_or(GeoError::Index)?)?;
    q.push(qn1.mul(2.0).sub(qn2));
    let qn = get(&q, n)?;
    q.push(qn.mul(2.0).sub(get(&q, n - 1)?));
    let q0 = q[0];
    q.push(q0.mul(2.0).sub(q1));
    Ok(q)
}

/// Mirrors `tangents_3_point_interpolation`.
pub fn tangents_3_point(
    points: &[Vec3],
    method: &str,
    normalize: bool,
) -> Result<Vec<Vec3>, GeoError> {
    // validate count >=3 and distinct consecutive
    if points.len() < 3 {
        return Err(GeoError::Value);
    }
    for w in points.windows(2) {
        if w[0] == w[1] {
            return Err(GeoError::Value);
        }
    }
    let (local_points, mapping) = localize_points(points);
    let t = create_t_vector(&local_points, method)?;
    if t.len() != local_points.len() {
        return Err(GeoError::Value);
    }
    let q: Vec<Vec3> = local_points.windows(2).map(|w| w[1].sub(w[0])).collect();
    let dt: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    let mut d = vec![];
    for (qk, dtk) in q.iter().zip(dt.iter()) {
        if *dtk == 0.0 {
            return Err(GeoError::ZeroDivision);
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
                return Err(GeoError::ZeroDivision);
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
    let n = points.len();
    let q = delta_q(points)?;
    // Oracle: `q[k-1]`, `q[k]`, `q[k+1]`, `q[k+2]` with negative wrap.
    let at = |i: i64| -> Vec3 {
        let len = q.len() as i64;
        let mut j = i % len;
        if j < 0 {
            j += len;
        }
        q[j as usize]
    };
    let mut alpha = vec![];
    for k in 0..n {
        let v1 = at(k as i64 - 1).cross(at(k as i64)).magnitude();
        let v2 = at(k as i64 + 1).cross(at(k as i64 + 2)).magnitude();
        // Oracle: float division raises on v1+v2 == 0.
        if v1 + v2 == 0.0 {
            return Err(GeoError::ZeroDivision);
        }
        alpha.push(v1 / (v1 + v2));
    }
    let mut tangents = vec![];
    for k in 0..n {
        tangents.push(at(k as i64).mul(1.0 - alpha[k]).add(at(k as i64 + 1).mul(alpha[k])));
    }
    if normalize {
        tangents
            .into_iter()
            .map(|v| {
                if v.magnitude() == 0.0 {
                    Err(GeoError::ZeroDivision)
                } else {
                    Ok(v.normalize(1.0))
                }
            })
            .collect()
    } else {
        Ok(tangents)
    }
}

/// Mirrors `finite_difference_interpolation`.
pub fn finite_differences(points: &[Vec3], normalize: bool) -> Result<Vec<Vec3>, GeoError> {
    // Oracle: bare `p[1]`/`p[-1]` indexing — short inputs raise IndexError.
    let get = |i: usize| points.get(i).copied().ok_or(GeoError::Index);
    let first = get(1)?.sub(get(0)?).div_exact(2.0);
    let mut t = vec![first];
    for k in 1..points.len() - 1 {
        t.push(
            points[k]
                .sub(points[k - 1])
                .div_exact(2.0)
                .add(points[k + 1].sub(points[k]).div_exact(2.0)),
        );
    }
    t.push(get(points.len() - 1)?.sub(get(points.len() - 2)?).div_exact(2.0));
    if normalize {
        t.into_iter()
            .map(|v| {
                if v.magnitude() == 0.0 {
                    Err(GeoError::ZeroDivision)
                } else {
                    Ok(v.normalize(1.0))
                }
            })
            .collect()
    } else {
        Ok(t)
    }
}

/// Mirrors `estimate_tangents` dispatcher (bezier method handled by
/// `bezier_tangents` below).
pub fn estimate_tangents(
    points: &[Vec3],
    method: &str,
    normalize: bool,
) -> Result<Vec<Vec3>, GeoError> {
    let m = method.to_lowercase();
    if m.starts_with("bez") {
        return bezier_tangents(points, normalize);
    } else if m.starts_with("3-p") {
        tangents_3_point(points, "chord", normalize)
    } else if m.starts_with("5-p") {
        tangents_5_point(points, normalize)
    } else if m.starts_with("dif") {
        finite_differences(points, normalize)
    } else {
        Err(GeoError::Value)
    }
}

/// Mirrors `estimate_end_tangent_magnitude` (chord/arc/bezier-n).
pub fn estimate_end_tangent_magnitude(
    points: &[Vec3],
    method: &str,
) -> Result<(f64, f64), GeoError> {
    if method == "chord" {
        let total: f64 = crate::constructions::py_sum(&linear_distances(points));
        Ok((total, total))
    } else if method == "arc" {
        let total: f64 = crate::constructions::py_sum(&arc_distances(points));
        Ok((total, total))
    } else if method.starts_with("bezier-") {
        // Oracle: `count = int(method[7:])` (ValueError on garbage),
        // then `sum(linear_distances(curve.approximate(count)))` per
        // interpolated cubic curve, accumulated with `+=`.
        let count: i64 = method[7..].parse().map_err(|_| GeoError::Value)?;
        let curves = cubic_bezier_curves(points)?;
        let mut s = 0.0;
        for c in &curves {
            let pts = c.approximate(count)?;
            s += crate::constructions::py_sum(&linear_distances(&pts));
        }
        Ok((s, s))
    } else {
        Err(GeoError::Value)
    }
}

/// Shared tridiagonal solve for the cubic-bezier first control points.
/// Oracle raises ValueError for <3 points here (`len < 3: return` only
/// applies to the *generator*; the tangent path checks explicitly).
fn cubic_cp1(points: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
    if points.len() < 3 {
        return Err(GeoError::Value);
    }
    let num = points.len() - 1;
    let mut a = vec![1.0; num];
    let mut b = vec![4.0; num];
    let mut c = vec![1.0; num];
    b[0] = 2.0;
    b[num - 1] = 7.0;
    a[num - 1] = 2.0;
    let mut rhs: Vec<Vec3> = Vec::with_capacity(num);
    rhs.push(points[0].add(points[1].mul(2.0)));
    for i in 1..num - 1 {
        rhs.push(points[i].mul(2.0).add(points[i + 1]).mul(2.0));
    }
    rhs.push(points[num - 1].mul(8.0).add(points[num]));
    let sol = crate::linalg::tridiagonal_matrix_solver(&a, &b, &c, &rhs_as_rows(&rhs))?;
    Ok(sol.into_iter().map(|r| Vec3::from_xyz(r[0], r[1], r[2])).collect())
}

/// Mirrors `cubic_bezier_interpolation`: tridiagonal solve for the first
/// control points, mirrored seconds, trailing midpoint. Yields n-1 cubic
/// curves; <3 points yields none (generator semantics).
pub fn cubic_bezier_curves(points: &[Vec3]) -> Result<Vec<crate::bezier::Bezier>, GeoError> {
    if points.len() < 3 {
        return Ok(vec![]);
    }
    let num = points.len() - 1;
    let cp1 = cubic_cp1(points)?;
    let mut cp2: Vec<Vec3> = Vec::with_capacity(num);
    for (p, cp) in points[1..].iter().zip(cp1[1..].iter()) {
        cp2.push(p.mul(2.0).sub(*cp));
    }
    cp2.push(cp1[num - 1].add(points[num]).div_exact(2.0));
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
    // Shared solve with `cubic_bezier_curves` (same diagonals, same RHS).
    // Oracle raises ValueError for <3 points (explicit check).
    if points.len() < 3 {
        return Err(GeoError::Value);
    }
    let cp1 = cubic_cp1(points)?;
    let num = points.len() - 1;
    // tangents[k] = cp1[k] - pnts[k] for k in 0..num.
    let mut out = vec![];
    for k in 0..num {
        out.push(cp1[k].sub(points[k]));
    }
    // last: last_points[3] - last_points[2] = pnts[n] - cp2[n-1],
    // cp2[n-1] = (cp1[n-1] + pnts[n]) / 2 (trailing midpoint, true div).
    let tail = cp1[num - 1].add(points[num]).div_exact(2.0);
    out.push(points[num].sub(tail));
    if normalize {
        out.into_iter()
            .map(|v| {
                if v.magnitude() == 0.0 {
                    Err(GeoError::ZeroDivision)
                } else {
                    Ok(v.normalize(1.0))
                }
            })
            .collect()
    } else {
        Ok(out)
    }
}

/// Helper: Vec3 rows as plain row lists for the tridiagonal solver.
fn rhs_as_rows(rhs: &[Vec3]) -> Vec<Vec<f64>> {
    rhs.iter().map(|v| vec![v.x, v.y, v.z]).collect()
}
