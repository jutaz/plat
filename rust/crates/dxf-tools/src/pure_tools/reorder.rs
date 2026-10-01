//! `ezdxf.reorder.ascending/descending` on handle strings.

use std::collections::HashMap;

const ZERO_SORT_HANDLE: i128 = 0xFFFF_FFFF_FFFF_FFFF;

/// Python `int(text, 16)`; `None` maps to ValueError.
pub fn py_int16(text: &str) -> Option<i128> {
    let t = text.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let (t, prefixed) = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(r) => (r, true),
        None => (t, false),
    };
    let mut prev_digit = prefixed;
    let mut any = false;
    let mut v: i128 = 0;
    for c in t.chars() {
        if c == '_' {
            if !prev_digit {
                return None;
            }
            prev_digit = false;
            continue;
        }
        let d = c.to_digit(16)? as i128;
        v = v.checked_mul(16)?.checked_add(d)?;
        prev_digit = true;
        any = true;
    }
    if !any || !prev_digit {
        return None;
    }
    Some(if neg { -v } else { v })
}

pub fn reorder(handles: &[String], mapping: &[(String, String)], order: i128) -> Option<Vec<String>> {
    let map: HashMap<&str, &str> = mapping.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut keyed = Vec::new();
    for (i, h) in handles.iter().enumerate() {
        let sh = py_int16(map.get(h.as_str()).copied().unwrap_or(h))?;
        let sh = if sh != 0 { sh } else { ZERO_SORT_HANDLE };
        keyed.push((sh * order, i as i128 * order, h.clone()));
    }
    keyed.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    Some(keyed.into_iter().map(|k| k.2).collect())
}
