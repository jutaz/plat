//! Minimal Matrix44 PoC mirroring `src/ezdxf/math/_matrix44.py`.
//!
//! Storage is a flat 16-element array in row-major order, same as the
//! oracle. Row vectors transform left to right (`vAB` applies A then B).
//! Parity cases use integer-valued matrices so naive and BLAS summation
//! orders agree bit-for-bit.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix44 {
    m: [f64; 16],
}

/// Python exception type name the matching failure would raise.
/// The JSON bridge compares these names, see `tests/test_rust_backend/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mat4Error {
    ValueError,
    IndexError,
}

impl std::fmt::Display for Mat4Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ValueError => write!(f, "ValueError"),
            Self::IndexError => write!(f, "IndexError"),
        }
    }
}

impl std::error::Error for Mat4Error {}

impl Matrix44 {
    pub fn identity() -> Self {
        Self {
            m: [
                1.0, 0.0, 0.0, 0.0, //
                0.0, 1.0, 0.0, 0.0, //
                0.0, 0.0, 1.0, 0.0, //
                0.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    /// Mirrors `Matrix44(values)` with 16 components.
    pub fn from_slice(values: &[f64]) -> Result<Self, Mat4Error> {
        if values.len() != 16 {
            return Err(Mat4Error::ValueError);
        }
        let mut m = [0.0; 16];
        m.copy_from_slice(values);
        Ok(Self { m })
    }

    /// Mirrors `Matrix44(row1, row2, row3, row4)`.
    pub fn from_rows(rows: [[f64; 4]; 4]) -> Self {
        let mut m = [0.0; 16];
        for (i, row) in rows.iter().enumerate() {
            m[i * 4..i * 4 + 4].copy_from_slice(row);
        }
        Self { m }
    }

    pub fn as_array(&self) -> [f64; 16] {
        self.m
    }

    fn check(row: i64, col: i64) -> Result<(usize, usize), Mat4Error> {
        if (0..4).contains(&row) && (0..4).contains(&col) {
            Ok((row as usize, col as usize))
        } else {
            Err(Mat4Error::IndexError)
        }
    }

    pub fn get(&self, row: i64, col: i64) -> Result<f64, Mat4Error> {
        let (r, c) = Self::check(row, col)?;
        Ok(self.m[r * 4 + c])
    }

    pub fn set(&mut self, row: i64, col: i64, value: f64) -> Result<(), Mat4Error> {
        let (r, c) = Self::check(row, col)?;
        self.m[r * 4 + c] = value;
        Ok(())
    }

    pub fn get_row(&self, row: i64) -> Result<[f64; 4], Mat4Error> {
        if !(0..4).contains(&row) {
            return Err(Mat4Error::IndexError);
        }
        let i = row as usize * 4;
        Ok([self.m[i], self.m[i + 1], self.m[i + 2], self.m[i + 3]])
    }

    pub fn mul(self, other: Self) -> Self {
        let mut m = [0.0; 16];
        for i in 0..4 {
            for j in 0..4 {
                let mut acc = 0.0;
                for k in 0..4 {
                    acc += self.m[i * 4 + k] * other.m[k * 4 + j];
                }
                m[i * 4 + j] = acc;
            }
        }
        Self { m }
    }

    /// Mirrors `Matrix44.chain(*matrices)`.
    pub fn chain(matrices: &[Self]) -> Self {
        let mut acc = Self::identity();
        for m in matrices {
            acc = acc.mul(*m);
        }
        acc
    }

    pub fn transform(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        let m = &self.m;
        [
            x * m[0] + y * m[4] + z * m[8] + m[12],
            x * m[1] + y * m[5] + z * m[9] + m[13],
            x * m[2] + y * m[6] + z * m[10] + m[14],
        ]
    }

    pub fn transform_direction(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        let m = &self.m;
        [
            x * m[0] + y * m[4] + z * m[8],
            x * m[1] + y * m[5] + z * m[9],
            x * m[2] + y * m[6] + z * m[10],
        ]
    }

    /// Mirrors `Matrix44.translate(dx, dy, dz)`.
    pub fn translate(dx: f64, dy: f64, dz: f64) -> Self {
        Self {
            m: [
                1.0, 0.0, 0.0, 0.0, //
                0.0, 1.0, 0.0, 0.0, //
                0.0, 0.0, 1.0, 0.0, //
                dx, dy, dz, 1.0,
            ],
        }
    }

    /// Mirrors `Matrix44.scale(sx[, sy[, sz]])`, `None` repeats `sx`.
    pub fn scale(sx: f64, sy: Option<f64>, sz: Option<f64>) -> Self {
        let sy = sy.unwrap_or(sx);
        let sz = sz.unwrap_or(sx);
        Self {
            m: [
                sx, 0.0, 0.0, 0.0, //
                0.0, sy, 0.0, 0.0, //
                0.0, 0.0, sz, 0.0, //
                0.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    /// Mirrors `Matrix44.z_rotate(angle)` (radians).
    pub fn z_rotate(angle: f64) -> Self {
        let (sin_a, cos_a) = angle.sin_cos();
        Self {
            m: [
                cos_a, sin_a, 0.0, 0.0, //
                -sin_a, cos_a, 0.0, 0.0, //
                0.0, 0.0, 1.0, 0.0, //
                0.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    /// Row slices like the oracle's `ux`/`uy`/`uz` properties.
    pub fn ux(&self) -> [f64; 3] {
        [self.m[0], self.m[1], self.m[2]]
    }

    pub fn uy(&self) -> [f64; 3] {
        [self.m[4], self.m[5], self.m[6]]
    }

    pub fn uz(&self) -> [f64; 3] {
        [self.m[8], self.m[9], self.m[10]]
    }

    pub fn is_finite(&self) -> bool {
        self.as_array().iter().all(|x| x.is_finite())
    }

    /// Mirrors `Matrix44.ucs(ux, uy, uz, origin)`: rows are the axes.
    pub fn ucs(ux: [f64; 3], uy: [f64; 3], uz: [f64; 3], origin: [f64; 3]) -> Self {
        Self {
            m: [
                ux[0], ux[1], ux[2], 0.0, //
                uy[0], uy[1], uy[2], 0.0, //
                uz[0], uz[1], uz[2], 0.0, //
                origin[0], origin[1], origin[2], 1.0,
            ],
        }
    }

    /// Mirrors `ucs_direction_from_wcs`: dot with the matrix rows.
    pub fn ucs_direction_from_wcs(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        let m = &self.m;
        [
            x * m[0] + y * m[1] + z * m[2],
            x * m[4] + y * m[5] + z * m[6],
            x * m[8] + y * m[9] + z * m[10],
        ]
    }

    /// Mirrors `Matrix44.transpose()` (inplace in Python; returns new here).
    pub fn transpose(&self) -> Self {
        let m = &self.m;
        Self {
            m: [
                m[0], m[4], m[8], m[12],
                m[1], m[5], m[9], m[13],
                m[2], m[6], m[10], m[14],
                m[3], m[7], m[11], m[15],
            ],
        }
    }
}

impl Default for Matrix44 {
    fn default() -> Self {
        Self::identity()
    }
}

impl std::ops::Mul for Matrix44 {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        self.mul(rhs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Mirrors tests/test_06_math/test_605_matrix44.py (PoC subset).
    const T1: [f64; 16] = [
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 1.0, 0.0, //
        1.0, 2.0, 3.0, 1.0,
    ];

    #[test]
    fn identity() {
        assert_eq!(Matrix44::identity().as_array()[0], 1.0);
        assert_eq!(Matrix44::identity().as_array()[15], 1.0);
        assert_eq!(Matrix44::identity().as_array()[12], 0.0);
    }

    #[test]
    fn bad_count_is_value_error() {
        assert_eq!(Matrix44::from_slice(&[0.0; 15]), Err(Mat4Error::ValueError));
        assert_eq!(Matrix44::from_slice(&[0.0; 17]), Err(Mat4Error::ValueError));
    }

    #[test]
    fn get_set() {
        let mut m = Matrix44::from_slice(&T1).unwrap();
        assert_eq!(m.get(3, 1), Ok(2.0));
        assert_eq!(m.get(0, 4), Err(Mat4Error::IndexError));
        m.set(0, 0, 5.0).unwrap();
        assert_eq!(m.get(0, 0), Ok(5.0));
        assert_eq!(m.set(4, 4, 0.0), Err(Mat4Error::IndexError));
    }

    #[test]
    fn translate_composes_by_addition() {
        let t2 = Matrix44::from_slice(&[
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            4.0, 5.0, 6.0, 1.0,
        ])
        .unwrap();
        let composed = Matrix44::from_slice(&T1).unwrap() * t2;
        assert_eq!(composed.get_row(3), Ok([5.0, 7.0, 9.0, 1.0]));
    }

    #[test]
    fn transform_applies_translation() {
        let m = Matrix44::from_slice(&T1).unwrap();
        assert_eq!(m.transform(10.0, 20.0, 30.0), [11.0, 22.0, 33.0]);
        assert_eq!(m.transform_direction(1.0, 0.0, 0.0), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn constructors_match_oracle_layout() {
        let t = Matrix44::translate(1.0, 2.0, 3.0);
        assert_eq!(t.get_row(3), Ok([1.0, 2.0, 3.0, 1.0]));
        let s = Matrix44::scale(2.0, None, Some(0.0));
        assert_eq!(s.as_array()[0], 2.0);
        assert_eq!(s.as_array()[5], 2.0);
        assert_eq!(s.as_array()[10], 0.0);
        // z_rotate(pi/4): cos on the diagonal, sin off-diagonal.
        let r = Matrix44::z_rotate(std::f64::consts::FRAC_PI_4);
        let c = std::f64::consts::FRAC_PI_4.cos();
        let s_ = std::f64::consts::FRAC_PI_4.sin();
        assert_eq!(r.as_array()[0], c);
        assert_eq!(r.as_array()[1], s_);
        assert_eq!(r.as_array()[4], -s_);
        assert_eq!(r.as_array()[5], c);
    }
}
