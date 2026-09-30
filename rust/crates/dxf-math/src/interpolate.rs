//! Port of the global B-spline interpolation path (`bspline.py` 624):
//! `unconstrained_global_bspline_interpolation`,
//! `global_bspline_interpolation_end_tangents`,
//! `global_bspline_interpolation_first_derivatives`,
//! `cad_fit_point_interpolation` and `global_bspline_interpolation`.
//!
//! The dense solve routes through the ported Gauss solver
//! (`linalg::gauss_matrix_solver`), NOT LAPACK: measured worst-case
//! divergence vs `numpy.linalg.solve` is ~1e-12 relative on
//! interpolation-sized systems, which upstream checks tolerate
//! (`isclose`/`pytest.approx`). Exact-equality parity tests must NOT
//! cover solved control points — only structure (counts, knots) and
//! geometric properties (fit-point residuals, endpoint interpolation).

use crate::bspline::{BSpline, Basis};
use crate::constructions::GeoError;
use crate::vec3::Vec3;

fn solve_points(rows: Vec<Vec<f64>>, fit: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
    // Oracle `_get_best_solver`: NumpySolver below 20 rows, else the
    // banded-LU path (m1/m2 detected with check_all=False). Mirror it:
    // small systems go through Gauss (bit-close to LAPACK at ~1e-12),
    // large ones through the ported banded LU.
    let rhs: Vec<Vec<f64>> = fit.iter().map(|v| vec![v.x, v.y, v.z]).collect();
    let sol = if rows.len() < 20 {
        crate::linalg::gauss_matrix_solver(&rows, &rhs)?
    } else {
        let (m1, m2) = crate::linalg::detect_banded_matrix(&rows, false);
        let cm = crate::linalg::compact_banded_matrix(&rows, m1, m2)?;
        let (upper, lower, index) = crate::linalg::lu_decompose_band(&cm, m1, m2)?;
        let cols = rhs.first().map_or(0, |r| r.len());
        let mut solved: Vec<Vec<f64>> = Vec::with_capacity(cols);
        for c in 0..cols {
            let col: Vec<f64> = rhs.iter().map(|r| r[c]).collect();
            solved.push(crate::linalg::solve_banded_vector(&col, &upper, &lower, &index, m1, m2)?);
        }
        let n = rows.len();
        (0..n).map(|r| solved.iter().map(|c| c[r]).collect()).collect()
    };
    Ok(sol.into_iter().map(|r| Vec3::from_xyz(r[0], r[1], r[2])).collect())
}

/// Mirrors `unconstrained_global_bspline_interpolation`.
pub fn unconstrained(
    fit: &[Vec3],
    degree: i64,
    t_vector: &[f64],
    knot_method: &str,
) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    let knots = crate::bspline::knots_from_parametrization(
        fit.len() as i64 - 1,
        degree,
        t_vector,
        knot_method,
        false,
    )?;
    let n = Basis::new(knots.clone(), degree + 1, fit.len() as i64, None)?;
    let rows: Vec<Vec<f64>> = t_vector.iter().map(|t| n.basis_vector(*t)).collect::<Result<_, _>>()?;
    Ok((solve_points(rows, fit)?, knots))
}

/// Mirrors `global_bspline_interpolation_end_tangents`.
#[allow(clippy::too_many_arguments)]
pub fn with_end_tangents(
    fit: &[Vec3],
    start_tangent: Vec3,
    end_tangent: Vec3,
    degree: i64,
    t_vector: &[f64],
    knot_method: &str,
) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    let n = fit.len() as i64 - 1;
    let p = degree;
    let mut method = knot_method.to_string();
    if degree > 3 {
        method = "natural".to_string();
    }
    let knots = crate::bspline::knots_from_parametrization(n + 2, p, t_vector, &method, true)?;
    let nbasis = Basis::new(knots.clone(), p + 1, n + 3, None)?;
    let mut rows: Vec<Vec<f64>> =
        t_vector.iter().map(|t| nbasis.basis_vector(*t)).collect::<Result<_, _>>()?;
    let spacing = vec![0.0; (n + 1).max(0) as usize];
    let mut r1 = vec![-1.0, 1.0];
    r1.extend(spacing.clone());
    rows.insert(1, r1);
    let mut r2 = spacing;
    r2.extend([-1.0, 1.0]);
    let insert_at = rows.len() - 1;
    rows.insert(insert_at, r2);
    let mut pts = fit.to_vec();
    // Oracle: `fit_points.insert` mutates the CALLER's list; here we own it.
    if p == 0 {
        return Err(GeoError::ZeroDivision);
    }
    let k1 = knots[py_idx(knots.len(), p + 1)?];
    pts.insert(1, start_tangent.mul(k1 / p as f64));
    let k2 = knots[py_idx(knots.len(), knots.len() as i64 - (p + 2))?];
    pts.insert(pts.len() - 1, end_tangent.mul((1.0 - k2) / p as f64));
    Ok((solve_points(rows, &pts)?, knots))
}

fn py_idx(len: usize, j: i64) -> Result<usize, GeoError> {
    if j < 0 {
        if len > 0 && j >= -(len as i64) {
            Ok((len as i64 + j) as usize)
        } else {
            Err(GeoError::Index)
        }
    } else if (j as usize) < len {
        Ok(j as usize)
    } else {
        Err(GeoError::Index)
    }
}

/// Mirrors `cad_fit_point_interpolation`.
pub fn cad_fit_points(fit: &[Vec3]) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    let t_vector = crate::parametrize::create_t_vector(fit, "chord")?;
    let n = fit.len() as i64 - 1;
    let p = 3i64;
    let knots =
        crate::bspline::knots_from_parametrization(n + 2, p, &t_vector, "natural", true)?;
    let nb = Basis::new(knots.clone(), p + 1, n + 3, None)?;
    let mut rows: Vec<Vec<f64>> =
        t_vector.iter().map(|t| nb.basis_vector(*t)).collect::<Result<_, _>>()?;
    // Oracle coefficient closures (Cython float ops, left to right).
    let up1 = knots[py_idx(knots.len(), p + 1)?];
    let up2 = knots[py_idx(knots.len(), p + 2)?];
    let f = p as f64 * (p as f64 - 1.0) / up1;
    let c1 = vec![f / up1, -f * (up1 + up2) / (up1 * up2), f / up2];
    let m = knots.len() as i64 - 1;
    let ump1 = knots[py_idx(knots.len(), m - p - 1)?];
    let ump2 = knots[py_idx(knots.len(), m - p - 2)?];
    let g = p as f64 * (p as f64 - 1.0) / (1.0 - ump1);
    let c2 = vec![
        g / (1.0 - ump2),
        -g * (2.0 - ump1 - ump2) / (1.0 - ump1) / (1.0 - ump2),
        g / (1.0 - ump1),
    ];
    let spacing = vec![0.0; n.max(0) as usize];
    let mut r1 = c1;
    r1.extend(spacing.clone());
    rows.insert(1, r1);
    let mut r2 = spacing;
    r2.extend(c2);
    let insert_at = rows.len() - 1;
    rows.insert(insert_at, r2);
    let mut pts = fit.to_vec();
    pts.insert(1, Vec3::new());
    pts.insert(pts.len() - 1, Vec3::new());
    Ok((solve_points(rows, &pts)?, knots))
}

/// Mirrors `global_bspline_interpolation_first_derivatives` (NURBS Book
/// 9.2.4): Q0/D0 rows, per-interior-t Qi/Di pairs, swapped Dn/Qn tail;
/// B built interleaved with the same swap; D0/Dn scaled by the knot
/// factors. `double_knots` for the knot vector.
pub fn with_first_derivatives(
    fit: &[Vec3],
    derivatives: &[Vec3],
    degree: i64,
    t_vector: &[f64],
) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    let p = degree;
    let n = fit.len() as i64 - 1;
    let knots = crate::bspline::double_knots(n, p, t_vector)?;
    let count = fit.len() as i64 * 2;
    let nb = Basis::new(knots.clone(), p + 1, count, None)?;
    let ncols = count as usize;
    let nbasis = |t: f64| -> Result<Vec<Vec<f64>>, GeoError> {
        let span = nb.find_span(t)?;
        let front = span - p;
        let back = count + p + 1 - span;
        Ok(nb
            .basis_funcs_derivatives(span, t, 1)?
            .into_iter()
            .map(|basis| {
                // Oracle: `[0.0] * front + basis + [0.0] * back` with
                // Python negative-repeat semantics (clamped to empty).
                let mut row = vec![0.0; front.max(0) as usize];
                row.extend(basis);
                row.extend(vec![0.0; back.max(0) as usize]);
                row
            })
            .collect())
    };
    let mut a = vec![{
        let mut r = vec![0.0; ncols];
        r[0] = 1.0;
        r
    }];
    {
        let mut r = vec![0.0; ncols];
        if ncols > 0 {
            r[0] = -1.0;
        }
        if ncols > 1 {
            r[1] = 1.0;
        }
        a.push(r);
    }
    for t in &t_vector[1..t_vector.len().saturating_sub(1)] {
        // Oracle: `A.extend([row[:ncols] for row in f])` — rows TRUNCATED
        // to ncols. The oracle pads NOTHING (front/back already include
        // the full width); truncation only cuts the over-long tail.
        for row in nbasis(*t)? {
            a.push(row.into_iter().take(ncols).collect());
        }
    }
    // NOTE: `take(ncols)` on a SHORT row would pad nothing (oracle keeps
    // it short and the assert below fires). Replicate: only truncate,
    // never extend.
    let _ = ncols;
    // Swapped tail: Dn then Qn (oracle appends Dn first).
    {
        let mut r = vec![0.0; ncols];
        if ncols >= 2 {
            r[ncols - 2] = -1.0;
            r[ncols - 1] = 1.0;
        }
        a.push(r);
    }
    {
        let mut r = vec![0.0; ncols];
        if ncols >= 1 {
            r[ncols - 1] = 1.0;
        }
        a.push(r);
    }
    // Oracle: inhomogeneous-matrix assert (AssertionError).
    if a.iter().any(|r| r.len() != ncols) {
        return Err(GeoError::Assertion);
    }
    // B interleaved Qi/Di with the same end swap; D0/Dn scaled.
    let mut b = vec![];
    for (q, d) in fit.iter().zip(derivatives.iter()) {
        b.push(*q);
        b.push(*d);
    }
    let len = b.len();
    if len >= 2 {
        b.swap(len - 1, len - 2);
    }
    // Oracle: `B[1] *= knots[p+1] / p`, `B[-2] *= (1-knots[-(p+2)]) / p`
    // (Cython `*=` is true multiply; bare `/` raises on zero).
    // Oracle: bare `/` raises ZeroDivisionError on p == 0.
    if p == 0 {
        return Err(GeoError::ZeroDivision);
    }
    let f1 = knots[py_idx(knots.len(), p + 1)?] / p as f64;
    let f2 = (1.0 - knots[py_idx(knots.len(), knots.len() as i64 - (p + 2))?]) / p as f64;
    if b.len() > 1 {
        b[1] = b[1].mul(f1);
    }
    if b.len() >= 2 {
        let li = b.len() - 2;
        b[li] = b[li].mul(f2);
    }
    let cps = solve_points(a, &b)?;
    Ok((cps, knots))
}

/// Mirrors `global_bspline_interpolation` (structure + solve).
pub fn global(
    fit: &[Vec3],
    degree: i64,
    tangents: Option<Vec<Vec3>>,
    method: &str,
) -> Result<BSpline, GeoError> {
    let mut count = fit.len() as i64;
    let order = degree + 1;
    // Oracle: `if tangents:` (truthiness — empty list does NOT add 2)
    // but `if tangents is not None:` (None-check) for the branches.
    let owned_tangents = tangents.clone();
    let has_tangents = owned_tangents.as_ref().map_or(false, |t| !t.is_empty());
    if has_tangents {
        count += 2;
    }
    if order > count && !has_tangents {
        return Err(GeoError::Value);
    }
    let t_vector = crate::parametrize::create_t_vector(fit, method)?;
    // Oracle: `"natural" if degree % 2 else "average"` — % is truthiness:
    // ODD degrees -> natural, EVEN degrees -> average.
    let knot_method = if degree % 2 != 0 { "natural" } else { "average" };
    let (cps, knots) = match owned_tangents {
        // Oracle: `if tangents is not None:` — None-check, so an empty
        // list takes this branch and raises on the length checks below.
        Some(tan) => {
            if tan.len() == 2 {
                with_end_tangents(fit, tan[0], tan[1], degree, &t_vector, knot_method)?
            } else if tan.len() == fit.len() {
                with_first_derivatives(fit, &tan, degree, &t_vector)?
            } else {
                return Err(GeoError::Value);
            }
        }
        None => unconstrained(fit, degree, &t_vector, knot_method)?,
    };
    BSpline::new(cps, order, Some(knots), None)
}
