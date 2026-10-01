//! Port of `take2`/`pairwise` from `ezdxf.tools`.
//!
//! Operates on bridge values (order and multiplicity preserved). One
//! scoped gap: `pairwise(close=True)` in the oracle skips the closing
//! pair when the first and last items are the *identical object*; the
//! bridge has no identity, so the port emits the closing pair for
//! every 2+ item list (and never for 0/1 items, exactly like the
//! oracle).

use serde_json::Value;

pub fn take2(items: &[Value]) -> Vec<(Value, Value)> {
    items.chunks(2).filter_map(|w| {
        if w.len() == 2 {
            Some((w[0].clone(), w[1].clone()))
        } else {
            None
        }
    }).collect()
}

pub fn pairwise(items: &[Value], close: bool) -> Vec<(Value, Value)> {
    let mut out: Vec<(Value, Value)> = items
        .windows(2)
        .map(|w| (w[0].clone(), w[1].clone()))
        .collect();
    if close && items.len() >= 2 {
        out.push((items[items.len() - 1].clone(), items[0].clone()));
    }
    out
}
