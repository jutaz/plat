//! Python-compat string/number helpers (str.split, int(), float(), repr, `:g`,
//! datetime.ctime / strptime for the ACIS header date format).

pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{0b}'
            | '\u{0c}'
            | '\r'
            | '\u{1c}'..='\u{1f}'
            | ' '
            | '\u{85}'
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

pub fn split(s: &str) -> Vec<String> {
    s.split(is_space).filter(|t| !t.is_empty()).map(String::from).collect()
}

pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

pub fn rstrip(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// str.splitlines() without keepends.
pub fn splitlines(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut it = s.chars().peekable();
    let mut pending = false;
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                out.push(std::mem::take(&mut cur));
                pending = false;
            }
            '\n' | '\u{0b}' | '\u{0c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}'
            | '\u{2029}' => {
                out.push(std::mem::take(&mut cur));
                pending = false;
            }
            _ => {
                cur.push(c);
                pending = true;
            }
        }
    }
    if pending {
        out.push(cur);
    }
    out
}

fn strip_underscores(body: &str) -> Option<String> {
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            let before = i > 0 && chars[i - 1].is_ascii_digit();
            let after = i + 1 < chars.len() && chars[i + 1].is_ascii_digit();
            if !(before && after) {
                return None;
            }
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// Python `int(str)` for ASCII input; None == ValueError.
pub fn int(s: &str) -> Option<i128> {
    let t = strip(s);
    let (neg, digits) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let digits = strip_underscores(digits)?;
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let v: i128 = digits.parse().ok()?;
    Some(if neg { -v } else { v })
}

/// Python `float(str)`; None == ValueError.
pub fn float(s: &str) -> Option<f64> {
    let t = strip(s);
    let t = strip_underscores(t)?;
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok()
}

/// Python `repr(float)`.
pub fn float_repr(v: f64) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0.0".into() } else { "0.0".into() };
    }
    let e = format!("{:e}", v.abs());
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let decpt = exp + 1;
    let sign = if v < 0.0 { "-" } else { "" };
    if -4 < decpt && decpt <= 16 {
        let n = digits.len() as i32;
        if decpt <= 0 {
            format!("{sign}0.{}{digits}", "0".repeat((-decpt) as usize))
        } else if n <= decpt {
            format!("{sign}{digits}{}.0", "0".repeat((decpt - n) as usize))
        } else {
            format!("{sign}{}.{}", &digits[..decpt as usize], &digits[decpt as usize..])
        }
    } else {
        let m = if digits.len() == 1 {
            digits.clone()
        } else {
            format!("{}.{}", &digits[..1], &digits[1..])
        };
        let x = decpt - 1;
        format!("{sign}{m}e{}{:02}", if x < 0 { '-' } else { '+' }, x.abs())
    }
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

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn is_leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// datetime.ctime() for [Y, m, d, H, M, S].
pub fn ctime(dt: &[i64; 6]) -> String {
    let days = days_from_civil(dt[0], dt[1], dt[2]);
    // 1970-01-01 was a Thursday (index 3 with Monday == 0)
    let wd = (days + 3).rem_euclid(7) as usize;
    format!(
        "{} {} {:>2} {:02}:{:02}:{:02} {:04}",
        DAYS[wd],
        MONTHS[(dt[1] - 1) as usize],
        dt[2],
        dt[3],
        dt[4],
        dt[5],
        dt[0]
    )
}

#[derive(Clone, Copy)]
enum El {
    Day,
    Month,
    Ws,
    D,
    H,
    M,
    S,
    Y,
    Colon,
}

const FORMAT: [El; 13] = [
    El::Day,
    El::Ws,
    El::Month,
    El::Ws,
    El::D,
    El::Ws,
    El::H,
    El::Colon,
    El::M,
    El::Colon,
    El::S,
    El::Ws,
    El::Y,
];

fn dg(c: Option<&char>) -> Option<i64> {
    c.and_then(|c| c.to_digit(10)).map(i64::from)
}

/// candidates (value, consumed) in regex alternation priority order
fn candidates(el: El, s: &[char]) -> Vec<(i64, usize)> {
    let mut out = Vec::new();
    match el {
        El::Day | El::Month => {
            let names: &[&str] = if matches!(el, El::Day) { &DAYS } else { &MONTHS };
            if s.len() >= 3 {
                let w: String = s[..3].iter().collect::<String>().to_lowercase();
                for (i, n) in names.iter().enumerate() {
                    if n.to_lowercase() == w {
                        out.push((i as i64, 3));
                    }
                }
            }
        }
        El::Ws => {
            let n = s.iter().take_while(|c| is_space(**c)).count();
            for k in (1..=n).rev() {
                out.push((0, k));
            }
        }
        El::Colon => {
            if s.first() == Some(&':') {
                out.push((0, 1));
            }
        }
        El::D => {
            let (a, b) = (dg(s.first()), dg(s.get(1)));
            if let (Some(a), Some(b)) = (a, b) {
                if a == 3 && b <= 1 {
                    out.push((30 + b, 2));
                }
                if (1..=2).contains(&a) {
                    out.push((a * 10 + b, 2));
                }
                if a == 0 && b >= 1 {
                    out.push((b, 2));
                }
            }
            if let Some(a) = a {
                if a >= 1 {
                    out.push((a, 1));
                }
            }
            if s.first() == Some(&' ') {
                if let Some(b) = b {
                    if b >= 1 {
                        out.push((b, 2));
                    }
                }
            }
        }
        El::H => {
            let (a, b) = (dg(s.first()), dg(s.get(1)));
            if let (Some(a), Some(b)) = (a, b) {
                if a == 2 && b <= 3 {
                    out.push((20 + b, 2));
                }
                if a <= 1 {
                    out.push((a * 10 + b, 2));
                }
            }
            if let Some(a) = a {
                out.push((a, 1));
            }
        }
        El::M | El::S => {
            let top = if matches!(el, El::M) { 5 } else { 5 };
            let (a, b) = (dg(s.first()), dg(s.get(1)));
            if let (Some(a), Some(b)) = (a, b) {
                if matches!(el, El::S) && a == 6 && b <= 1 {
                    out.push((60 + b, 2));
                }
                if a <= top {
                    out.push((a * 10 + b, 2));
                }
            }
            if let Some(a) = a {
                out.push((a, 1));
            }
        }
        El::Y => {
            if s.len() >= 4 {
                let ds: Vec<i64> = s[..4].iter().filter_map(|c| dg(Some(c))).collect();
                if ds.len() == 4 {
                    out.push((ds.iter().fold(0, |a, d| a * 10 + d), 4));
                }
            }
        }
    }
    out
}

fn matcher(i: usize, s: &[char], vals: &mut Vec<i64>) -> Option<usize> {
    if i == FORMAT.len() {
        return Some(0);
    }
    for (v, n) in candidates(FORMAT[i], s) {
        vals.push(v);
        if let Some(rest) = matcher(i + 1, &s[n..], vals) {
            return Some(n + rest);
        }
        vals.pop();
    }
    None
}

/// datetime.strptime(s, "%a %b %d %H:%M:%S %Y"); None == ValueError.
pub fn strptime(s: &str) -> Option<[i64; 6]> {
    let chars: Vec<char> = s.chars().collect();
    let mut vals = Vec::new();
    let end = matcher(0, &chars, &mut vals)?;
    if end != chars.len() {
        return None;
    }
    // vals: day-name, ws, month, ws, d, ws, H, colon, M, colon, S, ws, Y
    let (mon, d, h, mi, sec, y) = (vals[2] + 1, vals[4], vals[6], vals[8], vals[10], vals[12]);
    if !(1..=9999).contains(&y) || d < 1 || d > days_in_month(y, mon) || sec > 59 {
        return None;
    }
    Some([y, mon, d, h, mi, sec])
}
