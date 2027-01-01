//! Entity structure validation mirroring `entity_structure_validator`
//! (`src/ezdxf/lldxf/validator.py`).
//!
//! A streaming check over flat tags: AppData (102) blocks must open/close
//! and cannot nest, XDATA (1001+) stays at the end with balanced 1002 list
//! markers, and everything after an embedded object passes through.
//! Valid entities come back unchanged; broken ones raise the same named
//! errors as the oracle.

use crate::tag::{py_float_str, TagValue};
use crate::text::CompiledItem;

pub const APP_DATA_MARKER: i32 = 102;
pub const XDATA_MARKER: i32 = 1001;

/// Error with the Python exception type name the oracle would raise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VError {
    AppData,
    XData,
    Index,
}

impl std::fmt::Display for VError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AppData => write!(f, "DXFAppDataError"),
            Self::XData => write!(f, "DXFXDataError"),
            Self::Index => write!(f, "IndexError"),
        }
    }
}

impl std::error::Error for VError {}

fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

/// Mirrors `cast(str, tag.value)`, which never fails.
fn str_of(item: &CompiledItem) -> String {
    let value = match item {
        CompiledItem::Tag(t) => &t.value,
        // Vertices and binary tags never carry codes 5/102/1001/1002,
        // but stay total: render something harmless.
        CompiledItem::Vertex(_) => return String::new(),
        CompiledItem::Binary(b) => return b.to_hex_string(),
    };
    match value {
        TagValue::Str(s) => s.clone(),
        TagValue::Int(n) => n.to_string(),
        TagValue::Float(x) => py_float_str(*x),
    }
}

fn is_embedded_object_marker(item: &CompiledItem) -> bool {
    code_of(item) == 101 && str_of(item) == "Embedded Object"
}

/// Mirrors `entity_structure_validator(tags)`.
pub fn validate_entity(items: Vec<CompiledItem>) -> Result<Vec<CompiledItem>, VError> {
    let first = items.first().ok_or(VError::Index)?;
    let dxftype = str_of(first);
    let is_xrecord = dxftype == "XRECORD";
    let mut handle = "???".to_string();
    let mut app_data = false;
    let mut xdata = false;
    let mut xdata_list_level: i32 = 0;
    let mut app_data_closing = "}".to_string();
    let mut embedded_object = false;
    let mut out = Vec::with_capacity(items.len());

    for tag in &items {
        let code = code_of(tag);
        if code == 5 && handle == "???" {
            handle = str_of(tag);
        }

        if is_embedded_object_marker(tag) {
            embedded_object = true;
        }

        if embedded_object {
            // No further validation past an embedded object.
            out.push(tag.clone());
            continue;
        }

        if xdata {
            if code < 1000 {
                return Err(VError::XData);
            }
            if code == 1002 {
                match str_of(tag).as_str() {
                    "{" => xdata_list_level += 1,
                    "}" => {
                        xdata_list_level -= 1;
                        if xdata_list_level < 0 {
                            return Err(VError::XData);
                        }
                    }
                    _ => return Err(VError::XData),
                }
            }
        }

        if code == APP_DATA_MARKER && !is_xrecord {
            // Control tags (102, ...) are ignored inside XRECORD entities.
            let value = str_of(tag);
            if value.starts_with('{') {
                if app_data {
                    return Err(VError::AppData);
                }
                app_data = true;
                // 'APPID}' is also a valid closing tag.
                app_data_closing = format!("{}}}", &value[1..]);
            } else if value == "}" || value == app_data_closing {
                if !app_data {
                    return Err(VError::AppData);
                }
                app_data = false;
                app_data_closing = "}".to_string();
            } else {
                return Err(VError::AppData);
            }
        }

        // The XDATA section starts with (1001, APPID) and stays at the end.
        if code == XDATA_MARKER && !xdata {
            xdata = true;
            if app_data {
                return Err(VError::AppData);
            }
        }
        out.push(tag.clone());
    }

    if app_data {
        return Err(VError::AppData);
    }
    if xdata {
        if xdata_list_level < 0 {
            return Err(VError::XData);
        } else if xdata_list_level > 0 {
            return Err(VError::XData);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::compile_text;

    fn check(text: &str) -> Result<Vec<CompiledItem>, VError> {
        validate_entity(compile_text(text).unwrap())
    }

    const VALID: &str = "0\nLINE\n102\n{APP\n40\n1\n102\n}\n1001\nTEST\n1000\nSTRING\n";

    #[test]
    fn valid_entity_passes_through() {
        let out = check(VALID).unwrap();
        assert_eq!(out.len(), 6);
    }

    #[test]
    fn missing_close_is_app_data_error() {
        assert_eq!(
            check("0\nLINE\n102\n{APP\n40\n1\n1001\nTEST\n1000\nSTRING\n"),
            Err(VError::AppData)
        );
    }

    #[test]
    fn stray_close_is_app_data_error() {
        assert_eq!(check("0\nLINE\n102\n}\n"), Err(VError::AppData));
    }

    #[test]
    fn nested_app_data_is_app_data_error() {
        assert_eq!(check("0\nLINE\n102\n{A\n102\n{B\n102\n}\n102\n}\n"), Err(VError::AppData));
    }

    #[test]
    fn xrecord_ignores_102_control_tags() {
        let out = check("0\nXRECORD\n102\n{\n1\nx\n102\n}\n").unwrap();
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn low_code_in_xdata_is_xdata_error() {
        assert_eq!(
            check("0\nLINE\n1001\nTEST\n1\nNOPE\n"),
            Err(VError::XData)
        );
    }

    #[test]
    fn unbalanced_lists_are_xdata_errors() {
        assert_eq!(check("0\nLINE\n1001\nT\n1002\n{\n"), Err(VError::XData));
        assert_eq!(check("0\nLINE\n1001\nT\n1002\n}\n"), Err(VError::XData));
    }

    #[test]
    fn layer_color_index_validation_and_fix() {
        use serde_json::json;
        assert_eq!(is_valid_layer_color_index(&json!(7)), Ok(true));
        assert_eq!(is_valid_layer_color_index(&json!(-7)), Ok(true));
        assert_eq!(is_valid_layer_color_index(&json!(0)), Ok(false));
        assert_eq!(is_valid_layer_color_index(&json!(256)), Ok(false));
        assert_eq!(is_valid_layer_color_index(&json!("7")), Err(()));
        assert_eq!(fix_layer_color(&json!(7)), json!(7));
        assert_eq!(fix_layer_color(&json!(0)), json!(7));
    }

    #[test]
    fn layer_lineweight_validation_and_fix() {
        use serde_json::json;
        assert_eq!(is_valid_layer_lineweight(&json!(25)), Ok(true));
        assert_eq!(is_valid_layer_lineweight(&json!(-3)), Ok(true));
        assert_eq!(is_valid_layer_lineweight(&json!(-1)), Ok(false));
        assert_eq!(is_valid_layer_lineweight(&json!(-2)), Ok(false));
        assert_eq!(is_valid_layer_lineweight(&json!("25")), Err(()));
        assert_eq!(fix_layer_lineweight(&json!(-1)), json!(-3));
        assert_eq!(fix_layer_lineweight(&json!(-2)), json!(-3));
        assert_eq!(fix_layer_lineweight(&json!(26)), json!(30));
    }

    #[test]
    fn vport_name_validation() {
        use serde_json::json;
        assert_eq!(is_valid_vport_name(&json!("*Active")), Ok(true));
        assert_eq!(is_valid_vport_name(&json!("*ACTIVE")), Ok(true));
        assert_eq!(is_valid_vport_name(&json!("*Model")), Ok(false));
        assert_eq!(is_valid_vport_name(&json!("Plan")), Ok(true));
        assert_eq!(is_valid_vport_name(&json!("a<b")), Ok(false));
        assert_eq!(is_valid_vport_name(&json!(7)), Err(()));
    }
}

// --- scalar attribute validators (mirrors lldxf/validator.py) ---
//
// Each returns Ok(bool) like the Python predicate, or Err(()) where Python
// would raise TypeError on an incomparable type. Validators that only use
// `in`/`==` are total and never fail.

use serde_json::Value;

pub const TRANSPARENCY_BYBLOCK: i64 = 0x01000000;

/// Mirrors `INVALID_LAYER_NAME_CHARACTERS = set(INVALID_NAME_CHARACTERS)`.
pub const INVALID_NAME_CHARACTERS: &str = "<>/\\\":;?*=`";

pub const VALID_DXF_LINEWEIGHTS: &[i64] = &[
    0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106,
    120, 140, 158, 200, 211,
];

fn strip_dxf_encoding(name: &str) -> String {
    // Removes prefixes of special DXF string encodings.
    name.replace("\\U+", "").replace("\\M+", "")
}

pub fn is_valid_table_name(value: &Value) -> Result<bool, ()> {
    match value {
        Value::String(name) => {
            let name = strip_dxf_encoding(name);
            Ok(!name.chars().any(|c| INVALID_NAME_CHARACTERS.contains(c)))
        }
        _ => Err(()),
    }
}

pub fn is_valid_layer_name(value: &Value) -> Result<bool, ()> {
    match value {
        Value::String(name) => {
            // Special Autodesk layers start with an otherwise invalid '*'.
            if name.starts_with('*') && name.len() > 1 {
                return is_valid_table_name(&Value::String(name[1..].to_string()));
            }
            is_valid_table_name(value)
        }
        _ => Err(()),
    }
}

pub fn is_valid_block_name(value: &Value) -> Result<bool, ()> {
    match value {
        Value::String(name) => {
            // Anonymous/anonymous-ref blocks start with an otherwise
            // invalid '*'; strip exactly one like the oracle.
            let inner = name.strip_prefix('*').unwrap_or(name);
            is_valid_table_name(&Value::String(inner.to_string()))
        }
        _ => Err(()),
    }
}

pub fn is_valid_vport_name(value: &Value) -> Result<bool, ()> {
    match value {
        Value::String(name) => {
            // Only "*Active" may start with '*', like the oracle.
            if name.starts_with('*') {
                return Ok(name.to_uppercase() == "*ACTIVE");
            }
            is_valid_table_name(value)
        }
        _ => Err(()),
    }
}

pub fn is_valid_aci_color(value: &Value) -> Result<bool, ()> {
    match value {
        Value::Number(n) => n.as_i64().map(|aci| (0..=257).contains(&aci)).ok_or(()),
        Value::Bool(b) => Ok((0..=257).contains(&(*b as i64))),
        _ => Err(()),
    }
}

pub fn is_integer_bool(value: &Value) -> bool {
    match value {
        Value::Number(n) => n.as_i64().is_some_and(|v| v == 0 || v == 1),
        Value::Bool(_) => true,
        _ => false,
    }
}

pub fn is_valid_lineweight(value: &Value) -> bool {
    match value {
        Value::Number(n) => n
            .as_i64()
            .is_some_and(|w| VALID_DXF_LINEWEIGHTS.contains(&w) || (-3..=-1).contains(&w)),
        Value::Bool(_) => false,
        _ => false,
    }
}

/// Mirrors `fix_lineweight`: nearest valid weight via bisection.
pub fn fix_lineweight(value: &Value) -> Value {
    let w = match value {
        Value::Number(n) => n.as_i64().unwrap_or(0),
        Value::Bool(b) => *b as i64,
        _ => return Value::from(-1),
    };
    if is_valid_lineweight(value) {
        return value.clone();
    }
    if w < -3 {
        return Value::from(-1);
    }
    if w > 211 {
        return Value::from(211);
    }
    let index = VALID_DXF_LINEWEIGHTS.partition_point(|&v| v <= w);
    Value::from(VALID_DXF_LINEWEIGHTS[index.min(VALID_DXF_LINEWEIGHTS.len() - 1)])
}

pub fn is_positive(value: &Value) -> Result<bool, ()> {
    match value {
        Value::Number(n) => n.as_f64().map(|x| x > 0.0).ok_or(()),
        Value::Bool(b) => Ok(*b),
        _ => Err(()),
    }
}

pub fn is_transparency(value: &Value) -> bool {
    let n = match value {
        Value::Number(n) => n.as_i64(),
        Value::Bool(b) => Some(*b as i64),
        _ => return false,
    };
    n.is_some_and(|v| v == TRANSPARENCY_BYBLOCK || v & 0x02000000 != 0)
}

fn math_isclose(a: f64, b: f64) -> bool {
    // Mirrors math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-12).
    // Non-finite values are only close to themselves.
    if !a.is_finite() || !b.is_finite() {
        return a == b;
    }
    let diff = (a - b).abs();
    diff <= (1e-9 * b.abs()).max(1e-9 * a.abs()).max(1e-12)
}

/// Mirrors `is_not_null_vector`: true unless close to the null vector.
pub fn is_not_null_vector(coords: &[f64; 3]) -> bool {
    !(math_isclose(coords[0], 0.0) && math_isclose(coords[1], 0.0) && math_isclose(coords[2], 0.0))
}

/// Mirrors `is_not_zero`: not close to 0.0 with abs_tol=1e-12.
pub fn is_not_zero(value: &Value) -> Result<bool, ()> {
    match value {
        Value::Number(n) => n.as_f64().map(|x| !math_isclose(x, 0.0)).ok_or(()),
        Value::Bool(b) => Ok(*b),
        Value::String(s) => crate::pynum::py_float_parse(s)
            .map(|x| !math_isclose(x, 0.0))
            .ok_or(()),
        _ => Err(()),
    }
}

/// Mirrors `is_greater_zero` / `is_positive`: strictly greater than zero.
/// (TypeError on non-numeric input, like the oracle comparison.)
pub fn is_greater_zero(value: &Value) -> Result<bool, ()> {
    match value {
        Value::Number(n) => n.as_f64().map(|x| x > 0.0).ok_or(()),
        Value::Bool(b) => Ok(*b),
        _ => Err(()),
    }
}

/// Mirrors `is_in_integer_range(start, end)`: start <= v < end.
pub fn is_in_integer_range(value: &Value, start: i64, end: i64) -> Result<bool, ()> {
    match value {
        Value::Number(n) => n.as_i64().map(|v| start <= v && v < end).ok_or(()),
        Value::Bool(b) => Ok(start <= (*b as i64) && (*b as i64) < end),
        _ => Err(()),
    }
}

/// Mirrors `is_one_of(values)`.
pub fn is_one_of(value: &Value, allowed: &[i64]) -> bool {
    match value {
        Value::Number(n) => n.as_i64().is_some_and(|v| allowed.contains(&v)),
        Value::Bool(b) => allowed.contains(&(*b as i64)),
        _ => false,
    }
}

/// Mirrors `is_in_float_range(start, end)`: start <= v <= end.
pub fn is_in_float_range(value: &Value, start: f64, end: f64) -> Result<bool, ()> {
    match value {
        Value::Number(n) => n.as_f64().map(|v| start <= v && v <= end).ok_or(()),
        Value::Bool(b) => {
            let v = if *b { 1.0 } else { 0.0 };
            Ok(start <= v && v <= end)
        }
        _ => Err(()),
    }
}

/// Mirrors `fit_into_float_range(start, end)`: clamps into [start, end].
pub fn fit_into_float_range(value: &Value, start: f64, end: f64) -> Value {
    match value.as_f64() {
        Some(v) => serde_json::json!(v.clamp(start, end)),
        None => value.clone(),
    }
}

/// Mirrors `is_not_negative` (aliased `is_greater_or_equal_zero`).
pub fn is_not_negative(value: &Value) -> Result<bool, ()> {
    match value {
        Value::Number(n) => n.as_f64().map(|v| v >= 0.0).ok_or(()),
        Value::Bool(_) => Ok(true),
        _ => Err(()),
    }
}

/// Mirrors `is_valid_one_line_text`: no line breaks, no trailing caret.
pub fn is_valid_one_line_text(value: &Value) -> Result<bool, ()> {
    match value {
        Value::String(s) => Ok(!s.contains('\n') && !s.contains('\r') && !s.ends_with('^')),
        _ => Err(()),
    }
}

/// Mirrors `fix_one_line_text`.
pub fn fix_one_line_text(value: &Value) -> Value {
    match value {
        Value::String(s) => Value::String(
            s.replace('\n', "").replace('\r', "").trim_end_matches('^').to_string(),
        ),
        _ => value.clone(),
    }
}

/// DXF lineweight sentinels (`src/ezdxf/lldxf/const.py`).
pub const LINEWEIGHT_BYLAYER: i64 = -1;
pub const LINEWEIGHT_BYBLOCK: i64 = -2;
pub const LINEWEIGHT_DEFAULT: i64 = -3;

/// Mirrors `is_valid_layer_color_index` (`src/ezdxf/entities/layer.py`):
/// BYBLOCK/BYLAYER are not valid layer colors, 0 is not valid either.
pub fn is_valid_layer_color_index(value: &Value) -> Result<bool, ()> {
    match value {
        Value::Number(n) => {
            if let Some(aci) = n.as_i64() {
                Ok(-256 < aci && aci < 256 && aci != 0)
            } else {
                Ok(n.as_f64().is_some_and(|aci| -256.0 < aci && aci < 256.0 && aci != 0.0))
            }
        }
        Value::Bool(b) => Ok(if *b { 1 } else { 0 } != 0),
        _ => Err(()),
    }
}

/// Mirrors `fix_layer_color`: invalid colors reset to 7 (white).
pub fn fix_layer_color(value: &Value) -> Value {
    match is_valid_layer_color_index(value) {
        Ok(true) => value.clone(),
        _ => Value::from(7),
    }
}

/// Mirrors `is_valid_layer_lineweight`: a valid lineweight which is
/// neither BYLAYER nor BYBLOCK.
pub fn is_valid_layer_lineweight(value: &Value) -> Result<bool, ()> {
    match value {
        Value::Number(n) => n.as_i64().map(|lw| {
            (VALID_DXF_LINEWEIGHTS.contains(&lw) || (-3..=-1).contains(&lw))
                && lw != LINEWEIGHT_BYLAYER
                && lw != LINEWEIGHT_BYBLOCK
        }).ok_or(()),
        Value::Bool(_) => Ok(false),
        _ => Err(()),
    }
}

/// Mirrors `fix_layer_lineweight`: BYLAYER/BYBLOCK reset to DEFAULT,
/// anything else goes through `fix_lineweight`.
pub fn fix_layer_lineweight(value: &Value) -> Value {
    match value {
        Value::Number(n) if n.as_i64().is_some_and(|lw| {
            lw == LINEWEIGHT_BYLAYER || lw == LINEWEIGHT_BYBLOCK
        }) =>
        {
            Value::from(LINEWEIGHT_DEFAULT)
        }
        _ => fix_lineweight(value),
    }
}
