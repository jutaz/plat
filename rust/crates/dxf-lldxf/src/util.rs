//! Argument helpers; `Err` carries the Python exception type name.

use dxf_codec::pynum::py_float_repr;
use serde_json::Value;

pub type R = Result<Value, String>;

pub fn fail<T>(name: &str) -> Result<T, String> {
    Err(name.to_string())
}

pub fn arr(v: &Value) -> Result<&Vec<Value>, String> {
    v.as_array().ok_or_else(|| "TypeError".to_string())
}

pub fn int(v: &Value) -> Result<i64, String> {
    match v {
        Value::Bool(b) => Ok(*b as i64),
        _ => v.as_i64().ok_or_else(|| "TypeError".to_string()),
    }
}

pub fn num(v: &Value) -> Result<f64, String> {
    match v {
        Value::Bool(b) => Ok(*b as i64 as f64),
        Value::Number(n) => n.as_f64().ok_or_else(|| "TypeError".to_string()),
        _ => fail("TypeError"),
    }
}

pub fn text(v: &Value) -> Result<&str, String> {
    v.as_str().ok_or_else(|| "TypeError".to_string())
}

pub fn is_int(v: &Value) -> bool {
    matches!(v, Value::Number(n) if n.is_i64() || n.is_u64())
}

/// Python `str(value)` for JSON scalars.
pub fn pystr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => py_float_repr(n.as_f64().unwrap_or(f64::NAN)),
        },
        other => other.to_string(),
    }
}

pub fn pair(code: i64, value: Value) -> Value {
    Value::Array(vec![Value::from(code), value])
}

/// Python `"%3d\n%s\n" % (code, value)`.
pub fn strtag(code: i64, value: &str) -> String {
    format!("{code:>3}\n{value}\n")
}
