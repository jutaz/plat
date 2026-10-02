//! `ezdxf.bbox` (extents / multi_flat / multi_recursive), `ezdxf.disassemble`
//! (primitives, recursive_decompose) and `ezdxf.path.make_path` for the entity
//! types that need no Drawing. INSERT content comes from explicit blocks.
//!
//! Entities cross the bridge as `{"type", "attribs", ...}` specs; errors are
//! Python exception names.

use crate::ops;
use dxf_math::bbox::BBox;
use dxf_math::bezier::cubic_bezier_arc_parameters;
use dxf_math::bspline::{round_knots, BSpline};
use dxf_math::constructions::{linspace, Arc};
use dxf_math::ellipse::{ellipse_minor_axis, mid_param, rytz, EllipseGeom};
use dxf_math::ocs::{arc_angle_span_deg, arc_segment_count, InsertSystem};
use dxf_math::ucs::axis_rotate;
use dxf_math::{bulge, Matrix44, Ocs, OcsTransform, Vec3};
use dxf_tools::render_small::trace::{PolyPoint, TraceBuilder};
use dxf_path::shapes::from_vertices;
use dxf_path::spline::add_spline;
use dxf_path::tools::{add_bezier4p, precise_bbox, reverse_bezier_curves};
use dxf_path::{path_to_json, Path};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::f64::consts::TAU;

type R<T> = Result<T, String>;

const Z_AXIS: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
const FLATTENING_DISTANCE: f64 = 0.01;
const NON_UNIFORM: &str = "NonUniformScalingError";
const INSERT_TRANSFORMATION: &str = "InsertTransformationError";
const POLY_3D: i64 = 8;
const POLY_MESH: i64 = 16;
const POLY_FACE: i64 = 64;
const VTX_EXTRA_VERTEX_CREATED: i64 = 1;
const VTX_SPLINE_FRAME_CONTROL_POINT: i64 = 16;
const FACE_FLAGS: i64 = 192;

fn ge(e: dxf_math::constructions::GeoError) -> String {
    e.name().to_string()
}

fn pe(e: &'static str) -> String {
    e.to_string()
}

fn py_mod(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r != 0.0 && (r < 0.0) != (b < 0.0) {
        r + b
    } else {
        r
    }
}

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn tf(m: &Matrix44, v: Vec3) -> Vec3 {
    let r = m.transform(v.x, v.y, v.z);
    Vec3::from_xyz(r[0], r[1], r[2])
}

fn tf_dir(m: &Matrix44, v: Vec3) -> Vec3 {
    let r = m.transform_direction(v.x, v.y, v.z);
    Vec3::from_xyz(r[0], r[1], r[2])
}

// ---------------------------------------------------------------------
// entity model
// ---------------------------------------------------------------------

#[derive(Clone, Debug)]
pub(crate) struct PVert {
    loc: Vec3,
    bulge: f64,
    wide: bool,
    start_width: Option<f64>,
    end_width: Option<f64>,
    flags: i64,
    face: [i64; 4],
}

#[derive(Clone, Debug)]
pub(crate) struct Ins {
    pub(crate) name: String,
    insert: Vec3,
    scale: [f64; 3],
    rotation: f64,
    ext: Vec3,
    rows: i64,
    cols: i64,
    row_spacing: f64,
    col_spacing: f64,
}

#[derive(Clone, Debug)]
pub(crate) enum Ent {
    Line { start: Vec3, end: Vec3 },
    Point { location: Vec3 },
    Circle { center: Vec3, radius: f64, ext: Vec3 },
    Arc { center: Vec3, radius: f64, start: f64, end: f64, ext: Vec3 },
    Ellipse { center: Vec3, major: Vec3, ext: Vec3, ratio: f64, sp: f64, ep: f64 },
    Lw { pts: Vec<[f64; 5]>, elevation: f64, ext: Vec3, flags: i64, const_width: f64 },
    Poly { verts: Vec<PVert>, elevation: Option<Vec3>, ext: Vec3, flags: i64, m_count: i64, n_count: i64, wide: bool, default_widths: (f64, f64) },
    Spline { degree: i64, cps: Vec<Vec3>, knots: Vec<f64>, weights: Vec<f64>, tol: f64 },
    Solid { ty: String, vtx: [Option<Vec3>; 4], ext: Vec3 },
    Face { vtx: [Option<Vec3>; 4] },
    Insert(Ins),
    Other(String),
}

pub(crate) struct Block {
    base: Vec3,
    ents: Vec<Ent>,
}

pub(crate) type Blocks = HashMap<String, Block>;

pub(crate) fn num(v: &Value) -> R<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

pub(crate) fn vec3(v: &Value) -> R<Vec3> {
    let a = v.as_array().ok_or("TypeError")?;
    let n: Vec<f64> = a.iter().map(num).collect::<R<_>>()?;
    match n.len() {
        2 => Ok(Vec3::from_xyz(n[0], n[1], 0.0)),
        3 => Ok(Vec3::from_xyz(n[0], n[1], n[2])),
        _ => Err("ValueError".into()),
    }
}

fn floats(v: Option<&Value>) -> R<Vec<f64>> {
    match v.and_then(|v| v.as_array()) {
        Some(a) => a.iter().map(num).collect(),
        None => Ok(vec![]),
    }
}

pub(crate) fn parse_ent(spec: &Value) -> R<Ent> {
    let ty = spec.get("type").and_then(|t| t.as_str()).ok_or("TypeError")?;
    let a: Map<String, Value> = spec.get("attribs").and_then(|a| a.as_object()).cloned().unwrap_or_default();
    let gv = |k: &str, d: Vec3| -> R<Vec3> { Ok(a.get(k).map(vec3).transpose()?.unwrap_or(d)) };
    let gf = |k: &str, d: f64| a.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
    let gi = |k: &str, d: i64| a.get(k).and_then(|v| v.as_i64()).unwrap_or(d);
    let opt = |k: &str| -> R<Option<Vec3>> { a.get(k).map(vec3).transpose() };
    let ext = gv("extrusion", Z_AXIS)?;
    Ok(match ty {
        "LINE" => Ent::Line { start: gv("start", Vec3::new())?, end: gv("end", Vec3::new())? },
        "POINT" => Ent::Point { location: gv("location", Vec3::new())? },
        "CIRCLE" => Ent::Circle { center: gv("center", Vec3::new())?, radius: gf("radius", 1.0), ext },
        "ARC" => Ent::Arc {
            center: gv("center", Vec3::new())?,
            radius: gf("radius", 1.0),
            start: gf("start_angle", 0.0),
            end: gf("end_angle", 360.0),
            ext,
        },
        "ELLIPSE" => Ent::Ellipse {
            center: gv("center", Vec3::new())?,
            major: gv("major_axis", Vec3::from_xyz(1.0, 0.0, 0.0))?,
            ext,
            ratio: gf("ratio", 1.0),
            sp: gf("start_param", 0.0),
            ep: gf("end_param", TAU),
        },
        "LWPOLYLINE" => {
            let mut pts = Vec::new();
            for p in spec.get("points").and_then(|p| p.as_array()).cloned().unwrap_or_default() {
                let r = floats(Some(&p))?;
                let g = |i: usize| r.get(i).copied().unwrap_or(0.0);
                pts.push([g(0), g(1), g(2), g(3), g(4)]);
            }
            Ent::Lw { pts, elevation: gf("elevation", 0.0), ext, flags: gi("flags", 0), const_width: gf("const_width", 0.0) }
        }
        "POLYLINE" => {
            let mut verts = Vec::new();
            let mut wide = gf("default_start_width", 0.0) != 0.0 || gf("default_end_width", 0.0) != 0.0;
            for v in spec.get("vertices").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
                let va = v.get("attribs").and_then(|a| a.as_object()).cloned().unwrap_or_default();
                let f = |k: &str| va.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
                let vwide = f("start_width") != 0.0 || f("end_width") != 0.0;
                wide |= vwide;
                let opt_f = |k: &str| va.get(k).and_then(|x| x.as_f64());
                let fi = |k: &str| va.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
                verts.push(PVert {
                    loc: va.get("location").map(vec3).transpose()?.unwrap_or_default(),
                    bulge: f("bulge"),
                    wide: vwide,
                    start_width: opt_f("start_width"),
                    end_width: opt_f("end_width"),
                    flags: fi("flags"),
                    face: [fi("vtx0"), fi("vtx1"), fi("vtx2"), fi("vtx3")],
                });
            }
            Ent::Poly {
                verts,
                elevation: opt("elevation")?,
                ext,
                flags: gi("flags", 0),
                m_count: gi("m_count", 0),
                n_count: gi("n_count", 0),
                wide,
                default_widths: (gf("default_start_width", 0.0), gf("default_end_width", 0.0)),
            }
        }
        "SPLINE" => Ent::Spline {
            degree: gi("degree", 3),
            cps: spec
                .get("control_points")
                .and_then(|p| p.as_array())
                .map(|a| a.iter().map(vec3).collect::<R<Vec<_>>>())
                .transpose()?
                .unwrap_or_default(),
            knots: floats(spec.get("knots"))?,
            weights: floats(spec.get("weights"))?,
            tol: gf("knot_tolerance", 1e-10),
        },
        "SOLID" | "TRACE" => Ent::Solid {
            ty: ty.to_string(),
            vtx: [opt("vtx0")?, opt("vtx1")?, opt("vtx2")?, opt("vtx3")?],
            ext,
        },
        "3DFACE" => Ent::Face { vtx: [opt("vtx0")?, opt("vtx1")?, opt("vtx2")?, opt("vtx3")?] },
        "INSERT" => Ent::Insert(Ins {
            name: a.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
            insert: gv("insert", Vec3::new())?,
            scale: [gf("xscale", 1.0), gf("yscale", 1.0), gf("zscale", 1.0)],
            rotation: gf("rotation", 0.0),
            ext,
            rows: gi("row_count", 1),
            cols: gi("column_count", 1),
            row_spacing: gf("row_spacing", 0.0),
            col_spacing: gf("column_spacing", 0.0),
        }),
        other => Ent::Other(other.to_string()),
    })
}

pub(crate) fn parse_blocks(case: &Value) -> R<Blocks> {
    let mut out = Blocks::new();
    if let Some(map) = case.get("blocks").and_then(|b| b.as_object()) {
        for (name, b) in map {
            let base = b.get("base_point").map(vec3).transpose()?.unwrap_or_default();
            let ents = b
                .get("entities")
                .and_then(|e| e.as_array())
                .map(|a| a.iter().map(parse_ent).collect::<R<Vec<_>>>())
                .transpose()?
                .unwrap_or_default();
            out.insert(name.clone(), Block { base, ents });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------
// path construction (ezdxf.path.converter / tools)
// ---------------------------------------------------------------------

fn bezier_from_ellipse(g: &EllipseGeom, segments: i64) -> R<Vec<Vec<Vec3>>> {
    let span = g.param_span();
    if span.abs() < 1e-9 {
        return Ok(vec![]);
    }
    let start = py_mod(g.start_param, TAU);
    let mut end = start + span;
    while start > end {
        end += TAU;
    }
    let curves = cubic_bezier_arc_parameters(start, end, segments).map_err(ge)?;
    Ok(curves
        .iter()
        .map(|c| c.iter().map(|p| g.center.add(g.major_axis.mul(p.x)).add(g.minor_axis.mul(p.y))).collect())
        .collect())
}

fn add_ellipse(path: &mut Path, g: &EllipseGeom) -> R<()> {
    if g.param_span().abs() < 1e-9 {
        return Ok(());
    }
    if path.len() == 0 {
        path.set_start(g.start_point().map_err(ge)?).map_err(pe)?;
    }
    add_bezier4p(path, &bezier_from_ellipse(g, 1)?);
    Ok(())
}

fn bulge_to(path: &mut Path, p1: Vec3, p2: Vec3, b: f64) -> R<()> {
    if p1.isclose(p2, 1e-10, 0.0) {
        return Ok(());
    }
    let (c, sa, ea, r) = bulge::bulge_to_arc((p1.x, p1.y), (p2.x, p2.y), b).map_err(|_| "ZeroDivisionError".to_string())?;
    let sa = py_mod(sa, TAU);
    let mut ea = py_mod(ea, TAU);
    if sa > ea {
        ea += TAU;
    }
    let angles = linspace(sa, ea, 2);
    let g = EllipseGeom::from_arc(Vec3::from_xyz(c.0, c.1, 0.0), r, Z_AXIS, angles[0].to_degrees(), angles[1].to_degrees(), true)
        .map_err(ge)?;
    let mut curves = bezier_from_ellipse(&g, 1)?;
    let first = curves.first().ok_or("IndexError")?[0];
    if first.isclose(p2, 1e-10, 0.0) {
        curves = reverse_bezier_curves(&curves);
    }
    add_bezier4p(path, &curves);
    Ok(())
}

fn add_2d_polyline(path: &mut Path, points: &[(f64, f64, f64)], close: bool, ocs: &Ocs, elevation: f64) -> R<()> {
    let mut prev: Option<Vec3> = None;
    let mut prev_bulge = 0.0;
    for &(x, y, b) in points {
        let b = if b.abs() < 1e-6 { 0.0 } else { b };
        let point = Vec3::from_xyz(x, y, 0.0);
        let Some(p) = prev else {
            path.set_start(point).map_err(pe)?;
            prev = Some(point);
            prev_bulge = b;
            continue;
        };
        if prev_bulge != 0.0 {
            bulge_to(path, p, point, prev_bulge)?;
        } else {
            path.line_to(point);
        }
        prev = Some(point);
        prev_bulge = b;
    }
    if close && !path.start().isclose(path.end(), 1e-10, 0.0) {
        if prev_bulge != 0.0 {
            bulge_to(path, path.end(), path.start(), prev_bulge)?;
        } else {
            path.line_to(path.start());
        }
    }
    if ocs.transform || elevation != 0.0 {
        path.to_wcs(ocs, elevation);
    }
    Ok(())
}

fn solid_ocs_vertices(vtx: &[Option<Vec3>; 4]) -> Vec<Vec3> {
    let g = |i: usize| vtx[i].unwrap_or_default();
    let mut v = vec![g(0), g(1), g(2)];
    if g(3) != g(2) {
        v.push(g(3));
    }
    if v.len() > 3 {
        v.swap(2, 3);
    }
    v
}

fn bspline_of(cps: &[Vec3], degree: i64, knots: &[f64], weights: &[f64], tol: f64) -> R<BSpline> {
    if cps.is_empty() {
        return Err("ValueError".into());
    }
    let knots = if knots.is_empty() { None } else { Some(round_knots(knots, tol)) };
    let weights = if weights.is_empty() { None } else { Some(weights.to_vec()) };
    BSpline::new(cps.to_vec(), degree + 1, knots, weights).map_err(ge)
}

fn make_path(e: &Ent) -> R<Path> {
    match e {
        Ent::Line { start, end } => {
            let mut p = Path::new(*start);
            p.line_to(*end);
            Ok(p)
        }
        Ent::Circle { center, radius, ext } => {
            let mut p = Path::default();
            let r = radius.abs();
            if r > 1e-12 {
                let g = EllipseGeom::from_arc(*center, r, *ext, 0.0, 360.0, true).map_err(ge)?;
                add_ellipse(&mut p, &g)?;
            }
            Ok(p)
        }
        Ent::Arc { center, radius, start, end, ext } => {
            let mut p = Path::default();
            let r = radius.abs();
            if r > 1e-12 {
                let g = EllipseGeom::from_arc(*center, r, *ext, *start, *end, true).map_err(ge)?;
                add_ellipse(&mut p, &g)?;
            }
            Ok(p)
        }
        Ent::Ellipse { .. } => {
            let mut p = Path::default();
            add_ellipse(&mut p, &ellipse_geom(e)?)?;
            Ok(p)
        }
        Ent::Solid { vtx, ext, .. } => {
            let ocs = Ocs::new(*ext);
            let pts: Vec<Vec3> = solid_ocs_vertices(vtx).into_iter().map(|v| ocs.to_wcs(v)).collect();
            Ok(from_vertices(&pts, true))
        }
        Ent::Face { vtx } => {
            let g = |i: usize| vtx[i].unwrap_or_default();
            let mut v = vec![g(0), g(1), g(2)];
            if let Some(v3) = vtx[3] {
                if v3 != g(2) {
                    v.push(v3);
                }
            }
            Ok(from_vertices(&v, true))
        }
        Ent::Spline { degree, cps, knots, weights, tol } => {
            let s = bspline_of(cps, *degree, knots, weights, *tol)?;
            let mut p = Path::default();
            add_spline(&mut p, &s, 4, true).map_err(pe)?;
            Ok(p)
        }
        Ent::Lw { pts, elevation, ext, flags, .. } => {
            let mut p = Path::default();
            let xyb: Vec<(f64, f64, f64)> = pts.iter().map(|r| (r[0], r[1], r[4])).collect();
            add_2d_polyline(&mut p, &xyb, flags & 1 != 0, &Ocs::new(*ext), *elevation)?;
            Ok(p)
        }
        Ent::Poly { verts, elevation, ext, flags, .. } => {
            if flags & (POLY_MESH | POLY_FACE) != 0 {
                return Err("TypeError".into());
            }
            if verts.is_empty() {
                return Ok(Path::default());
            }
            let closed = flags & 1 != 0;
            if flags & POLY_3D != 0 {
                let pts: Vec<Vec3> = verts.iter().map(|v| v.loc).collect();
                return Ok(from_vertices(&pts, closed));
            }
            let z = elevation.map(|e| e.z).unwrap_or(verts[0].loc.z);
            let xyb: Vec<(f64, f64, f64)> = verts.iter().map(|v| (v.loc.x, v.loc.y, v.bulge)).collect();
            let mut p = Path::default();
            add_2d_polyline(&mut p, &xyb, closed, &Ocs::new(*ext), z)?;
            Ok(p)
        }
        _ => Err("TypeError".into()),
    }
}

fn ellipse_geom(e: &Ent) -> R<EllipseGeom> {
    match e {
        Ent::Ellipse { center, major, ext, ratio, sp, ep } => {
            EllipseGeom::new(*center, *major, *ext, *ratio, *sp, *ep, true).map_err(ge)
        }
        _ => Err("TypeError".into()),
    }
}

fn enorm(v: Vec3, length: f64) -> R<Vec3> {
    if v.magnitude() == 0.0 {
        return Err("ZeroDivisionError".into());
    }
    Ok(v.normalize(length))
}

fn ellipse_vertex(p: f64, major: Vec3, minor: Vec3, center: Vec3, ratio: f64) -> R<Vec3> {
    let x = enorm(major, 1.0)?;
    let y = enorm(minor, 1.0)?;
    let rx = major.magnitude();
    let ry = rx * ratio;
    Ok(center.add(x.mul(p.cos() * rx)).add(y.mul(p.sin() * ry)))
}

fn py_isclose(a: f64, b: f64, abs_tol: f64) -> bool {
    if a == b {
        return true;
    }
    if a.is_infinite() || b.is_infinite() {
        return false;
    }
    let diff = (b - a).abs();
    diff <= 1e-9 * b.abs() || diff <= 1e-9 * a.abs() || diff <= abs_tol
}

fn close_abs(a: f64, b: f64, abs_tol: f64) -> bool {
    py_isclose(a, b, abs_tol)
}

/// Port of `ConstructionEllipse.transform`. `EllipseGeom::transform` in dxf-math
/// direction-transforms the old start/end points but subtracts the fully
/// transformed center, which differs from the oracle once `m` has a translation.
fn ellipse_transform(g: &mut EllipseGeom, m: &Matrix44) -> R<()> {
    let tp = |v: Vec3| {
        let r = m.transform(v.x, v.y, v.z);
        Vec3::from_xyz(r[0], r[1], r[2])
    };
    let new_center = tp(g.center);
    let (old_start, old_end) = (g.start_param, g.end_param);
    let (mut start, mut end) = (old_start, old_end);
    let old_minor = ellipse_minor_axis(g.major_axis, g.extrusion, g.ratio).map_err(ge)?;
    let (mut new_major, mut new_minor) = (tf_dir(m, g.major_axis), tf_dir(m, old_minor));
    let dot = enorm(new_major, 1.0)?.dot(enorm(new_minor, 1.0)?);
    let (mut new_ratio, new_ext, adjust);
    if dot.abs() > 1e-6 {
        let (maj, min, ratio) = rytz(new_major, new_minor).map_err(ge)?;
        new_major = maj;
        new_minor = min;
        new_ratio = ratio;
        new_ext = enorm(maj.cross(min), 1.0)?;
        adjust = true;
    } else {
        new_ratio = new_minor.magnitude() / new_major.magnitude();
        new_ext = enorm(new_major.cross(new_minor), 1.0)?;
        new_minor = ellipse_minor_axis(new_major, new_ext, new_ratio).map_err(ge)?;
        adjust = false;
    }
    if adjust && !close_abs(start, end, 1e-9) {
        let x_axis = enorm(new_major, 1.0)?;
        let y_axis = enorm(new_minor, 1.0)?;
        let old_span = py_mod(old_end - old_start, TAU);
        let param = |v: Vec3| py_mod((y_axis.dot(v) / new_ratio).atan2(x_axis.dot(v)), TAU);
        let sp = tp(ellipse_vertex(start, g.major_axis, old_minor, g.center, g.ratio)?);
        let ep = tp(ellipse_vertex(end, g.major_axis, old_minor, g.center, g.ratio)?);
        start = param(sp.sub(new_center));
        end = param(ep.sub(new_center));
        if !close_abs(old_span, std::f64::consts::PI, 1e-9) {
            let new_span = py_mod(end - start, TAU);
            if !close_abs(old_span, new_span, 1e-9) {
                std::mem::swap(&mut start, &mut end);
            }
        } else {
            let old_chk = tp(ellipse_vertex(mid_param(old_start, old_end), g.major_axis, old_minor, g.center, g.ratio)?);
            let new_chk = ellipse_vertex(mid_param(start, end), new_major, new_minor, new_center, new_ratio)?;
            if !old_chk.isclose(new_chk, 1e-9, 1e-9) {
                std::mem::swap(&mut start, &mut end);
            }
        }
    }
    if new_ratio > 1.0 {
        new_major = ellipse_minor_axis(new_major, new_ext, new_ratio).map_err(ge)?;
        new_ratio = 1.0 / new_ratio;
        new_minor = ellipse_minor_axis(new_major, new_ext, new_ratio).map_err(ge)?;
        if !(py_isclose(start, 0.0, 0.0) && py_isclose(end, TAU, 0.0)) {
            start -= std::f64::consts::FRAC_PI_2;
            end -= std::f64::consts::FRAC_PI_2;
        }
    }
    start = py_mod(start, TAU);
    end = py_mod(end, TAU);
    if py_isclose(start, end, 0.0) {
        start = 0.0;
        end = TAU;
    }
    g.center = new_center;
    g.major_axis = new_major;
    g.minor_axis = new_minor;
    g.extrusion = new_ext;
    g.ratio = new_ratio;
    g.start_param = start;
    g.end_param = end;
    Ok(())
}

fn ellipse_ent(g: &EllipseGeom) -> Ent {
    Ent::Ellipse {
        center: g.center,
        major: g.major_axis,
        ext: g.extrusion,
        ratio: g.ratio,
        sp: g.start_param,
        ep: g.end_param,
    }
}

// ---------------------------------------------------------------------
// entity transforms + INSERT virtual entities
// ---------------------------------------------------------------------

fn transform(e: &Ent, m: &Matrix44) -> R<Ent> {
    Ok(match e {
        Ent::Line { start, end } => Ent::Line { start: tf(m, *start), end: tf(m, *end) },
        Ent::Point { location } => Ent::Point { location: tf(m, *location) },
        Ent::Circle { center, radius, ext } => {
            let ot = OcsTransform::from_extrusion(*ext, m).map_err(ge)?;
            if !ot.scale_uniform {
                return Err(NON_UNIFORM.into());
            }
            Ent::Circle {
                center: ot.transform_vertex(*center),
                radius: ot.transform_length(Vec3::from_xyz(*radius, 0.0, 0.0), 1.0),
                ext: ot.new_extrusion(),
            }
        }
        Ent::Arc { center, radius, start, end, ext } => {
            let ot = OcsTransform::from_extrusion(*ext, m).map_err(ge)?;
            if !ot.scale_uniform {
                return Err(NON_UNIFORM.into());
            }
            let (mut s, mut en) = (*start, *end);
            let span = arc_angle_span_deg(s, en);
            if (span - 360.0).abs() > 1e-9 * span.abs().max(360.0) {
                let t = ot.transform_ccw_arc_angles_deg(s, en);
                s = t.0;
                en = t.1;
            }
            Ent::Arc {
                center: ot.transform_vertex(*center),
                radius: ot.transform_length(Vec3::from_xyz(*radius, 0.0, 0.0), 1.0),
                start: s,
                end: en,
                ext: ot.new_extrusion(),
            }
        }
        Ent::Ellipse { .. } => {
            let mut g = ellipse_geom(e)?;
            ellipse_transform(&mut g, m)?;
            ellipse_ent(&g.dxfattribs().map_err(ge)?)
        }
        Ent::Lw { pts, elevation, ext, flags, const_width } => {
            let ot = OcsTransform::from_extrusion(*ext, m).map_err(ge)?;
            if !ot.scale_uniform && pts.iter().any(|p| p[4] != 0.0) {
                return Err(NON_UNIFORM.into());
            }
            let vs: Vec<Vec3> = pts.iter().map(|p| ot.transform_vertex(Vec3::from_xyz(p[0], p[1], *elevation))).collect();
            let new_pts = vs
                .iter()
                .zip(pts)
                .map(|(v, p)| [v.x, v.y, ot.transform_width(p[2]), ot.transform_width(p[3]), p[4]])
                .collect();
            Ent::Lw {
                pts: new_pts,
                elevation: vs.first().map(|v| v.z).unwrap_or(*elevation),
                ext: ot.new_extrusion(),
                flags: *flags,
                const_width: ot.transform_width(*const_width),
            }
        }
        Ent::Poly { verts, elevation, ext, flags, m_count, n_count, wide, default_widths } => {
            if flags & (POLY_3D | POLY_MESH | POLY_FACE) == 0 {
                let ot = OcsTransform::from_extrusion(*ext, m).map_err(ge)?;
                if !ot.scale_uniform && verts.iter().any(|v| v.bulge != 0.0) {
                    return Err(NON_UNIFORM.into());
                }
                let z = elevation.map(|e| e.z);
                let locs: Vec<Vec3> = verts
                    .iter()
                    .map(|v| ot.transform_vertex(Vec3::from_xyz(v.loc.x, v.loc.y, z.unwrap_or(v.loc.z))))
                    .collect();
                Ent::Poly {
                    verts: verts
                        .iter()
                        .zip(&locs)
                        .map(|(v, l)| PVert {
                            loc: *l,
                            start_width: v.start_width.map(|w| ot.transform_width(w)),
                            end_width: v.end_width.map(|w| ot.transform_width(w)),
                            ..v.clone()
                        })
                        .collect(),
                    elevation: locs.first().map(|v| Vec3::from_xyz(0.0, 0.0, v.z)).or(*elevation),
                    ext: ot.new_extrusion(),
                    flags: *flags,
                    m_count: *m_count,
                    n_count: *n_count,
                    wide: *wide,
                    default_widths: (ot.transform_width(default_widths.0), ot.transform_width(default_widths.1)),
                }
            } else {
                Ent::Poly {
                    verts: verts.iter().map(|v| PVert { loc: tf(m, v.loc), ..v.clone() }).collect(),
                    elevation: *elevation,
                    ext: *ext,
                    flags: *flags,
                    m_count: *m_count,
                    n_count: *n_count,
                    wide: *wide,
                    default_widths: *default_widths,
                }
            }
        }
        Ent::Spline { degree, cps, knots, weights, tol } => Ent::Spline {
            degree: *degree,
            cps: cps.iter().map(|p| tf(m, *p)).collect(),
            knots: knots.clone(),
            weights: weights.clone(),
            tol: *tol,
        },
        Ent::Solid { ty, vtx, ext } => {
            let ot = OcsTransform::from_extrusion(*ext, m).map_err(ge)?;
            let mut out = *vtx;
            for v in out.iter_mut().flatten() {
                *v = ot.transform_vertex(*v);
            }
            Ent::Solid { ty: ty.clone(), vtx: out, ext: ot.new_extrusion() }
        }
        Ent::Face { vtx } => {
            let mut out = [None; 4];
            for i in 0..4 {
                out[i] = Some(tf(m, vtx[i].unwrap_or_default()));
            }
            Ent::Face { vtx: out }
        }
        Ent::Insert(i) => {
            let sys = InsertSystem { insert: i.insert, scale: i.scale, rotation: i.rotation, extrusion: i.ext };
            let t = sys.transform(m, 1e-9).map_err(|e| e.name().to_string())?;
            Ent::Insert(Ins { insert: t.insert, scale: t.scale, rotation: t.rotation, ext: t.extrusion, ..i.clone() })
        }
        Ent::Other(_) => return Err("NotImplementedError".into()),
    })
}

fn rows_json(pts: &[[f64; 5]]) -> Value {
    Value::Array(pts.iter().map(|p| json!(p)).collect())
}

fn virtual_entities(e: &Ent) -> R<Vec<Ent>> {
    let case = match e {
        Ent::Lw { pts, elevation, ext, flags, .. } => json!({
            "attribs": {"flags": flags, "elevation": elevation, "extrusion": arr(*ext)},
            "points": rows_json(pts),
        }),
        Ent::Poly { verts, elevation, ext, flags, .. } => {
            let mut attribs = json!({"flags": flags, "extrusion": arr(*ext)});
            if let Some(el) = elevation {
                attribs["elevation"] = json!(arr(*el));
            }
            let vs: Vec<Value> = verts
                .iter()
                .map(|v| json!({"attribs": {"location": arr(v.loc), "bulge": v.bulge}}))
                .collect();
            json!({"attribs": attribs, "vertices": vs})
        }
        _ => return Err("TypeError".into()),
    };
    let out = if matches!(e, Ent::Lw { .. }) { ops::virtual_lwpolyline(&case)? } else { ops::virtual_polyline(&case)? };
    let mut ents = Vec::new();
    for d in out.as_array().cloned().unwrap_or_default() {
        let a = d.get("attribs").cloned().unwrap_or(Value::Null);
        let v = |k: &str| a.get(k).map(vec3).transpose();
        let f = |k: &str| a.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
        ents.push(match d.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "LINE" => Ent::Line { start: v("start")?.unwrap_or_default(), end: v("end")?.unwrap_or_default() },
            "ARC" => Ent::Arc {
                center: v("center")?.unwrap_or_default(),
                radius: f("radius"),
                start: f("start_angle"),
                end: f("end_angle"),
                ext: v("extrusion")?.unwrap_or(Z_AXIS),
            },
            "3DFACE" => Ent::Face { vtx: [v("vtx0")?, v("vtx1")?, v("vtx2")?, v("vtx3")?] },
            _ => return Err("TypeError".into()),
        });
    }
    Ok(ents)
}

fn matrix44(i: &Ins, blocks: &Blocks) -> R<Matrix44> {
    let ocs = Ocs::new(i.ext);
    let uz = ocs.uz();
    let ux = ocs.to_wcs(Vec3::from_xyz(1.0, 0.0, 0.0));
    let uy = ocs.to_wcs(Vec3::from_xyz(0.0, 1.0, 0.0));
    let mut m = Matrix44::ucs(arr(ux.mul(i.scale[0])), arr(uy.mul(i.scale[1])), arr(uz.mul(i.scale[2])), [0.0; 3]);
    let angle = i.rotation.to_radians();
    if angle != 0.0 {
        m = m.mul(axis_rotate(uz, angle).map_err(ge)?);
    }
    let mut insert = ocs.to_wcs(i.insert);
    if let Some(b) = blocks.get(&i.name) {
        insert = insert.sub(tf_dir(&m, b.base));
    }
    for (c, v) in [insert.x, insert.y, insert.z].into_iter().enumerate() {
        m.set(3, c as i64, v).map_err(|_| "IndexError".to_string())?;
    }
    Ok(m)
}

fn transform_all(ents: Vec<Ent>, m: &Matrix44, blocks: &Blocks) -> R<Vec<Ent>> {
    let mut out = Vec::new();
    for e in ents {
        match transform(&e, m) {
            Ok(t) => out.push(t),
            Err(err) if err == NON_UNIFORM => match &e {
                Ent::Circle { center, radius, ext } | Ent::Arc { center, radius, ext, .. } => {
                    if radius.abs() > 1e-12 {
                        let (s, en) = match &e {
                            Ent::Arc { start, end, .. } => (*start, *end),
                            _ => (0.0, 360.0),
                        };
                        let g = EllipseGeom::from_arc(*center, *radius, *ext, s, en, true).map_err(ge)?;
                        let el = ellipse_ent(&g.dxfattribs().map_err(ge)?);
                        out.push(transform(&el, m)?);
                    }
                }
                Ent::Lw { .. } | Ent::Poly { .. } => {
                    out.extend(transform_all(virtual_entities(&e)?, m, blocks)?);
                }
                _ => {}
            },
            Err(err) if err == INSERT_TRANSFORMATION => {
                let Ent::Insert(i) = &e else { return Err(err) };
                out.extend(transform_all(virtual_block_reference_entities(i, blocks)?, m, blocks)?);
            }
            Err(err) => return Err(err),
        }
    }
    Ok(out)
}

pub(crate) fn virtual_block_reference_entities(i: &Ins, blocks: &Blocks) -> R<Vec<Ent>> {
    let m = matrix44(i, blocks)?;
    let block = blocks.get(&i.name).ok_or("DXFStructureError")?;
    transform_all(block.ents.clone(), &m, blocks)
}

fn multi_insert(i: &Ins) -> Vec<Ent> {
    let mut done: Vec<(f64, f64)> = Vec::new();
    let mut out = Vec::new();
    for row in 0..i.rows {
        for col in 0..i.cols {
            let key = (col as f64 * i.col_spacing, row as f64 * i.row_spacing);
            if done.contains(&key) {
                continue;
            }
            done.push(key);
            let mut offset = Vec3::from_xyz(key.0, key.1, 0.0);
            if i.rotation != 0.0 {
                let angle = i.rotation.to_radians();
                let base = Vec3::from_xyz(offset.x, offset.y, 0.0);
                offset = Vec3::from_angle(base.angle() + angle, base.magnitude());
            }
            out.push(Ent::Insert(Ins {
                insert: i.insert.add(offset),
                rows: 1,
                cols: 1,
                row_spacing: 0.0,
                col_spacing: 0.0,
                ..i.clone()
            }));
        }
    }
    out
}

pub(crate) fn recursive_decompose(ents: Vec<Ent>, blocks: &Blocks) -> R<Vec<Ent>> {
    let mut out = Vec::new();
    for e in ents {
        let Ent::Insert(i) = &e else {
            out.push(e);
            continue;
        };
        let mcount = (if i.row_spacing != 0.0 { i.rows } else { 1 }) * (if i.col_spacing != 0.0 { i.cols } else { 1 });
        let inner = if mcount > 1 { multi_insert(i) } else { virtual_block_reference_entities(i, blocks)? };
        out.extend(recursive_decompose(inner, blocks)?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------
// primitives (ezdxf.disassemble)
// ---------------------------------------------------------------------

pub(crate) enum Kind {
    Empty,
    Line,
    Point,
    Curve,
    Converted,
    Mesh,
}

pub(crate) struct Prim {
    ent: Ent,
    kind: Kind,
    path: Option<Path>,
    mesh: Vec<Vec3>,
}

fn round6_key(v: Vec3) -> [u64; 3] {
    let r = |x: f64| format!("{:.6}", x).parse::<f64>().unwrap_or(x) + 0.0;
    [r(v.x).to_bits(), r(v.y).to_bits(), r(v.z).to_bits()]
}

/// LwPolylinePrimitive for wide polylines: TraceBuilder faces merged by MeshVertexMerger(precision=6).
fn lw_mesh(e: &Ent) -> R<Vec<Vec3>> {
    let Ent::Lw { pts, elevation, ext, flags, const_width } = e else { return Err("TypeError".into()) };
    let points: Vec<PolyPoint> = pts
        .iter()
        .map(|p| {
            let (sw, ew) = if *const_width != 0.0 { (*const_width, *const_width) } else { (p[2], p[3]) };
            PolyPoint { loc: (p[0], p[1]), start_width: sw, end_width: ew, bulge: p[4] }
        })
        .collect();
    let tb = TraceBuilder::from_points(points, flags & 1 != 0, 64).map_err(ge)?;
    Ok(merge_faces(tb.faces_wcs(&Ocs::new(*ext), *elevation).map_err(ge)?))
}

fn merge_faces(faces: Vec<Vec<Vec3>>) -> Vec<Vec3> {
    let mut seen = std::collections::HashSet::new();
    let mut verts = Vec::new();
    for face in faces {
        for v in face {
            if seen.insert(round6_key(v)) {
                verts.push(v);
            }
        }
    }
    verts
}

/// PolylinePrimitive mesh branches: wide 2D POLYLINE (TraceBuilder) and polyface/polymesh
/// (MeshVertexMerger.from_polyface).
fn poly_mesh(e: &Ent) -> R<Vec<Vec3>> {
    let Ent::Poly { verts, elevation, ext, flags, m_count, n_count, default_widths, .. } = e else {
        return Err("TypeError".into());
    };
    if flags & (POLY_3D | POLY_MESH | POLY_FACE) == 0 {
        let points: Vec<PolyPoint> = verts
            .iter()
            .filter(|v| v.flags & (VTX_EXTRA_VERTEX_CREATED | VTX_SPLINE_FRAME_CONTROL_POINT) == 0)
            .map(|v| PolyPoint {
                loc: (v.loc.x, v.loc.y),
                start_width: v.start_width.unwrap_or(default_widths.0),
                end_width: v.end_width.unwrap_or(default_widths.1),
                bulge: v.bulge,
            })
            .collect();
        let tb = TraceBuilder::from_points(points, flags & 1 != 0, 64).map_err(ge)?;
        let z = elevation.map(|e| e.z).unwrap_or(0.0);
        return Ok(merge_faces(tb.faces_wcs(&Ocs::new(*ext), z).map_err(ge)?));
    }
    let mut faces: Vec<Vec<Vec3>> = Vec::new();
    if flags & POLY_FACE != 0 {
        let (points, records): (Vec<&PVert>, Vec<&PVert>) =
            verts.iter().partition(|v| v.flags & FACE_FLAGS == FACE_FLAGS);
        for r in records {
            let mut face = Vec::new();
            for idx in r.face.iter().filter(|i| **i != 0) {
                let p = points.get((idx.abs() - 1) as usize).ok_or("IndexError")?;
                face.push(p.loc);
            }
            faces.push(face);
        }
    } else {
        let (m, n) = (*m_count, *n_count);
        if m * n > verts.len() as i64 {
            return Err("StopIteration".into());
        }
        let at = |i: i64, j: i64| verts[(i * n + j) as usize].loc;
        for i in 0..(m - 1).max(0) {
            for j in 0..(n - 1).max(0) {
                faces.push(vec![at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)]);
            }
        }
    }
    Ok(merge_faces(faces))
}

pub(crate) fn prim_is_empty(p: &Prim) -> bool {
    if matches!(p.kind, Kind::Mesh) {
        return p.mesh.is_empty();
    }
    p.path.is_none()
}

fn has_width(e: &Ent) -> bool {
    match e {
        Ent::Lw { pts, const_width, .. } => *const_width != 0.0 || pts.iter().any(|p| p[2] != 0.0 || p[3] != 0.0),
        Ent::Poly { wide, verts, .. } => *wide || verts.iter().any(|v| v.wide),
        _ => false,
    }
}

pub(crate) fn make_primitive(e: &Ent) -> R<Prim> {
    let empty = |e: &Ent| Prim { ent: e.clone(), kind: Kind::Empty, path: None, mesh: vec![] };
    let with = |kind: Kind, path: Path| Prim { ent: e.clone(), kind, path: Some(path), mesh: vec![] };
    Ok(match e {
        Ent::Line { .. } => with(Kind::Line, make_path(e)?),
        Ent::Point { location } => with(Kind::Point, Path::new(*location)),
        Ent::Circle { .. } | Ent::Arc { .. } | Ent::Ellipse { .. } | Ent::Spline { .. } => with(Kind::Curve, make_path(e)?),
        Ent::Solid { .. } | Ent::Face { .. } => with(Kind::Converted, make_path(e)?),
        Ent::Lw { .. } => {
            if has_width(e) {
                return Ok(Prim { ent: e.clone(), kind: Kind::Mesh, path: None, mesh: lw_mesh(e)? });
            }
            with(Kind::Converted, make_path(e)?)
        }
        Ent::Poly { flags, .. } => {
            let is_2d = flags & (POLY_3D | POLY_MESH | POLY_FACE) == 0;
            if is_2d && has_width(e) {
                return Ok(Prim { ent: e.clone(), kind: Kind::Mesh, path: None, mesh: poly_mesh(e)? });
            }
            if is_2d || flags & POLY_3D != 0 {
                with(Kind::Converted, make_path(e)?)
            } else {
                Prim { ent: e.clone(), kind: Kind::Mesh, path: None, mesh: poly_mesh(e)? }
            }
        }
        _ => empty(e),
    })
}

fn truthy(p: &Option<Path>) -> Option<&Path> {
    p.as_ref().filter(|p| p.len() > 0)
}

pub(crate) fn vertices(p: &Prim) -> R<Vec<Vec3>> {
    match (&p.kind, &p.ent) {
        (Kind::Empty, _) => Ok(vec![]),
        (Kind::Mesh, _) => Ok(p.mesh.clone()),
        (Kind::Line, Ent::Line { start, end }) => Ok(vec![*start, *end]),
        (Kind::Point, Ent::Point { location }) => Ok(vec![*location]),
        (Kind::Curve, e) => flatten_entity(e),
        (Kind::Converted, _) => match truthy(&p.path) {
            Some(path) => path.flattening(FLATTENING_DISTANCE, 4).map_err(pe),
            None => Ok(vec![]),
        },
        _ => Ok(vec![]),
    }
}

fn flatten_entity(e: &Ent) -> R<Vec<Vec3>> {
    match e {
        Ent::Circle { center, radius, ext } => {
            let r = radius.abs();
            if r <= 0.0 {
                return Ok(vec![]);
            }
            let ocs = Ocs::new(*ext);
            let count = arc_segment_count(r, TAU, FLATTENING_DISTANCE);
            Ok(linspace(0.0, 360.0, count + 1)
                .into_iter()
                .map(|a| ocs.to_wcs(Vec3::from_deg_angle(a, r).add(*center)))
                .collect())
        }
        Ent::Arc { center, radius, start, end, ext } => {
            let arc = Arc::new((center.x, center.y), *radius, *start, *end, true);
            let ocs = Ocs::new(*ext);
            Ok(arc
                .flattening(FLATTENING_DISTANCE)
                .into_iter()
                .map(|p| {
                    let v = Vec3::from_xyz(p.0, p.1, center.z);
                    if ocs.transform {
                        ocs.to_wcs(v)
                    } else {
                        v
                    }
                })
                .collect())
        }
        Ent::Ellipse { .. } => ellipse_geom(e)?.flattening(FLATTENING_DISTANCE, 8).map_err(ge),
        Ent::Spline { degree, cps, knots, weights, tol } => {
            bspline_of(cps, *degree, knots, weights, *tol)?.flattening(FLATTENING_DISTANCE, 4).map_err(ge)
        }
        _ => Ok(vec![]),
    }
}

pub(crate) fn bbox_of(points: &[Vec3]) -> BBox {
    let pts: Vec<[f64; 3]> = points.iter().map(|v| arr(*v)).collect();
    BBox::new(3, &pts)
}

pub(crate) fn prim_bbox(p: &Prim, fast: bool) -> BBox {
    match (&p.kind, &p.ent) {
        (Kind::Line, Ent::Line { start, end }) => bbox_of(&[*start, *end]),
        (Kind::Point, Ent::Point { location }) => bbox_of(&[*location]),
        (Kind::Mesh, _) => bbox_of(&p.mesh),
        _ => match truthy(&p.path) {
            Some(path) if fast => bbox_of(&path.control_vertices()),
            Some(path) => precise_bbox(path),
            None => BBox::empty(3),
        },
    }
}

pub(crate) fn multi_recursive(ents: Vec<Ent>, fast: bool, blocks: &Blocks) -> R<Vec<BBox>> {
    let mut out = Vec::new();
    for e in recursive_decompose(ents, blocks)? {
        // PEP 479: StopIteration escaping a generator becomes RuntimeError
        let p = make_primitive(&e).map_err(|x| if x == "StopIteration" { "RuntimeError".to_string() } else { x })?;
        if prim_is_empty(&p) {
            continue;
        }
        let b = prim_bbox(&p, fast);
        if b.has_data() {
            out.push(b);
        }
    }
    Ok(out)
}

pub(crate) fn union(boxes: &[BBox]) -> BBox {
    let mut acc = BBox::empty(3);
    for b in boxes {
        acc.extend(&[b.min, b.max]);
    }
    acc
}

fn multi_flat(ents: &[Ent], fast: bool, blocks: &Blocks) -> R<Vec<BBox>> {
    let mut out = Vec::new();
    for e in ents {
        let b = union(&multi_recursive(vec![e.clone()], fast, blocks)?);
        if b.has_data() {
            out.push(b);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------
// bridge
// ---------------------------------------------------------------------

pub(crate) fn box_json(b: &BBox) -> Value {
    if b.has_data() {
        json!([b.min, b.max])
    } else {
        Value::Null
    }
}

pub(crate) fn boxes_json(b: &[BBox]) -> Value {
    Value::Array(b.iter().map(box_json).collect())
}

pub(crate) fn vecs_json(v: &[Vec3]) -> Value {
    Value::Array(v.iter().map(|p| json!(arr(*p))).collect())
}

fn dump(e: &Ent) -> Value {
    let v = |p: &Vec3| json!(arr(*p));
    match e {
        Ent::Line { start, end } => json!({"t": "LINE", "start": v(start), "end": v(end)}),
        Ent::Point { location } => json!({"t": "POINT", "location": v(location)}),
        Ent::Circle { center, radius, ext } => {
            json!({"t": "CIRCLE", "center": v(center), "radius": radius, "extrusion": v(ext)})
        }
        Ent::Arc { center, radius, start, end, ext } => json!({
            "t": "ARC", "center": v(center), "radius": radius, "extrusion": v(ext),
            "start_angle": start, "end_angle": end,
        }),
        Ent::Ellipse { center, major, ext, ratio, sp, ep } => json!({
            "t": "ELLIPSE", "center": v(center), "major_axis": v(major), "extrusion": v(ext),
            "ratio": ratio, "start_param": sp, "end_param": ep,
        }),
        Ent::Lw { pts, elevation, ext, flags, .. } => json!({
            "t": "LWPOLYLINE",
            "points": pts.iter().map(|p| json!([p[0], p[1], p[4]])).collect::<Vec<_>>(),
            "elevation": elevation, "extrusion": v(ext), "closed": flags & 1 != 0,
        }),
        Ent::Poly { verts, elevation, ext, flags, .. } => json!({
            "t": "POLYLINE",
            "points": verts.iter().map(|p| json!([p.loc.x, p.loc.y, p.loc.z, p.bulge])).collect::<Vec<_>>(),
            "elevation": elevation.as_ref().map(v), "extrusion": v(ext), "closed": flags & 1 != 0,
        }),
        Ent::Spline { degree, cps, knots, weights, .. } => json!({
            "t": "SPLINE", "degree": degree, "control_points": vecs_json(cps),
            "knots": knots, "weights": weights,
        }),
        Ent::Solid { ty, vtx, ext } => {
            let mut d = json!({"t": ty, "extrusion": v(ext)});
            for (i, p) in vtx.iter().enumerate() {
                d[format!("vtx{i}")] = v(&p.unwrap_or_default());
            }
            d
        }
        Ent::Face { vtx } => {
            let mut d = json!({"t": "3DFACE", "has_vtx3": vtx[3].is_some()});
            for (i, p) in vtx.iter().enumerate() {
                d[format!("vtx{i}")] = v(&p.unwrap_or_default());
            }
            d
        }
        Ent::Insert(_) => json!({"t": "INSERT"}),
        Ent::Other(t) => json!({"t": t}),
    }
}

fn run_inner(case: &Value) -> R<Value> {
    let ents: Vec<Ent> = case
        .get("entities")
        .and_then(|e| e.as_array())
        .map(|a| a.iter().map(parse_ent).collect::<R<Vec<_>>>())
        .transpose()?
        .unwrap_or_default();
    let blocks = parse_blocks(case)?;
    let fast = case.get("fast").and_then(|f| f.as_bool()).unwrap_or(false);
    let ty = case.get("ty").and_then(|t| t.as_str()).unwrap_or("");
    match ty {
        "extents" => Ok(box_json(&union(&multi_flat(&ents, fast, &blocks)?))),
        "multi_flat" => Ok(boxes_json(&multi_flat(&ents, fast, &blocks)?)),
        "multi_recursive" => Ok(boxes_json(&multi_recursive(ents, fast, &blocks)?)),
        "recursive_decompose" => Ok(Value::Array(recursive_decompose(ents, &blocks)?.iter().map(dump).collect())),
        "make_path" => Ok(path_to_json(&make_path(ents.first().ok_or("IndexError")?)?)),
        "primitive" => {
            let p = make_primitive(ents.first().ok_or("IndexError")?)?;
            Ok(json!({
                "empty": prim_is_empty(&p),
                "path": p.path.as_ref().map(path_to_json),
                "vertices": vecs_json(&vertices(&p)?),
                "bbox_fast": box_json(&prim_bbox(&p, true)),
                "bbox": box_json(&prim_bbox(&p, false)),
            }))
        }
        "to_vertices" | "to_control_vertices" | "to_paths" => {
            let prims: Vec<Prim> = ents
                .iter()
                .map(|e| make_primitive(e).map_err(|x| if x == "StopIteration" { "RuntimeError".to_string() } else { x }))
                .collect::<R<_>>()?;
            let mut verts = Vec::new();
            let mut paths = Vec::new();
            for p in &prims {
                match ty {
                    "to_vertices" => verts.extend(vertices(p)?),
                    "to_control_vertices" => match truthy(&p.path) {
                        Some(path) => verts.extend(path.control_vertices()),
                        None => verts.extend(vertices(p)?),
                    },
                    _ => paths.extend(p.path.as_ref().map(path_to_json)),
                }
            }
            Ok(if ty == "to_paths" { Value::Array(paths) } else { vecs_json(&verts) })
        }
        _ => Err("ValueError".into()),
    }
}

pub fn run(case: &Value) -> Value {
    let id = case.get("id").cloned().unwrap_or(Value::Null);
    let value = match run_inner(case) {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    };
    json!({"id": id, "value": value})
}

/// Geometry of an entity spec as consumed by `ezdxf.addons.geo.mapping`.
pub enum GeoSource {
    Point(Vec3),
    Points(Vec<Vec3>),
    Other(String),
}

/// Vertices `geo.mapping()` derives from an entity spec (POINT, LINE, LWPOLYLINE,
/// POLYLINE, CIRCLE, ARC, ELLIPSE, SPLINE, SOLID, TRACE, 3DFACE); other types are
/// returned as `Other(dxftype)`.
pub fn geo_source(spec: &Value, distance: f64) -> Result<GeoSource, String> {
    let e = parse_ent(spec)?;
    Ok(match &e {
        Ent::Point { location } => GeoSource::Point(*location),
        Ent::Line { start, end } => GeoSource::Points(vec![*start, *end]),
        Ent::Lw { .. } | Ent::Poly { .. } => {
            let path = make_path(&e)?;
            GeoSource::Points(path.flattening(distance, 4).map_err(pe)?)
        }
        Ent::Circle { center, radius, ext } => {
            let r = radius.abs();
            let mut pts = vec![];
            if r > 0.0 {
                let count = arc_segment_count(r, TAU, distance);
                let ocs = Ocs::new(*ext);
                pts = linspace(0.0, 360.0, count + 1)
                    .into_iter()
                    .map(|a| ocs.to_wcs(Vec3::from_deg_angle(a, r) + *center))
                    .collect();
            }
            GeoSource::Points(pts)
        }
        Ent::Arc { center, radius, start, end, ext } => {
            let ocs = Ocs::new(*ext);
            let arc = Arc { center: (center.x, center.y), radius: *radius, start_angle: *start, end_angle: *end };
            GeoSource::Points(
                arc.flattening(distance).into_iter().map(|p| ocs.to_wcs(Vec3::from_xyz(p.0, p.1, center.z))).collect(),
            )
        }
        Ent::Ellipse { .. } => GeoSource::Points(ellipse_geom(&e)?.flattening(distance, 8).map_err(ge)?),
        Ent::Spline { degree, cps, knots, weights, tol } => {
            GeoSource::Points(bspline_of(cps, *degree, knots, weights, *tol)?.flattening(distance, 4).map_err(ge)?)
        }
        Ent::Solid { vtx, ext, .. } => {
            let mut v = solid_ocs_vertices(vtx);
            if !v[0].isclose(v[v.len() - 1], 1e-9, 1e-12) {
                v.push(v[0]);
            }
            let ocs = Ocs::new(*ext);
            GeoSource::Points(v.into_iter().map(|p| ocs.to_wcs(p)).collect())
        }
        Ent::Face { vtx } => {
            let g = |i: usize| vtx[i].unwrap_or_default();
            let mut v = vec![g(0), g(1), g(2)];
            if let Some(v3) = vtx[3] {
                if v3 != g(2) {
                    v.push(v3);
                }
            }
            v.push(v[0]);
            GeoSource::Points(v)
        }
        Ent::Insert(_) => GeoSource::Other("INSERT".into()),
        Ent::Other(t) => GeoSource::Other(t.clone()),
    })
}

/// `from_hatch_polyline_path(path, OCS(extrusion), elevation)` for (x, y, bulge) vertices.
pub fn hatch_polyline_path(vertices: &[(f64, f64, f64)], closed: bool, extrusion: Vec3, elevation: f64) -> Result<Path, String> {
    let mut p = Path::default();
    add_2d_polyline(&mut p, vertices, closed, &Ocs::new(extrusion), elevation)?;
    Ok(p)
}
