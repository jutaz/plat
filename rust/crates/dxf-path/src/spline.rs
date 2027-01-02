//! `tools.add_spline` plus the `BSpline.bezier_decomposition` /
//! `cubic_bezier_approximation` pieces it needs (kept here, dxf-math untouched).

use crate::tools::add_bezier4p;
use crate::*;
use dxf_math::bspline::{subdivide_params, BSpline};
use dxf_math::parametrize::create_t_vector;
use dxf_math::Vec3;
use serde_json::Value;

fn wrap(len: usize, i: i64) -> Result<usize, PyErr> {
    let j = if i < 0 { i + len as i64 } else { i };
    if j < 0 || j >= len as i64 {
        return Err("IndexError");
    }
    Ok(j as usize)
}

fn knot_tolerance(knots: &[f64]) -> f64 {
    if knots.is_empty() {
        return 0.0;
    }
    (knots[knots.len() - 1] - knots[0]) * 1e-12
}

fn is_equal_knot(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

pub fn bezier_decomposition(s: &BSpline) -> Result<Vec<Vec<Vec3>>, PyErr> {
    if s.is_rational() {
        return Err("TypeError");
    }
    if !s.is_clamped() {
        return Err("TypeError");
    }
    let n = s.count() - 1;
    let p = s.degree();
    let knots = s.knot_list();
    let cps = s.control_points();
    let mut alphas = vec![0.0; knots.len()];
    let m = n + p + 1;
    let mut a = p;
    let mut b = p + 1;
    let mut bezier: Vec<Vec3> = cps[..((p + 1) as usize).min(cps.len())].to_vec();
    let mut out = vec![];
    let knot_tol = knot_tolerance(&knots);
    let ku = |i: i64| -> Result<f64, PyErr> { knots.get(wrap(knots.len(), i)?).copied().ok_or("IndexError") };

    while b < m {
        let mut next = vec![Vec3::new(); (p + 1) as usize];
        let i = b;
        while b < m && is_equal_knot(ku(b + 1)?, ku(b)?, knot_tol) {
            b += 1;
        }
        let mult = b - i + 1;
        if mult < p {
            let numer = ku(b)? - ku(a)?;
            let mut j = p;
            while j > mult {
                let d = ku(a + j)? - ku(a)?;
                if d == 0.0 {
                    return Err("ZeroDivisionError");
                }
                let ai = wrap(alphas.len(), j - mult - 1)?;
                alphas[ai] = numer / d;
                j -= 1;
            }
            let r = p - mult;
            for j in 1..=r {
                let save = r - j;
                let sidx = mult + j;
                let mut k = p;
                while k >= sidx {
                    let alpha = alphas[wrap(alphas.len(), k - sidx)?];
                    let (ik, ik1) = (wrap(bezier.len(), k)?, wrap(bezier.len(), k - 1)?);
                    let prev = bezier[ik1];
                    let cur = bezier[ik];
                    bezier[ik] = prev.add(cur.sub(prev).mul(alpha));
                    k -= 1;
                }
                if b < m {
                    let ns = wrap(next.len(), save)?;
                    next[ns] = bezier[wrap(bezier.len(), p)?];
                }
            }
        }
        out.push(bezier.clone());
        if b < m {
            for i in (p - mult)..=p {
                let ni = wrap(next.len(), i)?;
                next[ni] = cps[wrap(cps.len(), b - p + i)?];
            }
            a = b;
            b += 1;
            bezier = next;
        }
    }
    Ok(out)
}

pub fn cubic_bezier_approximation(s: &BSpline, level: i64) -> Result<Vec<Vec<Vec3>>, PyErr> {
    let mut params = create_t_vector(&s.control_points(), "chord").map_err(geo_err)?;
    if !params.is_empty() {
        let knots = s.knot_list();
        let order = s.order() as usize;
        let count = s.count() as usize;
        let (start_t, end_t) = (knots[order - 1], knots[count]);
        if start_t != 0.0 || end_t != 1.0 {
            let span = end_t - start_t;
            params = params.iter().map(|p| start_t + p * span).collect();
        }
        for _ in 0..(level - 1).max(0) {
            params = subdivide_params(&params).map_err(geo_err)?;
        }
    }
    let points: Vec<Vec3> = params.iter().map(|t| s.point(*t).map_err(geo_err)).collect::<Result<_, _>>()?;
    let curves = dxf_math::parametrize::cubic_bezier_curves(&points).map_err(geo_err)?;
    Ok(curves.iter().map(|c| c.control_points()).collect())
}

pub fn add_spline(path: &mut Path, spline: &BSpline, level: i64, reset: bool) -> Result<(), PyErr> {
    if path.len() == 0 && reset {
        path.set_start(spline.point(0.0).map_err(geo_err)?)?;
    }
    let curves = if spline.degree() == 3 && !spline.is_rational() && spline.is_clamped() {
        bezier_decomposition(spline)?
    } else {
        cubic_bezier_approximation(spline, level)?
    };
    add_bezier4p(path, &curves)?;
    Ok(())
}

pub fn spline_from_json(v: &Value) -> Result<BSpline, PyErr> {
    let cps: Result<Vec<Vec3>, PyErr> = v["cps"].as_array().expect("cps").iter().map(vec_from_json).collect();
    let cps = cps?;
    let fl = |k: &str| v[k].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap()).collect::<Vec<f64>>());
    BSpline::new(cps, v["order"].as_i64().expect("order"), fl("knots"), fl("weights")).map_err(geo_err)
}

pub fn run(fn_: &str, a: &[Value]) -> Option<Result<Value, PyErr>> {
    Some(match fn_ {
        "add_spline" => (|| {
            let mut p = path_from_json(&a[0])?;
            let s = spline_from_json(&a[1])?;
            add_spline(&mut p, &s, a[2].as_i64().unwrap(), a[3].as_bool().unwrap())?;
            Ok(path_to_json(&p))
        })(),
        "bezier_decomposition" => (|| {
            let s = spline_from_json(&a[0])?;
            Ok(Value::Array(
                bezier_decomposition(&s)?.iter().map(|c| Value::Array(c.iter().map(|v| vec_to_json(*v)).collect())).collect(),
            ))
        })(),
        "cubic_bezier_approximation" => (|| {
            let s = spline_from_json(&a[0])?;
            Ok(Value::Array(
                cubic_bezier_approximation(&s, a[1].as_i64().unwrap())?
                    .iter()
                    .map(|c| Value::Array(c.iter().map(|v| vec_to_json(*v)).collect()))
                    .collect(),
            ))
        })(),
        _ => return None,
    })
}
