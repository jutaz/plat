//! Python `random` module surface on top of `dxf_math::pyrandom::Mt19937`.

use crate::pyerr::{PyErr, PyResult};
use dxf_math::pyrandom::Mt19937;

pub struct Rand(Mt19937);

impl Rand {
    /// `random.seed(n)` for a non-negative int seed.
    pub fn seed(n: u64) -> Rand {
        Rand(Mt19937::seed_int(n as u128, 64 - n.leading_zeros()))
    }

    /// `random.random()`
    pub fn random(&mut self) -> f64 {
        let a = (self.0.genrand_u32() >> 5) as f64;
        let b = (self.0.genrand_u32() >> 6) as f64;
        (a * 67108864.0 + b) * (1.0 / 9007199254740992.0)
    }

    /// `random.randrange(0, n)` / `randrange(n)`
    pub fn randrange(&mut self, n: i64) -> PyResult<i64> {
        if n <= 0 {
            return Err(PyErr::Value);
        }
        Ok(self.0.randbelow(n as u128) as i64)
    }

    /// `random.randint(0, 1)`
    pub fn randint01(&mut self) -> i64 {
        self.0.randbelow(2) as i64
    }

    /// `random.shuffle(x)`
    pub fn shuffle<T>(&mut self, x: &mut [T]) {
        for i in (1..x.len()).rev() {
            let j = self.0.randbelow(i as u128 + 1) as usize;
            x.swap(i, j);
        }
    }

    /// `random.choice(seq)` -> index
    pub fn choice(&mut self, len: usize) -> PyResult<usize> {
        if len == 0 {
            return Err(PyErr::Index);
        }
        Ok(self.0.randbelow(len as u128) as usize)
    }

    /// `random.choices(population, weights, k=k)` -> indices.
    pub fn choices(&mut self, weights: &[f64], k: usize) -> PyResult<Vec<usize>> {
        let mut cum = Vec::with_capacity(weights.len());
        let mut acc = 0.0;
        for (i, w) in weights.iter().enumerate() {
            acc = if i == 0 { *w } else { acc + w };
            cum.push(acc);
        }
        let total = *cum.last().ok_or(PyErr::Index)? + 0.0;
        if total <= 0.0 || !total.is_finite() {
            return Err(PyErr::Value);
        }
        let hi0 = cum.len() - 1;
        let mut out = Vec::with_capacity(k);
        for _ in 0..k {
            let x = self.random() * total;
            let (mut lo, mut hi) = (0usize, hi0);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if x < cum[mid] {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            out.push(lo);
        }
        Ok(out)
    }
}
