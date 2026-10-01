//! Port of `comments.from_stream` over an in-memory `StringIO` (no newline
//! translation: lines split on `\n` only).

use dxf_codec::pynum::py_int_parse;

pub fn from_stream(text: &str, codes: &[i64]) -> Result<Vec<(i64, String)>, &'static str> {
    let mut out = Vec::new();
    let mut lines = text.split_inclusive('\n');
    loop {
        let Some(code_line) = lines.next() else { return Ok(out) };
        let Some(code) = py_int_parse(code_line) else { return Err("DXFStructureError") };
        let Some(value_line) = lines.next() else { return Ok(out) };
        let value = value_line.strip_suffix('\n').unwrap_or(value_line);
        let eof = code == 0 && value == "EOF";
        if code == 999 || codes.contains(&code) {
            out.push((code, value.to_string()));
        }
        if eof {
            return Ok(out);
        }
    }
}
