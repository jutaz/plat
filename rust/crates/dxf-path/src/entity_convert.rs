//! Port of the path -> entity converters of `ezdxf.path.converter`
//! (`to_lwpolylines`, `to_polylines2d`, `to_polylines3d`, `to_lines`,
//! `to_hatches`, `to_mpolygons`, `to_bsplines_and_vertices`,
//! `to_splines_and_polylines`).
//!
//! `dxf-entity` depends on this crate, so entities cannot be built here; the
//! converters return entity *dumps* (type, set DXF attributes and geometry
//! payload) as JSON, the same shape the parity test derives from the oracle.

use crate::nesting::group_paths;
use crate::tools::{single_paths, transform_paths_to_ocs};
use crate::*;
use dxf_math::bezier::Bezier;
use dxf_math::bspline::{bezier_to_bspline, BSpline};
use dxf_math::{Ocs, Vec3};
use serde_json::{json, Map, Value};

pub const MAX_DISTANCE: f64 = 0.01;
pub const MIN_SEGMENTS: i64 = 4;
pub const G1_TOL: f64 = 1e-4;
const POLYLINE_3D_POLYLINE: i64 = 8;
const VTX_3D_POLYLINE_VERTEX: i64 = 32;
const BOUNDARY_PATH_POLYLINE: i64 = 2;
const BYLAYER: i64 = 256;

type Res<T> = Result<T, PyErr>;

const Z_AXIS: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };

pub enum PathParts {
    Spline(BSpline),
    Vertices(Vec<Vec3>),
}

fn vec_json(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn vecs_json(v: &[Vec3]) -> Value {
    Value::Array(v.iter().map(|p| vec_json(*p)).collect())
}

fn is_z_axis(v: Vec3) -> bool {
    Z_AXIS.isclose(v, 1e-9, 1e-12)
}

fn get_ocs(extrusion: Vec3, reference: Vec3) -> Res<f64> {
    if extrusion.magnitude() == 0.0 {
        return Err("ValueError");
    }
    Ok(Ocs::new(extrusion).from_wcs(reference).z)
}

/// Shared prologue of the OCS aware converters: returns (paths, attribs).
fn prepare(paths: &[Path], extrusion: Vec3, elevation_as_vec: bool) -> Res<(Vec<Path>, Map<String, Value>)> {
    let mut attribs = Map::new();
    let reference = paths[0].start();
    let mut paths = paths.to_vec();
    if !is_z_axis(extrusion) {
        let elevation = get_ocs(extrusion, reference)?;
        paths = transform_paths_to_ocs(&paths, extrusion)?;
        attribs.insert("elevation".into(), if elevation_as_vec { vec_json(Vec3::from_xyz(0.0, 0.0, elevation)) } else { json!(elevation) });
        attribs.insert("extrusion".into(), vec_json(extrusion));
    } else if reference.z != 0.0 {
        attribs.insert(
            "elevation".into(),
            if elevation_as_vec { vec_json(Vec3::from_xyz(0.0, 0.0, reference.z)) } else { json!(reference.z) },
        );
    }
    Ok((paths, attribs))
}

pub fn to_lwpolylines(paths: &[Path], distance: f64, segments: i64, extrusion: Vec3) -> Res<Vec<Value>> {
    if paths.is_empty() {
        return Ok(vec![]);
    }
    let (paths, attribs) = prepare(paths, extrusion, false)?;
    let mut out = vec![];
    for path in single_paths(&paths) {
        if path.len() > 0 {
            let pts: Vec<Value> = path.flattening(distance, segments)?.iter().map(|v| json!([v.x, v.y, 0.0, 0.0, 0.0])).collect();
            out.push(json!({"type": "LWPOLYLINE", "attribs": attribs, "points": pts}));
        }
    }
    Ok(out)
}

fn polyline(attribs: &Map<String, Value>, vertices: &[Vec3], vertex_flags: i64) -> Value {
    let vs: Vec<Value> = vertices.iter().map(|v| json!({"location": vec_json(*v), "flags": vertex_flags})).collect();
    json!({"type": "POLYLINE", "attribs": attribs, "vertices": vs, "seqend": true})
}

pub fn to_polylines2d(paths: &[Path], distance: f64, segments: i64, extrusion: Vec3) -> Res<Vec<Value>> {
    if paths.is_empty() {
        return Ok(vec![]);
    }
    let (paths, attribs) = prepare(paths, extrusion, true)?;
    let mut out = vec![];
    for path in single_paths(&paths) {
        if path.len() > 0 {
            out.push(polyline(&attribs, &path.flattening(distance, segments)?, 0));
        }
    }
    Ok(out)
}

pub fn to_polylines3d(paths: &[Path], distance: f64, segments: i64) -> Res<Vec<Value>> {
    let mut attribs = Map::new();
    attribs.insert("flags".into(), json!(POLYLINE_3D_POLYLINE));
    let mut out = vec![];
    for path in single_paths(paths) {
        if path.len() > 0 {
            out.push(polyline(&attribs, &path.flattening(distance, segments)?, VTX_3D_POLYLINE_VERTEX));
        }
    }
    Ok(out)
}

pub fn to_lines(paths: &[Path], distance: f64, segments: i64) -> Res<Vec<Value>> {
    let mut out = vec![];
    for path in single_paths(paths) {
        if path.len() == 0 {
            continue;
        }
        let mut prev: Option<Vec3> = None;
        for v in path.flattening(distance, segments)? {
            if let Some(p) = prev {
                out.push(json!({"type": "LINE", "attribs": {"start": vec_json(p), "end": vec_json(v)}}));
            }
            prev = Some(v);
        }
    }
    Ok(out)
}

fn have_bezier_curves_g1_continuity(b1: &Bezier, b2: &Bezier, g1_tol: f64) -> Result<bool, PyErr> {
    let p1 = b1.control_points();
    let p2 = b2.control_points();
    dxf_math::bezier_more::have_bezier_curves_g1_continuity(&p1, &p2, g1_tol).map_err(|e| e.name())
}

enum Curve {
    Bezier(Bezier),
    Line(Vec3, Vec3),
}

pub fn to_bsplines_and_vertices(path: &Path, g1_tol: f64) -> Res<Vec<PathParts>> {
    let mut curves: Vec<Curve> = vec![];
    for p in single_paths(std::slice::from_ref(path)) {
        let mut prev = p.start();
        for e in p.elements() {
            let curve = match e.cmd {
                CURVE3_TO => Curve::Bezier(Bezier::new(&[prev, e.pts[0], e.pts[1]], 3).map_err(geo_err)?),
                CURVE4_TO => Curve::Bezier(Bezier::new(&[prev, e.pts[0], e.pts[1], e.pts[2]], 4).map_err(geo_err)?),
                LINE_TO => Curve::Line(prev, e.end()),
                _ => return Err("ValueError"),
            };
            curves.push(curve);
            prev = e.end();
        }
    }

    fn flush_beziers(bezier: &mut Vec<Bezier>, g1_tol: f64, out: &mut Vec<PathParts>) -> Res<()> {
        let mut group = vec![bezier[0].clone()];
        let mut b1 = bezier[0].clone();
        for b2 in &bezier[1..] {
            if have_bezier_curves_g1_continuity(&b1, b2, g1_tol)? {
                group.push(b2.clone());
            } else {
                out.push(PathParts::Spline(bezier_to_bspline(&group).map_err(geo_err)?));
                group = vec![b2.clone()];
            }
            b1 = b2.clone();
        }
        out.push(PathParts::Spline(bezier_to_bspline(&group).map_err(geo_err)?));
        bezier.clear();
        Ok(())
    }

    fn flush_lines(lines: &mut Vec<(Vec3, Vec3)>, out: &mut Vec<PathParts>) {
        let mut pts = vec![lines[0].0];
        for l in lines.iter() {
            pts.push(l.1);
        }
        out.push(PathParts::Vertices(pts));
        lines.clear();
    }

    let mut out = vec![];
    let mut bezier: Vec<Bezier> = vec![];
    let mut lines: Vec<(Vec3, Vec3)> = vec![];
    for curve in curves {
        match curve {
            Curve::Line(a, b) => {
                if !bezier.is_empty() {
                    flush_beziers(&mut bezier, g1_tol, &mut out)?;
                }
                lines.push((a, b));
            }
            Curve::Bezier(b) => {
                if !lines.is_empty() {
                    flush_lines(&mut lines, &mut out);
                }
                bezier.push(b);
            }
        }
    }
    if !bezier.is_empty() {
        flush_beziers(&mut bezier, g1_tol, &mut out)?;
    }
    if !lines.is_empty() {
        flush_lines(&mut lines, &mut out);
    }
    Ok(out)
}

fn bspline_json(s: &BSpline) -> Value {
    json!({"control_points": vecs_json(&s.control_points()), "degree": s.degree(), "knots": s.knot_list(), "weights": s.weight_list()})
}

fn parts_json(parts: &[PathParts]) -> Value {
    Value::Array(
        parts
            .iter()
            .map(|p| match p {
                PathParts::Spline(s) => json!({"spline": bspline_json(s)}),
                PathParts::Vertices(v) => json!({"vertices": vecs_json(v)}),
            })
            .collect(),
    )
}

/// Mirrors `to_splines_and_polylines`.
pub fn to_splines_and_polylines(paths: &[Path], g1_tol: f64) -> Res<Vec<Value>> {
    let mut out = vec![];
    for path in single_paths(paths) {
        for part in to_bsplines_and_vertices(&path, g1_tol)? {
            match part {
                PathParts::Spline(s) => {
                    let rational = !s.weight_list().is_empty();
                    out.push(json!({
                        "type": "SPLINE",
                        "attribs": {"degree": s.degree(), "flags": if rational { 4 } else { 0 }},
                        "control_points": vecs_json(&s.control_points()),
                        "knots": s.knot_list(),
                        "weights": s.weight_list(),
                    }));
                }
                PathParts::Vertices(v) => {
                    let mut a = Map::new();
                    a.insert("flags".into(), json!(POLYLINE_3D_POLYLINE));
                    out.push(polyline(&a, &v, VTX_3D_POLYLINE_VERTEX));
                }
            }
        }
    }
    Ok(out)
}

fn poly_boundary(path: &Path, flags: i64, distance: f64, segments: i64) -> Res<Value> {
    let vs: Vec<Value> = path.flattening(distance, segments)?.iter().map(|v| json!([v.x, v.y, 0.0])).collect();
    Ok(json!({"type": "polyline", "flags": flags | BOUNDARY_PATH_POLYLINE, "closed": true, "vertices": vs}))
}

fn edge_boundary(path: &Path, flags: i64, g1_tol: f64) -> Res<Value> {
    let mut edges = vec![];
    for part in to_bsplines_and_vertices(path, g1_tol)? {
        match part {
            PathParts::Spline(s) => {
                let cps: Vec<Value> = s.control_points().iter().map(|v| json!([v.x, v.y])).collect();
                edges.push(json!({"spline": {"control_points": cps, "degree": s.degree(), "knots": s.knot_list()}}));
            }
            PathParts::Vertices(v) => {
                let mut prev = v[0];
                for p in &v[1..] {
                    edges.push(json!({"line": [[prev.x, prev.y], [p.x, p.y]]}));
                    prev = *p;
                }
            }
        }
    }
    Ok(json!({"type": "edge", "flags": flags, "edges": edges}))
}

pub enum Boundary {
    Edge { g1_tol: f64 },
    Poly,
}

fn polygon_converter(
    dxftype: &str,
    paths: &[Path],
    boundary: &Boundary,
    distance: f64,
    segments: i64,
    extrusion: Vec3,
    mut attribs: Map<String, Value>,
) -> Res<Vec<Value>> {
    if paths.is_empty() {
        return Ok(vec![]);
    }
    let (paths, base) = prepare(paths, extrusion, true)?;
    for (k, v) in base {
        attribs.insert(k, v);
    }
    attribs.entry("solid_fill").or_insert(json!(1));
    attribs.entry("pattern_name").or_insert(json!("SOLID"));
    attribs.entry("color").or_insert(json!(BYLAYER));

    let make = |p: &Path, flags: i64| -> Res<Value> {
        match boundary {
            Boundary::Edge { g1_tol } if p.has_curves() => edge_boundary(p, flags, *g1_tol),
            _ => poly_boundary(p, flags, distance, segments),
        }
    };

    let mut out = vec![];
    for group in group_paths(&single_paths(&paths)).map_err(|_| "ValueError")? {
        if group.is_empty() {
            continue;
        }
        let mut boundaries = vec![];
        let mut external = group[0].clone();
        external.close()?;
        boundaries.push(make(&external, 1)?);
        for hole in &group[1..] {
            let mut hole = hole.clone();
            hole.close()?;
            boundaries.push(make(&hole, 0)?);
        }
        out.push(json!({"type": dxftype, "attribs": attribs, "paths": boundaries}));
    }
    Ok(out)
}

pub fn to_hatches(paths: &[Path], edge_path: bool, distance: f64, segments: i64, g1_tol: f64, extrusion: Vec3) -> Res<Vec<Value>> {
    let boundary = if edge_path { Boundary::Edge { g1_tol } } else { Boundary::Poly };
    polygon_converter("HATCH", paths, &boundary, distance, segments, extrusion, Map::new())
}

pub fn to_mpolygons(paths: &[Path], distance: f64, segments: i64, extrusion: Vec3, mut attribs: Map<String, Value>) -> Res<Vec<Value>> {
    attribs.entry("fill_color").or_insert(json!(BYLAYER));
    polygon_converter("MPOLYGON", paths, &Boundary::Poly, distance, segments, extrusion, attribs)
}

fn paths_from(v: &Value) -> Res<Vec<Path>> {
    v.as_array().expect("paths").iter().map(|x| path_from_json(x).map_err(|e| e)).collect()
}

fn vec_opt(v: &Value, default: Vec3) -> Result<Vec3, PyErr> {
    if v.is_null() {
        Ok(default)
    } else {
        vec_from_json(v)
    }
}

pub fn run(fn_: &str, a: &[Value]) -> Option<Res<Value>> {
    let supported = matches!(
        fn_,
        "to_lwpolylines"
            | "to_polylines2d"
            | "to_polylines3d"
            | "to_lines"
            | "to_hatches"
            | "to_mpolygons"
            | "to_splines_and_polylines"
            | "to_bsplines_and_vertices"
    );
    if !supported {
        return None;
    }
    let o = a.get(1).cloned().unwrap_or(Value::Null);
    let distance = o["distance"].as_f64().unwrap_or(MAX_DISTANCE);
    let segments = o["segments"].as_i64().unwrap_or(MIN_SEGMENTS);
    let g1_tol = o["g1_tol"].as_f64().unwrap_or(G1_TOL);
    let extrusion = match vec_opt(&o["extrusion"], Z_AXIS) {
        Ok(v) => v,
        Err(e) => return Some(Err(e)),
    };
    Some((|| -> Res<Value> {
        let paths = match a.first() { Some(v) => paths_from(v)?, None => vec![] };
        let mut v = match fn_ {
            "to_lwpolylines" => to_lwpolylines(&paths, distance, segments, extrusion)?,
            "to_polylines2d" => to_polylines2d(&paths, distance, segments, extrusion)?,
            "to_polylines3d" => to_polylines3d(&paths, distance, segments)?,
            "to_lines" => to_lines(&paths, distance, segments)?,
            "to_hatches" => to_hatches(&paths, o["edge_path"].as_bool().unwrap_or(true), distance, segments, g1_tol, extrusion)?,
            "to_mpolygons" => to_mpolygons(&paths, distance, segments, extrusion, o["dxfattribs"].as_object().cloned().unwrap_or_default())?,
            "to_splines_and_polylines" => to_splines_and_polylines(&paths, g1_tol)?,
            "to_bsplines_and_vertices" => paths.first().map(|p| to_bsplines_and_vertices(p, g1_tol).map(|parts| return_parts(&parts))).unwrap_or(Ok(vec![]))?,
            _ => unreachable!("supported name"),
        };
        if fn_ != "to_bsplines_and_vertices" {
            for e in v.iter_mut() {
                e["attribs"].as_object_mut().expect("attribs").entry("layer").or_insert(json!("0"));
            }
        }
        Ok(Value::Array(v))
    })())
}

fn return_parts(parts: &[PathParts]) -> Vec<Value> {
    parts_json(parts).as_array().cloned().unwrap_or_default()
}
