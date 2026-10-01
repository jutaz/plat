use crate::render_small::linetypes::LineTypeRenderer;
use crate::render_small::random_path::{random_2d_path, random_3d_path, PyRandom};
use crate::render_small::shape::Shape2d;
use dxf_math::Vec3;
use serde_json::{json, Value};

fn num(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn int(v: &Value) -> i64 {
    v.as_i64().expect("int")
}

fn pt2(v: &Value) -> (f64, f64) {
    let a = v.as_array().expect("pair");
    (num(&a[0]), num(&a[1]))
}

fn pts2(v: &Value) -> Vec<(f64, f64)> {
    v.as_array().expect("points").iter().map(pt2).collect()
}

fn v3(v: &Value) -> Vec3 {
    let a = v.as_array().expect("triple");
    Vec3::from_xyz(num(&a[0]), num(&a[1]), num(&a[2]))
}

fn j2(p: (f64, f64)) -> Value {
    json!([p.0, p.1])
}

fn j3(p: Vec3) -> Value {
    json!([p.x, p.y, p.z])
}

fn err(name: &str) -> Value {
    json!({ "error": name })
}

fn opt_i(v: &Value) -> Option<i64> {
    v.as_i64()
}

fn shape_ops(a: &[Value]) -> Value {
    let mut s = Shape2d::new(&pts2(&a[0]));
    let mut results = vec![];
    for op in a[1].as_array().expect("ops") {
        let op = op.as_array().expect("op");
        let name = op[0].as_str().expect("op name");
        let r = match name {
            "translate" => {
                s.translate(pt2(&op[1]));
                Value::Null
            }
            "scale" => {
                s.scale(num(&op[1]), num(&op[2]));
                Value::Null
            }
            "scale_uniform" => {
                s.scale_uniform(num(&op[1]));
                Value::Null
            }
            "rotate" => {
                s.rotate(num(&op[1]), op.get(2).filter(|c| !c.is_null()).map(pt2));
                Value::Null
            }
            "rotate_rad" => {
                s.rotate_rad(num(&op[1]), op.get(2).filter(|c| !c.is_null()).map(pt2));
                Value::Null
            }
            "append" => {
                s.vertices.push(pt2(&op[1]));
                Value::Null
            }
            "extend" => {
                s.vertices.extend(pts2(&op[1]));
                Value::Null
            }
            "len" => json!(s.vertices.len()),
            "vertices" => json!(s.vertices.iter().map(|p| j2(*p)).collect::<Vec<_>>()),
            "get" => match s.get(int(&op[1])) {
                Ok(p) => j2(p),
                Err(e) => err(e),
            },
            "slice" => match s.slice(opt_i(&op[1]), opt_i(&op[2]), opt_i(&op[3])) {
                Ok(v) => json!(v.into_iter().map(j2).collect::<Vec<_>>()),
                Err(e) => err(e),
            },
            "offset" => match s.offset(num(&op[1]), op[2].as_bool().expect("bool")) {
                Ok(o) => json!(o.vertices.iter().map(|p| j2(*p)).collect::<Vec<_>>()),
                Err(e) => err(e),
            },
            "convex_hull" => match s.convex_hull() {
                Ok(o) => json!(o.vertices.iter().map(|p| j2(*p)).collect::<Vec<_>>()),
                Err(e) => err(e),
            },
            other => panic!("unknown shape op {other}"),
        };
        results.push(r);
    }
    Value::Array(results)
}

fn linetype_ops(a: &[Value]) -> Value {
    let dashes: Vec<f64> = a[0].as_array().expect("dashes").iter().map(num).collect();
    let mut r = LineTypeRenderer::new(&dashes);
    let seg = |s: Vec<(Vec3, Vec3)>| json!(s.into_iter().map(|(p, q)| json!([j3(p), j3(q)])).collect::<Vec<_>>());
    let mut results = vec![json!({ "is_solid": r.is_solid })];
    for op in a[1].as_array().expect("ops") {
        let op = op.as_array().expect("op");
        let v = match op[0].as_str().expect("op name") {
            "segment" => seg(r.line_segment(v3(&op[1]), v3(&op[2]))),
            "segments" => {
                let vs: Vec<Vec3> = op[1].as_array().expect("verts").iter().map(v3).collect();
                seg(r.line_segments(&vs))
            }
            other => panic!("unknown linetype op {other}"),
        };
        results.push(v);
    }
    Value::Array(results)
}

pub fn dispatch(fn_: &str, a: &[Value]) -> Option<Value> {
    Some(match fn_ {
        "shape_ops" => shape_ops(a),
        "linetype_ops" => linetype_ops(a),
        "random_2d_path" => {
            let mut rng = PyRandom::seed(a[0].as_u64().expect("seed") as u128);
            match random_2d_path(&mut rng, int(&a[1]), num(&a[2]), num(&a[3]), int(&a[4])) {
                Ok(v) => json!(v.into_iter().map(j2).collect::<Vec<_>>()),
                Err(e) => err(e),
            }
        }
        "random_3d_path" => {
            let mut rng = PyRandom::seed(a[0].as_u64().expect("seed") as u128);
            match random_3d_path(&mut rng, int(&a[1]), num(&a[2]), num(&a[3]), num(&a[4]), int(&a[5])) {
                Ok(v) => json!(v.into_iter().map(|p| json!([p.0, p.1, p.2])).collect::<Vec<_>>()),
                Err(e) => err(e),
            }
        }
        _ => return None,
    })
}
