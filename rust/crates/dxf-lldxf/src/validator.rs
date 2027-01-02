//! `lldxf.validator` predicates/fixers plus the pure `entities.layer` helpers.
//!
//! Values stay JSON; Python duck typing is mirrored: bool is an int, ordering
//! comparisons raise TypeError for non numbers, `in`/hash checks raise
//! TypeError for lists.

use crate::util::*;
use serde_json::Value;

const INVALID_NAME_CHARACTERS: &str = "<>/\\\":;?*=`";
const LINEWEIGHTS: [i64; 24] = [
    0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211,
];
const TRANSPARENCY_BYBLOCK: i64 = 0x0100_0000;
const TRANSPARENCY_FLAG: i64 = 0x0200_0000;

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "is_valid_table_name" => is_valid_table_name(&a[0]).map(Value::Bool),
        "is_valid_layer_name" => is_valid_layer_name(&a[0]).map(Value::Bool),
        "is_adsk_special_layer" => is_adsk_special_layer(&a[0]).map(Value::Bool),
        "is_valid_block_name" => is_valid_block_name(&a[0]).map(Value::Bool),
        "is_valid_vport_name" => is_valid_vport_name(&a[0]).map(Value::Bool),
        "make_table_key" => match &a[0] {
            Value::String(s) => Ok(Value::from(s.to_lowercase())),
            _ => fail("DXFTypeError"),
        },
        "is_valid_lineweight" => is_valid_lineweight(&a[0]).map(Value::Bool),
        "fix_lineweight" => fix_lineweight(&a[0]),
        "is_valid_aci_color" => cmp(&a[0]).map(|x| Value::Bool((0.0..=257.0).contains(&x))),
        "is_valid_rgb" => Ok(Value::Bool(is_valid_rgb(&a[0]))),
        "is_not_zero" => cmp(&a[0]).map(|x| Value::Bool(if !x.is_finite() { true } else { x.abs() > 1e-12 })),
        "is_not_negative" | "is_greater_or_equal_zero" => cmp(&a[0]).map(|x| Value::Bool(x >= 0.0)),
        "is_positive" | "is_greater_zero" => cmp(&a[0]).map(|x| Value::Bool(x > 0.0)),
        "is_integer_bool" => Ok(Value::Bool(matches!(number(&a[0]), Some(x) if x == 0.0 || x == 1.0))),
        "fix_integer_bool" => Ok(Value::from(truthy(&a[0]) as i64)),
        "is_transparency" => Ok(Value::Bool(is_transparency(&a[0]))),
        "is_handle" => Ok(Value::Bool(a[0].as_str().is_some_and(crate::repair::py_int16_ok))),
        "is_not_null_vector" => is_not_null_vector(&a[0]).map(Value::Bool),
        "is_valid_one_line_text" | "is_valid_attrib_tag" => is_valid_one_line_text(&a[0]).map(Value::Bool),
        "fix_one_line_text" | "fix_attrib_tag" => match &a[0] {
            Value::String(s) => Ok(Value::from(s.replace(['\n', '\r'], "").trim_end_matches('^'))),
            _ => fail("AttributeError"),
        },
        "is_valid_layer_color_index" => layer_color_valid(&a[0]).map(Value::Bool),
        "fix_layer_color" => layer_color_valid(&a[0]).map(|ok| if ok { a[0].clone() } else { Value::from(7) }),
        "is_valid_layer_lineweight" => is_valid_layer_lineweight(&a[0]).map(Value::Bool),
        "fix_layer_lineweight" => match number(&a[0]) {
            Some(x) if x == -1.0 || x == -2.0 => Ok(Value::from(-3)),
            _ => fix_lineweight(&a[0]),
        },
        "is_in_integer_range" => range_check(a, false),
        "is_in_float_range" => range_check(a, true),
        "fit_into_integer_range" => fit_range(a, false),
        "fit_into_float_range" => fit_range(a, true),
        "is_valid_bitmask" => bitmask(a).map(|(mask, v)| Value::Bool(!mask & v == 0)),
        "fix_bitmask" => bitmask(a).map(|(mask, v)| Value::from(mask & v)),
        "is_one_of" => is_one_of(&a[0], &a[1]),
        _ => return None,
    })
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(*b as i64 as f64),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

/// Operand of an ordering comparison.
fn cmp(v: &Value) -> Result<f64, String> {
    number(v).ok_or_else(|| "TypeError".to_string())
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn has_invalid_char(s: &str) -> bool {
    s.chars().any(|c| INVALID_NAME_CHARACTERS.contains(c))
}

fn table_name_str(s: &str) -> bool {
    if s.contains('\\') {
        return !has_invalid_char(&s.replace("\\U+", "").replace("\\M+", ""));
    }
    !has_invalid_char(s)
}

fn is_valid_table_name(v: &Value) -> Result<bool, String> {
    match v {
        Value::String(s) => Ok(table_name_str(s)),
        Value::Array(items) => {
            if items.iter().any(|i| i.as_str() == Some("\\")) {
                return fail("AttributeError");
            }
            let mut ok = true;
            for item in items {
                match item {
                    Value::String(s) => ok &= !has_invalid_char(s) || s.chars().count() != 1,
                    Value::Array(_) | Value::Object(_) => return fail("TypeError"),
                    _ => {}
                }
            }
            Ok(ok)
        }
        _ => fail("TypeError"),
    }
}

fn str_or_attr(v: &Value) -> Result<&str, String> {
    v.as_str().ok_or_else(|| "AttributeError".to_string())
}

fn strip_first(s: &str) -> &str {
    s.chars().next().map_or(s, |c| &s[c.len_utf8()..])
}

fn is_adsk_special_layer(v: &Value) -> Result<bool, String> {
    let s = str_or_attr(v)?;
    if s.starts_with('*') && s.chars().count() > 1 {
        return Ok(table_name_str(strip_first(s)));
    }
    Ok(false)
}

fn is_valid_layer_name(v: &Value) -> Result<bool, String> {
    if is_adsk_special_layer(v)? {
        return Ok(true);
    }
    is_valid_table_name(v)
}

fn is_valid_block_name(v: &Value) -> Result<bool, String> {
    let s = str_or_attr(v)?;
    Ok(table_name_str(if s.starts_with('*') { strip_first(s) } else { s }))
}

fn is_valid_vport_name(v: &Value) -> Result<bool, String> {
    let s = str_or_attr(v)?;
    if s.starts_with('*') {
        return Ok(s.to_uppercase() == "*ACTIVE");
    }
    Ok(table_name_str(s))
}

fn lineweight_in_set(x: f64) -> bool {
    x.fract() == 0.0 && (x == -3.0 || x == -2.0 || x == -1.0 || LINEWEIGHTS.iter().any(|w| *w as f64 == x))
}

fn is_valid_lineweight(v: &Value) -> Result<bool, String> {
    match v {
        Value::Array(_) | Value::Object(_) => fail("TypeError"),
        _ => Ok(number(v).is_some_and(lineweight_in_set)),
    }
}

fn fix_lineweight(v: &Value) -> R {
    if is_valid_lineweight(v)? {
        return Ok(v.clone());
    }
    let x = cmp(v)?;
    if x < -3.0 {
        return Ok(Value::from(-1));
    }
    if x > 211.0 {
        return Ok(Value::from(211));
    }
    let index = LINEWEIGHTS.partition_point(|w| (*w as f64) <= x);
    Ok(Value::from(LINEWEIGHTS[index]))
}

fn is_valid_rgb(v: &Value) -> bool {
    let Value::Array(items) = v else {
        return false;
    };
    items.len() == 3
        && items.iter().all(|i| match i {
            Value::Bool(_) => true,
            Value::Number(n) => n.as_i64().is_some_and(|x| (0..=255).contains(&x)),
            _ => false,
        })
}

fn is_transparency(v: &Value) -> bool {
    match v {
        Value::Number(n) => match n.as_i64() {
            Some(x) => x == TRANSPARENCY_BYBLOCK || x & TRANSPARENCY_FLAG != 0,
            None => false,
        },
        _ => false,
    }
}

fn is_not_null_vector(v: &Value) -> Result<bool, String> {
    let items = arr(v)?;
    if items.len() < 2 || items.len() > 3 {
        return fail("ValueError");
    }
    let mut close = true;
    for item in items {
        close &= cmp(item)?.abs() <= 1e-12;
    }
    Ok(!close)
}

fn is_valid_one_line_text(v: &Value) -> Result<bool, String> {
    match v {
        Value::String(s) => Ok(!s.contains(['\n', '\r']) && !s.ends_with('^')),
        Value::Array(items) => {
            if items.iter().any(|i| matches!(i.as_str(), Some("\n") | Some("\r"))) {
                return Ok(false);
            }
            fail("AttributeError")
        }
        _ => fail("TypeError"),
    }
}

fn layer_color_valid(v: &Value) -> Result<bool, String> {
    let x = cmp(v)?;
    Ok(-256.0 < x && x < 256.0 && x != 0.0)
}

fn is_valid_layer_lineweight(v: &Value) -> Result<bool, String> {
    if !is_valid_lineweight(v)? {
        return Ok(false);
    }
    Ok(!matches!(number(v), Some(x) if x == -1.0 || x == -2.0))
}

fn range_check(a: &[Value], inclusive_end: bool) -> R {
    let (s, e, v) = (cmp(&a[0])?, cmp(&a[1])?, cmp(&a[2])?);
    Ok(Value::Bool(s <= v && if inclusive_end { v <= e } else { v < e }))
}

/// `min(max(v, start), end)`; each builtin returns the first of equal operands.
fn fit_range(a: &[Value], float_range: bool) -> R {
    let (start, end, v) = (&a[0], &a[1], &a[2]);
    let (s, e, x) = (cmp(start)?, cmp(end)?, cmp(v)?);
    let lower = if s > x { start } else { v };
    let lower_x = s.max(x);
    if float_range {
        return Ok(if e < lower_x { end.clone() } else { lower.clone() });
    }
    let upper = e - 1.0;
    Ok(if upper < lower_x {
        Value::from(end.as_i64().unwrap_or_default() - 1)
    } else {
        lower.clone()
    })
}

fn bitmask(a: &[Value]) -> Result<(i64, i64), String> {
    Ok((int(&a[0])?, int(&a[1])?))
}

fn is_one_of(values: &Value, v: &Value) -> R {
    if matches!(v, Value::Array(_) | Value::Object(_)) {
        return fail("TypeError");
    }
    let found = arr(values)?.iter().any(|item| match (number(item), number(v)) {
        (Some(x), Some(y)) => x == y,
        (None, None) => item == v,
        _ => false,
    });
    Ok(Value::Bool(found))
}
