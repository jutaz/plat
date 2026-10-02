//! JSON bridge for the drawing.json parity cases (op-scripts, first error aborts).
use dxf_shapes::npshapes::{Path2d, P2};
use serde_json::{json, Value};

use crate::json::{
    build_path, geojson_polygons, geojson_ring, orient_paths, ring_jv, to_value, Config,
    CustomJsonBackend, GeoJsonBackend, Jv, PropertiesMaker, Props, Transform,
};
use crate::pynum::PyErr;

pub(crate) fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

pub(crate) fn p2(v: &Value) -> P2 {
    (f(&v[0]), f(&v[1]))
}

pub(crate) fn pts(v: &Value) -> Vec<P2> {
    v.as_array().unwrap().iter().map(p2).collect()
}

fn props(v: &Value) -> Props {
    Props {
        color: v[0].as_str().unwrap().to_string(),
        lineweight: f(&v[1]),
        layer: v[2].as_str().unwrap().to_string(),
    }
}

pub(crate) fn path(v: &Value) -> Path2d {
    if v.get("none").is_some() {
        return Path2d::empty();
    }
    let ops: Vec<(char, Vec<P2>)> = v["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|op| {
            let a = op.as_array().unwrap();
            (a[0].as_str().unwrap().chars().next().unwrap(), a[1..].iter().map(p2).collect())
        })
        .collect();
    build_path(p2(&v["start"]), &ops)
}

pub(crate) fn paths(v: &Value) -> Vec<Path2d> {
    v.as_array().unwrap().iter().map(path).collect()
}

fn config(v: &Value) -> Config {
    Config {
        min_lineweight: v[0].as_f64(),
        lineweight_scaling: f(&v[1]),
        max_flattening_distance: f(&v[2]),
    }
}

fn transform(v: &Value) -> Transform {
    match v.as_f64() {
        Some(tol) => Transform::WorldMercator(tol),
        None => Transform::None,
    }
}

fn indent(v: &Value) -> String {
    match v.as_u64() {
        Some(n) => " ".repeat(n as usize),
        None => v.as_str().unwrap().to_string(),
    }
}

pub(crate) fn lines(v: &Value) -> Vec<(P2, P2)> {
    v.as_array().unwrap().iter().map(|l| (p2(&l[0]), p2(&l[1]))).collect()
}

fn script(spec: &Value, ops: &[Value]) -> Result<Value, PyErr> {
    enum B {
        Custom(CustomJsonBackend),
        Geo(GeoJsonBackend),
    }
    let mut b = if spec["kind"] == "custom" {
        B::Custom(CustomJsonBackend::new(spec["orient"].as_bool().unwrap()))
    } else {
        let maker = if spec["maker"] == "empty" { PropertiesMaker::Empty } else { PropertiesMaker::Default };
        B::Geo(GeoJsonBackend::new(maker, transform(&spec["tf"])))
    };
    let mut out = vec![];
    for op in ops {
        let a = op.as_array().unwrap();
        match (a[0].as_str().unwrap(), &mut b) {
            ("configure", B::Custom(x)) => x.configure(&config(&a[1])),
            ("configure", B::Geo(x)) => x.configure(&config(&a[1])),
            ("clear", B::Custom(x)) => x.clear(),
            ("clear", B::Geo(x)) => x.clear(),
            ("point", B::Custom(x)) => x.draw_point(p2(&a[1]), &props(&a[2])),
            ("point", B::Geo(x)) => x.draw_point(p2(&a[1]), &props(&a[2])),
            ("line", B::Custom(x)) => x.draw_line(p2(&a[1]), p2(&a[2]), &props(&a[3])),
            ("line", B::Geo(x)) => x.draw_line(p2(&a[1]), p2(&a[2]), &props(&a[3])),
            ("solid_lines", B::Custom(x)) => x.draw_solid_lines(&lines(&a[1]), &props(&a[2])),
            ("solid_lines", B::Geo(x)) => x.draw_solid_lines(&lines(&a[1]), &props(&a[2])),
            ("path", B::Custom(x)) => x.draw_path(&path(&a[1]), &props(&a[2])),
            ("path", B::Geo(x)) => x.draw_path(&path(&a[1]), &props(&a[2]))?,
            ("filled_paths", B::Custom(x)) => x.draw_filled_paths(&paths(&a[1]), &props(&a[2]))?,
            ("filled_paths", B::Geo(x)) => x.draw_filled_paths(&paths(&a[1]), &props(&a[2]))?,
            ("polygon", B::Custom(x)) => x.draw_filled_polygon(&pts(&a[1]), &props(&a[2])),
            ("polygon", B::Geo(x)) => x.draw_filled_polygon(&pts(&a[1]), &props(&a[2])),
            ("image", B::Custom(x)) => x.draw_image(),
            ("image", B::Geo(x)) => x.draw_image(),
            ("background", B::Custom(x)) => x.set_background(a[1].as_str().unwrap()),
            ("background", B::Geo(x)) => x.set_background(a[1].as_str().unwrap()),
            ("finalize", B::Custom(x)) => x.finalize(),
            ("finalize", B::Geo(x)) => x.finalize(),
            ("enter", B::Custom(x)) => x.enter_entity(),
            ("enter", B::Geo(x)) => x.enter_entity(),
            ("exit", B::Custom(x)) => x.exit_entity(),
            ("exit", B::Geo(x)) => x.exit_entity(),
            ("data", B::Custom(x)) => out.push(to_value(&x.get_json_data())),
            ("data", B::Geo(x)) => out.push(to_value(&x.get_json_data())),
            ("string", B::Custom(x)) => out.push(json!(x.get_string(&indent(&a[1])))),
            ("string", B::Geo(x)) => out.push(json!(x.get_string(&indent(&a[1])))),
            (other, _) => panic!("unknown backend op {other}"),
        }
    }
    Ok(Value::Array(out))
}

fn resultj<T>(r: Result<T, PyErr>, ok: impl Fn(T) -> Value) -> Value {
    match r {
        Ok(v) => ok(v),
        Err(e) => json!({"error": e}),
    }
}

fn path2d_json(p: &Path2d) -> Value {
    json!([p.v.iter().map(|q| json!([q.0, q.1])).collect::<Vec<_>>(), p.c])
}

pub fn run(fname: &str, a: &[Value]) -> Option<Value> {
    Some(match fname {
        "json_script" => resultj(script(&a[0], &a[1..]), |v| v),
        "json_ring" => resultj(
            geojson_ring(&path(&a[0]), a[1].as_bool().unwrap(), f(&a[2]), transform(&a[3])),
            |r| to_value(&ring_jv(&r)),
        ),
        "json_polygons" => resultj(geojson_polygons(&path(&a[0]), f(&a[1]), transform(&a[2])), |polys| {
            to_value(&Jv::List(
                polys.iter().map(|poly| Jv::List(poly.iter().map(ring_jv).collect())).collect(),
            ))
        }),
        "json_orient" => resultj(orient_paths(&paths(&a[0])), |ps| {
            Value::Array(ps.iter().map(path2d_json).collect())
        }),
        _ => return None,
    })
}
