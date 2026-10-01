//! Small Python string/number semantics shared by the add-on ports.

use dxf_backends::pynum::{py_float, py_int};

pub type Err = &'static str;

/// `str.split()` without arguments: Python whitespace (Unicode + 0x1c..0x1f).
pub fn is_py_ws(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

pub fn py_split(s: &str) -> Vec<&str> {
    s.split(is_py_ws).filter(|p| !p.is_empty()).collect()
}

pub fn strip_chars<'a>(s: &'a str, chars: &[char]) -> &'a str {
    s.trim_matches(|c| chars.contains(&c))
}

pub fn float(s: &str) -> Option<f64> {
    py_float(s.as_bytes())
}

pub fn int(s: &str) -> Option<i64> {
    py_int(s.as_bytes())
}

/// Python `seq[start:stop]` bounds for a sequence of length `len`.
pub fn slice_bounds(len: usize, start: i64, stop: i64) -> (usize, usize) {
    let n = len as i64;
    let norm = |i: i64| -> i64 {
        if i < 0 {
            (i + n).max(0)
        } else {
            i.min(n)
        }
    };
    let (a, b) = (norm(start), norm(stop));
    if b <= a {
        (0, 0)
    } else {
        (a as usize, b as usize)
    }
}

/// Python list indexing `seq[i]` (negative indices allowed).
pub fn py_index(len: usize, i: i64) -> Option<usize> {
    let n = len as i64;
    let j = if i < 0 { i + n } else { i };
    if (0..n).contains(&j) {
        Some(j as usize)
    } else {
        None
    }
}
