use crate::render_small::linetypes::LineTypeRenderer;
use crate::render_small::random_path::{random_2d_path, random_3d_path, PyRandom};
use crate::render_small::shape::Shape2d;
use crate::render_small::trace::{CurvedTrace, LinearTrace, PolyPoint, Trace, TraceBuilder};
use dxf_math::bspline::BSpline;
use dxf_math::constructions::{Arc, GeoError};
use dxf_math::ocs::Ocs;
use crate::render_small::point::{virtual_entities as point_entities, PointPrimitive};
use crate::render_small::arrows::{self, ArrowEntity};
use dxf_math::{Vec2, Vec3};
use serde_json::{json, Value};

fn num(v: &Value) -> f64 {
    if let Some(s) = v.as_str() {
        match s {
            "inf" => return f64::INFINITY,
            "-inf" => return f64::NEG_INFINITY,
            "nan" => return f64::NAN,
            _ => {}
        }
    }
    v.as_f64().expect("number")
}

fn int(v: &Value) -> i64 {
    v.as_i64().expect("int")
}

fn pt2(v: &Value) -> (f64, f64) {
    let a = v.as_array().expect("pair");
    (num(&a[0]), num(&a[1]))
}

fn pt2v(v: &Value) -> Vec2 {
    let a = v.as_array().expect("pair");
    Vec2::from_xy(num(&a[0]), num(&a[1]))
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

fn j2v(p: Vec2) -> Value {
    json!([jf(p.x), jf(p.y)])
}

fn jf(x: f64) -> Value {
    if x.is_nan() {
        json!("nan")
    } else if x.is_infinite() {
        if x.is_sign_positive() { json!("inf") } else { json!("-inf") }
    } else {
        json!(x)
    }
}

fn j3(p: Vec3) -> Value {
    json!([jf(p.x), jf(p.y), jf(p.z)])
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
            "translate" => match s.translate(pt2(&op[1])) {
                Ok(()) => Value::Null,
                Err(e) => err(e),
            },
            "scale" => match s.scale(num(&op[1]), num(&op[2])) {
                Ok(()) => Value::Null,
                Err(e) => err(e),
            },
            "scale_uniform" => match s.scale_uniform(num(&op[1])) {
                Ok(()) => Value::Null,
                Err(e) => err(e),
            },
            "rotate" => match s.rotate(num(&op[1]), op.get(2).filter(|c| !c.is_null()).map(pt2)) {
                Ok(()) => Value::Null,
                Err(e) => err(e),
            },
            "rotate_rad" => match s.rotate_rad(num(&op[1]), op.get(2).filter(|c| !c.is_null()).map(pt2)) {
                Ok(()) => Value::Null,
                Err(e) => err(e),
            },
            "append" => match s.append(pt2(&op[1])) {
                Ok(()) => Value::Null,
                Err(e) => err(e),
            },
            "extend" => match s.extend(&pts2(&op[1])) {
                Ok(()) => Value::Null,
                Err(e) => err(e),
            },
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
    match linetype_ops_inner(a) {
        Ok(v) => v,
        Err(e) => err(e),
    }
}

fn linetype_ops_inner(a: &[Value]) -> Result<Value, &'static str> {
    let dashes: Vec<f64> = a[0].as_array().expect("dashes").iter().map(num).collect();
    let mut r = LineTypeRenderer::new(&dashes)?;
    let seg = |s: Vec<(Vec3, Vec3)>| json!(s.into_iter().map(|(p, q)| json!([j3(p), j3(q)])).collect::<Vec<_>>());
    let mut results = vec![json!({ "is_solid": r.is_solid })];
    for op in a[1].as_array().expect("ops") {
        let op = op.as_array().expect("op");
        let v = match op[0].as_str().expect("op name") {
            "segment" => match r.line_segment(v3(&op[1]), v3(&op[2])) {
                Ok(s) => seg(s),
                Err(e) => err(e),
            },
            "segments" => {
                let vs: Vec<Vec3> = op[1].as_array().expect("verts").iter().map(v3).collect();
                match r.line_segments(&vs) {
                    Ok(s) => seg(s),
                    Err(e) => err(e),
                }
            }
            other => panic!("unknown linetype op {other}"),
        };
        results.push(v);
    }
    Ok(Value::Array(results))
}

fn jfaces(fs: &[ [dxf_math::Vec2;4] ]) -> Value {
    json!(fs.iter().map(|f| f.iter().map(|p| j2v(*p)).collect::<Vec<_>>()).collect::<Vec<_>>())
}

fn jpoly(p: &[dxf_math::Vec2]) -> Value {
    json!(p.iter().map(|p| j2v(*p)).collect::<Vec<_>>())
}

fn jstations(t: &Trace) -> Value {
    match t {
        Trace::Linear(l) => json!(l.stations.iter().map(|s| json!([j2v(s.vertex), jf(s.start_width), jf(s.end_width)])).collect::<Vec<_>>()),
        Trace::Curved(c) => json!(c.stations.iter().map(|s| json!([j2v(s.0), j2v(s.1)])).collect::<Vec<_>>()),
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
        t.add_station(pt2v(&s[0]), num(&s[1]), s.get(2).filter(|v| !v.is_null()).map(num));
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
                PolyPoint { loc: Vec2::from_xy(num(&p[0]), num(&p[1])), start_width: num(&p[2]), end_width: num(&p[3]), bulge: num(&p[4]), flags: 0 }
            })
            .collect();
        let tb = TraceBuilder::from_points(pts, a[1].as_bool().expect("closed"), int(&a[2]))?;
        let ocs = Ocs::try_new(v3(&a[3]))?;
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

fn linear_from_args(a: &[Value]) -> Result<LinearTrace, GeoError> {
    let mut t = LinearTrace::default();
    for s in a[0].as_array().expect("stations") {
        let s = s.as_array().expect("station");
        t.add_station(pt2v(&s[0]), num(&s[1]), s.get(2).filter(|v| !v.is_null()).map(num));
    }
    Ok(t)
}

fn spline_from_args(a: &[Value]) -> Result<CurvedTrace, GeoError> {
    let cps: Vec<Vec3> = a[0].as_array().expect("cps").iter().map(v3).collect();
    let sp = BSpline::new(cps, int(&a[1]), None, None)?;
    CurvedTrace::from_spline(&sp, num(&a[2]), num(&a[3]), int(&a[4]))
}

fn arc_from_args(a: &[Value]) -> Result<CurvedTrace, GeoError> {
    let arc = Arc::new(pt2(&a[0]), num(&a[1]), num(&a[2]), num(&a[3]), true);
    CurvedTrace::from_arc(&arc, num(&a[4]), num(&a[5]), int(&a[6]))
}

fn polyline_from_args(a: &[Value]) -> Result<(TraceBuilder, Ocs, f64), GeoError> {
    let kind = a[0].as_str().expect("kind");
    let pts: Vec<PolyPoint> = a[1]
        .as_array()
        .expect("points")
        .iter()
        .map(|p| {
            let p = p.as_array().expect("pt");
            let flags = p.get(5).and_then(|v| v.as_i64()).unwrap_or(0);
            PolyPoint {
                loc: Vec2::from_xy(num(&p[0]), num(&p[1])),
                start_width: num(&p[2]),
                end_width: num(&p[3]),
                bulge: num(&p[4]),
                flags,
            }
        })
        .collect();
    let closed = a[2].as_bool().expect("closed");
    let segments = int(&a[3]);
    let elev = num(&a[5]);
    let tb = TraceBuilder::from_polyline_points(kind, pts, closed, segments)?;
    let ocs = Ocs::try_new(v3(&a[4]))?;
    Ok((tb, ocs, elev))
}

fn linear_faces(a: &[Value]) -> Value { rep((|| Ok(json!({"faces": jfaces(&linear_from_args(a)?.faces()?)})))()) }
fn linear_polygon(a: &[Value]) -> Value { rep((|| Ok(json!({"polygon": jpoly(&linear_from_args(a)?.polygon()?)})))()) }
fn linear_hairlines(a: &[Value]) -> Value { rep((|| Ok(json!({"hairlines": linear_from_args(a)?.hairlines().iter().map(|p| jpoly(p)).collect::<Vec<_>>()})))()) }
fn spline_faces(a: &[Value]) -> Value { rep((|| Ok(json!({"faces": jfaces(&spline_from_args(a)?.faces()?)})))()) }
fn spline_polygon(a: &[Value]) -> Value { rep((|| Ok(json!({"polygon": jpoly(&spline_from_args(a)?.polygon()?)})))()) }
fn spline_hairlines(a: &[Value]) -> Value { rep((|| Ok(json!({"hairlines": spline_from_args(a)?.hairlines().iter().map(|p| jpoly(p)).collect::<Vec<_>>()})))()) }
fn arc_faces(a: &[Value]) -> Value { rep((|| Ok(json!({"faces": jfaces(&arc_from_args(a)?.faces()?)})))()) }
fn arc_polygon(a: &[Value]) -> Value { rep((|| Ok(json!({"polygon": jpoly(&arc_from_args(a)?.polygon()?)})))()) }
fn arc_hairlines(a: &[Value]) -> Value { rep((|| Ok(json!({"hairlines": arc_from_args(a)?.hairlines().iter().map(|p| jpoly(p)).collect::<Vec<_>>()})))()) }

fn polyline_faces(a: &[Value]) -> Value { rep((|| { let (tb,_,_) = polyline_from_args(a)?; Ok(json!({"faces": jfaces(&tb.faces()?)})) })()) }
fn polyline_faces_wcs(a: &[Value]) -> Value { rep((|| { let (tb,ocs,elev) = polyline_from_args(a)?; let w = |vs: Vec<Vec<Vec3>>| json!(vs.into_iter().map(|f| f.into_iter().map(j3).collect::<Vec<_>>()).collect::<Vec<_>>()); Ok(json!({"faces": w(tb.faces_wcs(&ocs, elev)?)})) })()) }
fn polyline_polygons(a: &[Value]) -> Value { rep((|| { let (tb,_,_) = polyline_from_args(a)?; Ok(json!({"polygons": tb.polygons()?.iter().map(|p| jpoly(p)).collect::<Vec<_>>()})) })()) }
fn polyline_polygons_wcs(a: &[Value]) -> Value { rep((|| { let (tb,ocs,elev) = polyline_from_args(a)?; Ok(json!({"polygons": tb.polygons_wcs(&ocs, elev)?.into_iter().map(|p| p.into_iter().map(j3).collect::<Vec<_>>()).collect::<Vec<_>>()})) })()) }
fn polyline_hairlines(a: &[Value]) -> Value { rep((|| { let (tb,_,_) = polyline_from_args(a)?; Ok(json!({"hairlines": tb.hairlines().iter().map(|p| jpoly(p)).collect::<Vec<_>>()})) })()) }
fn polyline_virtual_entities(a: &[Value]) -> Value { rep((|| {
    let (tb, _ocs, _elev) = polyline_from_args(a)?;
    let dxftype = a[6].as_str().expect("dxftype");
    let ents = tb.virtual_entities(dxftype)?;
    Ok(json!({"entities": ents.into_iter().map(|e| json!({"type": e.dxftype, "vtx0": [jf(e.vtx[0].x), jf(e.vtx[0].y), 0.0], "vtx1": [jf(e.vtx[1].x), jf(e.vtx[1].y), 0.0], "vtx2": [jf(e.vtx[2].x), jf(e.vtx[2].y), 0.0], "vtx3": [jf(e.vtx[3].x), jf(e.vtx[3].y), 0.0]})).collect::<Vec<_>>()}))
})()) }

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
        "linear_faces" => linear_faces(a),
        "linear_polygon" => linear_polygon(a),
        "linear_hairlines" => linear_hairlines(a),
        "spline_faces" => spline_faces(a),
        "spline_polygon" => spline_polygon(a),
        "spline_hairlines" => spline_hairlines(a),
        "arc_faces" => arc_faces(a),
        "arc_polygon" => arc_polygon(a),
        "arc_hairlines" => arc_hairlines(a),
        "polyline_faces" => polyline_faces(a),
        "polyline_faces_wcs" => polyline_faces_wcs(a),
        "polyline_polygons" => polyline_polygons(a),
        "polyline_polygons_wcs" => polyline_polygons_wcs(a),
        "polyline_hairlines" => polyline_hairlines(a),
        "polyline_virtual_entities" => polyline_virtual_entities(a),
        "shape_ops" => shape_ops(a),
        "linetype_ops" => linetype_ops(a),
        "mat44_ops" => mat44_ops(a),
        "r12spline" => rep((|| {
            let pts: Vec<Vec3> = a[0].as_array().expect("pts").iter().map(v3).collect();
            let ucs = match a[4].as_array() {
                Some(u) => Some(dxf_math::ucs::Ucs::new(v3(&u[0]), Some(v3(&u[1])), Some(v3(&u[2])), None)?),
                None => None,
            };
            let v = crate::render_small::curves::r12spline_approximate(
                pts, int(&a[1]), a[2].as_bool().expect("closed"), int(&a[3]), ucs.as_ref(),
            )?;
            Ok(jverts(v))
        })()),
        "cy_bezier_from_ellipse" => rep((|| {
            let r = crate::render_small::curves::cubic_bezier_from_ellipse(
                v3(&a[0]), v3(&a[1]), v3(&a[2]), num(&a[3]), num(&a[4]), num(&a[5]), int(&a[6]),
            )?;
            Ok(json!(r.into_iter().map(|c| c.into_iter().map(j3).collect::<Vec<_>>()).collect::<Vec<_>>()))
        })()),
        "curve_bezier" => curve_bezier(a),
        "curve_spline" => curve_spline(a),
        "curve_euler" => curve_euler(a),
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

fn jverts(v: Vec<Vec3>) -> Value {
    json!(v.into_iter().map(j3).collect::<Vec<_>>())
}

fn opt_v3(v: &Value) -> Option<Vec3> {
    if v.is_null() {
        None
    } else {
        Some(v3(v))
    }
}

fn curve_bezier(a: &[Value]) -> Value {
    use crate::render_small::curves::BezierCurve;
    rep((|| {
        let mut b = BezierCurve::default();
        for op in a[0].as_array().expect("ops") {
            let op = op.as_array().expect("op");
            match op[0].as_str().expect("name") {
                "start" => b.start(v3(&op[1]), v3(&op[2])),
                _ => b.append(v3(&op[1]), v3(&op[2]), opt_v3(&op[3]), int(&op[4])),
            }
        }
        let (v, is3d) = b.render(a[1].as_bool().expect("force3d"))?;
        Ok(json!({ "is3d": is3d, "vertices": jverts(v) }))
    })())
}

fn curve_spline(a: &[Value]) -> Value {
    use crate::render_small::curves::{render_spline, SplineKind};
    rep((|| {
        let kind = match a[0].as_str().expect("kind") {
            "fit" => SplineKind::FitPoints,
            "open" => SplineKind::Open,
            "uniform" => SplineKind::Uniform,
            "closed" => SplineKind::Closed,
            "open_r" => SplineKind::OpenRational,
            "uniform_r" => SplineKind::UniformRational,
            _ => SplineKind::ClosedRational,
        };
        let pts: Vec<Vec3> = a[1].as_array().expect("pts").iter().map(v3).collect();
        let weights = a[5].as_array().map(|w| w.iter().map(num).collect::<Vec<f64>>());
        let (v, is3d) = render_spline(kind, pts, int(&a[2]), int(&a[3]), a[4].as_str().expect("method"), weights)?;
        Ok(json!({ "is3d": is3d, "vertices": jverts(v) }))
    })())
}

fn curve_euler(a: &[Value]) -> Value {
    use dxf_math::euler::{euler_bspline, EulerSpiral};
    use dxf_math::Matrix44;
    rep((|| {
        let m = match a.get(5).and_then(|m| m.as_array()) {
            Some(vals) => {
                let vals: Vec<f64> = vals.iter().map(num).collect();
                Some(Matrix44::from_slice(&vals).map_err(|_| GeoError::Value)?)
            }
            None => None,
        };
        let tf = |p: Vec3| match &m {
            Some(m) => {
                let r = m.transform(p.x, p.y, p.z);
                Vec3::from_xyz(r[0], r[1], r[2])
            }
            None => p,
        };
        let curvature = num(&a[0]);
        let length = num(&a[2]);
        if a[1].as_str() == Some("polyline") {
            let pts = EulerSpiral::new(curvature)?.approximate(length, int(&a[3]))?;
            return Ok(json!({ "vertices": jverts(pts.into_iter().map(tf).collect()) }));
        }
        let s = euler_bspline(curvature, length, int(&a[3]), int(&a[4]), "uniform")?;
        Ok(json!({
            "degree": s.degree(),
            "knots": s.knot_list(),
            "cps": jverts(s.control_points().into_iter().map(tf).collect()),
        }))
    })())
}

/// Cython `Matrix44` row/column/origin/array helpers (test_903) on top of
/// the dxf-math `Matrix44` get/set/transform primitives.
fn mat44_ops(a: &[Value]) -> Value {
    use dxf_math::Matrix44;
    let vals: Vec<f64> = a[0].as_array().expect("m").iter().map(num).collect();
    let mut m = match Matrix44::from_slice(&vals) {
        Ok(m) => m,
        Err(_) => return err("ValueError"),
    };
    let row_or_col_err = || err("IndexError");
    let mut results = vec![];
    for op in a[1].as_array().expect("ops") {
        let op = op.as_array().expect("op");
        let r = match op[0].as_str().expect("name") {
            "set_row" | "set_col" => {
                let idx = int(&op[1]);
                if !(0..4).contains(&idx) {
                    results.push(row_or_col_err());
                    continue;
                }
                let is_row = op[0].as_str() == Some("set_row");
                for (i, v) in op[2].as_array().expect("vals").iter().take(4).enumerate() {
                    let (r, c) = if is_row { (idx, i as i64) } else { (i as i64, idx) };
                    m.set(r, c, num(v)).expect("in range");
                }
                Value::Null
            }
            "get_row" => match m.get_row(int(&op[1])) {
                Ok(r) => json!(r),
                Err(_) => row_or_col_err(),
            },
            "get_col" => {
                let c = int(&op[1]);
                if !(0..4).contains(&c) {
                    row_or_col_err()
                } else {
                    json!((0..4).map(|r| m.get(r, c).expect("in range")).collect::<Vec<_>>())
                }
            }
            "copy" => {
                // value semantics: the snapshot is independent of later edits
                json!(m.as_array())
            }
            "origin" => {
                let v = m.as_array();
                json!([v[12], v[13], v[14]])
            }
            "all" => json!(m.as_array()),
            "fast_2d_transform" => {
                let v = m.as_array();
                json!(op[1]
                    .as_array()
                    .expect("pts")
                    .iter()
                    .map(|p| {
                        let (x, y) = pt2(p);
                        [x * v[0] + y * v[4] + v[12], x * v[1] + y * v[5] + v[13]]
                    })
                    .collect::<Vec<_>>())
            }
            "transform_array_inplace" => {
                let ndim = int(&op[2]);
                let rows: Vec<Vec<f64>> = op[1]
                    .as_array()
                    .expect("array")
                    .iter()
                    .map(|r| r.as_array().expect("row").iter().map(num).collect())
                    .collect();
                let width = rows.first().map_or(0, |r| r.len());
                if ndim != 2 && ndim != 3 {
                    err("ValueError")
                } else if width < ndim as usize {
                    err("AssertionError")
                } else {
                    json!(rows
                        .into_iter()
                        .map(|mut r| {
                            let n = if ndim == 2 {
                                let v = m.as_array();
                                [r[0] * v[0] + r[1] * v[4] + v[12], r[0] * v[1] + r[1] * v[5] + v[13], 0.0]
                            } else {
                                m.transform(r[0], r[1], r[2])
                            };
                            r[0] = n[0];
                            r[1] = n[1];
                            if ndim == 3 {
                                r[2] = n[2];
                            }
                            r
                        })
                        .collect::<Vec<_>>())
                }
            }
            other => panic!("mat44 op {other}"),
        };
        results.push(r);
    }
    Value::Array(results)
}
