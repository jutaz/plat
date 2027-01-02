//! Port of the pure-Python linear solvers: `legacy.py` (Gauss elimination,
//! Gauss-Jordan, LU decomposition), the tridiagonal solvers and the banded
//! LU path from `linalg.py`, plus `quadratic_equation` / `cubic_equation`
//! and `binomial_coefficient`.
//!
//! The numpy-backed `Matrix` container and `NumpySolver` are out of scope:
//! solver inputs/outputs cross the bridge as plain row lists. Only exact
//! float-op ports (no BLAS/LAPACK) so results are bit-identical.

use crate::constructions::GeoError;

pub type Mat = Vec<Vec<f64>>;

fn copy_matrix(a: &[Vec<f64>]) -> Mat {
    a.iter().map(|r| r.to_vec()).collect()
}

fn check_square(a: &[Vec<f64>]) -> Result<usize, GeoError> {
    let n = a.len();
    if a.iter().any(|r| r.len() != n) {
        return Err(GeoError::Value);
    }
    Ok(n)
}

/// Mirrors `legacy._build_upper_triangle` (partial pivoting, in place).
fn build_upper(a: &mut Mat, b: &mut Mat, b_cols: usize) -> Result<(), GeoError> {
    let num = a.len();
    for i in 0..num {
        let mut max_element = a[i][i].abs();
        let mut max_row = i;
        for row in (i + 1)..num {
            let value = a[row][i].abs();
            if value > max_element {
                max_element = value;
                max_row = row;
            }
        }
        a.swap(max_row, i);
        b.swap(max_row, i);
        for row in (i + 1)..num {
            // Oracle: float division raises on a zero pivot.
            let c = -fdiv(a[row][i], a[i][i])?;
            for col in i..num {
                if i == col {
                    a[row][col] = 0.0;
                } else {
                    a[row][col] += c * a[i][col];
                }
            }
            if b_cols == 1 {
                b[row][0] += c * b[i][0];
            } else {
                for col in 0..b_cols {
                    b[row][col] += c * b[i][col];
                }
            }
        }
    }
    Ok(())
}

/// Mirrors `legacy._backsubstitution`.
fn backsubstitution(a: &[Vec<f64>], b: &[f64]) -> Result<Vec<f64>, GeoError> {
    let num = a.len();
    let mut x = vec![0.0; num];
    let mut b = b.to_vec();
    for i in (0..num).rev() {
        // Oracle: float division raises on a zero diagonal.
        x[i] = fdiv(b[i], a[i][i])?;
        for row in (0..i).rev() {
            b[row] -= a[row][i] * x[i];
        }
    }
    Ok(x)
}

/// FPU division mirroring Python `/`: any zero divisor raises
/// ZeroDivisionError (Rust yields inf/NaN instead).
fn fdiv(x: f64, y: f64) -> Result<f64, GeoError> {
    if y == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    Ok(x / y)
}

/// Mirrors `legacy.gauss_vector_solver`.
pub fn gauss_vector_solver(a: &[Vec<f64>], b: &[f64]) -> Result<Vec<f64>, GeoError> {
    if a.is_empty() {
        return Err(GeoError::Index);
    }
    let num = check_square(a)?;
    if b.len() != num {
        return Err(GeoError::Value);
    }
    let mut ma = copy_matrix(a);
    let mut mb: Mat = b.iter().map(|v| vec![*v]).collect();
    build_upper(&mut ma, &mut mb, 1)?;
    backsubstitution(&ma, &mb.iter().map(|r| r[0]).collect::<Vec<_>>())
}

/// Mirrors `legacy.gauss_matrix_solver`.
pub fn gauss_matrix_solver(a: &[Vec<f64>], b: &[Vec<f64>]) -> Result<Mat, GeoError> {
    if a.is_empty() {
        return Err(GeoError::Index);
    }
    let num = check_square(a)?;
    if b.len() != num || b.iter().any(|r| r.is_empty()) {
        return Err(GeoError::Value);
    }
    let cols = b[0].len();
    if b.iter().any(|r| r.len() != cols) {
        return Err(GeoError::Value);
    }
    let mut ma = copy_matrix(a);
    let mut mb = copy_matrix(b);
    build_upper(&mut ma, &mut mb, cols)?;
    let mut out = vec![vec![0.0; cols]; num];
    for c in 0..cols {
        let col: Vec<f64> = mb.iter().map(|r| r[c]).collect();
        let x = backsubstitution(&ma, &col)?;
        for r in 0..num {
            out[r][c] = x[r];
        }
    }
    Ok(out)
}

/// Mirrors `legacy.gauss_jordan_solver`. Returns `(A, x)`.
pub fn gauss_jordan_solver(a: &[Vec<f64>], b: &[Vec<f64>]) -> Result<(Mat, Mat), GeoError> {
    if a.is_empty() {
        return Err(GeoError::Index);
    }
    let n = check_square(a)?;
    if b.len() != n || b.iter().any(|r| r.is_empty()) {
        return Err(GeoError::Value);
    }
    let m = b[0].len();
    if b.iter().any(|r| r.len() != m) {
        return Err(GeoError::Value);
    }
    let mut ma = copy_matrix(a);
    let mut mb = copy_matrix(b);
    let (mut icol, mut irow) = (0usize, 0usize);
    let mut col_idx = vec![0usize; n];
    let mut row_idx = vec![0usize; n];
    let mut ipiv = vec![0i64; n];
    for i in 0..n {
        let mut big = 0.0;
        for j in 0..n {
            if ipiv[j] != 1 {
                for k in 0..n {
                    if ipiv[k] == 0 && ma[j][k].abs() >= big {
                        big = ma[j][k].abs();
                        irow = j;
                        icol = k;
                    }
                }
            }
        }
        ipiv[icol] += 1;
        if irow != icol {
            ma.swap(irow, icol);
            mb.swap(irow, icol);
        }
        row_idx[i] = irow;
        col_idx[i] = icol;
        // Oracle: `1.0 / pivot` raises on a zero pivot.
        let pivinv = fdiv(1.0, ma[icol][icol])?;
        ma[icol][icol] = 1.0;
        for v in ma[icol].iter_mut() {
            *v *= pivinv;
        }
        for v in mb[icol].iter_mut() {
            *v *= pivinv;
        }
        for row in 0..n {
            if row == icol {
                continue;
            }
            let dum = ma[row][icol];
            ma[row][icol] = 0.0;
            for col in 0..n {
                ma[row][col] -= ma[icol][col] * dum;
            }
            for col in 0..m {
                mb[row][col] -= mb[icol][col] * dum;
            }
        }
    }
    for i in (0..n).rev() {
        let (r, c) = (row_idx[i], col_idx[i]);
        if r != c {
            for row in ma.iter_mut() {
                row.swap(r, c);
            }
        }
    }
    Ok((ma, mb))
}

/// Mirrors `legacy.gauss_jordan_inverse`.
pub fn gauss_jordan_inverse(a: &[Vec<f64>]) -> Result<Mat, GeoError> {
    if a.is_empty() {
        return Err(GeoError::Index);
    }
    let n = check_square(a)?;
    let eye: Mat = (0..n)
        .map(|r| (0..n).map(|c| if r == c { 1.0 } else { 0.0 }).collect())
        .collect();
    // Oracle passes `repeat([0.0], n)` rows as B and returns modified A.
    Ok(gauss_jordan_solver(a, &eye)?.0)
}

/// Mirrors `legacy.LUDecomposition`.
#[derive(Debug, Clone)]
pub struct Lu {
    pub matrix: Mat,
    pub index: Vec<usize>,
    det: f64,
}

impl Lu {
    pub fn new(a: &[Vec<f64>]) -> Result<Lu, GeoError> {
        let mut lu = copy_matrix(a);
        let n = check_square(&lu)?;
        let mut det = 1.0;
        let mut index = vec![];
        // Oracle: `1.0 / max(...)` raises ZeroDivisionError on an
        // all-zero row (max is 0.0).
        let mut scaling: Vec<f64> = Vec::with_capacity(n);
        for row in lu.iter() {
            let m = row.iter().fold(0.0f64, |x, v| x.max(v.abs()));
            if m == 0.0 {
                return Err(GeoError::ZeroDivision);
            }
            scaling.push(1.0 / m);
        }
        for k in 0..n {
            let mut big = 0.0;
            let mut imax = k;
            for i in k..n {
                let temp = scaling[i] * lu[i][k].abs();
                if temp > big {
                    big = temp;
                    imax = i;
                }
            }
            if k != imax {
                lu.swap(imax, k);
                det = -det;
                scaling.swap(imax, k);
            }
            index.push(imax);
            for i in (k + 1)..n {
                // Oracle: float division raises on a zero pivot.
                if lu[k][k] == 0.0 {
                    return Err(GeoError::ZeroDivision);
                }
                let temp = lu[i][k] / lu[k][k];
                lu[i][k] = temp;
                for j in (k + 1)..n {
                    lu[i][j] -= temp * lu[k][j];
                }
            }
        }
        Ok(Lu { matrix: lu, index, det })
    }

    pub fn nrows(&self) -> usize {
        self.matrix.len()
    }

    /// Mirrors `LUDecomposition.solve_vector`.
    pub fn solve_vector(&self, b: &[f64]) -> Result<Vec<f64>, GeoError> {
        let n = self.nrows();
        if b.len() != n {
            return Err(GeoError::Value);
        }
        let mut x = b.to_vec();
        let mut ii = 0usize;
        let mut nz = false;
        for i in 0..n {
            let ip = self.index[i];
            let mut sum = x[ip];
            x[ip] = x[i];
            if nz {
                for j in (ii - 1)..i {
                    sum -= self.matrix[i][j] * x[j];
                }
            } else if sum != 0.0 {
                ii = i + 1;
                nz = true;
            }
            x[i] = sum;
        }
        for row in (0..n).rev() {
            let mut sum = x[row];
            for col in (row + 1)..n {
                sum -= self.matrix[row][col] * x[col];
            }
            // Oracle: float division raises on a zero diagonal.
            x[row] = fdiv(sum, self.matrix[row][row])?;
        }
        Ok(x)
    }

    /// Mirrors `LUDecomposition.solve_matrix` (column loop + transpose).
    pub fn solve_matrix(&self, b: &[Vec<f64>]) -> Result<Mat, GeoError> {
        if b.len() != self.nrows() {
            return Err(GeoError::Value);
        }
        let cols = b[0].len();
        if b.iter().any(|r| r.len() != cols) {
            return Err(GeoError::Value);
        }
        let mut solved: Mat = Vec::with_capacity(cols);
        for c in 0..cols {
            let col: Vec<f64> = b.iter().map(|r| r[c]).collect();
            solved.push(self.solve_vector(&col)?);
        }
        // Transpose back to row-major.
        let n = self.nrows();
        Ok((0..n).map(|r| solved.iter().map(|c| c[r]).collect()).collect())
    }

    /// Mirrors `LUDecomposition.inverse`.
    pub fn inverse(&self) -> Result<Mat, GeoError> {
        let n = self.nrows();
        let eye: Mat = (0..n)
            .map(|r| (0..n).map(|c| if r == c { 1.0 } else { 0.0 }).collect())
            .collect();
        self.solve_matrix(&eye)
    }

    /// Mirrors `LUDecomposition.determinant`.
    pub fn determinant(&self) -> f64 {
        let mut det = self.det;
        for i in 0..self.nrows() {
            det *= self.matrix[i][i];
        }
        det
    }
}

/// Mirrors `linalg._solve_tridiagonal_matrix`.
fn solve_tridiag(a: &[f64], b: &[f64], c: &[f64], r: &[f64]) -> Result<Vec<f64>, GeoError> {
    // Oracle: NO length validation and NO zero guards — bare indexing
    // (IndexError) and bare `/` (ZeroDivisionError) decide. The `?` on
    // indexing maps out-of-range to IndexError like the oracle. NaN (0/0
    // on FPU) must ALSO surface as ZeroDivisionError: the oracle raises
    // on `0.0 / 0.0` even though Rust yields NaN.
    let n = a.len();
    let mut u = vec![0.0; n];
    let mut gam = vec![0.0; n];
    let mut bet = *b.get(0).ok_or(GeoError::Index)?;
    u[0] = fdiv(*r.get(0).ok_or(GeoError::Index)?, bet)?;
    for j in 1..n {
        gam[j] = fdiv(*c.get(j - 1).ok_or(GeoError::Index)?, bet)?;
        bet = *b.get(j).ok_or(GeoError::Index)?
            - *a.get(j).ok_or(GeoError::Index)? * gam[j];
        u[j] = fdiv(
            *r.get(j).ok_or(GeoError::Index)? - *a.get(j).ok_or(GeoError::Index)? * u[j - 1],
            bet,
        )?;
    }
    for j in (0..n.saturating_sub(1)).rev() {
        u[j] -= gam[j + 1] * u[j + 1];
    }
    Ok(u)
}

/// Mirrors `linalg.tridiagonal_vector_solver`. Diagonals as
/// `[a0..an-1], [b0..bn-1], [c0..cn-2]` (a0 unused, cn-1 absent).
pub fn tridiagonal_vector_solver(a: &[f64], b: &[f64], c: &[f64], r: &[f64]) -> Result<Vec<f64>, GeoError> {
    let n = b.len();
    if a.len() != n {
        return Err(GeoError::Value);
    }
    if c.len() != n && c.len() != n.saturating_sub(1) {
        return Err(GeoError::Value);
    }
    if r.len() != n {
        return Err(GeoError::Value);
    }
    if a.iter().any(|v| !v.is_finite())
        || b.iter().any(|v| !v.is_finite())
        || c.iter().any(|v| !v.is_finite())
        || r.iter().any(|v| !v.is_finite())
    {
        return Err(GeoError::Value);
    }
    solve_tridiag(a, b, c, r)
}

/// Mirrors `linalg.tridiagonal_matrix_solver`.
pub fn tridiagonal_matrix_solver(
    a: &[f64],
    b: &[f64],
    c: &[f64],
    mat: &[Vec<f64>],
) -> Result<Mat, GeoError> {
    let n = b.len();
    if a.len() != n {
        return Err(GeoError::Value);
    }
    if c.len() != n && c.len() != n.saturating_sub(1) {
        return Err(GeoError::Value);
    }
    if mat.len() != n {
        return Err(GeoError::Value);
    }
    let cols = if mat.is_empty() { 0 } else { mat[0].len() };
    if mat.iter().any(|r| r.len() != cols) {
        return Err(GeoError::Value);
    }
    if a.iter().any(|v| !v.is_finite())
        || b.iter().any(|v| !v.is_finite())
        || c.iter().any(|v| !v.is_finite())
        || mat.iter().flatten().any(|v| !v.is_finite())
    {
        return Err(GeoError::Value);
    }
    if cols == 0 {
        return Ok(vec![]);
    }
    let mut solved: Mat = Vec::with_capacity(cols);
    for col in 0..cols {
        let rhs: Vec<f64> = mat.iter().map(|r| r[col]).collect();
        solved.push(solve_tridiag(a, b, c, &rhs)?);
    }
    Ok((0..n).map(|r| solved.iter().map(|c| c[r]).collect()).collect())
}

/// Mirrors `linalg.detect_banded_matrix`. `any()` on a diagonal of exact
/// zeros matches numpy truthiness of float arrays element-wise.
pub fn detect_banded_matrix(a: &[Vec<f64>], check_all: bool) -> (i64, i64) {
    let (nrows, ncols) = (a.len() as i64, a.first().map_or(0, |r| r.len() as i64));
    let diag = |d: i64| -> Vec<f64> {
        let mut out = vec![];
        if d >= 0 {
            for r in 0..nrows {
                let c = r + d;
                if c < ncols {
                    out.push(a[r as usize][c as usize]);
                }
            }
        } else {
            for r in (-d)..nrows {
                let c = r + d;
                out.push(a[r as usize][c as usize]);
            }
        }
        out
    };
    let mut m2 = 0;
    for d in 1..ncols {
        if diag(d).iter().any(|v| *v != 0.0) {
            m2 = d;
        } else if !check_all {
            break;
        }
    }
    let mut m1 = 0;
    for d in 1..nrows {
        if diag(-d).iter().any(|v| *v != 0.0) {
            m1 = d;
        } else if !check_all {
            break;
        }
    }
    (m1, m2)
}

/// Mirrors `linalg.compact_banded_matrix`.
pub fn compact_banded_matrix(a: &[Vec<f64>], m1: i64, m2: i64) -> Result<Mat, GeoError> {
    let n = check_square(a)?;
    if m1 < 0 || m2 < 0 {
        return Err(GeoError::Value);
    }
    let m1 = m1.min(n as i64);
    let m2 = m2.min(n as i64);
    let diag = |d: i64| -> Vec<f64> {
        let mut out = vec![];
        if d >= 0 {
            for r in 0..n as i64 {
                let c = r + d;
                if c < n as i64 {
                    out.push(a[r as usize][c as usize]);
                }
            }
        } else {
            for r in (-d)..n as i64 {
                let c = r + d;
                out.push(a[r as usize][c as usize]);
            }
        }
        out
    };
    // validate out-of-band entries like Python
    for row_index in 0..n {
        if row_index > m1 as usize {
            for c in 0..(row_index - m1 as usize) {
                if a[row_index][c] != 0.0 {
                    return Err(GeoError::Value);
                }
            }
        }
        let upper_start = row_index + m2 as usize + 1;
        if upper_start < n {
            for c in upper_start..n {
                if a[row_index][c] != 0.0 {
                    return Err(GeoError::Value);
                }
            }
        }
    }
    let mut cols: Mat = vec![];
    for d in (1..=m1).rev() {
        let mut col = vec![0.0; d as usize];
        col.extend(diag(-d));
        cols.push(col);
    }
    cols.push(diag(0));
    for d in 1..=m2 {
        let mut col = diag(d);
        col.extend(vec![0.0; d as usize]);
        cols.push(col);
    }
    // Columns to row-major.
    let nrows = cols.first().map_or(0, |c| c.len());
    Ok((0..nrows).map(|r| cols.iter().map(|c| c[r]).collect()).collect())
}

const MAX_C_INT: i64 = 2_147_483_647;

/// Mirrors `np_support._as_band_width` and the band-width bounds checks.
fn validate_band_widths(m1: i64, m2: i64, n: i64) -> Result<(), GeoError> {
    if m1 < 0 || m1 > MAX_C_INT || m2 < 0 || m2 > MAX_C_INT {
        return Err(GeoError::Value);
    }
    if m1 > n {
        return Err(GeoError::Value);
    }
    if m1 + m2 + 1 > MAX_C_INT {
        return Err(GeoError::Value);
    }
    Ok(())
}

/// Mirrors `linalg._lu_decompose` (pure-Python version; the Cython
/// `np_support` twin is op-identical). Compact banded matrix in, upper /
/// lower / 1-based index out.
pub fn lu_decompose_band(a: &[Vec<f64>], m1: i64, m2: i64) -> Result<(Mat, Mat, Vec<i64>), GeoError> {
    validate_band_widths(m1, m2, a.len() as i64)?;
    let n = a.len() as i64;
    let mm = m1 + m2 + 1;
    if a.iter().any(|row| row.len() as i64 != mm) {
        return Err(GeoError::Value);
    }
    if a.iter().flatten().any(|v| !v.is_finite()) {
        return Err(GeoError::Value);
    }
    let (m1u, m2u) = (m1.max(0) as usize, m2.max(0) as usize);
    let mut upper = copy_matrix(a);
    let mut lower = vec![vec![0.0; m1u]; n as usize];
    let mut index = vec![0i64; n as usize];
    // Oracle: the alignment loop runs `for i in range(m1)` with a
    // snapshot read per row (`upper[i][j]` RHS values are the ORIGINAL
    // row when source and destination overlap — numpy basic-slice
    // semantics). Replicate with a row snapshot.
    let mut l = m1;
    for i in 0..m1u.min(n as usize) {
        let row = upper[i].clone();
        for j in (m1 as usize - i)..(mm as usize) {
            upper[i][(j as i64 - l) as usize] = row[j];
        }
        l -= 1;
        for j in ((mm - l - 1).max(0) as usize)..(mm as usize) {
            upper[i][j] = 0.0;
        }
    }
    let mut l = m1;
    for k in 0..n {
        let ku = k as usize;
        let mut dum = upper[ku][0];
        let mut i = k;
        if l < n {
            l += 1;
        }
        for j in (k + 1)..l {
            if upper[j as usize][0].abs() > dum.abs() {
                dum = upper[j as usize][0];
                i = j;
            }
        }
        index[ku] = i + 1;
        if i != k {
            upper.swap(ku, i as usize);
        }
        let pivot = upper[ku][0];
        if pivot == 0.0 {
            return Err(GeoError::ZeroDivision);
        }
        if k + 1 < l {
            for i in (k + 1)..l {
                let dum = upper[i as usize][0] / pivot;
                lower[ku][(i - k - 1) as usize] = dum;
                for j in 1..mm {
                    let ju = j as usize;
                    upper[i as usize][ju - 1] = upper[i as usize][ju] - dum * upper[ku][ju];
                }
                upper[i as usize][mm as usize - 1] = 0.0;
            }
        }
    }
    Ok((upper, lower, index))
}

/// Mirrors `linalg._solve_vector_banded_matrix` (pure-Python version).
pub fn solve_banded_vector(
    x: &[f64],
    upper: &[Vec<f64>],
    lower: &[Vec<f64>],
    index: &[i64],
    m1: i64,
    m2: i64,
) -> Result<Vec<f64>, GeoError> {
    validate_band_widths(m1, m2, upper.len() as i64)?;
    let n = upper.len() as i64;
    let mm = m1 + m2 + 1;
    if upper.iter().any(|row| row.len() as i64 != mm) {
        return Err(GeoError::Value);
    }
    if lower.len() as i64 != n || lower.iter().any(|row| row.len() as i64 != m1) {
        return Err(GeoError::Value);
    }
    if index.len() as i64 != n {
        return Err(GeoError::Value);
    }
    if upper.iter().flatten().any(|v| !v.is_finite())
        || lower.iter().flatten().any(|v| !v.is_finite())
    {
        return Err(GeoError::Value);
    }
    if x.len() as i64 != n {
        return Err(GeoError::Value);
    }
    if x.iter().any(|v| !v.is_finite()) {
        return Err(GeoError::Value);
    }
    let mut x = x.to_vec();
    let mut l = m1;
    for k in 0..n {
        let ku = k as usize;
        let pivot_index = index[ku];
        // Mirrors linalg._solve_banded_vector_data pivot-index validation.
        if pivot_index <= k || pivot_index > n || pivot_index - k - 1 > m1 {
            return Err(GeoError::Value);
        }
        let j = pivot_index - 1;
        if j != k {
            x.swap(ku, j as usize);
        }
        if l < n {
            l += 1;
        }
        for j in (k + 1)..l {
            let ju = j as usize;
            x[ju] -= lower[ku][(j - k - 1) as usize] * x[ku];
        }
    }
    let mut l = 1i64;
    for i in (0..n).rev() {
        let iu = i as usize;
        let mut dum = x[iu];
        for k in 1..l {
            dum -= upper[iu][k as usize] * x[(k + i) as usize];
        }
        // Oracle: float division raises on a zero diagonal.
        x[iu] = fdiv(dum, upper[iu][0])?;
        if l < mm {
            l += 1;
        }
    }
    Ok(x)
}

/// Mirrors `linalg.quadratic_equation`.
pub fn quadratic_equation(a: f64, b: f64, c: f64, abs_tol: f64) -> Result<Vec<f64>, GeoError> {
    if !a.is_finite() || !b.is_finite() || !c.is_finite() || !abs_tol.is_finite() || abs_tol < 0.0 {
        return Err(GeoError::Value);
    }
    let a_value = a;
    let b_value = b;
    let c_value = c;
    let tolerance = abs_tol;
    let scale = a_value.abs().max(b_value.abs()).max(c_value.abs());
    if scale == 0.0 {
        return Ok(vec![0.0]);
    }
    let a_norm = a_value / scale;
    let b_norm = b_value / scale;
    let c_norm = c_value / scale;
    if a_norm.abs() < tolerance || a_norm == 0.0 {
        if b_norm.abs() < tolerance || b_norm == 0.0 {
            return Ok(vec![]);
        }
        return Ok(vec![-c_norm / b_norm]);
    }
    let discriminant = b_norm * b_norm - 4.0 * a_norm * c_norm;
    if discriminant < 0.0 {
        return Ok(vec![]);
    }
    let sqrt_disc = discriminant.sqrt();
    if sqrt_disc == 0.0 {
        let root = -b_norm / (2.0 * a_norm);
        return Ok(vec![root, root]);
    }
    let q = -0.5 * (b_norm + sqrt_disc.copysign(b_norm));
    if 1.0_f64.copysign(b_norm) > 0.0 {
        return Ok(vec![c_norm / q, q / a_norm]);
    }
    Ok(vec![q / a_norm, c_norm / q])
}

/// Mirrors `linalg.cubic_equation`.
pub fn cubic_equation(a: f64, b: f64, c: f64, d: f64) -> Result<Vec<f64>, GeoError> {
    if !a.is_finite() || !b.is_finite() || !c.is_finite() || !d.is_finite() {
        return Err(GeoError::Value);
    }
    // normalize like Python
    let scale = a.abs().max(b.abs()).max(c.abs()).max(d.abs());
    if scale == 0.0 {
        return Ok(vec![0.0]);
    }
    let a_norm = a / scale;
    let b_norm = b / scale;
    let c_norm = c / scale;
    let d_norm = d / scale;
    if a_norm.abs() < 1e-12 || a_norm == 0.0 {
        return Ok(quadratic_equation(b_norm, c_norm, d_norm, 1e-12)?);
    }
    let a_value = a_norm;
    let b_value = b_norm;
    let c_value = c_norm;
    let d_value = d_norm;
    let aa = b_value / a_value;
    let bb = c_value / a_value;
    let cc = d_value / a_value;
    let aaa = aa * aa;
    let a3 = aa / 3.0;
    let q = (3.0 * bb - aaa) / 9.0;
    let r = (9.0 * aa * bb - 27.0 * cc - 2.0 * (aaa * aa)) / 54.0;
    let qqq = q * q * q;
    let disc = qqq + r * r;
    if disc > 0.0 {
        let sq = disc.sqrt();
        let s = cbrt_ffi(r + sq);
        let t = cbrt_ffi(r - sq);
        return Ok(vec![-a3 + s + t]);
    }
    if disc == 0.0 {
        let s = cbrt_ffi(r);
        let root = -a3 + 2.0 * s;
        let duplicate = -a3 - s;
        return Ok(vec![root, duplicate, duplicate]);
    }
    let argument = (r / (-qqq).sqrt()).max(-1.0).min(1.0);
    let th = argument.acos();
    let sqrtq2 = (-q).sqrt() * 2.0;
    let pi = std::f64::consts::PI;
    Ok(vec![
        sqrtq2 * (th / 3.0).cos() - a3,
        sqrtq2 * ((th + 2.0 * pi) / 3.0).cos() - a3,
        sqrtq2 * ((th + 4.0 * pi) / 3.0).cos() - a3,
    ])
}

// Resolve the system libm `cbrt` at runtime instead of linking it at build
// time. A library crate's `extern "C" { fn cbrt }` (even with
// `link(name = "m")`) is not guaranteed to be pulled into the final binary,
// and on Linux the linker may otherwise bind the inlined
// `compiler_builtins` copy, which differs from glibc's `cbrt` in the last
// digit. `dlsym(RTLD_DEFAULT, "cbrt")` finds the libc implementation that
// Python's `math.cbrt` uses. (A symbol version such as `cbrt@GLIBC_2.2.5`
// exists only on x86_64 Linux, so look the plain name up instead.)
#[cfg(unix)]
fn system_cbrt_ptr() -> Option<extern "C" fn(f64) -> f64> {
    use std::sync::OnceLock;
    static PTR: OnceLock<usize> = OnceLock::new();
    let v = *PTR.get_or_init(|| unsafe {
        let p = libc::dlsym(libc::RTLD_DEFAULT, b"cbrt\0".as_ptr() as *const libc::c_char);
        p as usize
    });
    if v == 0 {
        None
    } else {
        Some(unsafe { std::mem::transmute(v) })
    }
}

#[cfg(windows)]
extern "C" {
    fn cbrt(x: f64) -> f64;
}

fn cbrt_ffi(x: f64) -> f64 {
    // `_cbrt` in linalg.py returns the value itself when it is 0.
    if x == 0.0 {
        return x;
    }
    #[cfg(unix)]
    {
        if let Some(f) = system_cbrt_ptr() {
            return f(x);
        }
    }
    #[cfg(windows)]
    {
        return unsafe { cbrt(x) };
    }
    // Fallback (no system cbrt available): should not happen on supported
    // targets.
    x.cbrt()
}

/// `a / b` for whole numbers `0 < b <= a < 2**63`, rounded once like Python's
/// int division. Converting both to f64 first would round up to three times.
fn div_round_once(a: i128, b: i128) -> f64 {
    let scaled = a << 64;
    let sticky = i128::from(scaled % b != 0);
    ((scaled / b) | sticky) as f64 / 2f64.powi(64)
}

/// Mirrors `linalg.binomial_coefficient`.
pub fn binomial_coefficient(k: i64, i: i64) -> Result<f64, GeoError> {
    if k < 0 || i < 0 {
        return Err(GeoError::Value);
    }
    let mut k_value: i128 = k as i128;
    let mut i_value: i128 = i as i128;
    if i_value > k_value {
        return Ok(0.0);
    }
    i_value = i_value.min(k_value - i_value);
    let mut result = 1.0;
    for j in 1..=i_value {
        let factor = div_round_once(k_value - i_value + j, j);
        if !factor.is_finite() {
            return Err(GeoError::Overflow);
        }
        result *= factor;
        if !result.is_finite() {
            return Err(GeoError::Overflow);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lu_decompose_band_valid_zero_diagonal_swapped_and_single_row() {
        let (upper, lower, index) =
            lu_decompose_band(&[vec![0.0, 0.0, 1.0], vec![2.0, 3.0, 0.0]], 1, 1)
                .expect("pivot swap");
        assert_eq!(upper, vec![vec![2.0, 3.0, 0.0], vec![1.0, 0.0, 0.0]]);
        assert_eq!(lower, vec![vec![0.0], vec![0.0]]);
        assert_eq!(index, vec![2, 2]);

        let (upper, lower, index) =
            lu_decompose_band(&[vec![0.0, 2.0]], 1, 0).expect("single row");
        assert_eq!(upper, vec![vec![2.0, 0.0]]);
        assert_eq!(lower, vec![vec![0.0]]);
        assert_eq!(index, vec![1]);

        let (upper, lower, index) = lu_decompose_band(
            &[
                vec![0.0, 2.0, 1.0],
                vec![1.0, 2.0, 0.0],
                vec![0.0, 3.0, 0.0],
            ],
            1,
            1,
        )
        .expect("full band");
        assert_eq!(
            upper,
            vec![
                vec![2.0, 1.0, 0.0],
                vec![1.5, 0.0, 0.0],
                vec![3.0, 0.0, 0.0],
            ]
        );
        assert_eq!(lower, vec![vec![0.5], vec![0.0], vec![0.0]]);
        assert_eq!(index, vec![1, 2, 3]);
    }

    #[test]
    fn lu_decompose_band_zero_pivot_single_and_final_rows_raise_zero_division() {
        let cases: [(Vec<Vec<f64>>, i64, i64, &str); 9] = [
            (vec![vec![0.0]], 0, 0, "single row m1=0"),
            (vec![vec![0.0, 0.0]], 1, 0, "single row m1=1"),
            (
                vec![vec![0.0, 0.0, 0.0]],
                1,
                1,
                "single row m1=1 m2=1",
            ),
            (vec![vec![1.0], vec![1.0], vec![0.0]], 0, 0, "final row m1=0"),
            (
                vec![vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 0.0]],
                1,
                0,
                "final row m1=1",
            ),
            (
                vec![
                    vec![0.0, 2.0, 1.0],
                    vec![1.0, 2.0, 0.0],
                    vec![0.0, 0.0, 0.0],
                ],
                1,
                1,
                "final row m1=1 m2=1",
            ),
            (vec![vec![0.0], vec![1.0], vec![1.0]], 0, 0, "first row"),
            (vec![vec![1.0], vec![0.0], vec![1.0]], 0, 0, "middle row"),
            (
                vec![vec![0.0, 0.0], vec![0.0, 1.0], vec![1.0, 1.0]],
                1,
                0,
                "zero pivot with elimination rows",
            ),
        ];
        for (a, m1, m2, label) in cases {
            assert!(
                matches!(lu_decompose_band(&a, m1, m2), Err(GeoError::ZeroDivision)),
                "{label}"
            );
        }
    }

    #[test]
    fn lu_decompose_band_nonfinite_inputs_raise_value_error() {
        let cases: [(Vec<Vec<f64>>, i64, i64, &str); 5] = [
            (vec![vec![f64::NAN]], 0, 0, "single nan"),
            (vec![vec![f64::INFINITY]], 0, 0, "single inf"),
            (vec![vec![f64::NEG_INFINITY]], 0, 0, "single neg inf"),
            (
                vec![
                    vec![0.0, 4.0, 1.0],
                    vec![f64::NAN, 5.0, 3.0],
                    vec![1.0, 6.0, 0.0],
                ],
                1,
                1,
                "band nan m1=1 m2=1",
            ),
            (
                vec![vec![0.0, 5.0], vec![1.0, f64::INFINITY], vec![2.0, 7.0]],
                1,
                0,
                "band inf m1=1 m2=0",
            ),
        ];
        for (a, m1, m2, label) in cases {
            assert!(
                matches!(lu_decompose_band(&a, m1, m2), Err(GeoError::Value)),
                "{label}"
            );
        }
    }

    #[test]
    fn solve_banded_vector_nonfinite_inputs_raise_value_error() {
        let x = [1.0, 2.0, 3.0];
        let lower: Vec<Vec<f64>> = vec![vec![], vec![], vec![]];
        let index = [1, 2, 3];
        let upper_cases: [(Vec<Vec<f64>>, &str); 3] = [
            (vec![vec![2.0], vec![f64::NAN], vec![6.0]], "upper nan"),
            (vec![vec![2.0], vec![f64::INFINITY], vec![6.0]], "upper inf"),
            (
                vec![vec![2.0], vec![f64::NEG_INFINITY], vec![6.0]],
                "upper neg inf",
            ),
        ];
        for (upper, label) in upper_cases {
            assert!(
                matches!(
                    solve_banded_vector(&x, &upper, &lower, &index, 0, 0),
                    Err(GeoError::Value)
                ),
                "{label}"
            );
        }
        let x2 = [1.0, 2.0];
        let index2 = [1, 2];
        let upper2: [Vec<f64>; 2] = [vec![4.0, 1.0], vec![2.0, 5.0]];
        let lower_cases: [(Vec<Vec<f64>>, &str); 2] = [
            (vec![vec![f64::NAN], vec![0.5]], "lower nan"),
            (vec![vec![f64::INFINITY], vec![0.25]], "lower inf"),
        ];
        for (lower, label) in lower_cases {
            assert!(
                matches!(
                    solve_banded_vector(&x2, &upper2, &lower, &index2, 1, 0),
                    Err(GeoError::Value)
                ),
                "{label}"
            );
        }
        let finite_upper = [vec![2.0], vec![4.0], vec![6.0]];
        assert!(
            matches!(
                solve_banded_vector(
                    &[1.0, f64::INFINITY, 3.0],
                    &finite_upper,
                    &lower,
                    &index,
                    0,
                    0
                ),
                Err(GeoError::Value)
            ),
            "vector inf"
        );
        // Finite validation precedes pivot-index access and back-substitution zero division.
        let nan_pivot = [vec![2.0], vec![f64::NAN]];
        assert!(
            matches!(
                solve_banded_vector(&[1.0, 2.0], &nan_pivot, &[vec![], vec![]], &[0, 2], 0, 0),
                Err(GeoError::Value)
            ),
            "upper nan precedes invalid pivot index"
        );
        let nan_and_zero = [vec![0.0], vec![f64::NAN]];
        assert!(
            matches!(
                solve_banded_vector(
                    &[1.0, 2.0],
                    &nan_and_zero,
                    &[vec![], vec![]],
                    &[1, 2],
                    0,
                    0
                ),
                Err(GeoError::Value)
            ),
            "upper nan precedes zero diagonal back-substitution"
        );
    }

    #[test]
    fn lu_decompose_band_invalid_band_widths_raise_value_error() {
        let cases: [(Vec<Vec<f64>>, i64, i64, &str); 5] = [
            (vec![vec![5.0]], -1, 0, "negative m1"),
            (vec![vec![5.0]], 0, -1, "negative m2"),
            (vec![vec![5.0]], 2, 0, "m1 greater than n"),
            (vec![vec![5.0]], 0, 2147483648, "m2 above MAX_C_INT"),
            (vec![vec![5.0]], 0, 2147483647, "band width above MAX_C_INT"),
        ];
        for (a, m1, m2, label) in cases {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                lu_decompose_band(&a, m1, m2)
            }));
            assert!(matches!(result, Ok(Err(GeoError::Value))), "{label}");
        }
    }

    #[test]
    fn solve_banded_vector_invalid_band_widths_raise_value_error() {
        let x = [10.0];
        let upper = [vec![5.0]];
        let lower: Vec<Vec<f64>> = vec![vec![]];
        let index = [1];
        let cases: [(i64, i64, &str); 6] = [
            (-1, 0, "negative m1"),
            (0, -1, "negative m2"),
            (2, 0, "m1 greater than n"),
            (2147483648, 0, "m1 above MAX_C_INT"),
            (0, 2147483648, "m2 above MAX_C_INT"),
            (0, 2147483647, "band width above MAX_C_INT"),
        ];
        for (m1, m2, label) in cases {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                solve_banded_vector(&x, &upper, &lower, &index, m1, m2)
            }));
            assert!(matches!(result, Ok(Err(GeoError::Value))), "{label}");
        }
    }

    #[test]
    fn lu_decompose_band_invalid_shapes_raise_value_error() {
        let cases: [(Vec<Vec<f64>>, i64, i64, &str); 4] = [
            (vec![vec![2.0]], 1, 0, "single row wrong width"),
            (
                vec![vec![2.0, 1.0], vec![1.0, 2.0], vec![0.0, 1.0]],
                1,
                1,
                "three rows wrong width",
            ),
            (vec![vec![f64::NAN]], 1, 0, "shape precedes nonfinite"),
            (vec![vec![2.0]], 2, 0, "band width precedes shape"),
        ];
        for (a, m1, m2, label) in cases {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                lu_decompose_band(&a, m1, m2)
            }));
            assert!(matches!(result, Ok(Err(GeoError::Value))), "{label}");
        }
    }

    #[test]
    fn solve_banded_vector_invalid_shapes_raise_value_error() {
        let x = [1.0];
        let upper = [vec![2.0]];
        let lower: Vec<Vec<f64>> = vec![vec![]];
        let cases: [(Vec<Vec<f64>>, Vec<Vec<f64>>, Vec<i64>, &str); 5] = [
            (vec![vec![2.0, 3.0]], lower.clone(), vec![1], "upper wrong width"),
            (upper.to_vec(), vec![vec![], vec![]], vec![1], "lower wrong row count"),
            (upper.to_vec(), vec![vec![0.0, 1.0]], vec![1], "lower wrong width"),
            (upper.to_vec(), lower.clone(), vec![1, 1], "index wrong length"),
            (
                vec![vec![2.0, 3.0]],
                vec![vec![f64::NAN]],
                vec![1, 1],
                "upper shape precedes lower shape and finite",
            ),
        ];
        for (u, l, idx, label) in cases {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                solve_banded_vector(&x, &u, &l, &idx, 0, 0)
            }));
            assert!(matches!(result, Ok(Err(GeoError::Value))), "{label}");
        }
    }

    #[test]
    fn solve_banded_vector_pivot_index_validation_and_boundaries() {
        let invalid_cases: [(
            Vec<f64>,
            Vec<Vec<f64>>,
            Vec<Vec<f64>>,
            Vec<i64>,
            i64,
            i64,
            &str,
        ); 7] = [
            (
                vec![1.0],
                vec![vec![2.0]],
                vec![vec![]],
                vec![2],
                0,
                0,
                "pivot greater than n",
            ),
            (
                vec![1.0],
                vec![vec![2.0]],
                vec![vec![]],
                vec![0],
                0,
                0,
                "pivot at or before row",
            ),
            (
                vec![1.0],
                vec![vec![0.0]],
                vec![vec![]],
                vec![0],
                0,
                0,
                "pivot validation precedes zero pivot",
            ),
            (
                vec![1.0],
                vec![vec![2.0]],
                vec![vec![]],
                vec![-1],
                0,
                0,
                "negative pivot",
            ),
            (
                vec![1.0, 2.0, 3.0],
                vec![vec![2.0, 0.0], vec![4.0, 0.0], vec![5.0, 0.0]],
                vec![vec![0.0], vec![0.25], vec![0.0]],
                vec![1, 1, 3],
                1,
                0,
                "pivot at or before row one",
            ),
            (
                vec![4.0, 5.0],
                vec![vec![2.0, 0.0], vec![1.0, 0.0]],
                vec![vec![0.0], vec![0.5]],
                vec![1, 3],
                1,
                0,
                "pivot above n at row one",
            ),
            (
                vec![1.0, 2.0, 3.0, 4.0],
                vec![
                    vec![2.0, 1.0, 0.0],
                    vec![4.0, 3.0, 0.0],
                    vec![5.0, 1.0, 0.0],
                    vec![6.0, 0.0, 0.0],
                ],
                vec![vec![0.0], vec![0.25], vec![0.5], vec![0.0]],
                vec![1, 4, 3, 4],
                1,
                1,
                "pivot outside lower band at row one",
            ),
        ];
        for (x, upper, lower, index, m1, m2, label) in invalid_cases {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                solve_banded_vector(&x, &upper, &lower, &index, m1, m2)
            }));
            assert!(matches!(result, Ok(Err(GeoError::Value))), "{label}");
        }

        // Valid pivot boundaries: pivot at k + m1 + 1 and pivot equal to n.
        let x = vec![1.0, 2.0, 3.0];
        let upper = vec![vec![2.0, 0.0], vec![4.0, 0.0], vec![4.0, 0.0]];
        let lower = vec![vec![0.0], vec![0.25], vec![0.0]];
        let index = [2, 3, 3];
        assert_eq!(
            solve_banded_vector(&x, &upper, &lower, &index, 1, 0).expect("band edge pivots"),
            vec![1.0, 0.75, 0.0625]
        );
        let x = vec![2.0, 4.0];
        let upper = vec![vec![2.0, 1.0, 0.0], vec![4.0, 0.0, 0.0]];
        let lower = vec![vec![0.0, 0.0], vec![0.5, 0.0]];
        let index = [2, 2];
        assert_eq!(
            solve_banded_vector(&x, &upper, &lower, &index, 2, 0).expect("pivot equal n"),
            vec![1.75, 0.5]
        );
    }
}
