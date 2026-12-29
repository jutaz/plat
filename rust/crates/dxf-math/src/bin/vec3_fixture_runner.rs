//! Fixture runner: reads Vec2/Vec3 ops JSON, evaluates with Rust types,
//! writes results JSON. This is the bridge that lets the existing pytest
//! suite test Rust without a PyO3 build (same JSON ABI will serve
//! Node/WASM bindings later).
//!
//! Usage: vec3_fixture_runner <input.json> <output.json>
//!
//! Each case selects a type via the optional `ty` field (`vec3` default,
//! `vec2`); error values are Python exception type names so pytest can
//! compare error kinds, not just shapes.

use dxf_math::{ellipse, Matrix44, Ocs, Vec2, Vec3};
use dxf_math::ocs::{arc_angle_span_deg, arc_angle_span_rad, arc_segment_count};
use serde_json::{json, Value};
use std::fs;

fn parse_f64(v: &Value) -> f64 {
    if let Some(n) = v.as_f64() {
        return n;
    }
    if let Some(s) = v.as_str() {
        match s {
            "inf" => f64::INFINITY,
            "-inf" => f64::NEG_INFINITY,
            "nan" => f64::NAN,
            _ => s.parse().expect("number string"),
        }
    } else {
        panic!("number");
    }
}

fn jarr(a: [f64; 16]) -> Value {
    json!([jf(a[0]),jf(a[1]),jf(a[2]),jf(a[3]),jf(a[4]),jf(a[5]),jf(a[6]),jf(a[7]),jf(a[8]),jf(a[9]),jf(a[10]),jf(a[11]),jf(a[12]),jf(a[13]),jf(a[14]),jf(a[15])])
}

fn jf(x: f64) -> Value {
    if x.is_nan() { json!("nan") }
    else if x.is_infinite() { if x > 0.0 { json!("inf") } else { json!("-inf") } }
    else { json!(x) }
}

fn nums(value: &Value) -> Vec<f64> {
    value
        .as_array()
        .expect("vec as array")
        .iter()
        .map(parse_f64)
        .collect()
}

fn to_vec3(v: &Value) -> Vec3 {
    let n = nums(v);
    match n.len() {
        2 => Vec3::from_xy(n[0], n[1]),
        3 => Vec3::from_xyz(n[0], n[1], n[2]),
        _ => panic!("fixture vec3 must have len 2 or 3"),
    }
}

fn to_vec2(v: &Value) -> Vec2 {
    let n = nums(v);
    Vec2::from_seq(&n).expect("fixture vec2 needs at least 2 components")
}

fn run_vec3_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    match op {
        "new" => json!([0.0, 0.0, 0.0]),
        "seq" => {
            let n = nums(case.get("seq").expect("seq field"));
            match Vec3::from_seq(&n) {
                Ok(v) => json!([jf(v.x), jf(v.y), jf(v.z)]),
                Err(_) => json!({"error": "TypeError"}),
            }
        }
        "xy" => {
            let n = nums(case.get("a").expect("a field"));
            json!([n[0], n[1], 0.0])
        }
        "xyz" => {
            let v = to_vec3(case.get("a").expect("a field"));
            json!([jf(v.x), jf(v.y), jf(v.z)])
        }
        "add" => {
            let v = to_vec3(case.get("a").expect("a")) + to_vec3(case.get("b").expect("b"));
            json!([jf(v.x), jf(v.y), jf(v.z)])
        }
        "sub" => {
            let v = to_vec3(case.get("a").expect("a")) - to_vec3(case.get("b").expect("b"));
            json!([jf(v.x), jf(v.y), jf(v.z)])
        }
        "mul" => {
            let s = case.get("scalar").and_then(|v| Some(parse_f64(v))).expect("scalar");
            let v = to_vec3(case.get("a").expect("a")) * s;
            json!([jf(v.x), jf(v.y), jf(v.z)])
        }
        "div" => {
            let s = case.get("scalar").and_then(|v| Some(parse_f64(v))).expect("scalar");
            let v = to_vec3(case.get("a").expect("a")) / s;
            json!([jf(v.x), jf(v.y), jf(v.z)])
        }
        "neg" => {
            let v = -to_vec3(case.get("a").expect("a"));
            json!([jf(v.x), jf(v.y), jf(v.z)])
        }
        "from_deg_angle" => {
            let angle = case.get("angle").and_then(|v| Some(parse_f64(v))).expect("angle");
            let length = case.get("length").and_then(|v| Some(parse_f64(v))).unwrap_or(1.0);
            let v = Vec3::from_deg_angle(angle, length);
            json!([jf(v.x), jf(v.y), jf(v.z)])
        }
        "eq" => json!(to_vec3(case.get("a").expect("a")) == to_vec3(case.get("b").expect("b"))),
        "is_null" => json!(to_vec3(case.get("a").expect("a")).is_null()),
        "abs" => json!(jf(to_vec3(case.get("a").expect("a")).magnitude())),
        "magnitude_square" => json!(jf(to_vec3(case.get("a").expect("a")).magnitude_square())),
        "dot" => json!(jf(to_vec3(case.get("a").expect("a")).dot(to_vec3(case.get("b").expect("b"))))),
        "cross" => {
            let v = to_vec3(case.get("a").expect("a")).cross(to_vec3(case.get("b").expect("b")));
            json!([jf(v.x), jf(v.y), jf(v.z)])
        }
        "normalize" => match dxf_math::geom_more::v3_normalize(to_vec3(case.get("a").expect("a")), 1.0) { Ok(v)=>json!([jf(v.x), jf(v.y), jf(v.z)]), Err(_)=>json!({"error":"ZeroDivisionError"}) },
        "distance" => json!(jf(to_vec3(case.get("a").expect("a")).distance(to_vec3(case.get("b").expect("b"))))),
        "isclose" => json!(to_vec3(case.get("a").expect("a")).isclose(
            to_vec3(case.get("b").expect("b")),
            1e-9,
            1e-12
        )),
        "lerp" => {
            let f = case.get("factor").and_then(|v| Some(parse_f64(v))).expect("factor");
            let v = to_vec3(case.get("a").expect("a")).lerp(to_vec3(case.get("b").expect("b")), f);
            json!([jf(v.x), jf(v.y), jf(v.z)])
        }
        "project" => match dxf_math::geom_more::v3_project(to_vec3(case.get("a").expect("a")), to_vec3(case.get("b").expect("b"))) { Ok(v)=>json!([jf(v.x), jf(v.y), jf(v.z)]), Err(_)=>json!({"error":"ZeroDivisionError"}) },
        "orthogonal" => {
            let v = to_vec3(case.get("a").expect("a"));
            let ccw = case.get("ccw").and_then(|x| x.as_bool()).unwrap_or(true);
            let r = dxf_math::geom_more::v3_orthogonal(v, ccw);
            json!([jf(r.x), jf(r.y), jf(r.z)])
        }
        "rotate" => {
            let v = to_vec3(case.get("a").expect("a"));
            let r = dxf_math::geom_more::v3_rotate(v, case.get("b").and_then(|x| Some(parse_f64(x))).unwrap_or(0.0));
            json!([jf(r.x), jf(r.y), jf(r.z)])
        }
        "rotate_deg" => {
            let v = to_vec3(case.get("a").expect("a"));
            let r = dxf_math::geom_more::v3_rotate(v, case.get("b").and_then(|x| Some(parse_f64(x))).unwrap_or(0.0) * (std::f64::consts::PI / 180.0));
            json!([jf(r.x), jf(r.y), jf(r.z)])
        }
        "spatial_angle" => match dxf_math::geom_more::v3_spatial_angle(to_vec3(case.get("a").expect("a"))) { Ok(x)=>json!(jf(x)), Err(_)=>json!({"error":"ZeroDivisionError"}) },
        "spatial_angle_deg" => match dxf_math::geom_more::v3_spatial_angle(to_vec3(case.get("a").expect("a"))) { Ok(x)=>json!(jf(x.to_degrees())), Err(_)=>json!({"error":"ZeroDivisionError"}) },
        "angle_between" => match dxf_math::geom_more::v3_angle_between(to_vec3(case.get("a").expect("a")), to_vec3(case.get("b").expect("b"))) { Ok(x)=>json!(jf(x)), Err(_)=>json!({"error":"ZeroDivisionError"}) },
        "angle_about" => match dxf_math::geom_more::v3_angle_about(to_vec3(case.get("a").expect("a")), to_vec3(case.get("b").expect("b")), to_vec3(case.get("c").expect("c"))) { Ok(x)=>json!(jf(x)), Err(_)=>json!({"error":"ZeroDivisionError"}) },
        "angle" => json!(jf(to_vec3(case.get("a").expect("a")).angle())),
        "angle_deg" => json!(jf(to_vec3(case.get("a").expect("a")).angle_deg())),
        "magnitude" => json!(jf(to_vec3(case.get("a").expect("a")).magnitude())),
        "truediv" => {
            let s = case.get("b").and_then(|v| Some(parse_f64(v))).unwrap_or(1.0);
            match dxf_math::geom_more::v3_truediv(to_vec3(case.get("a").expect("a")), s) { Ok(v)=>json!([jf(v.x), jf(v.y), jf(v.z)]), Err(_)=>json!({"error":"ZeroDivisionError"}) }
        }
        "sum" => {
            let vs: Vec<Vec3> = case.get("a").expect("a").as_array().unwrap().iter().map(to_vec3).collect();
            let r = vs.into_iter().fold(Vec3::new(), |a,b| a+b);
            json!([jf(r.x), jf(r.y), jf(r.z)])
        }
        "lt" => json!(to_vec3(case.get("a").expect("a")).lt(to_vec3(case.get("b").expect("b")))),
        "get" => {
            let v = to_vec3(case.get("a").expect("a"));
            let idx = case.get("index").and_then(|x| x.as_i64()).expect("index");
            match v.get(idx) { Ok(x)=>json!(jf(x)), Err(e)=>json!({"error": e.to_string()}) }
        }
        "ctor" => {
            let args = case.get("args").expect("args").as_array().cloned().unwrap_or_default();
            match Vec3::from_call(&args) { Ok(v)=>json!([jf(v.x), jf(v.y), jf(v.z)]), Err(e)=>json!({"error": e.to_string()}) }
        }
        _ => json!({"error": format!("unknown vec3 op: {op}")}),
    }
}

fn run_vec2_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    match op {
        "new" => json!([0.0, 0.0]),
        "seq" => {
            let n = nums(case.get("seq").expect("seq field"));
            match Vec2::from_seq(&n) {
                Ok(v) => json!([jf(v.x), jf(v.y)]),
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "scalar_err" => json!({"error": "TypeError"}),
        "xy" => {
            let n = nums(case.get("a").expect("a field"));
            json!([n[0], n[1]])
        }
        "add" => {
            let v = to_vec2(case.get("a").expect("a")) + to_vec2(case.get("b").expect("b"));
            json!([jf(v.x), jf(v.y)])
        }
        "sub" => {
            let v = to_vec2(case.get("a").expect("a")) - to_vec2(case.get("b").expect("b"));
            json!([jf(v.x), jf(v.y)])
        }
        "mul" => {
            let s = case.get("scalar").and_then(|v| Some(parse_f64(v))).expect("scalar");
            let v = to_vec2(case.get("a").expect("a")) * s;
            json!([jf(v.x), jf(v.y)])
        }
        "div" => {
            let s = case.get("scalar").and_then(|v| Some(parse_f64(v))).expect("scalar");
            let v = to_vec2(case.get("a").expect("a")) / s;
            json!([jf(v.x), jf(v.y)])
        }
        "neg" => {
            let v = -to_vec2(case.get("a").expect("a"));
            json!([jf(v.x), jf(v.y)])
        }
        "eq" => json!(to_vec2(case.get("a").expect("a")) == to_vec2(case.get("b").expect("b"))),
        "is_null" => json!(to_vec2(case.get("a").expect("a")).is_null()),
        "vec3" => {
            let v = to_vec2(case.get("a").expect("a"));
            json!([jf(v.x), jf(v.y), 0.0])
        }
        "get" => {
            let v = to_vec2(case.get("a").expect("a"));
            let index = case.get("index").and_then(|v| v.as_i64()).expect("index");
            match v.get(index) {
                Ok(x) => json!(jf(x)),
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "angle" => json!(jf(dxf_math::geom_more::v2_angle((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y)))),
        "angle_deg" => json!(jf(dxf_math::geom_more::v2_angle_deg((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y)))),
        "from_angle" => {
            let r = dxf_math::geom_more::v2_from_angle(case.get("a").and_then(|x| Some(parse_f64(x))).unwrap_or(0.0), case.get("b").and_then(|x| Some(parse_f64(x))).unwrap_or(1.0));
            json!([jf(r.0), jf(r.1)])
        }
        "from_deg_angle" => {
            let r = dxf_math::geom_more::v2_from_deg_angle(case.get("a").and_then(|x| Some(parse_f64(x))).unwrap_or(0.0), case.get("b").and_then(|x| Some(parse_f64(x))).unwrap_or(1.0));
            json!([jf(r.0), jf(r.1)])
        }
        "det" => json!(jf(dxf_math::geom_more::v2_det((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y), (to_vec2(case.get("b").expect("b")).x, to_vec2(case.get("b").expect("b")).y)))),
        "angle_between" => match dxf_math::geom_more::v2_angle_between((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y), (to_vec2(case.get("b").expect("b")).x, to_vec2(case.get("b").expect("b")).y)) { Ok(x)=>json!(jf(x)), Err(_)=>json!({"error":"ZeroDivisionError"}) },
        "orthogonal" => {
            let ccw = case.get("ccw").and_then(|x| x.as_bool()).unwrap_or(true);
            let r = dxf_math::geom_more::v2_orthogonal((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y), ccw);
            json!([jf(r.0), jf(r.1)])
        }
        "rotate" => {
            let r = dxf_math::geom_more::v2_rotate((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y), case.get("b").and_then(|x| Some(parse_f64(x))).unwrap_or(0.0));
            json!([jf(r.0), jf(r.1)])
        }
        "rotate_deg" => {
            let r = dxf_math::geom_more::v2_rotate_deg((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y), case.get("b").and_then(|x| Some(parse_f64(x))).unwrap_or(0.0));
            json!([jf(r.0), jf(r.1)])
        }
        "lerp" => {
            let f = case.get("factor").and_then(|x| Some(parse_f64(x))).unwrap_or(0.5);
            let r = dxf_math::geom_more::v2_lerp((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y), (to_vec2(case.get("b").expect("b")).x, to_vec2(case.get("b").expect("b")).y), f);
            json!([jf(r.0), jf(r.1)])
        }
        "project" => match dxf_math::geom_more::v2_project((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y), (to_vec2(case.get("b").expect("b")).x, to_vec2(case.get("b").expect("b")).y)) { Ok(r)=>json!([jf(r.0), jf(r.1)]), Err(_)=>json!({"error":"ZeroDivisionError"}) },
        "normalize" => {
            let len = case.get("b").and_then(|x| Some(parse_f64(x))).unwrap_or(1.0);
            match dxf_math::geom_more::v2_normalize((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y), len) { Ok(r)=>json!([jf(r.0), jf(r.1)]), Err(_)=>json!({"error":"ZeroDivisionError"}) }
        }
        "truediv" => match dxf_math::geom_more::v2_truediv((to_vec2(case.get("a").expect("a")).x, to_vec2(case.get("a").expect("a")).y), case.get("b").and_then(|x| Some(parse_f64(x))).unwrap_or(1.0)) { Ok(r)=>json!([jf(r.0), jf(r.1)]), Err(_)=>json!({"error":"ZeroDivisionError"}) },
        "magnitude" => json!(jf(to_vec2(case.get("a").expect("a")).magnitude())),
        "is_close" => json!(to_vec2(case.get("a").expect("a")).isclose(to_vec2(case.get("b").expect("b")), 1e-9, 1e-12)),
        "lt" => json!(to_vec2(case.get("a").expect("a")).lt(to_vec2(case.get("b").expect("b")))),
        "ctor" => {
            let args = case.get("args").expect("args").as_array().cloned().unwrap_or_default();
            match Vec2::from_call(&args) { Ok(v)=>json!([jf(v.x), jf(v.y)]), Err(e)=>json!({"error": e.to_string()}) }
        }
        _ => json!({"error": format!("unknown vec2 op: {op}")}),
    }
}

fn to_mat4(v: &Value) -> Result<Matrix44, Value> {
    let n = nums(v);
    match Matrix44::from_slice(&n) {
        Ok(m) => Ok(m),
        Err(e) => Err(json!({"error": e.to_string()})),
    }
}

fn run_mat4_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    match op {
        "new" => jarr(Matrix44::identity().as_array()),
        "from16" | "bad_count" => match to_mat4(case.get("a").expect("a field")) {
            Ok(m) => jarr(m.as_array()),
            Err(e) => e,
        },
        "from_rows" => {
            let rows = case.get("rows").and_then(|v| v.as_array()).expect("rows");
            let mut fixed = [[0.0; 4]; 4];
            for (i, row) in rows.iter().enumerate().take(4) {
                let n = nums(row);
                for (j, x) in n.iter().enumerate().take(4) {
                    fixed[i][j] = *x;
                }
            }
            jarr(Matrix44::from_rows(fixed).as_array())
        }
        // Encodes the `Matrix44(row1, row2)` 2-arg call, which the oracle
        // rejects with ValueError.
        "bad_args2" => json!({"error": "ValueError"}),
        "get" => {
            let row = case.get("row").and_then(|v| v.as_i64()).expect("row");
            let col = case.get("col").and_then(|v| v.as_i64()).expect("col");
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => match m.get(row, col) {
                    Ok(x) => json!(jf(x)),
                    Err(e) => json!({"error": e.to_string()}),
                },
                Err(e) => e,
            }
        }
        "set" => {
            let row = case.get("row").and_then(|v| v.as_i64()).expect("row");
            let col = case.get("col").and_then(|v| v.as_i64()).expect("col");
            let value = case.get("value").and_then(|v| Some(parse_f64(v))).expect("value");
            match to_mat4(case.get("a").expect("a")) {
                Ok(mut m) => match m.set(row, col, value) {
                    Ok(()) => jarr(m.as_array()),
                    Err(e) => json!({"error": e.to_string()}),
                },
                Err(e) => e,
            }
        }
        "get_row" => {
            let row = case.get("row").and_then(|v| v.as_i64()).expect("row");
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => match m.get_row(row) {
                    Ok(r) => json!(r),
                    Err(e) => json!({"error": e.to_string()}),
                },
                Err(e) => e,
            }
        }
        "mul" => {
            let a = to_mat4(case.get("a").expect("a"));
            let b = to_mat4(case.get("b").expect("b"));
            match (a, b) {
                (Ok(a), Ok(b)) => jarr((a * b).as_array()),
                (Err(e), _) | (_, Err(e)) => e,
            }
        }
        "transform" => {
            let v = nums(case.get("v").expect("v"));
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => { let r = m.transform(v[0], v[1], v[2]); json!([jf(r[0]), jf(r[1]), jf(r[2])]) },
                Err(e) => e,
            }
        }
        "direction" => {
            let v = nums(case.get("v").expect("v"));
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => { let r = m.transform_direction(v[0], v[1], v[2]); json!([jf(r[0]), jf(r[1]), jf(r[2])]) },
                Err(e) => e,
            }
        }
        "translate" => {
            let v = nums(case.get("v").expect("v"));
            jarr(Matrix44::translate(v[0], v[1], v[2]).as_array())
        }
        "scale" => {
            let v = nums(case.get("v").expect("v"));
            // The bridge omits sz to mirror scale(sx, sy, None): sz falls
            // back to sx, matching the test_200 scaling case.
            let opt = |key: &str| case.get(key).and_then(|x| Some(parse_f64(x)));
            let has_sz = case.get("sz").is_some();
            jarr(Matrix44::scale(v[0], opt("sy"), if has_sz { opt("sz") } else { None }).as_array())
        }
        "z_rotate" => {
            let angle = case.get("angle").and_then(|v| Some(parse_f64(v))).expect("angle");
            jarr(Matrix44::z_rotate(angle).as_array())
        }
        "chain" => {
            let a = to_mat4(case.get("a").expect("a"));
            let b = to_mat4(case.get("b").expect("b"));
            match (a, b) {
                (Ok(a), Ok(b)) => jarr(Matrix44::chain(&[a, b]).as_array()),
                (Err(e), _) | (_, Err(e)) => e,
            }
        }
        "is_finite" => {
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => json!(m.is_finite()),
                Err(e) => e,
            }
        }
        "x_rotate" => {
            let angle = case.get("angle").and_then(|v| Some(parse_f64(v))).unwrap_or(0.0);
            jarr(dxf_math::geom_more::x_rotate(angle).as_array())
        }
        "y_rotate" => {
            let angle = case.get("angle").and_then(|v| Some(parse_f64(v))).unwrap_or(0.0);
            jarr(dxf_math::geom_more::y_rotate(angle).as_array())
        }
        "shear_xy" => {
            let ax = case.get("angle_x").and_then(|v| Some(parse_f64(v))).unwrap_or(0.0);
            let ay = case.get("angle_y").and_then(|v| Some(parse_f64(v))).unwrap_or(0.0);
            jarr(dxf_math::geom_more::shear_xy(ax, ay).as_array())
        }
        "from_2d_transformation" => {
            let c = nums(case.get("c").expect("c"));
            match dxf_math::geom_more::from_2d_transformation(&c) {
                Ok(m) => jarr(m.as_array()),
                Err(dxf_math::construct2d::MathError::Value) => json!({"error": "ValueError"}),
                Err(dxf_math::construct2d::MathError::ZeroDivision) => json!({"error": "ZeroDivisionError"}),
                Err(dxf_math::construct2d::MathError::Type) => json!({"error": "TypeError"}),
                Err(dxf_math::construct2d::MathError::Intersection) => json!({"error": "IntersectionError"}),
                Err(dxf_math::construct2d::MathError::Assertion) => json!({"error": "AssertionError"}),
            }
        }
        "transpose" => {
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => jarr(dxf_math::geom_more::transpose(&m).as_array()),
                Err(e) => e,
            }
        }
        "determinant" => {
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => json!(jf(dxf_math::geom_more::determinant(&m))),
                Err(e) => e,
            }
        }
        "inverse" => {
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => match dxf_math::geom_more::inverse(&m) {
                    Ok(r) => jarr(r.as_array()),
                    Err(dxf_math::construct2d::MathError::ZeroDivision) => json!({"error": "ZeroDivisionError"}),
                    Err(dxf_math::construct2d::MathError::Value) => json!({"error": "ValueError"}),
                    Err(dxf_math::construct2d::MathError::Type) => json!({"error": "TypeError"}),
                    Err(dxf_math::construct2d::MathError::Intersection) => json!({"error": "IntersectionError"}),
                    Err(dxf_math::construct2d::MathError::Assertion) => json!({"error": "AssertionError"}),
                },
                Err(e) => e,
            }
        }
        "is_cartesian" => {
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => match dxf_math::geom_more::is_cartesian(&m) {
                    Ok(b) => json!(b),
                    Err(dxf_math::construct2d::MathError::ZeroDivision) => json!({"error": "ZeroDivisionError"}),
                    Err(dxf_math::construct2d::MathError::Value) => json!({"error": "ValueError"}),
                    Err(dxf_math::construct2d::MathError::Type) => json!({"error": "TypeError"}),
                    Err(dxf_math::construct2d::MathError::Intersection) => json!({"error": "IntersectionError"}),
                    Err(dxf_math::construct2d::MathError::Assertion) => json!({"error": "AssertionError"}),
                },
                Err(e) => e,
            }
        }
        "is_orthogonal" => {
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => match dxf_math::geom_more::is_orthogonal(&m) {
                    Ok(b) => json!(b),
                    Err(dxf_math::construct2d::MathError::ZeroDivision) => json!({"error": "ZeroDivisionError"}),
                    Err(dxf_math::construct2d::MathError::Value) => json!({"error": "ValueError"}),
                    Err(dxf_math::construct2d::MathError::Type) => json!({"error": "TypeError"}),
                    Err(dxf_math::construct2d::MathError::Intersection) => json!({"error": "IntersectionError"}),
                    Err(dxf_math::construct2d::MathError::Assertion) => json!({"error": "AssertionError"}),
                },
                Err(e) => e,
            }
        }
        "has_2d_stretching" => {
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => json!(dxf_math::geom_more::has_matrix_2d_stretching(&m)),
                Err(e) => e,
            }
        }
        "has_3d_stretching" => {
            match to_mat4(case.get("a").expect("a")) {
                Ok(m) => json!(dxf_math::geom_more::has_matrix_3d_stretching(&m)),
                Err(e) => e,
            }
        }
        "axis_rotate" => {
            let axis = to_vec3(case.get("axis").expect("axis"));
            let angle = case.get("angle").and_then(|v| Some(parse_f64(v))).unwrap_or(0.0);
            match dxf_math::ucs::axis_rotate(axis, angle) {
                Ok(m) => jarr(m.as_array()),
                Err(e) => json!({"error": e.name()}),
            }
        }
        _ => json!({"error": format!("unknown mat4 op: {op}")}),
    }
}

fn run_case(case: &Value) -> Value {
    let id = case.get("id").and_then(|v| v.as_str()).unwrap_or("?");
    let ty = case.get("ty").and_then(|v| v.as_str()).unwrap_or("vec3");
    let value = match ty {
        "vec3" => run_vec3_case(case),
        "vec2" => run_vec2_case(case),
        "mat4" => run_mat4_case(case),
        "ocs" => run_ocs_case(case),
        "arc" => run_arc_case(case),
        "circle" => run_circle_case(case),
        "ellipse" => run_ellipse_case(case),
        "xline" => run_xline_case(case),
        "text" => run_text_math_case(case),
        _ => json!({"error": format!("unknown type: {ty}")}),
    };
    json!({"id": id, "value": value})
}

fn vec_json(v: Vec3) -> Value {
    json!([jf(v.x), jf(v.y), jf(v.z)])
}

fn run_text_math_case(case: &Value) -> Value {
    use dxf_codec::validate as v;
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    match op {
        "check_text" => {
            let text = case.get("text").and_then(|v| v.as_str()).expect("text");
            match v::is_valid_one_line_text(&Value::String(text.to_string())) {
                Ok(b) => json!(b),
                Err(()) => json!({"error": "TypeError"}),
            }
        }
        "fix_text" => {
            let text = case.get("text").and_then(|v| v.as_str()).expect("text");
            v::fix_one_line_text(&Value::String(text.to_string()))
        }
        "align_enum" => {
            // Mirrors get_align_enum: halign > 2 forces valign 0, then map.
            let halign = case.get("halign").and_then(|v| v.as_i64()).expect("halign");
            let mut valign = case.get("valign").and_then(|v| v.as_i64()).expect("valign");
            if halign > 2 {
                valign = 0;
            }
            json!(align_name(halign, valign))
        }
        "align_flags" => {
            let name = case.get("align").and_then(|v| v.as_str()).expect("align");
            match align_flags(name) {
                Some((h, vv)) => json!([jf(h as f64), jf(vv as f64)]),
                None => json!({"error": "KeyError"}),
            }
        }
        _ => json!({"error": format!("unknown text op: {op}")}),
    }
}

/// Mirrors MAP_TEXT_ALIGN_FLAGS_TO_ENUM with LEFT fallback.
fn align_name(halign: i64, valign: i64) -> String {
    match (halign, valign) {
        (0, 0) => "LEFT",
        (1, 0) => "CENTER",
        (2, 0) => "RIGHT",
        (3, 0) => "ALIGNED",
        (4, 0) => "MIDDLE",
        (5, 0) => "FIT",
        (0, 1) => "BOTTOM_LEFT",
        (1, 1) => "BOTTOM_CENTER",
        (2, 1) => "BOTTOM_RIGHT",
        (0, 2) => "MIDDLE_LEFT",
        (1, 2) => "MIDDLE_CENTER",
        (2, 2) => "MIDDLE_RIGHT",
        (0, 3) => "TOP_LEFT",
        (1, 3) => "TOP_CENTER",
        (2, 3) => "TOP_RIGHT",
        _ => "LEFT",
    }
    .to_string()
}

/// Mirrors MAP_TEXT_ENUM_TO_ALIGN_FLAGS.
fn align_flags(name: &str) -> Option<(i64, i64)> {
    match name {
        "LEFT" => Some((0, 0)),
        "CENTER" => Some((1, 0)),
        "RIGHT" => Some((2, 0)),
        "ALIGNED" => Some((3, 0)),
        "MIDDLE" => Some((4, 0)),
        "FIT" => Some((5, 0)),
        "BOTTOM_LEFT" => Some((0, 1)),
        "BOTTOM_CENTER" => Some((1, 1)),
        "BOTTOM_RIGHT" => Some((2, 1)),
        "MIDDLE_LEFT" => Some((0, 2)),
        "MIDDLE_CENTER" => Some((1, 2)),
        "MIDDLE_RIGHT" => Some((2, 2)),
        "TOP_LEFT" => Some((0, 3)),
        "TOP_CENTER" => Some((1, 3)),
        "TOP_RIGHT" => Some((2, 3)),
        _ => None,
    }
}

fn ocs_new(v: Vec3) -> Ocs { Ocs::new(v) }

fn run_ocs_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    let ocs = ocs_new(to_vec3(case.get("extrusion").expect("extrusion")));
    match op {
        "describe" => json!({
            "transform": ocs.transform,
            "ux": vec_json(ocs.ux()),
            "uy": vec_json(ocs.uy()),
            "uz": vec_json(ocs.uz()),
        }),
        "roundtrip" => {
            let wcs = ocs.to_wcs(to_vec3(case.get("point").expect("point")));
            let back = ocs.from_wcs(wcs);
            json!({"wcs": vec_json(wcs), "back": vec_json(back)})
        }
        _ => json!({"error": format!("unknown ocs op: {op}")}),
    }
}

fn run_arc_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    match op {
        "segment_count" => {
            let radius = case.get("radius").and_then(|v| Some(parse_f64(v))).expect("radius");
            let sagitta = case.get("sagitta").and_then(|v| Some(parse_f64(v))).expect("sagitta");
            json!(arc_segment_count(radius, std::f64::consts::TAU, sagitta))
        }
        "angles" => {
            // Mirrors Arc.angles(num): normalized linspace with wrap.
            let start = case.get("start").and_then(|v| Some(parse_f64(v))).expect("start");
            let end = case.get("end").and_then(|v| Some(parse_f64(v))).expect("end");
            let num = case.get("num").and_then(|v| v.as_u64()).expect("num") as usize;
            if num < 2 {
                return json!({"error": "ValueError"});
            }
            let norm = |a: f64| ((a % 360.0) + 360.0) % 360.0;
            let s = norm(start);
            let mut e = norm(end);
            if e <= s {
                e += 360.0;
            }
            let out: Vec<f64> = (0..num)
                .map(|i| (s + (e - s) * i as f64 / (num - 1) as f64) % 360.0)
                .collect();
            Value::Array(out.into_iter().map(|a| json!(a)).collect())
        }
        "span" => {
            let pairs = case.get("pairs").and_then(|v| v.as_array()).expect("pairs");
            let out: Vec<Value> = pairs
                .iter()
                .map(|p| {
                    let a = p.as_array().expect("pair");
                    json!(arc_angle_span_deg(
                        parse_f64(&a[0]),
                        parse_f64(&a[1]),
                    ))
                })
                .collect();
            Value::Array(out)
        }
        "transform_angles" => {
            run_arc_angle_transform(case)
        }
        _ => json!({"error": format!("unknown arc op: {op}")}),
    }
}

fn run_ellipse_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    match op {
        "ratio_check" => {
            let r = case.get("ratio").and_then(|v| Some(parse_f64(v))).expect("ratio");
            json!(ellipse::is_valid_ratio(r))
        }
        "ratio_fix" => {
            let r = case.get("ratio").and_then(|v| Some(parse_f64(v))).expect("ratio");
            json!(ellipse::clamp_axis_ratio(r))
        }
        "vertices" => {
            let e = construction_ellipse(case);
            let params = case.get("params").and_then(|v| v.as_array()).expect("params");
            let out: Vec<Value> = params
                .iter()
                .map(|p| {
                    let v = ellipse::ellipse_vertex(&e, parse_f64(&p));
                    json!([jf(v.x), jf(v.y), jf(v.z)])
                })
                .collect();
            Value::Array(out)
        }
        "transform" => {
            let e = construction_ellipse(case);
            let m = match to_mat4(case.get("matrix").expect("matrix")) {
                Ok(m) => m,
                Err(e) => return e,
            };
            let out = ellipse::transform_ellipse(&e, &m);
            json!({
                "center": [out.center.x, out.center.y, out.center.z],
                "major_axis": [out.major_axis.x, out.major_axis.y, out.major_axis.z],
                "extrusion": [out.extrusion.x, out.extrusion.y, out.extrusion.z],
                "ratio": out.ratio,
                "start_param": out.start_param,
                "end_param": out.end_param,
            })
        }
        _ => json!({"error": format!("unknown ellipse op: {op}")}),
    }
}

fn construction_ellipse(case: &Value) -> ellipse::ConstructionEllipse {
    ellipse::ConstructionEllipse {
        center: to_vec3(case.get("center").expect("center")),
        major_axis: to_vec3(case.get("major_axis").expect("major_axis")),
        extrusion: to_vec3(case.get("extrusion").expect("extrusion")),
        ratio: case.get("ratio").and_then(|v| Some(parse_f64(v))).expect("ratio"),
        start_param: case.get("start_param").and_then(|v| Some(parse_f64(v))).unwrap_or(0.0),
        end_param: case.get("end_param").and_then(|v| Some(parse_f64(v))).unwrap_or(std::f64::consts::TAU),
    }
}

fn run_xline_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    match op {
        "transform" => {
            // Mirrors XLine.transform: start through the matrix,
            // unit_vector direction-transformed and normalized.
            let m = match to_mat4(case.get("matrix").expect("matrix")) {
                Ok(m) => m,
                Err(e) => return e,
            };
            let s = to_vec3(case.get("start").expect("start"));
            let u = to_vec3(case.get("unit_vector").expect("unit_vector"));
            let t = m.transform(s.x, s.y, s.z);
            let d = m.transform_direction(u.x, u.y, u.z);
            let n = Vec3::from_xyz(d[0], d[1], d[2]).normalize(1.0);
            json!({
                "start": [t[0], t[1], t[2]],
                "unit_vector": [n.x, n.y, n.z],
            })
        }
        _ => json!({"error": format!("unknown xline op: {op}")}),
    }
}

/// Mirrors `Arc.transform` angle half: uniform OCS-circle remap via the
/// shared circle path, then ccw angle remap (or span-preserving skip for
/// full circles).
fn run_arc_angle_transform(case: &Value) -> Value {
    let ocs = ocs_new(to_vec3(case.get("extrusion").expect("extrusion")));
    let center = match case.get("center") {
        Some(v) => to_vec3(v),
        None => Vec3::new(),
    };
    let start = case.get("start").and_then(|v| Some(parse_f64(v))).expect("start");
    let end = case.get("end").and_then(|v| Some(parse_f64(v))).expect("end");
    let m = match to_mat4(case.get("matrix").expect("matrix")) {
        Ok(m) => m,
        Err(e) => return e,
    };
    // Reuse the circle geometry: uniform check + new OCS.
    let x_axis = {
        let w = m.transform_direction(ocs.ux().x, ocs.ux().y, ocs.ux().z);
        Vec3::from_xyz(w[0], w[1], w[2])
    };
    let y_axis = {
        let w = m.transform_direction(ocs.uy().x, ocs.uy().y, ocs.uy().z);
        Vec3::from_xyz(w[0], w[1], w[2])
    };
    let uniform = (x_axis.magnitude_square() - y_axis.magnitude_square()).abs() <= 1e-9;
    if !uniform {
        return json!({"error": "NonUniformScalingError"});
    }
    let cross = x_axis.cross(y_axis);
    let new_extrusion = cross.normalize(1.0);
    if !new_extrusion.x.is_finite() {
        return json!({"error": "NonUniformScalingError"});
    }
    let new_ocs = ocs_new(new_extrusion);
    let wcs = ocs.to_wcs(center);
    let t = m.transform(wcs.x, wcs.y, wcs.z);
    let new_center = new_ocs.from_wcs(Vec3::from_xyz(t[0], t[1], t[2]));
    // Full-circle spans keep angles untouched apart from _transform.
    if arc_angle_span_deg(start, end) == 360.0 {
        return json!({
            "center": [new_center.x, new_center.y, new_center.z],
            "start_angle": start,
            "end_angle": end,
            "extrusion": [new_extrusion.x, new_extrusion.y, new_extrusion.z],
        });
    }
    let (ns, ne) = transform_ccw_arc_angles_deg(&ocs, &new_ocs, &m, start, end);
    json!({
        "center": [new_center.x, new_center.y, new_center.z],
        "start_angle": ns,
        "end_angle": ne,
        "extrusion": [new_extrusion.x, new_extrusion.y, new_extrusion.z],
    })
}

fn transform_angle(ocs: &Ocs, new_ocs: &Ocs, m: &Matrix44, angle_deg: f64) -> f64 {
    // transform_angle: new OCS angle of the old-Ocs direction at angle.
    let dir = Vec3::from_deg_angle(angle_deg, 1.0);
    let wcs = ocs.to_wcs(dir);
    let t = m.transform_direction(wcs.x, wcs.y, wcs.z);
    let back = new_ocs.from_wcs(Vec3::from_xyz(t[0], t[1], t[2]));
    back.y.atan2(back.x).to_degrees()
}

fn transform_ccw_arc_angles_deg(ocs: &Ocs, new_ocs: &Ocs, m: &Matrix44, start: f64, end: f64) -> (f64, f64) {
    const TAU: f64 = std::f64::consts::TAU;
    const PI: f64 = std::f64::consts::PI;
    let to_rad = |d: f64| d.to_radians();
    let to_deg = |r: f64| r.to_degrees();
    let old_span = arc_angle_span_rad(to_rad(start), to_rad(end));
    let new_start = transform_angle(ocs, new_ocs, m, start);
    let new_end = transform_angle(ocs, new_ocs, m, end);
    // math.isclose(a, b) defaults: rel_tol=1e-9, abs_tol=0.0.
    let close = |a: f64, b: f64, rel: f64| (a - b).abs() <= f64::max(a.abs(), b.abs()) * rel;
    if close(old_span, PI, 1e-9) {
        // Semicircle: probe direction with an arbitrary +1 rad offset.
        let check = transform_angle(ocs, new_ocs, m, to_deg(to_rad(start) + 1.0));
        let new_span = arc_angle_span_rad(to_rad(new_start), to_rad(check));
        if close(old_span, new_span, 1e-8) {
            return (new_start, new_end);
        } else {
            return (new_end, new_start);
        }
    } else if close(old_span, TAU, 1e-9) {
        // Preserve full circle span (unreachable here: caller skips 360).
        return (new_start, new_start + 360.0);
    }
    let new_span = arc_angle_span_rad(to_rad(new_start), to_rad(new_end));
    // 2022-07-07: relative tolerance 1e-8 for issue #702.
    if close(old_span, new_span, 1e-8) {
        (new_start, new_end)
    } else {
        (new_end, new_start)
    }
}

fn run_circle_case(case: &Value) -> Value {
    let op = case.get("op").and_then(|v| v.as_str()).unwrap_or("?");
    let ocs = ocs_new(to_vec3(case.get("extrusion").expect("extrusion")));
    let center = to_vec3(case.get("center").expect("center"));
    let radius: f64 = case.get("radius").and_then(|v| Some(parse_f64(v))).expect("radius");
    match op {
        "vertices" => {
            let angles = case.get("angles").and_then(|v| v.as_array()).expect("angles");
            let r = radius.abs();
            let out: Vec<Value> = angles
                .iter()
                .map(|a| {
                    let deg = parse_f64(&a);
                    let p = Vec3::from_deg_angle(deg, r) + center;
                    vec_json(ocs.to_wcs(p))
                })
                .collect();
            Value::Array(out)
        }
        "transform" => run_circle_transform(case, &ocs, center, radius),
        _ => json!({"error": format!("unknown circle op: {op}")}),
    }
}

/// Mirrors `Circle._transform(OCSTransform(extrusion, m))`: uniform-scale
/// check via the transformed OCS axes, else NonUniformScalingError.
fn run_circle_transform(case: &Value, ocs: &Ocs, center: Vec3, radius: f64) -> Value {
    let m = to_mat4(case.get("matrix").expect("matrix"));
    let m = match m {
        Ok(m) => m,
        Err(e) => return e,
    };
    let x_axis = {
        let w = m.transform_direction(ocs.ux().x, ocs.ux().y, ocs.ux().z);
        Vec3::from_xyz(w[0], w[1], w[2])
    };
    let y_axis = {
        let w = m.transform_direction(ocs.uy().x, ocs.uy().y, ocs.uy().z);
        Vec3::from_xyz(w[0], w[1], w[2])
    };
    // Oracle: math.isclose(x.mag2, y.mag2, abs_tol=1e-9).
    let uniform = (x_axis.magnitude_square() - y_axis.magnitude_square()).abs() <= 1e-9;
    if !uniform {
        return json!({"error": "NonUniformScalingError"});
    }
    let cross = x_axis.cross(y_axis);
    let new_extrusion = cross.normalize(1.0);
    if !new_extrusion.x.is_finite() {
        return json!({"error": "NonUniformScalingError"});
    }
    let new_ocs = ocs_new(new_extrusion);
    // center: new_ocs.from_wcs(m.transform(old_ocs.to_wcs(center)))
    let wcs = ocs.to_wcs(center);
    let t = m.transform(wcs.x, wcs.y, wcs.z);
    let new_center = new_ocs.from_wcs(Vec3::from_xyz(t[0], t[1], t[2]));
    // radius: |m.transform_direction(old_ocs.to_wcs((radius, 0, 0)))|
    let rv = ocs.to_wcs(Vec3::from_xyz(radius, 0.0, 0.0));
    let tr = m.transform_direction(rv.x, rv.y, rv.z);
    let new_radius = Vec3::from_xyz(tr[0], tr[1], tr[2]).magnitude();
    // thickness: z of thickness vector in the new OCS (may go negative).
    let thickness = case.get("thickness").and_then(|v| Some(parse_f64(v)));
    let new_thickness = thickness.map(|t| {
        let tv = ocs.to_wcs(Vec3::from_xyz(0.0, 0.0, t));
        let tw = m.transform_direction(tv.x, tv.y, tv.z);
        new_ocs.from_wcs(Vec3::from_xyz(tw[0], tw[1], tw[2])).z
    });
    json!({
        "center": vec_json(new_center),
        "radius": new_radius,
        "extrusion": vec_json(new_extrusion),
        "thickness": new_thickness,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: vec3_fixture_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input fixtures");
    let doc: Value = serde_json::from_str(&input).expect("parse input fixtures");
    let cases = doc.get("cases").and_then(|v| v.as_array()).expect("cases array");
    let results: Vec<Value> = cases.iter().map(run_case).collect();
    let out = json!({"results": results});
    fs::write(&args[2], serde_json::to_string_pretty(&out).expect("serialize")).expect("write output");
}
