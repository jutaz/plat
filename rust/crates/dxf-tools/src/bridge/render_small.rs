use crate::render_small::linetypes::LineTypeRenderer;
use crate::render_small::random_path::{random_2d_path, random_3d_path, PyRandom};
use crate::render_small::shape::Shape2d;
use crate::render_small::trace::{CurvedTrace, Face, LinearTrace, PolyPoint, Trace, TraceBuilder};
use dxf_math::bspline::BSpline;
use dxf_math::constructions::{Arc, GeoError};
use dxf_math::ocs::Ocs;
use crate::render_small::point::{virtual_entities as point_entities, PointPrimitive};
use crate::render_small::arrows::{self, ArrowEntity};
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

fn jfaces(fs: &[Face]) -> Value {
    json!(fs.iter().map(|f| f.iter().map(|p| j2(*p)).collect::<Vec<_>>()).collect::<Vec<_>>())
}

fn jpoly(p: &[(f64, f64)]) -> Value {
    json!(p.iter().map(|p| j2(*p)).collect::<Vec<_>>())
}

fn jstations(t: &Trace) -> Value {
    match t {
        Trace::Linear(l) => json!(l.stations.iter().map(|s| json!([j2(s.vertex), s.start_width, s.end_width])).collect::<Vec<_>>()),
        Trace::Curved(c) => json!(c.stations.iter().map(|s| json!([j2(s.0), j2(s.1)])).collect::<Vec<_>>()),
    }
}

fn trace_report(t: &Trace) -> Result<Value, GeoError> {
    Ok(json!({
        "len": match t { Trace::Linear(l) => l.stations.len(), Trace::Curved(c) => c.stations.len() },
        "stations": jstations(t),
        "faces": jfaces(&t.faces()?),
        "polygon": jpoly(&t.polygon()?),
    }))
}

fn rep(r: Result<Value, GeoError>) -> Value {
    r.unwrap_or_else(|e| err(e.name()))
}

fn linear_trace(a: &[Value]) -> Value {
    let mut t = LinearTrace::default();
    for s in a[0].as_array().expect("stations") {
        let s = s.as_array().expect("station");
        t.add_station(pt2(&s[0]), num(&s[1]), s.get(2).filter(|v| !v.is_null()).map(num));
    }
    rep(trace_report(&Trace::Linear(t)))
}

fn curved_spline(a: &[Value]) -> Value {
    rep((|| {
        let cps: Vec<Vec3> = a[0].as_array().expect("cps").iter().map(v3).collect();
        let sp = BSpline::new(cps, int(&a[1]), None, None)?;
        let t = CurvedTrace::from_spline(&sp, num(&a[2]), num(&a[3]), int(&a[4]))?;
        trace_report(&Trace::Curved(t))
    })())
}

fn curved_arc(a: &[Value]) -> Value {
    rep((|| {
        let arc = Arc::new(pt2(&a[0]), num(&a[1]), num(&a[2]), num(&a[3]), true);
        let t = CurvedTrace::from_arc(&arc, num(&a[4]), num(&a[5]), int(&a[6]))?;
        trace_report(&Trace::Curved(t))
    })())
}

fn trace_builder(a: &[Value]) -> Value {
    rep((|| {
        let pts: Vec<PolyPoint> = a[0]
            .as_array()
            .expect("points")
            .iter()
            .map(|p| {
                let p = p.as_array().expect("pt");
                PolyPoint { loc: (num(&p[0]), num(&p[1])), start_width: num(&p[2]), end_width: num(&p[3]), bulge: num(&p[4]) }
            })
            .collect();
        let tb = TraceBuilder::from_points(pts, a[1].as_bool().expect("closed"), int(&a[2]))?;
        let ocs = Ocs::new(v3(&a[3]));
        let elev = num(&a[4]);
        let w = |vs: Vec<Vec<Vec3>>| json!(vs.into_iter().map(|f| f.into_iter().map(j3).collect::<Vec<_>>()).collect::<Vec<_>>());
        Ok(json!({
            "len": tb.traces.len(),
            "kinds": tb.traces.iter().map(|t| matches!(t, Trace::Linear(_))).collect::<Vec<_>>(),
            "faces": jfaces(&tb.faces()?),
            "polygons": json!(tb.polygons()?.iter().map(|p| jpoly(p)).collect::<Vec<_>>()),
            "faces_wcs": w(tb.faces_wcs(&ocs, elev)?),
            "polygons_wcs": w(tb.polygons_wcs(&ocs, elev)?),
        }))
    })())
}

pub fn dispatch(fn_: &str, a: &[Value]) -> Option<Value> {
    Some(match fn_ {
        "point_entities" => rep((|| {
            let ext = a.get(2).filter(|v| !v.is_null()).map(v3);
            let ents = point_entities(v3(&a[0]), num(&a[1]), ext, num(&a[3]), int(&a[4]))?;
            Ok(json!(ents
                .into_iter()
                .map(|e| match e {
                    PointPrimitive::Line { start, end } => json!(["LINE", j3(start), j3(end)]),
                    PointPrimitive::Circle { center, radius, extrusion } =>
                        json!(["CIRCLE", j3(center), radius, extrusion.map(j3)]),
                })
                .collect::<Vec<_>>()))
        })()),
        "arrow_entities" => {
            let ents = arrows::virtual_entities(a[0].as_str().expect("name"), pt2(&a[1]), num(&a[2]), num(&a[3]));
            let z = |p: (f64, f64)| json!([p.0, p.1, 0.0]);
            json!(ents
                .into_iter()
                .map(|e| match e {
                    ArrowEntity::Line { start, end } => json!(["LINE", z(start), z(end)]),
                    ArrowEntity::LwPolyline { points, closed, const_width } => json!([
                        "LWPOLYLINE",
                        points.into_iter().map(|p| json!([p.0, p.1, p.2])).collect::<Vec<_>>(),
                        closed,
                        const_width
                    ]),
                    ArrowEntity::Solid { vtx } => json!(["SOLID", vtx.iter().map(|p| z(*p)).collect::<Vec<_>>()]),
                    ArrowEntity::Circle { center, radius } => json!(["CIRCLE", z(center), radius]),
                    ArrowEntity::Arc { center, radius, start_angle, end_angle } =>
                        json!(["ARC", z(center), radius, start_angle, end_angle]),
                })
                .collect::<Vec<_>>())
        }
        "arrow_names" => {
            let n = a[0].as_str().expect("name");
            json!({
                "contains": arrows::contains(n),
                "acad": arrows::is_acad_arrow(n),
                "ezdxf": arrows::is_ezdxf_arrow(n),
                "ext": arrows::has_extension_line(n),
                "block_name": arrows::block_name(n),
                "arrow_name": arrows::arrow_name(n),
                "conn": j2(arrows::connection_point(n, pt2(&a[1]), num(&a[2]), num(&a[3]))),
                "length": arrows::arrow_length(n, num(&a[2])),
            })
        }
        "linear_trace" => linear_trace(a),
        "curved_spline" => curved_spline(a),
        "curved_arc" => curved_arc(a),
        "trace_builder" => trace_builder(a),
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
