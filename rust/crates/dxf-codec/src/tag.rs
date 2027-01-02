//! Low-level DXF tag types mirroring `src/ezdxf/lldxf/types.py`.
//!
//! Covers `DXFTag`, the group-code cast table, `get_xcode_for`,
//! `is_valid_handle`, `DXFVertex` and `DXFBinaryTag`.
//!
//! Float rendering follows Python `str(float)` for the bridged range:
//! integral floats render as `1.0`, not `1`. Very large magnitudes (where
//! CPython switches to exponent notation) are a known divergence and are
//! excluded from parity cases.

use serde_json::Value;

/// Tag value with the JSON-representable subset of Python tag values.
#[derive(Debug, Clone, PartialEq)]
pub enum TagValue {
    Str(String),
    Int(i64),
    Float(f64),
}

/// Python exception type name the matching failure would raise.
/// The JSON bridge compares these names, see `tests/test_rust_backend/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagError {
    ValueError,
    TypeError,
    IndexError,
}

impl std::fmt::Display for TagError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ValueError => write!(f, "ValueError"),
            Self::TypeError => write!(f, "TypeError"),
            Self::IndexError => write!(f, "IndexError"),
        }
    }
}

impl std::error::Error for TagError {}

// --- group code tables (mirrors the sets in lldxf/types.py) ---

fn in_ranges(code: i32, ranges: &[(i32, i32)]) -> bool {
    ranges.iter().any(|&(lo, hi)| (lo..hi).contains(&code))
}

fn is_bytes(code: i32) -> bool {
    (290..300).contains(&code)
}

fn is_int16(code: i32) -> bool {
    in_ranges(
        code,
        &[(60, 80), (170, 180), (270, 290), (370, 390), (400, 410), (1060, 1071)],
    )
}

fn is_int32(code: i32) -> bool {
    code == 1071 || in_ranges(code, &[(90, 100), (420, 430), (440, 450), (450, 460)])
}

fn is_int64(code: i32) -> bool {
    (160..170).contains(&code)
}

fn is_double(code: i32) -> bool {
    in_ranges(
        code,
        &[(10, 60), (110, 150), (210, 240), (460, 470), (1010, 1060)],
    )
}

fn is_int_code(code: i32) -> bool {
    is_bytes(code) || is_int16(code) || is_int32(code) || is_int64(code)
}

pub fn is_point_code(code: i32) -> bool {
    in_ranges(code, &[(10, 19), (110, 113), (210, 214), (1010, 1014)])
}

pub fn is_binary_data(code: i32) -> bool {
    (310..320).contains(&code) || code == 1004
}

/// Mirrors `VALID_XDATA_GROUP_CODES` from lldxf/types.py.
pub fn is_valid_xdata_code(code: i32) -> bool {
    matches!(
        code,
        1000 | 1001 | 1002 | 1003 | 1004 | 1005
            | 1010 | 1011 | 1012 | 1013
            | 1040 | 1041 | 1042
            | 1070 | 1071
    )
}

fn is_hex_handle(code: i32) -> bool {
    code == 5
        || code == 105
        || code == 1005
        || in_ranges(code, &[(320, 370), (390, 400)])
        || code == 480
        || code == 481
}

// --- float rendering ---

/// Renders like Python `str(float)`, including exponent notation.
pub fn py_float_str(v: f64) -> String {
    crate::pynum::py_float_repr(v)
}

/// Value family of a group code, mirroring `TYPE_TABLE` in `lldxf/types.py`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeKind {
    Bytes,
    Int16,
    Int32,
    Int64,
    Double,
    Str,
}

pub fn code_kind(code: i32) -> CodeKind {
    if is_bytes(code) {
        CodeKind::Bytes
    } else if is_int16(code) {
        CodeKind::Int16
    } else if is_int32(code) {
        CodeKind::Int32
    } else if is_int64(code) {
        CodeKind::Int64
    } else if is_double(code) {
        CodeKind::Double
    } else {
        CodeKind::Str
    }
}

impl TagValue {
    pub fn as_dxf_string(&self) -> String {
        match self {
            Self::Str(s) => s.clone(),
            Self::Int(n) => n.to_string(),
            Self::Float(v) => py_float_str(*v),
        }
    }

    /// Builds a value from JSON the way the bridge passes raw tag content.
    pub fn from_json(v: &Value) -> Result<Self, TagError> {
        match v {
            Value::String(s) => Ok(Self::Str(s.clone())),
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Ok(Self::Int(i))
                } else if let Some(x) = n.as_f64() {
                    Ok(Self::Float(x))
                } else {
                    Err(TagError::ValueError)
                }
            }
            Value::Bool(b) => Ok(Self::Int(*b as i64)),
            Value::Null => Err(TagError::TypeError),
            _ => Err(TagError::TypeError),
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Self::Str(s) => Value::String(s.clone()),
            Self::Int(n) => (*n).into(),
            Self::Float(x) => {
                if x.is_infinite() {
                    Value::String(if x.is_sign_positive() { "inf".into() } else { "-inf".into() })
                } else if x.is_nan() {
                    Value::String("nan".into())
                } else {
                    (*x).into()
                }
            }
        }
    }
}

// --- DXFTag ---

#[derive(Debug, Clone, PartialEq)]
pub struct DxfTag {
    pub code: i32,
    pub value: TagValue,
}

impl DxfTag {
    pub fn new(code: i32, value: TagValue) -> Self {
        Self { code, value }
    }

    /// Mirrors `DXFTag.__getitem__`: 0 -> code, 1 -> value.
    pub fn get(&self, index: i64) -> Result<Value, TagError> {
        match index {
            0 => Ok(self.code.into()),
            1 => Ok(self.value.to_json()),
            _ => Err(TagError::IndexError),
        }
    }

    /// Mirrors `DXFTag.__eq__` against a `(code, value)` pair.
    pub fn eq_pair(&self, code: i32, value: &TagValue) -> bool {
        self.code == code && self.value == *value
    }

    /// Mirrors `DXFTag.dxfstr`, e.g. `"  1\ntext\n"`.
    pub fn dxfstr(&self) -> String {
        format!("{:>3}\n{}\n", self.code, self.value.as_dxf_string())
    }
}

// --- cast table ---

/// Mirrors `cast_tag_value(code, value)`.
pub fn cast_tag_value(code: i32, raw: &Value) -> Result<TagValue, TagError> {
    if is_double(code) {
        match raw {
            Value::String(s) => crate::pynum::py_float_parse(s)
                .map(TagValue::Float)
                .ok_or(TagError::ValueError),
            Value::Number(n) => n
                .as_f64()
                .map(TagValue::Float)
                .ok_or(TagError::ValueError),
            Value::Bool(b) => Ok(TagValue::Float(*b as i64 as f64)),
            _ => Err(TagError::TypeError),
        }
    } else if is_int_code(code) {
        match raw {
            // Mirrors int(str): "5.0" fails just like Python.
            Value::String(s) => crate::pynum::py_int_parse(s)
                .map(TagValue::Int)
                .ok_or(TagError::ValueError),
            // Mirrors int(float) truncation.
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Ok(TagValue::Int(i))
                } else if let Some(x) = n.as_f64() {
                    Ok(TagValue::Int(x as i64))
                } else {
                    Err(TagError::ValueError)
                }
            }
            Value::Bool(b) => Ok(TagValue::Int(*b as i64)),
            _ => Err(TagError::TypeError),
        }
    } else {
        match raw {
            Value::String(s) => Ok(TagValue::Str(s.clone())),
            // Mirrors str(value): str(5) == "5", str(2.5) == "2.5".
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Ok(TagValue::Str(i.to_string()))
                } else if let Some(x) = n.as_f64() {
                    Ok(TagValue::Str(py_float_str(x)))
                } else {
                    Err(TagError::ValueError)
                }
            }
            Value::Bool(b) => Ok(TagValue::Str(if *b { "True".to_string() } else { "False".to_string() })),
            _ => Err(TagError::TypeError),
        }
    }
}

/// Mirrors `get_xcode_for(code)`.
pub fn get_xcode_for(code: i32) -> i32 {
    if is_hex_handle(code) {
        1005
    } else if is_binary_data(code) {
        1004
    } else if is_int_code(code) {
        1070
    } else if is_double(code) {
        1040
    } else {
        1000
    }
}

/// Mirrors `is_valid_handle(handle)`: hex string required.
/// (CPython also tolerates surrounding whitespace; the bridge does not.)
pub fn is_valid_handle(v: &Value) -> bool {
    match v {
        Value::String(s) => !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit()),
        _ => false,
    }
}

// --- DXFVertex ---

#[derive(Debug, Clone, PartialEq)]
pub struct DxfVertex {
    pub code: i32,
    pub coords: Vec<f64>,
}

impl DxfVertex {
    pub fn new(code: i32, coords: Vec<f64>) -> Self {
        Self { code, coords }
    }

    /// Mirrors `dxftags()`: (code, x), (code+10, y), (code+20, z if present).
    pub fn dxftags(&self) -> Vec<DxfTag> {
        let mut tags = Vec::new();
        for (i, x) in self.coords.iter().enumerate().take(3) {
            tags.push(DxfTag::new(
                self.code + 10 * i as i32,
                TagValue::Float(*x),
            ));
        }
        tags
    }

    /// Mirrors `dxfstr()`: joined component strings.
    pub fn dxfstr(&self) -> String {
        self.dxftags().iter().map(|t| t.dxfstr()).collect()
    }
}

// --- DXFBinaryTag ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DxfBinaryTag {
    pub code: i32,
    pub data: Vec<u8>,
}

fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Hex-decode failure, mirroring `binascii.Error` including its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HexError;

impl std::fmt::Display for HexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Error")
    }
}

impl std::error::Error for HexError {}

impl DxfBinaryTag {
    /// Mirrors `DXFBinaryTag.from_string`: odd length or non-hex input
    /// raises `binascii.Error` (whose type *name* is `"Error"`, despite
    /// subclassing `ValueError`).
    pub fn from_hex(code: i32, hex: &str) -> Result<Self, HexError> {
        let bytes = hex.as_bytes();
        if bytes.len() % 2 != 0 {
            return Err(HexError);
        }
        let mut data = Vec::with_capacity(bytes.len() / 2);
        for pair in bytes.chunks_exact(2) {
            match (hex_val(pair[0]), hex_val(pair[1])) {
                (Some(hi), Some(lo)) => data.push(hi << 4 | lo),
                _ => return Err(HexError),
            }
        }
        Ok(Self { code, data })
    }

    /// Mirrors `tostring()`: single upper-case hex string.
    pub fn to_hex_string(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut s = String::with_capacity(self.data.len() * 2);
        for b in &self.data {
            s.push(HEX[(b >> 4) as usize] as char);
            s.push(HEX[(b & 15) as usize] as char);
        }
        s
    }

    pub fn dxfstr(&self) -> String {
        format!("{:>3}\n{}\n", self.code, self.to_hex_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tag_dxfstr_shapes() {
        assert_eq!(DxfTag::new(1, TagValue::Str("text".into())).dxfstr(), "  1\ntext\n");
        assert_eq!(DxfTag::new(70, TagValue::Int(5)).dxfstr(), " 70\n5\n");
        assert_eq!(
            DxfTag::new(40, TagValue::Float(2.5)).dxfstr(),
            " 40\n2.5\n"
        );
    }

    #[test]
    fn cast_table() {
        assert_eq!(cast_tag_value(70, &json!("5")), Ok(TagValue::Int(5)));
        assert_eq!(cast_tag_value(40, &json!("2.5")), Ok(TagValue::Float(2.5)));
        assert_eq!(cast_tag_value(1, &json!(5)), Ok(TagValue::Str("5".into())));
        assert_eq!(cast_tag_value(290, &json!("1")), Ok(TagValue::Int(1)));
        assert_eq!(cast_tag_value(90, &json!("17")), Ok(TagValue::Int(17)));
    }

    #[test]
    fn xcode_mapping() {
        assert_eq!(get_xcode_for(3), 1000);
        assert_eq!(get_xcode_for(70), 1070);
        assert_eq!(get_xcode_for(40), 1040);
        assert_eq!(get_xcode_for(5), 1005);
        assert_eq!(get_xcode_for(344), 1005);
    }

    #[test]
    fn handle_validation() {
        assert!(is_valid_handle(&json!("0")));
        assert!(is_valid_handle(&json!("ABBA")));
        assert!(!is_valid_handle(&json!("X")));
        assert!(!is_valid_handle(&json!("")));
        assert!(!is_valid_handle(&Value::Null));
        assert!(!is_valid_handle(&json!(1)));
    }

    #[test]
    fn vertex_strings() {
        let v = DxfVertex::new(10, vec![1.0, 2.0, 3.0]);
        assert_eq!(v.dxfstr(), " 10\n1.0\n 20\n2.0\n 30\n3.0\n");
        let tags = DxfVertex::new(10, vec![4.5, 5.5]).dxftags();
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[1].code, 20);
    }

    #[test]
    fn binary_roundtrip() {
        let t = DxfBinaryTag::from_hex(310, "0a0b").unwrap();
        assert_eq!(t.to_hex_string(), "0A0B");
        assert_eq!(t.dxfstr(), "310\n0A0B\n");
        assert!(DxfBinaryTag::from_hex(310, "zz").is_err());
    }
}
