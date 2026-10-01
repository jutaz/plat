//! JSON-bridge dispatch for the tools runner.
//!
//! One file per lane; each exposes `pub fn dispatch(fn_: &str, a: &[Value]) -> Option<Value>`
//! returning `None` for functions it does not own. `legacy` is the original
//! monolithic match and panics on unknown functions, so it must stay last.

use serde_json::Value;

pub mod legacy;
pub mod difftags;
pub mod misc_tools;
pub mod render_small;
pub mod pure_tools;

pub fn run(c: &Value) -> Value {
    let fn_ = c["fn"].as_str().expect("fn");
    let a = c["args"].as_array().expect("args");
    let lanes: &[fn(&str, &[Value]) -> Option<Value>] = &[
        difftags::dispatch,
        misc_tools::dispatch,
        render_small::dispatch,
        pure_tools::dispatch,
    ];
    for lane in lanes {
        if let Some(v) = lane(fn_, a) {
            return v;
        }
    }
    legacy::run(c)
}
