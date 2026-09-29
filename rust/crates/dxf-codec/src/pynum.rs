//! Python numeric text semantics needed to mirror `float(str)`, `int(str)`,
//! `str(float)` and `str.strip()` when loading DXF files.

/// `str.isspace()` for one character (differs from `char::is_whitespace`
/// by U+001C..U+001F).
pub fn is_py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

pub fn py_strip(s: &str) -> &str {
    s.trim_matches(is_py_space)
}

/// Accepts a single `_` between digits, like Python numeric literals in
/// `int()`/`float()`; returns the string without underscores.
fn strip_underscores(s: &str) -> Option<String> {
    if !s.contains('_') {
        return Some(s.to_string());
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        if c != '_' {
            out.push(c);
            continue;
        }
        let before = i.checked_sub(1).map(|j| chars[j]);
        let after = chars.get(i + 1).copied();
        match (before, after) {
            (Some(b), Some(a)) if b.is_ascii_digit() && a.is_ascii_digit() => {}
            _ => return None,
        }
    }
    Some(out)
}

/// `float(text)`; `None` where Python raises `ValueError`.
pub fn py_float_parse(text: &str) -> Option<f64> {
    let s = strip_underscores(py_strip(text))?;
    if s.is_empty() {
        return None;
    }
    // Rust accepts the same spellings for inf/nan/exponents as Python but
    // rejects nothing Python accepts here; guard the few Rust-only forms.
    let body = s.trim_start_matches(['+', '-']);
    if body.len() + 1 < s.len() {
        return None;
    }
    s.parse::<f64>().ok()
}

/// `int(text)` for values that fit `i64`; `None` where Python raises
/// `ValueError` (values beyond `i64` are a documented divergence).
pub fn py_int_parse(text: &str) -> Option<i64> {
    let s = strip_underscores(py_strip(text))?;
    let digits = s.strip_prefix(['+', '-']).unwrap_or(&s);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse::<i64>().ok()
}

/// `str(float)` (`repr`): shortest round-trip digits, exponent form below
/// 1e-4 and from 1e16 on.
pub fn py_float_repr(v: f64) -> String {
    if v.is_nan() {
        return "nan".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf" } else { "-inf" }.to_string();
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0.0" } else { "0.0" }.to_string();
    }
    let sign = if v < 0.0 { "-" } else { "" };
    let sci = format!("{:e}", v.abs());
    let (mantissa, exp) = sci.split_once('e').expect("LowerExp always has an exponent");
    let exp: i32 = exp.parse().expect("integer exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();

    if (-4..16).contains(&exp) {
        if exp >= 0 {
            let int_len = exp as usize + 1;
            if digits.len() <= int_len {
                let zeros = "0".repeat(int_len - digits.len());
                return format!("{sign}{digits}{zeros}.0");
            }
            let (int_part, frac) = digits.split_at(int_len);
            return format!("{sign}{int_part}.{frac}");
        }
        let zeros = "0".repeat((-exp - 1) as usize);
        return format!("{sign}0.{zeros}{digits}");
    }

    let (first, rest) = digits.split_at(1);
    let mantissa = if rest.is_empty() { first.to_string() } else { format!("{first}.{rest}") };
    let exp_sign = if exp < 0 { '-' } else { '+' };
    format!("{sign}{mantissa}e{exp_sign}{:02}", exp.abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repr_matches_python() {
        let cases: &[(f64, &str)] = &[
            (1.0, "1.0"),
            (-0.0, "-0.0"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1.5e-7, "1.5e-07"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (1.5e20, "1.5e+20"),
            (123456789012345678.0, "1.2345678901234568e+17"),
            (2.5, "2.5"),
            (-1234.5678, "-1234.5678"),
            (5e-324, "5e-324"),
            (1e22, "1e+22"),
            (100.0, "100.0"),
        ];
        for (v, want) in cases {
            assert_eq!(&py_float_repr(*v), want, "{v:e}");
        }
    }

    #[test]
    fn parse_matches_python() {
        assert_eq!(py_float_parse(" 2.5 "), Some(2.5));
        assert_eq!(py_float_parse("1_0.5"), Some(10.5));
        assert_eq!(py_float_parse("1__0"), None);
        assert_eq!(py_float_parse("_1"), None);
        assert_eq!(py_float_parse("+-1"), None);
        assert!(py_float_parse("infinity").unwrap().is_infinite());
        assert_eq!(py_float_parse("x"), None);
        assert_eq!(py_int_parse(" 5 "), Some(5));
        assert_eq!(py_int_parse("5.0"), None);
        assert_eq!(py_int_parse("1_0"), Some(10));
        assert_eq!(py_int_parse("+7"), Some(7));
        assert_eq!(py_int_parse(""), None);
    }
}
