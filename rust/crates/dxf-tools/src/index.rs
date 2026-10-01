//! Port of `ezdxf.tools.indexing.Index` (index/slice normalization).
//!
//! `slicing` replicates `slice.indices` exactly (None defaults,
//! negative wrap, step-0 ValueError, bound clamping); the bridge
//! passes lengths directly (only the length matters). The `error`
//! factory argument is `IndexError` or null across the bridge.

use crate::ToolError;

pub fn index(length: i64, item: i64, error: bool) -> Result<i64, ToolError> {
    let result = if item < 0 { length + item } else { item };
    if error && !(0 <= result && result < length) {
        return Err(ToolError::Index);
    }
    Ok(result)
}

/// Mirrors `slice(start, stop, step).indices(length)` via the
/// PySlice_Unpack/AdjustIndices rules.
fn slice_indices(
    length: i64,
    start: Option<i64>,
    stop: Option<i64>,
    step: Option<i64>,
) -> Result<(i64, i64, i64), ToolError> {
    let step = step.unwrap_or(1);
    if step == 0 {
        return Err(ToolError::Value);
    }
    // Clamp bounds: positive steps pin to [0, length],
    // negative steps to [-1, length - 1].
    let (lo, hi) = if step > 0 { (0, length) } else { (-1, length - 1) };
    let adjust = |v: i64| -> i64 {
        let mut x = v;
        if x < 0 {
            x = x.saturating_add(length);
            if x < 0 {
                x = lo;
            }
        }
        if x >= length {
            x = hi;
        }
        x
    };
    // Unpack defaults: start None -> step<0 ? +inf : 0 (adjusts to
    // length-1 / 0); stop None -> step<0 ? -inf : +inf (adjusts to
    // -1 / length).
    let s = match start {
        None => {
            if step < 0 {
                adjust(i64::MAX)
            } else {
                0
            }
        }
        Some(v) => adjust(v),
    };
    let e = match stop {
        None => {
            if step < 0 {
                adjust(i64::MIN)
            } else {
                adjust(i64::MAX)
            }
        }
        Some(v) => adjust(v),
    };
    Ok((s, e, step))
}

pub fn slicing(
    length: i64,
    start: Option<i64>,
    stop: Option<i64>,
    step: Option<i64>,
) -> Result<Vec<i64>, ToolError> {
    let (s, e, step) = slice_indices(length, start, stop, step)?;
    let mut out = vec![];
    if step > 0 {
        let mut i = s;
        while i < e {
            out.push(i);
            i += step;
        }
    } else {
        let mut i = s;
        while i > e {
            out.push(i);
            i += step;
        }
    }
    Ok(out)
}
