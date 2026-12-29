//! `ezdxf.lldxf.encoding`: `\U+xxxx` and MIF (`\M+cxxxx`) escape handling.
//!
//! Lone surrogates (`\U+D800`..`\U+DFFF`) decode to a Python `str` that JSON
//! cannot carry into Rust, so they stay verbatim here (not exercised by parity).

use crate::util::*;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "has_dxf_unicode" => text(&a[0]).map(|s| Value::from(find_escape(s, 0, is_unicode_at).is_some())),
        "decode_dxf_unicode" => text(&a[0]).and_then(|s| decode_dxf_unicode(s).map(Value::from)),
        "has_mif_encoding" => text(&a[0]).map(|s| Value::from(find_escape(s, 0, is_mif_at).is_some())),
        "decode_mif_to_unicode" => text(&a[0]).map(|s| Value::from(decode_mif_to_unicode(s))),
        "mif_sweep" => int(&a[0]).and_then(|p| Ok(mif_sweep(p, int(&a[1])?, false))),
        "mif_raw_sweep" => int(&a[0]).and_then(|p| Ok(mif_sweep(p, int(&a[1])?, true))),
        _ => return None,
    })
}

const UNICODE_LEN: usize = 7;
const MIF_LEN: usize = 8;

fn hex_run(b: &[u8], n: usize) -> bool {
    b.len() >= n && b[..n].iter().all(u8::is_ascii_hexdigit)
}

/// `\\U\+[A-Fa-f0-9]{4}` at the start of `b`.
fn is_unicode_at(b: &[u8]) -> Option<usize> {
    (b.starts_with(b"\\U+") && hex_run(&b[3..], 4)).then_some(UNICODE_LEN)
}

/// `\\M\+[1-5][A-Fa-f0-9]{4}` at the start of `b`.
fn is_mif_at(b: &[u8]) -> Option<usize> {
    (b.starts_with(b"\\M+") && b.len() > 3 && (b'1'..=b'5').contains(&b[3]) && hex_run(&b[4..], 4)).then_some(MIF_LEN)
}

/// First `(start, len)` of a match at or after `from`.
fn find_escape(s: &str, from: usize, at: fn(&[u8]) -> Option<usize>) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    (from..b.len()).find_map(|i| at(&b[i..]).map(|n| (i, n)))
}

/// `"".join(f(part) for part in re.split(pattern_with_group, s))`; `f` also sees
/// the unmatched gaps, which the oracle decodes too.
fn map_parts(s: &str, at: fn(&[u8]) -> Option<usize>, f: impl Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    while let Some((start, len)) = find_escape(s, last, at) {
        out.push_str(&f(&s[last..start])?);
        out.push_str(&f(&s[start..start + len])?);
        last = start + len;
    }
    out.push_str(&f(&s[last..])?);
    Ok(out)
}

/// `int(s, 16)` for the strings the oracle can feed it, as an i128 (None = ValueError).
fn py_int16(s: &str) -> Option<i128> {
    let t = s.trim_matches(|c: char| c.is_whitespace());
    let (neg, t) = match t.as_bytes().first()? {
        b'-' => (true, &t[1..]),
        b'+' => (false, &t[1..]),
        _ => (false, t),
    };
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    let t = if s.contains("0x") || s.contains("0X") { t.strip_prefix('_').unwrap_or(t) } else { t };
    if t.is_empty() || t.starts_with('_') || t.ends_with('_') || t.contains("__") {
        return None;
    }
    let mut v: i128 = 0;
    for c in t.chars().filter(|c| *c != '_') {
        v = v.checked_mul(16)?.checked_add(c.to_digit(16)? as i128)?;
    }
    Some(if neg { -v } else { v })
}

fn decode_unicode_part(part: &str) -> Result<String, String> {
    let Some(hex) = part.strip_prefix("\\U+") else {
        return Ok(part.to_string());
    };
    let v = py_int16(hex).ok_or_else(|| "ValueError".to_string())?;
    if v > i32::MAX as i128 || v < i32::MIN as i128 {
        return fail("OverflowError");
    }
    match u32::try_from(v).ok().filter(|c| *c <= 0x10FFFF) {
        // Lone surrogates cannot cross the JSON bridge; keep the escape.
        Some(c) => Ok(char::from_u32(c).map_or_else(|| part.to_string(), |c| c.to_string())),
        None => fail("ValueError"),
    }
}

pub fn decode_dxf_unicode(s: &str) -> Result<String, String> {
    map_parts(s, is_unicode_at, decode_unicode_part)
}

pub fn decode_mif_to_unicode(s: &str) -> String {
    map_parts(s, is_mif_at, |part| Ok(decode_mif(part).unwrap_or_else(|| part.to_string()))).expect("infallible")
}

/// `MIF_CODE_PAGE`; page 4 (`cp1361`) Johab.
fn mif_codec(page: u8) -> Option<&'static str> {
    match page {
        b'1' => Some("cp932"),
        b'2' => Some("cp950"),
        b'3' => Some("cp949"),
        b'5' => Some("gbk"),
        _ => None,
    }
}

fn decode_mif(part: &str) -> Option<String> {
    let rest = part.strip_prefix("\\M+")?;
    let page = *rest.as_bytes().first()?;
    let hex = &rest[1..];
    if hex.len() % 2 != 0 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex checked"))
        .collect();
    match override_for(page, &bytes) {
        Some(over) => over,
        None => match mif_codec(page) {
            Some(_) => raw_decode(page, &bytes),
            None => None,
        },
    }
}

fn raw_decode(page: u8, bytes: &[u8]) -> Option<String> {
    let out = dxf_codec::codepage::decode(bytes, mif_codec(page)?);
    // encoding_rs substitutes U+FFFD where Python's strict codec raises.
    (!out.contains('\u{FFFD}')).then_some(out)
}

/// Where encoding_rs (WHATWG tables) differs from the Python codec:
/// `Some(None)` = Python raises, `Some(Some(s))` = Python result.
fn override_for(page: u8, bytes: &[u8]) -> Option<Option<String>> {
    static MAP: OnceLock<HashMap<(u8, String), Option<String>>> = OnceLock::new();
    let map = MAP.get_or_init(|| {
        OVERRIDES
            .lines()
            .filter_map(|line| {
                let mut f = line.split(' ');
                let page = f.next()?.as_bytes()[0];
                let key = f.next()?.to_string();
                let v = f.next()?;
                let text = (v != "-").then(|| {
                    v.split(',').map(|c| char::from_u32(u32::from_str_radix(c, 16).expect("hex")).expect("scalar")).collect()
                });
                Some(((page, key), text))
            })
            .collect()
    });
    let key: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
    map.get(&(page, key)).cloned()
}

const OVERRIDES: &str = include_str!("mif_overrides.txt");

fn sweep_keys(nbytes: i64) -> Vec<Vec<u8>> {
    if nbytes == 1 {
        (0..=255u8).map(|b| vec![b]).collect()
    } else {
        (0..=0xFFFFu32).map(|n| vec![(n >> 8) as u8, n as u8]).collect()
    }
}

/// Every one- or two-byte value of one code page that decodes, `[hex, text]`;
/// `raw` skips the Python-parity overrides.
fn mif_sweep(page: i64, nbytes: i64, raw: bool) -> Value {
    let digit = char::from_digit(page as u32, 10).unwrap_or('0') as u8;
    let rows: Vec<Value> = sweep_keys(nbytes)
        .into_iter()
        .filter_map(|b| {
            let out = if raw {
                raw_decode(digit, &b)
            } else {
                match override_for(digit, &b) {
                    Some(o) => o,
                    None => raw_decode(digit, &b),
                }
            }?;
            let key: String = b.iter().map(|x| format!("{x:02X}")).collect();
            Some(Value::Array(vec![Value::from(key), Value::from(out)]))
        })
        .collect();
    Value::Array(rows)
}
