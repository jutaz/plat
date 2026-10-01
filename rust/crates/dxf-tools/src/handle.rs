//! Port of the document-free parts of `ezdxf.tools.handle`
//! (HandleGenerator/UnderlayKeyGenerator, `safe_handle` without a
//! document). The `doc` branch of `safe_handle` needs an entity
//! database and is out of scope.
//!
//! `int(s, 16)` leniency (surrounding whitespace, one sign,
//! underscores) is replicated; anything else is a ValueError.

use crate::ToolError;

fn parse_hex_int(s: &str) -> Result<i64, ToolError> {
    let t = s.trim();
    let (t, neg) = match t.strip_prefix(['+', '-']) {
        Some(rest) => (rest, t.starts_with('-')),
        None => (t, false),
    };
    let digits: String = t.chars().filter(|c| *c != '_').collect();
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ToolError::Value);
    }
    let v = i64::from_str_radix(&digits, 16).map_err(|_| ToolError::Value)?;
    Ok(if neg { -v } else { v })
}

fn valid_handle(s: &str) -> bool {
    parse_hex_int(s).is_ok()
}

#[derive(Debug, Clone)]
pub struct HandleGenerator {
    handle: i64,
    underlay: bool,
}

impl HandleGenerator {
    pub fn new(start: &str, underlay: bool) -> Result<HandleGenerator, ToolError> {
        Ok(HandleGenerator { handle: parse_hex_int(start)?.max(1), underlay })
    }

    pub fn current(&self) -> String {
        if self.underlay {
            format!("Underlay{:05}", self.handle)
        } else {
            format!("{:X}", self.handle)
        }
    }

    pub fn next(&mut self) -> String {
        let s = self.current();
        self.handle += 1;
        s
    }
}

pub fn safe_handle(handle: Option<&str>) -> Result<String, ToolError> {
    match handle {
        None => Ok("0".to_string()),
        Some(h) => {
            // `assert isinstance(handle, str)` — the bridge only
            // passes strings or null, both covered.
            if !valid_handle(h) {
                return Ok("0".to_string());
            }
            Ok(h.to_uppercase())
        }
    }
}
