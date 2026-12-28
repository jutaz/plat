//! Port of knot-vector helpers (`bspline.py`), `Basis`/`Evaluator`
//! (`_bspline.py`) and `bspline_basis` / `bspline_basis_vector`.
//!
//! Sequence indexing mirrors Python exactly (negative indices wrap within
//! `-len`, out-of-range raises `IndexError`) via [`py_idx`]. Only valid
//! bases (`count >= 1`, `order >= 1`, consistent lengths) are exercised by
//! the upstream surface; degenerate-but-constructible objects may diverge.

use crate::constructions::GeoError;
use crate::vec3::Vec3;
use std::collections::HashMap;

/// Python sequence-index semantics for a length-`len` sequence.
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

/// Exact iterative binomial coefficient as float (the oracle divides exact
/// ints, so the float of the exact integer is bit-identical).
fn binom_float(k: usize, i: usize) -> f64 {
    let (mut r, k2) = (1u128, i.min(k.saturating_sub(i)));
    for j in 1..=k2 {
        r = r * (k - k2 + j) as u128 / j as u128;
    }
    r as f64
}

struct LocalMapping {
    origin: Vec3,
    scale: f64,
}

impl LocalMapping {
    fn to_world(&self, point: Vec3) -> Vec3 {
        self.origin.add(point.mul(self.scale))
    }

    fn vector_to_world(&self, vector: Vec3) -> Vec3 {
        vector.mul(self.scale)
    }

    fn point_to_local(&self, point: Vec3) -> Vec3 {
        let mut result = point.sub(self.origin);
        if self.scale != 0.0 {
            result = Vec3::from_xyz(
                result.x / self.scale,
                result.y / self.scale,
                result.z / self.scale,
            );
        }
        result
    }

    fn vector_to_local(&self, vector: Vec3) -> Vec3 {
        if self.scale != 0.0 {
            Vec3::from_xyz(vector.x / self.scale, vector.y / self.scale, vector.z / self.scale)
        } else {
            vector
        }
    }
}

fn localize_points(points: &[Vec3]) -> (Vec<Vec3>, LocalMapping) {
    if points.is_empty() {
        return (vec![], LocalMapping { origin: Vec3::new(), scale: 0.0 });
    }
    let origin = points[0];
    let local: Vec<Vec3> = points.iter().map(|p| p.sub(origin)).collect();
    let mut scale = 0.0_f64;
    for point in &local {
        scale = scale.max(point.x.abs()).max(point.y.abs()).max(point.z.abs());
    }
    if scale == 0.0 {
        return (
            vec![Vec3::new(); points.len()],
            LocalMapping { origin, scale: 0.0 },
        );
    }
    let local = local
        .into_iter()
        .map(|p| Vec3::from_xyz(p.x / scale, p.y / scale, p.z / scale))
        .collect();
    (local, LocalMapping { origin, scale })
}

/// Mirrors `DXFValueError` as an error name; it subclasses `ValueError`.
pub fn required_knot_values(count: i64, order: i64) -> Result<i64, GeoError> {
    let (k, n) = (order, count - 1);
    let p = k - 1;
    if !(2 <= k && k <= n + 1) {
        return Err(GeoError::DxfValue);
    }
    Ok(n + p + 2)
}

pub fn uniform_knot_vector(count: i64, order: i64, normalize: bool) -> Result<Vec<f64>, GeoError> {
    if count < 1 {
        return Err(GeoError::Value);
    }
    if !(2..=12).contains(&order) {
        return Err(GeoError::Value);
    }
    let max = if normalize { (count + order - 1) as f64 } else { 1.0 };
    // Oracle: float division, zero divisor raises ZeroDivisionError, but
    // only if a division actually executes (empty range divides nothing).
    if max == 0.0 && count + order > 0 {
        return Err(GeoError::ZeroDivision);
    }
    Ok((0..count + order).map(|k| k as f64 / max).collect())
}

pub fn open_uniform_knot_vector(
    count: i64,
    order: i64,
    normalize: bool,
) -> Result<Vec<f64>, GeoError> {
    if count < 1 {
        return Err(GeoError::Value);
    }
    if !(2..=12).contains(&order) {
        return Err(GeoError::Value);
    }
    if count < order {
        return Err(GeoError::Value);
    }
    let k = count - order;
    let (max, tail) = if normalize {
        (k as f64 + 1.0, 1.0)
    } else {
        (1.0, 1.0 + k as f64)
    };
    // Oracle: the middle division only executes for `k > 0`.
    if normalize && max == 0.0 && k > 0 {
        return Err(GeoError::ZeroDivision);
    }
    let mut knots = vec![0.0; order.max(0) as usize];
    if k > 0 {
        knots.extend((0..k).map(|v| (1.0 + v as f64) / max));
    }
    knots.extend(std::iter::repeat(tail).take(order.max(0) as usize));
    Ok(knots)
}

/// Mirrors `_bspline.Basis` (immutable).
#[derive(Debug, Clone)]
pub struct Basis {
    knots: Vec<f64>,
    weights: Vec<f64>,
    order: i64,
    count: i64,
}

impl Basis {
    pub fn new(
        knots: Vec<f64>,
        order: i64,
        count: i64,
        weights: Option<Vec<f64>>,
    ) -> Result<Basis, GeoError> {
        // Oracle: order/count validation lives in `BSpline` (DXFValueError)
        // and in the Cython `Basis` (ValueError); the plain `Basis`
        // constructor here accepts anything with consistent lengths and
        // lets queries surface errors like the pure-Python twin.
        if order < 2 || order > 12 {
            return Err(GeoError::Value);
        }
        if count < 2 {
            return Err(GeoError::Value);
        }
        let weights = weights.unwrap_or_default();
        if !weights.is_empty() && weights.len() as i64 != count {
            return Err(GeoError::Value);
        }
        if knots.len() as i64 != order + count {
            return Err(GeoError::Value);
        }
        // Validate knots: non-decreasing, positive domain span, multiplicity.
        let mut prev = knots[0];
        for v in &knots[1..] {
            if *v < prev {
                return Err(GeoError::Value);
            }
            prev = *v;
        }
        if knots[count as usize] <= knots[(order - 1) as usize] {
            return Err(GeoError::Value);
        }
        let mut run_value = knots[0];
        let mut run_count = 1i64;
        for v in &knots[1..] {
            if *v == run_value {
                run_count += 1;
            } else {
                if run_count > order {
                    return Err(GeoError::Value);
                }
                run_value = *v;
                run_count = 1;
            }
        }
        if run_count > order {
            return Err(GeoError::Value);
        }
        Ok(Basis { knots, weights, order, count })
    }

    pub fn degree(&self) -> i64 {
        self.order - 1
    }

    pub fn order(&self) -> i64 {
        self.order
    }

    pub fn knots(&self) -> Vec<f64> {
        self.knots.clone()
    }

    pub fn weights(&self) -> Vec<f64> {
        self.weights.clone()
    }

    pub fn is_rational(&self) -> bool {
        !self.weights.is_empty()
    }

    pub fn max_t(&self) -> Result<f64, GeoError> {
        self.knots.last().copied().ok_or(GeoError::Index)
    }

    fn knot(&self, j: i64) -> Result<f64, GeoError> {
        self.knots.get(py_idx(self.knots.len(), j)?).copied().ok_or(GeoError::Index)
    }

    fn bisect_right(&self, u: f64, mut lo: usize, mut hi: usize) -> usize {
        // Mirrors `bisect.bisect_right(knots, u, p, count)`.
        lo = lo.min(self.knots.len());
        hi = hi.min(self.knots.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            if u < self.knots[mid] {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        lo
    }

    pub fn find_span(&self, u: f64) -> Result<i64, GeoError> {
        let count = self.count;
        if u >= self.knot(count)? {
            return Ok(count - 1);
        }
        let p = self.order - 1;
        let mut span = if self.knot(p)? == 0.0 {
            self.bisect_right(u, p.max(0) as usize, count.max(0) as usize) as i64 - 1
        } else {
            let mut span: i64 = 0;
            while span < count && self.knot(span)? <= u {
                span += 1;
            }
            span - 1
        };
        if span < p {
            span = p;
        }
        if span >= count {
            span = count - 1;
        }
        Ok(span)
    }

    pub fn basis_funcs(&self, span: i64, u: f64) -> Result<Vec<f64>, GeoError> {
        let order = self.order.max(0) as usize;
        let p = order.saturating_sub(1) as i64;
        if span < p || span >= self.count {
            return Err(GeoError::Value);
        }
        let mut n = vec![0.0; order];
        let (mut left, mut right) = (vec![0.0; order], vec![0.0; order]);
        if order > 0 {
            n[0] = 1.0;
        }
        for j in 1..order {
            // Oracle: `max(0, ...)` clamps (no negative wraparound here).
            left[j] = u - self.knot((span + 1 - j as i64).max(0))?;
            right[j] = self.knot(span + j as i64)? - u;
            let mut saved = 0.0;
            for r in 0..j {
                // Oracle: float division raises on a zero denominator.
                let denom = right[r + 1] + left[j - r];
                if denom == 0.0 {
                    return Err(GeoError::ZeroDivision);
                }
                let temp = n[r] / denom;
                n[r] = saved + right[r + 1] * temp;
                saved = left[j - r] * temp;
            }
            n[j] = saved;
        }
        if self.is_rational() {
            return self.span_weighting(&n, span);
        }
        Ok(n)
    }

    pub fn span_weighting(&self, nbasis: &[f64], span: i64) -> Result<Vec<f64>, GeoError> {
        let degree = self.order - 1;
        if span < degree || span >= self.count {
            return Err(GeoError::Value);
        }
        if self.weights.is_empty() {
            return Err(GeoError::Value);
        }
        let start = span - self.order + 1;
        let end = span + 1;
        if start < 0 || end > self.weights.len() as i64 || start > end {
            return Err(GeoError::Value);
        }
        let weights = &self.weights[start as usize..end as usize];
        if weights.len() != nbasis.len() {
            return Err(GeoError::Value);
        }
        let products: Vec<f64> = nbasis
            .iter()
            .zip(weights.iter())
            .map(|(nb, w)| nb * w)
            .collect();
        let mut s = 0.0;
        for product in &products {
            s += *product;
        }
        if s == 0.0 {
            return Err(GeoError::Value);
        }
        Ok(products.iter().map(|p| p / s).collect())
    }

    pub fn basis_funcs_derivatives(
        &self,
        span: i64,
        u: f64,
        n: i64,
    ) -> Result<Vec<Vec<f64>>, GeoError> {
        let order = self.order as usize;
        let p = self.order - 1;
        if span < p || span >= self.count {
            return Err(GeoError::Value);
        }
        if n < 0 {
            return Err(GeoError::Value);
        }
        let nn = n.min(p) as usize;
        let mut ndu = vec![vec![1.0; order]; order];
        let (mut left, mut right) = (vec![1.0; order], vec![1.0; order]);
        for j in 1..order {
            let i1 = (span + 1 - j as i64).max(0);
            left[j] = u - self.knot(i1)?;
            right[j] = self.knot(span + j as i64)? - u;
            let mut saved = 0.0;
            for r in 0..j {
                ndu[j][r] = right[r + 1] + left[j - r];
                if ndu[j][r] == 0.0 {
                    return Err(GeoError::ZeroDivision);
                }
                let temp = ndu[r][j - 1] / ndu[j][r];
                ndu[r][j] = saved + right[r + 1] * temp;
                saved = left[j - r] * temp;
            }
            ndu[j][j] = saved;
        }
        let pu = p as usize;
        let mut der = vec![vec![0.0; order]; order];
        for j in 0..order {
            der[0][j] = ndu[j][pu];
        }
        let mut a = vec![vec![1.0; order]; 2];
        for r in 0..order {
            let (mut s1, mut s2) = (0usize, 1usize);
            a[0][0] = 1.0;
            for k in 1..=nn {
                let rk = r as i64 - k as i64;
                let pk = p - k as i64;
                let mut d = 0.0;
                if r as i64 >= k as i64 {
                    let denom = ndu[(pk + 1) as usize][rk as usize];
                    if denom == 0.0 {
                        return Err(GeoError::ZeroDivision);
                    }
                    a[s2][0] = a[s1][0] / denom;
                    d = a[s2][0] * ndu[rk as usize][pk as usize];
                }
                let j1 = if rk >= -1 { 1 } else { -rk };
                let j2 = if (r as i64 - 1) <= pk {
                    k as i64 - 1
                } else {
                    p - r as i64
                };
                for j in j1..=j2 {
                    let denom = ndu[(pk + 1) as usize][(rk + j) as usize];
                    if denom == 0.0 {
                        return Err(GeoError::ZeroDivision);
                    }
                    a[s2][j as usize] =
                        (a[s1][j as usize] - a[s1][j as usize - 1]) / denom;
                    d += a[s2][j as usize] * ndu[(rk + j) as usize][pk as usize];
                }
                if r as i64 <= pk {
                    let denom = ndu[(pk + 1) as usize][r];
                    if denom == 0.0 {
                        return Err(GeoError::ZeroDivision);
                    }
                    a[s2][k] = -a[s1][k - 1] / denom;
                    d += a[s2][k] * ndu[r][pk as usize];
                }
                der[k][r] = d;
                std::mem::swap(&mut s1, &mut s2);
            }
        }
        let mut factor = p as f64;
        for k in 1..=nn {
            for j in 0..order {
                der[k][j] *= factor;
            }
            factor *= p as f64 - k as f64;
        }
        der.truncate(nn + 1);
        Ok(der)
    }

    pub fn basis_vector(&self, t: f64) -> Result<Vec<f64>, GeoError> {
        let span = self.find_span(t)?;
        let p = self.degree().max(0);
        let front = (span - p).max(0) as usize;
        let back = (self.count - span - 1).max(0) as usize;
        let mut out = vec![0.0; front];
        out.extend(self.basis_funcs(span, t)?);
        out.extend(vec![0.0; back]);
        Ok(out)
    }
}

/// Recursive `bspline_basis` with memoization.
pub fn bspline_basis(
    u: f64,
    index: i64,
    degree: i64,
    knots: &[f64],
) -> Result<f64, GeoError> {
    if index < 0 {
        return Err(GeoError::Value);
    }
    if degree < 0 {
        return Err(GeoError::Value);
    }
    if (knots.len() as i64) < index + degree + 2 {
        return Err(GeoError::Value);
    }
    for pair in knots.windows(2) {
        if pair[1] < pair[0] {
            return Err(GeoError::Value);
        }
    }
    fn n(
        u: f64,
        i: i64,
        p: i64,
        knots: &[f64],
        cache: &mut HashMap<(i64, i64), f64>,
    ) -> f64 {
        if let Some(v) = cache.get(&(i, p)) {
            return *v;
        }
        let retval = if p == 0 {
            if knots[i as usize] <= u && u < knots[(i + 1) as usize] {
                1.0
            } else {
                0.0
            }
        } else {
            let dominator = knots[(i + p) as usize] - knots[i as usize];
            let f1 = if dominator != 0.0 {
                (u - knots[i as usize]) / dominator * n(u, i, p - 1, knots, cache)
            } else {
                0.0
            };
            let dominator = knots[(i + p + 1) as usize] - knots[(i + 1) as usize];
            let f2 = if dominator != 0.0 {
                (knots[(i + p + 1) as usize] - u) / dominator
                    * n(u, i + 1, p - 1, knots, cache)
            } else {
                0.0
            };
            f1 + f2
        };
        cache.insert((i, p), retval);
        retval
    }
    Ok(n(u, index, degree, knots, &mut HashMap::new()))
}

/// Mirrors `bspline_basis_vector`.
pub fn bspline_basis_vector(
    u: f64,
    count: i64,
    degree: i64,
    knots: &[f64],
) -> Result<Vec<f64>, GeoError> {
    if count < 1 {
        return Err(GeoError::Value);
    }
    if degree < 0 {
        return Err(GeoError::Value);
    }
    if knots.len() as i64 != count + degree + 1 {
        return Err(GeoError::Value);
    }
    let mut basis: Vec<f64> = Vec::with_capacity(count as usize);
    for i in 0..count {
        basis.push(bspline_basis(u, i, degree, knots)?);
    }
    if crate::ocs::py_isclose(u, knots.last().copied().ok_or(GeoError::Index)?, 0.0) {
        if let Some(last) = basis.last_mut() {
            *last = 1.0;
        }
    }
    Ok(basis)
}

/// Neumaier-compensated summation replicating the oracle's `sum()` on
/// the weighting products bit-for-bit (shared as `py_sum`).
fn fsum(v: &[f64]) -> f64 {
    crate::constructions::py_sum(v)
}

/// Mirrors `_bspline.Evaluator` over explicit control points.
pub struct Evaluator {
    basis: Basis,
    cps: Vec<Vec3>,
}

impl Evaluator {
    pub fn new(basis: Basis, cps: Vec<Vec3>) -> Evaluator {
        Evaluator { basis, cps }
    }

    fn at(&self, index: i64) -> Result<Vec3, GeoError> {
        self.cps.get(py_idx(self.cps.len(), index)?).copied().ok_or(GeoError::Index)
    }

    pub fn point(&self, u: f64) -> Result<Vec3, GeoError> {
        let max_t = self.basis.max_t()?;
        let u = if crate::ocs::py_isclose(u, max_t, 1e-12) { max_t } else { u };
        let p = self.basis.degree();
        let span = self.basis.find_span(u)?;
        let n = self.basis.basis_funcs(span, u)?;
        let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
        for i in 0..=p {
            let factor = n.get(i as usize).copied().ok_or(GeoError::Index)?;
            let cpoint = self.at(span - p + i)?;
            x += cpoint.x * factor;
            y += cpoint.y * factor;
            z += cpoint.z * factor;
        }
        Ok(Vec3::from_xyz(x, y, z))
    }

    pub fn derivative(&self, u: f64, n: i64) -> Result<Vec<Vec3>, GeoError> {
        if n < 0 {
            return Err(GeoError::Value);
        }
        let p = self.basis.degree();
        let n = n.min(p);
        self.derivative_clamped(u, n)
    }

    fn derivative_clamped(&self, u: f64, n: i64) -> Result<Vec<Vec3>, GeoError> {
        let max_t = self.basis.max_t()?;
        let u = if crate::ocs::py_isclose(u, max_t, 1e-12) { max_t } else { u };
        let p = self.basis.degree();
        let span = self.basis.find_span(u)?;
        let ders = self.basis.basis_funcs_derivatives(span, u, n)?;
        if self.basis.is_rational() {
            let weights = &self.basis.weights;
            let mut ckw = vec![];
            let mut wders = vec![];
            for k in 0..=n as usize {
                let row = ders.get(k).ok_or(GeoError::Index)?;
                let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
                let mut wder = 0.0;
                for j in 0..=p {
                    let index = span - p + j;
                    let w = weights[py_idx(weights.len(), index)?];
                    let bw = row.get(j as usize).copied().ok_or(GeoError::Index)? * w;
                    let cpoint = self.at(index)?;
                    x += cpoint.x * bw;
                    y += cpoint.y * bw;
                    z += cpoint.z * bw;
                    wder += bw;
                }
                ckw.push(Vec3::from_xyz(x, y, z));
                wders.push(wder);
            }
            if wders[0] == 0.0 {
                return Err(GeoError::Value);
            }
            let mut out: Vec<Vec3> = vec![];
            for k in 0..=n as usize {
                let mut v = ckw[k];
                for j in 1..=k {
                    let coefficient = binom_float(k, j) * wders[j];
                    v = v.sub(out[k - j].mul(coefficient));
                }
                if wders[0] == 0.0 {
                    return Err(GeoError::ZeroDivision);
                }
                v = Vec3::from_xyz(v.x / wders[0], v.y / wders[0], v.z / wders[0]);
                out.push(v);
            }
            return Ok(out);
        }
        let mut out = vec![];
        for k in 0..=n as usize {
            let row = ders.get(k).ok_or(GeoError::Index)?;
            let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
            for j in 0..=p {
                let cpoint = self.at(span - p + j)?;
                let factor = row.get(j as usize).copied().ok_or(GeoError::Index)?;
                x += cpoint.x * factor;
                y += cpoint.y * factor;
                z += cpoint.z * factor;
            }
            out.push(Vec3::from_xyz(x, y, z));
        }
        Ok(out)
    }
}

/// Mirrors `normalize_knots`.
pub fn normalize_knots(knots: &[f64]) -> Result<Vec<f64>, GeoError> {
    if knots.len() < 2 {
        return Err(GeoError::Value);
    }
    for pair in knots.windows(2) {
        if pair[1] < pair[0] {
            return Err(GeoError::Value);
        }
    }
    let min_val = knots[0];
    let max_val = knots[knots.len() - 1];
    let span = max_val - min_val;
    if span <= 0.0 {
        return Err(GeoError::Value);
    }
    Ok(knots.iter().map(|v| (v - min_val) / span).collect())
}

/// Mirrors `round_knots`. The same-object identity for invalid `t` is a
/// Python reference semantic and is not portable; values always match.
pub fn round_knots(knots: &[f64], tolerance: f64) -> Vec<f64> {
    // Oracle: `math.log10` raises ValueError for `tolerance <= 0`.
    if tolerance <= 0.0 {
        return knots.to_vec();
    }
    let ndigits = -(tolerance.log10() as i64);
    if ndigits <= 0 {
        return knots.to_vec();
    }
    let scale = 10f64.powi(ndigits as i32);
    knots.iter().map(|v| crate::construct2d::py_round(v * scale) / scale).collect()
}

/// Mirrors `subdivide_params`.
pub fn subdivide_params(p: &[f64]) -> Result<Vec<f64>, GeoError> {
    if p.is_empty() {
        return Err(GeoError::Index);
    }
    let mut out = vec![];
    for w in p.windows(2) {
        out.push(w[0]);
        out.push((w[0] + w[1]) / 2.0);
    }
    out.push(*p.last().unwrap());
    Ok(out)
}

/// `numpy.isclose` defaults (`rtol=1e-05`, `atol=1e-08`), unlike
/// `math.isclose`; used by `BSpline.flattening`.
fn np_isclose(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-08 + 1e-05 * b.abs()
}

/// Mirrors `bspline.BSpline` (core surface; interpolation factories,
/// `bezier_decomposition`, `split`/`measure` and friends are out of scope).
#[derive(Debug, Clone)]
pub struct BSpline {
    cps: Vec<Vec3>,
    basis: Basis,
    clamped: bool,
}

impl BSpline {
    pub fn new(
        cps: Vec<Vec3>,
        order: i64,
        knots: Option<Vec<f64>>,
        weights: Option<Vec<f64>>,
    ) -> Result<BSpline, GeoError> {
        let count = cps.len() as i64;
        if !(2..=12).contains(&order) {
            return Err(GeoError::Value);
        }
        if order > count {
            return Err(GeoError::DxfValue);
        }
        let knots = match knots {
            None => open_uniform_knot_vector(count, order, true)?,
            Some(knots) => {
                if knots.len() as i64 != count + order {
                    return Err(GeoError::Value);
                }
                if knots[0] != 0.0 {
                    normalize_knots(&knots)?
                } else {
                    knots
                }
            }
        };
        let basis = Basis::new(knots.clone(), order, count, weights)?;
        // Oracle: `len(set(...)) == 1` (empty slices are not clamped).
        let head = &knots[..(order.max(0) as usize).min(knots.len())];
        let tail = &knots[knots.len().saturating_sub(order.max(0) as usize)..];
        let uniform = |s: &[f64]| !s.is_empty() && s.iter().all(|x| *x == s[0]);
        Ok(BSpline { cps, basis, clamped: uniform(head) && uniform(tail) })
    }

    pub fn count(&self) -> i64 {
        self.cps.len() as i64
    }

    pub fn control_points(&self) -> Vec<Vec3> {
        self.cps.clone()
    }

    pub fn is_clamped(&self) -> bool {
        self.clamped
    }

    pub fn order(&self) -> i64 {
        self.basis.order()
    }

    pub fn degree(&self) -> i64 {
        self.basis.degree()
    }

    pub fn max_t(&self) -> Result<f64, GeoError> {
        self.basis.max_t()
    }

    pub fn knot_list(&self) -> Vec<f64> {
        self.basis.knots()
    }

    pub fn weight_list(&self) -> Vec<f64> {
        self.basis.weights()
    }

    pub fn is_rational(&self) -> bool {
        self.basis.is_rational()
    }

    fn evaluator(&self) -> Evaluator {
        Evaluator::new(self.basis.clone(), self.cps.clone())
    }

    pub fn reverse(&self) -> Result<BSpline, GeoError> {
        // Oracle: `reversed(normalize_knots(...))` — the generator yields
        // `1.0 - k` per element, so `-0.0` stays negative.
        let base = normalize_knots(&self.basis.knots())?;
        let mut knots: Vec<f64> = Vec::with_capacity(base.len());
        for k in base.into_iter().rev() {
            knots.push(1.0 - k);
        }
        BSpline::new(
            self.cps.iter().rev().copied().collect(),
            self.basis.order(),
            Some(knots),
            if self.basis.is_rational() {
                Some(self.basis.weights().into_iter().rev().collect())
            } else {
                None
            },
        )
    }

    pub fn transform(&self, m: &crate::Matrix44) -> Result<BSpline, GeoError> {
        let cps: Vec<Vec3> = self
            .cps
            .iter()
            .map(|p| {
                let r = m.transform(p.x, p.y, p.z);
                Vec3::from_xyz(r[0], r[1], r[2])
            })
            .collect();
        BSpline::new(cps, self.basis.order(), Some(self.basis.knots()), {
            let w = self.basis.weights();
            if w.is_empty() {
                None
            } else {
                Some(w)
            }
        })
    }

    pub fn params(&self, segments: i64) -> Result<Vec<f64>, GeoError> {
        if segments < 0 || segments > 1_000_000 {
            return Err(GeoError::Value);
        }
        let knots = self.basis.knots();
        let lower = knots[py_idx(knots.len(), self.basis.order() - 1)?];
        let upper = knots[py_idx(knots.len(), self.count())?];
        let num = segments + 1;
        if num <= 1 {
            return Ok(vec![lower; num.max(0) as usize]);
        }
        let div = (num - 1) as f64;
        let step = (upper - lower) / div;
        let mut v: Vec<f64> = (0..num).map(|i| i as f64 * step + lower).collect();
        if let Some(last) = v.last_mut() {
            *last = upper;
        }
        Ok(v)
    }

    pub fn approximate(&self, segments: i64) -> Result<Vec<Vec3>, GeoError> {
        let e = self.evaluator();
        self.params(segments)?.into_iter().map(|t| e.point(t)).collect()
    }

    fn point_line_distance(point: Vec3, start: Vec3, end: Vec3) -> f64 {
        let (local, mapping) = localize_points(&[start, end, point]);
        let (s_point, e_point, p_point) = (local[0], local[1], local[2]);
        let line = e_point.sub(s_point);
        let offset = p_point.sub(s_point);
        let length = line.magnitude();
        let local_distance = if length == 0.0 {
            offset.magnitude()
        } else {
            offset.cross(line).magnitude() / length
        };
        local_distance * mapping.scale
    }

    fn flatten_segment(
        e: &Evaluator,
        out: &mut Vec<Vec3>,
        distance: f64,
        s: Vec3,
        en: Vec3,
        st: f64,
        et: f64,
    ) -> Result<(), GeoError> {
        let mut stack = vec![(s, en, st, et, 0usize)];
        while let Some((s_point, e_point, t0, t1, depth)) = stack.pop() {
            if depth >= 1000 {
                return Err(GeoError::Recursion);
            }
            let mid_t = (t0 + t1) * 0.5;
            let m = e.point(mid_t)?;
            let dist = Self::point_line_distance(m, s_point, e_point);
            if dist < distance {
                out.push(e_point);
            } else {
                let next_depth = depth + 1;
                stack.push((m, e_point, mid_t, t1, next_depth));
                stack.push((s_point, m, t0, mid_t, next_depth));
            }
        }
        Ok(())
    }

    pub fn flattening(&self, distance: f64, segments: i64) -> Result<Vec<Vec3>, GeoError> {
        if distance <= 0.0 {
            return Err(GeoError::Value);
        }
        if segments < 1 || segments > 1_000_000 {
            return Err(GeoError::Value);
        }
        let e = self.evaluator();
        let knots = self.basis.knots();
        let start_t = knots[py_idx(knots.len(), self.basis.order() - 1)?];
        let end_t = knots[py_idx(knots.len(), self.count())?];
        let mut active: Vec<f64> = knots
            .into_iter()
            .filter(|k| start_t <= *k && *k <= end_t)
            .collect();
        active.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        active.dedup();
        let mut t = *active.first().ok_or(GeoError::Index)?;
        let mut start_point = e.point(t)?;
        let mut out = vec![start_point];
        for end_t in active.into_iter().skip(1) {
            let interval_start = t;
            let interval_span = end_t - interval_start;
            for step in 1..=segments {
                let next_t = if step == segments {
                    end_t
                } else {
                    interval_start + interval_span * step as f64 / segments as f64
                };
                let end_point = e.point(next_t)?;
                Self::flatten_segment(&e, &mut out, distance, start_point, end_point, t, next_t)?;
                t = next_t;
                start_point = end_point;
            }
        }
        Ok(out)
    }

    pub fn point(&self, t: f64) -> Result<Vec3, GeoError> {
        self.evaluator().point(t)
    }

    pub fn derivative(&self, t: f64, n: i64) -> Result<Vec<Vec3>, GeoError> {
        self.evaluator().derivative(t, n)
    }

    fn spline_domain(&self) -> Result<(f64, f64), GeoError> {
        let knots = self.basis.knots();
        Ok((
            knots[py_idx(knots.len(), self.basis.order() - 1)?],
            knots[py_idx(knots.len(), self.count())?],
        ))
    }

    pub fn insert_knot(&self, t: f64) -> Result<BSpline, GeoError> {
        if self.basis.is_rational() {
            return self.insert_knot_rational(t);
        }
        let (start_t, end_t) = self.spline_domain()?;
        if t <= start_t || t >= end_t {
            return Err(GeoError::DxfValue);
        }
        let k = self.basis.find_span(t)?;
        let p = self.basis.degree();
        if k < p {
            return Err(GeoError::DxfValue);
        }
        let knots = self.basis.knots();
        let mut cpoints = self.cps.clone();
        let (local_points, mapping) = localize_points(&cpoints);
        let knot = |i: i64| -> Result<f64, GeoError> {
            Ok(knots[py_idx(knots.len(), i)?])
        };
        let new_point = |index: i64| -> Result<Vec3, GeoError> {
            let denominator = knot(index + p)? - knot(index)?;
            if denominator == 0.0 {
                return Err(GeoError::Value);
            }
            let alpha = (t - knot(index)?) / denominator;
            let previous = local_points[py_idx(local_points.len(), index - 1)?];
            let current = local_points[py_idx(local_points.len(), index)?];
            Ok(mapping.to_world(previous.add(current.sub(previous).mul(alpha))))
        };
        let fresh: Result<Vec<Vec3>, GeoError> =
            ((k - p + 1)..=(k)).map(new_point).collect();
        let fresh = fresh?;
        let lo = (k - p + 1).max(0).min(cpoints.len() as i64) as usize;
        let hi = k.max(0).min(cpoints.len() as i64) as usize;
        if lo <= hi {
            cpoints.splice(lo..hi, fresh);
        }
        let mut knots = knots;
        let insert_at = ((k + 1).max(0) as usize).min(knots.len());
        knots.insert(insert_at, t);
        BSpline::new(cpoints, self.basis.order(), Some(knots), None)
    }

    fn insert_knot_rational(&self, t: f64) -> Result<BSpline, GeoError> {
        if !self.basis.is_rational() {
            return Err(GeoError::Type);
        }
        let (start_t, end_t) = self.spline_domain()?;
        if t <= start_t || t >= end_t {
            return Err(GeoError::DxfValue);
        }
        let k = self.basis.find_span(t)?;
        let p = self.basis.degree();
        if k < p {
            return Err(GeoError::DxfValue);
        }
        let knots = self.basis.knots();
        let mut points = self.cps.clone();
        let mut weights = self.basis.weights();
        let (local_points, mapping) = localize_points(&points);
        let hg_points: Vec<[f64; 4]> = local_points
            .iter()
            .zip(weights.iter())
            .map(|(point, weight)| {
                [point.x * *weight, point.y * *weight, point.z * *weight, *weight]
            })
            .collect();
        let knot = |i: i64| -> Result<f64, GeoError> {
            Ok(knots[py_idx(knots.len(), i)?])
        };
        let new_hg_point = |index: i64| -> Result<[f64; 4], GeoError> {
            let denominator = knot(index + p)? - knot(index)?;
            if denominator == 0.0 {
                return Err(GeoError::Value);
            }
            let alpha = (t - knot(index)?) / denominator;
            let previous = hg_points[py_idx(hg_points.len(), index - 1)?];
            let current = hg_points[py_idx(hg_points.len(), index)?];
            Ok([
                previous[0] + (current[0] - previous[0]) * alpha,
                previous[1] + (current[1] - previous[1]) * alpha,
                previous[2] + (current[2] - previous[2]) * alpha,
                previous[3] + (current[3] - previous[3]) * alpha,
            ])
        };
        let new_hg_points: Vec<[f64; 4]> = ((k - p + 1)..=(k))
            .map(new_hg_point)
            .collect::<Result<_, _>>()?;
        let mut new_points = vec![];
        let mut new_weights = vec![];
        for hg_point in new_hg_points {
            let weight = hg_point[3];
            if weight == 0.0 {
                return Err(GeoError::Value);
            }
            let local_point = Vec3::from_xyz(
                hg_point[0] / weight,
                hg_point[1] / weight,
                hg_point[2] / weight,
            );
            new_points.push(mapping.to_world(local_point));
            new_weights.push(weight);
        }
        let lo = (k - p + 1).max(0).min(points.len() as i64) as usize;
        let hi = k.max(0).min(points.len() as i64) as usize;
        if lo <= hi {
            points.splice(lo..hi, new_points);
            weights.splice(lo..hi, new_weights);
        }
        let mut knots = knots;
        let insert_at = ((k + 1).max(0) as usize).min(knots.len());
        knots.insert(insert_at, t);
        BSpline::new(points, self.basis.order(), Some(knots), Some(weights))
    }

    pub fn knot_refinement(&self, u: &[f64]) -> Result<BSpline, GeoError> {
        let mut spline = self.clone();
        for &t in u {
            spline = spline.insert_knot(t)?;
        }
        Ok(spline)
    }
}

/// Mirrors `open_uniform_bspline`.
pub fn open_uniform_bspline(
    cps: Vec<Vec3>,
    order: i64,
    weights: Option<Vec<f64>>,
) -> Result<BSpline, GeoError> {
    let count = cps.len() as i64;
    let knots = uniform_knot_vector(count, order, false)?;
    BSpline::new(cps, order, Some(knots), weights)
}

/// Mirrors `closed_uniform_bspline`.
pub fn closed_uniform_bspline(
    mut cps: Vec<Vec3>,
    order: i64,
    mut weights: Option<Vec<f64>>,
) -> Result<BSpline, GeoError> {
    if !(2..=12).contains(&order) {
        return Err(GeoError::Value);
    }
    if (cps.len() as i64) < order {
        return Err(GeoError::Value);
    }
    if let Some(w) = weights.as_ref() {
        if w.len() != cps.len() {
            return Err(GeoError::Value);
        }
    }
    let extra_cps: Vec<Vec3> = cps[..(order - 1) as usize].to_vec();
    cps.extend(extra_cps);
    if let Some(w) = weights.as_mut() {
        let extra_w: Vec<f64> = w[..(order - 1) as usize].to_vec();
        w.extend(extra_w);
    }
    open_uniform_bspline(cps, order, weights)
}

/// Mirrors `nurbs_arc_parameters`.
pub fn nurbs_arc_parameters(
    start_angle: f64,
    end_angle: f64,
    segments: i64,
) -> Result<(Vec<Vec3>, Vec<f64>, Vec<f64>), GeoError> {
    const PI_2: f64 = std::f64::consts::FRAC_PI_2;
    if segments < 1 {
        return Err(GeoError::Value);
    }
    let delta_angle = end_angle - start_angle;
    let arc_count = ((delta_angle.abs() / PI_2).ceil() as i64).max(segments);
    if arc_count > 1_000_000 {
        return Err(GeoError::Value);
    }
    let segment_angle = delta_angle / arc_count as f64;
    let segment_angle_2 = segment_angle / 2.0;
    let arc_weight = segment_angle_2.cos();
    if arc_weight <= 0.0 {
        return Err(GeoError::Value);
    }
    let mut control_points = vec![Vec3::from_xyz(start_angle.cos(), start_angle.sin(), 0.0)];
    let mut weights = vec![1.0];
    let mut angle = start_angle;
    let d = 1.0 / (segment_angle / 2.0).cos();
    for _ in 0..arc_count {
        angle += segment_angle_2;
        control_points.push(Vec3::from_xyz(angle.cos() * d, angle.sin() * d, 0.0));
        weights.push(arc_weight);
        angle += segment_angle_2;
        control_points.push(Vec3::from_xyz(angle.cos(), angle.sin(), 0.0));
        weights.push(1.0);
    }
    let mut knots = vec![0.0, 0.0, 0.0];
    for index in 1..arc_count {
        let knot = index as f64 / arc_count as f64;
        knots.extend([knot, knot]);
    }
    knots.extend([1.0, 1.0, 1.0]);
    if knots.len() as i64 != required_knot_values(control_points.len() as i64, 3)? {
        return Err(GeoError::Value);
    }
    Ok((control_points, weights, knots))
}

/// Mirrors `rational_bspline_from_arc`.
pub fn rational_bspline_from_arc(
    center: Vec3,
    radius: f64,
    start_deg: f64,
    end_deg: f64,
    segments: i64,
) -> Result<BSpline, GeoError> {
    if radius <= 0.0 {
        return Err(GeoError::Value);
    }
    // Oracle: `start % 360` is Python modulo (sign of divisor).
    let start = crate::ocs::py_mod(start_deg, 360.0).to_radians();
    let span = crate::ocs::arc_angle_span_deg(start_deg, end_deg).to_radians();
    let (cps, weights, knots) = nurbs_arc_parameters(start, start + span, segments)?;
    BSpline::new(
        cps.into_iter().map(|p| center.add(p.mul(radius))).collect(),
        3,
        Some(knots),
        Some(weights),
    )
}

/// Mirrors `rational_bspline_from_ellipse`.
pub fn rational_bspline_from_ellipse(
    center: Vec3,
    major: Vec3,
    minor: Vec3,
    start_param: f64,
    end_param: f64,
    segments: i64,
) -> Result<BSpline, GeoError> {
    // Oracle: `start % tau` is Python modulo; span via `param_span`.
    let start = crate::ocs::py_mod(start_param, std::f64::consts::TAU);
    let span = crate::ocs::arc_angle_span_rad(start_param, end_param);
    let (cps, weights, knots) = nurbs_arc_parameters(start, start + span, segments)?;
    BSpline::new(
        cps.into_iter()
            .map(|p| center.add(major.mul(p.x)).add(minor.mul(p.y)))
            .collect(),
        3,
        Some(knots),
        Some(weights),
    )
}

/// Mirrors `knots_from_parametrization`.
pub fn knots_from_parametrization(
    n: i64,
    p: i64,
    t: &[f64],
    method: &str,
    constrained: bool,
) -> Result<Vec<f64>, GeoError> {
    let order = p + 1;
    if order > n + 1 {
        return Err(GeoError::DxfValue);
    }
    // Oracle: `t[0]` / `t[-1]` IndexError on empty; `!= 0.0` ValueError;
    // `not isclose(t[-1], 1.0)` ValueError.
    let first = t.first().copied().ok_or(GeoError::Index)?;
    let last = t.last().copied().ok_or(GeoError::Index)?;
    if first != 0.0 || !crate::ocs::py_isclose(last, 1.0, 0.0) {
        return Err(GeoError::Value);
    }
    match method {
        "average" => Ok(if constrained {
            averaged_knots_constrained(n, p, t)?
        } else {
            averaged_knots_unconstrained(n, p, t)?
        }),
        "natural" => Ok(if constrained {
            natural_knots_constrained(n, p, t)?
        } else {
            natural_knots_unconstrained(n, p, t)?
        }),
        _ => Err(GeoError::Value),
    }
}

fn check_t(t: &[f64]) -> Result<(), GeoError> {
    // Oracle: `assert t[0] == 0.0` (AssertionError) + isclose on the end.
    if t.first().copied().ok_or(GeoError::Index)? != 0.0 {
        return Err(GeoError::Assertion);
    }
    if !crate::ocs::py_isclose(t.last().copied().ok_or(GeoError::Index)?, 1.0, 0.0) {
        return Err(GeoError::Assertion);
    }
    Ok(())
}

/// Mirrors `averaged_knots_unconstrained`.
pub fn averaged_knots_unconstrained(n: i64, p: i64, t: &[f64]) -> Result<Vec<f64>, GeoError> {
    check_t(t)?;
    let mut knots = vec![0.0; (p + 1).max(0) as usize];
    for j in 1..(n - p + 1) {
        // Oracle: `sum(t[j:j+p]) / p` — Python slicing CLAMPS (short
        // slices just average fewer elements); bare `/` raises on p == 0.
        let (mut lo, mut hi) = (j, j + p);
        if lo < 0 {
            lo += t.len() as i64;
        }
        if hi < 0 {
            hi += t.len() as i64;
        }
        lo = lo.max(0).min(t.len() as i64);
        hi = hi.max(0).min(t.len() as i64);
        // Oracle: `sum()` is Neumaier-compensated on 3.12 (see py_sum).
        let s = if lo <= hi {
            crate::constructions::py_sum(&t[lo as usize..hi as usize])
        } else {
            0.0
        };
        if p == 0 {
            return Err(GeoError::ZeroDivision);
        }
        let avg = s / p as f64;
        if avg > 1.0 {
            return Err(GeoError::Value);
        }
        knots.push(avg);
    }
    knots.extend(vec![1.0; (p + 1).max(0) as usize]);
    Ok(knots)
}

/// Mirrors `averaged_knots_constrained`.
pub fn averaged_knots_constrained(n: i64, p: i64, t: &[f64]) -> Result<Vec<f64>, GeoError> {
    check_t(t)?;
    let mut knots = vec![0.0; (p + 1).max(0) as usize];
    for j in 0..(n - p) {
        // Oracle: `sum(t[j:j+p-1]) / p` with clamping slice semantics.
        let (mut lo, mut hi) = (j, j + p - 1);
        if lo < 0 {
            lo += t.len() as i64;
        }
        if hi < 0 {
            hi += t.len() as i64;
        }
        lo = lo.max(0).min(t.len() as i64);
        hi = hi.max(0).min(t.len() as i64);
        // Oracle: `sum()` is Neumaier-compensated on 3.12 (see py_sum).
        let s = if lo <= hi {
            crate::constructions::py_sum(&t[lo as usize..hi as usize])
        } else {
            0.0
        };
        if p == 0 {
            return Err(GeoError::ZeroDivision);
        }
        knots.push(s / p as f64);
    }
    knots.extend(vec![1.0; (p + 1).max(0) as usize]);
    Ok(knots)
}

/// Mirrors `natural_knots_unconstrained`.
pub fn natural_knots_unconstrained(n: i64, p: i64, t: &[f64]) -> Result<Vec<f64>, GeoError> {
    check_t(t)?;
    let mut knots = vec![0.0; (p + 1).max(0) as usize];
    let (mut lo, mut hi) = (2i64, n - p + 2);
    if lo < 0 {
        lo += t.len() as i64;
    }
    if hi < 0 {
        hi += t.len() as i64;
    }
    lo = lo.max(0).min(t.len() as i64);
    hi = hi.max(0).min(t.len() as i64);
    if lo <= hi {
        knots.extend_from_slice(&t[lo as usize..hi as usize]);
    }
    knots.extend(vec![1.0; (p + 1).max(0) as usize]);
    Ok(knots)
}

/// Mirrors `natural_knots_constrained`.
pub fn natural_knots_constrained(n: i64, p: i64, t: &[f64]) -> Result<Vec<f64>, GeoError> {
    check_t(t)?;
    let mut knots = vec![0.0; (p + 1).max(0) as usize];
    let (mut lo, mut hi) = (1i64, n - p + 1);
    if lo < 0 {
        lo += t.len() as i64;
    }
    if hi < 0 {
        hi += t.len() as i64;
    }
    lo = lo.max(0).min(t.len() as i64);
    hi = hi.max(0).min(t.len() as i64);
    if lo <= hi {
        knots.extend_from_slice(&t[lo as usize..hi as usize]);
    }
    knots.extend(vec![1.0; (p + 1).max(0) as usize]);
    Ok(knots)
}

/// Mirrors `double_knots`.
pub fn double_knots(n: i64, p: i64, t: &[f64]) -> Result<Vec<f64>, GeoError> {
    check_t(t)?;
    let mut u = vec![0.0; (p + 1).max(0) as usize];
    let mut prev_t = 0.0;
    let mut u1 = vec![];
    for &t1 in &t[1..t.len().saturating_sub(1)] {
        if p == 2 {
            u1.push((prev_t + t1) / 2.0);
            u1.push(t1);
        } else if prev_t == 0.0 {
            u1.push(t1 / 2.0);
        } else {
            u1.push((2.0 * prev_t + t1) / 3.0);
            u1.push((prev_t + 2.0 * t1) / 3.0);
        }
        prev_t = t1;
    }
    // Oracle: `u1[: n*2 - p]` (negative clamps to empty).
    let take = (n * 2 - p).max(0) as usize;
    u.extend(u1.into_iter().take(take));
    // Oracle: `(t[-2] + 1.0) / 2.0` — IndexError on short t.
    let t2 = t[t.len().checked_sub(2).ok_or(GeoError::Index)?];
    u.push((t2 + 1.0) / 2.0);
    u.extend(vec![1.0; (p + 1).max(0) as usize]);
    Ok(u)
}

/// Mirrors `local_cubic_bspline_interpolation_from_tangents`.
pub fn local_cubic_from_tangents(
    fit: &[Vec3],
    tangents: &[Vec3],
) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    // Oracle: bare `assert`s (AssertionError).
    if fit.len() != tangents.len() {
        return Err(GeoError::Assertion);
    }
    if fit.len() <= 2 {
        return Err(GeoError::Assertion);
    }
    let mut control_points = vec![fit[0]];
    let mut u = 0.0;
    let mut params = vec![];
    for i in 0..fit.len() - 1 {
        let (p0, p3) = (fit[i], fit[i + 1]);
        let (t0, t3) = (tangents[i], tangents[i + 1]);
        let a = 16.0 - t0.add(t3).magnitude_square();
        let b = 12.0 * p3.sub(p0).dot(t0.add(t3));
        let c = -36.0 * p3.sub(p0).magnitude_square();
        // Oracle: `linalg.quadratic_equation` never raises (returns 0-2
        // roots); unpacking raises ValueError when empty.
        let roots = crate::linalg::quadratic_equation(a, b, c, 1e-12);
        let alpha_plus = *roots.first().ok_or(GeoError::Value)?;
        // Oracle: `bspline.py` Vec3 is Cython — `/ 3.0` is reciprocal
        // multiply, not true division.
        let p1 = p0.add(t0.mul(alpha_plus).div(3.0));
        let p2 = p3.sub(t3.mul(alpha_plus).div(3.0));
        control_points.push(p1);
        control_points.push(p2);
        u += 3.0 * p1.sub(p0).magnitude();
        params.push(u);
    }
    control_points.push(*fit.last().ok_or(GeoError::Index)?);
    let mut knots = vec![0.0; 4];
    // Oracle: `params[-1]` IndexError on empty; bare `/` raises.
    let max_u = *params.last().ok_or(GeoError::Index)?;
    if max_u == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    for v in &params[..params.len().saturating_sub(1)] {
        let knot = v / max_u;
        knots.push(knot);
        knots.push(knot);
    }
    knots.extend(vec![1.0; 4]);
    // Oracle: bare assert on the knot count.
    if knots.len() as i64 != crate::bspline::required_knot_values(control_points.len() as i64, 4)? {
        return Err(GeoError::Assertion);
    }
    Ok((control_points, knots))
}

/// Mirrors `local_cubic_bspline_interpolation`.
pub fn local_cubic_interpolation(
    fit: &[Vec3],
    method: &str,
    tangents: Option<Vec<Vec3>>,
) -> Result<BSpline, GeoError> {
    let t = match tangents {
        // Oracle: `if tangents:` — an EMPTY list is falsy and falls back
        // to estimation (no error).
        Some(t) if !t.is_empty() => t,
        _ => crate::parametrize::estimate_tangents(fit, method, true)?,
    };
    let (cps, knots) = local_cubic_from_tangents(fit, &t)?;
    BSpline::new(cps, 4, Some(knots), None)
}

/// `np.searchsorted(a, v, side="right")`: first index with `a[i] > v`.
fn searchsorted_right(a: &[f64], v: f64) -> usize {
    let (mut lo, mut hi) = (0usize, a.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if v < a[mid] {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}

/// Mirrors `to_homogeneous_points` (numpy-free).
pub fn to_homogeneous(cps: &[Vec3], weights: &[f64]) -> Vec<[f64; 4]> {
    let w = if weights.is_empty() {
        vec![1.0; cps.len()]
    } else {
        weights.to_vec()
    };
    cps.iter()
        .zip(w.iter())
        .map(|(v, w)| [v.x * w, v.y * w, v.z * w, *w])
        .collect()
}

/// Mirrors `from_homogeneous_points` (Cython `Vec3 / w` reciprocal-mul).
pub fn from_homogeneous(hg: &[[f64; 4]]) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    let mut points = Vec::with_capacity(hg.len());
    let mut weights = Vec::with_capacity(hg.len());
    for h in hg {
        // Oracle: `float(point[3])`, `Vec3(point[:3]) / w`.
        weights.push(h[3]);
        points.push(Vec3::from_xyz(h[0], h[1], h[2]).div(h[3]));
    }
    Ok((points, weights))
}

/// Mirrors `degree_elevation(spline, t)` (NURBS Book A5.9, numpy-free).
/// `t < 1` returns the input unchanged (same object in the oracle; here
/// a clone — identity is Python reference semantics, not portable).
pub fn degree_elevation(
    cps: &[Vec3],
    order: i64,
    knots: &[f64],
    weights: &[f64],
    t: i64,
) -> Result<(Vec<Vec3>, i64, Vec<f64>, Vec<f64>), GeoError> {
    if t < 1 {
        return Ok((cps.to_vec(), order, knots.to_vec(), weights.to_vec()));
    }
    let p = order - 1;
    let dim = if weights.is_empty() { 3 } else { 4 };
    // Pw rows: homogeneous or plain xyz.
    let pw: Vec<Vec<f64>> = if weights.is_empty() {
        cps.iter().map(|v| vec![v.x, v.y, v.z]).collect()
    } else {
        to_homogeneous(cps, weights).iter().map(|h| h.to_vec()).collect()
    };
    let u = knots.to_vec();
    let n = pw.len() as i64 - 1;
    let m = n + p + 1;
    let ph = p + t;
    let ph2 = ph / 2;
    // Over-allocated work buffers like the oracle.
    let size_q = pw.len() * (2 + t as usize);
    let size_u = (m * (2 + t)) as usize;
    let mut qw = vec![vec![0.0; dim]; size_q];
    let mut uh = vec![0.0; size_u];
    let mut bezalfs = vec![vec![0.0; (p + 1).max(0) as usize]; (p + t + 1).max(0) as usize];
    let mut bpts = vec![vec![0.0; dim]; (p + 1).max(0) as usize];
    let mut ebpts = vec![vec![0.0; dim]; (p + t + 1).max(0) as usize];
    let mut nextbpts = vec![vec![0.0; dim]; (p - 1).max(0) as usize];
    let mut alfs = vec![0.0; (p - 1).max(0) as usize];
    let binom = |k: i64, i: i64| -> f64 {
        if i > k || i < 0 || k < 0 {
            return 0.0;
        }
        // Oracle `linalg.binomial_coefficient`: exact factorials as
        // floats, `0.0` when `i > k`.
        crate::linalg::binomial_coefficient(k, i)
    };
    bezalfs[0][0] = 1.0;
    bezalfs[ph as usize][p as usize] = 1.0;
    for i in 1..=ph2 {
        // Oracle: `1.0 / binom` raises ZeroDivisionError when 0.
        let inv = 1.0 / binom(ph, i);
        if !inv.is_finite() {
            return Err(GeoError::ZeroDivision);
        }
        let mpi = p.min(i);
        let mut j = 0.max(i - t);
        while j <= mpi {
            bezalfs[i as usize][j as usize] = inv * binom(p, j) * binom(t, i - j);
            j += 1;
        }
    }
    for i in (ph2 + 1)..ph {
        let mpi = p.min(i);
        let mut j = 0.max(i - t);
        while j <= mpi {
            bezalfs[i as usize][j as usize] = bezalfs[(ph - i) as usize][(p - j) as usize];
            j += 1;
        }
    }
    let mut mh = ph;
    let mut kind = ph + 1;
    let mut r = -1i64;
    let (mut a, mut b) = (p, p + 1);
    let mut cind = 1i64;
    let mut ua = u[0];
    qw[0] = pw[0].clone();
    for i in 0..=ph as usize {
        uh[i] = ua;
    }
    for i in 0..=(p as usize) {
        bpts[i] = pw[i].clone();
    }
    let at = |v: &[f64], i: i64| -> Result<f64, GeoError> {
        v.get(i as usize).copied().ok_or(GeoError::Index)
    };
    while b < m {
        let mut i = b;
        while b < m && u[b as usize] == u[(b + 1) as usize] {
            b += 1;
        }
        let mul = b - i + 1;
        mh += mul + t;
        let ub = u[b as usize];
        let oldr = r;
        r = p - mul;
        let lbz = if oldr > 0 { (oldr + 2) / 2 } else { 1 };
        let rbz = if r > 0 { ph - (r + 1) / 2 } else { ph };
        if r > 0 {
            let numer = ub - ua;
            let mut k = p;
            while k > mul {
                // Oracle: bare `/` raises on zero denominator.
                let denom = at(&u, a + k)? - ua;
                if denom == 0.0 {
                    return Err(GeoError::ZeroDivision);
                }
                alfs[(k - mul - 1) as usize] = numer / denom;
                if k == 0 {
                    break;
                }
                k -= 1;
            }
            for j in 1..=r {
                let save = r - j;
                let s = mul + j;
                let mut k = p;
                loop {
                    let ai = alfs[(k - s) as usize];
                    let row = bpts[k as usize]
                        .iter()
                        .zip(bpts[(k - 1) as usize].iter())
                        .map(|(x, y)| ai * x + (1.0 - ai) * y)
                        .collect();
                    bpts[k as usize] = row;
                    if k == s {
                        break;
                    }
                    k -= 1;
                }
                nextbpts[save as usize] = bpts[p as usize].clone();
            }
        }
        let mut i = lbz;
        while i <= ph {
            for d in ebpts[i as usize].iter_mut() {
                *d = 0.0;
            }
            let mpi = p.min(i);
            let mut j = 0.max(i - t);
            while j <= mpi {
                let row: Vec<f64> = ebpts[i as usize]
                    .iter()
                    .zip(bpts[j as usize].iter())
                    .map(|(x, y)| x + bezalfs[i as usize][j as usize] * y)
                    .collect();
                ebpts[i as usize] = row;
                j += 1;
            }
            i += 1;
        }
        if oldr > 1 {
            let mut first = kind - 2;
            let mut last = kind;
            let den = ub - ua;
            let bet = (ub - at(&uh, kind - 1)?) / den;
            for tr in 1..oldr {
                let mut ii = first;
                let mut jj = last;
                let mut kj = jj - kind + 1;
                while jj - ii > tr {
                    if ii < cind {
                        let alf = (ub - at(&uh, ii)?) / (ua - at(&uh, ii)?);
                        let row: Vec<f64> = qw[ii as usize]
                            .iter()
                            .zip(qw[(ii - 1) as usize].iter())
                            .map(|(x, y)| alf * x + (1.0 - alf) * y)
                            .collect();
                        qw[ii as usize] = row;
                    }
                    if jj >= lbz {
                        if jj - tr <= kind - ph + oldr {
                            let gam = (ub - at(&uh, jj - tr)?) / den;
                            let row: Vec<f64> = ebpts[kj as usize]
                                .iter()
                                .zip(ebpts[(kj + 1) as usize].iter())
                                .map(|(x, y)| gam * x + (1.0 - gam) * y)
                                .collect();
                            ebpts[kj as usize] = row;
                        } else {
                            let row: Vec<f64> = ebpts[kj as usize]
                                .iter()
                                .zip(ebpts[(kj + 1) as usize].iter())
                                .map(|(x, y)| bet * x + (1.0 - bet) * y)
                                .collect();
                            ebpts[kj as usize] = row;
                        }
                    }
                    ii += 1;
                    jj -= 1;
                    kj -= 1;
                }
                first -= 1;
                last += 1;
            }
        }
        if a != p {
            let i = ph - oldr;
            for k in 0..i {
                uh[(kind + k) as usize] = ua;
            }
            kind += i;
        }
        let mut j = lbz;
        while j <= rbz {
            qw[cind as usize] = ebpts[j as usize].clone();
            cind += 1;
            j += 1;
        }
        if b < m {
            for j in 0..r {
                bpts[j as usize] = nextbpts[j as usize].clone();
            }
            for j in r..=p {
                bpts[j as usize] = pw[(b - p + j) as usize].clone();
            }
            a = b;
            b += 1;
            ua = ub;
        } else {
            for i in 0..=ph as usize {
                uh[(kind + i as i64) as usize] = ub;
            }
        }
        let _ = &mut i;
    }
    let nh = mh - ph - 1;
    let count_cpts = (nh + 1) as usize;
    let order = (ph + 1) as usize;
    let (cpoints, weights) = if dim == 4 {
        let mut cpoints = vec![];
        let mut weights = vec![];
        for row in qw.iter().take(count_cpts) {
            let w = row[3];
            // Oracle: `p / w` true division per component.
            cpoints.push(Vec3::from_xyz(row[0] / w, row[1] / w, row[2] / w));
            weights.push(w);
        }
        (cpoints, weights)
    } else {
        (
            qw.iter()
                .take(count_cpts)
                .map(|row| Vec3::from_xyz(row[0], row[1], row[2]))
                .collect(),
            vec![],
        )
    };
    let knot_len = count_cpts + order;
    Ok((cpoints, order as i64, uh.into_iter().take(knot_len).collect(), weights))
}

/// Mirrors `split_bspline` (numpy-free).
pub fn split_bspline(
    cps: &[Vec3],
    order: i64,
    knots: &[f64],
    weights: &[f64],
    t: f64,
) -> Result<(BSpline, BSpline), GeoError> {
    const TOL: f64 = 1e-12;
    let max_t = *knots.last().ok_or(GeoError::Index)?;
    if t < TOL {
        return Err(GeoError::Value);
    }
    if t > max_t - TOL {
        return Err(GeoError::Value);
    }
    // Oracle: `np.full(order, t)` refined in, then `searchsorted(right)`.
    let mut refined = BSpline::new(
        cps.to_vec(),
        order,
        Some(knots.to_vec()),
        if weights.is_empty() { None } else { Some(weights.to_vec()) },
    )?;
    for _ in 0..order {
        refined = refined.insert_knot(t)?;
    }
    let knots = refined.knot_list();
    let span = searchsorted_right(&knots, t);
    let knots1 = knots[..span].to_vec();
    let mut knots2 = vec![t; order as usize];
    knots2.extend_from_slice(&knots[span..]);
    let split_index = knots1.len() as i64 - order;
    if split_index < 0 {
        return Err(GeoError::Value);
    }
    let (cps1, cps2) = (
        refined.control_points()[..split_index as usize].to_vec(),
        refined.control_points()[split_index as usize..].to_vec(),
    );
    let (w1, w2) = if weights.is_empty() {
        (vec![], vec![])
    } else {
        let w = refined.weight_list();
        (
            w[..split_index as usize].to_vec(),
            w[split_index as usize..].to_vec(),
        )
    };
    Ok((
        BSpline::new(cps1, order, Some(knots1), if w1.is_empty() { None } else { Some(w1) })?,
        BSpline::new(cps2, order, Some(knots2), if w2.is_empty() { None } else { Some(w2) })?,
    ))
}

/// Mirrors `point_inversion` (Newton's method, numpy-free).
pub fn point_inversion(
    spline: &BSpline,
    point: Vec3,
    epsilon: f64,
    max_iterations: i64,
    init: i64,
) -> Result<f64, GeoError> {
    let max_t = spline.max_t()?;
    let mut prev_distance = f64::INFINITY;
    let mut u = max_t / 2.0;
    // Oracle: `np.linspace(0, max_t, init, endpoint=True)`.
    let t = crate::constructions::linspace(0.0, max_t, init);
    for u1 in &t {
        let p = spline.point(*u1)?;
        let distance = point.distance(p);
        if distance < prev_distance {
            u = *u1;
            prev_distance = distance;
        }
    }
    let mut no_progress = 0i64;
    for _ in 0..max_iterations.max(0) {
        // Oracle: `spline.derivative(u, n=1)` -> [point, 1st derivative].
        let ders = spline.derivative(u, 1)?;
        let (p, dpdu) = (ders[0], ders[1]);
        let diff = p.sub(point);
        let distance = diff.magnitude();
        if distance < epsilon {
            break;
        }
        // Oracle: `math.isclose(prev, distance)` DEFAULT tolerances.
        if crate::ocs::py_isclose(prev_distance, distance, 0.0) {
            no_progress += 1;
            if no_progress > 2 {
                break;
            }
        } else {
            no_progress = 0;
        }
        prev_distance = distance;
        // Oracle: bare `/` raises on a zero denominator.
        let denom = dpdu.dot(dpdu);
        if denom == 0.0 {
            return Err(GeoError::ZeroDivision);
        }
        u -= diff.dot(dpdu) / denom;
        if u < 0.0 {
            u = 0.0;
        } else if u > max_t {
            u = max_t;
        }
    }
    Ok(u)
}

/// Mirrors `Measurement` (approximation-based, numpy-free).
pub struct Measurement {
    max_t: f64,
    params: Vec<f64>,
    distances: Vec<f64>,
    offsets: Vec<f64>,
    extmin: Vec3,
    extmax: Vec3,
}

impl Measurement {
    pub fn new(spline: &BSpline, segments: i64) -> Result<Measurement, GeoError> {
        // Oracle: `int(segments)`, `< 1` raises ValueError.
        if segments < 1 {
            return Err(GeoError::Value);
        }
        let max_t = spline.max_t()?;
        // Oracle: `np.linspace(0, max_t, segments+1, endpoint=True)`.
        let params = crate::constructions::linspace(0.0, max_t, segments + 1);
        let points: Vec<Vec3> =
            params.iter().map(|t| spline.point(*t)).collect::<Result<_, _>>()?;
        // Oracle: BoundingBox over the points.
        let mut lo = Vec3::from_xyz(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut hi = Vec3::from_xyz(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in &points {
            lo = Vec3::from_xyz(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Vec3::from_xyz(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
        // Oracle: distances[0] = 0 (prev == points[0]), then cumsum.
        let mut distances = vec![0.0; points.len()];
        let mut prev = points[0];
        for (i, p) in points.iter().enumerate() {
            distances[i] = prev.distance(*p);
            prev = *p;
        }
        let mut offsets = vec![0.0; distances.len()];
        let mut acc = 0.0;
        for (i, d) in distances.iter().enumerate() {
            acc += d;
            offsets[i] = acc;
        }
        Ok(Measurement { max_t, params, distances, offsets, extmin: lo, extmax: hi })
    }

    pub fn length(&self) -> f64 {
        *self.offsets.last().unwrap_or(&0.0)
    }

    pub fn extents(&self) -> (Vec3, Vec3) {
        (self.extmin, self.extmax)
    }

    pub fn distance(&self, t: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= self.max_t {
            return self.length();
        }
        // Oracle: `searchsorted(params, t, right)`, then params[index],
        // params[index+1] (IndexError past the end propagates).
        let index = searchsorted_right(&self.params, t);
        let t1 = self.params[index];
        let t2 = self.params[index + 1];
        self.offsets[index] + self.distances[index + 1] * (t - t1) / (t2 - t1)
    }

    pub fn param_at(&self, distance: f64) -> f64 {
        // Oracle: `searchsorted(offsets, distance, right)`; `<= 0` -> 0.0;
        // `>= len(params)` -> max_t.
        let index = searchsorted_right(&self.offsets, distance);
        if index == 0 {
            return 0.0;
        }
        if index >= self.params.len() {
            return self.max_t;
        }
        let prev = index - 1;
        self.params[prev]
            + (self.params[index] - self.params[prev]) * ((distance - self.offsets[prev]) / self.distances[index])
    }

    pub fn divide(&self, count: i64) -> Result<Vec<f64>, GeoError> {
        if count < 1 {
            return Err(GeoError::Value);
        }
        let total = self.length();
        let seg = total / count as f64;
        let mut distance = seg;
        let mut out = vec![];
        while distance < total {
            let t = self.param_at(distance);
            // Oracle: `math.isclose(max_t, t)` DEFAULT tolerances.
            if !crate::ocs::py_isclose(self.max_t, t, 0.0) {
                out.push(t);
            }
            distance += seg;
        }
        Ok(out)
    }
}

/// Mirrors `required_fit_points`.
pub fn required_fit_points(order: i64, tangents: bool) -> i64 {
    let order = if tangents { order - 2 } else { order };
    order.max(2)
}

/// Mirrors `required_control_points`.
pub fn required_control_points(order: i64) -> i64 {
    order.max(2)
}

fn py_isclose_rel(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
}

impl BSpline {
    /// Mirrors `BSpline.points`.
    pub fn points(&self, t: &[f64]) -> Result<Vec<Vec3>, GeoError> {
        t.iter().map(|t| self.point(*t)).collect()
    }

    /// Mirrors `BSpline.derivatives`.
    pub fn derivatives(&self, t: &[f64], n: i64) -> Result<Vec<Vec<Vec3>>, GeoError> {
        t.iter().map(|t| self.derivative(*t, n)).collect()
    }

    /// Mirrors `BSpline.bezier_decomposition` (NURBS Book A5.6).
    pub fn bezier_decomposition(&self) -> Result<Vec<Vec<Vec3>>, GeoError> {
        if self.is_rational() || !self.is_clamped() {
            return Err(GeoError::Type);
        }
        let n = self.count() - 1;
        let p = self.degree();
        let knots = self.knot_list();
        let cps = &self.cps;
        let mut alphas = vec![0.0; knots.len()];
        let m = n + p + 1;
        let mut a = p;
        let mut b = p + 1;
        let mut bezier: Vec<Vec3> = cps[..((p + 1) as usize).min(cps.len())].to_vec();
        let mut out = vec![];
        let at = |len: usize, i: i64| -> Result<usize, GeoError> {
            let j = if i < 0 { i + len as i64 } else { i };
            if j < 0 || j >= len as i64 {
                Err(GeoError::Index)
            } else {
                Ok(j as usize)
            }
        };
        let ku = |i: i64| -> Result<f64, GeoError> { Ok(knots[at(knots.len(), i)?]) };

        while b < m {
            let mut next = vec![Vec3::new(); (p + 1) as usize];
            let i = b;
            while b < m && py_isclose_rel(ku(b + 1)?, ku(b)?) {
                b += 1;
            }
            let mult = b - i + 1;
            if mult < p {
                let numer = ku(b)? - ku(a)?;
                let mut j = p;
                while j > mult {
                    let d = ku(a + j)? - ku(a)?;
                    if d == 0.0 {
                        return Err(GeoError::ZeroDivision);
                    }
                    let ai = at(alphas.len(), j - mult - 1)?;
                    alphas[ai] = numer / d;
                    j -= 1;
                }
                let r = p - mult;
                for j in 1..=r {
                    let save = r - j;
                    let s = mult + j;
                    let mut k = p;
                    while k >= s {
                        let alpha = alphas[at(alphas.len(), k - s)?];
                        let (ik, ik1) = (at(bezier.len(), k)?, at(bezier.len(), k - 1)?);
                        bezier[ik] = bezier[ik].mul(alpha).add(bezier[ik1].mul(1.0 - alpha));
                        k -= 1;
                    }
                    if b < m {
                        let ns = at(next.len(), save)?;
                        next[ns] = bezier[at(bezier.len(), p)?];
                    }
                }
            }
            out.push(bezier.clone());
            if b < m {
                for i in (p - mult)..=p {
                    let ni = at(next.len(), i)?;
                    next[ni] = cps[at(cps.len(), b - p + i)?];
                }
                a = b;
                b += 1;
                bezier = next;
            }
        }
        Ok(out)
    }

    /// Mirrors `BSpline.approximation_params`.
    pub fn approximation_params(&self, level: i64) -> Result<Vec<f64>, GeoError> {
        let mut params = crate::parametrize::create_t_vector(&self.cps, "chord")?;
        if params.is_empty() {
            return Ok(params);
        }
        let max_t = self.max_t()?;
        if max_t != 1.0 {
            params = params.iter().map(|p| p * max_t).collect();
        }
        for _ in 0..(level - 1).max(0) {
            params = subdivide_params(&params)?;
        }
        Ok(params)
    }

    /// Mirrors `BSpline.cubic_bezier_approximation`.
    pub fn cubic_bezier_approximation(
        &self,
        level: i64,
        segments: Option<i64>,
    ) -> Result<Vec<crate::bezier::Bezier>, GeoError> {
        let points = match segments {
            None => self.points(&self.approximation_params(level)?)?,
            Some(n) => self.approximate(n)?,
        };
        crate::parametrize::cubic_bezier_curves(&points)
    }

    /// Mirrors `BSpline.ellipse_approximation`.
    pub fn ellipse_approximation(
        ellipse: &crate::ellipse::EllipseGeom,
        num: i64,
    ) -> Result<BSpline, GeoError> {
        let pts = ellipse.vertices(&ellipse.params(num)?)?;
        crate::interpolate::global(&pts, 2, None, "chord")
    }

    /// Mirrors `BSpline.arc_approximation`.
    pub fn arc_approximation(
        arc: &crate::constructions::Arc,
        num: i64,
    ) -> Result<BSpline, GeoError> {
        let pts: Vec<Vec3> = arc
            .vertices(&arc.angles(num)?)
            .into_iter()
            .map(|(x, y)| Vec3::from_xyz(x, y, 0.0))
            .collect();
        crate::interpolate::global(&pts, 2, None, "chord")
    }
}

/// Mirrors `fit_points_to_cad_cv`.
pub fn fit_points_to_cad_cv(
    points: &[Vec3],
    tangents: Option<&[Vec3]>,
) -> Result<BSpline, GeoError> {
    if points.len() < 2 {
        return Err(GeoError::Value);
    }
    let Some(t) = tangents else {
        let (cps, knots) = crate::interpolate::cad_fit_points(points)?;
        return BSpline::new(cps, 4, Some(knots), None);
    };
    let (m1, m2) = crate::parametrize::estimate_end_tangent_magnitude(points, "chord")?;
    let (first, last) = (t.first().ok_or(GeoError::Index)?, t.last().ok_or(GeoError::Index)?);
    let norm = |v: &Vec3, length: f64| -> Result<Vec3, GeoError> {
        let mag = v.magnitude();
        if mag == 0.0 {
            return Err(GeoError::ZeroDivision);
        }
        Ok(v.normalize(length))
    };
    let (s, e) = (norm(first, m1)?, norm(last, m2)?);
    crate::interpolate::global(points, 3, Some(vec![s, e]), "chord")
}

/// Mirrors `bezier_to_bspline` (quadratic curves are elevated to cubic).
pub fn bezier_to_bspline(curves: &[crate::bezier::Bezier]) -> Result<BSpline, GeoError> {
    let mut all: Vec<Vec<Vec3>> = Vec::with_capacity(curves.len());
    for c in curves {
        let pts = c.control_points();
        if pts.len() >= 4 {
            all.push(pts);
            continue;
        }
        if pts.len() != 3 {
            return Err(GeoError::Value);
        }
        let (start, control, end) = (pts[0], pts[1], pts[2]);
        all.push(vec![
            start,
            start.add(control.sub(start).mul(2.0).div(3.0)),
            end.add(control.sub(end).mul(2.0).div(3.0)),
            end,
        ]);
    }
    if all.is_empty() {
        return Err(GeoError::Value);
    }
    let mut cps = all[0].clone();
    for c in &all[1..] {
        cps.extend_from_slice(&c[1..]);
    }
    let mut knots = vec![0.0; 4];
    let n = all.len();
    for k in 1..n {
        knots.extend([k as f64; 3]);
    }
    knots.extend([n as f64; 4]);
    BSpline::new(cps, 4, Some(knots), None)
}

/// Mirrors `fit_points_to_cubic_bezier`.
pub fn fit_points_to_cubic_bezier(points: &[Vec3]) -> Result<BSpline, GeoError> {
    if points.len() < 2 {
        return Err(GeoError::Value);
    }
    bezier_to_bspline(&crate::parametrize::cubic_bezier_curves(points)?)
}
