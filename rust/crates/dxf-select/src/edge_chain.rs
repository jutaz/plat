//! `ezdxf.edgesmith` chain builders: `polyline2d_from_chain`,
//! `polyline_path_from_chain`, `edge_path_from_chain`, `path2d_from_chain`
//! and the SPLINE branch of `is_closed_entity`.

use crate::edgesmith::{dist, make_edge_2d, make_polyline_points, parse_ent, v3, Ent, P2, R};
use dxf_edgeminer::{self as em, Edge};
use dxf_math::bspline::{fit_points_to_cad_cv, round_knots, BSpline};
use dxf_math::constructions::GeoError;
use dxf_math::bezier::cubic_bezier_arc_parameters;
use dxf_math::ellipse::EllipseGeom;
use dxf_math::Vec3;
use dxf_path::tools::add_bezier4p;
use dxf_path::Path;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::f64::consts::TAU;

const LEN_TOL: f64 = 1e-9;
const KNOT_TOLERANCE: f64 = 1e-10;

fn py_mod(a: f64, b: f64) -> f64 {
    let m = a % b;
    if m != 0.0 && (m < 0.0) != (b < 0.0) {
        m + b
    } else {
        m
    }
}

fn parse_point(value: &Value) -> R<Vec3> {
    let a = value.as_array().ok_or("TypeError")?;
    let g = |i: usize| a.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0);
    Ok(Vec3::from_xyz(g(0), g(1), g(2)))
}

fn parse_points(value: &Value) -> R<Vec<Vec3>> {
    value
        .as_array()
        .ok_or("TypeError")?
        .iter()
        .map(parse_point)
        .collect()
}

fn parse_float_sequence(value: &Value) -> R<Vec<f64>> {
    value
        .as_array()
        .ok_or("TypeError")?
        .iter()
        .map(|v| v.as_f64().ok_or_else(|| "TypeError".to_string()))
        .collect()
}

fn bspline_is_closed(bspline: &BSpline) -> Value {
    let cps = bspline.control_points();
    if cps.len() < 3 {
        return json!(false);
    }
    json!(cps[0].isclose(cps[cps.len() - 1], 1e-9, LEN_TOL))
}

fn spline_closed(case: &Value) -> R<Value> {
    let controls = match case.get("control_points") {
        Some(value) => parse_points(value)?,
        None => Vec::new(),
    };
    if !controls.is_empty() {
        let degree = match case.get("degree") {
            Some(value) => value.as_i64().ok_or("TypeError")?,
            None => 3,
        };
        let order = degree.checked_add(1).ok_or("TypeError")?;
        let knots = match case.get("knots") {
            Some(value) => {
                let knots = parse_float_sequence(value)?;
                if knots.is_empty() {
                    None
                } else {
                    Some(round_knots(&knots, KNOT_TOLERANCE))
                }
            }
            None => None,
        };
        let weights = match case.get("weights") {
            Some(value) => {
                let weights = parse_float_sequence(value)?;
                if weights.is_empty() {
                    None
                } else {
                    Some(weights)
                }
            }
            None => None,
        };
        let bspline = match BSpline::new(controls, order, knots, weights) {
            Ok(bspline) => bspline,
            Err(GeoError::Value) | Err(GeoError::DxfValue) => return Ok(json!(false)),
            Err(err) => return Err(err.name().to_string()),
        };
        return Ok(bspline_is_closed(&bspline));
    }
    let fit = parse_points(case.get("fit_points").ok_or("TypeError")?)?;
    if fit.is_empty() {
        return Ok(json!(false));
    }
    let tangents = match (case.get("start_tangent"), case.get("end_tangent")) {
        (Some(start), Some(end)) => Some(vec![parse_point(start)?, parse_point(end)?]),
        _ => None,
    };
    let bspline = match fit_points_to_cad_cv(&fit, tangents.as_deref()) {
        Ok(bspline) => bspline,
        Err(GeoError::Value) | Err(GeoError::DxfValue) => return Ok(json!(false)),
        Err(err) => return Err(err.name().to_string()),
    };
    Ok(bspline_is_closed(&bspline))
}

enum PEdge {
    Line(P2, P2),
    Arc { c: P2, r: f64, sa: f64, ea: f64, ccw: bool },
}

impl PEdge {
    fn real_start(&self) -> P2 {
        match self {
            PEdge::Line(s, _) => *s,
            PEdge::Arc { c, r, sa, ea, ccw } => {
                let a = if *ccw { *sa } else { *ea };
                arc_point(*c, *r, a)
            }
        }
    }

    fn real_end(&self) -> P2 {
        match self {
            PEdge::Line(_, e) => *e,
            PEdge::Arc { c, r, sa, ea, ccw } => {
                let a = if *ccw { *ea } else { *sa };
                arc_point(*c, *r, a)
            }
        }
    }

    fn to_json(&self) -> Value {
        match self {
            PEdge::Line(s, e) => json!(["line", s.0, s.1, e.0, e.1]),
            PEdge::Arc { c, r, sa, ea, ccw } => json!(["arc", c.0, c.1, r, sa, ea, ccw]),
        }
    }
}

fn arc_point(c: P2, r: f64, deg: f64) -> P2 {
    let rad = deg.to_radians();
    (c.0 + rad.cos() * r, c.1 + rad.sin() * r)
}

fn close_gaps(edges: Vec<PEdge>, len_tol: f64) -> Vec<PEdge> {
    if edges.len() < 2 {
        return edges;
    }
    let first_start = edges[0].real_start();
    let mut end_point = edges[0].real_end();
    let mut it = edges.into_iter();
    let mut out = vec![it.next().unwrap()];
    for edge in it {
        if dist(end_point, edge.real_start()) > len_tol {
            out.push(PEdge::Line(end_point, edge.real_start()));
        }
        end_point = edge.real_end();
        out.push(edge);
    }
    if dist(end_point, first_start) > len_tol {
        out.push(PEdge::Line(end_point, first_start));
    }
    out
}

fn edge_path(edges: &[Edge], payloads: &HashMap<usize, Ent>) -> R<Vec<PEdge>> {
    let mut out = Vec::new();
    for edge in edges {
        let reverse = edge.is_reverse;
        match payloads.get(&edge.id) {
            Some(Ent::Line { s, e }) => {
                out.push(if reverse { PEdge::Line(*e, *s) } else { PEdge::Line(*s, *e) });
            }
            Some(Ent::Arc { c, r, sa, ea }) => {
                out.push(PEdge::Arc { c: *c, r: *r, sa: *sa, ea: *ea, ccw: !reverse });
            }
            Some(Ent::Lw { .. }) => return Err("NotImplementedError".into()),
            _ => out.push(PEdge::Line((edge.start.x, edge.start.y), (edge.end.x, edge.end.y))),
        }
    }
    Ok(close_gaps(out, LEN_TOL))
}

fn arc_path(c: P2, radius: f64, sa: f64, ea: f64) -> R<Path> {
    let mut path = Path::default();
    let radius = radius.abs();
    if radius <= 1e-12 {
        return Ok(path);
    }
    let g = EllipseGeom::from_arc(v3(c), radius, Vec3::from_xyz(0.0, 0.0, 1.0), sa, ea, true)
        .map_err(|_| "ValueError".to_string())?;
    let span = g.param_span();
    if span.abs() < 1e-9 {
        return Ok(path);
    }
    path.set_start(g.start_point().map_err(|_| "ValueError".to_string())?).map_err(|e| e.to_string())?;
    let start = py_mod(g.start_param, TAU);
    let mut end = start + span;
    while start > end {
        end += TAU;
    }
    let curves = cubic_bezier_arc_parameters(start, end, 1).map_err(|_| "ValueError".to_string())?;
    let curves: Vec<Vec<Vec3>> = curves
        .iter()
        .map(|c| c.iter().map(|p| g.center.add(g.major_axis.mul(p.x)).add(g.minor_axis.mul(p.y))).collect())
        .collect();
    add_bezier4p(&mut path, &curves).map_err(|e| e.to_string())?;
    Ok(path)
}

fn path2d(edges: &[Edge], payloads: &HashMap<usize, Ent>) -> R<Value> {
    let mut main = Path::default();
    for edge in edges {
        let sub = match payloads.get(&edge.id) {
            Some(Ent::Line { s, e }) => {
                let mut p = Path::new(v3(*s)).map_err(|e| e.to_string())?;
                p.line_to(v3(*e)).map_err(|e| e.to_string())?;
                p
            }
            Some(Ent::Arc { c, r, sa, ea }) => arc_path(*c, *r, *sa, *ea)?,
            _ => return Err("NotImplementedError".into()),
        };
        let sub = if edge.is_reverse { sub.reversed() } else { sub };
        main.append_path(&sub).map_err(|e| e.to_string())?;
    }
    let vertices: Vec<Value> = main.control_vertices().iter().map(|v| json!([v.x, v.y, v.z])).collect();
    let s = main.start();
    Ok(json!({
        "commands": main.command_codes(),
        "vertices": vertices,
        "start": [s.x, s.y, s.z],
        "is_closed": main.is_closed(),
        "has_curves": main.has_curves(),
        "has_lines": main.has_lines(),
    }))
}

pub fn run_inner(case: &Value) -> R<Value> {
    let ty = case.get("ty").and_then(|t| t.as_str()).ok_or("TypeError")?;
    if ty == "spline_closed" {
        return spline_closed(case);
    }
    let specs = case.get("entities").and_then(|e| e.as_array()).ok_or("TypeError")?;
    let mut edges: Vec<Edge> = Vec::new();
    let mut payloads: HashMap<usize, Ent> = HashMap::new();
    for spec in specs {
        let ent = parse_ent(spec)?;
        let Some(mut edge) = make_edge_2d(&ent, em::GAP_TOL) else { continue };
        payloads.insert(edge.id, ent);
        if spec.get("reversed").and_then(|r| r.as_bool()).unwrap_or(false) {
            edge = edge.reversed();
        }
        edges.push(edge);
    }
    match ty {
        "polyline2d" | "polyline_path" => {
            let pts = make_polyline_points(&edges, &payloads);
            let verts: Vec<Value> = pts.iter().map(|(p, b)| json!([p.0, p.1, b])).collect();
            if ty == "polyline2d" {
                return Ok(json!(verts));
            }
            Ok(json!({"vertices": if edges.is_empty() { vec![] } else { verts }, "is_closed": true, "flags": 3}))
        }
        "edge_path" => {
            let out = if edges.is_empty() { vec![] } else { edge_path(&edges, &payloads)? };
            Ok(json!({"flags": 1, "edges": out.iter().map(|e| e.to_json()).collect::<Vec<_>>()}))
        }
        "path2d" => {
            path2d(&edges, &payloads)
        }
        _ => Err("ValueError".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dxf_math::constructions::GeoError;

    fn spline_case(fit_points: Value) -> Value {
        json!({
            "id": "spline_closed",
            "lane": "edge_chain",
            "ty": "spline_closed",
            "fit_points": fit_points,
        })
    }

    #[test]
    fn spline_closed_invalid_nonempty_fit_points_are_caught_like_edgesmith() {
        let invalid = [
            (
                "single_point",
                vec![Vec3::from_xyz(7.0, 8.0, 9.0)],
            ),
            (
                "duplicate_consecutive",
                vec![
                    Vec3::from_xyz(0.0, 0.0, 0.0),
                    Vec3::from_xyz(1.0, 0.0, 0.0),
                    Vec3::from_xyz(1.0, 0.0, 0.0),
                    Vec3::from_xyz(2.0, 1.0, 0.0),
                ],
            ),
            (
                "all_coincide",
                vec![
                    Vec3::from_xyz(1.0, 2.0, 3.0),
                    Vec3::from_xyz(1.0, 2.0, 3.0),
                    Vec3::from_xyz(1.0, 2.0, 3.0),
                ],
            ),
        ];
        for (name, pts) in invalid {
            // Construction failure remains an error; the edgesmith predicate
            // catches ValueError and returns the observable caller result false.
            assert_eq!(
                fit_points_to_cad_cv(&pts, None).err(),
                Some(GeoError::Value),
                "{name}: construction failure must remain distinct"
            );
            let fit = Value::Array(pts.iter().map(|p| json!([p.x, p.y, p.z])).collect());
            let case = spline_case(fit);
            assert_eq!(
                spline_closed(&case).unwrap(),
                json!(false),
                "{name}: spline_closed caller result"
            );
            assert_eq!(
                run_inner(&case).unwrap(),
                json!(false),
                "{name}: run_inner observable result"
            );
        }
    }

    #[test]
    fn spline_closed_keeps_type_errors_and_empty_fit_branch() {
        let missing = json!({
            "id": "missing", "lane": "edge_chain", "ty": "spline_closed"
        });
        assert_eq!(spline_closed(&missing), Err("TypeError".into()));
        let malformed = spline_case(json!([42]));
        assert_eq!(spline_closed(&malformed), Err("TypeError".into()));
        let empty = spline_case(json!([]));
        assert_eq!(spline_closed(&empty), Ok(json!(false)));
        let closed = spline_case(json!([
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 0.0, 0.0],
        ]));
        assert_eq!(spline_closed(&closed).unwrap(), json!(true));
    }

    #[test]
    fn spline_closed_explicit_control_points_follow_construction_tool() {
        let order = vec![
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 2.0, 0.0],
            [0.0, 0.0, 0.0],
        ];
        let open = vec![
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
        ];
        let near_in = vec![
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 2.0, 0.0],
            [5e-10, 0.0, 0.0],
        ];
        let near_out = vec![
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 2.0, 0.0],
            [2e-09, 0.0, 0.0],
        ];
        let open_fit = json!([
            [0.0, 0.0, 0.0],
            [5.0, 0.0, 0.0],
            [5.0, 5.0, 0.0],
            [0.0, 5.0, 0.0],
        ]);
        let closed_fit = json!([
            [0.0, 0.0, 0.0],
            [5.0, 0.0, 0.0],
            [5.0, 5.0, 0.0],
            [0.0, 0.0, 0.0],
        ]);
        let knots = json!([0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
        let cases = [
            (
                "closed_explicit_knots",
                json!({
                    "id": "closed_explicit_knots", "lane": "edge_chain",
                    "ty": "spline_closed", "degree": 3,
                    "control_points": order, "knots": knots,
                }),
                true,
            ),
            (
                "open_explicit_knots",
                json!({
                    "id": "open_explicit_knots", "lane": "edge_chain",
                    "ty": "spline_closed", "degree": 3,
                    "control_points": open, "knots": knots,
                }),
                false,
            ),
            (
                "near_boundary_inside",
                json!({
                    "id": "near_boundary_inside", "lane": "edge_chain",
                    "ty": "spline_closed", "degree": 3,
                    "control_points": near_in, "knots": knots,
                }),
                true,
            ),
            (
                "near_boundary_outside",
                json!({
                    "id": "near_boundary_outside", "lane": "edge_chain",
                    "ty": "spline_closed", "degree": 3,
                    "control_points": near_out, "knots": knots,
                }),
                false,
            ),
            (
                "closed_with_open_fit",
                json!({
                    "id": "closed_with_open_fit", "lane": "edge_chain",
                    "ty": "spline_closed", "degree": 3,
                    "control_points": order, "fit_points": open_fit,
                    "knots": knots,
                }),
                true,
            ),
            (
                "open_with_closed_fit",
                json!({
                    "id": "open_with_closed_fit", "lane": "edge_chain",
                    "ty": "spline_closed", "degree": 3,
                    "control_points": open, "fit_points": closed_fit,
                    "knots": knots,
                }),
                false,
            ),
            (
                "closed_with_empty_fit",
                json!({
                    "id": "closed_with_empty_fit", "lane": "edge_chain",
                    "ty": "spline_closed", "degree": 3,
                    "control_points": order, "fit_points": [],
                    "knots": knots,
                }),
                true,
            ),
            (
                "closed_default_knots",
                json!({
                    "id": "closed_default_knots", "lane": "edge_chain",
                    "ty": "spline_closed", "degree": 3,
                    "control_points": order,
                }),
                true,
            ),
            (
                "two_points_degree1_open",
                json!({
                    "id": "two_points_degree1_open", "lane": "edge_chain",
                    "ty": "spline_closed", "degree": 1,
                    "control_points": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
                }),
                false,
            ),
            (
                "too_few_degree3",
                json!({
                    "id": "too_few_degree3", "lane": "edge_chain",
                    "ty": "spline_closed", "degree": 3,
                    "control_points": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
                }),
                false,
            ),
        ];
        let too_few = vec![
            Vec3::from_xyz(0.0, 0.0, 0.0),
            Vec3::from_xyz(1.0, 0.0, 0.0),
        ];
        assert_eq!(
            dxf_math::bspline::BSpline::new(too_few, 4, None, None).err(),
            Some(GeoError::DxfValue),
            "control construction failure must remain distinct"
        );
        for (name, case, expected) in cases {
            let expected = json!(expected);
            assert_eq!(
                spline_closed(&case),
                Ok(expected.clone()),
                "{name}: spline_closed caller result"
            );
            assert_eq!(
                run_inner(&case),
                Ok(expected),
                "{name}: run_inner observable result"
            );
        }
    }

    #[test]
    fn spline_closed_fit_tangents_follow_construction_tool() {
        let closed_fit = vec![
            Vec3::from_xyz(0.0, 0.0, 0.0),
            Vec3::from_xyz(5.0, 0.0, 0.0),
            Vec3::from_xyz(5.0, 5.0, 0.0),
            Vec3::from_xyz(0.0, 0.0, 0.0),
        ];
        let open_fit = vec![
            Vec3::from_xyz(0.0, 0.0, 0.0),
            Vec3::from_xyz(5.0, 0.0, 0.0),
            Vec3::from_xyz(5.0, 5.0, 0.0),
            Vec3::from_xyz(0.0, 5.0, 0.0),
        ];
        let zero = Vec3::from_xyz(0.0, 0.0, 0.0);
        let start = Vec3::from_xyz(1.0, 0.0, 0.0);
        let end = Vec3::from_xyz(0.0, 1.0, 0.0);
        assert_eq!(
            fit_points_to_cad_cv(&closed_fit, Some(&[zero, end])).err(),
            Some(GeoError::Value),
            "zero start tangent construction failure must remain distinct"
        );
        assert_eq!(
            fit_points_to_cad_cv(&closed_fit, Some(&[start, zero])).err(),
            Some(GeoError::Value),
            "zero end tangent construction failure must remain distinct"
        );
        assert!(fit_points_to_cad_cv(&closed_fit, Some(&[start, end])).is_ok());

        let closed_json = json!([
            [0.0, 0.0, 0.0],
            [5.0, 0.0, 0.0],
            [5.0, 5.0, 0.0],
            [0.0, 0.0, 0.0],
        ]);
        let open_json = json!([
            [0.0, 0.0, 0.0],
            [5.0, 0.0, 0.0],
            [5.0, 5.0, 0.0],
            [0.0, 5.0, 0.0],
        ]);
        let cases = [
            (
                "zero_start_closed",
                json!({
                    "id": "zero_start_closed", "lane": "edge_chain",
                    "ty": "spline_closed", "fit_points": closed_json,
                    "start_tangent": [0.0, 0.0, 0.0], "end_tangent": [0.0, 1.0, 0.0],
                }),
                false,
            ),
            (
                "zero_end_closed",
                json!({
                    "id": "zero_end_closed", "lane": "edge_chain",
                    "ty": "spline_closed", "fit_points": closed_json,
                    "start_tangent": [1.0, 0.0, 0.0], "end_tangent": [0.0, 0.0, 0.0],
                }),
                false,
            ),
            (
                "zero_start_open",
                json!({
                    "id": "zero_start_open", "lane": "edge_chain",
                    "ty": "spline_closed", "fit_points": open_json,
                    "start_tangent": [0.0, 0.0, 0.0], "end_tangent": [0.0, 1.0, 0.0],
                }),
                false,
            ),
            (
                "zero_both_closed",
                json!({
                    "id": "zero_both_closed", "lane": "edge_chain",
                    "ty": "spline_closed", "fit_points": closed_json,
                    "start_tangent": [0.0, 0.0, 0.0], "end_tangent": [0.0, 0.0, 0.0],
                }),
                false,
            ),
            (
                "valid_both_closed",
                json!({
                    "id": "valid_both_closed", "lane": "edge_chain",
                    "ty": "spline_closed", "fit_points": closed_json,
                    "start_tangent": [1.0, 0.0, 0.0], "end_tangent": [0.0, 1.0, 0.0],
                }),
                true,
            ),
            (
                "start_only_closed",
                json!({
                    "id": "start_only_closed", "lane": "edge_chain",
                    "ty": "spline_closed", "fit_points": closed_json,
                    "start_tangent": [1.0, 0.0, 0.0],
                }),
                true,
            ),
            (
                "zero_start_only_closed",
                json!({
                    "id": "zero_start_only_closed", "lane": "edge_chain",
                    "ty": "spline_closed", "fit_points": closed_json,
                    "start_tangent": [0.0, 0.0, 0.0],
                }),
                true,
            ),
        ];
        for (name, case, expected) in cases {
            let expected = json!(expected);
            assert_eq!(
                spline_closed(&case),
                Ok(expected.clone()),
                "{name}: spline_closed caller result"
            );
            assert_eq!(
                run_inner(&case),
                Ok(expected),
                "{name}: run_inner observable result"
            );
        }
    }
}
