//! `ezdxf.lldxf.extendedtags.ExtendedTags` API as an op-script.
//!
//! Case: `{"fn": "xtags_ops", "args": [source, [op, ...]]}` with `source`
//! `{"text": str, "legacy": bool}` or `{"tuples": [[code, value]]}` (or
//! `{"empty": true}` for `ExtendedTags()`). Result: `[per-op results, struct]`;
//! a failing op yields `{"error": <PythonExcName>}` and the script continues,
//! a failing constructor makes the whole case `{"error": name}`.

use crate::tags_api::*;
use crate::util::*;
use dxf_codec::tag::{DxfTag, TagValue};
use dxf_codec::text::{compile_text, write_items, CompiledItem};
use dxf_codec::xtags::{XError, XTags, APP_DATA_MARKER, XDATA_MARKER};
use serde_json::{json, Value};

const VALUE_ERROR: &str = "DXFValueError";
const KEY_ERROR: &str = "DXFKeyError";

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "xtags_ops" => xtags_ops(&a[0], &a[1]),
        _ => return None,
    })
}

fn xerr(e: XError) -> String {
    e.to_string()
}

fn tag(code: i32, value: TagValue) -> CompiledItem {
    CompiledItem::Tag(DxfTag::new(code, value))
}

/// `XTags::get_subclass` takes the exact `pos` semantics of the oracle.
fn subclass_index(x: &XTags, name: &str, pos: usize) -> Result<usize, String> {
    for (i, s) in x.subclasses.iter().enumerate() {
        if i >= pos && s.first().and_then(str_of) == Some(name) {
            return Ok(i);
        }
    }
    fail(KEY_ERROR)
}

fn xdata_index(x: &XTags, appid: &str) -> Result<usize, String> {
    x.xdata.iter().position(|g| g.first().and_then(str_of) == Some(appid)).ok_or_else(|| VALUE_ERROR.to_string())
}

fn appdata_index(x: &XTags, appid: &str) -> Result<usize, String> {
    x.appdata.iter().position(|g| g.first().and_then(str_of) == Some(appid)).ok_or_else(|| VALUE_ERROR.to_string())
}

fn noclass(x: &mut XTags) -> Result<&mut Vec<CompiledItem>, String> {
    x.subclasses.first_mut().ok_or_else(|| "IndexError".to_string())
}

fn flatten_subclasses(x: &mut XTags) {
    if x.subclasses.len() < 2 {
        return;
    }
    let rest: Vec<Vec<CompiledItem>> = x.subclasses.drain(1..).collect();
    for s in rest {
        x.subclasses[0].extend(s.into_iter().skip(1));
    }
}

fn construct(src: &Value) -> Result<XTags, String> {
    if src.get("empty").is_some() {
        return Ok(XTags::empty());
    }
    if let Some(t) = src.get("text") {
        let items = compile_text(text(t)?).map_err(|e| e.to_string())?;
        let mut x = XTags::split(items).map_err(xerr)?;
        if src.get("legacy").and_then(Value::as_bool).unwrap_or(false) {
            flatten_subclasses(&mut x);
            x.embedded = None;
        }
        return Ok(x);
    }
    let items = src["tuples"]
        .as_array()
        .ok_or_else(|| "TypeError".to_string())?
        .iter()
        .map(thaw_pair)
        .collect::<Result<Vec<_>, _>>()?;
    XTags::split(items).map_err(xerr)
}

fn thaw_pair(v: &Value) -> Result<CompiledItem, String> {
    let p = arr(v)?;
    Ok(tag(int(&p[0])? as i32, TagValue::from_json(&p[1]).map_err(|e| e.to_string())?))
}

fn apply(x: &mut XTags, op: &[Value]) -> R {
    let name = text(&op[0])?;
    let arg = |i: usize| op.get(i).ok_or_else(|| "IndexError".to_string());
    match name {
        "struct" => Ok(x.to_json()),
        "iter" => Ok(freeze(&x.flatten().map_err(xerr)?)),
        "write" => Ok(Value::from(write_items(&x.flatten().map_err(xerr)?))),
        "noclass" => Ok(freeze(noclass(x)?)),
        "noclass_len" => Ok(json!(noclass(x)?.len())),
        "getitem" => {
            let n = noclass(x)?;
            let i = at(n.len(), int(arg(1)?)?)?;
            Ok(n[i].to_json())
        }
        "noclass_first_value" => {
            let c = int(arg(1)?)?;
            match noclass(x)?.iter().find(|i| code_of(i) as i64 == c) {
                Some(i) => Ok(value_json(i)),
                None => fail(VALUE_ERROR),
            }
        }
        "subclass_count" => Ok(json!(x.subclasses.len())),
        "get_subclass" => {
            let pos = opt_pos(op.get(2))?;
            let i = subclass_index(x, text(arg(1)?)?, pos)?;
            Ok(freeze(&x.subclasses[i]))
        }
        "has_subclass" => {
            let n = text(arg(1)?)?;
            Ok(json!(x.subclasses.iter().any(|s| s.first().and_then(str_of) == Some(n))))
        }
        "set_subclass_empty" => {
            let i = at(x.subclasses.len(), int(arg(1)?)?)?;
            x.subclasses[i] = Vec::new();
            Ok(Value::Null)
        }
        "get_handle" | "dxftype" | "replace_handle" => {
            let n = noclass(x)?;
            match name {
                "dxftype" => Ok(value_json(n.first().ok_or_else(|| "IndexError".to_string())?)),
                "replace_handle" => {
                    replace_handle(n, text(arg(1)?)?);
                    Ok(Value::Null)
                }
                _ => {
                    let first = n.get(1).ok_or_else(|| VALUE_ERROR.to_string())?;
                    let handle = |i: &CompiledItem| matches!(code_of(i), 5 | 105);
                    if handle(first) {
                        return Ok(value_json(first));
                    }
                    n.iter().find(|i| handle(i)).map(value_json).ok_or_else(|| VALUE_ERROR.to_string())
                }
            }
        }
        "has_xdata" => Ok(json!(xdata_index(x, text(arg(1)?)?).is_ok())),
        "get_xdata" => Ok(freeze(&x.xdata[xdata_index(x, text(arg(1)?)?)?])),
        "set_xdata" => {
            let i = xdata_index(x, text(arg(1)?)?)?;
            let new = tuples_to_tags(arg(2)?)?;
            x.xdata[i].truncate(1);
            x.xdata[i].extend(new);
            Ok(Value::Null)
        }
        "new_xdata" => {
            let appid = text(arg(1)?)?;
            let mut g = vec![tag(XDATA_MARKER, TagValue::Str(appid.to_string()))];
            if let Some(t) = op.get(2).filter(|v| !v.is_null()) {
                g.extend(tuples_to_tags(t)?);
            }
            x.xdata.push(g.clone());
            Ok(freeze(&g))
        }
        "xdata_append" => {
            let i = xdata_index(x, text(arg(1)?)?)?;
            x.xdata[i].push(thaw(arg(2)?)?);
            Ok(Value::Null)
        }
        "has_app_data" => Ok(json!(appdata_index(x, text(arg(1)?)?).is_ok())),
        "get_app_data" => Ok(freeze(&x.appdata[appdata_index(x, text(arg(1)?)?)?])),
        "get_app_data_content" => {
            let g = &x.appdata[appdata_index(x, text(arg(1)?)?)?];
            Ok(freeze(&g[1.min(g.len())..g.len().saturating_sub(1).max(1.min(g.len()))]))
        }
        "set_app_data_content" => {
            let i = appdata_index(x, text(arg(1)?)?)?;
            let new = tuples_to_tags(arg(2)?)?;
            let g = &mut x.appdata[i];
            let end = g.len().saturating_sub(1).max(1);
            g.splice(1..end, new);
            Ok(Value::Null)
        }
        "new_app_data" => {
            let appid = text(arg(1)?)?;
            if !appid.starts_with('{') {
                return fail(VALUE_ERROR);
            }
            let mut g = vec![
                tag(APP_DATA_MARKER, TagValue::Str(appid.to_string())),
                tag(APP_DATA_MARKER, TagValue::Str("}".to_string())),
            ];
            if let Some(t) = op.get(2).filter(|v| !v.is_null()) {
                let new = tuples_to_tags(t)?;
                g.splice(1..1, new);
            }
            let sub = match op.get(3).filter(|v| !v.is_null()) {
                None => {
                    if x.subclasses.is_empty() {
                        return fail("IndexError");
                    }
                    0
                }
                Some(n) => subclass_index(x, text(n)?, 1)?,
            };
            let pos = x.appdata.len();
            x.subclasses[sub].push(tag(APP_DATA_MARKER, TagValue::Int(pos as i64)));
            x.appdata.push(g.clone());
            Ok(freeze(&g))
        }
        "clone" => Ok(x.clone().to_json()),
        _ => panic!("unknown xtags op {name}"),
    }
}

fn opt_pos(v: Option<&Value>) -> Result<usize, String> {
    match v {
        None | Some(Value::Null) => Ok(0),
        Some(x) => Ok(int(x)?.max(0) as usize),
    }
}

fn xtags_ops(src: &Value, ops: &Value) -> R {
    let mut x = construct(src)?;
    let results: Vec<Value> = arr(ops)?
        .iter()
        .map(|op| match arr(op).and_then(|o| apply(&mut x, o)) {
            Ok(v) => v,
            Err(e) => json!({"error": e}),
        })
        .collect();
    Ok(json!([results, x.to_json()]))
}
