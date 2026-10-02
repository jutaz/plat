//! `ezdxf.lldxf.tagwriter.TagWriter` / `TagCollector` low-level interface
//! (`write_tag`, `write_tag2`, `write_str`, `write_vertex`, `write_tags`)
//! as an op-script (upstream test_052).
//!
//! Case: `{"fn": "tagwriter_ops", "args": [kind, [op, ...]]}` with `kind`
//! `"text"` (`TagWriter(StringIO())`) or `"collector"` (`TagCollector`).
//! Ops: `["write_tag2", code, value]`, `["write_tag", [kind, code, value]]`,
//! `["write_tags", [triple, ...]]`, `["write_str", s]`,
//! `["write_vertex", code, [v, ...]]`. A failing op yields
//! `{"error": name}` in the result list and the script continues. The final
//! element is the written string (`text`) or the collected tags (`collector`).

use crate::tags_api::{freeze, thaw};
use crate::util::*;
use dxf_codec::tag::{cast_tag_value, code_kind, CodeKind, DxfTag, TagValue};
use dxf_codec::text::{compile_text, CompiledItem};
use serde_json::{json, Value};

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "tagwriter_ops" => tagwriter_ops(&a[0], &a[1]),
        _ => return None,
    })
}

enum Sink {
    Text(String),
    Collector(Vec<CompiledItem>),
}

/// `int(code)` for the JSON scalar kinds a test can pass.
fn code_of(v: &Value) -> Result<i32, String> {
    match v {
        Value::Number(n) if n.is_f64() => Ok(n.as_f64().unwrap_or(0.0) as i32),
        Value::String(s) => dxf_codec::pynum::py_int_parse(s).map(|c| c as i32).ok_or_else(|| "ValueError".to_string()),
        other => int(other).map(|c| c as i32),
    }
}

fn items_dxfstr(item: &CompiledItem) -> String {
    item.dxfstr()
}

impl Sink {
    fn write_item(&mut self, item: CompiledItem) {
        match self {
            Sink::Text(s) => s.push_str(&items_dxfstr(&item)),
            Sink::Collector(tags) => match item {
                CompiledItem::Vertex(v) => tags.extend(v.dxftags().into_iter().map(CompiledItem::Tag)),
                other => tags.push(other),
            },
        }
    }

    fn write_tag2(&mut self, code: &Value, value: &Value) -> Result<(), String> {
        match self {
            Sink::Text(s) => {
                s.push_str(&strtag(code_of(code)? as i64, &pystr(value)));
                Ok(())
            }
            Sink::Collector(tags) => {
                let code = code_of(code)?;
                // `str(None)` is "None" for string codes; the codec cast rejects null.
                let cast = match (value, code_kind(code)) {
                    (Value::Null, CodeKind::Str) => TagValue::Str("None".to_string()),
                    _ => cast_tag_value(code, value).map_err(|e| e.to_string())?,
                };
                tags.push(CompiledItem::Tag(DxfTag::new(code, cast)));
                Ok(())
            }
        }
    }

    fn write_str(&mut self, text: &str) -> Result<(), String> {
        match self {
            Sink::Text(s) => {
                s.push_str(text);
                Ok(())
            }
            Sink::Collector(_) => {
                for item in compile_text(text).map_err(|e| e.to_string())? {
                    self.write_item(item);
                }
                Ok(())
            }
        }
    }

    fn write_vertex(&mut self, code: &Value, vertex: &Value) -> Result<(), String> {
        let code = code_of(code)?;
        for (i, v) in arr(vertex)?.iter().enumerate() {
            self.write_tag2(&json!(code + 10 * i as i32), v)?;
        }
        Ok(())
    }
}

fn tagwriter_ops(kind: &Value, ops: &Value) -> R {
    let mut sink = match text(kind)? {
        "text" => Sink::Text(String::new()),
        "collector" => Sink::Collector(Vec::new()),
        _ => return fail("TypeError"),
    };
    let mut out = Vec::new();
    for op in arr(ops)? {
        let op = arr(op)?;
        let res: Result<(), String> = (|| match text(&op[0])? {
            "write_tag2" => sink.write_tag2(&op[1], &op[2]),
            "write_tag" => {
                sink.write_item(thaw(&op[1])?);
                Ok(())
            }
            "write_tags" => {
                for t in arr(&op[1])? {
                    sink.write_item(thaw(t)?);
                }
                Ok(())
            }
            "write_str" => sink.write_str(text(&op[1])?),
            "write_vertex" => sink.write_vertex(&op[1], &op[2]),
            _ => fail("TypeError"),
        })();
        out.push(match res {
            Ok(()) => Value::Null,
            Err(e) => json!({"error": e}),
        });
    }
    out.push(match &sink {
        Sink::Text(s) => Value::from(s.clone()),
        Sink::Collector(tags) => freeze(tags),
    });
    Ok(Value::Array(out))
}
