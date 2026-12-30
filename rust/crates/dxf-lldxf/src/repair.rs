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

/// Common non-ASCII decimal digit blocks (Unicode Nd) that `int()` accepts.
pub fn is_nd_digit(c: char) -> bool {
    matches!(c, '\u{660}'..='\u{669}' | '\u{6f0}'..='\u{6f9}' | '\u{966}'..='\u{96f}' | '\u{ff10}'..='\u{ff19}')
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
