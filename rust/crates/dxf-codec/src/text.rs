//! ASCII DXF text reading/writing mirroring `internal_tag_compiler`
//! (`src/ezdxf/lldxf/tagger.py`) and `TagWriter.write_tags`
//! (`src/ezdxf/lldxf/tagwriter.py`).
//!
//! Only the well-formed internal path is covered: point groups merge
//! `(code, code+10[, code+20])` into a vertex, binary groups decode hex,
//! everything else casts through the group-code type table.

use crate::tag::{cast_tag_value, is_binary_data, is_point_code};
use crate::tag::{DxfBinaryTag, DxfTag, DxfVertex, HexError, TagError, TagValue};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub enum CompiledItem {
    Tag(DxfTag),
    Vertex(DxfVertex),
    Binary(DxfBinaryTag),
}

/// Error with the Python exception type name the oracle would raise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileError {
    ValueError,
    IndexError,
    Hex,
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // binascii.Error is named "Error" despite subclassing ValueError.
            Self::Hex => write!(f, "Error"),
            Self::ValueError => write!(f, "ValueError"),
            Self::IndexError => write!(f, "IndexError"),
        }
    }
}

impl std::error::Error for CompileError {}

impl From<HexError> for CompileError {
    fn from(_: HexError) -> Self {
        Self::Hex
    }
}

impl From<TagError> for CompileError {
    fn from(e: TagError) -> Self {
        match e {
            TagError::ValueError => Self::ValueError,
            TagError::TypeError => Self::ValueError,
            TagError::IndexError => Self::IndexError,
        }
    }
}

/// A collected tag batch mirroring `TagCollector.tags`: vertices stay
/// packed as single items (no component expansion — that happens in
/// `TagWriter.write_tags` for text output, not in the collector).
#[derive(Debug, Clone, Default)]
pub struct TagCollector {
    pub tags: Vec<CompiledItem>,
}

impl TagCollector {
    pub fn new() -> Self {
        Self { tags: Vec::new() }
    }

    /// Mirrors `TagCollector.write_tag`: plain tags append as-is.
    pub fn write_item(&mut self, item: CompiledItem) {
        self.tags.push(item);
    }

    /// Mirrors `TagCollector.write_tag2(code, value)`: casts and appends.
    pub fn write_tag2(&mut self, code: i32, value: serde_json::Value) {
        use crate::tag::{cast_tag_value, TagValue};
        let raw = match &value {
            serde_json::Value::String(s) => serde_json::Value::String(s.clone()),
            v => v.clone(),
        };
        match cast_tag_value(code, &raw) {
            Ok(v) => self.tags.push(CompiledItem::Tag(crate::tag::DxfTag::new(code, v))),
            Err(_) => self.tags.push(CompiledItem::Tag(crate::tag::DxfTag::new(
                code,
                TagValue::Str(value.to_string()),
            ))),
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::Value::Array(self.tags.iter().map(|t| t.to_json()).collect())
    }
}

impl CompiledItem {
    pub fn to_json(&self) -> Value {
        match self {
            Self::Tag(t) => json!(["tag", t.code, t.value.to_json()]),
            Self::Vertex(v) => json!(["vertex", v.code, v.coords]),
            Self::Binary(b) => json!(["binary", b.code, b.to_hex_string()]),
        }
    }

    pub fn dxfstr(&self) -> String {
        match self {
            Self::Tag(t) => t.dxfstr(),
            Self::Vertex(v) => v.dxfstr(),
            Self::Binary(b) => b.dxfstr(),
        }
    }
}

/// Mirrors `internal_tag_compiler(s)`.
pub fn compile_text(s: &str) -> Result<Vec<CompiledItem>, CompileError> {
    let (items, error) = compile_text_partial(s);
    match error {
        Some(e) => Err(e),
        None => Ok(items),
    }
}

/// `internal_tag_compiler(s)` as a generator: every item produced before the
/// failing one, plus the error the generator raises when it reaches it.
pub fn compile_text_partial(s: &str) -> (Vec<CompiledItem>, Option<CompileError>) {
    let mut items = Vec::new();
    let error = compile_into(s, &mut items).err();
    (items, error)
}

fn compile_into(s: &str, items: &mut Vec<CompiledItem>) -> Result<(), CompileError> {
    // split() creates an extra item if s ends with '\n', drop it like Python.
    let mut lines: Vec<&str> = s.split('\n').collect();
    if s.ends_with('\n') {
        lines.pop();
    }
    let mut pos = 0;
    while pos < lines.len() {
        // int() tolerates surrounding whitespace, trim() mirrors that.
        let code: i32 = lines[pos].trim().parse().map_err(|_| CompileError::ValueError)?;
        let value = *lines.get(pos + 1).ok_or(CompileError::IndexError)?;
        pos += 2;
        if is_point_code(code) {
            // y-axis is mandatory, the compiler relies on well-formed input.
            let y = *lines.get(pos + 1).ok_or(CompileError::IndexError)?;
            pos += 2;
            let (z_code, z) = if pos < lines.len() {
                let zc: i32 = lines[pos].trim().parse().map_err(|_| CompileError::ValueError)?;
                let z = *lines.get(pos + 1).ok_or(CompileError::IndexError)?;
                (zc, z)
            } else {
                (-1, "")
            };
            let parse = |text: &str| {
                text.trim().parse::<f64>().map_err(|_| CompileError::ValueError)
            };
            if z_code == code + 20 {
                pos += 2;
                items.push(CompiledItem::Vertex(DxfVertex::new(
                    code,
                    vec![parse(value)?, parse(y)?, parse(z)?],
                )));
            } else {
                items.push(CompiledItem::Vertex(DxfVertex::new(code, vec![parse(value)?, parse(y)?])));
            }
        } else if is_binary_data(code) {
            items.push(CompiledItem::Binary(DxfBinaryTag::from_hex(code, value)?));
        } else {
            let raw = Value::String(value.to_string());
            let cast = cast_tag_value(code, &raw)?;
            items.push(CompiledItem::Tag(DxfTag::new(code, cast)));
        }
    }
    Ok(())
}

/// Mirrors `TagWriter.write_tags(tags)`.
pub fn write_items(items: &[CompiledItem]) -> String {
    items.iter().map(|item| item.dxfstr()).collect()
}

/// Builds items from `[kind, code, value]` triples for the write direction.
pub fn items_from_json(items: &Value) -> Result<Vec<CompiledItem>, CompileError> {
    let mut out = Vec::new();
    let list = items.as_array().ok_or(CompileError::ValueError)?;
    for item in list {
        let triple = item.as_array().ok_or(CompileError::ValueError)?;
        let kind = triple.first().and_then(|v| v.as_str()).ok_or(CompileError::ValueError)?;
        let code = triple.get(1).and_then(|v| v.as_i64()).ok_or(CompileError::ValueError)? as i32;
        let value = triple.get(2).ok_or(CompileError::ValueError)?;
        match kind {
            "tag" => out.push(CompiledItem::Tag(DxfTag::new(
                code,
                TagValue::from_json(value)?,
            ))),
            "vertex" => {
                let coords: Vec<f64> = value
                    .as_array()
                    .ok_or(CompileError::ValueError)?
                    .iter()
                    .map(|x| x.as_f64().ok_or(CompileError::ValueError))
                    .collect::<Result<_, _>>()?;
                out.push(CompiledItem::Vertex(DxfVertex::new(code, coords)));
            }
            "binary" => {
                let hex = value.as_str().ok_or(CompileError::ValueError)?;
                out.push(CompiledItem::Binary(DxfBinaryTag::from_hex(code, hex)?));
            }
            _ => return Err(CompileError::ValueError),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECTION: &str = "  0\nSECTION\n  2\nHEADER\n  9\n$ACADVER\n  1\nAC1018\n  0\nENDSEC\n  0\nEOF\n";

    #[test]
    fn compiles_section() {
        let items = compile_text(SECTION).unwrap();
        assert_eq!(items.len(), 6);
        assert_eq!(items[0].to_json(), json!(["tag", 0, "SECTION"]));
        assert_eq!(items[3].to_json(), json!(["tag", 1, "AC1018"]));
    }

    #[test]
    fn keeps_comments() {
        let items = compile_text("999\nComment0\n  0\nEOF\n").unwrap();
        assert_eq!(items[0].to_json(), json!(["tag", 999, "Comment0"]));
    }

    #[test]
    fn merges_3d_vertex() {
        let items = compile_text(" 10\n1.0\n 20\n2.0\n 30\n3.0\n  0\nEOF\n").unwrap();
        assert_eq!(items[0].to_json(), json!(["vertex", 10, [1.0, 2.0, 3.0]]));
    }

    #[test]
    fn merges_2d_vertex_at_end() {
        let items = compile_text(" 10\n4.5\n 20\n5.5\n  0\nEOF\n").unwrap();
        assert_eq!(items[0].to_json(), json!(["vertex", 10, [4.5, 5.5]]));
    }

    #[test]
    fn roundtrip_is_identity() {
        let items = compile_text(SECTION).unwrap();
        assert_eq!(write_items(&items), SECTION);
    }

    #[test]
    fn bad_group_code_is_value_error() {
        assert_eq!(compile_text("abc\nx\n"), Err(CompileError::ValueError));
    }
}
