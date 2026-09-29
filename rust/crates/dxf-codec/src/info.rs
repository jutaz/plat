//! DXF info scan mirroring `dxf_info`/`binary_dxf_info`/`_detect_dxf_info`
//! and `is_dxf_stream` from `src/ezdxf/lldxf/validator.py`, plus the
//! `readfile()` file classification.

use crate::codepage;
use crate::pynum::{py_float_parse, py_float_repr, py_int_parse};
use crate::tagger::{AsciiLoader, LoadError, Raw, RawItem, RawTag};

const HEADER_VAR_MARKER: i32 = 9;
const EXPECTED_COUNT: u32 = 5;

/// `acad_release` in `lldxf/const.py`.
pub fn acad_release(version: &str) -> Option<&'static str> {
    Some(match version {
        "AC1004" => "R9",
        "AC1006" => "R10",
        "AC1009" => "R12",
        "AC1012" => "R13",
        "AC1014" => "R14",
        "AC1015" => "R2000",
        "AC1018" => "R2004",
        "AC1021" => "R2007",
        "AC1024" => "R2010",
        "AC1027" => "R2013",
        "AC1032" => "R2018",
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct DxfInfo {
    pub release: String,
    pub version: String,
    pub encoding: String,
    pub handseed: String,
    pub insert_units: i64,
    pub insert_base: [f64; 3],
}

impl Default for DxfInfo {
    fn default() -> Self {
        Self {
            release: "R12".into(),
            version: "AC1009".into(),
            encoding: "cp1252".into(),
            handseed: "0".into(),
            insert_units: 0,
            insert_base: [0.0; 3],
        }
    }
}

enum HeaderValue {
    Scalar(Raw),
    Point([f64; 3]),
}

/// Python `str(value)` for scalar tag values.
fn py_str(value: &Raw) -> String {
    match value {
        Raw::Str(s) => s.clone(),
        Raw::Int(i) => i.to_string(),
        Raw::Float(f) => py_float_repr(*f),
        Raw::Bin(_) => String::new(),
    }
}

impl DxfInfo {
    fn set_header_var(&mut self, name: &str, value: &HeaderValue) -> Result<u32, LoadError> {
        match name {
            "$ACADVER" => {
                let HeaderValue::Scalar(v) = value else { return Err(LoadError::Type) };
                self.version = py_str(v);
                self.release = acad_release(&self.version).unwrap_or("R12").to_string();
            }
            "$DWGCODEPAGE" => {
                let HeaderValue::Scalar(v) = value else { return Err(LoadError::Attribute) };
                self.encoding = codepage::to_encoding(&py_str(v)).to_string();
            }
            "$HANDSEED" => {
                self.handseed = match value {
                    HeaderValue::Scalar(v) => py_str(v),
                    HeaderValue::Point(p) => {
                        format!("({}, {}, {})", py_float_repr(p[0]), py_float_repr(p[1]), py_float_repr(p[2]))
                    }
                };
            }
            "$INSUNITS" => {
                let parsed = match value {
                    HeaderValue::Scalar(Raw::Str(s)) => py_int_parse(s),
                    HeaderValue::Scalar(Raw::Int(i)) => Some(*i),
                    HeaderValue::Scalar(Raw::Float(f)) if f.is_finite() => Some(*f as i64),
                    HeaderValue::Scalar(Raw::Float(_)) => return Err(LoadError::Overflow),
                    _ => return Err(LoadError::Type),
                };
                if let Some(units) = parsed {
                    self.insert_units = units;
                }
            }
            "$INSBASE" => {
                // Vec3(str) and friends raise TypeError, which is swallowed.
                if let HeaderValue::Point(p) = value {
                    self.insert_base = *p;
                }
            }
            _ => return Ok(0),
        }
        Ok(1)
    }
}

fn next_raw(it: &mut dyn Iterator<Item = RawItem>) -> Result<RawTag, LoadError> {
    it.next().unwrap_or(Err(LoadError::StopIteration))
}

fn float_of(tag: &RawTag) -> Result<f64, LoadError> {
    crate::tagger::raw_to_float(&tag.value)
}

/// Mirrors `_detect_dxf_info(tagger)`.
pub fn detect_dxf_info(tagger: &mut dyn Iterator<Item = RawItem>) -> Result<DxfInfo, LoadError> {
    let mut info = DxfInfo::default();
    if !next_raw(tagger)?.is(0, "SECTION") {
        return Ok(info);
    }
    if !next_raw(tagger)?.is(2, "HEADER") {
        return Ok(info);
    }
    let mut tag: Option<RawTag> = None;
    let mut undo: Option<RawTag> = None;
    let mut found = 0;
    while !tag.as_ref().is_some_and(|t| t.is(0, "ENDSEC")) {
        let current = match undo.take() {
            Some(t) => t,
            None => next_raw(tagger)?,
        };
        tag = Some(current.clone());
        if current.code != HEADER_VAR_MARKER {
            continue;
        }
        let var_name = py_str(&current.value);
        let value_tag = next_raw(tagger)?;
        let value = if value_tag.code == 10 {
            let x = float_of(&value_tag)?;
            let y = float_of(&next_raw(tagger)?)?;
            let mut z = 0.0;
            let following = next_raw(tagger)?;
            tag = Some(following.clone());
            if following.code == 30 {
                z = float_of(&following)?;
            } else {
                undo = Some(following);
            }
            HeaderValue::Point([x, y, z])
        } else {
            HeaderValue::Scalar(value_tag.value)
        };
        found += info.set_header_var(&var_name, &value)?;
        if found >= EXPECTED_COUNT {
            break;
        }
    }
    Ok(info)
}

/// Mirrors `dxf_info(stream)`.
pub fn dxf_info(text: &str) -> Result<DxfInfo, LoadError> {
    detect_dxf_info(&mut AsciiLoader::new(text, true))
}

/// Mirrors `is_dxf_stream(stream)`.
pub fn is_dxf_stream(text: &str) -> bool {
    for item in AsciiLoader::new(text, true) {
        let Ok(tag) = item else { return false };
        if tag.is(0, "SECTION") {
            return true;
        }
        if tag.code > 999 {
            return false;
        }
    }
    false
}

/// Mirrors `dxf_file_info(filename)` on file bytes, including the R2007+
/// UTF-8 rule of `dxf_stream_info`.
pub fn dxf_file_info(data: &[u8]) -> Result<DxfInfo, LoadError> {
    let mut info = dxf_info(&codepage::decode_utf8_ignore(data))?;
    if info.version.as_str() >= "AC1021" {
        info.encoding = "utf-8".into();
    }
    Ok(info)
}

/// Mirrors `float(str)` use in `_detect_dxf_info` for parse-only checks.
pub fn parses_as_float(s: &str) -> bool {
    py_float_parse(s).is_some()
}
