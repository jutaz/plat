//! npshapes + clipping portal (539, 541)
//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use dxf_shapes::npshapes::{
    self as np, PathCmd, Path2d, Points2d, Points3d, ShapeError, P2,
};
use dxf_math::bbox::BBox;
use dxf_shapes::clipping_portal::{bbox_of, matrix44, pts, ClippingPortal, ClippingShape, Pts};
use serde_json::{json, Value};
use std::fs;

fn num(v: &Value) -> f64 {
    if let Some(s) = v.as_str() {
        return match s {
            "inf" => f64::INFINITY,
            "-inf" => f64::NEG_INFINITY,
            "nan" => f64::NAN,
            _ => panic!("number"),
        };
    }
    v.as_f64().expect("number")
}

fn matrix(v: &Value) -> Vec<f64> {
    v.as_array().expect("matrix").iter().map(num).collect()
}

fn pt2(v: &Value) -> P2 {
    let a = v.as_array().expect("point");
    (num(&a[0]), num(&a[1]))
}

fn pt3(v: &Value) -> [f64; 3] {
    let a = v.as_array().expect("point");
    [num(&a[0]), num(&a[1]), a.get(2).map_or(0.0, num)]
}

fn jnum(x: f64) -> Value {
    if x.is_nan() {
        return json!("nan");
    }
    if x.is_infinite() {
        return if x > 0.0 { json!("inf") } else { json!("-inf") };
    }
    json!(x)
}

fn j2(p: P2) -> Value {
    json!([jnum(p.0), jnum(p.1)])
}

fn j2s(v: &[P2]) -> Value {
    Value::Array(v.iter().map(|p| j2(*p)).collect())
}

fn j3v(p: [f64; 3]) -> Value {
    json!([jnum(p[0]), jnum(p[1]), jnum(p[2])])
}

fn j3s(v: &[[f64; 3]]) -> Value {
    Value::Array(v.iter().map(|p| j3v(*p)).collect())
}

fn err(e: ShapeError) -> Value {
    json!({"error": e.name()})
}

fn res(r: Result<Value, ShapeError>) -> Value {
    r.unwrap_or_else(err)
}

fn bbox2(r: Result<Option<(P2, P2)>, ShapeError>) -> Value {
    res(r.map(|b| match b {
        None => json!([false]),
        Some((lo, hi)) => json!([true, j2(lo), j2(hi), j2((hi.0 - lo.0, hi.1 - lo.1))]),
    }))
}

fn bbox3(r: Result<Option<([f64; 3], [f64; 3])>, ShapeError>) -> Value {
    res(r.map(|b| match b {
        None => json!([false]),
        Some((lo, hi)) => json!([true, j3v(lo), j3v(hi), j3v([hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]])]),
    }))
}

fn points2d_op(p: &mut Points2d, op: &[Value]) -> Value {
    match op[0].as_str().expect("op") {
        "len" => json!(p.len()),
        "vertices" | "to_tuples" | "to_list" | "np" => j2s(&p.v),
        "extents" => res(p.extents().map(|(lo, hi)| json!([j2(lo), j2(hi)]))),
        "bbox" => bbox2(p.bbox()),
        "transform" => res(p.transform_inplace(&matrix(&op[1])).map(|_| j2s(&p.v))),
        "clone_independent" => {
            let before = p.clone();
            res(p.transform_inplace(&matrix(&op[1])).map(|_| json!([j2s(&p.v), j2s(&before.v)])))
        }
        other => panic!("points2d op {other}"),
    }
}

fn points3d_op(p: &mut Points3d, op: &[Value]) -> Value {
    match op[0].as_str().expect("op") {
        "len" => json!(p.v.len()),
        "vertices" | "np" => j3s(&p.v),
        "extents" => res(p.extents().map(|(lo, hi)| json!([j3v(lo), j3v(hi)]))),
        "bbox" => bbox3(p.bbox()),
        "transform" => res(p.transform_inplace(&matrix(&op[1])).map(|_| j3s(&p.v))),
        "clone_independent" => {
            let before = p.clone();
            res(p.transform_inplace(&matrix(&op[1])).map(|_| json!([j3s(&p.v), j3s(&before.v)])))
        }
        other => panic!("points3d op {other}"),
    }
}

/// Spec -> `Path2d`: `null`, `{"from_vertices", "close"}` or the observable
/// parts of an `ezdxf.path.Path` (`start`, `cv`, `codes`).
fn build_path_res(spec: &Value) -> Result<Path2d, ShapeError> {
    if spec.is_null() {
        return Ok(Path2d::empty());
    }
    if let Some(vs) = spec.get("from_vertices") {
        let raw = vs.as_array().expect("vertices");
        let pts: Vec<P2> = raw.iter().map(pt2).collect();
        let close = spec["close"].as_bool().expect("close");
        // Oracle: `vertices[0].isclose(vertices[-1])` on Vec3 (3 coords) or Vec2.
        let is_close = || {
            let (a, b) = (&raw[0], &raw[raw.len() - 1]);
            let (pa, pb) = (pt3(a), pt3(b));
            np::isclose(pa[0], pb[0], 1e-9, 1e-12) && np::isclose(pa[1], pb[1], 1e-9, 1e-12)
        };
        return Path2d::from_vertices(&pts, is_close, close);
    }
    let cv: Vec<P2> = spec["cv"].as_array().expect("cv").iter().map(pt2).collect();
    let codes: Vec<i8> = spec["codes"].as_array().expect("codes").iter().map(|c| c.as_i64().unwrap() as i8).collect();
    Path2d::from_path_parts(&cv, pt2(&spec["start"]), &codes)
}

fn build_path(spec: &Value) -> Path2d {
    build_path_res(spec).expect("build_path")
}

fn path_state(p: &Path2d) -> Value {
    json!([j2s(&p.v), p.c])
}

fn j3(p: P2) -> Value {
    json!([p.0, p.1, 0.0])
}

fn path_op(p: &mut Path2d, op: &[Value]) -> Value {
    match op[0].as_str().expect("op") {
        "state" => path_state(p),
        "len" => json!(p.len()),
        "start" => res(p.start().map(j2)),
        "end" => res(p.end().map(j2)),
        "cv" | "vertices" | "to_tuples" | "to_list" => j2s(&p.v),
        "codes" => json!(p.c),
        "commands" => Value::Array(
            p.commands()
                .into_iter()
                .map(|c| match c {
                    PathCmd::Line(e) => json!([np::CMD_LINE_TO, j2(e)]),
                    PathCmd::Move(e) => json!([np::CMD_MOVE_TO, j2(e)]),
                    PathCmd::Curve3 { end, ctrl } => json!([np::CMD_CURVE3_TO, j2(end), j2(ctrl)]),
                    PathCmd::Curve4 { end, ctrl1, ctrl2 } => {
                        json!([np::CMD_CURVE4_TO, j2(end), j2(ctrl1), j2(ctrl2)])
                    }
                })
                .collect(),
        ),
        "to_path" => {
            // `Path.from_vertices_and_commands`: empty vertices give a default Path;
            // control_vertices() is empty for paths without commands.
            let (start, end) = match (p.v.first(), p.v.last()) {
                (Some(s), Some(e)) => (j3(*s), j3(*e)),
                _ => (json!([0.0, 0.0, 0.0]), json!([0.0, 0.0, 0.0])),
            };
            let (cv, codes) = if p.v.is_empty() || p.c.is_empty() {
                (vec![], vec![])
            } else {
                (p.v.iter().map(|v| j3(*v)).collect(), p.c.clone())
            };
            let len = if p.v.is_empty() { 0 } else { p.c.len() };
            json!([start, end, cv, codes, len])
        }
        "flags" => json!([p.has_sub_paths(), p.is_closed(), p.has_lines(), p.has_curves()]),
        "extents" => res(p.extents().map(|(lo, hi)| json!([j2(lo), j2(hi)]))),
        "bbox" => bbox2(p.bbox()),
        "transform" => res(p.transform_inplace(&matrix(&op[1])).map(|_| path_state(p))),
        "sub_paths" => Value::Array(p.sub_paths().iter().map(path_state).collect()),
        "has_cw" => res(p.has_clockwise_orientation().map(|b| json!(b))),
        "reverse" => {
            p.reverse();
            path_state(p)
        }
        "clockwise" => res(p.clockwise().map(|_| path_state(p))),
        "counter_clockwise" => res(p.counter_clockwise().map(|_| path_state(p))),
        "flatten" => res(p.flattening(num(&op[1]), op[2].as_i64().expect("segments")).map(|v| j2s(&v))),
        "extend" => {
            let others: Vec<Path2d> = op[1].as_array().expect("paths").iter().map(build_path).collect();
            res(p.extend(&others).map(|_| path_state(p)))
        }
        other => panic!("path op {other}"),
    }
}

fn pts_of(v: &Value) -> Vec<P2> {
    v.as_array().expect("points").iter().map(pt2).collect()
}

fn bbox_json(b: &BBox) -> Value {
    if !b.has_data() {
        return json!([false]);
    }
    let s = b.size();
    json!([true, [b.min[0], b.min[1]], [b.max[0], b.max[1]], [s[0], s[1]]])
}

fn make_shape(spec: &Value) -> Result<ClippingShape, ShapeError> {
    let kind = spec[0].as_str().expect("kind");
    let pts = pts_of(&spec[1]);
    match kind {
        "rect" => ClippingShape::rect(&pts),
        "convex" => ClippingShape::convex(&pts),
        "concave" => ClippingShape::concave(&pts),
        "inverted" | "make_inverted" => {
            let outer = if spec[2].is_null() { BBox::empty(2) } else { bbox_of(&pts_of(&spec[2])) };
            ClippingShape::inverted(&pts, outer)
        }
        "best" => ClippingShape::best(&pts),
        other => panic!("shape kind {other}"),
    }
}

fn paths_of(v: &Value) -> Result<Vec<Path2d>, ShapeError> {
    v.as_array().expect("paths").iter().map(build_path_res).collect()
}

fn path_list(r: Result<Vec<Path2d>, ShapeError>) -> Value {
    res(r.map(|v| Value::Array(v.iter().map(path_state).collect())))
}

fn line_list(r: Result<Vec<(P2, P2)>, ShapeError>) -> Value {
    res(r.map(|v| Value::Array(v.into_iter().map(|(a, b)| json!([j2(a), j2(b)])).collect())))
}

fn pts_list(r: &[Pts]) -> Value {
    Value::Array(r.iter().map(|p| j2s(&p.borrow().v)).collect())
}

fn shape_op(s: &ClippingShape, op: &[Value]) -> Value {
    match op[0].as_str().expect("op") {
        "kind" => json!(s.kind_name()),
        "bbox" => bbox_json(&s.bbox()),
        "inside" => json!(s.is_completely_inside(&bbox_of(&pts_of(&op[1])))),
        "outside" => json!(s.is_completely_outside(&bbox_of(&pts_of(&op[1])))),
        "clip_point" => match s.clip_point(pt2(&op[1])) {
            Ok(Some(pt)) => j2(pt),
            Ok(None) => Value::Null,
            Err(e) => json!({"error": e.name()}),
        }
        "clip_line" => line_list(s.clip_line(pt2(&op[1]), pt2(&op[2]))),
        "clip_polyline" => match pts(pts_of(&op[1])) {
            Ok(input) => res(s.clip_polyline(&input).map(|r| pts_list(&r))),
            Err(e) => err(e),
        },
        "clip_polygon" => match pts(pts_of(&op[1])) {
            Ok(input) => res(s.clip_polygon(&input).map(|r| pts_list(&r))),
            Err(e) => err(e),
        },
        "clip_paths" => match paths_of(&op[1]) { Ok(paths) => path_list(s.clip_paths(&paths, num(&op[2]))), Err(e) => err(e) },
        "clip_filled_paths" => match paths_of(&op[1]) { Ok(paths) => path_list(s.clip_filled_paths(&paths, num(&op[2]))), Err(e) => err(e) },
        other => panic!("shape op {other}"),
    }
}

/// Named-callable registry for `ClippingPortal.foreach_stage`; every visit is recorded as
/// `[shape kind, transform | null, probe clip_point result | null]`.
fn foreach_stage_op(p: &ClippingPortal, spec: &Value) -> Value {
    let spec = spec.as_array().expect("callable");
    let name = spec[0].as_str().expect("callable name");
    let mut visits: Vec<Value> = Vec::new();
    p.foreach_stage(|shape, tf| {
        let probe = if name == "probe" {
            match shape.clip_point(pt2(&spec[1])) {
                Ok(v) => v,
                Err(e) => None,
            }
        } else {
            None
        };
        visits.push(json!([
            shape.kind_name(),
            tf.map_or(Value::Null, |m| json!(m.as_array())),
            probe.map_or(Value::Null, j2)
        ]));
        match name {
            "all" => true,
            "stop_at" => (visits.len() as i64) < spec[1].as_i64().expect("n"),
            "probe" => probe.is_some(),
            other => panic!("callable {other}"),
        }
    });
    Value::Array(visits)
}

fn portal_op(p: &mut ClippingPortal, op: &[Value]) -> Value {
    match op[0].as_str().expect("op") {
        "push" => res((|| {
            let shape = make_shape(&op[1])?;
            let m = if op[2].is_null() { None } else { Some(matrix44(&matrix(&op[2]))?) };
            p.push(shape, m);
            Ok(Value::Null)
        })()),
        "pop" => {
            p.pop();
            Value::Null
        }
        "active" => json!(p.is_active()),
        "depth" => json!(p.stack_depth()),
        "clip_point" => match p.clip_point(pt2(&op[1])) {
            Ok(Some(pt)) => j2(pt),
            Ok(None) => Value::Null,
            Err(e) => json!({"error": e.name()}),
        },
        "clip_line" => line_list(p.clip_line(pt2(&op[1]), pt2(&op[2]))),
        name @ ("clip_polyline" | "clip_polygon") => match pts(pts_of(&op[1])) {
            Ok(input) => {
                let r = if name == "clip_polyline" { p.clip_polyline(&input) } else { p.clip_polygon(&input) };
                res(r.map(|r| json!([pts_list(&r), j2s(&input.borrow().v)])))
            }
            Err(e) => err(e),
        },
        "clip_paths" => match paths_of(&op[1]) { Ok(paths) => path_list(p.clip_paths(paths, num(&op[2]))), Err(e) => err(e) },
        "clip_filled_paths" => match paths_of(&op[1]) { Ok(paths) => path_list(p.clip_filled_paths(paths, num(&op[2]))), Err(e) => err(e) },
        "foreach_stage" => foreach_stage_op(p, &op[1]),
        "transform_matrix" => res(matrix44(&matrix(&op[1])).map(|m| json!(p.transform_matrix(&m)))),
        other => panic!("portal op {other}"),
    }
}


fn jpts(v: &Value) -> Vec<P2> { v.as_array().expect("pts").iter().map(pt2).collect() }
fn jpaths(v: &Value) -> Result<Vec<Path2d>, ShapeError> { v.as_array().expect("paths").iter().map(build_path_res).collect() }
fn jmat_opt(v: &Value) -> Option<dxf_math::Matrix44> {
    if v.is_null() { None } else { Some(matrix44(&matrix(v)).expect("matrix")) }
}
fn shape_from_spec(spec: &Value) -> Result<ClippingShape, ShapeError> { make_shape(spec) }

fn run_cp_upstream(shape: &str, op: &str, c: &Value) -> Value {
    match shape {
        "rect" | "convex" | "concave" | "inverted" => {
            let s = match shape_from_spec(&c["spec"]) { Ok(s) => s, Err(e) => return err(e) };
            match op {
                "clip_point" => match s.clip_point(pt2(&c["point"])) {
                    Ok(Some(pt)) => j2(pt), Ok(None) => Value::Null, Err(e) => err(e),
                },
                "clip_line" => line_list(s.clip_line(pt2(&c["a"]), pt2(&c["b"]))),
                "clip_polyline" => match pts(jpts(&c["points"])) {
                    Ok(input) => res(s.clip_polyline(&input).map(|r| json!([pts_list(&r), j2s(&input.borrow().v)]))),
                    Err(e) => err(e),
                },
                "clip_polygon" => match pts(jpts(&c["points"])) {
                    Ok(input) => res(s.clip_polygon(&input).map(|r| json!([pts_list(&r), j2s(&input.borrow().v)]))),
                    Err(e) => err(e),
                }
                "clip_paths" => match jpaths(&c["paths"]) { Ok(paths) => path_list(s.clip_paths(&paths, num(&c["max_sagitta"]))), Err(e) => err(e) },
                "clip_filled_paths" => match jpaths(&c["paths"]) { Ok(paths) => path_list(s.clip_filled_paths(&paths, num(&c["max_sagitta"]))), Err(e) => err(e) },
                "is_completely_inside" => json!(s.is_completely_inside(&bbox_of(&jpts(&c["box"])))),
                "is_completely_outside" => json!(s.is_completely_outside(&bbox_of(&jpts(&c["box"])))),
                other => panic!("shape op {other}"),
            }
        }
        "best" => match op {
            "find_best_clipping_shape" => match ClippingShape::best(&jpts(&c["points"])) {
                Ok(s) => json!({"kind": s.kind_name(), "bbox": bbox_json(&s.bbox())}),
                Err(e) => err(e),
            },
            other => panic!("best op {other}"),
        },
        "portal" => {
            let mut p = ClippingPortal::new();
            for stage in c["stages"].as_array().expect("stages") {
                let s = match shape_from_spec(&stage[0]) { Ok(s) => s, Err(e) => return err(e) };
                let m = jmat_opt(&stage[1]);
                p.push(s, m);
            }
            match op {
                "clip_point" => match p.clip_point(pt2(&c["point"])) {
                    Ok(Some(pt)) => j2(pt), Ok(None) => Value::Null, Err(e) => err(e),
                },
                "clip_line" => line_list(p.clip_line(pt2(&c["a"]), pt2(&c["b"]))),
                "clip_polyline" => match pts(jpts(&c["points"])) {
                    Ok(input) => res(p.clip_polyline(&input).map(|r| json!([pts_list(&r), j2s(&input.borrow().v)]))),
                    Err(e) => err(e),
                },
                "clip_polygon" => match pts(jpts(&c["points"])) {
                    Ok(input) => res(p.clip_polygon(&input).map(|r| json!([pts_list(&r), j2s(&input.borrow().v)]))),
                    Err(e) => err(e),
                }
                "clip_paths" => match jpaths(&c["paths"]) { Ok(paths) => path_list(p.clip_paths(paths, num(&c["max_sagitta"]))), Err(e) => err(e) },
                "clip_filled_paths" => match jpaths(&c["paths"]) { Ok(paths) => path_list(p.clip_filled_paths(paths, num(&c["max_sagitta"]))), Err(e) => err(e) },
                other => panic!("portal op {other}"),
            }
        }
        "rect2d" => run_rect2d_upstream(op, c),
        "inverted2d" => run_inverted2d_upstream(op, c),
        other => panic!("cp_upstream shape {other}"),
    }
}

fn run_rect2d_upstream(op: &str, c: &Value) -> Value {
    use dxf_math::clipping::ClippingRect2d;
    let min = pt2(&c["min"]);
    let max = pt2(&c["max"]);
    let abs_tol = num(&c["abs_tol"]);
    let r = ClippingRect2d::new(min, max, abs_tol);
    match op {
        "new" => match r {
            Ok(rr) => json!({"ok": true, "bbox": [j2(rr.extmin()), j2(rr.extmax())]}),
            Err(e) => json!({"error": e.name()}),
        },
        "is_inside" => match r { Ok(rr) => match rr.is_inside(pt2(&c["point"])) { Ok(v) => json!(v), Err(e) => json!({"error": e.name()}) }, Err(e) => json!({"error": e.name()}) },
        "clip_line" => match r { Ok(rr) => match rr.clip_line(pt2(&c["a"]), pt2(&c["b"])) { Ok(v) => Value::Array(v.into_iter().map(|(a,b)| json!([j2(a),j2(b)])).collect()), Err(e) => json!({"error": e.name()}) }, Err(e) => json!({"error": e.name()}) },
        "clip_polyline" => match r { Ok(rr) => { let key = if c.get("polyline").is_some() { "polyline" } else { "points" }; match rr.clip_polyline(&jpts(&c[key])) { Ok(v) => Value::Array(v.into_iter().map(|part| j2s(&part)).collect()), Err(e) => json!({"error": e.name()}) } }, Err(e) => json!({"error": e.name()}) },
        "clip_polygon" => match r { Ok(rr) => { let key = if c.get("polygon").is_some() { "polygon" } else { "points" }; match rr.clip_polygon(&jpts(&c[key])) { Ok(v) => Value::Array(v.into_iter().map(|part| j2s(&part)).collect()), Err(e) => json!({"error": e.name()}) } }, Err(e) => json!({"error": e.name()}) },
        "has_intersection" => match r { Ok(rr) => {
            let b0 = pt2(&c["box"][0]); let b1 = pt2(&c["box"][1]);
            json!(rr.has_intersection(dxf_math::bbox::BBox::new(2, &[[b0.0,b0.1,0.0],[b1.0,b1.1,0.0]])))
        }, Err(e) => json!({"error": e.name()}) },
        other => panic!("rect2d op {other}"),
    }
}

fn run_inverted2d_upstream(op: &str, c: &Value) -> Value {
    use dxf_math::clipping::InvertedClippingPolygon2d;
    let points = jpts(&c["points"]);
    let outer = jpts(&c["outer"]);
    let abs_tol = num(&c["abs_tol"]);
    let r = InvertedClippingPolygon2d::new(points, (outer[0], outer[1]), abs_tol);
    match op {
        "new" => match r { Ok(_) => json!({"ok": true}), Err(e) => json!({"error": e.name()}) },
        "is_inside" => match r { Ok(rr) => match rr.is_inside(pt2(&c["point"])) { Ok(v) => json!(v), Err(e) => json!({"error": e.name()}) }, Err(e) => json!({"error": e.name()}) },
        "clip_line" => match r { Ok(rr) => match rr.clip_line(pt2(&c["a"]), pt2(&c["b"])) { Ok(v) => Value::Array(v.into_iter().map(|(a,b)| json!([j2(a),j2(b)])).collect()), Err(e) => json!({"error": e.name()}) }, Err(e) => json!({"error": e.name()}) },
        "clip_polyline" => match r { Ok(rr) => { let key = if c.get("polyline").is_some() { "polyline" } else { "points" }; match rr.clip_polyline(&jpts(&c[key])) { Ok(v) => Value::Array(v.into_iter().map(|part| j2s(&part)).collect()), Err(e) => json!({"error": e.name()}) } }, Err(e) => json!({"error": e.name()}) },
        "clip_polygon" => match r { Ok(rr) => { let key = if c.get("polygon").is_some() { "polygon" } else { "points" }; match rr.clip_polygon(&jpts(&c[key])) { Ok(v) => Value::Array(v.into_iter().map(|part| j2s(&part)).collect()), Err(e) => json!({"error": e.name()}) } }, Err(e) => json!({"error": e.name()}) },
        other => panic!("inverted2d op {other}"),
    }
}
fn run(c: &Value) -> Value {
    let fn_ = c["fn"].as_str().expect("fn");
    if let Some(shape) = c.get("shape").and_then(Value::as_str) {
        return run_cp_upstream(shape, fn_, c);
    }
    let a = c["args"].as_array().expect("args");
    match fn_ {
        "points2d" => {
            let mut p = if a[0].is_null() {
                Points2d::default()
            } else {
                let pts: Vec<_> = a[0].as_array().expect("pts").iter().map(pt2).collect();
                match Points2d::new(&pts) {
                    Ok(p) => p,
                    Err(e) => return err(e),
                }
            };
            Value::Array(a[1].as_array().expect("ops").iter().map(|op| points2d_op(&mut p, op.as_array().expect("op"))).collect())
        }
        "points3d" => {
            let mut p = if a[0].is_null() {
                Points3d::default()
            } else {
                let pts: Vec<_> = a[0].as_array().expect("pts").iter().map(pt3).collect();
                match Points3d::new(&pts) {
                    Ok(p) => p,
                    Err(e) => return err(e),
                }
            };
            Value::Array(a[1].as_array().expect("ops").iter().map(|op| points3d_op(&mut p, op.as_array().expect("op"))).collect())
        }
        "path" => {
            let mut p = match build_path_res(&a[0]) {
                Ok(p) => p,
                Err(e) => return err(e),
            };
            Value::Array(a[1].as_array().expect("ops").iter().map(|op| path_op(&mut p, op.as_array().expect("op"))).collect())
        }
        "concat" => {
            let paths: Vec<Path2d> = a[0].as_array().expect("paths").iter().map(build_path).collect();
            res(Path2d::concatenate(&paths).map(|p| path_state(&p)))
        }
        "single_paths" => {
            let paths: Vec<Path2d> = a[0].as_array().expect("paths").iter().map(build_path).collect();
            Value::Array(np::single_paths(&paths).iter().map(path_state).collect())
        }
        "orient_paths" => {
            let paths: Vec<Path2d> = a[0].as_array().expect("paths").iter().map(build_path).collect();
            res(np::orient_paths(&paths).map(|v| Value::Array(v.iter().map(path_state).collect())))
        }
        "shape" => match make_shape(&a[0]) {
            Err(e) => err(e),
            Ok(s) => Value::Array(a[1].as_array().expect("ops").iter().map(|op| shape_op(&s, op.as_array().expect("op"))).collect()),
        },
        "portal" => {
            let mut p = ClippingPortal::new();
            Value::Array(a[0].as_array().expect("ops").iter().map(|op| portal_op(&mut p, op.as_array().expect("op"))).collect())
        }
        other => panic!("unknown fn {other}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(|c| json!({"id": c["id"], "value": run(c)})).collect();
    fs::write(&args[2], serde_json::to_string_pretty(&json!({"results": results})).expect("serialize")).expect("write output");
}
