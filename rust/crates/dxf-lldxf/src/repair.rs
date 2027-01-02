//! `lldxf.repair`: tag stream fixers.

use crate::util::*;
use dxf_codec::pynum::{is_py_space, py_strip};
use dxf_codec::tag::{is_point_code, is_valid_xdata_code};
use serde_json::Value;

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "filter_invalid_point_codes" => filter_invalid_point_codes(&a[0]),
        "tag_reorder_layer" => tag_reorder_layer(&a[0]),
        "fix_coordinate_order" => fix_coordinate_order_json(&a[0], &a[1]),
        "filter_invalid_handles" => filter_invalid_handles(&a[0]),
        "filter_invalid_xdata_group_codes" => filter_invalid_xdata_group_codes(&a[0]),
        _ => return None,
    })
}

type Tag = (i64, Value);

fn tags_of(v: &Value) -> Result<Vec<Tag>, String> {
    arr(v)?
        .iter()
        .map(|t| {
            let p = arr(t)?;
            Ok((int(&p[0])?, p[1].clone()))
        })
        .collect()
}

fn tags_json(tags: Vec<Tag>) -> Value {
    Value::Array(tags.into_iter().map(|(c, v)| pair(c, v)).collect())
}

fn pc(code: i64) -> bool {
    is_point_code(code as i32)
}

fn is_invalid_code(code: i64) -> bool {
    // y axis of a point, or z axis (a lone 38 is an elevation tag)
    pc(code - 10) || (pc(code - 20) && code != 38)
}

fn filter_invalid_point_codes(v: &Value) -> R {
    let mut expected = -1;
    let mut z_code = 0;
    let mut point: Vec<Tag> = Vec::new();
    let mut out: Vec<Tag> = Vec::new();
    for tag in tags_of(v)? {
        let code = tag.0;
        if !point.is_empty() && code != expected {
            if point.len() > 1 {
                out.append(&mut point);
            }
            point.clear();
        }
        if pc(code) {
            expected = code + 10;
            z_code = code + 20;
            point.push(tag);
        } else if code == expected {
            point.push(tag);
            expected += 10;
            if expected > z_code {
                expected = -1;
            }
        } else if !is_invalid_code(code) {
            out.push(tag);
        }
    }
    if point.len() > 1 {
        out.append(&mut point);
    }
    Ok(tags_json(out))
}

fn fix_coordinate_order(tags: Vec<Tag>, codes: &[i64]) -> Vec<Tag> {
    let coordinate_codes: Vec<i64> = codes.iter().flat_map(|c| [*c, c + 10, c + 20]).collect();
    let mut coordinates: Vec<Tag> = Vec::new();
    let mut remaining: Vec<Tag> = Vec::new();
    let mut insert_pos = None;
    for tag in &tags {
        if !coordinate_codes.contains(&tag.0) {
            remaining.push(tag.clone());
            continue;
        }
        match coordinates.iter_mut().find(|c| c.0 == tag.0) {
            Some(slot) => *slot = tag.clone(),
            None => coordinates.push(tag.clone()),
        }
        if insert_pos.is_none() {
            insert_pos = Some(remaining.len());
        }
    }
    let Some(pos) = insert_pos else {
        return tags;
    };
    let mut ordered = Vec::new();
    for code in codes {
        for c in [*code, code + 10, code + 20] {
            if let Some(t) = coordinates.iter().find(|t| t.0 == c) {
                ordered.push(t.clone());
            }
        }
    }
    remaining.splice(pos..pos, ordered);
    remaining
}

fn fix_coordinate_order_json(tags: &Value, codes: &Value) -> R {
    let codes: Vec<i64> = arr(codes)?.iter().map(int).collect::<Result<_, _>>()?;
    Ok(tags_json(fix_coordinate_order(tags_of(tags)?, &codes)))
}

fn tag_reorder_layer(v: &Value) -> R {
    let mut collector: Option<Vec<Tag>> = None;
    let mut out = Vec::new();
    for tag in tags_of(v)? {
        if tag.0 == 0 {
            if let Some(collected) = collector.take() {
                out.extend(fix_coordinate_order(collected, &[10, 11]));
            }
            if tag.1.as_str() == Some("LINE") {
                collector = Some(vec![tag]);
                continue;
            }
        } else if let Some(collected) = collector.as_mut() {
            collected.push(tag);
            continue;
        }
        out.push(tag);
    }
    // an entity still being collected at the end of the stream is dropped
    Ok(tags_json(out))
}

/// Complete non-ASCII Unicode 15.0 decimal digit ranges (Nd) that Python 3.12 `int()` accepts.
/// Unicode 16/17-only blocks are intentionally excluded to keep version-only behavior unchanged.
const ND_RANGES_UNICODE_15: [(u32, u32); 63] = [
    (0x0660, 0x0669),
    (0x06F0, 0x06F9),
    (0x07C0, 0x07C9),
    (0x0966, 0x096F),
    (0x09E6, 0x09EF),
    (0x0A66, 0x0A6F),
    (0x0AE6, 0x0AEF),
    (0x0B66, 0x0B6F),
    (0x0BE6, 0x0BEF),
    (0x0C66, 0x0C6F),
    (0x0CE6, 0x0CEF),
    (0x0D66, 0x0D6F),
    (0x0DE6, 0x0DEF),
    (0x0E50, 0x0E59),
    (0x0ED0, 0x0ED9),
    (0x0F20, 0x0F29),
    (0x1040, 0x1049),
    (0x1090, 0x1099),
    (0x17E0, 0x17E9),
    (0x1810, 0x1819),
    (0x1946, 0x194F),
    (0x19D0, 0x19D9),
    (0x1A80, 0x1A89),
    (0x1A90, 0x1A99),
    (0x1B50, 0x1B59),
    (0x1BB0, 0x1BB9),
    (0x1C40, 0x1C49),
    (0x1C50, 0x1C59),
    (0xA620, 0xA629),
    (0xA8D0, 0xA8D9),
    (0xA900, 0xA909),
    (0xA9D0, 0xA9D9),
    (0xA9F0, 0xA9F9),
    (0xAA50, 0xAA59),
    (0xABF0, 0xABF9),
    (0xFF10, 0xFF19),
    (0x104A0, 0x104A9),
    (0x10D30, 0x10D39),
    (0x11066, 0x1106F),
    (0x110F0, 0x110F9),
    (0x11136, 0x1113F),
    (0x111D0, 0x111D9),
    (0x112F0, 0x112F9),
    (0x11450, 0x11459),
    (0x114D0, 0x114D9),
    (0x11650, 0x11659),
    (0x116C0, 0x116C9),
    (0x11730, 0x11739),
    (0x118E0, 0x118E9),
    (0x11950, 0x11959),
    (0x11C50, 0x11C59),
    (0x11D50, 0x11D59),
    (0x11DA0, 0x11DA9),
    (0x11F50, 0x11F59),
    (0x16A60, 0x16A69),
    (0x16AC0, 0x16AC9),
    (0x16B50, 0x16B59),
    (0x1D7CE, 0x1D7FF),
    (0x1E140, 0x1E149),
    (0x1E2F0, 0x1E2F9),
    (0x1E4F0, 0x1E4F9),
    (0x1E950, 0x1E959),
    (0x1FBF0, 0x1FBF9),
];

/// Common non-ASCII decimal digit ranges (Unicode 15.0 Nd) that `int()` accepts.
pub fn is_nd_digit(c: char) -> bool {
    let cp = c as u32;
    ND_RANGES_UNICODE_15
        .iter()
        .any(|&(lo, hi)| cp >= lo && cp <= hi)
}

/// `int(text, 16)` succeeds.
pub fn py_int16_ok(text: &str) -> bool {
    let s = py_strip(text);
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    let (digits, prefixed) = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(rest) => (rest, true),
        None => (s, false),
    };
    let digits = if prefixed { digits.strip_prefix('_').unwrap_or(digits) } else { digits };
    if digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') || digits.contains("__") {
        return false;
    }
    digits.chars().all(|c| c.is_ascii_hexdigit() || c == '_' || is_nd_digit(c)) && !digits.chars().any(is_py_space)
}

fn filter_invalid_handles(v: &Value) -> R {
    let mut handle_code = 5;
    let mut out = Vec::new();
    for tag in tags_of(v)? {
        if tag.0 == 0 {
            handle_code = if tag.1.as_str() == Some("DIMSTYLE") { 105 } else { 5 };
        } else if tag.0 == handle_code {
            let Some(s) = tag.1.as_str() else {
                return fail("TypeError");
            };
            if !py_int16_ok(s) {
                continue;
            }
        }
        out.push(tag);
    }
    Ok(tags_json(out))
}

fn filter_invalid_xdata_group_codes(v: &Value) -> R {
    let tags = tags_of(v)?;
    Ok(tags_json(tags.into_iter().filter(|t| is_valid_xdata_code(t.0 as i32)).collect()))
}

#[cfg(test)]
mod is_nd_digit_tests {
    use super::{is_nd_digit, py_int16_ok};

    const UNICODE_15_ND_RANGES: [(u32, u32); 64] = [
        (0x0030, 0x0039),
        (0x0660, 0x0669),
        (0x06F0, 0x06F9),
        (0x07C0, 0x07C9),
        (0x0966, 0x096F),
        (0x09E6, 0x09EF),
        (0x0A66, 0x0A6F),
        (0x0AE6, 0x0AEF),
        (0x0B66, 0x0B6F),
        (0x0BE6, 0x0BEF),
        (0x0C66, 0x0C6F),
        (0x0CE6, 0x0CEF),
        (0x0D66, 0x0D6F),
        (0x0DE6, 0x0DEF),
        (0x0E50, 0x0E59),
        (0x0ED0, 0x0ED9),
        (0x0F20, 0x0F29),
        (0x1040, 0x1049),
        (0x1090, 0x1099),
        (0x17E0, 0x17E9),
        (0x1810, 0x1819),
        (0x1946, 0x194F),
        (0x19D0, 0x19D9),
        (0x1A80, 0x1A89),
        (0x1A90, 0x1A99),
        (0x1B50, 0x1B59),
        (0x1BB0, 0x1BB9),
        (0x1C40, 0x1C49),
        (0x1C50, 0x1C59),
        (0xA620, 0xA629),
        (0xA8D0, 0xA8D9),
        (0xA900, 0xA909),
        (0xA9D0, 0xA9D9),
        (0xA9F0, 0xA9F9),
        (0xAA50, 0xAA59),
        (0xABF0, 0xABF9),
        (0xFF10, 0xFF19),
        (0x104A0, 0x104A9),
        (0x10D30, 0x10D39),
        (0x11066, 0x1106F),
        (0x110F0, 0x110F9),
        (0x11136, 0x1113F),
        (0x111D0, 0x111D9),
        (0x112F0, 0x112F9),
        (0x11450, 0x11459),
        (0x114D0, 0x114D9),
        (0x11650, 0x11659),
        (0x116C0, 0x116C9),
        (0x11730, 0x11739),
        (0x118E0, 0x118E9),
        (0x11950, 0x11959),
        (0x11C50, 0x11C59),
        (0x11D50, 0x11D59),
        (0x11DA0, 0x11DA9),
        (0x11F50, 0x11F59),
        (0x16A60, 0x16A69),
        (0x16AC0, 0x16AC9),
        (0x16B50, 0x16B59),
        (0x1D7CE, 0x1D7FF),
        (0x1E140, 0x1E149),
        (0x1E2F0, 0x1E2F9),
        (0x1E4F0, 0x1E4F9),
        (0x1E950, 0x1E959),
        (0x1FBF0, 0x1FBF9),
    ];

    const UNICODE_16_17_NEW_BLOCKS: [u32; 9] = [
        0x10D40, 0x116D0, 0x116DA, 0x11BF0, 0x11DE0, 0x16130, 0x16D70, 0x1CCF0, 0x1E5F1,
    ];

    #[test]
    fn shared_unicode_15_decimal_digits_and_version_boundaries() {
        for &(lo, hi) in &UNICODE_15_ND_RANGES {
            if lo != 0x30 {
                for cp in lo..=hi {
                    let ch = char::from_u32(cp).expect("valid Unicode scalar");
                    assert_eq!(is_nd_digit(ch), true, "expected shared Nd U+{cp:04X}");
                }
            }
            for cp in lo..=hi {
                let ch = char::from_u32(cp).expect("valid Unicode scalar");
                assert_eq!(
                    py_int16_ok(&ch.to_string()),
                    true,
                    "expected handle digit U+{cp:04X}"
                );
            }
            for cp in [lo - 1, hi + 1] {
                if cp <= 0x10FFFF {
                    let ch = char::from_u32(cp).expect("valid Unicode scalar");
                    assert_eq!(
                        is_nd_digit(ch),
                        false,
                        "expected non-Nd boundary U+{cp:04X}"
                    );
                    assert_eq!(
                        py_int16_ok(&ch.to_string()),
                        false,
                        "expected invalid boundary U+{cp:04X}"
                    );
                }
            }
        }
        for start in UNICODE_16_17_NEW_BLOCKS {
            for cp in start..=start + 9 {
                let ch = char::from_u32(cp).expect("valid Unicode scalar");
                assert_eq!(
                    is_nd_digit(ch),
                    false,
                    "version-only block must remain rejected U+{cp:04X}"
                );
                assert_eq!(
                    py_int16_ok(&ch.to_string()),
                    false,
                    "version-only handle must remain rejected U+{cp:04X}"
                );
            }
            for cp in [start - 1, start + 10] {
                let ch = char::from_u32(cp).expect("valid Unicode scalar");
                assert_eq!(
                    is_nd_digit(ch),
                    false,
                    "version boundary must remain rejected U+{cp:04X}"
                );
                assert_eq!(
                    py_int16_ok(&ch.to_string()),
                    false,
                    "version boundary handle must remain rejected U+{cp:04X}"
                );
            }
        }
    }
}
