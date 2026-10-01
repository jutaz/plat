//! `lldxf.packedtags`: `TagList`, `TagArray` and `VertexArray`.
//!
//! Stateful objects are driven by op-scripts. Numpy quirks are mirrored:
//! deleting vertices re-creates the array flat (`np.array([])`, shape `(0,)`),
//! which later breaks `transform()` and the concatenation inside `insert()`;
//! `del a[-1]` matches no index; `clone()` raises on the ambiguous truth value
//! of an ndarray. Nested data deeper than 2 dimensions is not modelled.

use crate::util::*;
use dxf_math::mat4::Matrix44;
use serde_json::{json, Value};

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "vertex_array_script" => vertex_script(&a[0], &a[1], &a[2]),
        "tag_array_script" => array_script(&a[0], &a[1], &a[2]),
        "tag_list_script" => list_script(&a[0], &a[1]),
        "tag_list_from_tags" => list_from_tags(&a[0], &a[1]),
        _ => return None,
    })
}

fn error(name: &str) -> Value {
    json!({ "error": name })
}

fn truthy_list(v: &Value) -> bool {
    matches!(v, Value::Array(a) if !a.is_empty())
}

fn opt_int(v: Option<&Value>) -> Result<Option<i64>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(x) => int(x).map(Some),
    }
}

/// `range(*slice(start, stop, step).indices(n))`.
fn slice_indices(n: i64, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Result<Vec<usize>, String> {
    let step = step.unwrap_or(1);
    if step == 0 {
        return fail("ValueError");
    }
    let (lower, upper) = if step < 0 { (-1, n - 1) } else { (0, n) };
    let clamp = |v: Option<i64>, default: i64| match v {
        None => default,
        Some(x) if x < 0 => (x + n).max(lower),
        Some(x) => x.min(upper),
    };
    let (start, stop) = if step < 0 {
        (clamp(start, upper), clamp(stop, lower))
    } else {
        (clamp(start, lower), clamp(stop, upper))
    };
    let mut out = Vec::new();
    let mut i = start;
    while (step > 0 && i < stop) || (step < 0 && i > stop) {
        out.push(i as usize);
        i += step;
    }
    Ok(out)
}

// ---------------------------------------------------------------- numpy input

fn numpy_leaf(v: &Value) -> Result<f64, String> {
    match v {
        Value::Null => Ok(f64::NAN),
        Value::Bool(_) | Value::Number(_) => num(v),
        _ => fail("ValueError"),
    }
}

/// Shape and flat data of `np.array(value, dtype=float64)`.
fn numpy_array(v: &Value) -> Result<(Vec<usize>, Vec<f64>), String> {
    let Value::Array(items) = v else {
        return Ok((vec![], vec![numpy_leaf(v)?]));
    };
    if items.is_empty() {
        return Ok((vec![0], vec![]));
    }
    let mut shape: Option<Vec<usize>> = None;
    let mut data = Vec::new();
    for item in items {
        let (child_shape, child_data) = numpy_array(item)?;
        match &shape {
            None => shape = Some(child_shape),
            Some(s) if *s != child_shape => return fail("ValueError"),
            Some(_) => {}
        }
        data.extend(child_data);
    }
    let mut full = vec![items.len()];
    full.extend(shape.unwrap_or_default());
    Ok((full, data))
}

fn to_rows(v: &Value, size: usize, shape_error: &str) -> Result<Vec<Vec<f64>>, String> {
    let (shape, data) = numpy_array(v)?;
    if shape.len() < 2 {
        return fail("IndexError");
    }
    if shape.len() != 2 || shape[1] != size {
        return fail(shape_error);
    }
    Ok(data.chunks(size).map(|c| c.to_vec()).collect())
}

// --------------------------------------------------------------- VertexArray

struct Vertices {
    size: usize,
    rows: Vec<Vec<f64>>,
    /// `np.array([])` with shape `(0,)` instead of `(0, size)`.
    flat: bool,
}

fn rows_json(rows: &[Vec<f64>]) -> Value {
    Value::Array(rows.iter().map(|r| json!(r)).collect())
}

fn point(v: &Value, size: usize) -> Result<Vec<f64>, String> {
    let items = arr(v)?;
    if items.len() != size {
        return fail("ValueError");
    }
    items.iter().map(numpy_leaf).collect()
}

impl Vertices {
    fn new(size: usize, data: &Value) -> Result<Self, String> {
        let rows = if truthy_list(data) { to_rows(data, size, "TypeError")? } else { vec![] };
        Ok(Self { size, rows, flat: false })
    }

    fn len(&self) -> i64 {
        self.rows.len() as i64
    }

    fn at(&self, index: i64) -> Result<usize, String> {
        let i = if index < 0 { index + self.len() } else { index };
        if (0..self.len()).contains(&i) {
            Ok(i as usize)
        } else {
            fail("IndexError")
        }
    }

    fn delete(&mut self, doomed: &[usize]) {
        let survivors: Vec<Vec<f64>> =
            self.rows.iter().enumerate().filter(|(i, _)| !doomed.contains(i)).map(|(_, r)| r.clone()).collect();
        self.flat = survivors.is_empty();
        self.rows = survivors;
    }

    fn extend_rows(&mut self, rows: Vec<Vec<f64>>) {
        self.flat = false;
        self.rows.extend(rows);
    }

    fn insert(&mut self, pos: i64, p: &Value) -> Result<(), String> {
        let p = point(p, self.size)?;
        if self.rows.is_empty() {
            let was_flat = self.flat;
            self.extend_rows(vec![p]);
            // The concatenation uses the old 1-D `values`, which fails.
            return if was_flat { fail("ValueError") } else { Ok(()) };
        }
        let n = self.len();
        let at = if pos < 0 { (pos + n).max(0) } else { pos.min(n) } as usize;
        self.rows.insert(at, p);
        Ok(())
    }

    fn transform(&mut self, m: &Value) -> Result<(), String> {
        let m = Matrix44::from_slice(&arr(m)?.iter().map(num).collect::<Result<Vec<_>, _>>()?)
            .map_err(|e| e.to_string())?;
        if !matches!(self.size, 2 | 3) {
            return Ok(());
        }
        if self.flat {
            return fail("IndexError");
        }
        let k = m.as_array();
        for r in &mut self.rows {
            if self.size == 2 {
                let (x, y) = (r[0], r[1]);
                r[0] = x * k[0] + y * k[4] + k[12];
                r[1] = x * k[1] + y * k[5] + k[13];
            } else {
                let t = m.transform(r[0], r[1], r[2]);
                r.copy_from_slice(&t);
            }
        }
        Ok(())
    }

    fn export(&self, code: i64) -> Value {
        let mut out = Vec::new();
        for v in &self.rows {
            out.push(pair(code, json!(v[0])));
            out.push(pair(code + 10, json!(v[1])));
            if v.len() > 2 {
                out.push(pair(code + 20, json!(v[2])));
            }
        }
        Value::Array(out)
    }

    fn apply(&mut self, op: &str, args: &[Value]) -> R {
        let ok = Ok(Value::Null);
        match op {
            "len" => Ok(json!(self.len())),
            "get" => {
                let i = self.at(int(&args[0])?)?;
                Ok(json!(self.rows[i]))
            }
            "slice" => {
                let idx = slice_indices(
                    self.len(),
                    opt_int(args.first())?,
                    opt_int(args.get(1))?,
                    opt_int(args.get(2))?,
                )?;
                Ok(Value::Array(idx.iter().map(|i| json!(self.rows[*i])).collect()))
            }
            "iter" | "values" => Ok(rows_json(&self.rows)),
            "set" => {
                let i = self.at(int(&args[0])?)?;
                self.rows[i] = point(&args[1], self.size)?;
                ok
            }
            "setslice" => fail("TypeError"),
            "del" => {
                let doomed = [int(&args[0])?];
                self.delete(&doomed.iter().filter(|i| **i >= 0).map(|i| *i as usize).collect::<Vec<_>>());
                ok
            }
            "delslice" => {
                let idx = slice_indices(
                    self.len(),
                    opt_int(args.first())?,
                    opt_int(args.get(1))?,
                    opt_int(args.get(2))?,
                )?;
                self.delete(&idx);
                ok
            }
            "insert" => self.insert(int(&args[0])?, &args[1]).map(|_| Value::Null),
            "append" => {
                let p = point(&args[0], self.size)?;
                self.extend_rows(vec![p]);
                ok
            }
            "extend" => {
                let rows = to_rows(&args[0], self.size, "ValueError")?;
                if self.rows.is_empty() {
                    self.flat = false;
                    self.rows = rows;
                } else {
                    self.extend_rows(rows);
                }
                ok
            }
            "clear" => {
                self.rows.clear();
                self.flat = false;
                ok
            }
            "replace" => {
                self.rows = to_rows(&args[0], self.size, "ValueError")?;
                self.flat = false;
                ok
            }
            "transform" => self.transform(&args[0]).map(|_| Value::Null),
            "transform_ucs" => {
                let o = arr(&args[0])?;
                let origin = [num(&o[0])?, num(&o[1])?, num(&o[2])?];
                let m = Matrix44::ucs([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], origin);
                self.transform(&json!(m.as_array())).map(|_| Value::Null)
            }
            // `data or []` / `if data:` on an ndarray is ambiguous.
            "clone" => fail("ValueError"),
            "export" => Ok(self.export(int(&args[0])?)),
            _ => panic!("unknown vertex op {op}"),
        }
    }
}

fn vertex_script(size: &Value, data: &Value, ops: &Value) -> R {
    let mut v = match Vertices::new(int(size)? as usize, data) {
        Ok(v) => v,
        Err(e) => return Ok(error(&e)),
    };
    let mut out = Vec::new();
    for op in arr(ops)? {
        let op = arr(op)?;
        let name = text(&op[0])?;
        out.push(v.apply(name, &op[1..]).unwrap_or_else(|e| error(&e)));
    }
    Ok(Value::Array(out))
}

// ------------------------------------------------------------------ TagArray

#[derive(Clone, Copy)]
enum Dtype {
    Int,
    Ushort,
    Double,
}

fn dtype_of(v: &Value) -> Result<Dtype, String> {
    match text(v)? {
        "i" => Ok(Dtype::Int),
        "H" => Ok(Dtype::Ushort),
        "d" => Ok(Dtype::Double),
        _ => fail("ValueError"),
    }
}

/// `array(typecode, values)`.
fn make_array(dtype: Dtype, values: &Value) -> Result<Vec<Value>, String> {
    let Value::Array(items) = values else {
        return Ok(vec![]);
    };
    let mut out = Vec::new();
    for item in items {
        let element = match (dtype, item) {
            (Dtype::Double, Value::Bool(_) | Value::Number(_)) => json!(num(item)?),
            (Dtype::Int | Dtype::Ushort, Value::Bool(b)) => json!(*b as i64),
            (Dtype::Int | Dtype::Ushort, Value::Number(n)) if n.is_i64() => {
                let x = n.as_i64().unwrap_or_default();
                let range = match dtype {
                    Dtype::Int => i32::MIN as i64..=i32::MAX as i64,
                    _ => 0..=u16::MAX as i64,
                };
                if !range.contains(&x) {
                    return fail("OverflowError");
                }
                json!(x)
            }
            _ => return fail("TypeError"),
        };
        out.push(element);
    }
    Ok(out)
}

fn array_script(dtype: &Value, data: &Value, ops: &Value) -> R {
    let dtype = dtype_of(dtype)?;
    let mut values = match make_array(dtype, data) {
        Ok(v) => v,
        Err(e) => return Ok(error(&e)),
    };
    let mut out = Vec::new();
    for op in arr(ops)? {
        let op = arr(op)?;
        let res = match text(&op[0])? {
            "values" => Ok(json!(values)),
            "clone" => Ok(json!({"values": values, "independent": true})),
            "set_values" => make_array(dtype, &op[1]).map(|v| {
                values = v;
                Value::Null
            }),
            _ => {
                values.clear();
                Ok(Value::Null)
            }
        };
        out.push(res.unwrap_or_else(|e| error(&e)));
    }
    Ok(Value::Array(out))
}

// ------------------------------------------------------------------- TagList

fn list_script(data: &Value, ops: &Value) -> R {
    let mut values: Vec<Value> = if truthy_list(data) { arr(data)?.clone() } else { vec![] };
    let mut out = Vec::new();
    for op in arr(ops)? {
        out.push(match text(&arr(op)?[0])? {
            "values" => json!(values),
            "clone" => json!({"values": values, "independent": true}),
            _ => {
                values.clear();
                Value::Null
            }
        });
    }
    Ok(Value::Array(out))
}

fn list_from_tags(tags: &Value, code: &Value) -> R {
    let code = int(code)?;
    let mut out = Vec::new();
    for tag in arr(tags)? {
        let t = arr(tag)?;
        if int(&t[0])? == code {
            out.push(t[1].clone());
        }
    }
    Ok(Value::Array(out))
}
