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
}
