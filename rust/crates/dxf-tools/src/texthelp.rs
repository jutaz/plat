//! Port of the document-free helpers of `ezdxf.tools.text`
//! (plain-text extractors, chunking, escaping, predicates, angle
//! helpers, inline-command scaling, height/leading). Entity-bound
//! helpers stay queued behind the document API.

use crate::ToolError;
use crate::mtext::{caret_decode, Parser, TokData};

/// Python `f"{v:.{prec}g}"`: prec significant digits, fixed for
/// -4 <= exp < prec else scientific. Verified against oracle probes
/// at precisions 3 and 6.
pub fn fmt_g_prec(v: f64, prec: usize) -> String {
    if v.is_nan() {
        return "nan".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".to_string() } else { "-inf".to_string() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".to_string() } else { "0".to_string() };
    }
    let neg = v.is_sign_negative();
    let s = format!("{:.*e}", prec - 1, v.abs());
    let (mant, exp) = s.split_once('e').unwrap();
    let e: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let mut out = if (-4..prec as i32).contains(&e) {
        let cut = e + 1;
        let (intpart, fracpart) = if cut <= 0 {
            ("0".to_string(), "0".repeat(-cut as usize) + &digits)
        } else if (cut as usize) >= digits.len() {
            (digits.clone() + &"0".repeat(cut as usize - digits.len()), String::new())
        } else {
            (digits[..cut as usize].to_string(), digits[cut as usize..].to_string())
        };
        let frac = fracpart.trim_end_matches('0');
        if frac.is_empty() {
            intpart
        } else {
            format!("{intpart}.{frac}")
        }
    } else {
        let mant = mant.trim_end_matches('0').trim_end_matches('.');
        let esign = if e < 0 { "-" } else { "+" };
        format!("{mant}e{esign}{:0>2}", e.abs())
    };
    if neg {
        out = format!("-{out}");
    }
    out
}

pub(crate) fn fmt_g(v: f64) -> String {
    fmt_g_prec(v, 6)
}

/// CPython `round(v, ndigits)` via format/parse (probed identical).
pub(crate) fn round_dec(v: f64, nd: usize) -> f64 {
    format!("{:.*}", nd, v).parse().unwrap_or(v)
}

/// Python float `%` (floormod, sign follows the divisor).
pub(crate) fn py_mod(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r != 0.0 && ((r < 0.0) != (b < 0.0)) {
        r + b
    } else {
        r
    }
}

fn fix_one_line_text(text: &str) -> String {
    text.replace('\n', "").replace('\r', "").trim_end_matches('^').to_string()
}

fn special_char(code: char) -> Option<char> {
    match code.to_lowercase().next().unwrap_or(code) {
        'c' => Some('Ø'),
        'd' => Some('°'),
        'p' => Some('±'),
        '%' => Some('%'),
        _ => None,
    }
}

fn special_char_str(code: &str) -> Option<char> {
    match code {
        "c" => Some('Ø'),
        "d" => Some('°'),
        "p" => Some('±'),
        "%" => Some('%'),
        _ => None,
    }
}

pub fn plain_text(text: &str) -> String {
    let decoded = fix_one_line_text(&caret_decode(text));
    let chars: Vec<char> = decoded.chars().collect();
    let mut result = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '%' && chars.get(i + 1) == Some(&'%') {
            match chars.get(i + 2).copied() {
                Some(cc) => {
                    let key: String = cc.to_lowercase().collect();
                    if let Some(sp) = special_char_str(&key) {
                        i += 3;
                        result.push(sp);
                        continue;
                    }
                    if "kou".contains(key.as_str()) {
                        i += 3;
                        continue;
                    }
                }
                // oracle: peek(2) is "" and `"" in "kou"` is True
                None => {
                    i += 3;
                    continue;
                }
            }
        }
        i += 1;
        result.push(c);
    }
    result
}

const ONE_CHAR_COMMANDS: &str = "PNLlOoKkX";

pub fn fast_plain_mtext(text: &str, split: bool) -> Vec<String> {
    // work stack in reverse like the oracle list(reversed()) + pop()
    let mut raw: Vec<char> = caret_decode(text).chars().rev().collect();
    let mut chars: Vec<char> = vec![];
    while let Some(char_) = raw.pop() {
        if char_ == '\\' {
            let Some(cmd) = raw.pop() else {
                break;
            };
            if cmd == '\\' || cmd == '{' || cmd == '}' {
                chars.push(cmd);
            } else if ONE_CHAR_COMMANDS.contains(cmd) {
                if cmd == 'P' {
                    chars.push('\n');
                } else if cmd == 'N' {
                    chars.push(' ');
                }
            } else if cmd == '~' {
                chars.push(' ');
            } else {
                let stacking = cmd == 'S';
                let first = cmd;
                let mut search = raw.clone();
                let mut cur = cmd;
                let mut done = false;
                while cur != ';' {
                    match search.pop() {
                        Some(c) => {
                            cur = c;
                            if stacking && cur != ';' {
                                chars.push(cur);
                            }
                        }
                        None => {
                            chars.push('\\');
                            chars.push(first);
                            done = true;
                            break;
                        }
                    }
                }
                if !done {
                    raw = search;
                }
            }
        } else if char_ == '{' || char_ == '}' {
            // discard group markers
        } else if char_ == '%' {
            if raw.last() == Some(&'%') {
                raw.pop();
                if let Some(code) = raw.pop() {
                    // oracle looks up the lowercased code, keeps the
                    // original for the verbatim fallback
                    let key: String = code.to_lowercase().collect();
                    if let Some(sp) = special_char_str(&key) {
                        chars.push(sp);
                    } else {
                        chars.push('%');
                        chars.push('%');
                        chars.push(code);
                    }
                }
            } else {
                chars.push(char_);
            }
        } else {
            chars.push(char_);
        }
    }
    let result: String = chars.into_iter().collect();
    // split=True returns the paragraph list; split=False joins —
    // the runner picks by flag, so always return lines here.
    let _ = split;
    result.split('\n').map(str::to_string).collect()
}

pub fn plain_mtext(text: &str, split: bool, tabsize: usize) -> Result<Vec<String>, ToolError> {
    let tab = " ".repeat(tabsize);
    let (toks, _) = Parser::new(text, false).parse()?;
    let mut content: Vec<String> = vec![];
    let mut paragraph = String::new();
    for (t, _, d) in toks {
        match t {
            1 => {
                if let Some(TokData::Str(s)) = d {
                    paragraph.push_str(&s);
                }
            }
            3 | 4 => paragraph.push(' '),
            6 | 7 => {
                content.push(std::mem::take(&mut paragraph));
            }
            5 => paragraph.push_str(&tab),
            2 => {
                if let Some(TokData::Stack(u, l, div)) = d {
                    paragraph.push_str(&format!("{u}{div}{l}"));
                }
            }
            _ => {}
        }
    }
    if !paragraph.is_empty() {
        content.push(paragraph);
    }
    if split {
        Ok(content)
    } else {
        Ok(vec![content.join("\n")])
    }
}

pub fn split_mtext_string(s: &str, size: usize) -> Vec<String> {
    if size == 0 {
        return vec![];
    }
    let chars: Vec<char> = s.chars().collect();
    let mut chunks = vec![];
    let mut pos = 0;
    loop {
        let end = (pos + size).min(chars.len());
        if pos >= chars.len() {
            break;
        }
        let mut chunk: String = chars[pos..end].iter().collect();
        if chunk.is_empty() {
            break;
        }
        if chunk.chars().count() < size {
            chunks.push(chunk);
            break;
        }
        pos += size;
        if chunk.ends_with('^') {
            chunk.pop();
            pos -= 1;
        }
        chunks.push(chunk);
    }
    chunks
}

pub fn escape_dxf_line_endings(text: &str) -> String {
    text.replace('\r', "").replace('\n', "\\P")
}

pub fn is_non_printable_char(c: char) -> bool {
    (c as u32) < 32 && c != '\t'
}

pub fn replace_non_printable_characters(text: &str, replacement: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if is_non_printable_char(c) {
            out.push_str(replacement);
        } else {
            out.push(c);
        }
    }
    out
}

pub fn rstrip0_int(i: i64) -> String {
    fmt_g(i as f64)
}

pub fn rstrip0_float(f: f64) -> String {
    fmt_g(f)
}

pub fn has_inline_formatting_codes(text: &str) -> bool {
    text.replace("\\P", "").replace("\\~", "").contains('\\')
}

pub fn is_upside_down_text_angle(angle: f64, tol: f64) -> bool {
    let a = py_mod(angle, 360.0);
    90.0 + tol < a && a < 270.0 - tol
}

pub fn upright_text_angle(angle: f64, tol: f64) -> f64 {
    let mut a = angle;
    if is_upside_down_text_angle(a, tol) {
        a += 180.0;
    }
    py_mod(a, 360.0)
}

const VALID_HEIGHT_CHARS: &str = "0123456789.";

pub fn scale_mtext_inline_commands(content: &str, factor: f64) -> String {
    if !content.contains("\\H") {
        return content.to_string();
    }
    let factor = factor.abs();
    if factor == 1.0 {
        return content.to_string();
    }
    let chars: Vec<char> = content.chars().collect();
    let n = chars.len();
    let mut out = String::new();
    let mut i = 0;
    while i < n {
        // escaped backslash: copy unchanged
        if i + 1 < n && chars[i] == '\\' && chars[i + 1] == '\\' {
            out.push('\\');
            out.push('\\');
            i += 2;
            continue;
        }
        if i + 1 < n && chars[i] == '\\' && chars[i + 1] == 'H' {
            let num_start = i + 2;
            // parse float
            let mut j = num_start;
            if j < n && (chars[j] == '+' || chars[j] == '-') {
                j += 1;
            }
            let mut has_digit = false;
            while j < n && dxf_lldxf::recover::digit_val(chars[j], false).is_some() {
                j += 1;
                has_digit = true;
            }
            if j < n && chars[j] == '.' {
                j += 1;
                while j < n && dxf_lldxf::recover::digit_val(chars[j], false).is_some() {
                    j += 1;
                    has_digit = true;
                }
            }
            if has_digit {
                // exponent
                if j < n && (chars[j] == 'e' || chars[j] == 'E') {
                    let mut k = j + 1;
                    if k < n && (chars[k] == '+' || chars[k] == '-') {
                        k += 1;
                    }
                    let mut exp_digits = false;
                    while k < n && dxf_lldxf::recover::digit_val(chars[k], false).is_some() {
                        k += 1;
                        exp_digits = true;
                    }
                    if exp_digits {
                        j = k;
                    }
                }
            }
            if has_digit && j > num_start {
                let num_str: String = chars[num_start..j]
                    .iter()
                    .map(|&c| {
                        match dxf_lldxf::recover::digit_val(c, false).and_then(|d| char::from_digit(d, 10)) {
                            Some(d) => d,
                            None => c,
                        }
                    })
                    .collect();
                let relative = j < n && chars[j] == 'x';
                if relative {
                    // copy unchanged
                    for k in i..=j {
                        out.push(chars[k]);
                    }
                    i = j + 1;
                    continue;
                }
                match num_str.parse::<f64>() {
                    Ok(v) => {
                        let height = v * factor;
                        if height.is_finite() {
                            out.push_str("\\H");
                            out.push_str(&fmt_g_prec(height, 12));
                        } else {
                            for &c in &chars[i..j] {
                                out.push(c);
                            }
                        }
                    }
                    Err(_) => {
                        for &c in &chars[i..j] {
                            out.push(c);
                        }
                    }
                }
                i = j;
                continue;
            } else {
                out.push('\\');
                out.push('H');
                i += 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn valid_text_height(h: f64, default: f64) -> f64 {
    if h > 1e-9 {
        h
    } else {
        default
    }
}

pub fn leading(cap_height: f64, line_spacing: f64) -> f64 {
    cap_height * 1.667 * line_spacing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_plain_mtext_nbsp_escape_matches_python() {
        assert_eq!(fast_plain_mtext(r"100\~mm", false), vec!["100 mm"]);
        assert_eq!(fast_plain_mtext("שלום\\~אב", true), vec!["שלום אב"]);
        assert_eq!(fast_plain_mtext(r"a\~b\C1;c", false), vec!["a bc"]);
        assert_eq!(fast_plain_mtext(r"\~;", false), vec![" ;"]);
        assert_eq!(fast_plain_mtext(r"שלום\\\~אב", false), vec!["שלום\\ אב"]);
    }

    #[test]
    fn fast_plain_mtext_literal_nbsp_and_escaped_backslash_preserved() {
        // Literal NBSP U+00A0 is preserved, not converted to an ASCII space.
        assert_eq!(
            fast_plain_mtext("שלום\u{00A0}אב", false),
            vec!["שלום\u{00A0}אב"]
        );
        // Escaped backslash followed by a tilde stays backslash + tilde.
        assert_eq!(fast_plain_mtext(r"שלום\\~אב", false), vec![r"שלום\~אב"]);
        // A single invalid escape is printed verbatim; trailing backslash dropped.
        assert_eq!(fast_plain_mtext(r"שלום\:אב", false), vec![r"שלום\:אב"]);
        assert_eq!(fast_plain_mtext("a\\", false), vec!["a"]);
        assert_eq!(fast_plain_mtext("a~b", false), vec!["a~b"]);
    }
}

#[cfg(test)]
mod unicode_digit_height_tests {
    use super::scale_mtext_inline_commands;

    #[test]
    fn nonfinite_height_preserves_original_unicode_digits() {
        // Non-finite results return the original matched text, including
        // Unicode decimal digits, like upstream re.sub match[0].
        assert_eq!(
            scale_mtext_inline_commands("\\H\u{663}e400;", 2.0),
            "\\H\u{663}e400;"
        );
        assert_eq!(
            scale_mtext_inline_commands("\\H1\u{663}e400;", 2.0),
            "\\H1\u{663}e400;"
        );
        assert_eq!(
            scale_mtext_inline_commands("\\H\u{663}e400;", 0.0),
            "\\H\u{663}e400;"
        );
        // Finite scaling still maps Unicode decimal digits to the value.
        assert_eq!(scale_mtext_inline_commands("\\H\u{663};", 2.0), "\\H6;");
        assert_eq!(scale_mtext_inline_commands("\\H\u{663};", 0.0), "\\H0;");
    }
}
