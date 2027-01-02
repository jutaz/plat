const PERM: [u8; 256] = [
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69,
    142, 8, 99, 37, 240, 21, 10, 23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219,
    203, 117, 35, 11, 32, 57, 177, 33, 88, 237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175,
    74, 165, 71, 134, 139, 48, 27, 166, 77, 146, 158, 231, 83, 111, 229, 122, 60, 211, 133, 230,
    220, 105, 92, 41, 55, 46, 245, 40, 244, 102, 143, 54, 65, 25, 63, 161, 1, 216, 80, 73, 209, 76,
    132, 187, 208, 89, 18, 169, 200, 196, 135, 130, 116, 188, 159, 86, 164, 100, 109, 198, 173,
    186, 3, 64, 52, 217, 226, 250, 124, 123, 5, 202, 38, 147, 118, 126, 255, 82, 85, 212, 207, 206,
    59, 227, 47, 16, 58, 17, 182, 189, 28, 42, 223, 183, 170, 213, 119, 248, 152, 2, 44, 154, 163,
    70, 221, 153, 101, 155, 167, 43, 172, 9, 129, 22, 39, 253, 9, 98, 108, 110, 79, 113, 224, 232,
    178, 185, 112, 104, 218, 246, 97, 228, 251, 34, 242, 193, 238, 210, 144, 12, 191, 179, 162,
    241, 81, 51, 145, 235, 249, 14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157, 184, 84, 204,
    176, 115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205, 93, 222, 114, 67, 29, 24, 72, 243, 141,
    128, 195, 78, 66, 215, 61, 156, 180,
];

const GRAD3: [[f64; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, -1.0],
];

const MAX_COORDINATE: f64 = 1e150;
const TWO_POW_52: f64 = 4503599627370496.0;

fn as_coordinate(value: f64) -> Result<f64, &'static str> {
    if !value.is_finite() {
        return Err("ValueError");
    }
    if value > MAX_COORDINATE || value < -MAX_COORDINATE {
        return Err("ValueError");
    }
    Ok(value)
}

fn floor_mod_and_fraction(x: f64, repeat: i64) -> (i64, f64) {
    if x.abs() < TWO_POW_52 {
        let floor = x.floor();
        let ix = floor as i64;
        return (ix.rem_euclid(repeat), x - ix as f64);
    }
    (exact_integer_floor_mod(x, repeat), 0.0)
}

fn exact_integer_floor_mod(x: f64, modulus: i64) -> i64 {
    debug_assert!(modulus > 0);
    let bits = x.to_bits();
    let negative = bits >> 63 != 0;
    let abs_bits = bits & 0x7fff_ffff_ffff_ffff;
    let exponent_field = ((abs_bits >> 52) & 0x7ff) as i32;
    let exponent = exponent_field - 1023 - 52;
    debug_assert!(exponent >= 0);
    let mantissa = ((abs_bits & 0x000f_ffff_ffff_ffff) | 0x0010_0000_0000_0000) as u128;
    let m = modulus as u128;
    let remainder = ((mantissa % m) * pow2_mod(exponent as u32, m)) % m;
    let result = if negative && remainder != 0 {
        m - remainder
    } else {
        remainder
    };
    result as i64
}

fn pow2_mod(mut exponent: u32, modulus: u128) -> u128 {
    let mut result = 1 % modulus;
    let mut base = 2 % modulus;
    while exponent > 0 {
        if exponent & 1 == 1 {
            result = (result * base) % modulus;
        }
        exponent >>= 1;
        if exponent > 0 {
            base = (base * base) % modulus;
        }
    }
    result
}

#[derive(Debug, Clone)]
pub struct Noise {
    permutation: Vec<usize>,
    period: i64,
}

impl Default for Noise {
    fn default() -> Self {
        Noise::from_table(&PERM.iter().map(|&p| p as i64).collect::<Vec<_>>())
            .expect("default permutation table is valid")
    }
}

impl Noise {
    pub fn from_table(table: &[i64]) -> Result<Noise, &'static str> {
        let period = table.len();
        if period == 0
            || table
                .iter()
                .any(|&entry| entry < 0 || usize::try_from(entry).map_or(true, |e| e >= period))
        {
            return Err("ValueError");
        }
        let entries: Vec<usize> = table
            .iter()
            .map(|&entry| usize::try_from(entry).expect("validated permutation entry"))
            .collect();
        let permutation = entries.iter().chain(entries.iter()).copied().collect();
        Ok(Noise {
            permutation,
            period: period as i64,
        })
    }

    pub fn randomized(
        period: i64,
        rng: &mut crate::pyrandom::Mt19937,
    ) -> Result<Noise, &'static str> {
        if period <= 0 {
            return Err("ValueError");
        }
        let period = usize::try_from(period).expect("validated positive period fits usize");
        let mut perm: Vec<usize> = (0..period).collect();
        for i in 0..period.saturating_sub(1) {
            let width = (period - i) as u128;
            let j = i + rng.randbelow(width) as usize;
            perm.swap(i, j);
        }
        let table: Vec<i64> = perm.into_iter().map(|v| v as i64).collect();
        Ok(Noise::from_table(&table).expect("randomized permutation is valid"))
    }

    fn perm(&self, i: usize) -> usize {
        self.permutation[i]
    }

    fn perm_py(&self, i: i64) -> Option<usize> {
        let n = self.permutation.len() as i64;
        let k = if i < 0 { i + n } else { i };
        if (0..n).contains(&k) {
            Some(self.permutation[k as usize])
        } else {
            None
        }
    }

    fn cell(&self, index: f64) -> usize {
        if index.abs() < TWO_POW_52 {
            (index as i64).rem_euclid(self.period) as usize
        } else {
            // A float-to-int cast saturates above i64; keep Python's exact floor modulo.
            exact_integer_floor_mod(index, self.period) as usize
        }
    }

    pub fn noise2(&self, x: f64, y: f64) -> Result<f64, &'static str> {
        let x = as_coordinate(x)?;
        let y = as_coordinate(y)?;
        let f2 = 0.5 * (3.0f64.sqrt() - 1.0);
        let g2 = (3.0 - 3.0f64.sqrt()) / 6.0;
        let s = (x + y) * f2;
        let i = (x + s).floor();
        let j = (y + s).floor();
        let t = (i + j) * g2;
        let x0 = (x - i) + t;
        let y0 = (y - j) + t;

        let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };

        let x1 = x0 - i1 as f64 + g2;
        let y1 = y0 - j1 as f64 + g2;
        let x2 = x0 + g2 * 2.0 - 1.0;
        let y2 = y0 + g2 * 2.0 - 1.0;

        let ii = self.cell(i);
        let jj = self.cell(j);
        let gi0 = self.perm(ii + self.perm(jj)) % 12;
        let gi1 = self.perm(ii + i1 + self.perm(jj + j1)) % 12;
        let gi2 = self.perm(ii + 1 + self.perm(jj + 1)) % 12;

        let mut noise = 0.0;
        let tt = 0.5 - crate::euler::c_pow(x0, 2) - crate::euler::c_pow(y0, 2);
        if tt > 0.0 {
            let g = GRAD3[gi0];
            noise = crate::euler::c_pow(tt, 4) * (g[0] * x0 + g[1] * y0);
        }
        let tt = 0.5 - crate::euler::c_pow(x1, 2) - crate::euler::c_pow(y1, 2);
        if tt > 0.0 {
            let g = GRAD3[gi1];
            noise += crate::euler::c_pow(tt, 4) * (g[0] * x1 + g[1] * y1);
        }
        let tt = 0.5 - crate::euler::c_pow(x2, 2) - crate::euler::c_pow(y2, 2);
        if tt > 0.0 {
            let g = GRAD3[gi2];
            noise += crate::euler::c_pow(tt, 4) * (g[0] * x2 + g[1] * y2);
        }
        Ok(noise * 70.0)
    }

    pub fn noise3(&self, x: f64, y: f64, z: f64) -> Result<f64, &'static str> {
        let x = as_coordinate(x)?;
        let y = as_coordinate(y)?;
        let z = as_coordinate(z)?;
        const F3: f64 = 1.0 / 3.0;
        const G3: f64 = 1.0 / 6.0;
        let s = (x + y + z) * F3;
        let i = (x + s).floor();
        let j = (y + s).floor();
        let k = (z + s).floor();
        let t = floor_sum3(i, j, k) * G3;
        let x0 = (x - i) + t;
        let y0 = (y - j) + t;
        let z0 = (z - k) + t;

        let (i1, j1, k1, i2, j2, k2) = if x0 >= y0 {
            if y0 >= z0 {
                (1, 0, 0, 1, 1, 0)
            } else if x0 >= z0 {
                (1, 0, 0, 1, 0, 1)
            } else {
                (0, 0, 1, 1, 0, 1)
            }
        } else if y0 < z0 {
            (0, 0, 1, 0, 1, 1)
        } else if x0 < z0 {
            (0, 1, 0, 0, 1, 1)
        } else {
            (0, 1, 0, 1, 1, 0)
        };

        let x1 = x0 - i1 as f64 + G3;
        let y1 = y0 - j1 as f64 + G3;
        let z1 = z0 - k1 as f64 + G3;
        let x2 = x0 - i2 as f64 + 2.0 * G3;
        let y2 = y0 - j2 as f64 + 2.0 * G3;
        let z2 = z0 - k2 as f64 + 2.0 * G3;
        let x3 = x0 - 1.0 + 3.0 * G3;
        let y3 = y0 - 1.0 + 3.0 * G3;
        let z3 = z0 - 1.0 + 3.0 * G3;

        let ii = self.cell(i);
        let jj = self.cell(j);
        let kk = self.cell(k);
        let gi = [
            self.perm(ii + self.perm(jj + self.perm(kk))) % 12,
            self.perm(ii + i1 + self.perm(jj + j1 + self.perm(kk + k1))) % 12,
            self.perm(ii + i2 + self.perm(jj + j2 + self.perm(kk + k2))) % 12,
            self.perm(ii + 1 + self.perm(jj + 1 + self.perm(kk + 1))) % 12,
        ];
        let corner = [(x0, y0, z0), (x1, y1, z1), (x2, y2, z2), (x3, y3, z3)];
        let mut noise = 0.0;
        for n in 0..4 {
            let (cx, cy, cz) = corner[n];
            let tt = 0.6
                - crate::euler::c_pow(cx, 2)
                - crate::euler::c_pow(cy, 2)
                - crate::euler::c_pow(cz, 2);
            if tt > 0.0 {
                let g = GRAD3[gi[n]];
                noise += crate::euler::c_pow(tt, 4) * (g[0] * cx + g[1] * cy + g[2] * cz);
            }
        }
        Ok(noise * 32.0)
    }

    pub fn tnoise3(
        &self,
        x: f64,
        y: f64,
        z: f64,
        repeat: i64,
        base: i64,
    ) -> Result<f64, &'static str> {
        let x = as_coordinate(x)?;
        let y = as_coordinate(y)?;
        let z = as_coordinate(z)?;
        let period = self.period;
        if repeat < 1 || repeat > period {
            return Err("ValueError");
        }
        if base < 0 {
            return Err("ValueError");
        }
        if base + repeat > period {
            return Err("ValueError");
        }

        let (i0, x_frac) = floor_mod_and_fraction(x, repeat);
        let (j0, y_frac) = floor_mod_and_fraction(y, repeat);
        let (k0, z_frac) = floor_mod_and_fraction(z, repeat);
        let mut i = i0;
        let mut j = j0;
        let mut k = k0;
        let mut ii = (i + 1).rem_euclid(repeat);
        let mut jj = (j + 1).rem_euclid(repeat);
        let mut kk = (k + 1).rem_euclid(repeat);
        if base != 0 {
            i += base;
            j += base;
            k += base;
            ii += base;
            jj += base;
            kk += base;
        }

        let x = x_frac;
        let y = y_frac;
        let z = z_frac;
        let fx = crate::euler::c_pow(x, 3) * (x * (x * 6.0 - 15.0) + 10.0);
        let fy = crate::euler::c_pow(y, 3) * (y * (y * 6.0 - 15.0) + 10.0);
        let fz = crate::euler::c_pow(z, 3) * (z * (z * 6.0 - 15.0) + 10.0);

        let p = |idx: i64| -> Result<usize, &'static str> { self.perm_py(idx).ok_or("IndexError") };
        let a = p(i)? as i64;
        let aa = p(a + j)? as i64;
        let ab = p(a + jj)? as i64;
        let b = p(ii)? as i64;
        let ba = p(b + j)? as i64;
        let bb = p(b + jj)? as i64;
        let lo = lerp(
            fy,
            lerp(
                fx,
                grad3(p(aa + k)?, x, y, z),
                grad3(p(ba + k)?, x - 1.0, y, z),
            ),
            lerp(
                fx,
                grad3(p(ab + k)?, x, y - 1.0, z),
                grad3(p(bb + k)?, x - 1.0, y - 1.0, z),
            ),
        );
        let hi = lerp(
            fy,
            lerp(
                fx,
                grad3(p(aa + kk)?, x, y, z - 1.0),
                grad3(p(ba + kk)?, x - 1.0, y, z - 1.0),
            ),
            lerp(
                fx,
                grad3(p(ab + kk)?, x, y - 1.0, z - 1.0),
                grad3(p(bb + kk)?, x - 1.0, y - 1.0, z - 1.0),
            ),
        );
        Ok(lerp(fz, lo, hi))
    }
}

const FLOOR_SUM_LIMBS: usize = 8;

fn floor_sum3(a: f64, b: f64, c: f64) -> f64 {
    let mut positive = [0u64; FLOOR_SUM_LIMBS];
    let mut negative = [0u64; FLOOR_SUM_LIMBS];
    for value in [a, b, c] {
        if value == 0.0 {
            continue;
        }
        let bits = value.to_bits();
        let sign = bits >> 63 != 0;
        let exponent_field = ((bits >> 52) & 0x7ff) as i32;
        debug_assert!(exponent_field != 0, "floor values are integral or zero");
        let mantissa = (bits & 0x000f_ffff_ffff_ffff) | 0x0010_0000_0000_0000;
        let shift = exponent_field - 1075;
        let target = if sign { &mut negative } else { &mut positive };
        if shift >= 0 {
            add_shifted(target, mantissa, shift as u32);
        } else {
            let right = (-shift) as u32;
            debug_assert!(right < 64, "integral floor below 2^-52");
            debug_assert!(mantissa & ((1u64 << right) - 1) == 0, "integral floor");
            add_u64(target, 0, mantissa >> right);
        }
    }
    let (magnitude, negative) = match compare_magnitude(&positive, &negative) {
        std::cmp::Ordering::Equal => return 0.0,
        std::cmp::Ordering::Greater => (sub_magnitude(&positive, &negative), false),
        std::cmp::Ordering::Less => (sub_magnitude(&negative, &positive), true),
    };
    let msb = match highest_bit(&magnitude) {
        Some(msb) => msb,
        None => return 0.0,
    };
    let sign_bit = if negative { 1u64 << 63 } else { 0 };
    if msb <= 52 {
        let value = magnitude[0] as f64;
        return f64::from_bits(sign_bit | value.to_bits());
    }
    let shift = (msb - 52) as u32;
    let mut mantissa = extract_high_bits(&magnitude, shift);
    let guard = bit_at(&magnitude, shift - 1);
    let sticky = any_bits_below(&magnitude, shift - 1);
    let mut exponent = msb + 1023;
    if guard && (sticky || (mantissa & 1) != 0) {
        mantissa += 1;
        if mantissa == 1u64 << 53 {
            mantissa >>= 1;
            exponent += 1;
        }
    }
    let bits = sign_bit | ((exponent as u64) << 52) | (mantissa & ((1u64 << 52) - 1));
    f64::from_bits(bits)
}

fn add_u64(acc: &mut [u64; FLOOR_SUM_LIMBS], index: usize, value: u64) {
    let mut carry = value;
    let mut i = index;
    while carry != 0 && i < FLOOR_SUM_LIMBS {
        let (sum, overflow) = acc[i].overflowing_add(carry);
        acc[i] = sum;
        carry = u64::from(overflow);
        i += 1;
    }
    debug_assert!(carry == 0, "floor sum overflowed fixed-size accumulator");
}

fn add_shifted(acc: &mut [u64; FLOOR_SUM_LIMBS], mantissa: u64, shift: u32) {
    let index = (shift / 64) as usize;
    let bit = shift % 64;
    add_u64(acc, index, mantissa << bit);
    if bit != 0 {
        add_u64(acc, index + 1, mantissa >> (64 - bit));
    }
}

fn compare_magnitude(a: &[u64; FLOOR_SUM_LIMBS], b: &[u64; FLOOR_SUM_LIMBS]) -> std::cmp::Ordering {
    for i in (0..FLOOR_SUM_LIMBS).rev() {
        match a[i].cmp(&b[i]) {
            std::cmp::Ordering::Equal => {}
            other => return other,
        }
    }
    std::cmp::Ordering::Equal
}

fn sub_magnitude(a: &[u64; FLOOR_SUM_LIMBS], b: &[u64; FLOOR_SUM_LIMBS]) -> [u64; FLOOR_SUM_LIMBS] {
    let mut out = [0u64; FLOOR_SUM_LIMBS];
    let mut borrow = 0u64;
    for i in 0..FLOOR_SUM_LIMBS {
        let (d1, b1) = a[i].overflowing_sub(b[i]);
        let (d2, b2) = d1.overflowing_sub(borrow);
        out[i] = d2;
        borrow = u64::from(b1 || b2);
    }
    debug_assert!(borrow == 0);
    out
}

fn highest_bit(mag: &[u64; FLOOR_SUM_LIMBS]) -> Option<i32> {
    for i in (0..FLOOR_SUM_LIMBS).rev() {
        if mag[i] != 0 {
            return Some(i as i32 * 64 + 63 - mag[i].leading_zeros() as i32);
        }
    }
    None
}

fn extract_high_bits(mag: &[u64; FLOOR_SUM_LIMBS], shift: u32) -> u64 {
    let index = (shift / 64) as usize;
    let bit = shift % 64;
    let low = mag[index] >> bit;
    let high = if bit == 0 || index + 1 >= FLOOR_SUM_LIMBS {
        0
    } else {
        mag[index + 1] << (64 - bit)
    };
    low | high
}

fn bit_at(mag: &[u64; FLOOR_SUM_LIMBS], position: u32) -> bool {
    let index = (position / 64) as usize;
    let bit = position % 64;
    ((mag[index] >> bit) & 1) != 0
}

fn any_bits_below(mag: &[u64; FLOOR_SUM_LIMBS], position: u32) -> bool {
    let full = (position / 64) as usize;
    if mag[..full].iter().any(|&value| value != 0) {
        return true;
    }
    let rem = position % 64;
    rem != 0 && (mag[full] & ((1u64 << rem) - 1)) != 0
}

fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

fn grad3(hash: usize, x: f64, y: f64, z: f64) -> f64 {
    let g = GRAD3[hash % 16];
    x * g[0] + y * g[1] + z * g[2]
}

fn default_noise() -> Noise {
    Noise::default()
}

pub fn snoise2(x: f64, y: f64) -> Result<f64, &'static str> {
    default_noise().noise2(x, y)
}

pub fn snoise3(x: f64, y: f64, z: f64) -> Result<f64, &'static str> {
    default_noise().noise3(x, y, z)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_a() -> Vec<i64> {
        vec![5, 2, 7, 0, 3, 6, 1, 4]
    }

    fn table_b() -> Vec<i64> {
        vec![3, 7, 1, 6, 0, 4, 2, 5]
    }

    fn check(
        noise: &Noise,
        label: &str,
        x: f64,
        y: f64,
        z: f64,
        repeat: i64,
        base: i64,
        want: u64,
    ) {
        let got = noise.tnoise3(x, y, z, repeat, base).expect(label);
        assert_eq!(
            got.to_bits(),
            want,
            "{label}: got bits {} value {}",
            got.to_bits(),
            got
        );
    }

    #[test]
    fn tnoise3_large_coordinate_reduction_matches_upstream() {
        let na = Noise::from_table(&table_a()).expect("valid table");
        let nb = Noise::from_table(&table_b()).expect("valid table");
        let na_original = Noise::from_table(&[0, 1, 2, 3, 4, 5, 6, 7]).expect("valid table");
        check(
            &na,
            "limit_pos_mixed_ordinary",
            1e+150,
            0.5,
            0.25,
            7,
            1,
            0x3fd6580000000000u64,
        );
        check(
            &na,
            "limit_neg_mixed_ordinary",
            -1e+150,
            0.5,
            0.25,
            7,
            1,
            0x3fd5840000000000u64,
        );
        check(
            &na,
            "large_1e30_pos_mixed",
            1e+30,
            0.5,
            0.25,
            7,
            1,
            0x3fd6580000000000u64,
        );
        check(
            &na,
            "large_1e30_neg_mixed",
            -1e+30,
            0.5,
            0.25,
            7,
            1,
            0x3fd5840000000000u64,
        );
        check(
            &na,
            "2p63_pos_mixed",
            9.223372036854776e+18,
            0.5,
            0.25,
            7,
            1,
            0xbf8a800000000000u64,
        );
        check(
            &na,
            "2p63_neg_mixed",
            -9.223372036854776e+18,
            0.5,
            0.25,
            7,
            1,
            0xbfb0900000000000u64,
        );
        check(
            &nb,
            "limit_mixed_z_ordinary",
            0.5,
            0.25,
            1e+150,
            5,
            2,
            0xbfe1840000000000u64,
        );
        check(
            &na,
            "limit_neg_neg_neg",
            -1e+150,
            -1e+150,
            -1e+150,
            7,
            1,
            0x0000000000000000u64,
        );
        check(
            &na,
            "limit_neg_pos_neg",
            -1e+150,
            1e+150,
            -1e+150,
            5,
            2,
            0x0000000000000000u64,
        );
        check(
            &nb,
            "limit_pos_neg_neg",
            1e+150,
            -1e+150,
            -1e+150,
            6,
            2,
            0x0000000000000000u64,
        );
        check(
            &nb,
            "limit_neg_neg_pos",
            -1e+150,
            -1e+150,
            1e+150,
            8,
            0,
            0x0000000000000000u64,
        );
        check(
            &na_original,
            "original_limit_1e150",
            1e+150,
            1e+150,
            1e+150,
            4,
            0,
            0x0000000000000000u64,
        );
    }

    #[test]
    fn tnoise3_boundary_neighbors_and_validation_preserved() {
        let na = Noise::from_table(&table_a()).expect("valid table");
        let nb = Noise::from_table(&table_b()).expect("valid table");
        let n_orig2 = Noise::from_table(&[3, 1, 0, 2, 7, 5, 6, 4]).expect("valid table");
        check(
            &na,
            "2p52_signed_mixed",
            4503599627370496.0,
            -4503599627370496.0,
            4503599627370496.0,
            4,
            0,
            0x0000000000000000u64,
        );
        check(
            &nb,
            "2p52_neighbor_half",
            4503599627370495.5,
            -4503599627370495.5,
            0.125,
            7,
            1,
            0xbf68a80000000000u64,
        );
        check(
            &na,
            "2p52_plus_one_mixed",
            4503599627370497.0,
            0.5,
            0.25,
            7,
            1,
            0xbfbcb00000000000u64,
        );
        check(
            &nb,
            "ordinary_custom_neighbor",
            0.5,
            0.25,
            0.125,
            4,
            3,
            0x3f99190f00000000u64,
        );
        check(
            &n_orig2,
            "original_negative_max_base",
            -1.75,
            2.5,
            -0.125,
            4,
            4,
            0xbfdc32b6d8000000u64,
        );
        assert_eq!(na.tnoise3(f64::NAN, 0.0, 0.0, 4, 0), Err("ValueError"));
        assert_eq!(na.tnoise3(f64::INFINITY, 0.0, 0.0, 4, 0), Err("ValueError"));
        assert_eq!(na.tnoise3(1e151, 0.0, 0.0, 4, 0), Err("ValueError"));
        assert_eq!(na.tnoise3(0.0, 0.0, 0.0, 0, 0), Err("ValueError"));
        assert_eq!(na.tnoise3(0.0, 0.0, 0.0, 4, -1), Err("ValueError"));
        assert_eq!(na.tnoise3(0.0, 0.0, 0.0, 5, 4), Err("ValueError"));
        assert_eq!(na.tnoise3(0.0, 0.0, 0.0, 9, 0), Err("ValueError"));
    }

    #[test]
    fn coordinate_validation_matches_upstream_signed_boundaries() {
        let noise = Noise::from_table(&[0, 1, 2, 3, 4, 5, 6, 7]).expect("valid table");
        let pos_limit = 1e150_f64;
        let neg_limit = -1e150_f64;
        let pos_next = f64::from_bits(pos_limit.to_bits() + 1);
        let neg_next = -pos_next;
        let pos_prev = f64::from_bits(pos_limit.to_bits() - 1);
        for (x, y) in [
            (pos_limit, 0.5),
            (neg_limit, 0.5),
            (0.5, neg_limit),
            (pos_prev, -0.5),
        ] {
            let value = noise.noise2(x, y).expect("valid noise2 boundary");
            assert!(value.is_finite(), "noise2 boundary {x} {y}");
        }
        for (x, y, z) in [
            (pos_limit, 0.5, -0.25),
            (neg_limit, 0.5, 0.25),
            (0.5, neg_limit, 0.25),
            (0.5, -pos_prev, 0.25),
        ] {
            let value = noise.noise3(x, y, z).expect("valid noise3 boundary");
            assert!(value.is_finite(), "noise3 boundary {x} {y} {z}");
        }
        assert_eq!(
            noise.noise2(pos_next, 0.0),
            Err("ValueError"),
            "noise2 pos next x"
        );
        assert_eq!(
            noise.noise2(0.0, neg_next),
            Err("ValueError"),
            "noise2 neg next y"
        );
        assert_eq!(
            noise.noise3(0.0, pos_next, 0.0),
            Err("ValueError"),
            "noise3 pos next y"
        );
        assert_eq!(
            noise.noise3(0.0, 0.0, neg_next),
            Err("ValueError"),
            "noise3 neg next z"
        );
        assert_eq!(
            noise.noise2(f64::NAN, 0.0),
            Err("ValueError"),
            "noise2 nan x"
        );
        assert_eq!(
            noise.noise2(0.0, f64::INFINITY),
            Err("ValueError"),
            "noise2 inf y"
        );
        assert_eq!(
            noise.noise2(f64::NEG_INFINITY, f64::NAN),
            Err("ValueError"),
            "noise2 x before y"
        );
        assert_eq!(
            noise.noise2(0.5, f64::NEG_INFINITY),
            Err("ValueError"),
            "noise2 neg inf y"
        );
        assert_eq!(
            noise.noise3(f64::NAN, 0.0, 0.0),
            Err("ValueError"),
            "noise3 nan x"
        );
        assert_eq!(
            noise.noise3(0.0, f64::INFINITY, 0.0),
            Err("ValueError"),
            "noise3 inf y"
        );
        assert_eq!(
            noise.noise3(0.0, 0.0, f64::NEG_INFINITY),
            Err("ValueError"),
            "noise3 neg inf z"
        );
        assert_eq!(
            noise.noise3(0.0, f64::NAN, f64::INFINITY),
            Err("ValueError"),
            "noise3 y before z"
        );
        assert_eq!(
            snoise2(pos_next, 0.0),
            Err("ValueError"),
            "snoise2 pos next x"
        );
        assert_eq!(snoise2(f64::NAN, 0.0), Err("ValueError"), "snoise2 nan x");
        assert_eq!(
            snoise2(0.0, f64::INFINITY),
            Err("ValueError"),
            "snoise2 inf y"
        );
        assert_eq!(
            snoise3(0.0, 0.0, neg_next),
            Err("ValueError"),
            "snoise3 neg next z"
        );
        assert_eq!(
            snoise3(0.0, f64::INFINITY, 0.0),
            Err("ValueError"),
            "snoise3 inf y"
        );
        assert_eq!(
            snoise3(f64::NAN, 0.0, 0.0),
            Err("ValueError"),
            "snoise3 nan x"
        );
        let _ = noise
            .noise2(pos_limit, neg_limit)
            .expect("valid noise2 both limits");
        let _ = noise
            .noise3(pos_limit, neg_limit, pos_limit)
            .expect("valid noise3 all limits");
        assert!(snoise2(pos_limit, 0.5)
            .expect("snoise2 valid limit")
            .is_finite());
        assert!(snoise3(0.5, neg_limit, 0.25)
            .expect("snoise3 valid limit")
            .is_finite());
        assert_eq!(
            noise.tnoise3(f64::NAN, 0.0, 0.0, 0, -1),
            Err("ValueError"),
            "tnoise3 coordinate before repeat"
        );
        assert_eq!(
            noise.tnoise3(0.0, 0.0, pos_next, 4, 0),
            Err("ValueError"),
            "tnoise3 pos next z"
        );
    }

    #[test]
    fn simplex_large_coordinate_cell_modulo_matches_upstream() {
        let mut rng = crate::pyrandom::Mt19937::seed_int(7, 128 - 7u128.leading_zeros());
        let noise = Noise::randomized(16, &mut rng).expect("valid randomized period");
        assert_eq!(
            &noise.permutation[..16],
            &[10, 3, 8, 13, 4, 6, 14, 2, 1, 7, 0, 15, 9, 12, 5, 11],
            "matched upstream randomized permutation"
        );
        let pos_limit = 1e150_f64;
        let neg_limit = -1e150_f64;
        let pos_prev = f64::from_bits(pos_limit.to_bits() - 1);
        let neg_prev = -pos_prev;
        assert_eq!(
            noise
                .noise3(neg_limit, 0.5, pos_limit)
                .expect("valid signed limits")
                .to_bits(),
            0x3fdb66e31b70989c,
            "immutable failure noise3 signed limits"
        );
        assert_eq!(
            noise
                .noise3(pos_limit, 0.5, neg_limit)
                .expect("valid signed limits")
                .to_bits(),
            0x3fdb66e31b70989c,
            "opposite signed boundary noise3"
        );
        assert_eq!(
            noise
                .noise3(neg_prev, 0.25, pos_prev)
                .expect("valid signed predecessors")
                .to_bits(),
            0x3fe61bde899bd6a5,
            "signed predecessors noise3"
        );
        let identity = Noise::from_table(&[0, 1, 2, 3, 4, 5, 6, 7]).expect("valid table");
        assert_eq!(
            identity
                .noise3(neg_limit, 0.25, pos_limit)
                .expect("valid identity table limits")
                .to_bits(),
            0x3fe408da4190fbb5,
            "custom table noise3 signed limits"
        );
    }

    #[test]
    fn simplex_large_coordinate_floor_sum_matches_upstream() {
        assert_eq!(
            snoise3(1e150_f64, -0.5, -1e150_f64)
                .expect("valid signed limits")
                .to_bits(),
            0xbfcebb98c7e2823f,
            "original floor-sum 1e150 default"
        );
        assert_eq!(
            snoise3(1e40_f64, -0.5, -1e40_f64)
                .expect("valid large floor sum")
                .to_bits(),
            0xbfcebb98c7e2823f,
            "original floor-sum 1e40 default"
        );
        let mut rng = crate::pyrandom::Mt19937::seed_int(5, 128 - 5u128.leading_zeros());
        let noise = Noise::randomized(11, &mut rng).expect("valid randomized period");
        assert_eq!(
            noise
                .noise3(1e30_f64, -0.5, -1e30_f64)
                .expect("valid large floor sum randomized")
                .to_bits(),
            0x3fcebb98c7e2823f,
            "original floor-sum 1e30 random seed5"
        );
    }

    #[test]
    fn permutation_table_validation_matches_upstream() {
        assert_eq!(
            Noise::from_table(&[]).err(),
            Some("ValueError"),
            "empty table"
        );
        assert_eq!(
            Noise::from_table(&[-1, 0, 1, 2]).err(),
            Some("ValueError"),
            "negative entry"
        );
        assert_eq!(
            Noise::from_table(&[0, 1, 2, 4]).err(),
            Some("ValueError"),
            "entry equals len"
        );
        assert_eq!(
            Noise::from_table(&[0, 1, 2, 9]).err(),
            Some("ValueError"),
            "entry above len"
        );
        let single = Noise::from_table(&[0]).expect("single entry valid table");
        assert_eq!(single.period, 1);
        assert_eq!(single.permutation, vec![0, 0]);
        let boundary = Noise::from_table(&[0, 1, 3, 2]).expect("boundary valid table");
        assert_eq!(boundary.period, 4);
        assert_eq!(boundary.permutation, vec![0, 1, 3, 2, 0, 1, 3, 2]);
        let duplicates = Noise::from_table(&[0, 0, 1, 1]).expect("duplicate table allowed");
        assert_eq!(duplicates.period, 4);
        assert_eq!(duplicates.permutation, vec![0, 0, 1, 1, 0, 0, 1, 1]);
    }

    #[test]
    fn randomized_period_validation_matches_upstream() {
        let seed = |s: u128| crate::pyrandom::Mt19937::seed_int(s, 128 - s.leading_zeros());
        let next_words = |rng: &mut crate::pyrandom::Mt19937| -> Vec<u32> {
            (0..8).map(|_| rng.genrand_u32()).collect()
        };
        let mut rng = seed(7);
        assert_eq!(
            Noise::randomized(0, &mut rng).err(),
            Some("ValueError"),
            "period zero"
        );
        let mut baseline = seed(7);
        assert_eq!(
            next_words(&mut rng),
            next_words(&mut baseline),
            "zero RNG state"
        );
        let mut rng = seed(7);
        assert_eq!(
            Noise::randomized(-4, &mut rng).err(),
            Some("ValueError"),
            "period negative four"
        );
        let mut baseline = seed(7);
        assert_eq!(
            next_words(&mut rng),
            next_words(&mut baseline),
            "negative RNG state"
        );
        let mut rng = seed(7);
        assert_eq!(
            Noise::randomized(i64::MIN, &mut rng).err(),
            Some("ValueError"),
            "period i64 min"
        );
        let mut baseline = seed(7);
        assert_eq!(
            next_words(&mut rng),
            next_words(&mut baseline),
            "i64 min RNG state"
        );
        let mut rng = seed(7);
        let noise = Noise::randomized(16, &mut rng).expect("valid period 16");
        assert_eq!(
            &noise.permutation[..16],
            &[10, 3, 8, 13, 4, 6, 14, 2, 1, 7, 0, 15, 9, 12, 5, 11],
            "valid randomized permutation"
        );
        let mut rng = seed(0);
        let single = Noise::randomized(1, &mut rng).expect("valid period 1");
        assert_eq!(single.period, 1);
        assert_eq!(single.permutation, vec![0, 0]);
    }
}
