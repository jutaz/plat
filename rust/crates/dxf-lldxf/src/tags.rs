//! `lldxf.types` (DXFVertex, render_tag), `HeaderVar`, `tools.set_flag_state`,
//! `lldxf.tags` multi tags text and `lldxf.tagger.json_tag_loader`.

use crate::util::*;
use dxf_codec::pynum::py_float_repr;
use dxf_codec::tag::{cast_tag_value, code_kind, is_binary_data, is_point_code, CodeKind, DxfVertex, TagValue};
use serde_json::{json, Value};

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "vertex" => vertex(&a[0], &a[1]),
        "header_var" => header_var(&a[0], &a[1]),
        "render_tag" => render_tag(&a[0], &a[1], &a[2]),
        "tag_type_sweep" => tag_type_sweep(&a[0], &a[1]),
        "set_flag_state" => set_flag_state(&a[0], &a[1], &a[2]),
        "text_to_multi_tags" => text_to_multi_tags(&a[0], &a[1], &a[2], &a[3]).map(|t| pairs_json(&t)),
        "multi_roundtrip" => multi_roundtrip(&a[0], &a[1], &a[2], &a[3]),
        "multi_tags_to_text" => multi_tags_to_text(&a[0], &a[1]).map(Value::from),
        "json_tag_loader" => json_tag_loader(&a[0], &a[1]),
        _ => return None,
    })
}

fn pairs_json(tags: &[(i64, String)]) -> Value {
    Value::Array(tags.iter().map(|(c, s)| pair(*c, Value::from(s.as_str()))).collect())
}

fn coords(v: &Value) -> Result<Vec<f64>, String> {
    arr(v)?.iter().map(num).collect()
}

fn vertex(code: &Value, value: &Value) -> R {
    let code = int(code)?;
    let coords = coords(value)?;
    let v = DxfVertex::new(code as i32, coords.clone());
    let tags: Vec<Value> = v.dxftags().iter().map(|t| pair(t.code as i64, t.value.to_json())).collect();
    Ok(json!([coords, tags, v.dxfstr()]))
}

fn header_var(code: &Value, value: &Value) -> R {
    let c = int(code)?;
    let ispoint = c == 10;
    let mut s = String::new();
    if ispoint {
        for (i, coord) in arr(value)?.iter().enumerate() {
            s.push_str(&strtag(c + 10 * i as i64, &pystr(coord)));
        }
    } else {
        s = strtag(c, &pystr(value));
    }
    Ok(json!([c, value, ispoint, s]))
}

const GROUP_MARKERS: [i64; 5] = [0, 100, 101, 102, 1001];

fn tag_type_name(code: i64) -> &'static str {
    let kind = code_kind(code as i32);
    match kind {
        CodeKind::Double => "float",
        CodeKind::Str => "str",
        _ => "int",
    }
}

fn tag_type_str(code: i64) -> &'static str {
    if GROUP_MARKERS.contains(&code) {
        "<ctrl>"
    } else if code == 5 || code == 105 {
        "<handle>"
    } else if (320..370).contains(&code) || (390..400).contains(&code) || matches!(code, 480 | 481 | 1005) {
        "<ref>"
    } else if is_point_code(code as i32) {
        "<point>"
    } else if is_binary_data(code as i32) {
        "<bin>"
    } else {
        match tag_type_name(code) {
            "float" => "<float>",
            "int" => "<int>",
            _ => "<str>",
        }
    }
}

fn tag_type_sweep(lo: &Value, hi: &Value) -> R {
    let (lo, hi) = (int(lo)?, int(hi)?);
    Ok(Value::Array((lo..hi).map(|c| json!([tag_type_str(c), tag_type_name(c)])).collect()))
}

/// `str(tuple_of_floats)`.
fn tuple_repr(coords: &[f64]) -> String {
    let parts: Vec<String> = coords.iter().map(|x| py_float_repr(*x)).collect();
    match parts.len() {
        1 => format!("({},)", parts[0]),
        _ => format!("({})", parts.join(", ")),
    }
}

fn render_tag(code: &Value, value: &Value, col: &Value) -> R {
    let c = int(code)?;
    let col = int(col)?;
    // dxftag(code, value) runs first and may raise.
    let rendered = if is_binary_data(c as i32) {
        pystr(value)
    } else if is_point_code(c as i32) {
        tuple_repr(&coords(value)?)
    } else if value.is_null() && code_kind(c as i32) == CodeKind::Str {
        "None".to_string()
    } else {
        match cast_tag_value(c as i32, value).map_err(|e| e.to_string())? {
            TagValue::Str(s) => s,
            other => other.as_dxf_string(),
        }
    };
    match col {
        0 => Ok(Value::from(c.to_string())),
        1 => Ok(Value::from(tag_type_str(c))),
        2 => Ok(Value::from(rendered)),
        _ => fail("IndexError"),
    }
}

fn set_flag_state(flags: &Value, flag: &Value, state: &Value) -> R {
    let (flags, flag) = (int(flags)?, int(flag)?);
    let on = state.as_bool().ok_or_else(|| "TypeError".to_string())?;
    Ok(Value::from(if on { flags | flag } else { flags & !flag }))
}

fn text_to_multi_tags(src: &Value, code: &Value, size: &Value, le: &Value) -> Result<Vec<(i64, String)>, String> {
    let text = self::text(src)?.replace('\n', self::text(le)?);
    let (code, size) = (int(code)?, int(size)?);
    if size <= 0 {
        return fail("ValueError");
    }
    let chars: Vec<char> = text.chars().collect();
    Ok(chars.chunks(size as usize).map(|c| (code, c.iter().collect())).collect())
}

fn multi_tags_to_text(parts: &Value, le: &Value) -> Result<String, String> {
    let joined: String = arr(parts)?.iter().map(|p| text(p).map(str::to_string)).collect::<Result<Vec<_>, _>>()?.concat();
    Ok(joined.replace(text(le)?, "\n"))
}

fn multi_roundtrip(t: &Value, code: &Value, size: &Value, le: &Value) -> R {
    let tags = text_to_multi_tags(t, code, size, le)?;
    let joined: String = tags.iter().map(|(_, s)| s.as_str()).collect();
    Ok(json!([pairs_json(&tags), joined.replace(text(le)?, "\n")]))
}

fn json_tag_loader(data: &Value, skip_comments: &Value) -> R {
    let skip = skip_comments.as_bool().unwrap_or(true);
    let mut out = Vec::new();
    for item in arr(data)? {
        let pair_items = arr(item)?;
        if pair_items.len() != 2 {
            return fail("ValueError");
        }
        let (code, value) = (&pair_items[0], &pair_items[1]);
        if !is_int(code) {
            return fail("DXFStructureError");
        }
        let c = int(code)?;
        if let (true, Value::Array(items)) = (is_point_code(c as i32), value) {
            for (i, coord) in items.iter().enumerate() {
                out.push(pair(c + 10 * i as i64, coord.clone()));
            }
            continue;
        }
        if c != 999 || !skip {
            out.push(pair(c, value.clone()));
        }
        if c == 0 && value.as_str() == Some("EOF") {
            break;
        }
    }
    Ok(Value::Array(out))
}
