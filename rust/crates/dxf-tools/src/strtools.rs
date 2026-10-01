//! Port of `suppress_zeros` from `ezdxf.tools`.
//!
//! Plain-decimal strings only: like the oracle this parses with
//! `float(s)`, but exotic Python float spellings (underscores, hex,
//! padding quirks beyond `parse::<f64>`) are out of scope.

use crate::ToolError;

pub fn suppress_zeros(s: &str, leading: bool, trailing: bool) -> Result<String, ToolError> {
    if !leading && !trailing {
        return Ok(s.to_string());
    }
    let v: f64 = s.parse().map_err(|_| ToolError::Value)?;
    if v == 0.0 {
        return Ok("0".to_string());
    }
    let (sign, mut rest) = match s.chars().next() {
        Some(c) if c == '-' || c == '+' => (c.to_string(), s[1..].to_string()),
        _ => (String::new(), s.to_string()),
    };
    if leading {
        rest = rest.trim_start_matches('0').to_string();
    }
    if trailing && rest.contains('.') {
        rest = rest.trim_end_matches('0').to_string();
    }
    if rest.ends_with(['.', ',']) {
        rest.pop();
    }
    Ok(sign + &rest)
}
