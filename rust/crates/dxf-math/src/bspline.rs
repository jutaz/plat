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
        let weights = weights.unwrap_or_default();
        if !weights.is_empty() && weights.len() as i64 != count {
            return Err(GeoError::Value);
        }
        if knots.len() as i64 != order + count {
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
        if self.knot(p)? == 0.0 {
            Ok(self.bisect_right(u, p.max(0) as usize, count.max(0) as usize) as i64 - 1)
        } else {
            let mut span: i64 = 0;
            while self.knot(span)? <= u && span < count {
                span += 1;
            }
            Ok(span - 1)
        }
    }

    pub fn basis_funcs(&self, span: i64, u: f64) -> Result<Vec<f64>, GeoError> {
        let order = self.order.max(0) as usize;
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
        Ok(self.apply_weights(&n, span))
    }

    fn apply_weights(&self, n: &[f64], span: i64) -> Vec<f64> {
        if self.weights.is_empty() {
            return n.to_vec();
        }
        self.span_weighting(n, span)
    }

    pub fn span_weighting(&self, nbasis: &[f64], span: i64) -> Vec<f64> {
        // Oracle: `weights[span - order + 1 : span + 1]` with Python slice
        // semantics (negative start wraps once; over-long end truncates;
        // a short slice returns `nbasis` unchanged).
        let size = nbasis.len();
        let len = self.weights.len() as i64;
        let mut start = span - self.order + 1;
        let mut end = span + 1;
        if start < 0 {
            start += len;
        }
        if end > len {
            end = len;
        }
        if start < 0 || start >= end || (end - start) as usize != size {
            return nbasis.to_vec();
        }
        let weights = &self.weights[start as usize..end as usize];
        let products: Vec<f64> =
            nbasis.iter().zip(weights.iter()).map(|(a, b)| a * b).collect();
        let s: f64 = products.iter().sum();
        if s == 0.0 {
            nbasis.to_vec()
        } else {
            products.iter().map(|p| p / s).collect()
        }
    }

    pub fn basis_funcs_derivatives(
        &self,
        span: i64,
        u: f64,
        n: i64,
    ) -> Result<Vec<Vec<f64>>, GeoError> {
        // Oracle: `n = min(n, p)` up front; the triangle below always
        // executes (and can raise) even when the final slice is empty.
        let order = self.order.max(0) as usize;
        let p = self.degree().max(0) as i64;
        let nn = n.min(p);
        let mut ndu = vec![vec![1.0; order]; order];
        let (mut left, mut right) = (vec![1.0; order], vec![1.0; order]);
        for j in 1..order {
            // Oracle: `max(0, ...)` clamps (no negative wraparound here).
            left[j] = u - self.knot((span + 1 - j as i64).max(0))?;
            right[j] = self.knot(span + j as i64)? - u;
            let mut saved = 0.0;
            for r in 0..j {
                ndu[j][r] = right[r + 1] + left[j - r];
                // Oracle: float division raises on a zero denominator.
                if ndu[j][r] == 0.0 {
                    return Err(GeoError::ZeroDivision);
                }
                let temp = ndu[r][j - 1] / ndu[j][r];
                ndu[r][j] = saved + right[r + 1] * temp;
                saved = left[j - r] * temp;
            }
            ndu[j][j] = saved;
        }
        let p = p as usize;
        let mut der = vec![vec![0.0; order]; order];
        for j in 0..order {
            der[0][j] = ndu[j][p.min(order.saturating_sub(1))];
        }
        let mut a = vec![vec![1.0; order]; 2];
        for r in 0..order {
            let (mut s1, mut s2) = (0usize, 1usize);
            a[0][0] = 1.0;
            // Signed range: empty when `nn < 1`, exactly like the oracle.
            for k in 1..=nn {
                let rk = r as i64 - k;
                let pk = p as i64 - k;
                let mut d = 0.0;
                if r as i64 >= k {
                    let denom = ndu[(pk + 1) as usize][rk as usize];
                    if denom == 0.0 {
                        return Err(GeoError::ZeroDivision);
                    }
                    a[s2][0] = a[s1][0] / denom;
                    d = a[s2][0] * ndu[rk as usize][pk as usize];
                }
                let j1 = if rk >= -1 { 1 } else { -rk };
                let j2 = if (r as i64 - 1) <= pk {
                    k - 1
                } else {
                    p as i64 - r as i64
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
                    a[s2][k as usize] = -a[s1][k as usize - 1] / denom;
                    d += a[s2][k as usize] * ndu[r][pk as usize];
                }
                der[k as usize][r] = d;
                std::mem::swap(&mut s1, &mut s2);
            }
        }
        let mut r = p as f64;
        for k in 1..=nn.max(0) {
            for row in der[k as usize].iter_mut() {
                *row *= r;
            }
            r *= p as f64 - k as f64;
        }
        // Oracle: `derivatives[:n + 1]` (negative slices clamp to empty).
        Ok(der.into_iter().take((nn + 1).max(0) as usize).collect())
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

/// Recursive `bspline_basis` with memoization. Knot indexing mirrors Python
/// (negative wraps, out-of-range raises); negative degree cannot terminate
/// in the oracle either and surfaces as `RecursionError` here.
pub fn bspline_basis(
    u: f64,
    index: i64,
    degree: i64,
    knots: &[f64],
) -> Result<f64, GeoError> {
    fn at(knots: &[f64], i: i64) -> Result<f64, GeoError> {
        knots.get(py_idx(knots.len(), i)?).copied().ok_or(GeoError::Index)
    }
    fn n(
        u: f64,
        i: i64,
        p: i64,
        knots: &[f64],
        cache: &mut HashMap<(i64, i64), f64>,
        depth: i64,
    ) -> Result<f64, GeoError> {
        if depth > 1000 {
            return Err(GeoError::Recursion);
        }
        if let Some(v) = cache.get(&(i, p)) {
            return Ok(*v);
        }
        if p < 0 {
            return Err(GeoError::Recursion);
        }
        let v = if p == 0 {
            if at(knots, i)? <= u && u < at(knots, i + 1)? {
                1.0
            } else {
                0.0
            }
        } else {
            let d1 = at(knots, i + p)? - at(knots, i)?;
            let f1 = if d1 != 0.0 {
                (u - at(knots, i)?) / d1 * n(u, i, p - 1, knots, cache, depth + 1)?
            } else {
                0.0
            };
            let d2 = at(knots, i + p + 1)? - at(knots, i + 1)?;
            let f2 = if d2 != 0.0 {
                (at(knots, i + p + 1)? - u) / d2 * n(u, i + 1, p - 1, knots, cache, depth + 1)?
            } else {
                0.0
            };
            f1 + f2
        };
        cache.insert((i, p), v);
        Ok(v)
    }
    n(u, index, degree, knots, &mut HashMap::new(), 0)
}

/// Mirrors `bspline_basis_vector` (the `assert` becomes `AssertionError`).
pub fn bspline_basis_vector(
    u: f64,
    count: i64,
    degree: i64,
    knots: &[f64],
) -> Result<Vec<f64>, GeoError> {
    if knots.len() as i64 != count + degree + 1 {
        return Err(GeoError::Assertion);
    }
    let mut basis: Vec<f64> = Vec::with_capacity(count.max(0) as usize);
    for i in 0..count.max(0) {
        basis.push(bspline_basis(u, i, degree, knots)?);
    }
    if crate::ocs::py_isclose(u, knots.last().copied().ok_or(GeoError::Index)?, 0.0) {
        if let Some(last) = basis.last_mut() {
            *last = 1.0;
        }
    }
    Ok(basis)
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
        let u = if crate::ocs::py_isclose(u, self.basis.max_t()?, 0.0) {
            self.basis.max_t()?
        } else {
            u
        };
        let p = self.basis.degree().max(0);
        let span = self.basis.find_span(u)?;
        let n = self.basis.basis_funcs(span, u)?;
        let mut acc = Vec3::new();
        for (i, b) in n.iter().enumerate() {
            acc = acc.add(self.at(span - p + i as i64)?.mul(*b));
        }
        Ok(acc)
    }

    pub fn derivative(&self, u: f64, n: i64) -> Result<Vec<Vec3>, GeoError> {
        let u = if crate::ocs::py_isclose(u, self.basis.max_t()?, 0.0) {
            self.basis.max_t()?
        } else {
            u
        };
        let p = self.basis.degree().max(0);
        let span = self.basis.find_span(u)?;
        let ders = self.basis.basis_funcs_derivatives(span, u, n)?;
        // Oracle loops `for k in range(n + 1)` over the *original* `n`
        // (not the `min(n, p)` used inside), so `n > degree` raises
        // IndexError here instead of truncating.
        if n < 0 {
            return Ok(vec![]);
        }
        let row = |k: usize| ders.get(k).ok_or(GeoError::Index);
        if !self.basis.weights.is_empty() {
            let mut ck = vec![];
            let mut wders = vec![];
            for k in 0..=(n as usize) {
                let rk = row(k)?;
                let (mut v, mut wder) = (Vec3::new(), 0.0);
                for j in 0..=(p as usize) {
                    let index = span - p + j as i64;
                    let bw = rk.get(j).copied().ok_or(GeoError::Index)?
                        * self.basis.weights[py_idx(self.basis.weights.len(), index)?];
                    v = v.add(self.at(index)?.mul(bw));
                    wder += bw;
                }
                ck.push(v);
                wders.push(wder);
            }
            let mut out: Vec<Vec3> = vec![];
            for (k, v) in ck.into_iter().enumerate() {
                let mut v = v;
                for i in 1..=k {
                    v = v.sub(out[k - i].mul(binom_float(k, i) * wders[i]));
                }
                // Pure-Python `Vec3.__truediv__` is true division.
                out.push(v.div_exact(wders[0]));
            }
            return Ok(out);
        }
        let mut out = vec![];
        for k in 0..=(n as usize) {
            let rk = row(k)?;
            let mut acc = Vec3::new();
            for j in 0..=(p as usize) {
                acc = acc.add(
                    self.at(span - p + j as i64)?
                        .mul(rk.get(j).copied().ok_or(GeoError::Index)?),
                );
            }
            out.push(acc);
        }
        Ok(out)
    }
}
