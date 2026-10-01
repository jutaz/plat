//! Bit-faithful replication of the CPython `random` pieces that seed
//! `k_means`: MT19937 seeded from a non-negative int (little-endian
//! 32-bit words through `init_by_array`), `getrandbits`/`_randbelow`,
//! `sample` index draws, float hashing (`_Py_HashDouble`) and tuple
//! hashing (for `hash(Vec3)` in the convergence check).
//!
//! Only non-negative int seeds are supported; the parity test pins the
//! seed this way. Verified against live-oracle probes in the unit
//! tests below.

const N: usize = 624;
const M: usize = 397;
const MATRIX_A: u32 = 0x9908b0df;
const UPPER_MASK: u32 = 0x80000000;
const LOWER_MASK: u32 = 0x7fffffff;

#[derive(Debug, Clone)]
pub struct Mt19937 {
    mt: [u32; N],
    index: usize,
}

impl Mt19937 {
    fn init_genrand(&mut self, s: u32) {
        self.mt[0] = s;
        for i in 1..N {
            self.mt[i] = 1812433253u32
                .wrapping_mul(self.mt[i - 1] ^ (self.mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        self.index = N;
    }

    /// Mirrors `_randommodule.c:init_by_array`.
    pub fn seed_words(key: &[u32]) -> Mt19937 {
        let mut rng = Mt19937 { mt: [0; N], index: N };
        rng.init_genrand(19650218);
        let keylen = key.len().max(1);
        let get = |j: usize| if key.is_empty() { 0 } else { key[j % key.len()] };
        let mut i = 1usize;
        let mut j = 0usize;
        let mut k = N.max(keylen);
        while k > 0 {
            rng.mt[i] = (rng.mt[i]
                ^ ((rng.mt[i - 1] ^ (rng.mt[i - 1] >> 30)).wrapping_mul(1664525)))
            .wrapping_add(get(j))
            .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= N {
                rng.mt[0] = rng.mt[N - 1];
                i = 1;
            }
            if j >= keylen {
                j = 0;
            }
            k -= 1;
        }
        let mut k = N - 1;
        while k > 0 {
            rng.mt[i] = (rng.mt[i]
                ^ ((rng.mt[i - 1] ^ (rng.mt[i - 1] >> 30)).wrapping_mul(1566083941)))
            .wrapping_sub(i as u32);
            i += 1;
            if i >= N {
                rng.mt[0] = rng.mt[N - 1];
                i = 1;
            }
            k -= 1;
        }
        rng.mt[0] = 0x80000000;
        rng.index = N;
        rng
    }

    /// Seed from a non-negative int: little-endian 32-bit words.
    pub fn seed_int(value: u128, used_bits: u32) -> Mt19937 {
        let words = ((used_bits + 31) / 32).max(1) as usize;
        let mut key = vec![0u32; words];
        let mut v = value;
        for w in key.iter_mut() {
            *w = (v & 0xffff_ffff) as u32;
            v >>= 32;
        }
        Mt19937::seed_words(&key)
    }

    fn twist(&mut self) {
        for i in 0..N {
            let x = (self.mt[i] & UPPER_MASK) | (self.mt[(i + 1) % N] & LOWER_MASK);
            let mut xa = x >> 1;
            if x & 1 != 0 {
                xa ^= MATRIX_A;
            }
            self.mt[i] = self.mt[(i + M) % N] ^ xa;
        }
        self.index = 0;
    }

    pub fn genrand_u32(&mut self) -> u32 {
        if self.index >= N {
            self.twist();
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c5680;
        y ^= (y << 15) & 0xefc60000;
        y ^= y >> 18;
        y
    }

    /// Mirrors `getrandbits(k)`: concatenated words, top k bits.
    pub fn getrandbits(&mut self, k: u32) -> u128 {
        if k == 0 {
            return 0;
        }
        let words = ((k - 1) / 32 + 1) as usize;
        let mut acc: u128 = 0;
        for _ in 0..words {
            acc = (acc << 32) | self.genrand_u32() as u128;
        }
        acc >> (words as u32 * 32 - k)
    }

    /// Mirrors `_randbelow(n)`.
    pub fn randbelow(&mut self, n: u128) -> u128 {
        debug_assert!(n > 0);
        let k = 128 - n.leading_zeros();
        loop {
            let r = self.getrandbits(k);
            if r < n {
                return r;
            }
        }
    }
}

/// Mirrors `random.sample(range(n), k)`: index draws in selection order.
pub fn sample_indices(rng: &mut Mt19937, n: usize, k: usize) -> Vec<usize> {
    let mut setsize = 21usize;
    if k > 5 {
        // `21 + 4 ** ceil(log(k*3, 4))` via float ops like the oracle.
        setsize += 4usize.pow(((k * 3) as f64).log(4.0).ceil() as u32);
    }
    let mut result = vec![0usize; k];
    if n <= setsize {
        let mut pool: Vec<usize> = (0..n).collect();
        for i in 0..k {
            let j = rng.randbelow((n - i) as u128) as usize;
            result[i] = pool[j];
            pool[j] = pool[n - i - 1];
        }
    } else {
        let mut selected = std::collections::HashSet::new();
        for i in 0..k {
            let mut j = rng.randbelow(n as u128) as usize;
            while !selected.insert(j) {
                j = rng.randbelow(n as u128) as usize;
            }
            result[i] = j;
        }
    }
    result
}

/// Mirrors `_Py_HashDouble` (modulus 2**61 - 1, no -1 result).
pub fn py_float_hash(v: f64) -> i64 {
    const MOD: u64 = (1 << 61) - 1;
    if v.is_nan() {
        return 0;
    }
    if v.is_infinite() {
        return if v > 0.0 { 314159 } else { -314159 };
    }
    if v == 0.0 {
        return 0;
    }
    let bits = v.abs().to_bits();
    // value = m_num / 2^53, exponent e (frexp form E = e + 53).
    let (mut m_num, e): (u128, i32) = if (bits >> 52) & 0x7ff == 0 {
        ((bits & ((1 << 52) - 1)) as u128, -1074)
    } else {
        (((bits & ((1 << 52) - 1)) | (1 << 52)) as u128, ((bits >> 52) & 0x7ff) as i32 - 1075)
    };
    const S: u32 = 53;
    let mut exp = e + S as i32;
    let mut x: u64 = 0;
    while m_num != 0 {
        x = ((x << 28) & MOD) | (x >> (61 - 28));
        m_num <<= 28;
        let y = (m_num >> S) as u64;
        m_num &= (1 << S) - 1;
        x = x.wrapping_add(y);
        if x >= MOD {
            x -= MOD;
        }
        exp -= 28;
    }
    let e = if exp >= 0 {
        (exp % 61) as u32
    } else {
        (60 - ((-1 - exp) % 61)) as u32
    };
    x = ((x << e) & MOD) | (x >> (61 - e));
    let sign = if v < 0.0 { -1i64 } else { 1i64 };
    let mut out = (x as i64).wrapping_mul(sign);
    if out == -1 {
        out = -2;
    }
    out
}

/// Mirrors CPython 3.12 `tuplehash` (simplified xxHash, no avalanche;
/// length mangled in at the end; all-ones maps to 1546275796).
pub fn py_tuple_hash(items: &[i64]) -> i64 {
    const P1: u64 = 11400714785074694791;
    const P2: u64 = 14029467366897019727;
    const P5: u64 = 2870177450012600261;
    let mut acc = P5;
    for h in items {
        acc = acc.wrapping_add((*h as u64).wrapping_mul(P2));
        acc = (acc << 31) | (acc >> 33);
        acc = acc.wrapping_mul(P1);
    }
    acc = acc.wrapping_add(items.len() as u64 ^ (P5 ^ 3527539));
    if acc == u64::MAX {
        return 1546275796;
    }
    acc as i64
}

/// `hash(Vec3)` = tuple hash of the three float hashes.
pub fn vec_hash(p: crate::Vec3) -> i64 {
    py_tuple_hash(&[py_float_hash(p.x), py_float_hash(p.y), py_float_hash(p.z)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bitlen(v: u128) -> u32 {
        128 - v.leading_zeros()
    }

    #[test]
    fn sample_matches_oracle_probes() {
        // (seed, sample(range(100),5), sample(range(10),3), sample(range(30),6))
        let probes: &[(u128, &[usize], &[usize], &[usize])] = &[
            (0, &[49, 97, 53, 5, 33], &[8, 7, 6], &[29, 25, 26, 9, 15, 11]),
            (1, &[17, 72, 97, 8, 32], &[1, 7, 8], &[15, 20, 12, 25, 6, 3]),
            (1234, &[99, 56, 14, 0, 11], &[9, 0, 1], &[3, 24, 11, 7, 0, 25]),
            (1 << 32, &[14, 44, 53, 2, 78], &[5, 8, 7], &[0, 4, 2, 26, 13, 16]),
            (
                1267650600228229401496703205383,
                &[53, 10, 41, 68, 71],
                &[5, 7, 4],
                &[23, 10, 13, 19, 3, 7],
            ),
        ];
        for (seed, a, b, c) in probes {
            let bl = if *seed == 0 { 0 } else { bitlen(*seed) };
            let mut rng = Mt19937::seed_int(*seed, bl);
            assert_eq!(&sample_indices(&mut rng, 100, 5), a, "seed {seed}");
            assert_eq!(&sample_indices(&mut rng, 10, 3), b, "seed {seed}");
            assert_eq!(&sample_indices(&mut rng, 30, 6), c, "seed {seed}");
        }
    }

    #[test]
    fn hashes_match_oracle_probes() {
        assert_eq!(py_float_hash(1.0), 1);
        assert_eq!(py_float_hash(0.5), 1152921504606846976);
        assert_eq!(py_tuple_hash(&[py_float_hash(1.0), py_float_hash(2.0), py_float_hash(3.0)]), 529344067295497451);
        assert_eq!(py_float_hash(-0.0), 0);
        assert_eq!(py_tuple_hash(&[py_float_hash(-0.0)]), -8753497827991233192);
        assert_eq!(py_tuple_hash(&[py_float_hash(1e100)]), 3434175329437859294);
        assert_eq!(
            py_tuple_hash(&[py_float_hash(0.1), py_float_hash(0.2)]),
            -6745021409733281322
        );
    }
}
