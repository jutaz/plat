const PERM: [u8; 256] = [
        151, 160, 137,  91,  90,  15, 131,  13, 201,  95,  96,  53, 194, 233,   7, 225,
        140,  36, 103,  30,  69, 142,   8,  99,  37, 240,  21,  10,  23, 190,   6, 148,
        247, 120, 234,  75,   0,  26, 197,  62,  94, 252, 219, 203, 117,  35,  11,  32,
         57, 177,  33,  88, 237, 149,  56,  87, 174,  20, 125, 136, 171, 168,  68, 175,
         74, 165,  71, 134, 139,  48,  27, 166,  77, 146, 158, 231,  83, 111, 229, 122,
         60, 211, 133, 230, 220, 105,  92,  41,  55,  46, 245,  40, 244, 102, 143,  54,
         65,  25,  63, 161,   1, 216,  80,  73, 209,  76, 132, 187, 208,  89,  18, 169,
        200, 196, 135, 130, 116, 188, 159,  86, 164, 100, 109, 198, 173, 186,   3,  64,
         52, 217, 226, 250, 124, 123,   5, 202,  38, 147, 118, 126, 255,  82,  85, 212,
        207, 206,  59, 227,  47,  16,  58,  17, 182, 189,  28,  42, 223, 183, 170, 213,
        119, 248, 152,   2,  44, 154, 163,  70, 221, 153, 101, 155, 167,  43, 172,   9,
        129,  22,  39, 253,   9,  98, 108, 110,  79, 113, 224, 232, 178, 185, 112, 104,
        218, 246,  97, 228, 251,  34, 242, 193, 238, 210, 144,  12, 191, 179, 162, 241,
         81,  51, 145, 235, 249,  14, 239, 107,  49, 192, 214,  31, 181, 199, 106, 157,
        184,  84, 204, 176, 115, 121,  50,  45, 127,   4, 150, 254, 138, 236, 205,  93,
        222, 114,  67,  29,  24,  72, 243, 141, 128, 195,  78,  66, 215,  61, 156, 180,
];

const GRAD3: [[f64; 3]; 12] = [
    [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [1.0, -1.0, 0.0], [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0], [0.0, -1.0, 1.0], [0.0, 1.0, -1.0], [0.0, -1.0, -1.0],
];

const PERIOD: i64 = 256;

/// Doubled permutation table: `doubled[i] == PERM[i % 256]`.
fn perm(i: usize) -> usize {
    PERM[i % 256] as usize
}

fn cell(index: f64) -> usize {
    // Oracle: `int(floor(...)) % period` on values in i64 range.
    (index as i64).rem_euclid(PERIOD) as usize
}

/// Port of `SimplexNoise.noise2` with the default table (`snoise2`).
/// Custom tables / `randomize()` need RNG parity and are out of scope.
pub fn snoise2(x: f64, y: f64) -> f64 {
    // Oracle: `0.5 * (sqrt(3.0) - 1.0)` etc. with C `sqrt`.
    let (f2, g2) = (0.5 * (3.0f64.sqrt() - 1.0), (3.0 - 3.0f64.sqrt()) / 6.0);
    let s = (x + y) * f2;
    let (i, j) = ((x + s).floor(), (y + s).floor());
    let t = (i + j) * g2;
    let (x0, y0) = (x - (i - t), y - (j - t));
    let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
    let (x1, y1) = (x0 - i1 as f64 + g2, y0 - j1 as f64 + g2);
    let (x2, y2) = (x0 + g2 * 2.0 - 1.0, y0 + g2 * 2.0 - 1.0);
    let (ii, jj) = (cell(i), cell(j));
    let (gi0, gi1, gi2) = (
        perm(ii + perm(jj)) % 12,
        perm(ii + i1 + perm(jj + j1)) % 12,
        perm(ii + 1 + perm(jj + 1)) % 12,
    );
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

/// Port of `SimplexNoise.noise3` with the default table (`snoise3`).
pub fn snoise3(x: f64, y: f64, z: f64) -> f64 {
    const F3: f64 = 1.0 / 3.0;
    const G3: f64 = 1.0 / 6.0;
    let s = (x + y + z) * F3;
    let (i, j, k) = ((x + s).floor(), (y + s).floor(), (z + s).floor());
    let t = (i + j + k) * G3;
    let (x0, y0, z0) = (x - (i - t), y - (j - t), z - (k - t));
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
    let (x1, y1, z1) = (x0 - i1 as f64 + G3, y0 - j1 as f64 + G3, z0 - k1 as f64 + G3);
    let (x2, y2, z2) =
        (x0 - i2 as f64 + 2.0 * G3, y0 - j2 as f64 + 2.0 * G3, z0 - k2 as f64 + 2.0 * G3);
    let (x3, y3, z3) = (x0 - 1.0 + 3.0 * G3, y0 - 1.0 + 3.0 * G3, z0 - 1.0 + 3.0 * G3);
    let (ii, jj, kk) = (cell(i), cell(j), cell(k));
    let gi = [
        perm(ii + perm(jj + perm(kk))) % 12,
        perm(ii + i1 + perm(jj + j1 + perm(kk + k1))) % 12,
        perm(ii + i2 + perm(jj + j2 + perm(kk + k2))) % 12,
        perm(ii + 1 + perm(jj + 1 + perm(kk + 1))) % 12,
    ];
    let corner = [(x0, y0, z0), (x1, y1, z1), (x2, y2, z2), (x3, y3, z3)];
    let mut noise = 0.0;
    for n in 0..4 {
        let (cx, cy, cz) = corner[n];
        let tt = 0.6 - crate::euler::c_pow(cx, 2) - crate::euler::c_pow(cy, 2) - crate::euler::c_pow(cz, 2);
        if tt > 0.0 {
            let g = GRAD3[gi[n]];
            noise += crate::euler::c_pow(tt, 4) * (g[0] * cx + g[1] * cy + g[2] * cz);
        }
    }
    noise * 32.0
}
