//! `Insert.grid` / `mcount` / `multi_insert` property level port (test_213).

use dxf_math::Vec3;
use serde_json::{json, Value};

type Res = Result<Value, String>;

fn pair(v: &Value) -> Result<(Value, Value), String> {
    match v.as_array() {
        Some(a) if a.len() == 2 => Ok((a[0].clone(), a[1].clone())),
        Some(_) => Err("DXFValueError".into()),
        None => Err("TypeError".into()),
    }
}

fn point(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    Some(Vec3::from_xyz(n(0), n(1), n(2)))
}

fn xyz(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn insert_case(case: &Value) -> Res {
    let (mut rows, mut cols, mut row_sp, mut col_sp) = (1_i64, 1_i64, 0.0_f64, 0.0_f64);
    if let Some(size) = case.get("size") {
        let (r, c) = pair(size)?;
        rows = r.as_i64().ok_or("TypeError")?;
        cols = c.as_i64().ok_or("TypeError")?;
        if let Some(spacing) = case.get("spacing") {
            let (rs, cs) = pair(spacing)?;
            row_sp = rs.as_f64().ok_or("TypeError")?;
            col_sp = cs.as_f64().ok_or("TypeError")?;
        }
    }
    let rotation = case.get("rotation").and_then(Value::as_f64).unwrap_or(0.0);
    let mcount = (if row_sp != 0.0 { rows } else { 1 }) * (if col_sp != 0.0 { cols } else { 1 });
    let origin = case.get("insert").and_then(point);
    let attribs: Vec<Vec3> = case
        .get("attribs")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(point).collect())
        .unwrap_or_default();

    let mut items = Vec::new();
    let mut done: Vec<(f64, f64)> = Vec::new();
    let (rows, cols) = if mcount > 1 { (rows, cols) } else { (0, 0) };
    for row in 0..rows {
        for col in 0..cols {
            let mut offset = Vec3::from_xyz(col as f64 * col_sp, row as f64 * row_sp, 0.0);
            if done.contains(&(offset.x, offset.y)) {
                continue;
            }
            done.push((offset.x, offset.y));
            if rotation != 0.0 {
                let flat = Vec3::from_xyz(offset.x, offset.y, 0.0);
                let r = Vec3::from_angle(flat.angle() + rotation.to_radians(), flat.magnitude());
                offset = Vec3::from_xyz(r.x, r.y, offset.z);
            }
            let base = origin.ok_or("TypeError")?;
            items.push(json!({
                "insert": xyz(base.add(offset)),
                "attribs": attribs.iter().map(|a| xyz(a.add(offset))).collect::<Vec<_>>(),
                "has_grid_attribs": false,
            }));
        }
    }
    Ok(json!({"mcount": mcount, "items": items}))
}

pub fn run(case: &Value) -> Value {
    let id = case.get("id").cloned().unwrap_or(Value::Null);
    let r = match case.get("ty").and_then(Value::as_str).unwrap_or("") {
        "insert_grid" => insert_case(case),
        _ => Err("ValueError".into()),
    };
    let value = match r {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    };
    json!({"id": id, "value": value})
}
