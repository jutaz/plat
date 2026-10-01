//! `lldxf.attributes` group code mappings.

use crate::util::*;
use serde_json::{Map, Value};

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "group_code_mapping" => group_code_mapping(&a[0], &a[1]),
        "merge_group_code_mappings" => merge_group_code_mappings(&a[0]),
        _ => return None,
    })
}

fn group_code_mapping(attribs: &Value, ignore: &Value) -> R {
    let mut map: Map<String, Value> = Map::new();
    for attrib in arr(attribs)? {
        let a = arr(attrib)?;
        let callback = a[2].as_bool().unwrap_or(false);
        let name = format!("{}{}", if callback { "*" } else { "" }, text(&a[0])?);
        let code = int(&a[1])?.to_string();
        match map.get_mut(&code) {
            None => {
                map.insert(code, Value::from(name));
            }
            Some(Value::Array(names)) => names.push(Value::from(name)),
            Some(existing) => {
                *existing = Value::Array(vec![existing.clone(), Value::from(name)]);
            }
        }
    }
    if let Value::Array(codes) = ignore {
        for code in codes {
            map.insert(int(code)?.to_string(), Value::from("*IGNORE"));
        }
    }
    Ok(Value::Object(map))
}

fn merge_group_code_mappings(mappings: &Value) -> R {
    let mut merged: Map<String, Value> = Map::new();
    for mapping in arr(mappings)? {
        let entries = arr(mapping)?;
        let items: Vec<(String, &Value)> = entries
            .iter()
            .map(|e| Ok((int(&arr(e)?[0])?.to_string(), &arr(e)?[1])))
            .collect::<Result<_, String>>()?;
        if items.iter().any(|(_, v)| !v.is_string()) {
            return fail("TypeError");
        }
        if items.iter().any(|(k, _)| merged.contains_key(k)) {
            return fail("TypeError");
        }
        for (k, v) in items {
            merged.insert(k, v.clone());
        }
    }
    Ok(Value::Object(merged))
}
