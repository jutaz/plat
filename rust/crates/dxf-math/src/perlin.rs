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

#[derive(Debug, Clone)]
pub struct Noise {
    permutation: Vec<usize>,
    period: i64,
}

impl Default for Noise {
    fn default() -> Self {
        Noise::from_table(&PERM.iter().map(|&p| p as usize).collect::<Vec<_>>())
    }
}

impl Noise {
    pub fn from_table(table: &[usize]) -> Noise {
        let mut permutation = table.to_vec();
        permutation.extend_from_slice(table);
        Noise {
            permutation,
            period: table.len() as i64,
        }
    }

    pub fn randomized(period: usize, rng: &mut crate::pyrandom::Mt19937) -> Noise {
        let mut perm: Vec<usize> = (0..period).collect();
        for i in 0..period.saturating_sub(1) {
            let width = (period - i) as u128;
            let j = i + rng.randbelow(width) as usize;
            perm.swap(i, j);
        }
        Noise::from_table(&perm)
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
        (index as i64).rem_euclid(self.period) as usize
    }

    pub fn noise2(&self, x: f64, y: f64) -> f64 {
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
        noise * 70.0
    }

    pub fn noise3(&self, x: f64, y: f64, z: f64) -> f64 {
        const F3: f64 = 1.0 / 3.0;
        const G3: f64 = 1.0 / 6.0;
        let s = (x + y + z) * F3;
        let i = (x + s).floor();
        let j = (y + s).floor();
        let k = (z + s).floor();
        let t = (i + j + k) * G3;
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
        noise * 32.0
    }

    pub fn tnoise3(
        &self,
        x: f64,
        y: f64,
        z: f64,
        repeat: i64,
        base: i64,
    ) -> Result<f64, &'static str> {
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return Err("ValueError");
        }
        if x.abs() > MAX_COORDINATE || y.abs() > MAX_COORDINATE || z.abs() > MAX_COORDINATE {
            return Err("ValueError");
        }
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

        let ix = x.floor() as i64;
        let iy = y.floor() as i64;
        let iz = z.floor() as i64;
        let mut i = ix.rem_euclid(repeat);
        let mut j = iy.rem_euclid(repeat);
        let mut k = iz.rem_euclid(repeat);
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

        let x = x - ix as f64;
        let y = y - iy as f64;
        let z = z - iz as f64;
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

pub fn snoise2(x: f64, y: f64) -> f64 {
    default_noise().noise2(x, y)
}

pub fn snoise3(x: f64, y: f64, z: f64) -> f64 {
    default_noise().noise3(x, y, z)
}
