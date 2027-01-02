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

pub struct LocalMapping {
    origin: Vec3,
    scale: f64,
}

impl LocalMapping {
    pub fn to_world(&self, point: Vec3) -> Vec3 {
        self.origin.add(point.mul(self.scale))
    }

    pub fn vector_to_world(&self, vector: Vec3) -> Vec3 {
        vector.mul(self.scale)
    }

    pub fn point_to_local(&self, point: Vec3) -> Vec3 {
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

    pub fn vector_to_local(&self, vector: Vec3) -> Vec3 {
        if self.scale != 0.0 {
            Vec3::from_xyz(vector.x / self.scale, vector.y / self.scale, vector.z / self.scale)
        } else {
            vector
        }
    }

    pub fn scalar_to_world(&self, value: f64) -> f64 {
        value * self.scale
    }

    pub fn scalar_to_local(&self, value: f64) -> f64 {
        if self.scale != 0.0 {
            value / self.scale
        } else {
            value
        }
    }
}

pub fn localize_points(points: &[Vec3]) -> (Vec<Vec3>, LocalMapping) {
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

fn validate_order(order: i64) -> Result<i64, GeoError> {
    if !(2..=12).contains(&order) {
        return Err(GeoError::Value);
    }
    Ok(order)
}

fn validate_degree(degree: i64) -> Result<i64, GeoError> {
    if !(1..=11).contains(&degree) {
        return Err(GeoError::Value);
    }
    Ok(degree)
}

fn validate_bounded_count(count: i64, minimum: i64) -> Result<i64, GeoError> {
    if count < minimum {
        return Err(GeoError::Value);
    }
    if count > 1_000_000 {
        return Err(GeoError::Value);
    }
    Ok(count)
}

fn validate_fit_points(
    points: &[Vec3],
    min_count: usize,
    distinct_consecutive: bool,
) -> Result<Vec<Vec3>, GeoError> {
    for p in points {
        if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
            return Err(GeoError::Value);
        }
    }
    if points.len() < min_count {
        return Err(GeoError::Value);
    }
    if points.len() > 1 && points[1..].iter().all(|p| *p == points[0]) {
        return Err(GeoError::Value);
    }
    if distinct_consecutive
        && points.windows(2).any(|w| w[0] == w[1])
    {
        return Err(GeoError::Value);
    }
    Ok(points.to_vec())
}

fn validate_t_vector(t: &[f64], expected_length: i64) -> Result<Vec<f64>, GeoError> {
    if t.iter().any(|v| !v.is_finite()) {
        return Err(GeoError::Value);
    }
    if t.len() as i64 != expected_length {
        return Err(GeoError::Value);
    }
    if t.len() < 2 {
        return Err(GeoError::Value);
    }
    if t[0] != 0.0 || !crate::ocs::py_isclose(t[t.len() - 1], 1.0, 0.0) {
        return Err(GeoError::Value);
    }
    for pair in t.windows(2) {
        if pair[1] <= pair[0] {
            return Err(GeoError::Value);
        }
    }
    Ok(t.to_vec())
}

fn validate_knot_helper_args(
    n: i64,
    p: i64,
    t: &[f64],
    t_offset: i64,
    min_degree: i64,
) -> Result<(i64, i64, Vec<f64>), GeoError> {
    if p < min_degree || p >= 12 || p > n {
        return Err(GeoError::Value);
    }
    let expected_length = n + t_offset;
    if expected_length < 2 {
        return Err(GeoError::Value);
    }
    let values = validate_t_vector(t, expected_length)?;
    Ok((n, p, values))
}

fn validate_tangent_method(method: &str) -> Result<(), GeoError> {
    let name = method.to_lowercase();
    if name.starts_with("bez")
        || name.starts_with("3-p")
        || name.starts_with("5-p")
        || name.starts_with("dif")
    {
        Ok(())
    } else {
        Err(GeoError::Value)
    }
}


fn create_t_vector(points: &[Vec3], method: &str) -> Result<Vec<f64>, GeoError> {
    crate::parametrize::create_t_vector(points, method)
}

fn create_validated_t_vector(points: &[Vec3], method: &str) -> Result<Vec<f64>, GeoError> {
    let values = create_t_vector(points, method)?;
    if values.len() != points.len() {
        return Err(GeoError::Value);
    }
    Ok(values)
}

fn portable_lu_factor_pivot_recip(a: &[Vec<f64>]) -> (Vec<Vec<f64>>, Vec<usize>, usize) {
    // Left-looking DGETF2 with Haswell-matching GEMV/DOT/scal/swap primitives.
    // Ported from verified portable candidate (bitwise-equal to OpenBLAS dgetrf/dgetf2
    // and NumPy on the item 205 cases). Private small-row path only.
    let m = a.len();
    let n = a.first().map_or(0, |r| r.len());
    debug_assert_eq!(m, n);
    let mut buf = vec![0.0f64; m * n];
    for i in 0..m {
        for j in 0..n {
            buf[i + j * m] = a[i][j];
        }
    }
    let mut ipiv = vec![0usize; n];
    let mut info: usize = 0;
    let lda = m;

    #[inline(always)]
    fn dswap(buf: &mut [f64], n: usize, x_off: usize, incx: usize, y_off: usize, incy: usize) {
        let mut ix = x_off;
        let mut iy = y_off;
        for _ in 0..n {
            buf.swap(ix, iy);
            ix += incx;
            iy += incy;
        }
    }
    #[inline(always)]
    fn dscal(buf: &mut [f64], n: usize, alpha: f64, x_off: usize, incx: usize) {
        let mut ix = x_off;
        for _ in 0..n {
            buf[ix] *= alpha;
            ix += incx;
        }
    }
    #[inline(always)]
    fn idamax_first(buf: &[f64], n: usize, x_off: usize, incx: usize) -> usize {
        if n == 0 {
            return 0;
        }
        let mut ix = x_off;
        let mut maxv = buf[ix].abs();
        let mut imax: usize = 0;
        ix += incx;
        for i in 1..n {
            let v = buf[ix].abs();
            if v > maxv {
                maxv = v;
                imax = i;
            }
            ix += incx;
        }
        imax
    }
    #[inline(always)]
    fn ddot(buf: &[f64], n: usize, x_off: usize, incx: usize, y_off: usize, incy: usize) -> f64 {
        if n == 0 {
            return 0.0;
        }
        if incx == 1 && incy == 1 {
            let mut dot = 0.0f64;
            let n1 = n & !15usize;
            let mut i: usize = 0;
            while i < n1 {
                dot = dot
                    + (buf[y_off + i] * buf[x_off + i]
                        + buf[y_off + i + 1] * buf[x_off + i + 1]
                        + buf[y_off + i + 2] * buf[x_off + i + 2]
                        + buf[y_off + i + 3] * buf[x_off + i + 3]
                        + buf[y_off + i + 4] * buf[x_off + i + 4]
                        + buf[y_off + i + 5] * buf[x_off + i + 5]
                        + buf[y_off + i + 6] * buf[x_off + i + 6]
                        + buf[y_off + i + 7] * buf[x_off + i + 7]);
                i += 8;
            }
            while i < n {
                dot += buf[y_off + i] * buf[x_off + i];
                i += 1;
            }
            return dot;
        }
        let mut temp1 = 0.0f64;
        let mut temp2 = 0.0f64;
        let n1 = n & !3usize;
        let mut i: usize = 0;
        let mut ix = x_off;
        let mut iy = y_off;
        while i < n1 {
            let m1v = buf[iy] * buf[ix];
            let m2v = buf[iy + incy] * buf[ix + incx];
            let m3v = buf[iy + 2 * incy] * buf[ix + 2 * incx];
            let m4v = buf[iy + 3 * incy] * buf[ix + 3 * incx];
            ix += incx * 4;
            iy += incy * 4;
            temp1 = temp1 + (m1v + m3v);
            temp2 = temp2 + (m2v + m4v);
            i += 4;
        }
        while i < n {
            temp1 += buf[iy] * buf[ix];
            ix += incx;
            iy += incy;
            i += 1;
        }
        temp1 + temp2
    }
    #[inline(always)]
    fn dgemv_kernel_4x4(
        buf: &mut [f64],
        nb: usize,
        a0: usize,
        a1: usize,
        a2: usize,
        a3: usize,
        x0: f64,
        x1: f64,
        x2: f64,
        x3: f64,
        y_off: usize,
        alpha: f64,
    ) {
        let mut i: usize = 0;
        while i < nb {
            for r in i..(i + 4) {
                let mut t4 = buf[a0 + r] * x0;
                let mut t5 = buf[a1 + r] * x1;
                t4 = buf[a2 + r].mul_add(x2, t4);
                t5 = buf[a3 + r].mul_add(x3, t5);
                let p = t4 + t5;
                buf[y_off + r] = alpha.mul_add(p, buf[y_off + r]);
            }
            i += 4;
        }
    }
    #[inline(always)]
    fn dgemv_kernel_4x2(
        buf: &mut [f64],
        nb: usize,
        a0: usize,
        a1: usize,
        x0: f64,
        x1: f64,
        y_off: usize,
        alpha: f64,
    ) {
        let mut i: usize = 0;
        while i < nb {
            for r in i..(i + 4) {
                let t4 = buf[a0 + r] * x0;
                let t5 = buf[a1 + r] * x1;
                let p = t4 + t5;
                buf[y_off + r] = alpha.mul_add(p, buf[y_off + r]);
            }
            i += 4;
        }
    }
    #[inline(always)]
    fn dgemv_kernel_4x1(
        buf: &mut [f64],
        nb: usize,
        a0: usize,
        x0: f64,
        y_off: usize,
        alpha: f64,
    ) {
        let temp = alpha * x0;
        let mut i: usize = 0;
        while i < nb {
            for r in i..(i + 4) {
                buf[y_off + r] = buf[y_off + r] + buf[a0 + r] * temp;
            }
            i += 4;
        }
    }
    fn dgemv_n(
        buf: &mut [f64],
        m_rows: usize,
        n_cols: usize,
        alpha: f64,
        a_off: usize,
        lda: usize,
        x_off: usize,
        inc_x: usize,
        y_off: usize,
        _inc_y: usize,
    ) {
        if m_rows < 1 || n_cols < 1 || alpha == 0.0 {
            return;
        }
        let nbmax: usize = 2048;
        let n1 = n_cols >> 2;
        let n2 = n_cols & 3;
        let m3 = m_rows & 3;
        let m1_count = m_rows & !3usize;
        let m2_count: isize = ((m_rows & (nbmax - 1)) as isize) - (m3 as isize);

        let mut a_ptr = a_off;
        let mut y_ptr = y_off;
        let mut nb = nbmax;
        let mut m1_left: isize = m1_count as isize;
        while nb == nbmax {
            m1_left -= nb as isize;
            if m1_left < 0 {
                if m2_count == 0 {
                    break;
                }
                nb = m2_count as usize;
            }
            let mut ap0 = a_ptr;
            let mut ap1 = a_ptr + lda;
            let mut ap2 = ap1 + lda;
            let mut ap3 = ap2 + lda;
            let mut x_ptr = x_off;
            if inc_x == 1 {
                for _ in 0..n1 {
                    let x0 = buf[x_ptr];
                    let x1 = buf[x_ptr + 1];
                    let x2 = buf[x_ptr + 2];
                    let x3 = buf[x_ptr + 3];
                    dgemv_kernel_4x4(buf, nb, ap0, ap1, ap2, ap3, x0, x1, x2, x3, y_ptr, alpha);
                    ap0 += lda * 4;
                    ap1 += lda * 4;
                    ap2 += lda * 4;
                    ap3 += lda * 4;
                    x_ptr += 4;
                }
                if (n2 & 2) != 0 {
                    let x0 = buf[x_ptr];
                    let x1 = buf[x_ptr + 1];
                    dgemv_kernel_4x2(buf, nb, ap0, ap1, x0, x1, y_ptr, alpha);
                    ap0 += lda * 2;
                    ap1 += lda * 2;
                    x_ptr += 2;
                }
                if (n2 & 1) != 0 {
                    let x0 = buf[x_ptr];
                    dgemv_kernel_4x1(buf, nb, ap0, x0, y_ptr, alpha);
                }
            } else {
                for _ in 0..n1 {
                    let x0 = buf[x_ptr];
                    x_ptr += inc_x;
                    let x1 = buf[x_ptr];
                    x_ptr += inc_x;
                    let x2 = buf[x_ptr];
                    x_ptr += inc_x;
                    let x3 = buf[x_ptr];
                    x_ptr += inc_x;
                    dgemv_kernel_4x4(buf, nb, ap0, ap1, ap2, ap3, x0, x1, x2, x3, y_ptr, alpha);
                    ap0 += lda * 4;
                    ap1 += lda * 4;
                    ap2 += lda * 4;
                    ap3 += lda * 4;
                }
                for _ in 0..n2 {
                    let x0 = buf[x_ptr];
                    x_ptr += inc_x;
                    dgemv_kernel_4x1(buf, nb, ap0, x0, y_ptr, alpha);
                    ap0 += lda;
                }
            }
            a_ptr += nb;
            y_ptr += nb;
        }
        if m3 == 0 {
            return;
        }
        if m3 == 3 {
            let mut a_ptr3 = a_ptr;
            let mut x_ptr = x_off;
            let mut temp0 = 0.0f64;
            let mut temp1v = 0.0f64;
            let mut temp2v = 0.0f64;
            if lda == 3 && inc_x == 1 {
                let mut i: usize = 0;
                let n4 = n_cols & !3usize;
                while i < n4 {
                    temp0 += buf[a_ptr3 + 0] * buf[x_ptr + 0] + buf[a_ptr3 + 3] * buf[x_ptr + 1];
                    temp1v += buf[a_ptr3 + 1] * buf[x_ptr + 0] + buf[a_ptr3 + 4] * buf[x_ptr + 1];
                    temp2v += buf[a_ptr3 + 2] * buf[x_ptr + 0] + buf[a_ptr3 + 5] * buf[x_ptr + 1];
                    temp0 += buf[a_ptr3 + 6] * buf[x_ptr + 2] + buf[a_ptr3 + 9] * buf[x_ptr + 3];
                    temp1v += buf[a_ptr3 + 7] * buf[x_ptr + 2] + buf[a_ptr3 + 10] * buf[x_ptr + 3];
                    temp2v += buf[a_ptr3 + 8] * buf[x_ptr + 2] + buf[a_ptr3 + 11] * buf[x_ptr + 3];
                    a_ptr3 += 12;
                    x_ptr += 4;
                    i += 4;
                }
                while i < n_cols {
                    temp0 += buf[a_ptr3 + 0] * buf[x_ptr];
                    temp1v += buf[a_ptr3 + 1] * buf[x_ptr];
                    temp2v += buf[a_ptr3 + 2] * buf[x_ptr];
                    a_ptr3 += 3;
                    x_ptr += 1;
                    i += 1;
                }
            } else {
                for _ in 0..n_cols {
                    temp0 += buf[a_ptr3 + 0] * buf[x_ptr];
                    temp1v += buf[a_ptr3 + 1] * buf[x_ptr];
                    temp2v += buf[a_ptr3 + 2] * buf[x_ptr];
                    a_ptr3 += lda;
                    x_ptr += inc_x;
                }
            }
            buf[y_ptr + 0] += alpha * temp0;
            buf[y_ptr + 1] += alpha * temp1v;
            buf[y_ptr + 2] += alpha * temp2v;
            return;
        }
        if m3 == 2 {
            let mut a_ptr2 = a_ptr;
            let mut x_ptr = x_off;
            let mut temp0 = 0.0f64;
            let mut temp1v = 0.0f64;
            if lda == 2 && inc_x == 1 {
                let mut i: usize = 0;
                let n4 = n_cols & !3usize;
                while i < n4 {
                    temp0 += buf[a_ptr2 + 0] * buf[x_ptr + 0] + buf[a_ptr2 + 2] * buf[x_ptr + 1];
                    temp1v += buf[a_ptr2 + 1] * buf[x_ptr + 0] + buf[a_ptr2 + 3] * buf[x_ptr + 1];
                    temp0 += buf[a_ptr2 + 4] * buf[x_ptr + 2] + buf[a_ptr2 + 6] * buf[x_ptr + 3];
                    temp1v += buf[a_ptr2 + 5] * buf[x_ptr + 2] + buf[a_ptr2 + 7] * buf[x_ptr + 3];
                    a_ptr2 += 8;
                    x_ptr += 4;
                    i += 4;
                }
                while i < n_cols {
                    temp0 += buf[a_ptr2 + 0] * buf[x_ptr];
                    temp1v += buf[a_ptr2 + 1] * buf[x_ptr];
                    a_ptr2 += 2;
                    x_ptr += 1;
                    i += 1;
                }
            } else {
                for _ in 0..n_cols {
                    temp0 += buf[a_ptr2 + 0] * buf[x_ptr];
                    temp1v += buf[a_ptr2 + 1] * buf[x_ptr];
                    a_ptr2 += lda;
                    x_ptr += inc_x;
                }
            }
            buf[y_ptr + 0] += alpha * temp0;
            buf[y_ptr + 1] += alpha * temp1v;
            return;
        }
        if m3 == 1 {
            let mut a_ptr1 = a_ptr;
            let mut x_ptr = x_off;
            let mut temp = 0.0f64;
            if lda == 1 && inc_x == 1 {
                let mut i: usize = 0;
                let n4 = n_cols & !3usize;
                while i < n4 {
                    temp = temp
                        + (buf[a_ptr1 + i] * buf[x_ptr + i]
                            + buf[a_ptr1 + i + 1] * buf[x_ptr + i + 1]
                            + buf[a_ptr1 + i + 2] * buf[x_ptr + i + 2]
                            + buf[a_ptr1 + i + 3] * buf[x_ptr + i + 3]);
                    i += 4;
                }
                while i < n_cols {
                    temp += buf[a_ptr1 + i] * buf[x_ptr + i];
                    i += 1;
                }
            } else {
                for _ in 0..n_cols {
                    temp += buf[a_ptr1] * buf[x_ptr];
                    a_ptr1 += lda;
                    x_ptr += inc_x;
                }
            }
            buf[y_ptr] += alpha * temp;
        }
    }

    for j in 0..n {
        let length = if j < m { j } else { m };
        for i in 0..length {
            let ip = ipiv[i] - 1;
            if ip != i {
                let idx_i = i + j * lda;
                let idx_ip = ip + j * lda;
                buf.swap(idx_i, idx_ip);
            }
        }
        for i in 1..length {
            let x_off = i;
            let y_off = j * lda;
            let dot = ddot(&buf, i, x_off, lda, y_off, 1);
            let idx = i + j * lda;
            buf[idx] = buf[idx] - dot;
        }
        if j < m {
            let m_gemv = m - j;
            let n_gemv = j;
            if n_gemv > 0 {
                let a_off = j;
                let x_off = j * lda;
                let y_off = j + j * lda;
                dgemv_n(&mut buf, m_gemv, n_gemv, -1.0, a_off, lda, x_off, 1, y_off, 1);
            }
            let y_off = j + j * lda;
            let jp_rel = idamax_first(&buf, m - j, y_off, 1);
            let jp = j + jp_rel;
            ipiv[j] = jp + 1;
            let temp1 = buf[jp + j * lda];
            if temp1 != 0.0 {
                if temp1.abs() >= f64::MIN_POSITIVE {
                    let recip = 1.0 / temp1;
                    if jp != j {
                        dswap(&mut buf, j + 1, j, lda, jp, lda);
                    }
                    if j + 1 < m {
                        dscal(&mut buf, m - j - 1, recip, (j + 1) + j * lda, 1);
                    }
                }
            } else if info == 0 {
                info = j + 1;
            }
        }
    }

    let mut out = vec![vec![0.0f64; n]; m];
    for i in 0..m {
        for j in 0..n {
            out[i][j] = buf[i + j * m];
        }
    }
    (out, ipiv, info)
}

fn portable_apply_ipiv_to_b(b: &[Vec<f64>], ipiv: &[usize]) -> Vec<Vec<f64>> {
    let mut b2: Vec<Vec<f64>> = b.iter().map(|r| r.to_vec()).collect();
    for (i, &piv) in ipiv.iter().enumerate() {
        let j = piv - 1;
        if i != j {
            b2.swap(i, j);
        }
    }
    b2
}

fn portable_forward_sub_l_unit(lu: &[Vec<f64>], bp: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let n = lu.len();
    let nrhs = bp.first().map_or(0, |r| r.len());
    let mut y: Vec<Vec<f64>> = bp.iter().map(|r| r.to_vec()).collect();
    let unroll_m: usize = 4;
    let unroll_n: usize = 8;

    fn gemm_update_lt(
        y: &mut [Vec<f64>],
        lu: &[Vec<f64>],
        m_start: usize,
        m_size: usize,
        col_start: usize,
        n_size: usize,
        kk_start: usize,
        kk_count: usize,
    ) {
        if kk_count == 0 {
            return;
        }
        for r_local in 0..m_size {
            let r = m_start + r_local;
            for j in col_start..(col_start + n_size) {
                let dot = if m_size == 4 && n_size == 1 {
                    let mut acc0 = 0.0f64;
                    let mut acc1 = 0.0f64;
                    let mut acc2 = 0.0f64;
                    let mut acc3 = 0.0f64;
                    let mut p = kk_start;
                    let end = kk_start + kk_count;
                    while p + 8 <= end {
                        acc0 = lu[r][p + 0].mul_add(y[p + 0][j], acc0);
                        acc1 = lu[r][p + 1].mul_add(y[p + 1][j], acc1);
                        acc2 = lu[r][p + 2].mul_add(y[p + 2][j], acc2);
                        acc3 = lu[r][p + 3].mul_add(y[p + 3][j], acc3);
                        acc0 = lu[r][p + 4].mul_add(y[p + 4][j], acc0);
                        acc1 = lu[r][p + 5].mul_add(y[p + 5][j], acc1);
                        acc2 = lu[r][p + 6].mul_add(y[p + 6][j], acc2);
                        acc3 = lu[r][p + 7].mul_add(y[p + 7][j], acc3);
                        p += 8;
                    }
                    while p < end {
                        acc0 = lu[r][p].mul_add(y[p][j], acc0);
                        p += 1;
                    }
                    (acc0 + acc1) + (acc2 + acc3)
                } else {
                    let mut dot = 0.0f64;
                    for p in kk_start..(kk_start + kk_count) {
                        dot = lu[r][p].mul_add(y[p][j], dot);
                    }
                    dot
                };
                y[r][j] = y[r][j] + (-1.0) * dot;
            }
        }
    }

    fn solve_lt_block(
        y: &mut [Vec<f64>],
        lu: &[Vec<f64>],
        m_start: usize,
        m_size: usize,
        col_start: usize,
        n_size: usize,
    ) {
        for i in 0..m_size {
            let row = m_start + i;
            for j in col_start..(col_start + n_size) {
                let bb = y[row][j];
                y[row][j] = bb;
                for k in (i + 1)..m_size {
                    let krow = m_start + k;
                    y[krow][j] = y[krow][j] - bb * lu[krow][row];
                }
            }
        }
    }

    let mut n_chunks: Vec<(usize, usize)> = Vec::new();
    let mut jcount = nrhs >> 3;
    let mut col_off: usize = 0;
    while jcount > 0 {
        n_chunks.push((col_off, 8));
        col_off += 8;
        jcount -= 1;
    }
    let rem = nrhs & (unroll_n - 1);
    if rem != 0 {
        let mut j2 = unroll_n >> 1;
        while j2 > 0 {
            if (rem & j2) != 0 {
                n_chunks.push((col_off, j2));
                col_off += j2;
            }
            j2 >>= 1;
        }
    }

    for (col_start, n_size) in n_chunks {
        let mut kk: usize = 0;
        let mut i_blocks = n >> 2;
        let mut m_off: usize = 0;
        while i_blocks > 0 {
            if kk > 0 {
                gemm_update_lt(&mut y, lu, m_off, 4, col_start, n_size, 0, kk);
            }
            solve_lt_block(&mut y, lu, m_off, 4, col_start, n_size);
            m_off += 4;
            kk += 4;
            i_blocks -= 1;
        }
        let m_rem = n & (unroll_m - 1);
        if m_rem != 0 {
            let mut i2 = unroll_m >> 1;
            while i2 > 0 {
                if (m_rem & i2) != 0 {
                    if kk > 0 {
                        gemm_update_lt(&mut y, lu, m_off, i2, col_start, n_size, 0, kk);
                    }
                    solve_lt_block(&mut y, lu, m_off, i2, col_start, n_size);
                    m_off += i2;
                    kk += i2;
                }
                i2 >>= 1;
            }
        }
    }
    y
}

fn extract_u(lu: &[Vec<f64>], n: usize) -> Vec<Vec<f64>> {
    let mut u = vec![vec![0.0f64; n]; n];
    for i in 0..n {
        for j in i..n {
            u[i][j] = lu[i][j];
        }
    }
    u
}

fn blocked_upper_solve_ln(u: &[Vec<f64>], y: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let n = u.len();
    let nrhs = y.first().map_or(0, |r| r.len());
    let mut c: Vec<Vec<f64>> = y.iter().map(|r| r.to_vec()).collect();
    let unroll_m: usize = 4;
    let unroll_n: usize = 8;

    fn gemm_update_ut(
        u: &[Vec<f64>],
        c: &mut [Vec<f64>],
        m_block_start: usize,
        m_block_size: usize,
        col_start: usize,
        n_size: usize,
        k_start: usize,
        k_count: usize,
    ) {
        if k_count == 0 {
            return;
        }
        for r_local in 0..m_block_size {
            let r = m_block_start + r_local;
            for j in col_start..(col_start + n_size) {
                let dot = if m_block_size == 4 && n_size == 1 {
                    let mut acc0 = 0.0f64;
                    let mut acc1 = 0.0f64;
                    let mut acc2 = 0.0f64;
                    let mut acc3 = 0.0f64;
                    let mut p = k_start;
                    let end = k_start + k_count;
                    while p + 8 <= end {
                        acc0 = u[r][p + 0].mul_add(c[p + 0][j], acc0);
                        acc1 = u[r][p + 1].mul_add(c[p + 1][j], acc1);
                        acc2 = u[r][p + 2].mul_add(c[p + 2][j], acc2);
                        acc3 = u[r][p + 3].mul_add(c[p + 3][j], acc3);
                        acc0 = u[r][p + 4].mul_add(c[p + 4][j], acc0);
                        acc1 = u[r][p + 5].mul_add(c[p + 5][j], acc1);
                        acc2 = u[r][p + 6].mul_add(c[p + 6][j], acc2);
                        acc3 = u[r][p + 7].mul_add(c[p + 7][j], acc3);
                        p += 8;
                    }
                    while p < end {
                        acc0 = u[r][p].mul_add(c[p][j], acc0);
                        p += 1;
                    }
                    (acc0 + acc1) + (acc2 + acc3)
                } else {
                    let mut dot = 0.0f64;
                    for p in k_start..(k_start + k_count) {
                        dot = u[r][p].mul_add(c[p][j], dot);
                    }
                    dot
                };
                c[r][j] = c[r][j] + (-1.0) * dot;
            }
        }
    }

    fn solve_ln_block(
        u: &[Vec<f64>],
        c: &mut [Vec<f64>],
        m_block_start: usize,
        m_block_size: usize,
        col_start: usize,
        n_size: usize,
    ) {
        let mut ii: isize = m_block_size as isize - 1;
        while ii >= 0 {
            let row = m_block_start + (ii as usize);
            let aa = 1.0 / u[row][row];
            for j in col_start..(col_start + n_size) {
                let mut bb = c[row][j];
                bb *= aa;
                c[row][j] = bb;
                for k in 0..(ii as usize) {
                    let krow = m_block_start + k;
                    c[krow][j] = c[krow][j] - bb * u[krow][row];
                }
            }
            ii -= 1;
        }
    }

    let mut n_chunks: Vec<(usize, usize)> = Vec::new();
    let mut jcount = nrhs >> 3;
    let mut col_off: usize = 0;
    while jcount > 0 {
        n_chunks.push((col_off, 8));
        col_off += 8;
        jcount -= 1;
    }
    let rem = nrhs & (unroll_n - 1);
    if rem != 0 {
        let mut j2 = unroll_n >> 1;
        while j2 > 0 {
            if (rem & j2) != 0 {
                n_chunks.push((col_off, j2));
                col_off += j2;
            }
            j2 >>= 1;
        }
    }

    for (col_start, n_size) in n_chunks {
        let mut kk: usize = n;
        let mut i: usize = 1;
        while i < unroll_m {
            if (n & i) != 0 {
                let block_start = (n & !(i - 1)) - i;
                let right_count = n - kk;
                if right_count > 0 {
                    gemm_update_ut(u, &mut c, block_start, i, col_start, n_size, kk, right_count);
                }
                solve_ln_block(u, &mut c, block_start, i, col_start, n_size);
                kk -= i;
            }
            i *= 2;
        }
        let mut i_blocks = n >> 2;
        if i_blocks > 0 {
            let mut block_start = (n & !(unroll_m - 1)) - unroll_m;
            while i_blocks > 0 {
                let right_count = n - kk;
                if right_count > 0 {
                    gemm_update_ut(
                        u,
                        &mut c,
                        block_start,
                        unroll_m,
                        col_start,
                        n_size,
                        kk,
                        right_count,
                    );
                }
                solve_ln_block(u, &mut c, block_start, unroll_m, col_start, n_size);
                if block_start >= unroll_m {
                    block_start -= unroll_m;
                } else {
                    block_start = 0;
                }
                kk -= unroll_m;
                i_blocks -= 1;
            }
        }
    }
    c
}

fn model_solve_matrix(a_rows: &[Vec<f64>], b_rows: &[Vec<f64>]) -> Result<Vec<Vec<f64>>, GeoError> {
    let n = a_rows.len();
    let (lu, ipiv, info) = portable_lu_factor_pivot_recip(a_rows);
    if info != 0 {
        return Err(GeoError::ZeroDivision);
    }
    let bp = portable_apply_ipiv_to_b(b_rows, &ipiv);
    let y = portable_forward_sub_l_unit(&lu, &bp);
    let u = extract_u(&lu, n);
    for i in 0..n {
        if u[i][i] == 0.0 {
            return Err(GeoError::ZeroDivision);
        }
    }
    Ok(blocked_upper_solve_ln(&u, &y))
}

fn solve_local_points(rows: &[Vec<f64>], rhs: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
    let rhs_cols: Vec<Vec<f64>> = rhs.iter().map(|v| vec![v.x, v.y, v.z]).collect();
    let sol = if rows.len() < 20 {
        model_solve_matrix(rows, &rhs_cols)?
    } else {
        let (m1, m2) = crate::linalg::detect_banded_matrix(rows, false);
        let cm = crate::linalg::compact_banded_matrix(rows, m1, m2)?;
        let (upper, lower, index) = crate::linalg::lu_decompose_band(&cm, m1, m2)?;
        let cols = rhs_cols.first().map_or(0, |r| r.len());
        let mut solved: Vec<Vec<f64>> = Vec::with_capacity(cols);
        for c in 0..cols {
            let col: Vec<f64> = rhs_cols.iter().map(|r| r[c]).collect();
            solved.push(crate::linalg::solve_banded_vector(
                &col, &upper, &lower, &index, m1, m2,
            )?);
        }
        let n = rows.len();
        (0..n)
            .map(|r| solved.iter().map(|c| c[r]).collect())
            .collect()
    };
    Ok(sol
        .into_iter()
        .map(|r| Vec3::from_xyz(r[0], r[1], r[2]))
        .collect())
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
        if cps.iter().any(|p| !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite()) {
            return Err(GeoError::Value);
        }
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
    if order < 2 || order > 12 || order > n + 1 {
        return Err(GeoError::DxfValue);
    }
    let expected_length = if constrained { n - 1 } else { n + 1 };
    if expected_length < 2 {
        return Err(GeoError::Value);
    }
    let t = validate_t_vector(t, expected_length)?;
    match method {
        "average" => {
            if constrained {
                averaged_knots_constrained(n, p, &t)
            } else {
                averaged_knots_unconstrained(n, p, &t)
            }
        }
        "natural" => {
            if constrained {
                natural_knots_constrained(n, p, &t)
            } else {
                natural_knots_unconstrained(n, p, &t)
            }
        }
        _ => Err(GeoError::Value),
    }
}

/// Mirrors `averaged_knots_unconstrained`.
pub fn averaged_knots_unconstrained(n: i64, p: i64, t: &[f64]) -> Result<Vec<f64>, GeoError> {
    let (_, p, t) = validate_knot_helper_args(n, p, t, 1, 1)?;
    let mut knots = vec![0.0; (p + 1) as usize];
    for j in 1..(n - p + 1) {
        let lo = j as usize;
        let hi = (j + p).min(t.len() as i64).max(0) as usize;
        let slice = if lo <= hi && lo <= t.len() { &t[lo..hi] } else { &[][..] };
        knots.push(crate::constructions::py_sum(slice) / p as f64);
    }
    if knots.last().copied().unwrap_or(0.0) > 1.0 {
        return Err(GeoError::Value);
    }
    knots.extend(vec![1.0; (p + 1) as usize]);
    Ok(knots)
}

/// Mirrors `averaged_knots_constrained`.
pub fn averaged_knots_constrained(n: i64, p: i64, t: &[f64]) -> Result<Vec<f64>, GeoError> {
    let (_, p, t) = validate_knot_helper_args(n, p, t, -1, 1)?;
    let order = (p + 1) as usize;
    let mut knots = vec![0.0; order];
    for j in 0..(n - p) {
        let lo = j.max(0) as usize;
        let hi = (j + p).min(t.len() as i64).max(0) as usize;
        let slice = if lo <= hi && lo <= t.len() { &t[lo..hi] } else { &[][..] };
        knots.push(crate::constructions::py_sum(slice) / p as f64);
    }
    knots.extend(vec![1.0; order]);
    if knots.len() as i64 != n + p + 2 {
        return Err(GeoError::Value);
    }
    if knots[order..knots.len() - order]
        .iter()
        .any(|value| !(*value > 0.0 && *value < 1.0))
    {
        return Err(GeoError::Value);
    }
    Ok(knots)
}

/// Mirrors `natural_knots_unconstrained`.
pub fn natural_knots_unconstrained(n: i64, p: i64, t: &[f64]) -> Result<Vec<f64>, GeoError> {
    let (_, p, t) = validate_knot_helper_args(n, p, t, 1, 1)?;
    let mut knots = vec![0.0; (p + 1) as usize];
    let lo = 2usize.min(t.len());
    let hi = (n - p + 2).max(0).min(t.len() as i64) as usize;
    if lo <= hi {
        knots.extend_from_slice(&t[lo..hi]);
    }
    knots.extend(vec![1.0; (p + 1) as usize]);
    Ok(knots)
}

/// Mirrors `natural_knots_constrained`.
pub fn natural_knots_constrained(n: i64, p: i64, t: &[f64]) -> Result<Vec<f64>, GeoError> {
    let (_, p, t) = validate_knot_helper_args(n, p, t, -1, 1)?;
    let mut knots = vec![0.0; (p + 1) as usize];
    let lo = 1usize.min(t.len());
    let hi = (n - p + 1).max(0).min(t.len() as i64) as usize;
    if lo <= hi {
        knots.extend_from_slice(&t[lo..hi]);
    }
    knots.extend(vec![1.0; (p + 1) as usize]);
    Ok(knots)
}

/// Mirrors `double_knots`.
pub fn double_knots(n: i64, p: i64, t: &[f64]) -> Result<Vec<f64>, GeoError> {
    let (_, p, t) = validate_knot_helper_args(n, p, t, 1, 2)?;
    let mut u = vec![0.0; (p + 1) as usize];
    let mut prev_t = 0.0;
    let mut u1 = vec![];
    for &t1 in &t[1..t.len() - 1] {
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
    let take = (n * 2 - p).max(0) as usize;
    u.extend(u1.into_iter().take(take));
    u.push((t[t.len() - 2] + 1.0) / 2.0);
    u.extend(vec![1.0; (p + 1) as usize]);
    Ok(u)
}

/// Mirrors `local_cubic_bspline_interpolation_from_tangents`.
pub fn local_cubic_from_tangents(
    fit_points: &[Vec3],
    tangents: &[Vec3],
) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    for p in fit_points.iter().chain(tangents.iter()) {
        if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
            return Err(GeoError::Value);
        }
    }
    if fit_points.len() != tangents.len() {
        return Err(GeoError::Value);
    }
    if fit_points.len() < 3 {
        return Err(GeoError::Value);
    }
    if fit_points.len() > 1 && fit_points[1..].iter().all(|p| *p == fit_points[0]) {
        return Err(GeoError::Value);
    }
    if fit_points.windows(2).any(|w| w[0] == w[1]) {
        return Err(GeoError::Value);
    }
    let mut unit_tangents = vec![];
    for tangent in tangents {
        if tangent.magnitude() == 0.0 {
            return Err(GeoError::Value);
        }
        unit_tangents.push(tangent.normalize(1.0));
    }
    let order = 4i64;
    let (local_points, mapping) = localize_points(fit_points);
    let mut local_control_points = vec![local_points[0]];
    let mut u = 0.0;
    let mut params = vec![];
    for i in 0..local_points.len() - 1 {
        let p0 = local_points[i];
        let p3 = local_points[i + 1];
        let t0 = unit_tangents[i];
        let t3 = unit_tangents[i + 1];
        let a = 16.0 - t0.add(t3).magnitude_square();
        let b = 12.0 * p3.sub(p0).dot(t0.add(t3));
        let c = -36.0 * p3.sub(p0).magnitude_square();
        let roots = crate::linalg::quadratic_equation(a, b, c, 1e-12)?;
        if roots.len() != 2 {
            return Err(GeoError::Value);
        }
        let alpha = roots.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        if alpha <= 0.0 {
            return Err(GeoError::Value);
        }
        let p1 = p0.add(t0.mul(alpha).div(3.0));
        let p2 = p3.sub(t3.mul(alpha).div(3.0));
        local_control_points.push(p1);
        local_control_points.push(p2);
        let delta_u = 3.0 * p1.sub(p0).magnitude();
        if delta_u <= 0.0 {
            return Err(GeoError::Value);
        }
        u += delta_u;
        params.push(u);
    }
    local_control_points.push(*local_points.last().ok_or(GeoError::Index)?);
    let mut knots = vec![0.0; order as usize];
    let max_u = *params.last().ok_or(GeoError::Index)?;
    if max_u <= 0.0 {
        return Err(GeoError::Value);
    }
    for v in &params[..params.len() - 1] {
        let knot = v / max_u;
        knots.extend([knot, knot]);
    }
    knots.extend([1.0; 4]);
    let mut control_points: Vec<Vec3> = local_control_points
        .into_iter()
        .map(|p| mapping.to_world(p))
        .collect();
    control_points[0] = fit_points[0];
    let last = fit_points.len() - 1;
    let cp_last = control_points.len() - 1;
    control_points[cp_last] = fit_points[last];
    if knots.len() as i64
        != required_knot_values(control_points.len() as i64, order)?
    {
        return Err(GeoError::Value);
    }
    Ok((control_points, knots))
}

/// Mirrors `local_cubic_bspline_interpolation`.
pub fn local_cubic_interpolation(
    fit_points: &[Vec3],
    method: &str,
    tangents: Option<Vec<Vec3>>,
) -> Result<BSpline, GeoError> {
    let fit_points = validate_fit_points(fit_points, 3, true)?;
    validate_tangent_method(method)?;
    let tangents = match tangents {
        Some(t) => {
            for p in &t {
                if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
                    return Err(GeoError::Value);
                }
            }
            if t.len() != fit_points.len() {
                return Err(GeoError::Value);
            }
            t
        }
        None => {
            let (local_points, _) = localize_points(&fit_points);
            crate::parametrize::estimate_tangents(&local_points, method, true)?
        }
    };
    let (control_points, knots) = local_cubic_from_tangents(&fit_points, &tangents)?;
    BSpline::new(control_points, 4, Some(knots), None)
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

/// `np.searchsorted(a, v, side="left")`: first index with `a[i] >= v`.
fn searchsorted_left(a: &[f64], v: f64) -> usize {
    let (mut lo, mut hi) = (0usize, a.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if a[mid] < v {
            lo = mid + 1;
        } else {
            hi = mid;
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
    let binom = |k: i64, i: i64| -> Result<f64, GeoError> {
        if i > k || i < 0 || k < 0 {
            return Ok(0.0);
        }
        // Oracle `linalg.binomial_coefficient`: exact factorials as
        // floats, `0.0` when `i > k`.
        crate::linalg::binomial_coefficient(k, i)
    };
    bezalfs[0][0] = 1.0;
    bezalfs[ph as usize][p as usize] = 1.0;
    for i in 1..=ph2 {
        // Oracle: `1.0 / binom` raises ZeroDivisionError when 0.
        let inv = 1.0 / binom(ph, i)?;
        if !inv.is_finite() {
            return Err(GeoError::ZeroDivision);
        }
        let mpi = p.min(i);
        let mut j = 0.max(i - t);
        while j <= mpi {
            bezalfs[i as usize][j as usize] = inv * binom(p, j)? * binom(t, i - j)?;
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

/// Mirrors `split_bspline`.
pub fn split_bspline(
    cps: &[Vec3],
    order: i64,
    knots: &[f64],
    weights: &[f64],
    t: f64,
) -> Result<(BSpline, BSpline), GeoError> {
    let spline = BSpline::new(
        cps.to_vec(),
        order,
        Some(knots.to_vec()),
        if weights.is_empty() { None } else { Some(weights.to_vec()) },
    )?;
    let order = spline.order();
    let source_knots = spline.knot_list();
    let (start, end) = spline.spline_domain()?;
    let domain_span = end - start;
    let mut tol: f64 = 1e-12;
    if domain_span > 0.0 {
        tol = tol.min(domain_span * 1e-12);
    }
    let mut nearest = source_knots[0];
    let mut best = (nearest - t).abs();
    for &k in &source_knots[1..] {
        let d = (k - t).abs();
        if d < best {
            best = d;
            nearest = k;
        }
    }
    let mut t = t;
    if (nearest - t).abs() <= tol {
        t = nearest;
    }
    if t <= start + tol || t >= end - tol {
        return Err(GeoError::Value);
    }
    let count = source_knots.iter().filter(|k| **k == t).count() as i64;
    let missing = order - count;
    let insertions = vec![t; missing.max(0) as usize];
    let refined = spline.knot_refinement(&insertions)?;
    let knots = refined.knot_list();
    let span = searchsorted_right(&knots, t);
    let knots1 = knots[..span].to_vec();
    let mut knots2 = vec![t; order as usize];
    knots2.extend_from_slice(&knots[span..]);
    let split_index = knots1.len() as i64 - order;
    if split_index < 0 {
        return Err(GeoError::Value);
    }
    let split_index = split_index as usize;
    let points = refined.control_points();
    let points1 = points[..split_index].to_vec();
    let points2 = points[split_index..].to_vec();
    let weights = refined.weight_list();
    let (weights1, weights2) = if weights.is_empty() {
        (vec![], vec![])
    } else {
        (
            weights[..split_index].to_vec(),
            weights[split_index..].to_vec(),
        )
    };
    Ok((
        BSpline::new(
            points1,
            order,
            Some(knots1),
            if weights1.is_empty() { None } else { Some(weights1) },
        )?,
        BSpline::new(
            points2,
            order,
            Some(knots2),
            if weights2.is_empty() { None } else { Some(weights2) },
        )?,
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
    if !(point.x.is_finite() && point.y.is_finite() && point.z.is_finite()) {
        return Err(GeoError::Value);
    }
    if epsilon < 0.0 || !epsilon.is_finite() {
        return Err(GeoError::Value);
    }
    let max_iterations = validate_bounded_count(max_iterations, 1)?;
    let init = validate_bounded_count(init, 1)?;
    let (start_t, end_t) = spline.spline_domain()?;
    let span = end_t - start_t;
    let (local_points, mapping) = localize_points(&spline.control_points());
    let evaluator = Evaluator::new(spline.basis.clone(), local_points);
    let local_target = mapping.point_to_local(point);
    let local_epsilon = mapping.scalar_to_local(epsilon);
    let mut prev_distance = f64::INFINITY;
    let mut u = start_t + span * 0.5;
    let t = crate::constructions::linspace(start_t, end_t, init);
    for u1 in &t {
        let p = evaluator.point(*u1)?;
        let distance = local_target.distance(p);
        if distance < prev_distance {
            u = *u1;
            prev_distance = distance;
        }
    }
    let mut no_progress = 0i64;
    for _ in 0..max_iterations {
        let ders = evaluator.derivative(u, 1)?;
        let (p, dpdu) = (ders[0], ders[1]);
        let diff = p.sub(local_target);
        let distance = diff.magnitude();
        if distance < local_epsilon {
            break;
        }
        if crate::ocs::py_isclose(prev_distance, distance, 0.0) {
            no_progress += 1;
            if no_progress > 2 {
                break;
            }
        } else {
            no_progress = 0;
        }
        prev_distance = distance;
        let denominator = dpdu.dot(dpdu);
        if denominator == 0.0 {
            break;
        }
        let step = diff.dot(dpdu) / denominator;
        let next_u = u - step;
        if next_u <= start_t {
            u = start_t;
        } else if next_u >= end_t {
            u = end_t;
        } else {
            u = next_u;
        }
    }
    Ok(u.max(start_t).min(end_t))
}

/// Mirrors `Measurement`.
pub struct Measurement {
    start_t: f64,
    end_t: f64,
    params: Vec<f64>,
    distances: Vec<f64>,
    offsets: Vec<f64>,
    extmin: Vec3,
    extmax: Vec3,
}

impl Measurement {
    pub fn new(spline: &BSpline, segments: i64) -> Result<Measurement, GeoError> {
        let segments = validate_bounded_count(segments, 1)?;
        let (start_t, end_t) = spline.spline_domain()?;
        let params = crate::constructions::linspace(start_t, end_t, segments + 1);
        let (local_control_points, mapping) = localize_points(&spline.control_points());
        let evaluator = Evaluator::new(spline.basis.clone(), local_control_points);
        let local_points: Vec<Vec3> = params
            .iter()
            .map(|t| evaluator.point(*t))
            .collect::<Result<_, _>>()?;
        let world_points: Vec<Vec3> = local_points
            .iter()
            .map(|p| mapping.to_world(*p))
            .collect();
        let mut lo = Vec3::from_xyz(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut hi = Vec3::from_xyz(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in &world_points {
            lo = Vec3::from_xyz(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Vec3::from_xyz(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
        let mut local_distances = vec![0.0; local_points.len()];
        let mut prev = local_points[0];
        for (i, p) in local_points.iter().enumerate() {
            local_distances[i] = prev.distance(*p);
            prev = *p;
        }
        let distances: Vec<f64> = local_distances
            .iter()
            .map(|d| mapping.scalar_to_world(*d))
            .collect();
        let mut offsets = vec![0.0; distances.len()];
        let mut acc = 0.0;
        for (i, d) in distances.iter().enumerate() {
            acc += d;
            offsets[i] = acc;
        }
        Ok(Measurement {
            start_t,
            end_t,
            params,
            distances,
            offsets,
            extmin: lo,
            extmax: hi,
        })
    }

    pub fn length(&self) -> f64 {
        *self.offsets.last().unwrap_or(&0.0)
    }

    pub fn extents(&self) -> (Vec3, Vec3) {
        (self.extmin, self.extmax)
    }

    pub fn distance(&self, t: f64) -> f64 {
        if t <= self.start_t {
            return 0.0;
        }
        if t >= self.end_t {
            return self.length();
        }
        let index = searchsorted_right(&self.params, t);
        if index >= self.params.len() {
            return self.length();
        }
        let t1 = self.params[index - 1];
        let t2 = self.params[index];
        if t2 <= t1 {
            return self.offsets[index - 1];
        }
        let distance = self.distances[index] * ((t - t1) / (t2 - t1));
        self.offsets[index - 1] + distance
    }

    pub fn param_at(&self, distance: f64) -> f64 {
        let total_length = self.length();
        if distance <= 0.0 {
            return self.start_t;
        }
        if total_length <= 0.0 || distance >= total_length {
            return self.end_t;
        }
        let index = searchsorted_left(&self.offsets, distance);
        if index == 0 {
            return self.start_t;
        }
        if index >= self.params.len() {
            return self.end_t;
        }
        let prev = index - 1;
        let prev_distance = distance - self.offsets[prev];
        let t1 = self.params[prev];
        let t2 = self.params[index];
        let segment_length = self.distances[index];
        if segment_length <= 0.0 {
            return t1;
        }
        t1 + (t2 - t1) * (prev_distance / segment_length)
    }

    pub fn divide(&self, count: i64) -> Result<Vec<f64>, GeoError> {
        if count < 1 {
            return Err(GeoError::Value);
        }
        let total = self.length();
        if total <= 0.0 {
            return Ok(vec![]);
        }
        let end_t = self.end_t;
        let mut result = vec![];
        for index in 1..count {
            let t = self.param_at(total * index as f64 / count as f64);
            if !crate::ocs::py_isclose(end_t, t, 0.0) {
                result.push(t);
            }
        }
        Ok(result)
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
        let knot_tol = (knots[knots.len() - 1] - knots[0]) * 1e-12;
        let is_equal_knot = |a: f64, b: f64| -> bool { (a - b).abs() <= knot_tol };
        let m = n + p + 1;
        let mut a = p;
        let mut b = p + 1;
        let mut bezier: Vec<Vec3> =
            cps[..((p + 1) as usize).min(cps.len())].to_vec();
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
            while b < m && is_equal_knot(ku(b + 1)?, ku(b)?) {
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
                        let previous = bezier[ik1];
                        bezier[ik] = previous.add(bezier[ik].sub(previous).mul(alpha));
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
        let level = validate_bounded_count(level, 1)?;
        if level > 20 {
            return Err(GeoError::Value);
        }
        let mut params = create_t_vector(&self.cps, "chord")?;
        if params.is_empty() {
            return Ok(params);
        }
        let segment_count = (params.len() as i64 - 1) * (1i64 << (level - 1));
        if segment_count > 1_000_000 {
            return Err(GeoError::Value);
        }
        let (start_t, end_t) = self.spline_domain()?;
        if start_t != 0.0 || end_t != 1.0 {
            let span = end_t - start_t;
            params = params.iter().map(|p| start_t + p * span).collect();
        }
        for _ in 0..(level - 1) {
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
        let level = validate_bounded_count(level, 1)?;
        let points = match segments {
            None => self.points(&self.approximation_params(level)?)?,
            Some(n) => {
                let n = validate_bounded_count(n, 1)?;
                self.approximate(n)?
            }
        };
        crate::parametrize::cubic_bezier_curves(&points)
    }

    /// Mirrors `BSpline.ellipse_approximation`.
    pub fn ellipse_approximation(
        ellipse: &crate::ellipse::EllipseGeom,
        num: i64,
    ) -> Result<BSpline, GeoError> {
        let x_axis = ellipse.major_axis.normalize(1.0);
        let y_axis = ellipse.minor_axis.normalize(1.0);
        let radius_x = ellipse.major_axis.magnitude();
        let radius_y = radius_x * ellipse.ratio;
        let pts: Vec<Vec3> = ellipse
            .params(num)?
            .into_iter()
            .map(|param| {
                let x = x_axis.mul(param.cos() * radius_x);
                let y = y_axis.mul(param.sin() * radius_y);
                ellipse.center.add(x.add(y))
            })
            .collect();
        global_bspline_interpolation(&pts, 2, None, "chord")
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
        global_bspline_interpolation(&pts, 2, None, "chord")
    }

    /// Mirrors `BSpline.from_fit_points`.
    pub fn from_fit_points(points: &[Vec3], degree: i64, method: &str) -> Result<BSpline, GeoError> {
        global_bspline_interpolation(points, degree, None, method)
    }

    /// Mirrors `BSpline.from_ellipse`.
    pub fn from_ellipse(ellipse: &crate::ellipse::EllipseGeom) -> Result<BSpline, GeoError> {
        rational_bspline_from_ellipse(
            ellipse.center,
            ellipse.major_axis,
            ellipse.minor_axis,
            ellipse.start_param,
            ellipse.end_param,
            1,
        )
    }

    /// Mirrors `BSpline.from_arc`.
    pub fn from_arc(arc: &crate::constructions::Arc) -> Result<BSpline, GeoError> {
        rational_bspline_from_arc(
            Vec3::from_xyz(arc.center.0, arc.center.1, 0.0),
            arc.radius,
            arc.start_angle.to_degrees(),
            arc.end_angle.to_degrees(),
            1,
        )
    }
}

/// Mirrors `unconstrained_global_bspline_interpolation`.
pub fn unconstrained_global_bspline_interpolation(
    fit_points: &[Vec3],
    degree: i64,
    t_vector: &[f64],
    knot_generation_method: &str,
) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    let points = validate_fit_points(fit_points, 2, true)?;
    let degree = validate_degree(degree)?;
    if t_vector.len() != points.len() {
        return Err(GeoError::Value);
    }
    let knots = knots_from_parametrization(
        points.len() as i64 - 1,
        degree,
        t_vector,
        knot_generation_method,
        false,
    )?;
    let basis = Basis::new(knots.clone(), degree + 1, points.len() as i64, None)?;
    let rows: Vec<Vec<f64>> = t_vector
        .iter()
        .map(|t| basis.basis_vector(*t))
        .collect::<Result<_, _>>()?;
    let (local_points, mapping) = localize_points(&points);
    let local_cps = solve_local_points(&rows, &local_points)?;
    let mut control_points: Vec<Vec3> = local_cps
        .into_iter()
        .map(|p| mapping.to_world(p))
        .collect();
    if let Some(first) = control_points.first_mut() {
        *first = points[0];
    }
    if let Some(last) = control_points.last_mut() {
        *last = points[points.len() - 1];
    }
    Ok((control_points, knots))
}

/// Mirrors `global_bspline_interpolation_end_tangents`.
pub fn global_bspline_interpolation_end_tangents(
    fit_points: &[Vec3],
    start_tangent: Vec3,
    end_tangent: Vec3,
    degree: i64,
    t_vector: &[f64],
    knot_generation_method: &str,
) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    let points = validate_fit_points(fit_points, 2, true)?;
    for p in [start_tangent, end_tangent] {
        if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
            return Err(GeoError::Value);
        }
    }
    let degree = validate_degree(degree)?;
    let n = points.len() as i64 - 1;
    let p = degree;
    if t_vector.len() != points.len() {
        return Err(GeoError::Value);
    }
    let knots = knots_from_parametrization(
        n + 2,
        p,
        t_vector,
        knot_generation_method,
        true,
    )?;
    let basis = Basis::new(knots.clone(), p + 1, n + 3, None)?;
    let mut rows: Vec<Vec<f64>> = t_vector
        .iter()
        .map(|u| basis.basis_vector(*u))
        .collect::<Result<_, _>>()?;
    let spacing = vec![0.0; (n + 1) as usize];
    let mut row1 = vec![-1.0, 1.0];
    row1.extend(spacing.iter().copied());
    rows.insert(1, row1);
    let mut row2 = spacing;
    row2.extend([-1.0, 1.0]);
    let insert_at = rows.len() - 1;
    rows.insert(insert_at, row2);
    let (local_points, mapping) = localize_points(&points);
    let mut local_points = local_points;
    let local_start = mapping.vector_to_local(start_tangent);
    let local_end = mapping.vector_to_local(end_tangent);
    let k1 = knots[py_idx(knots.len(), p + 1)?] / p as f64;
    local_points.insert(1, local_start.mul(k1));
    let k2 = knots[py_idx(knots.len(), knots.len() as i64 - (p + 2))?];
    let k2_factor = (1.0 - k2) / p as f64;
    let insert_end = local_points.len() - 1;
    local_points.insert(insert_end, local_end.mul(k2_factor));
    let local_cps = solve_local_points(&rows, &local_points)?;
    let mut control_points: Vec<Vec3> = local_cps
        .into_iter()
        .map(|p| mapping.to_world(p))
        .collect();
    if let Some(first) = control_points.first_mut() {
        *first = points[0];
    }
    if let Some(last) = control_points.last_mut() {
        *last = points[points.len() - 1];
    }
    Ok((control_points, knots))
}

/// Mirrors `cad_fit_point_interpolation`.
pub fn cad_fit_point_interpolation(
    fit_points: &[Vec3],
) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    let points = validate_fit_points(fit_points, 2, true)?;
    let t_vector = create_validated_t_vector(&points, "chord")?;
    let n = points.len() as i64 - 1;
    let p = 3i64;
    let knots = knots_from_parametrization(n + 2, p, &t_vector, "natural", true)?;
    let basis = Basis::new(knots.clone(), p + 1, n + 3, None)?;
    let mut rows: Vec<Vec<f64>> = t_vector
        .iter()
        .map(|u| basis.basis_vector(*u))
        .collect::<Result<_, _>>()?;
    let up1 = knots[py_idx(knots.len(), p + 1)?];
    let up2 = knots[py_idx(knots.len(), p + 2)?];
    let f = p as f64 * (p as f64 - 1.0) / up1;
    let c1 = vec![f / up1, -f * (up1 + up2) / (up1 * up2), f / up2];
    let m = knots.len() as i64 - 1;
    let ump1 = knots[py_idx(knots.len(), m - p - 1)?];
    let ump2 = knots[py_idx(knots.len(), m - p - 2)?];
    let g = p as f64 * (p as f64 - 1.0) / (1.0 - ump1);
    let c2 = vec![
        g / (1.0 - ump2),
        -g * (2.0 - ump1 - ump2) / (1.0 - ump1) / (1.0 - ump2),
        g / (1.0 - ump1),
    ];
    let spacing = vec![0.0; n as usize];
    let mut row1 = c1;
    row1.extend(spacing.iter().copied());
    rows.insert(1, row1);
    let mut row2 = spacing;
    row2.extend(c2);
    let insert_at = rows.len() - 1;
    rows.insert(insert_at, row2);
    let (local_points, mapping) = localize_points(&points);
    let mut local_points = local_points;
    local_points.insert(1, Vec3::new());
    let insert_end = local_points.len() - 1;
    local_points.insert(insert_end, Vec3::new());
    let local_cps = solve_local_points(&rows, &local_points)?;
    let mut control_points: Vec<Vec3> = local_cps
        .into_iter()
        .map(|p| mapping.to_world(p))
        .collect();
    if let Some(first) = control_points.first_mut() {
        *first = points[0];
    }
    if let Some(last) = control_points.last_mut() {
        *last = points[points.len() - 1];
    }
    Ok((control_points, knots))
}

/// Mirrors `global_bspline_interpolation_first_derivatives`.
pub fn global_bspline_interpolation_first_derivatives(
    fit_points: &[Vec3],
    derivatives: &[Vec3],
    degree: i64,
    t_vector: &[f64],
) -> Result<(Vec<Vec3>, Vec<f64>), GeoError> {
    let points = validate_fit_points(fit_points, 2, true)?;
    for p in derivatives {
        if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
            return Err(GeoError::Value);
        }
    }
    if derivatives.len() != points.len() {
        return Err(GeoError::Value);
    }
    let p = validate_degree(degree)?;
    if t_vector.len() != points.len() {
        return Err(GeoError::Value);
    }
    let n = points.len() as i64 - 1;
    let knots = double_knots(n, p, t_vector)?;
    let count = points.len() as i64 * 2;
    let basis = Basis::new(knots.clone(), p + 1, count, None)?;
    let ncols = count as usize;
    let nbasis = |t: f64| -> Result<Vec<Vec<f64>>, GeoError> {
        let span = basis.find_span(t)?;
        let front = span - p;
        let back = count + p + 1 - span;
        let mut out = vec![];
        for basis_row in basis.basis_funcs_derivatives(span, t, 1)? {
            let mut row = vec![0.0; front.max(0) as usize];
            row.extend(basis_row);
            row.extend(vec![0.0; back.max(0) as usize]);
            row.truncate(ncols);
            out.push(row);
        }
        Ok(out)
    };
    let mut a = vec![];
    let mut q0 = vec![0.0; ncols];
    q0[0] = 1.0;
    a.push(q0);
    let mut d0 = vec![0.0; ncols];
    if ncols > 0 {
        d0[0] = -1.0;
    }
    if ncols > 1 {
        d0[1] = 1.0;
    }
    a.push(d0);
    for t in &t_vector[1..t_vector.len() - 1] {
        for row in nbasis(*t)? {
            a.push(row);
        }
    }
    let mut dn = vec![0.0; ncols];
    if ncols >= 2 {
        dn[ncols - 2] = -1.0;
        dn[ncols - 1] = 1.0;
    }
    a.push(dn);
    let mut qn = vec![0.0; ncols];
    if ncols >= 1 {
        qn[ncols - 1] = 1.0;
    }
    a.push(qn);
    if a.iter().any(|r| r.len() != ncols) {
        return Err(GeoError::Value);
    }
    let (local_points, mapping) = localize_points(&points);
    let local_derivatives: Vec<Vec3> = derivatives
        .iter()
        .map(|d| mapping.vector_to_local(*d))
        .collect();
    let mut b: Vec<Vec3> = vec![];
    for (q, d) in local_points.iter().zip(local_derivatives.iter()) {
        b.push(*q);
        b.push(*d);
    }
    let len = b.len();
    if len >= 2 {
        b.swap(len - 1, len - 2);
    }
    let f1 = knots[py_idx(knots.len(), p + 1)?] / p as f64;
    let f2 = (1.0 - knots[py_idx(knots.len(), knots.len() as i64 - (p + 2))?])
        / p as f64;
    if b.len() > 1 {
        b[1] = b[1].mul(f1);
    }
    if b.len() >= 2 {
        let li = b.len() - 2;
        b[li] = b[li].mul(f2);
    }
    let local_cps = solve_local_points(&a, &b)?;
    let mut control_points: Vec<Vec3> = local_cps
        .into_iter()
        .map(|p| mapping.to_world(p))
        .collect();
    if let Some(first) = control_points.first_mut() {
        *first = points[0];
    }
    if let Some(last) = control_points.last_mut() {
        *last = points[points.len() - 1];
    }
    Ok((control_points, knots))
}

/// Mirrors `global_bspline_interpolation`.
pub fn global_bspline_interpolation(
    fit_points: &[Vec3],
    degree: i64,
    tangents: Option<Vec<Vec3>>,
    method: &str,
) -> Result<BSpline, GeoError> {
    let fit_points = validate_fit_points(fit_points, 2, true)?;
    let degree = validate_degree(degree)?;
    let mut count = fit_points.len() as i64;
    let order = degree + 1;
    if let Some(tan) = tangents.as_ref() {
        for p in tan {
            if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
                return Err(GeoError::Value);
            }
        }
        if tan.len() == 2 {
            count += 2;
        } else if tan.len() != fit_points.len() {
            return Err(GeoError::Value);
        } else {
            count *= 2;
        }
    }
    if order > count {
        return Err(GeoError::Value);
    }
    let t_vector = create_validated_t_vector(&fit_points, method)?;
    let knot_generation_method = if degree % 2 != 0 { "natural" } else { "average" };
    let (control_points, knots) = match tangents {
        None => unconstrained_global_bspline_interpolation(
            &fit_points,
            degree,
            &t_vector,
            knot_generation_method,
        )?,
        Some(tan) if tan.len() == 2 => global_bspline_interpolation_end_tangents(
            &fit_points,
            tan[0],
            tan[1],
            degree,
            &t_vector,
            knot_generation_method,
        )?,
        Some(tan) => global_bspline_interpolation_first_derivatives(
            &fit_points,
            &tan,
            degree,
            &t_vector,
        )?,
    };
    BSpline::new(control_points, order, Some(knots), None)
}

/// Mirrors `fit_points_to_cad_cv`.
pub fn fit_points_to_cad_cv(
    points: &[Vec3],
    tangents: Option<&[Vec3]>,
) -> Result<BSpline, GeoError> {
    let points = validate_fit_points(points, 2, true)?;
    let Some(tangents) = tangents else {
        let (cps, knots) = cad_fit_point_interpolation(&points)?;
        return BSpline::new(cps, 4, Some(knots), None);
    };
    for p in tangents {
        if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
            return Err(GeoError::Value);
        }
    }
    if tangents.len() != 2 {
        return Err(GeoError::Value);
    }
    let start_direction = tangents[0];
    let end_direction = tangents[1];
    if start_direction.magnitude() == 0.0 || end_direction.magnitude() == 0.0 {
        return Err(GeoError::Value);
    }
    let (local_points, mapping) = localize_points(&points);
    let (m1_local, m2_local) =
        crate::parametrize::estimate_end_tangent_magnitude(&local_points, "chord")?;
    if m1_local == 0.0 || m2_local == 0.0 {
        return Err(GeoError::Value);
    }
    let m1 = mapping.scalar_to_world(m1_local);
    let m2 = mapping.scalar_to_world(m2_local);
    if m1 == 0.0 || m2 == 0.0 {
        return Err(GeoError::Value);
    }
    let start_tangent = start_direction.normalize(m1);
    let end_tangent = end_direction.normalize(m2);
    global_bspline_interpolation(
        &points,
        3,
        Some(vec![start_tangent, end_tangent]),
        "chord",
    )
}

/// Mirrors `bezier_to_bspline` (quadratic curves are elevated to cubic).
pub fn bezier_to_bspline(curves: &[crate::bezier::Bezier]) -> Result<BSpline, GeoError> {
    let mut all: Vec<Vec<Vec3>> = Vec::with_capacity(curves.len());
    for c in curves {
        let pts = c.control_points();
        for p in &pts {
            if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() { return Err(GeoError::Value); }
        }
        if pts.len() >= 4 {
            all.push(pts);
            continue;
        }
        if pts.len() != 3 {
            return Err(GeoError::Value);
        }
        let (start, control, end) = (pts[0], pts[1], pts[2]);
        let fraction = 2.0 / 3.0;
        all.push(vec![
            start,
            start.add(control.sub(start).mul(fraction)),
            end.add(control.sub(end).mul(fraction)),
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
    let points = validate_fit_points(points, 2, false)?;
    bezier_to_bspline(&crate::parametrize::cubic_bezier_curves(&points)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64) -> bool {
        a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
    }
    fn assert_vecs_close(got: &[Vec3], want: &[[f64; 3]], name: &str) {
        assert_eq!(got.len(), want.len(), "{name} len");
        for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
            assert!(approx(g.x, w[0]) && approx(g.y, w[1]) && approx(g.z, w[2]),
                "{name}[{i}] got=({:.16},{:.16},{:.16}) want=({:.16},{:.16},{:.16})",
                g.x, g.y, g.z, w[0], w[1], w[2]);
        }
    }

    #[test]
    fn fit_points_to_cad_cv_matches_numpy_oracle_small() {
        // fit:v0_basic_fit_only / v5 fit points (4 points => 6x6 system, <20 rows)
        let pts = vec![Vec3::from_xyz(0.0,0.0,0.0), Vec3::from_xyz(1.0,2.0,0.0), Vec3::from_xyz(2.0,0.0,0.0), Vec3::from_xyz(3.0,1.0,0.0)];
        let s = fit_points_to_cad_cv(&pts, None).unwrap();
        let want = [
            [0.0, 0.0, 0.0],
            [0.34939624026864263, 1.1266244877746594, 0.0],
            [1.048188720805928, 3.379873463323978, 0.0],
            [1.7142494570385003, -0.9192487353763634, 0.0],
            [2.6409660155701715, 0.4640674862272113, 0.0],
            [3.0, 1.0, 0.0],
        ];
        assert_vecs_close(&s.control_points(), &want, "v0");

        // fit:v10
        let pts = vec![Vec3::from_xyz(0.0,0.0,0.0), Vec3::from_xyz(1.0,3.0,0.0), Vec3::from_xyz(3.0,3.0,0.0), Vec3::from_xyz(4.0,0.0,0.0)];
        let s = fit_points_to_cad_cv(&pts, None).unwrap();
        let want = [
            [0.0, 0.0, 0.0],
            [0.05953603218792293, 1.256583509747431, 0.0],
            [0.15672595728843272, 3.3079002116969174, 0.0],
            [3.843274042711567, 3.3079002116969165, 0.0],
            [3.9404639678120765, 1.2565835097474307, 0.0],
            [4.0, 0.0, 0.0],
        ];
        assert_vecs_close(&s.control_points(), &want, "v10");

        // fit:v7_seeded6
        let pts = vec![Vec3::from_xyz(2.042,0.256,0.0), Vec3::from_xyz(1.314,-0.668,0.0), Vec3::from_xyz(-0.556,-1.097,0.0), Vec3::from_xyz(2.47,-1.047,0.0), Vec3::from_xyz(1.05,1.624,0.0), Vec3::from_xyz(-1.24,1.17,0.0)];
        let s = fit_points_to_cad_cv(&pts, None).unwrap();
        let want = [
            [2.042, 0.256, 0.0],
            [1.8670009720849072, -0.09806738264723708, 0.0],
            [1.4065817624725847, -1.0296121255531214, 0.0],
            [-2.2833641525080433, -0.9799689534545002, 0.0],
            [4.256923169314487, -2.0721802014886563, 0.0],
            [1.2315880935772756, 2.459757594748771, 0.0],
            [-0.4900665173048946, 1.561340453280173, 0.0],
            [-1.24, 1.17, 0.0],
        ];
        assert_vecs_close(&s.control_points(), &want, "v7");
    }

    #[test]
    fn fit_points_to_cad_cv_lv_valid_nonuniform_4_matches_python_bits() {
        // item205 lv_valid_nonuniform_4: leader virtual_entities() / fit_points_to_cad_cv
        // tangents are raw chord directions (v1-v0, v3-v2). Python localizes fit points
        // before estimating tangent magnitude and scales back with scalar_to_world.
        let pts = vec![
            Vec3::from_xyz(0.0, 0.0, 0.0),
            Vec3::from_xyz(0.1, 2.0, 0.0),
            Vec3::from_xyz(2.1, 2.2, 0.0),
            Vec3::from_xyz(3.0, 0.1, 0.0),
        ];
        // use actual float subtraction results: 3.0-2.1 != 0.9 in IEEE-754
        let tangents = vec![
            pts[1].sub(pts[0]),
            pts[3].sub(pts[2]),
        ];
        let s = fit_points_to_cad_cv(&pts, Some(&tangents)).unwrap();
        let want = [
            [f64::from_bits(0x0000000000000000), f64::from_bits(0x0000000000000000), f64::from_bits(0x0000000000000000)],
            [f64::from_bits(0x3fa1111111111112), f64::from_bits(0x3fe5555555555555), f64::from_bits(0x0000000000000000)],
            [f64::from_bits(0xbfe2c2d0f7bc6291), f64::from_bits(0x40031da7f144b64c), f64::from_bits(0x0000000000000000)],
            [f64::from_bits(0x400611127cc154d2), f64::from_bits(0x4005465b22817738), f64::from_bits(0x0000000000000000)],
            [f64::from_bits(0x400599999999999a), f64::from_bits(0x3fe999999999999c), f64::from_bits(0x0000000000000000)],
            [f64::from_bits(0x4008000000000000), f64::from_bits(0x3fb999999999999a), f64::from_bits(0x0000000000000000)],
        ];
        assert_vecs_close(&s.control_points(), &want, "lv_valid_nonuniform_4");
    }

    #[test]
    fn first_derivs_nonuniform_18rows_ctrl_regression() {
        // input 6f2378f2: 9 nonuniform fit points, degree 3, chord, first_derivs => 18 rows (<20 small-row path)
        let fit = vec![
            Vec3::from_xyz(0.825, -0.1, -0.15),
            Vec3::from_xyz(1.125, -0.4, 0.15),
            Vec3::from_xyz(1.775, -0.35, 0.05),
            Vec3::from_xyz(2.775, -0.11, -0.05),
            Vec3::from_xyz(3.25, 0.09, -0.15),
            Vec3::from_xyz(4.075, 0.24, 0.15),
            Vec3::from_xyz(4.375, 0.59, 0.05),
            Vec3::from_xyz(5.025, 0.65, -0.05),
            Vec3::from_xyz(6.025, 1.15, -0.15),
        ];
        let tangents = vec![
            Vec3::from_xyz(-1.0, 0.0, 0.0),
            Vec3::from_xyz(0.0, 0.5, 0.1),
            Vec3::from_xyz(1.0, 0.0, 0.2),
            Vec3::from_xyz(-1.0, 0.5, 0.30000000000000004),
            Vec3::from_xyz(0.0, 0.0, 0.4),
            Vec3::from_xyz(1.0, 0.5, 0.5),
            Vec3::from_xyz(-1.0, 0.0, 0.6000000000000001),
            Vec3::from_xyz(0.0, 0.5, 0.7000000000000001),
            Vec3::from_xyz(1.0, 0.0, 0.8),
        ];
        let t = crate::parametrize::create_t_vector(&fit, "chord").unwrap();
        let (cps, knots) =
            global_bspline_interpolation_first_derivatives(&fit, &tangents, 3, &t).unwrap();
        let want_knots = [
            0.0,
            0.0,
            0.0,
            0.0,
            0.044165752544849515,
            0.1257044329153996,
            0.1630773607411002,
            0.2589989238150145,
            0.3175475590632282,
            0.405845154952295,
            0.43559411559314815,
            0.5158072670030466,
            0.5662714577720919,
            0.6434643279110517,
            0.6701930072809662,
            0.7343418377687612,
            0.7717619888866416,
            0.904591070002261,
            1.0,
            1.0,
            1.0,
            1.0,
        ];
        assert_eq!(knots.len(), want_knots.len());
        for (i, (a, b)) in knots.iter().zip(want_knots.iter()).enumerate() {
            let a = *a;
            let b: f64 = *b;
            assert_eq!(a.to_bits(), b.to_bits(), "knot[{i}]");
        }
        let want = [
            Vec3::from_xyz(0.825, -0.1, -0.15),
            Vec3::from_xyz(0.8102780824850503, -0.1, -0.15),
            Vec3::from_xyz(1.3141144510373188, -0.4969883376129006, 0.19980529253839338),
            Vec3::from_xyz(0.9342582377685622, -0.3537027590452323, 0.14631965307998104),
            Vec3::from_xyz(1.99902628489024, -0.3378115517472906, 0.009021941690829233),
            Vec3::from_xyz(1.5000214719313893, -0.3848916516343249, 0.1099502031686215),
            Vec3::from_xyz(3.2076877353987436, -0.032972804073938766, -0.14100684922544507),
            Vec3::from_xyz(2.5064538881289247, -0.18058252596595079, 0.008254050229247911),
            Vec3::from_xyz(3.459222239881065, 0.16402694287444733, -0.19610784944754908),
            Vec3::from_xyz(2.9712246115390544, -0.004269648054125982, -0.10506681295477532),
            Vec3::from_xyz(4.249777151081483, 0.3792051964133013, 0.08009599194702849),
            Vec3::from_xyz(3.9456794964149378, 0.11357967704949554, 0.20871520915550842),
            Vec3::from_xyz(4.5222440729611115, 0.6866980596455688, -0.006308379616792731),
            Vec3::from_xyz(4.1735002485127195, 0.5065419346094474, 0.12119074877363781),
            Vec3::from_xyz(5.477400905688024, 0.7072383702269733, -0.1755435710991457),
            Vec3::from_xyz(4.226018306561007, 0.5643548116538679, 0.22113588363649375),
            Vec3::from_xyz(5.993197023334087, 1.15, -0.17544238133273038),
            Vec3::from_xyz(6.025, 1.15, -0.15),
        ];
        assert_eq!(cps.len(), want.len());
        for (i, (got, w)) in cps.iter().zip(want.iter()).enumerate() {
            assert_eq!(got.x.to_bits(), w.x.to_bits(), "cp[{i}].x");
            assert_eq!(got.y.to_bits(), w.y.to_bits(), "cp[{i}].y");
            assert_eq!(got.z.to_bits(), w.z.to_bits(), "cp[{i}].z");
        }
    }
}
