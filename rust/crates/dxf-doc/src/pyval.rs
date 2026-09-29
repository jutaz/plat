//! Minimal model of the Python values HEADER variables and custom
//! properties can hold, with the `str()`/`repr()`/`==` behaviour the
//! exporter and the oracle rely on.

use dxf_codec::pynum::py_float_repr;
use dxf_codec::text::CompiledItem;
use dxf_codec::TagValue;
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub enum PyVal {
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    None,
    List(Vec<PyVal>),
    Tuple(Vec<PyVal>),
    Bytes(Vec<u8>),
}

/// Python exception type names the bridge compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyErr {
    DxfStructureError,
    DxfValueError,
    DxfKeyError,
    DxfAttributeError,
    KeyError,
    ValueError,
    TypeError,
    AttributeError,
    IndexError,
    StopIteration,
    OverflowError,
    AssertionError,
    /// Any other exception type, carried by its Python name (front-end
    /// errors such as `OSError` or `UnicodeDecodeError`).
    Named(&'static str),
    /// A Python behaviour the bridge does not model; never matches an oracle.
    Unsupported,
}

impl std::fmt::Display for PyErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::DxfStructureError => "DXFStructureError",
            Self::DxfValueError => "DXFValueError",
            Self::DxfKeyError => "DXFKeyError",
            Self::DxfAttributeError => "DXFAttributeError",
            Self::KeyError => "KeyError",
            Self::ValueError => "ValueError",
            Self::TypeError => "TypeError",
            Self::AttributeError => "AttributeError",
            Self::IndexError => "IndexError",
            Self::StopIteration => "StopIteration",
            Self::OverflowError => "OverflowError",
            Self::AssertionError => "AssertionError",
            Self::Named(name) => name,
            Self::Unsupported => "Unsupported",
        })
    }
}

impl std::error::Error for PyErr {}

impl From<dxf_codec::tagger::LoadError> for PyErr {
    fn from(e: dxf_codec::tagger::LoadError) -> Self {
        use dxf_codec::tagger::LoadError as L;
        match e {
            L::DxfStructure => PyErr::DxfStructureError,
            L::Value => PyErr::ValueError,
            L::Overflow => PyErr::OverflowError,
            L::Index => PyErr::IndexError,
            L::StructError => PyErr::Named("error"),
            L::UnicodeDecode => PyErr::Named("UnicodeDecodeError"),
            L::StopIteration => PyErr::StopIteration,
            L::Os => PyErr::Named("OSError"),
            L::Type => PyErr::TypeError,
            L::Attribute => PyErr::AttributeError,
            L::Hex => PyErr::Named("Error"),
        }
    }
}

impl From<dxf_codec::text::CompileError> for PyErr {
    fn from(e: dxf_codec::text::CompileError) -> Self {
        use dxf_codec::text::CompileError as C;
        match e {
            C::ValueError => PyErr::ValueError,
            C::IndexError => PyErr::IndexError,
            // binascii.Error prints as "Error"
            C::Hex => PyErr::Named("Error"),
        }
    }
}

impl From<dxf_codec::xtags::XError> for PyErr {
    fn from(e: dxf_codec::xtags::XError) -> Self {
        use dxf_codec::xtags::XError as X;
        match e {
            X::Structure => PyErr::DxfStructureError,
            X::Value => PyErr::DxfValueError,
            X::Key => PyErr::DxfKeyError,
            X::Index => PyErr::IndexError,
        }
    }
}

impl PyVal {
    pub fn from_json(v: &Value) -> Result<PyVal, PyErr> {
        Ok(match v {
            Value::Null => PyVal::None,
            Value::Bool(b) => PyVal::Bool(*b),
            Value::String(s) => PyVal::Str(s.clone()),
            Value::Number(n) => match n.as_i64() {
                Some(i) => PyVal::Int(i),
                None => PyVal::Float(n.as_f64().ok_or(PyErr::Unsupported)?),
            },
            Value::Array(items) => {
                PyVal::List(items.iter().map(PyVal::from_json).collect::<Result<_, _>>()?)
            }
            // {"float": "inf"} carries floats JSON cannot express
            Value::Object(map) => {
                if let Some(text) = map.get("float").and_then(Value::as_str) {
                    PyVal::Float(dxf_codec::pynum::py_float_parse(text).ok_or(PyErr::Unsupported)?)
                } else if let Some(Value::Array(items)) = map.get("tuple") {
                    PyVal::Tuple(items.iter().map(PyVal::from_json).collect::<Result<_, _>>()?)
                } else {
                    return Err(PyErr::Unsupported);
                }
            }
        })
    }

    /// Type-tagged view compared against the oracle: `[type, payload]`,
    /// with numbers carried as their `repr` so `1` and `1.0` differ and
    /// non-finite floats survive JSON.
    pub fn to_typed_json(&self) -> Value {
        match self {
            PyVal::Str(s) => json!(["str", s]),
            PyVal::Int(i) => json!(["int", i.to_string()]),
            PyVal::Float(x) => json!(["float", py_float_repr(*x)]),
            PyVal::Bool(b) => json!(["bool", if *b { "True" } else { "False" }]),
            PyVal::None => json!(["none", ""]),
            PyVal::List(items) => {
                json!(["list", items.iter().map(PyVal::to_typed_json).collect::<Vec<_>>()])
            }
            PyVal::Tuple(items) => {
                json!(["tuple", items.iter().map(PyVal::to_typed_json).collect::<Vec<_>>()])
            }
            PyVal::Bytes(b) => {
                let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
                json!(["bytes", hex])
            }
        }
    }

    /// `value[index]` for non-negative `index`.
    pub fn index(&self, index: usize) -> Result<PyVal, PyErr> {
        match self {
            PyVal::List(items) | PyVal::Tuple(items) => {
                items.get(index).cloned().ok_or(PyErr::IndexError)
            }
            PyVal::Str(s) => s
                .chars()
                .nth(index)
                .map(|c| PyVal::Str(c.to_string()))
                .ok_or(PyErr::IndexError),
            PyVal::Bytes(b) => b.get(index).map(|x| PyVal::Int(*x as i64)).ok_or(PyErr::IndexError),
            _ => Err(PyErr::TypeError),
        }
    }

    pub fn from_tag_value(v: &TagValue) -> PyVal {
        match v {
            TagValue::Str(s) => PyVal::Str(s.clone()),
            TagValue::Int(i) => PyVal::Int(*i),
            TagValue::Float(x) => PyVal::Float(*x),
        }
    }

    /// The `(code, value)` a compiled tag carries.
    pub fn from_item(item: &CompiledItem) -> (i32, PyVal) {
        match item {
            CompiledItem::Tag(t) => (t.code, PyVal::from_tag_value(&t.value)),
            CompiledItem::Vertex(v) => (
                v.code,
                PyVal::Tuple(v.coords.iter().map(|x| PyVal::Float(*x)).collect()),
            ),
            CompiledItem::Binary(b) => (b.code, PyVal::Bytes(b.data.clone())),
        }
    }

    pub fn is_none(&self) -> bool {
        matches!(self, PyVal::None)
    }

    /// `str(value)`.
    pub fn py_str(&self) -> String {
        match self {
            PyVal::Str(s) => s.clone(),
            other => other.py_repr(),
        }
    }

    /// `repr(value)`; string escaping is exact for ASCII and treats every
    /// other character as printable (documented approximation).
    pub fn py_repr(&self) -> String {
        match self {
            PyVal::Str(s) => repr_text(s.chars().map(|c| c as u32), false),
            PyVal::Int(i) => i.to_string(),
            PyVal::Float(x) => py_float_repr(*x),
            PyVal::Bool(true) => "True".to_string(),
            PyVal::Bool(false) => "False".to_string(),
            PyVal::None => "None".to_string(),
            PyVal::List(items) => {
                format!("[{}]", items.iter().map(PyVal::py_repr).collect::<Vec<_>>().join(", "))
            }
            PyVal::Tuple(items) => match items.len() {
                1 => format!("({},)", items[0].py_repr()),
                _ => format!("({})", items.iter().map(PyVal::py_repr).collect::<Vec<_>>().join(", ")),
            },
            PyVal::Bytes(b) => format!("b{}", repr_text(b.iter().map(|x| *x as u32), true)),
        }
    }

    /// Python `==` between the modelled values (numbers compare by value).
    pub fn py_eq(&self, other: &PyVal) -> bool {
        match (self.number(), other.number()) {
            (Some(a), Some(b)) => return a == b,
            (Some(_), None) | (None, Some(_)) => return false,
            (None, None) => {}
        }
        match (self, other) {
            (PyVal::Str(a), PyVal::Str(b)) => a == b,
            (PyVal::None, PyVal::None) => true,
            (PyVal::Bytes(a), PyVal::Bytes(b)) => a == b,
            (PyVal::List(a), PyVal::List(b)) | (PyVal::Tuple(a), PyVal::Tuple(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.py_eq(y))
            }
            _ => false,
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            PyVal::Int(i) => Some(*i as f64),
            PyVal::Float(x) => Some(*x),
            PyVal::Bool(b) => Some(*b as i64 as f64),
            _ => None,
        }
    }

    /// Elements produced by iterating the value (`for coord in value`).
    pub fn iterate(&self) -> Result<Vec<PyVal>, PyErr> {
        match self {
            PyVal::List(items) | PyVal::Tuple(items) => Ok(items.clone()),
            PyVal::Str(s) => Ok(s.chars().map(|c| PyVal::Str(c.to_string())).collect()),
            PyVal::Bytes(b) => Ok(b.iter().map(|x| PyVal::Int(*x as i64)).collect()),
            _ => Err(PyErr::TypeError),
        }
    }
}

fn repr_text(chars: impl Iterator<Item = u32> + Clone, bytes: bool) -> String {
    let has_single = chars.clone().any(|c| c == '\'' as u32);
    let has_double = chars.clone().any(|c| c == '"' as u32);
    let quote = if has_single && !has_double { '"' } else { '\'' };
    let mut out = String::new();
    out.push(quote);
    for c in chars {
        match c {
            c if c == quote as u32 || c == '\\' as u32 => {
                out.push('\\');
                out.push(char::from_u32(c).expect("ascii"));
            }
            0x0a => out.push_str("\\n"),
            0x0d => out.push_str("\\r"),
            0x09 => out.push_str("\\t"),
            c if c < 0x20 || c == 0x7f || (bytes && c >= 0x80) || (0x80..0xa0).contains(&c) => {
                out.push_str(&format!("\\x{c:02x}"));
            }
            c => out.push(char::from_u32(c).expect("valid scalar")),
        }
    }
    out.push(quote);
    out
}

/// `int(value)`.
pub fn py_int(v: &PyVal) -> Result<i64, PyErr> {
    match v {
        PyVal::Int(i) => Ok(*i),
        PyVal::Bool(b) => Ok(*b as i64),
        PyVal::Float(x) if x.is_nan() => Err(PyErr::ValueError),
        PyVal::Float(x) if x.is_infinite() => Err(PyErr::OverflowError),
        // beyond i64 Python produces a bigint, which the port does not model
        PyVal::Float(x) if x.abs() >= 9.2e18 => Err(PyErr::Unsupported),
        PyVal::Float(x) => Ok(*x as i64),
        PyVal::Str(s) => dxf_codec::pynum::py_int_parse(s).ok_or(PyErr::ValueError),
        _ => Err(PyErr::TypeError),
    }
}

/// Element conversion of `array("d", ...)`: real numbers only.
pub fn array_double(v: &PyVal) -> Result<f64, PyErr> {
    match v {
        PyVal::Int(i) => Ok(*i as f64),
        PyVal::Bool(b) => Ok(*b as i64 as f64),
        PyVal::Float(x) => Ok(*x),
        _ => Err(PyErr::TypeError),
    }
}

/// `float(value)`.
pub fn py_float(v: &PyVal) -> Result<f64, PyErr> {
    match v {
        PyVal::Int(i) => Ok(*i as f64),
        PyVal::Bool(b) => Ok(*b as i64 as f64),
        PyVal::Float(x) => Ok(*x),
        PyVal::Str(s) => dxf_codec::pynum::py_float_parse(s).ok_or(PyErr::ValueError),
        _ => Err(PyErr::TypeError),
    }
}
