//! Python numeric helpers shared by the backend ports.

pub type PyErr = &'static str;

pub fn py_float(b: &[u8]) -> Option<f64> {
    let s = std::str::from_utf8(b).ok()?;
    let s = s.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c'));
    if s.is_empty() {
        return None;
    }
    let cleaned: String;
    let s = if s.contains('_') {
        let bytes = s.as_bytes();
        for (i, &c) in bytes.iter().enumerate() {
            if c == b'_' {
                let ok = i > 0
                    && i + 1 < bytes.len()
                    && bytes[i - 1].is_ascii_digit()
                    && bytes[i + 1].is_ascii_digit();
                if !ok {
                    return None;
                }
            }
        }
        cleaned = s.replace('_', "");
        cleaned.as_str()
    } else {
        s
    };
    s.parse::<f64>().ok()
}

pub fn py_int(b: &[u8]) -> Option<i64> {
    let s = std::str::from_utf8(b).ok()?;
    let s = s.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c'));
    if s.is_empty() {
        return None;
    }
    let (neg, digits) = match s.as_bytes()[0] {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    let db = digits.as_bytes();
    if db.is_empty() || !db[0].is_ascii_digit() || !db[db.len() - 1].is_ascii_digit() {
        return None;
    }
    let mut out = String::new();
    let mut prev_us = false;
    for &c in db {
        if c == b'_' {
            if prev_us {
                return None;
            }
            prev_us = true;
        } else if c.is_ascii_digit() {
            prev_us = false;
            out.push(c as char);
        } else {
            return None;
        }
    }
    let v: i64 = out.parse().ok()?;
    Some(if neg { -v } else { v })
}

/// `round(x)` (banker's rounding) as Python int.
pub fn py_round(x: f64) -> Result<i64, PyErr> {
    if x.is_nan() {
        return Err("ValueError");
    }
    if x.is_infinite() {
        return Err("OverflowError");
    }
    let r = x.round();
    let r = if (x - x.trunc()).abs() == 0.5 { 2.0 * (x / 2.0).round() } else { r };
    Ok(r as i64)
}

/// `int(x)` for a float.
pub fn py_int_f(x: f64) -> Result<i64, PyErr> {
    if x.is_nan() {
        return Err("ValueError");
    }
    if x.is_infinite() {
        return Err("OverflowError");
    }
    Ok(x.trunc() as i64)
}

/// `a % b` for floats (sign of divisor).
pub fn py_fmod(a: f64, b: f64) -> f64 {
    let mut r = a % b;
    if r != 0.0 {
        if (r < 0.0) != (b < 0.0) {
            r += b;
        }
    } else {
        r = 0.0_f64.copysign(b);
    }
    r
}

/// `math.isclose(a, b)` with rel_tol=1e-9, abs_tol=0.
pub fn math_isclose(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    if a.is_infinite() || b.is_infinite() {
        return false;
    }
    let diff = (b - a).abs();
    diff <= (1e-9 * b).abs() || diff <= (1e-9 * a).abs()
}

/// Python `repr(float)`: shortest round-trip digits; fixed notation for
/// decimal exponents -4..=15, else scientific with a 2+ digit exponent.
pub fn py_repr(v: f64) -> String {
    if v.is_nan() {
        return "nan".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".to_string() } else { "-inf".to_string() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0.0".to_string() } else { "0.0".to_string() };
    }
    let neg = v.is_sign_negative();
    let s = format!("{}", v.abs());
    let (digits, exp): (String, i32) = match s.split_once('e') {
        Some((mant, ex)) => {
            let e: i32 = ex.parse().unwrap();
            let d: String = mant.chars().filter(|c| *c != '.').collect();
            (d.trim_start_matches('0').to_string(), e + 1)
        }
        None => match s.split_once('.') {
            Some((i, f)) => {
                let d = format!("{i}{f}");
                let leading = d.len() - d.trim_start_matches('0').len();
                (d.trim_start_matches('0').to_string(), i.len() as i32 - leading as i32)
            }
            None => (s.clone(), s.len() as i32),
        },
    };
    let digits = digits.trim_end_matches('0').to_string();
    let digits = if digits.is_empty() { "0".to_string() } else { digits };
    let mut out = if (-3..=16).contains(&exp) {
        let (intpart, fracpart) = if exp <= 0 {
            ("0".to_string(), "0".repeat(-exp as usize) + &digits)
        } else if (exp as usize) >= digits.len() {
            (digits.clone() + &"0".repeat(exp as usize - digits.len()), String::new())
        } else {
            (digits[..exp as usize].to_string(), digits[exp as usize..].to_string())
        };
        if fracpart.is_empty() {
            format!("{intpart}.0")
        } else {
            format!("{intpart}.{fracpart}")
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let mant = if rest.is_empty() { first.to_string() } else { format!("{first}.{rest}") };
        let e = exp - 1;
        let esign = if e < 0 { "-" } else { "+" };
        format!("{mant}e{esign}{:0>2}", e.abs())
    };
    if neg {
        out = format!("-{out}");
    }
    out
}

/// Python `f"{v:g}"`.
pub fn fmt_g(v: f64) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let e = format!("{:.5e}", v.abs());
    let (mant, exp) = e.split_once('e').unwrap();
    let x: i32 = exp.parse().unwrap();
    let sign = if v < 0.0 { "-" } else { "" };
    if x < -4 || x >= 6 {
        let m = mant.trim_end_matches('0').trim_end_matches('.');
        format!("{sign}{m}e{}{:02}", if x < 0 { '-' } else { '+' }, x.abs())
    } else {
        let f = format!("{:.*}", (5 - x) as usize, v.abs());
        let f = if f.contains('.') {
            f.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            f
        };
        format!("{sign}{f}")
    }
}

/// Python `round(x, n)` for floats and `n >= 0`: correctly rounded decimal
/// of the exact binary value, ties to even.
pub fn py_round_n(x: f64, n: i64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{:.*}", n.max(0) as usize, x).parse().unwrap_or(x)
}
