//! `ezdxf.lldxf.tags.Tags` API (find/update/strip/pop, handles, pointer
//! classes, `collect_consecutive_tags`) as an op-script over a flat tag list.
//!
//! Case: `{"fn": "tags_ops", "args": [source, [op, ...]]}` with `source`
//! `{"text": str}` (internal tag compiler) or `{"tuples": [[code, value]]}`
//! (`Tags.from_tuples`). Result: `[per-op results, final tags]`; a failing op
//! yields `{"error": <PythonExcName>}` and the script continues.

use crate::util::*;
use dxf_codec::tag::{DxfBinaryTag, DxfTag, DxfVertex, TagValue, is_binary_data, is_point_code};
use dxf_codec::text::{compile_text, CompiledItem};
use serde_json::{json, Value};

pub type Items = Vec<CompiledItem>;

const EMBEDDED_OBJ_STR: &str = "Embedded Object";
const VALUE_ERROR: &str = "DXFValueError";
const INDEX_ERROR: &str = "IndexError";

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "tags_ops" => tags_ops(&a[0], &a[1]),
        "dxf_encode" => dxf_encode(&a[0], &a[1]),
        _ => return None,
    })
}

pub fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

pub fn str_of(item: &CompiledItem) -> Option<&str> {
    match item {
        CompiledItem::Tag(DxfTag { value: TagValue::Str(s), .. }) => Some(s),
        _ => None,
    }
}

pub fn value_json(item: &CompiledItem) -> Value {
    match item {
        CompiledItem::Tag(t) => t.value.to_json(),
        CompiledItem::Vertex(v) => json!(v.coords),
        CompiledItem::Binary(b) => Value::from(b.to_hex_string()),
    }
}

pub fn freeze(items: &[CompiledItem]) -> Value {
    Value::Array(items.iter().map(CompiledItem::to_json).collect())
}

/// `types.tuples_to_tags`.
pub fn tuples_to_tags(v: &Value) -> Result<Items, String> {
    let mut out = Vec::new();
    for t in arr(v)? {
        let p = arr(t)?;
        let code = int(&p[0])? as i32;
        let value = &p[1];
        out.push(if is_point_code(code) {
            let coords: Vec<f64> = arr(value)?.iter().map(num).collect::<Result<_, _>>()?;
            CompiledItem::Vertex(DxfVertex::new(code, coords))
        } else if is_binary_data(code) {
            let hex = text(value)?;
            CompiledItem::Binary(DxfBinaryTag::from_hex(code, hex).map_err(|_| "Error".to_string())?)
        } else {
            CompiledItem::Tag(DxfTag::new(code, TagValue::from_json(value).map_err(|e| e.to_string())?))
        });
    }
    Ok(out)
}

/// `Tags.from_tuples`: always plain `DXFTag`.
fn plain_tags(v: &Value) -> Result<Items, String> {
    let mut out = Vec::new();
    for t in arr(v)? {
        let p = arr(t)?;
        let value = TagValue::from_json(&p[1]).map_err(|e| e.to_string())?;
        out.push(CompiledItem::Tag(DxfTag::new(int(&p[0])? as i32, value)));
    }
    Ok(out)
}

/// `[kind, code, value]` triple -> item (no casting, like the `DXFTag` constructor).
pub fn thaw(v: &Value) -> Result<CompiledItem, String> {
    let p = arr(v)?;
    let code = int(&p[1])? as i32;
    Ok(match text(&p[0])? {
        "vertex" => CompiledItem::Vertex(DxfVertex::new(code, arr(&p[2])?.iter().map(num).collect::<Result<_, _>>()?)),
        "binary" => CompiledItem::Binary(DxfBinaryTag::from_hex(code, text(&p[2])?).map_err(|_| "Error".to_string())?),
        _ => CompiledItem::Tag(DxfTag::new(code, TagValue::from_json(&p[2]).map_err(|e| e.to_string())?)),
    })
}

pub fn codes(v: &Value) -> Result<Vec<i64>, String> {
    arr(v)?.iter().map(int).collect()
}

/// Python sequence indexing incl. negative indices.
pub fn at(len: usize, i: i64) -> Result<usize, String> {
    let j = if i < 0 { i + len as i64 } else { i };
    if j < 0 || j >= len as i64 {
        return fail(INDEX_ERROR);
    }
    Ok(j as usize)
}

fn code_in(item: &CompiledItem, codes: &[i64]) -> bool {
    codes.contains(&(code_of(item) as i64))
}

fn is_handle_code(c: i32) -> bool {
    c == 5 || c == 105
}

fn get_handle(t: &Items) -> R {
    let first = t.get(1).ok_or_else(|| VALUE_ERROR.to_string())?;
    if is_handle_code(code_of(first)) {
        return Ok(value_json(first));
    }
    match t.iter().find(|i| is_handle_code(code_of(i))) {
        Some(i) => Ok(value_json(i)),
        None => fail(VALUE_ERROR),
    }
}

pub fn replace_handle(t: &mut Items, new: &str) {
    if let Some(i) = t.iter().position(|i| is_handle_code(code_of(i))) {
        let code = code_of(&t[i]);
        t[i] = CompiledItem::Tag(DxfTag::new(code, TagValue::Str(new.to_string())));
    }
}

fn tag_index(t: &Items, code: i64, start: i64, end: Option<i64>) -> Result<usize, String> {
    tag_index_py(t, code, start, end).and_then(|i| at(t.len(), i))
}

/// The index Python returns (may be negative for a negative start).
fn tag_index_py(t: &Items, code: i64, start: i64, end: Option<i64>) -> Result<i64, String> {
    let end = end.unwrap_or(t.len() as i64);
    let mut index = start;
    while index < end {
        let j = at(t.len(), index)?;
        if code_of(&t[j]) as i64 == code {
            return Ok(index);
        }
        index += 1;
    }
    fail(VALUE_ERROR)
}

pub fn is_soft_pointer(c: i32) -> bool {
    (329 < c && c < 340) || c == 1005
}
pub fn is_hard_pointer(c: i32) -> bool {
    (339 < c && c < 350) || (389 < c && c < 400) || (479 < c && c < 482)
}
pub fn is_soft_owner(c: i32) -> bool {
    349 < c && c < 360
}
pub fn is_hard_owner(c: i32) -> bool {
    359 < c && c < 370
}
pub fn is_translatable_pointer(c: i32) -> bool {
    (330..370).contains(&c) || (390..400).contains(&c) || matches!(c, 480 | 481 | 1005)
}

fn select(t: &Items, f: fn(i32) -> bool) -> Value {
    freeze(&t.iter().filter(|i| f(code_of(i))).cloned().collect::<Vec<_>>())
}

pub fn opt_int(v: Option<&Value>) -> Result<Option<i64>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(x) => int(x).map(Some),
    }
}

fn apply(t: &mut Items, op: &[Value]) -> R {
    let name = text(&op[0])?;
    let arg = |i: usize| op.get(i).ok_or_else(|| "IndexError".to_string());
    match name {
        "len" => Ok(json!(t.len())),
        "dxftype" => Ok(value_json(&t[at(t.len(), 0)?])),
        "get_handle" => get_handle(t),
        "replace_handle" => {
            replace_handle(t, text(arg(1)?)?);
            Ok(Value::Null)
        }
        "has_tag" => Ok(json!(t.iter().any(|i| code_of(i) as i64 == int(&op[1]).unwrap_or(-1)))),
        "get_first_value" | "get_first_value_default" | "get_first_tag" => {
            let c = int(arg(1)?)?;
            match t.iter().find(|i| code_of(i) as i64 == c) {
                Some(i) if name == "get_first_tag" => Ok(i.to_json()),
                Some(i) => Ok(value_json(i)),
                None if name == "get_first_value_default" => Ok(arg(2)?.clone()),
                None => fail(VALUE_ERROR),
            }
        }
        "find_all" => {
            let c = int(arg(1)?)?;
            Ok(freeze(&t.iter().filter(|i| code_of(i) as i64 == c).cloned().collect::<Vec<_>>()))
        }
        "tag_index" => Ok(json!(tag_index_py(t, int(arg(1)?)?, opt_int(op.get(2))?.unwrap_or(0), opt_int(op.get(3))?)?)),
        "update" | "set_first" => {
            let tag = thaw(arg(1)?)?;
            match tag_index(t, code_of(&tag) as i64, 0, None) {
                Ok(i) => t[i] = tag,
                Err(_) if name == "set_first" => t.push(tag),
                Err(e) => return Err(e),
            }
            Ok(Value::Null)
        }
        "remove_tags" => {
            let c = codes(arg(1)?)?;
            t.retain(|i| !code_in(i, &c));
            Ok(Value::Null)
        }
        "remove_tags_except" => {
            let c = codes(arg(1)?)?;
            t.retain(|i| code_in(i, &c));
            Ok(Value::Null)
        }
        "pop_tags" => {
            let c = codes(arg(1)?)?;
            let (popped, rest): (Items, Items) = t.drain(..).partition(|i| code_in(i, &c));
            *t = rest;
            Ok(freeze(&popped))
        }
        "filter" | "strip" => {
            let c = codes(arg(1)?)?;
            Ok(freeze(&t.iter().filter(|i| !code_in(i, &c)).cloned().collect::<Vec<_>>()))
        }
        "collect" => {
            let c = codes(arg(1)?)?;
            let mut index = opt_int(op.get(2))?.unwrap_or(0);
            let end = opt_int(op.get(3))?.unwrap_or(t.len() as i64);
            let mut bag = Vec::new();
            while index < end {
                let item = &t[at(t.len(), index)?];
                if !code_in(item, &c) {
                    break;
                }
                bag.push(item.clone());
                index += 1;
            }
            Ok(freeze(&bag))
        }
        "has_embedded_objects" => Ok(json!(t.iter().any(|i| code_of(i) == 101 && str_of(i) == Some(EMBEDDED_OBJ_STR)))),
        "soft_pointers" => Ok(select(t, is_soft_pointer)),
        "hard_pointers" => Ok(select(t, is_hard_pointer)),
        "soft_owners" => Ok(select(t, is_soft_owner)),
        "hard_owners" => Ok(select(t, is_hard_owner)),
        "translatable_pointers" => Ok(select(t, is_translatable_pointer)),
        "has_translatable_pointers" => Ok(json!(t.iter().any(|i| is_translatable_pointer(code_of(i))))),
        "clone" => Ok(freeze(&t.clone())),
        _ => panic!("unknown tags op {name}"),
    }
}

fn source(v: &Value) -> Result<Items, String> {
    if let Some(t) = v.get("text") {
        return compile_text(text(t)?).map_err(|e| e.to_string());
    }
    plain_tags(&v["tuples"])
}

fn tags_ops(src: &Value, ops: &Value) -> R {
    let mut tags = source(src)?;
    let results: Vec<Value> = arr(ops)?
        .iter()
        .map(|op| match arr(op).and_then(|o| apply(&mut tags, o)) {
            Ok(v) => v,
            Err(e) => json!({"error": e}),
        })
        .collect();
    Ok(json!([results, freeze(&tags)]))
}

fn encodable(c: u32, encoding: &str) -> Result<bool, String> {
    Ok(match encoding {
        "ascii" => c < 0x80,
        "latin1" => c < 0x100,
        "utf8" => !(0xD800..0xE000).contains(&c),
        _ => return fail("LookupError"),
    })
}

/// `encoding.encode(s, encoding)` with the `dxfreplace` handler. The string
/// crosses as a list of code points because lone surrogates are not JSON-safe.
fn dxf_encode(points: &Value, encoding: &Value) -> R {
    let enc = text(encoding)?;
    let cps: Vec<u32> = arr(points)?.iter().map(|v| int(v).map(|i| i as u32)).collect::<Result<_, _>>()?;
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < cps.len() {
        let c = cps[i];
        if encodable(c, enc)? {
            match enc {
                "utf8" => out.extend(char::from_u32(c).expect("scalar").to_string().as_bytes()),
                _ => out.push(c as u8),
            }
            i += 1;
            continue;
        }
        let mut j = i;
        while j < cps.len() && !encodable(cps[j], enc)? {
            j += 1;
        }
        let mut s = String::new();
        let mut escape = false;
        for &x in &cps[i..j] {
            if x <= 0xFF {
                s.push_str(&format!("\\x{x:02x}"));
            } else if (0xDC80..=0xDCFF).contains(&x) {
                escape = true;
                break;
            } else if x <= 0xFFFF {
                s.push_str(&format!("\\U+{x:04x}"));
            } else {
                s.push_str(&format!("\\U+{x:08x}"));
            }
        }
        if escape {
            // surrogateescape handles the whole range or re-raises.
            if !cps[i..j].iter().all(|x| (0xDC80..=0xDCFF).contains(x)) {
                return fail("UnicodeEncodeError");
            }
            out.extend(cps[i..j].iter().map(|x| (x - 0xDC00) as u8));
        } else {
            out.extend(s.as_bytes());
        }
        i = j;
    }
    Ok(json!(out))
}
