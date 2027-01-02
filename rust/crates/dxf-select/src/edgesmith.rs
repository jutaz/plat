//! Port of the entity-light part of `ezdxf.edgesmith`: `is_closed_entity`,
//! `make_edge_2d` (LINE/ARC/LWPOLYLINE), `chain_vertices`,
//! `lwpolyline_from_chain` bulge points, `bounding_box_2d`,
//! `intersecting_edges_2d`, `is_inside_polygon_2d`, `loop_area`.
//! Not ported: SPLINE/ELLIPSE/POLYLINE/HATCH edges, path2d/edge_path chains.

use dxf_edgeminer as em;
use dxf_edgeminer::{Edge, Payload};
use dxf_math::bulge::bulge_from_arc_angle;
use dxf_math::construct::{intersection_line_line_2d, is_point_in_polygon_2d};
use dxf_math::construct2d::area;
use dxf_math::ocs::{arc_angle_span_deg, arc_angle_span_rad};
use dxf_math::Vec3;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub(crate) type R<T> = Result<T, String>;
pub(crate) type P2 = (f64, f64);

const LEN_TOL: f64 = 1e-9;
const DEG_TOL: f64 = 1e-9;
const RAD_TOL: f64 = 1e-7;
const REL_TOL: f64 = 1e-9;
const GEOM_TOL: f64 = 1e-10;

pub(crate) enum Ent {
    Line { s: P2, e: P2 },
    Arc { c: P2, r: f64, sa: f64, ea: f64 },
    Circle { r: f64 },
    Ellipse { sp: f64, ep: f64 },
    Lw { pts: Vec<[f64; 5]>, closed: bool },
    Closed,
    Other,
}

fn num(v: &Value) -> R<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

pub(crate) fn p2(v: &Value) -> R<P2> {
    let a = v.as_array().ok_or("TypeError")?;
    if a.len() < 2 {
        return Err("TypeError".into());
    }
    Ok((num(&a[0])?, num(&a[1])?))
}

fn isclose(a: f64, b: f64, abs_tol: f64) -> bool {
    if a == b {
        return true;
    }
    let diff = (b - a).abs();
    diff <= (REL_TOL * b.abs()).max(REL_TOL * a.abs()).max(abs_tol)
}

pub(crate) fn v3(p: P2) -> Vec3 {
    Vec3::from_xyz(p.0, p.1, 0.0)
}

pub(crate) fn dist(a: P2, b: P2) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

pub(crate) fn parse_ent(spec: &Value) -> R<Ent> {
    let ty = spec.get("type").and_then(|t| t.as_str()).ok_or("TypeError")?;
    let empty = Map::new();
    let a = spec.get("attribs").and_then(|a| a.as_object()).unwrap_or(&empty);
    let gp = |k: &str| -> R<P2> { Ok(a.get(k).map(p2).transpose()?.unwrap_or((0.0, 0.0))) };
    let gf = |k: &str, d: f64| a.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
    Ok(match ty {
        "LINE" => Ent::Line { s: gp("start")?, e: gp("end")? },
        "CIRCLE" => Ent::Circle { r: gf("radius", 1.0) },
        "ARC" => Ent::Arc { c: gp("center")?, r: gf("radius", 1.0), sa: gf("start_angle", 0.0), ea: gf("end_angle", 360.0) },
        "ELLIPSE" => Ent::Ellipse { sp: gf("start_param", 0.0), ep: gf("end_param", std::f64::consts::TAU) },
        "SOLID" | "TRACE" => Ent::Closed,
        "LWPOLYLINE" => {
            let mut pts = Vec::new();
            for p in spec.get("points").and_then(|p| p.as_array()).cloned().unwrap_or_default() {
                let r: Vec<f64> = p.as_array().ok_or("TypeError")?.iter().map(num).collect::<R<_>>()?;
                let g = |i: usize| r.get(i).copied().unwrap_or(0.0);
                pts.push([g(0), g(1), g(2), g(3), g(4)]);
            }
            let closed = a.get("flags").and_then(|f| f.as_i64()).unwrap_or(0) & 1 != 0;
            Ent::Lw { pts, closed }
        }
        _ => Ent::Other,
    })
}

fn is_closed(e: &Ent) -> bool {
    match e {
        Ent::Circle { r } => r.abs() > LEN_TOL,
        Ent::Arc { r, sa, ea, .. } => r.abs() > LEN_TOL && isclose(arc_angle_span_deg(*sa, *ea), 360.0, LEN_TOL),
        Ent::Ellipse { sp, ep } => isclose(arc_angle_span_rad(*sp, *ep), std::f64::consts::TAU, RAD_TOL),
        Ent::Lw { pts, closed } => {
            if pts.is_empty() {
                return false;
            }
            if *closed {
                return true;
            }
            let (f, l) = (pts[0], pts[pts.len() - 1]);
            isclose(f[0], l[0], LEN_TOL) && isclose(f[1], l[1], LEN_TOL)
        }
        Ent::Closed => true,
        _ => false,
    }
}

fn validate(edge: Edge, gap_tol: f64) -> Option<Edge> {
    if edge.start.distance(edge.end) < gap_tol || edge.length < gap_tol {
        return None;
    }
    Some(edge)
}

fn path_len(points: &[P2]) -> f64 {
    points.windows(2).map(|w| dist(w[0], w[1])).sum()
}

pub(crate) fn make_edge_2d(e: &Ent, gap_tol: f64) -> Option<Edge> {
    match e {
        Ent::Line { s, e } => validate(em::make_edge(v3(*s), v3(*e), dist(*s, *e), Payload::None), gap_tol),
        Ent::Arc { c, r, sa, ea } => {
            let radius = r.abs();
            if radius < LEN_TOL {
                return None;
            }
            let span = arc_angle_span_deg(*sa, *ea);
            let length = radius * span / 180.0 * std::f64::consts::PI;
            let at = |deg: f64| {
                let rad = deg.to_radians();
                (c.0 + rad.cos() * radius, c.1 + rad.sin() * radius)
            };
            validate(em::make_edge(v3(at(*sa)), v3(at(*ea)), length, Payload::None), gap_tol)
        }
        Ent::Lw { pts, .. } => {
            if is_closed(e) {
                return None;
            }
            let points: Vec<P2> = pts.iter().map(|p| (p[0], p[1])).collect();
            if points.len() < 2 {
                return None;
            }
            let length = path_len(&points);
            validate(em::make_edge(v3(points[0]), v3(points[points.len() - 1]), length, Payload::None), gap_tol)
        }
        _ => None,
    }
}

pub(crate) type BulgePoints = Vec<(P2, f64)>;

fn revert_bulge_points(mut pts: BulgePoints) -> BulgePoints {
    if pts.len() < 2 {
        return pts;
    }
    pts.reverse();
    let mut bulges: Vec<f64> = pts.iter().map(|p| p.1).collect();
    if bulges.iter().any(|b| *b != 0.0) {
        // the reversed direction inverts the orientation of the arcs
        bulges = bulges
            .iter()
            .map(|b| if *b != 0.0 { -*b } else { 0.0 })
            .collect();
        // shift bulge values to previous vertex
        let first = bulges.remove(0);
        bulges.push(first);
        return pts.iter().zip(bulges).map(|(p, b)| (p.0, b)).collect();
    }
    pts
}

fn edge_bulge_points(edge: &Edge, payload: Option<&Ent>) -> BulgePoints {
    let (s, e) = ((edge.start.x, edge.start.y), (edge.end.x, edge.end.y));
    let fallback = vec![(s, 0.0), (e, 0.0)];
    match payload {
        Some(Ent::Arc { sa, ea, .. }) => {
            let span = arc_angle_span_deg(*sa, *ea);
            let mut bulge = 0.0;
            if span > DEG_TOL {
                bulge = bulge_from_arc_angle(span.to_radians());
                if edge.is_reverse {
                    bulge = -bulge;
                }
            }
            vec![(s, bulge), (e, 0.0)]
        }
        Some(Ent::Lw { pts, .. }) => {
            let points: BulgePoints = pts.iter().map(|p| ((p[0], p[1]), p[4])).collect();
            let points = if edge.is_reverse { revert_bulge_points(points) } else { points };
            if points.len() < 2 {
                fallback
            } else {
                points
            }
        }
        _ => fallback,
    }
}

pub(crate) fn make_polyline_points(edges: &[Edge], payloads: &HashMap<usize, Ent>) -> BulgePoints {
    let mut points: BulgePoints = Vec::new();
    for edge in edges {
        let ext = edge_bulge_points(edge, payloads.get(&edge.id));
        if points.is_empty() {
            points.extend(ext);
            continue;
        }
        if dist(points[points.len() - 1].0, ext[0].0) < LEN_TOL {
            points.pop();
        }
        points.extend(ext);
    }
    points
}

fn pt(v: Vec3) -> P2 {
    (v.x, v.y)
}

pub fn run_inner(case: &Value) -> R<Value> {
    let ty = case.get("ty").and_then(|t| t.as_str()).ok_or("TypeError")?;
    let specs = case.get("entities").and_then(|e| e.as_array()).ok_or("TypeError")?;
    let gap_tol = case.get("gap_tol").and_then(|g| g.as_f64()).unwrap_or(em::GAP_TOL);

    if ty == "closed" {
        let out: R<Vec<bool>> = specs.iter().map(|s| parse_ent(s).map(|e| is_closed(&e))).collect();
        return Ok(json!(out?));
    }

    let mut edges: Vec<Edge> = Vec::new();
    let mut payloads: HashMap<usize, Ent> = HashMap::new();
    for spec in specs {
        let edge = if spec.get("type").and_then(|t| t.as_str()) == Some("EDGE") {
            let a = spec.get("attribs").ok_or("TypeError")?;
            let (s, e) = (p2(&a["start"])?, p2(&a["end"])?);
            Some(em::make_edge(v3(s), v3(e), -1.0, Payload::None))
        } else {
            let ent = parse_ent(spec)?;
            let edge = make_edge_2d(&ent, gap_tol);
            if let Some(ed) = &edge {
                payloads.insert(ed.id, ent);
            }
            edge
        };
        let Some(mut edge) = edge else { continue };
        if spec.get("reversed").and_then(|r| r.as_bool()).unwrap_or(false) {
            edge = edge.reversed();
        }
        edges.push(edge);
    }
    let err = |e: em::EmError| e.name().to_string();
    let xy = |p: P2| json!([p.0, p.1]);

    match ty {
        "edges" => Ok(json!(edges
            .iter()
            .map(|e| json!([e.start.x, e.start.y, e.end.x, e.end.y, e.length, e.is_reverse]))
            .collect::<Vec<_>>())),
        "lw_points" => Ok(json!(make_polyline_points(&edges, &payloads)
            .iter()
            .map(|(p, b)| json!([p.0, p.1, b]))
            .collect::<Vec<_>>())),
        "chain_vertices" => {
            let mut v: Vec<Vec3> = Vec::new();
            if let Some(first) = edges.first() {
                v.push(first.start);
                for edge in &edges {
                    if !em::isclose(v[v.len() - 1], edge.start, gap_tol) {
                        v.push(edge.start);
                    }
                    v.push(edge.end);
                }
            }
            Ok(json!(v.iter().map(|p| json!([p.x, p.y])).collect::<Vec<_>>()))
        }
        "bbox" => {
            if edges.is_empty() {
                return Ok(Value::Null);
            }
            let pts: Vec<P2> = edges.iter().flat_map(|e| [pt(e.start), pt(e.end)]).collect();
            let min = (pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min), pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min));
            let max = (pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max), pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max));
            Ok(json!([xy(min), xy(max)]))
        }
        "inside" | "area" => {
            if !em::is_loop(&edges, gap_tol).map_err(err)? {
                return Err("ValueError".into());
            }
            let poly: Vec<P2> = edges.iter().map(|e| pt(e.start)).collect();
            if ty == "area" {
                return Ok(json!(area(&poly)));
            }
            let point = p2(case.get("point").ok_or("TypeError")?)?;
            Ok(json!(is_point_in_polygon_2d(point, &poly, GEOM_TOL).map_err(|e| e.name().to_string())? >= 0))
        }
        "intersect" => {
            if edges.is_empty() {
                return Ok(json!([]));
            }
            let inner = p2(case.get("p1").ok_or("TypeError")?)?;
            let outer = match case.get("p2").filter(|v| !v.is_null()) {
                Some(v) => p2(v)?,
                None => {
                    let max_x = edges.iter().flat_map(|e| [e.start.x, e.end.x]).fold(f64::NEG_INFINITY, f64::max);
                    (max_x + 1.0, inner.1)
                }
            };
            let mut hits: Vec<(usize, f64)> = Vec::new();
            for (i, e) in edges.iter().enumerate() {
                if let Some(ip) = intersection_line_line_2d([inner, outer], [pt(e.start), pt(e.end)], false, GEOM_TOL) {
                    hits.push((i, dist(inner, ip)));
                }
            }
            hits.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            Ok(json!(hits.iter().map(|(i, d)| json!([i, d])).collect::<Vec<_>>()))
        }
        _ => Err("ValueError".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{revert_bulge_points, run_inner};
    use serde_json::{json, Value};

    #[test]
    fn reversed_open_lwpolyline_lw_points_negate_and_shift_bulges() {
        let case = json!({
            "id": "lw_points:lw_rev",
            "lane": "edgesmith",
            "ty": "lw_points",
            "entities": [
                {
                    "type": "LWPOLYLINE",
                    "attribs": {"flags": 0},
                    "points": [
                        [0.0, 0.0, 0.0, 0.0, 0.5],
                        [4.0, 0.0, 0.0, 0.0, 0.0],
                        [4.0, 4.0, 0.0, 0.0, 0.25]
                    ],
                    "reversed": true
                },
                {
                    "type": "LINE",
                    "attribs": {"start": [0.0, 0.0], "end": [-4.0, 0.0]}
                }
            ]
        });
        let got: Result<Value, String> = run_inner(&case);
        assert_eq!(
            got,
            Ok(json!([
                [4.0, 4.0, 0.0],
                [4.0, 0.0, -0.5],
                [0.0, 0.0, 0.0],
                [-4.0, 0.0, 0.0]
            ]))
        );
    }

    fn is_neg_zero(v: f64) -> bool {
        v == 0.0 && v.is_sign_negative()
    }

    fn is_pos_zero(v: f64) -> bool {
        v == 0.0 && v.is_sign_positive()
    }

    #[test]
    fn revert_bulge_points_negates_and_shifts_bulges() {
        // mirrors edgesmith.lwpolyline_from_chain on a reversed LWPOLYLINE edge:
        // points (0,0,b=0.5),(4,0,b=0),(4,4,b=0.25) reversed -> bulge signs inverted then shifted
        let pts = vec![((0.0, 0.0), 0.5), ((4.0, 0.0), 0.0), ((4.0, 4.0), 0.25)];
        let got = revert_bulge_points(pts);
        let want = vec![((4.0, 4.0), 0.0), ((4.0, 0.0), -0.5), ((0.0, 0.0), -0.25)];
        assert_eq!(got, want);
    }

    #[test]
    fn revert_bulge_points_nan_and_inf_bulges_match_upstream() {
        // Verified against Python upstream ezdxf.edgesmith._revert_bulge_points
        // at the same private-helper boundary. NaN is truthy in Python and
        // != 0.0 in Rust, so it takes the negate+shift branch (like ±inf).
        let pts = vec![
            ((0.0, 0.0), f64::NAN),
            ((1.0, 0.0), f64::INFINITY),
            ((2.0, 0.0), f64::NEG_INFINITY),
            ((3.0, 0.0), 0.5),
        ];
        let got = revert_bulge_points(pts);
        assert_eq!(got.len(), 4);
        // Coordinates are reversed and passed through unchanged.
        assert_eq!(got[0].0, (3.0, 0.0));
        assert_eq!(got[1].0, (2.0, 0.0));
        assert_eq!(got[2].0, (1.0, 0.0));
        assert_eq!(got[3].0, (0.0, 0.0));
        // Reversed bulges [0.5, -inf, +inf, nan] negated then shifted:
        // [+inf, -inf, nan, -0.5].
        assert_eq!(got[0].1, f64::INFINITY);
        assert_eq!(got[1].1, f64::NEG_INFINITY);
        assert!(got[2].1.is_nan());
        assert_eq!(got[3].1, -0.5);
    }

    #[test]
    fn revert_bulge_points_signed_zero_bulges_match_upstream() {
        // Verified against Python upstream ezdxf.edgesmith._revert_bulge_points.
        // Python's `if b` treats -0.0 as falsy; Rust's `!= 0.0` is also false.
        // When all bulges are -0.0 the negate+shift branch is not taken, so
        // points reverse but -0.0 bulge values are preserved.
        let all_neg_zero = vec![((0.0, 0.0), -0.0), ((1.0, 0.0), -0.0)];
        let got = revert_bulge_points(all_neg_zero);
        assert_eq!(got[0].0, (1.0, 0.0));
        assert_eq!(got[1].0, (0.0, 0.0));
        assert!(is_neg_zero(got[0].1));
        assert!(is_neg_zero(got[1].1));

        // When a real bulge is present the branch is taken and -0.0 is
        // normalized to +0.0 (same as Python's `-b if b else 0.0`).
        let mixed = vec![((0.0, 0.0), -0.0), ((1.0, 0.0), 0.5)];
        let got = revert_bulge_points(mixed);
        assert_eq!(got[0].0, (1.0, 0.0));
        assert_eq!(got[1].0, (0.0, 0.0));
        assert!(is_pos_zero(got[0].1));
        assert_eq!(got[1].1, -0.5);
    }

    #[test]
    fn revert_bulge_points_signed_zero_coordinates_pass_through() {
        // Verified against Python upstream ezdxf.edgesmith._revert_bulge_points:
        // coordinates are not validated or rewritten by this helper, so signed
        // zero coordinates keep their sign while order reverses.
        let pts = vec![((-0.0, 0.0), 0.5), ((1.0, -0.0), 0.0)];
        let got = revert_bulge_points(pts);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].0 .0, 1.0);
        assert!(is_neg_zero(got[0].0 .1));
        assert_eq!(got[0].1, -0.5);
        assert!(is_neg_zero(got[1].0 .0));
        assert!(is_pos_zero(got[1].0 .1));
        assert!(is_pos_zero(got[1].1));
    }
}
