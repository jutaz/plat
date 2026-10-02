//! Pure low-level ezdxf modules (lldxf helpers, packed tags, line type
//! compiler, text layout), one file per upstream module.

pub mod attrs;
pub mod layout;
pub mod encoding;
pub mod acds;
pub mod ltype;
pub mod packed;
pub mod repair;
pub mod tags;
pub mod tags_api;
pub mod xtags_api;
pub mod loader_api;
pub mod tagwriter_api;
pub mod util;
pub mod validator;

use serde_json::{json, Value};

/// Runs one fixture case; Python exception names cross as `{"error": name}`.
pub fn run(case: &Value) -> Value {
    let name = case["fn"].as_str().expect("fn");
    let args = case["args"].as_array().expect("args");
    match dispatch(name, args) {
        Some(Ok(v)) => v,
        Some(Err(e)) => json!({"error": e}),
        None => panic!("unknown fn {name}"),
    }
}

fn dispatch(name: &str, a: &[Value]) -> Option<util::R> {
    tags::dispatch(name, a)
        .or_else(|| tags_api::dispatch(name, a))
        .or_else(|| tagwriter_api::dispatch(name, a))
        .or_else(|| loader_api::dispatch(name, a))
        .or_else(|| xtags_api::dispatch(name, a))
        .or_else(|| repair::dispatch(name, a))
        .or_else(|| attrs::dispatch(name, a))
        .or_else(|| validator::dispatch(name, a))
        .or_else(|| ltype::dispatch(name, a))
        .or_else(|| packed::dispatch(name, a))
        .or_else(|| layout::dispatch(name, a))
        .or_else(|| encoding::dispatch(name, a))
        .or_else(|| acds::dispatch(name, a))
        .or_else(|| recover::dispatch(name, a))
        .or_else(|| smallmods::dispatch(name, a))
}
pub mod recover;
pub mod smallmods;
