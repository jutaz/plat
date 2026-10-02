//! `ezdxf.select` (543) and friends over explicit entity lists.

pub mod edge_chain;
pub mod edgesmith;
pub mod select;
pub mod zoom;

use serde_json::{json, Value};

pub fn run(case: &Value) -> Value {
    let id = case.get("id").cloned().unwrap_or(Value::Null);
    let lane = case.get("lane").and_then(|l| l.as_str()).unwrap_or("");
    let res = match lane {
        "select" => select::run_inner(case),
        "zoom" => zoom::run_inner(case),
        "edgesmith" => edgesmith::run_inner(case),
        "edge_chain" => edge_chain::run_inner(case),
        _ => Err("ValueError".to_string()),
    };
    let value = match res {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    };
    json!({"id": id, "value": value})
}
