use serde_json::{json, Value};

use crate::pure_tools::{queryparser, r12, reorder};

fn strings(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

pub fn dispatch(fn_: &str, a: &[Value]) -> Option<Value> {
    Some(match fn_ {
        "qparse" => queryparser::parse_json(a[0].as_str().unwrap()),
        "qnames" => {
            let m = queryparser::name_matcher(a[1].as_str().unwrap());
            let out: Vec<String> = strings(&a[0]).into_iter().filter(|n| m(n)).collect();
            json!(out)
        }
        "qmatch" => match queryparser::match_entities(a[0].as_str().unwrap(), a[1].as_array().unwrap()) {
            Ok(v) => json!(v),
            Err(e) => json!({"error": e.name()}),
        },
        "re_match" => {
            let ic = a[2].as_bool().unwrap_or(false);
            match crate::pure_tools::pyre::Regex::new(a[0].as_str().unwrap(), ic) {
                Ok(re) => json!(strings(&a[1]).iter().map(|t| re.is_match(t)).collect::<Vec<_>>()),
                Err(_) => json!({"error": "error"}),
            }
        }
        "r12" => {
            let mut tr = r12::R12NameTranslator::default();
            let out: Vec<String> = strings(&a[0]).iter().map(|n| tr.translate(n)).collect();
            json!({"out": out, "used": tr.used.len(), "translated": tr.translated.len()})
        }
        "reorder" => {
            let handles = strings(&a[1]);
            let mapping: Vec<(String, String)> = a[2]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_str().unwrap().to_string()))
                .collect();
            let order = if a[0].as_str() == Some("asc") { 1 } else { -1 };
            match reorder::reorder(&handles, &mapping, order) {
                Some(v) => json!(v),
                None => json!({"error": "ValueError"}),
            }
        }
        _ => return None,
    })
}
