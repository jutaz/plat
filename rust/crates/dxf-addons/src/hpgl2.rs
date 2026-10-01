//! hpgl2 polyline-encoded (PE) helpers, mirrors `addons/hpgl2/tokenizer.py`.

use dxf_math::construct2d::py_round;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeError {
    Value,
    ZeroDivision,
    Overflow,
    Index,
}

impl PeError {
    pub fn name(self) -> &'static str {
        match self {
            PeError::Value => "ValueError",
            PeError::ZeroDivision => "ZeroDivisionError",
            PeError::Overflow => "OverflowError",
            PeError::Index => "IndexError",
        }
    }
}

/// `round(decimal_places * 3.33)`.
pub fn fractional_bits(decimal_places: f64) -> i64 {
    py_round(decimal_places * 3.33) as i64
}

/// `1 << frac_bits` as float; negative shift counts raise `ValueError`.
fn shift_factor(frac_bits: i64) -> Result<f64, PeError> {
    if frac_bits < 0 {
        return Err(PeError::Value);
    }
    Ok(2f64.powi(frac_bits as i32))
}

/// Python `round(float)` to int: inf -> `OverflowError`, nan -> `ValueError`.
fn round_int(v: f64) -> Result<i128, PeError> {
    if v.is_nan() {
        return Err(PeError::Value);
    }
    if v.is_infinite() {
        return Err(PeError::Overflow);
    }
    Ok(py_round(v) as i128)
}

pub fn pe_encode(value: f64, frac_bits: i64, base: i64) -> Result<Vec<u8>, PeError> {
    let mut value = value;
    if frac_bits != 0 {
        value *= shift_factor(frac_bits)?;
    }
    let mut x = round_int(value)?;
    x = if x >= 0 { x * 2 } else { x.abs() * 2 + 1 };

    let mut chars: Vec<i128> = Vec::new();
    let base = base as i128;
    while x >= base {
        if base == 0 {
            return Err(PeError::ZeroDivision);
        }
        let (q, r) = (x.div_euclid(base), x.rem_euclid(base));
        x = q;
        chars.push(63 + r);
    }
    chars.push(if base == 64 { 191 } else { 95 } + x);
    chars
        .into_iter()
        .map(|c| u8::try_from(c).map_err(|_| PeError::Value))
        .collect()
}

pub fn pe_decode(s: &[u8], frac_bits: i64, base: i64, start: i64) -> Result<(Vec<f64>, i64), PeError> {
    let n = shift_factor(frac_bits)?;
    let terminator: i64 = if base == 64 { 191 } else { 95 };
    let len = s.len() as i64;
    let mut values = Vec::new();
    let mut factors: Vec<i128> = Vec::new();
    let mut index = start;
    while index < len {
        let at = if index < 0 { index + len } else { index };
        if at < 0 {
            return Err(PeError::Index);
        }
        let value = s[at as usize] as i64;
        if value < 63 {
            return Ok((values, index));
        }
        if value >= terminator {
            factors.push((value - terminator) as i128);
            factors.reverse();
            let mut x: i128 = 0;
            for f in &factors {
                x = x * base as i128 + f;
            }
            factors.clear();
            if x & 1 == 1 {
                x = -(x - 1);
            }
            x >>= 1;
            values.push(if frac_bits != 0 { x as f64 / n } else { x as f64 });
        } else {
            factors.push((value - 63) as i128);
        }
        index += 1;
    }
    Ok((values, len))
}
