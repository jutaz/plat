//! HATCH geometry: `ezdxf.path.from_hatch_boundary_path`, `DXFPolygon.triangulate`
//! and `DXFPolygon.render_pattern_lines` (`render.hatching.hatch_entity`).
//!
//! The oracle jiggles the pattern origin randomly (0.0003 .. 0.0010 of the mean
//! pattern offset); the port uses the fixed mid value, so line counts match
//! but coordinates are not bit-comparable.

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::hatch::{Edge, Hatch, Path as BPath, Spline};
use crate::hatch_doc::hatch_mut;
use crate::pyval::PyErr;
use crate::replace::geo_err;
use dxf_math::bezier::cubic_bezier_arc_parameters;
use dxf_math::bspline::BSpline;
use dxf_math::bulge;
use dxf_math::constructions::{linspace, py_hypot, py_sum};
use dxf_math::ellipse::{angle_to_param, EllipseGeom};
use dxf_math::vec2::Vec2;
use dxf_math::{Matrix44, Ocs, Vec3};
use dxf_path::spline::add_spline;
use dxf_path::tools::{add_bezier4p, reverse_bezier_curves, triangulate as triangulate_paths};
use dxf_path::{Path, CURVE3_TO, CURVE4_TO, LINE_TO, MOVE_TO};
use dxf_render::hatching::{self, HPath, PathCmd};
use std::f64::consts::TAU;

const Z_AXIS: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
const ABS_TOL: f64 = 1e-12;
const IS_CLOSE_TOL: f64 = 1e-10;
const BOUNDARY_PATH_EXTERNAL: i64 = 1;
const BOUNDARY_PATH_TEXTBOX: i64 = 8;
const BOUNDARY_PATH_OUTERMOST: i64 = 16;
const HATCH_STYLE_NESTED: i64 = 0;
const HATCH_STYLE_OUTERMOST: i64 = 1;
const JIGGLE_FACTOR: f64 = 0.0003 + 0.0007 / 2.0;

fn py_mod(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r != 0.0 && (r < 0.0) != (b < 0.0) {
        r + b
    } else {
        r
    }
}

fn named(e: &'static str) -> PyErr {
    PyErr::Named(e)
}

fn vec2(p: [f64; 2]) -> Vec2 {
    Vec2::from_xy(p[0], p[1])
}

fn close(a: Vec3, b: Vec3) -> bool {
    a.isclose(b, 1e-9, ABS_TOL)
}

fn bezier_from_ellipse(g: &EllipseGeom) -> Res<Vec<Vec<Vec3>>> {
    let curves = dxf_math::bezier::cubic_bezier_from_ellipse(
        g.center, g.major_axis, g.extrusion, g.ratio, g.start_param, g.end_param, 1,
    )
    .map_err(geo_err)?;
    Ok(curves
        .iter()
        .map(|c| c.iter().map(|p| *p).collect())
        .collect())
}

/// `tools.add_ellipse(path, ellipse, reset=True)`.
fn add_ellipse(path: &mut Path, g: &EllipseGeom) -> Res<()> {
    if g.param_span().abs() < 1e-9 {
        return Ok(());
    }
    if path.len() == 0 {
        path.set_start(g.start_point().map_err(geo_err)?).map_err(named)?;
    }
    add_bezier4p(path, &bezier_from_ellipse(g)?).map_err(named)?;
    Ok(())
}

fn bulge_to(path: &mut Path, p1: Vec3, p2: Vec3, b: f64) -> Res<()> {
    if p1.isclose(p2, IS_CLOSE_TOL, 0.0) {
        return Ok(());
    }
    let (c, sa, ea, r) = bulge::bulge_to_arc((p1.x, p1.y), (p2.x, p2.y), b).map_err(|_| named("ValueError"))?;
    let sa = py_mod(sa, TAU);
    let mut ea = py_mod(ea, TAU);
    if sa > ea {
        ea += TAU;
    }
    let angles = linspace(sa, ea, 2);
    let g = EllipseGeom::from_arc(Vec3::from_xyz(c.0, c.1, 0.0), r, Z_AXIS, angles[0].to_degrees(), angles[1].to_degrees(), true)
        .map_err(geo_err)?;
    let mut curves = bezier_from_ellipse(&g)?;
    let first = curves.first().ok_or(PyErr::IndexError)?[0];
    if first.isclose(p2, IS_CLOSE_TOL, 0.0) {
        curves = reverse_bezier_curves(&curves).map_err(|e| named(e))?;
    }
    add_bezier4p(path, &curves).map_err(|e| named(e))?;
    Ok(())
}

/// `tools.add_2d_polyline` for an empty path.
fn add_2d_polyline(path: &mut Path, points: &[[f64; 3]], close_path: bool, ocs: &Ocs, elevation: f64) -> Res<()> {
    let mut prev: Option<Vec3> = None;
    let mut prev_bulge = 0.0;
    for &[x, y, b] in points {
        let b = if b.abs() < 1e-6 { 0.0 } else { b };
        let point = Vec3::from_xyz(x, y, 0.0);
        let Some(p) = prev else {
            path.set_start(point).map_err(named)?;
            prev = Some(point);
            prev_bulge = b;
            continue;
        };
        if prev_bulge != 0.0 {
            bulge_to(path, p, point, prev_bulge)?;
        } else {
            path.line_to(point).map_err(named)?;
        }
        prev = Some(point);
        prev_bulge = b;
    }
    if close_path && !path.start().isclose(path.end(), IS_CLOSE_TOL, 0.0) {
        if prev_bulge != 0.0 {
            bulge_to(path, path.end(), path.start(), prev_bulge)?;
        } else {
            path.line_to(path.start()).map_err(named)?;
        }
    }
    if ocs.transform || elevation != 0.0 {
        path.to_wcs(ocs, elevation).map_err(named)?;
    }
    Ok(())
}

fn wcs(ocs: Option<&Ocs>, v: Vec3) -> Vec3 {
    match ocs {
        Some(o) if o.transform => o.to_wcs(v),
        _ => v,
    }
}

fn spline_segment(s: &Spline, ocs: Option<&Ocs>, elevation: f64) -> Res<Option<Path>> {
    let point = |p: &[f64; 2]| wcs(ocs, Vec3::from_xyz(p[0], p[1], elevation));
    let tangent = |p: &[f64; 2]| wcs(ocs, Vec3::from_xyz(p[0], p[1], 0.0));
    let control_points: Vec<Vec3> = s.control_points.iter().map(point).collect();
    let bspline = if control_points.is_empty() {
        let fit: Vec<Vec3> = s.fit_points.iter().map(point).collect();
        if fit.is_empty() {
            return Ok(None);
        }
        if fit.len() < 2 {
            return Err(PyErr::ValueError);
        }
        match (s.start_tangent, s.end_tangent) {
            (Some(st), Some(et)) if !vec2(st).is_null() && !vec2(et).is_null() => {
                let (m1, m2) = dxf_math::parametrize::estimate_end_tangent_magnitude(&fit, "chord").map_err(geo_err)?;
                let tangents = vec![tangent(&st).normalize(m1), tangent(&et).normalize(m2)];
                dxf_math::bspline::global_bspline_interpolation(&fit, 3, Some(tangents), "chord").map_err(geo_err)?
            }
            _ => {
                let (cps, knots) = dxf_math::bspline::cad_fit_point_interpolation(&fit).map_err(geo_err)?;
                BSpline::new(cps, 4, Some(knots), None).map_err(geo_err)?
            }
        }
    } else {
        let weights = if s.weights.is_empty() { None } else { Some(s.weights.clone()) };
        BSpline::new(control_points, s.degree + 1, Some(s.knots.clone()), weights).map_err(geo_err)?
    };
    let mut segment = Path::default();
    add_spline(&mut segment, &bspline, 4, true).map_err(named)?;
    Ok(Some(segment))
}

fn edge_segment(edge: &Edge, ocs: Option<&Ocs>, elevation: f64) -> Res<Option<Path>> {
    let extrusion = ocs.map_or(Z_AXIS, Ocs::uz);
    match edge {
        Edge::Line { start, end } => {
            let mut p = Path::new(wcs(ocs, Vec3::from_xyz(start[0], start[1], elevation))).map_err(|e| PyErr::Named(e))?;
            p.line_to(wcs(ocs, Vec3::from_xyz(end[0], end[1], elevation))).map_err(|e| PyErr::Named(e))?;
            Ok(Some(p))
        }
        Edge::Arc { center, radius, start_angle, end_angle, .. } => {
            if radius.abs() <= ABS_TOL {
                return Ok(None);
            }
            let g = EllipseGeom::from_arc(Vec3::from_xyz(center[0], center[1], elevation), *radius, extrusion, *start_angle, *end_angle, true)
                .map_err(geo_err)?;
            let mut p = Path::default();
            add_ellipse(&mut p, &g)?;
            Ok(Some(p))
        }
        Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, .. } => {
            if vec2(*major_axis).is_null() {
                return Ok(None);
            }
            let major = Vec3::from_xyz(major_axis[0], major_axis[1], 0.0);
            let start_param = angle_to_param(*ratio, start_angle.to_radians());
            let end_param = angle_to_param(*ratio, end_angle.to_radians());
            let (start_param, end_param) = (start_param.map_err(geo_err)?, end_param.map_err(geo_err)?);
            let tool = EllipseGeom::new(Vec3::from_xyz(center[0], center[1], 0.0), major, Z_AXIS, *ratio, start_param, end_param, true)
                .map_err(geo_err)?;
            let g = EllipseGeom::new(
                wcs(ocs, Vec3::from_xyz(center[0], center[1], elevation)),
                wcs(ocs, major),
                extrusion,
                tool.ratio,
                tool.start_param,
                tool.end_param,
                true,
            )
            .map_err(geo_err)?;
            let mut p = Path::default();
            add_ellipse(&mut p, &g)?;
            Ok(Some(p))
        }
        Edge::Spline(s) => spline_segment(s, ocs, elevation),
    }
}

/// `from_hatch_edge_path`: a multi path of the connected edge loops.
fn from_edge_path(edges: &[Edge], ocs: Option<&Ocs>, elevation: f64) -> Res<Path> {
    let mut path = Path::default();
    let mut lp: Option<Path> = None;
    for edge in edges {
        let Some(next) = edge_segment(edge, ocs, elevation)? else { continue };
        let Some(mut cur) = lp.take() else {
            lp = Some(next);
            continue;
        };
        if close(cur.end(), next.start()) {
            cur.append_path(&next).map_err(named)?;
        } else if close(cur.end(), next.end()) {
            cur.append_path(&next.reversed()).map_err(named)?;
        } else if close(cur.start(), next.end()) {
            let mut next = next;
            next.append_path(&cur).map_err(named)?;
            cur = next;
        } else if close(cur.start(), next.start()) {
            cur = cur.reversed();
            cur.append_path(&next).map_err(named)?;
        } else if cur.is_closed() {
            path.extend_multi_path(&cur).map_err(|e| PyErr::Named(e))?;
            cur = next;
        } else {
            cur.append_path(&next).map_err(named)?;
        }
        lp = Some(cur);
    }
    if let Some(mut cur) = lp {
        cur.close().map_err(|e| PyErr::Named(e))?;
        path.extend_multi_path(&cur).map_err(|e| PyErr::Named(e))?;
    }
    Ok(path)
}

/// `ezdxf.path.from_hatch_boundary_path(boundary, ocs, elevation, offset)`.
pub fn from_hatch_boundary_path(boundary: &BPath, ocs: Option<&Ocs>, elevation: f64, offset: Vec3) -> Res<Path> {
    let mut p = match boundary {
        BPath::Edges { edges, .. } => from_edge_path(edges, ocs, elevation)?,
        BPath::Polyline { vertices, is_closed, .. } => {
            let mut p = Path::default();
            let default = Ocs::new(Z_AXIS);
            add_2d_polyline(&mut p, vertices, *is_closed != 0, ocs.unwrap_or(&default), elevation)?;
            p
        }
    };
    if let (false, Some(ocs)) = (offset.is_null(), ocs) {
        let o = ocs.to_wcs(Vec3::from_xyz(offset.x, offset.y, elevation));
        p = p.transform(&Matrix44::translate(o.x, o.y, o.z)).map_err(|e| PyErr::Named(e))?;
    }
    p.set_user_data(Some(crate::hatch_doc::boundary_state(Some(flags_of(boundary)))));
    Ok(p)
}

fn flags_of(boundary: &BPath) -> i64 {
    match boundary {
        BPath::Edges { flags, .. } | BPath::Polyline { flags, .. } => *flags,
    }
}

fn ns_vec(doc: &Drawing, id: Id, key: &str) -> Res<Vec3> {
    crate::blockref::json_vec(&doc.tables.db.alive(id)?.entity.ns.attr(key).map_err(ns_err)?)
}

fn ns_int(doc: &Drawing, id: Id, key: &str) -> Res<i64> {
    doc.tables.db.alive(id)?.entity.ns.attr(key).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)
}

/// `DXFPolygon.triangulate(max_sagitta, min_segments)`: triangles with elevation (and MPOLYGON offset) applied.
pub fn triangulate(doc: &mut Drawing, id: Id, max_sagitta: f64, min_segments: i64) -> Res<Vec<[Vec3; 3]>> {
    let mut elevation = ns_vec(doc, id, "elevation")?;
    if doc.tables.db.alive(id)?.entity.ns.hasattr("offset") {
        elevation = elevation.add(ns_vec(doc, id, "offset")?);
    }
    let hatch: Hatch = hatch_mut(doc, id)?.clone();
    let paths = hatch.paths.iter().map(|b| from_hatch_boundary_path(b, None, 0.0, Vec3::new())).collect::<Res<Vec<_>>>()?;
    let triangles = triangulate_paths(&paths, max_sagitta, min_segments).map_err(named)?;
    Ok(triangles
        .into_iter()
        .map(|t| t.map(|(x, y)| Vec3::from_xyz(elevation.x + x, elevation.y + y, elevation.z)))
        .collect())
}

/// `render.hatching.hatch_boundary_paths(polygon)` as flattening input.
fn hatch_boundary_paths(hatch: &Hatch, hatch_style: i64) -> Res<Vec<HPath>> {
    let kind = |flags: i64| {
        if flags & BOUNDARY_PATH_EXTERNAL != 0 {
            0
        } else if flags & BOUNDARY_PATH_OUTERMOST != 0 {
            1
        } else {
            2
        }
    };
    let ignore = match hatch_style {
        HATCH_STYLE_NESTED => 3,
        HATCH_STYLE_OUTERMOST => 2,
        _ => 1,
    };
    let mut order: Vec<(i32, usize)> = hatch.paths.iter().enumerate().map(|(i, p)| (kind(flags_of(p)), i)).collect();
    order.sort();
    let mut loops = Vec::new();
    for (k, i) in order {
        let boundary = &hatch.paths[i];
        if k >= ignore || flags_of(boundary) & BOUNDARY_PATH_TEXTBOX != 0 {
            continue;
        }
        let path = from_hatch_boundary_path(boundary, None, 0.0, Vec3::new())?;
        for mut sub in path.sub_paths() {
            if sub.len() == 0 {
                continue;
            }
            sub.close().map_err(|e| PyErr::Named(e))?;
            loops.push(to_hpath(&sub));
        }
    }
    Ok(loops)
}

fn to_hpath(p: &Path) -> HPath {
    let cmds = p
        .elements()
        .iter()
        .map(|e| match e.cmd {
            LINE_TO => PathCmd::Line(e.pts[0]),
            MOVE_TO => PathCmd::Move(e.pts[0]),
            CURVE3_TO => PathCmd::Curve3 { end: e.pts[1], ctrl: e.pts[0] },
            CURVE4_TO => PathCmd::Curve4 { end: e.pts[2], ctrl1: e.pts[0], ctrl2: e.pts[1] },
            _ => unreachable!("path command"),
        })
        .collect();
    HPath { start: p.start(), cmds }
}

/// `DXFPolygon.render_pattern_lines()`: `(start, end)` pairs, empty for solid fill or a pattern
/// error (baselines before the failing one are still rendered, like the lazy oracle generator).
pub fn render_pattern_lines(doc: &mut Drawing, id: Id) -> Res<Vec<(Vec3, Vec3)>> {
    if ns_int(doc, id, "solid_fill")? != 0 {
        return Ok(Vec::new());
    }
    let hatch: Hatch = hatch_mut(doc, id)?.clone();
    let lines = match &hatch.pattern {
        Some(l) if !l.is_empty() => l,
        _ => return Ok(Vec::new()),
    };
    let ocs = Ocs::new(ns_vec(doc, id, "extrusion")?);
    let elevation = ns_vec(doc, id, "elevation")?.z;
    let paths = hatch_boundary_paths(&hatch, ns_int(doc, id, "hatch_style")?)?;

    let offsets: Vec<f64> = lines.iter().map(|l| py_hypot(&[l.offset[0], l.offset[1]])).collect();
    let mean = py_sum(&offsets) / offsets.len() as f64;
    let jiggle = Vec2::from_xy(JIGGLE_FACTOR * mean, JIGGLE_FACTOR * mean);

    let mut out = Vec::new();
    for l in lines {
        let line = hatching::PatternLine { angle: l.angle, base_point: vec2(l.base_point), offset: vec2(l.offset), dash_length_items: l.dashes.clone() };
        let Ok(baselines) = hatching::pattern_baselines(&[line], hatching::MIN_HATCH_LINE_DISTANCE, jiggle) else {
            break;
        };
        out.extend(hatching::hatch_entity_lines(&baselines, &paths, &ocs, elevation).map_err(crate::replace::geo_err)?);
    }
    Ok(out)
}
