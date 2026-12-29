//! Port of `ezdxf.path.shapes`
//! and `converter.from_vertices`.

use crate::*;
use dxf_math::bezier::cubic_bezier_arc_parameters;
use dxf_math::{Matrix44, Vec3};
use serde_json::Value;
use std::f64::consts::{PI, TAU};

fn check_finite(v: Vec3) -> Result<Vec3, PyErr> {
    if v.x.is_finite() && v.y.is_finite() && v.z.is_finite() { Ok(v) } else { Err("ValueError") }
}

pub fn from_vertices(vertices: &[Vec3], close: bool) -> Result<Path, PyErr> {
    if vertices.len() < 2 {
        return Ok(Path::default());
    }
    let mut path = Path::new(vertices[0])?;
    for &v in &vertices[1..] {
        if !path.end().isclose(v, 1e-9, 1e-12) {
            path.line_to(v)?;
        }
    }
    if close {
        path.close()?;
    }
    Ok(path)
}

fn finish(path: Path, transform: Option<&Matrix44>) -> Result<Path, PyErr> {
    match transform {
        None => Ok(path),
        Some(m) => path.transform(m),
    }
}

pub fn unit_circle(start_angle: f64, end_angle: f64, segments: i64, transform: Option<&Matrix44>) -> Result<Path, PyErr> {
    let mut path = Path::default();
    let mut start_flag = true;
    for [start, c1, c2, end] in cubic_bezier_arc_parameters(start_angle, end_angle, segments).map_err(geo_err)? {
        if start_flag {
            path.set_start(start)?;
            start_flag = false;
        }
        path.curve4_to(end, c1, c2)?;
    }
    finish(path, transform)
}

pub fn wedge(start_angle: f64, end_angle: f64, segments: i64, transform: Option<&Matrix44>) -> Result<Path, PyErr> {
    let mut path = Path::default();
    let mut start_flag = true;
    for [start, c1, c2, end] in cubic_bezier_arc_parameters(start_angle, end_angle, segments).map_err(geo_err)? {
        if start_flag {
            path.line_to(start)?;
            start_flag = false;
        }
        path.curve4_to(end, c1, c2)?;
    }
    path.line_to(Vec3::new())?;
    finish(path, transform)
}

pub fn basic_transformation(move_: Vec3, scale: Vec3, z_rotation: f64) -> Result<Matrix44, PyErr> {
    dxf_math::construct3d::basic_transformation(move_, scale, z_rotation).map_err(|e| match e {
        dxf_math::construct2d::MathError::ZeroDivision => "ZeroDivisionError",
        _ => "ValueError",
    })
}

pub fn elliptic_transformation(center: Vec3, radius: f64, ratio: f64, rotation: f64) -> Result<Matrix44, PyErr> {
    if radius < 1e-6 || ratio < 1e-6 {
        return Err("ValueError");
    }
    basic_transformation(center, Vec3::from_xyz(radius, radius * ratio, 1.0), rotation)
}

pub fn rect(width: f64, height: f64, transform: Option<&Matrix44>) -> Result<Path, PyErr> {
    if width < 1e-9 || height < 1e-9 {
        return Err("ValueError");
    }
    let (w2, h2) = (width / 2.0, height / 2.0);
    let path = from_vertices(
        &[Vec3::from_xy(w2, h2), Vec3::from_xy(-w2, h2), Vec3::from_xy(-w2, -h2), Vec3::from_xy(w2, -h2)],
        true,
    )?;
    finish(path, transform)
}

fn vadd(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::from_xyz(a.x + b.x, a.y + b.y, a.z + b.z)
}

pub fn helix(radius: f64, pitch: f64, turns: f64, ccw: bool, segments: i64) -> Result<Path, PyErr> {
    let rx = radius;
    let ry = if ccw { radius } else { -radius };
    let p = pitch / TAU;

    let param_b = |alpha: f64| -> Result<f64, PyErr> {
        let cos_a = alpha.cos();
        let b_1 = (1.0 - cos_a) * (3.0 - cos_a) * alpha * p;
        let b_2 = alpha.sin() * (4.0 - cos_a) * alpha.tan();
        if b_2 == 0.0 {
            return Err("ZeroDivisionError");
        }
        Ok(b_1 / b_2)
    };

    let ctrl_points = |b: f64, angle: f64, segments: i64| -> Result<Vec<[Vec3; 3]>, PyErr> {
        let mut zz = 0.0;
        let z_step = angle / segments as f64 * p;
        let z_step_2 = z_step * 0.5;
        let mut out = vec![];
        for [_, v1, v2, v3] in cubic_bezier_arc_parameters(0.0, angle, segments).map_err(geo_err)? {
            out.push([
                Vec3::from_xyz(v1.x * rx, v1.y * ry, zz + z_step_2 - b),
                Vec3::from_xyz(v2.x * rx, v2.y * ry, zz + z_step_2 + b),
                Vec3::from_xyz(v3.x * rx, v3.y * ry, zz + z_step),
            ]);
            zz += z_step;
        }
        Ok(out)
    };

    let segments = segments.max(4);
    let mut path = Path::new(Vec3::from_xyz(radius, 0.0, 0.0))?;
    let b = param_b(PI / segments as f64)?;
    let full_turns_f = turns.floor();
    if !full_turns_f.is_finite() {
        // mirrors `int(math.floor(turns))` in Python (src/ezdxf/path/shapes.py)
        return Err(if full_turns_f.is_nan() {
            "ValueError"
        } else {
            "OverflowError"
        });
    }
    let full_turns = full_turns_f as i64;
    if full_turns > 0 {
        let params = ctrl_points(b, TAU, segments)?;
        for _ in 0..full_turns {
            let z = Vec3::from_xyz(0.0, 0.0, path.end().z);
            for [v1, v2, v3] in &params {
                path.curve4_to(vadd(z, *v3), vadd(z, *v1), vadd(z, *v2))?;
            }
        }
    }

    let reminder = turns - full_turns as f64;
    if reminder > 1e-6 {
        let segs = (reminder * segments as f64).ceil() as i64;
        let b = param_b(reminder * PI / segs as f64)?;
        let z = Vec3::from_xyz(0.0, 0.0, path.end().z);
        for [v1, v2, v3] in ctrl_points(b, TAU * reminder, segs)? {
            path.curve4_to(vadd(z, v3), vadd(z, v1), vadd(z, v2))?;
        }
    }
    Ok(path)
}

fn render_err(e: dxf_render::forms::Err) -> PyErr {
    e
}

fn from_forms(vertices: Vec<Vec3>, transform: Option<&Matrix44>) -> Result<Path, PyErr> {
    let vertices: Vec<Vec3> = match transform {
        None => vertices,
        Some(m) => vertices
            .iter()
            .map(|v| {
                let [x, y, z] = m.transform(v.x, v.y, v.z);
                Vec3::from_xyz(x, y, z)
            })
            .collect(),
    };
    from_vertices(&vertices, true)
}

pub fn ngon(count: i64, length: Option<f64>, radius: f64, transform: Option<&Matrix44>) -> Result<Path, PyErr> {
    let v = dxf_render::forms::ngon(count, length, Some(radius), 0.0, 0.0, false).map_err(render_err)?;
    from_forms(v, transform)
}

pub fn star(count: i64, r1: f64, r2: f64, transform: Option<&Matrix44>) -> Result<Path, PyErr> {
    let v = dxf_render::forms::star(count, r1, r2, 0.0, 0.0, false).map_err(render_err)?;
    from_forms(v, transform)
}

pub fn gear(count: i64, top: f64, bottom: f64, height: f64, outside: f64, transform: Option<&Matrix44>) -> Result<Path, PyErr> {
    let v = dxf_render::forms::gear(count, top, bottom, height, outside, 0.0, false).map_err(render_err)?;
    from_forms(v, transform)
}

fn f64_tok(v: &Value) -> Result<f64, PyErr> {
    if let Some(x) = v.as_f64() { return Ok(x); }
    if let Some(s) = v.as_str() {
        return match s {
            "nan" => Ok(f64::NAN),
            "inf" => Ok(f64::INFINITY),
            "-inf" => Ok(f64::NEG_INFINITY),
            _ => Err("ValueError"),
        };
    }
    Err("ValueError")
}

fn mat_from_json(v: &Value) -> Result<Option<Matrix44>, PyErr> {
    if v.is_null() {
        return Ok(None);
    }
    let a = v.as_array().ok_or("TypeError")?;
    let vals: Result<Vec<f64>, PyErr> = a.iter().map(f64_tok).collect();
    let vals = vals?;
    Ok(Some(Matrix44::from_slice(&vals).map_err(|_| "ValueError")?))
}

fn mat_to_json(m: &Matrix44) -> Value {
    Value::Array(m.as_array().iter().map(|x| serde_json::json!(x)).collect())
}

pub fn run(fn_: &str, a: &[Value]) -> Option<Result<Value, PyErr>> {
    let supported = matches!(
        fn_,
        "from_vertices"
            | "unit_circle"
            | "wedge"
            | "elliptic_transformation"
            | "basic_transformation"
            | "rect"
            | "ngon"
            | "star"
            | "gear"
            | "helix"
    );
    if !supported {
        return None;
    }
    Some((|| -> Result<Value, PyErr> {
        let f = |i: usize| -> Result<f64, PyErr> { f64_tok(&a[i]) };
        let n = |i: usize| -> Result<i64, PyErr> { a[i].as_i64().ok_or("TypeError") };
        Ok(match fn_ {
            "from_vertices" => {
                let verts: Result<Vec<Vec3>, PyErr> = a[0].as_array().unwrap().iter().map(vec_from_json).collect();
                path_to_json(&from_vertices(&verts?, a[1].as_bool().unwrap())?)
            }
            "unit_circle" => path_to_json(&unit_circle(f(0)?, f(1)?, n(2)?, mat_from_json(&a[3])?.as_ref())?),
            "wedge" => path_to_json(&wedge(f(0)?, f(1)?, n(2)?, mat_from_json(&a[3])?.as_ref())?),
            "elliptic_transformation" => mat_to_json(&elliptic_transformation(vec_from_json(&a[0])?, f(1)?, f(2)?, f(3)?)?),
            "basic_transformation" => mat_to_json(&basic_transformation(vec_from_json(&a[0])?, vec_from_json(&a[1])?, f(2)?)?),
            "rect" => path_to_json(&rect(f(0)?, f(1)?, mat_from_json(&a[2])?.as_ref())?),
            "ngon" => path_to_json(&ngon(n(0)?, if a[1].is_null() { None } else { Some(f(1)?) }, f(2)?, mat_from_json(&a[3])?.as_ref())?),
            "star" => path_to_json(&star(n(0)?, f(1)?, f(2)?, mat_from_json(&a[3])?.as_ref())?),
            "gear" => path_to_json(&gear(n(0)?, f(1)?, f(2)?, f(3)?, f(4)?, mat_from_json(&a[5])?.as_ref())?),
            "helix" => path_to_json(&helix(f(0)?, f(1)?, f(2)?, a[3].as_bool().unwrap(), n(4)?)?),
            _ => unreachable!("supported"),
        })
    })())
}
