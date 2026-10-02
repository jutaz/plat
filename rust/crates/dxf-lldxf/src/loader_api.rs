//! Low-level tag loading API (upstream test_042 / test_003 / test_053):
//! `strtag`, `internal_tag_compiler`, `ascii_tags_loader` (+ `tag_compiler`),
//! `is_embedded_object_marker`, `DXFBinaryTag` and `binary_data_to_dxf_tags`.
//! Results are `[kind, code, value]` triples; errors `{"error": name}`.

use crate::tags_api::{freeze, thaw};
use crate::util::*;
use dxf_codec::tag::{DxfBinaryTag, DxfTag, TagValue};
use dxf_codec::tagger::{AsciiLoader, TagCompiler};
use dxf_codec::text::{compile_text, CompiledItem};
use serde_json::{json, Value};

const EMBEDDED_OBJ_MARKER: i32 = 101;
const EMBEDDED_OBJ_STR: &str = "Embedded Object";
const LENGTH_GROUP_CODE: i32 = 160;
const VALUE_GROUP_CODE: i32 = 310;

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "strtag" => strtag_fn(&a[0], &a[1]),
        "internal_compile" => internal_compile(&a[0]),
        "ascii_load" => ascii_load(&a[0], &a[1]),
        "external_compile" => external_compile(&a[0]),
        "is_embedded_object_marker" => thaw(&a[0]).map(|t| Value::Bool(is_marker(&t))),
        "binary_tag" => binary_tag(&a[0], &a[1]),
        "binary_data_to_tags" => binary_data_to_tags(&a[0], &a[1]),
        _ => return None,
    })
}

fn is_marker(item: &CompiledItem) -> bool {
    matches!(item, CompiledItem::Tag(DxfTag { code: EMBEDDED_OBJ_MARKER, value: TagValue::Str(s) }) if s == EMBEDDED_OBJ_STR)
}

/// `strtag((code, value))` == `"%3d\n%s\n" % (code, value)`.
fn strtag_fn(code: &Value, value: &Value) -> R {
    Ok(Value::from(strtag(int(code)?, &pystr(value))))
}

fn internal_compile(text_arg: &Value) -> R {
    let items = compile_text(text(text_arg)?).map_err(|e| e.to_string())?;
    Ok(freeze(&items))
}

fn ascii_load(text_arg: &Value, skip_comments: &Value) -> R {
    let skip = skip_comments.as_bool().unwrap_or(true);
    let mut out = Vec::new();
    for item in AsciiLoader::new(text(text_arg)?, skip) {
        let tag = item.map_err(|e| e.to_string())?;
        let value = match tag.value {
            dxf_codec::tagger::Raw::Str(s) => Value::from(s),
            _ => return fail("TypeError"),
        };
        out.push(pair(tag.code as i64, value));
    }
    Ok(Value::Array(out))
}

fn external_compile(text_arg: &Value) -> R {
    let mut out = Vec::new();
    for item in TagCompiler::new(AsciiLoader::new(text(text_arg)?, true)) {
        out.push(item.map_err(|e| e.to_string())?);
    }
    Ok(freeze(&out))
}

/// `DXFBinaryTag.from_string` -> `[tostring, dxfstr, len(value), tag[1] hex]`.
fn binary_tag(code: &Value, hex: &Value) -> R {
    let tag = DxfBinaryTag::from_hex(int(code)? as i32, text(hex)?).map_err(|_| "Error".to_string())?;
    Ok(json!([tag.to_hex_string(), tag.dxfstr(), tag.data.len(), tag.to_hex_string()]))
}

/// `binary_data_to_dxf_tags(data, value_size=...)`; bytes cross as hex.
fn binary_data_to_tags(hex: &Value, value_size: &Value) -> R {
    let size = int(value_size)?;
    if size < 1 {
        return fail("ValueError");
    }
    let data = DxfBinaryTag::from_hex(VALUE_GROUP_CODE, text(hex)?).map_err(|_| "Error".to_string())?.data;
    let mut out = vec![pair(LENGTH_GROUP_CODE as i64, json!(data.len()))];
    for chunk in data.chunks(size as usize) {
        let tag = DxfBinaryTag { code: VALUE_GROUP_CODE, data: chunk.to_vec() };
        out.push(pair(VALUE_GROUP_CODE as i64, Value::from(tag.to_hex_string())));
    }
    Ok(Value::Array(out))
}
