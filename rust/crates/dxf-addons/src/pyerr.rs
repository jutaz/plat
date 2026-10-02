//! Python exception names crossing the JSON bridge.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyErr {
    Value,
    Type,
    Index,
    ZeroDivision,
    Assertion,
    JsonDecode,
}

impl PyErr {
    pub fn name(self) -> &'static str {
        match self {
            PyErr::Value => "ValueError",
            PyErr::Type => "TypeError",
            PyErr::Index => "IndexError",
            PyErr::ZeroDivision => "ZeroDivisionError",
            PyErr::Assertion => "AssertionError",
            PyErr::JsonDecode => "JSONDecodeError",
        }
    }
}

pub type PyResult<T> = Result<T, PyErr>;

/// CPython 3.12 `sum()` over floats (starting from int 0): the first float is
/// added to the int, the rest use Neumaier compensated summation.
pub fn py_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut it = values.into_iter();
    let first = match it.next() {
        None => return 0.0,
        Some(v) => 0.0 + v,
    };
    let (mut f, mut c) = (first, 0.0f64);
    for x in it {
        let t = f + x;
        if f.abs() >= x.abs() {
            c += (f - t) + x;
        } else {
            c += (x - t) + f;
        }
        f = t;
    }
    if c != 0.0 && c.is_finite() {
        f += c;
    }
    f
}
