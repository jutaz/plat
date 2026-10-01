//! Attribute load/export pipeline mirroring `SubclassProcessor`
//! and `DXFNamespace.export_dxf_attribs` (`src/ezdxf/entities/dxfns.py`).
//!
//! Load takes one subclass as `[kind, code, value]` triples plus a
//! group-code mapping and fills a value map, returning leftovers.
//! Export renders named attributes back to triples, honoring optionality,
//! defaults and the writer DXF version. Points expand to components, like
//! `TagCollector` does.

use crate::attr::Schema;
use dxf_codec::tag::cast_tag_value;
use dxf_codec::text::items_from_json;
use dxf_codec::text::CompiledItem;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

pub const DXF12: &str = "AC1009";

#[derive(Debug, Clone)]
pub enum MappingEntry {
    Single(String),
    Multi(Vec<String>),
}

pub fn parse_mapping(value: &Value) -> Result<HashMap<i32, MappingEntry>, String> {
    let map = value.as_object().ok_or("mapping not an object")?;
    let mut out = HashMap::new();
    for (code, entry) in map {
        let code: i32 = code.parse().map_err(|_| "mapping code not int")?;
        match entry {
            Value::String(name) => {
                out.insert(code, MappingEntry::Single(name.clone()));
            }
            Value::Array(names) => {
                let mut list = Vec::new();
                for name in names {
                    list.push(name.as_str().ok_or("mapping name not str")?.to_string());
                }
                out.insert(code, MappingEntry::Multi(list));
            }
            _ => return Err("mapping entry not str|list".into()),
        }
    }
    Ok(out)
}

fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

/// Casts a loaded value the way `cast_value` does. Vertices become
/// `[x, y, z]` coordinate lists.
fn cast_loaded(item: &CompiledItem) -> Result<Value, String> {
    match item {
        CompiledItem::Tag(t) => cast_tag_value(t.code, &t.value.to_json())
            .map(|v| v.to_json())
            .map_err(|e| e.to_string()),
        CompiledItem::Vertex(v) => {
            if v.coords.len() != 2 && v.coords.len() != 3 {
                return Err("TypeError".into());
            }
            let mut xyz = v.coords.clone();
            while xyz.len() < 3 {
                xyz.push(0.0);
            }
            Ok(json!(xyz))
        }
        // No loader case covers binary content; stored as hex, documented.
        CompiledItem::Binary(b) => Ok(json!(b.to_hex_string())),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadResult {
    pub values: Map<String, Value>,
    pub unprocessed: Vec<Value>,
    /// Python dict insertion order of `values`.
    pub order: Vec<String>,
}

/// Mirrors `SubclassProcessor.fast_load_dxfattribs`: loads one subclass by
/// index into the value map, bypassing validity checks like the oracle.
/// R12 entities always load the single subclass and ignore the selector.
pub fn fast_load(
    mapping: &HashMap<i32, MappingEntry>,
    subclasses: &[Vec<CompiledItem>],
    selector: usize,
    r12: bool,
) -> Result<LoadResult, String> {
    let subclass = if r12 {
        subclasses.first()
    } else {
        subclasses.get(selector)
    };
    let Some(subclass) = subclass else {
        // Mirrors selector misses: nothing loads, nothing is unprocessed.
        return Ok(LoadResult {
            values: Map::new(),
            unprocessed: Vec::new(),
            order: Vec::new(),
        });
    };
    let mut values = Map::new();
    // Loading always happens into a constructed namespace, which seeds
    // both handles (reset_handles) before any tag is processed.
    values.insert("handle".to_string(), Value::Null);
    values.insert("owner".to_string(), Value::Null);
    let mut order = vec!["handle".to_string(), "owner".to_string()];
    let mut unprocessed = Vec::new();
    let mut processed: HashSet<String> = HashSet::new();
    // Ignore a leading (0, ...) or (100, ...) tag like the oracle.
    let start = match subclass.first() {
        Some(item) if code_of(item) == 0 || code_of(item) == 100 => 1,
        _ => 0,
    };
    for item in subclass.iter().skip(start) {
        let name = match mapping.get(&code_of(item)) {
            None => None,
            Some(MappingEntry::Single(name)) => Some(name.clone()),
            Some(MappingEntry::Multi(names)) => {
                // First not-yet-processed name wins, in definition order.
                let mut picked: Option<String> = None;
                for candidate in names {
                    if !processed.contains(candidate) {
                        processed.insert(candidate.clone());
                        picked = Some(candidate.clone());
                        break;
                    }
                }
                picked
            }
        };
        match name {
            Some(name) if !name.starts_with('*') => {
                // Callback ("*...") names are skipped without storing.
                if values.insert(name.clone(), cast_loaded(item)?).is_none() {
                    order.push(name);
                }
            }
            Some(_) => {}
            None => unprocessed.push(item.to_json()),
        }
    }
    Ok(LoadResult { values, unprocessed, order })
}

/// Mirrors the `SubclassProcessor` R12 detection rule.
pub fn is_r12(subclass_count: usize, dxfversion: Option<&str>) -> bool {
    dxfversion == Some(DXF12) || subclass_count == 1
}

/// Python `==` for JSON values: `90 == 90.0`.
fn py_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// Mirrors `DXFNamespace.export_dxf_attribs` for a name list.
pub fn export_attribs(
    schema: &Schema,
    values: &Map<String, Value>,
    names: &[String],
    writer_version: &str,
    force_optional: bool,
) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for name in names {
        let def = schema
            .get(name)
            .ok_or_else(|| "DXFAttributeError".to_string())?;
        let mut value = values.get(name).cloned().unwrap_or(Value::Null);
        // Force default value e.g. layer:
        if value.is_null() && !def.optional {
            value = def.default.clone().unwrap_or(Value::Null);
        }
        if value.is_null() {
            continue;
        }
        // Optional attributes equal to a real default are not written:
        if def.optional
            && !force_optional
            && def.default.as_ref().is_some_and(|d| py_equal(d, &value))
        {
            continue;
        }
        // Version gate: newer attributes are skipped for old writers.
        if writer_version < def.dxfversion.as_str() {
            continue;
        }
        if def.is_point {
            // Points expand to components like TagCollector does;
            // 2D points write 2 components.
            let coords = value.as_array().ok_or_else(|| "TypeError".to_string())?;
            let take_n = if def.is_point2d { 2 } else { 3 };
            for (i, x) in coords.iter().enumerate().take(take_n) {
                out.push(json!(["tag", def.code + 10 * i as i32, x]));
            }
        } else {
            out.push(json!(["tag", def.code, value]));
        }
    }
    Ok(out)
}

/// Builds items from triples, shared by load/select arms.
pub fn triples_to_items(triples: &Value) -> Result<Vec<CompiledItem>, String> {
    items_from_json(triples).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mapping() -> HashMap<i32, MappingEntry> {
        parse_mapping(&json!({"0": "dxftype", "1": ["test1", "test3"], "2": "test2", "3": ["*callback", "none_callback"]})).unwrap()
    }

    fn triples() -> Vec<Vec<CompiledItem>> {
        vec![triples_to_items(&json!([
            ["tag", 0, "ENTITY"],
            ["tag", 1, "1"],
            ["tag", 2, "2"],
            ["tag", 1, "3"],
            ["tag", 7, "left"],
        ]))
        .unwrap()]
    }

    fn one(items: Vec<CompiledItem>) -> Vec<Vec<CompiledItem>> {
        vec![items]
    }

    #[test]
    fn duplicates_fill_in_order() {
        let out = fast_load(&mapping(), &triples(), 0, false).unwrap();
        assert_eq!(out.values.get("test1"), Some(&json!("1")));
        assert_eq!(out.values.get("test3"), Some(&json!("3")));
        assert_eq!(out.unprocessed.len(), 1);
    }

    #[test]
    fn callbacks_are_skipped() {
        let items = triples_to_items(&json!([
            ["tag", 0, "ENTITY"],
            ["tag", 3, "X"],
            ["tag", 3, "Y"],
        ]))
        .unwrap();
        let out = fast_load(&mapping(), &one(items), 0, false).unwrap();
        assert_eq!(out.values.get("none_callback"), Some(&json!("Y")));
        assert!(!out.values.contains_key("callback"));
        assert!(out.unprocessed.is_empty());
    }

    #[test]
    fn overflow_goes_to_unprocessed() {
        let items = triples_to_items(&json!([
            ["tag", 0, "ENTITY"],
            ["tag", 1, "1"],
            ["tag", 1, "3"],
            ["tag", 1, "5"],
        ]))
        .unwrap();
        let out = fast_load(&mapping(), &one(items), 0, false).unwrap();
        assert_eq!(out.unprocessed, vec![json!(["tag", 1, "5"])]);
    }

    #[test]
    fn r12_rule() {
        assert!(is_r12(1, None));
        assert!(is_r12(5, Some(DXF12)));
        assert!(!is_r12(2, Some("AC1015")));
    }

    #[test]
    fn export_skips_optional_defaults_and_gates_versions() {
        let schema = Schema::from_json(&json!({
            "handle": {"code": 5, "default": null, "optional": false, "xtype": null, "validator": null, "fixer": null, "dxfversion": "AC1009"},
            "layer": {"code": 8, "default": "0", "optional": false, "xtype": null, "validator": null, "fixer": null, "dxfversion": "AC1009"},
            "color": {"code": 62, "default": 256, "optional": true, "xtype": null, "validator": null, "fixer": null, "dxfversion": "AC1009"},
            "true_color": {"code": 420, "default": null, "optional": true, "xtype": null, "validator": null, "fixer": null, "dxfversion": "AC1018"},
        }))
        .unwrap();
        let mut values = Map::new();
        values.insert("handle".into(), json!("AB"));
        // layer forced to its default, color skipped as default-equal:
        let out = export_attribs(&schema, &values, &["handle".into(), "layer".into(), "color".into()], "AC1032", false).unwrap();
        assert_eq!(out, vec![json!(["tag", 5, "AB"]), json!(["tag", 8, "0"])]);
        // true_color gated out for an R12 writer:
        values.insert("true_color".into(), json!(16711680));
        let out = export_attribs(&schema, &values, &["true_color".into()], "AC1009", false).unwrap();
        assert!(out.is_empty());
    }
}
