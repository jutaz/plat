//! Port of `ezdxf.zoom` as a pure computation: the result is the viewport
//! state the oracle would write (modelspace `*Active` VPORT center/height,
//! paperspace main viewport center/width/height). `None` = layout unchanged.

use dxf_math::bbox::BBox;
use serde_json::{json, Value};

type R<T> = Result<T, String>;

fn num(v: &Value) -> R<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

fn pair(v: Option<&Value>) -> R<(f64, f64)> {
    let a = v.and_then(|a| a.as_array()).ok_or("TypeError")?;
    if a.len() < 2 {
        return Err("IndexError".into());
    }
    Ok((num(&a[0])?, num(&a[1])?))
}

/// `guess_height`: expected aspect ratio 16:10.
fn guess_height(size: (f64, f64)) -> f64 {
    (size.0 / 2.0).max(size.1)
}

fn center_op(paperspace: bool, center: (f64, f64), size: (f64, f64)) -> Value {
    if paperspace {
        json!({"center": [center.0, center.1], "width": size.0, "height": size.1})
    } else {
        json!({"center": [center.0, center.1], "height": guess_height(size)})
    }
}

fn entity_extents(spec: &Value, blocks: &Value) -> R<BBox> {
    let mut case = json!({"id": 0, "ty": "extents", "fast": true, "entities": [spec]});
    if !blocks.is_null() {
        case["blocks"] = blocks.clone();
    }
    let res = dxf_entity::extents::run(&case);
    if let Some(e) = res["value"].get("error").and_then(|e| e.as_str()) {
        return Err(e.to_string());
    }
    let ok = &res["value"]["ok"];
    if ok.is_null() {
        return Ok(BBox::empty(3));
    }
    let p = |v: &Value| -> R<[f64; 3]> { Ok([num(&v[0])?, num(&v[1])?, num(&v[2])?]) };
    Ok(BBox::new(3, &[p(&ok[0])?, p(&ok[1])?]))
}

pub fn run_inner(case: &Value) -> R<Value> {
    let paperspace = case.get("layout").and_then(|l| l.as_str()) == Some("paperspace");
    let ty = case.get("ty").and_then(|t| t.as_str()).unwrap_or("");
    let factor = case.get("factor").map(num).transpose()?.unwrap_or(1.0);
    let blocks = case.get("blocks").cloned().unwrap_or(Value::Null);
    match ty {
        "center" => Ok(center_op(paperspace, pair(case.get("point"))?, pair(case.get("size"))?)),
        "window" => {
            let (a, b) = (pair(case.get("p1"))?, pair(case.get("p2"))?);
            let bb = BBox::new(2, &[[a.0, a.1, 0.0], [b.0, b.1, 0.0]]);
            let (c, s) = (bb.center(), bb.size());
            Ok(center_op(paperspace, (c[0], c[1]), (s[0], s[1])))
        }
        "extents" | "objects" => {
            let specs = case.get("entities").and_then(|e| e.as_array()).ok_or("TypeError")?;
            let mut acc = BBox::empty(3);
            for spec in specs {
                let in_layout = spec.get("in_layout").and_then(|b| b.as_bool()).unwrap_or(true);
                if ty == "objects" && !in_layout {
                    continue;
                }
                let b = entity_extents(spec, &blocks)?;
                if b.has_data() {
                    acc.extend(&[b.min, b.max]);
                }
            }
            if !acc.has_data() {
                return Ok(Value::Null);
            }
            let (c, s) = (acc.center(), acc.size());
            Ok(center_op(paperspace, (c[0], c[1]), (s[0] * factor, s[1] * factor)))
        }
        _ => Err("ValueError".into()),
    }
}
