//! Remaining `ezdxf.math.curvetools` functions (Cython `Vec3` arithmetic).

use crate::bezier::Bezier;
use crate::linalg::cubic_equation;
use crate::Vec3;
use crate::constructions::GeoError;

#[derive(Debug, PartialEq, Eq)]
pub enum CurveError {
    ZeroDivision,
    Value,
}

pub fn quadratic_to_cubic_bezier(cp: [Vec3; 3]) -> [Vec3; 4] {
    let [start, control, end] = cp;
    let c1 = start.add((control - start).mul(2.0).div(3.0));
    let c2 = end.add((control - end).mul(2.0).div(3.0));
    [start, c1, c2, end]
}

pub fn have_bezier_curves_g1_continuity(b1: &[Vec3], b2: &[Vec3], g1_tol: f64) -> bool {
    let (e, s) = (b1[b1.len() - 1], b2[0]);
    if !e.isclose(s, 1e-9, 1e-12) {
        return false;
    }
    let tangent = |a: Vec3, b: Vec3| {
        let v = a - b;
        let m = v.magnitude();
        if m == 0.0 {
            None
        } else {
            Some(v.normalize(1.0))
        }
    };
    let (Some(te), Some(ts)) = (tangent(e, b1[b1.len() - 2]), tangent(b2[1], b2[0])) else {
        return false;
    };
    let d = te.dot(ts);
    crate::ocs::py_isclose(d, 1.0, g1_tol)
}

pub fn split_bezier(points: &[Vec3], t: f64) -> Result<(Vec<Vec3>, Vec<Vec3>), CurveError> {
    if points.len() < 2 || t < 0.0 || t > 1.0 {
        return Err(CurveError::Value);
    }
    let (mut left, mut right) = (vec![], vec![]);
    let mut cur = points.to_vec();
    loop {
        let n = cur.len() - 1;
        left.push(cur[0]);
        right.push(cur[n]);
        if n == 0 {
            break;
        }
        cur = (0..n).map(|i| cur[i].mul(1.0 - t).add(cur[i + 1].mul(t))).collect();
    }
    Ok((left, right))
}

pub fn quadratic_bezier_from_3p(p1: Vec3, p2: Vec3, p3: Vec3) -> Result<[Vec3; 3], CurveError> {
    let (s, b, e) = (p1, p2, p3);
    let d1 = (s - b).magnitude();
    let d2 = (e - b).magnitude();
    if d1 + d2 == 0.0 {
        return Err(CurveError::ZeroDivision);
    }
    let t = d1 / (d1 + d2);
    let mt = 1.0 - t;
    let mt2 = mt * mt;
    let u = mt2 / (t * t + mt2);
    let c = s.mul(u).add(e.mul(1.0 - u));
    let t2 = t * t;
    let ratio = ((t2 + mt2 - 1.0) / (t2 + mt2)).abs();
    if ratio == 0.0 {
        return Err(CurveError::ZeroDivision);
    }
    let a = b.add((b - c).div(ratio));
    Ok([s, a, e])
}

pub fn cubic_bezier_from_3p(p1: Vec3, p2: Vec3, p3: Vec3) -> Result<[Vec3; 4], CurveError> {
    quadratic_bezier_from_3p(p1, p2, p3).map(quadratic_to_cubic_bezier)
}

fn bezier4poly(a: f64, b: f64, c: f64, d: f64) -> [f64; 4] {
    let (a3, b3, c3) = (a * 3.0, b * 3.0, c * 3.0);
    [-a + b3 - c3 + d, a3 - b * 6.0 + c3, -a3 + b3, a]
}

pub fn intersection_ray_cubic_bezier_2d(p0: Vec3, p1: Vec3, cp: &[Vec3]) -> Result<Vec<(f64, f64)>, GeoError> {
    let a = p1.y - p0.y;
    let b = p0.x - p1.x;
    let c = p0.x * (p0.y - p1.y) + p0.y * (p1.x - p0.x);
    let bx = bezier4poly(cp[0].x, cp[1].x, cp[2].x, cp[3].x);
    let by = bezier4poly(cp[0].y, cp[1].y, cp[2].y, cp[3].y);
    let mut params: Vec<f64> = cubic_equation(
        a * bx[0] + b * by[0],
        a * bx[1] + b * by[1],
        a * bx[2] + b * by[2],
        a * bx[3] + b * by[3] + c,
    )?
    .into_iter()
    .filter(|v| (0.0..=1.0).contains(v))
    .collect();
    params.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let curve = Bezier::new(cp, 4).expect("cubic");
    Ok(params
        .into_iter()
        .map(|t| {
            let p = curve.point(t).expect("point");
            (p.x, p.y)
        })
        .collect())
}
