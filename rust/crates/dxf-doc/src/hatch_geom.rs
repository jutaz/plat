//! HATCH geometry: `ezdxf.path.from_hatch_boundary_path`, `DXFPolygon.triangulate`
//! and `DXFPolygon.render_pattern_lines` (`render.hatching.hatch_entity`).

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::hatch::{Edge, Hatch, Path as BPath, Spline};
use crate::hatch_doc::hatch_mut;
use crate::pyval::PyErr;
use crate::replace::geo_err;
use dxf_math::bspline::BSpline;
use dxf_math::ellipse::{angle_to_param, EllipseGeom};
use dxf_math::vec2::Vec2;
use dxf_math::{Matrix44, Ocs, Vec3};
use dxf_path::spline::add_spline;
use dxf_path::tools::triangulate as triangulate_paths;
use dxf_path::{Path, CURVE3_TO, CURVE4_TO, LINE_TO, MOVE_TO};
use dxf_render::hatching::{self, HPath, PathCmd};

const Z_AXIS: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
const ABS_TOL: f64 = 1e-12;
const BOUNDARY_PATH_EXTERNAL: i64 = 1;
const BOUNDARY_PATH_TEXTBOX: i64 = 8;
const BOUNDARY_PATH_OUTERMOST: i64 = 16;
const HATCH_STYLE_NESTED: i64 = 0;
const HATCH_STYLE_OUTERMOST: i64 = 1;

fn named(e: &'static str) -> PyErr {
    PyErr::Named(e)
}

fn vec2(p: [f64; 2]) -> Vec2 {
    Vec2::from_xy(p[0], p[1])
}

fn close(a: Vec3, b: Vec3) -> bool {
    a.isclose(b, 1e-9, ABS_TOL)
}

/// `tools.add_ellipse(path, ellipse, reset=True)`.
fn add_ellipse(path: &mut Path, g: &EllipseGeom) -> Res<()> {
    dxf_path::tools::add_ellipse(path, g, 1, true).map_err(named)
}

/// `tools.add_2d_polyline` for an empty path.
fn add_2d_polyline(path: &mut Path, points: &[[f64; 3]], close_path: bool, ocs: &Ocs, elevation: f64) -> Res<()> {
    dxf_path::tools::add_2d_polyline(path, points, close_path, ocs, elevation, 1).map_err(named)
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
        let tangents = match (s.start_tangent, s.end_tangent) {
            (Some(st), Some(et)) if !vec2(st).is_null() && !vec2(et).is_null() => {
                Some(vec![tangent(&st), tangent(&et)])
            }
            _ => None,
        };
        dxf_math::bspline::fit_points_to_cad_cv(&fit, tangents.as_deref()).map_err(geo_err)?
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

/// `DXFPolygon.render_pattern_lines(max_intersections=sys.maxsize)`: `(start, end)` pairs.
pub fn render_pattern_lines(doc: &mut Drawing, id: Id) -> Res<Vec<(Vec3, Vec3)>> {
    render_pattern_lines_with_max_intersections(doc, id, i64::MAX)
}

/// `DXFPolygon.render_pattern_lines(max_intersections=...)` with an explicit limit.
pub fn render_pattern_lines_with_max_intersections(
    doc: &mut Drawing,
    id: Id,
    max_intersections: i64,
) -> Res<Vec<(Vec3, Vec3)>> {
    let outcome = render_pattern_lines_outcome(doc, id, max_intersections)?;
    match outcome.failure {
        None => Ok(outcome.segments),
        Some(failure) => Err(named(failure.error.name())),
    }
}

/// Upstream generator outcome of `DXFPolygon.render_pattern_lines`: lines yielded before
/// an uncaught exception plus the exception, or no failure. `HatchingError` subclasses
/// (`HatchLineDirectionError`, `DenseHatchingLinesError`) are swallowed by
/// `except hatching.HatchingError: return`, so they leave the partial lines with no failure.
pub fn render_pattern_lines_outcome(
    doc: &mut Drawing,
    id: Id,
    max_intersections: i64,
) -> Res<hatching::HatchEntityOutcome> {
    let empty = || hatching::HatchEntityOutcome { segments: Vec::new(), failure: None };
    if ns_int(doc, id, "solid_fill")? != 0 {
        return Ok(empty());
    }
    let hatch: Hatch = hatch_mut(doc, id)?.clone();
    let lines = match &hatch.pattern {
        Some(l) if !l.is_empty() => l,
        _ => return Ok(empty()),
    };
    let dxftype = doc.tables.db.alive(id)?.entity.dxftype.clone();
    let handle = doc.tables.db.handle_of(id)?;
    let elevation = ns_vec(doc, id, "elevation")?.z;
    let extrusion = ns_vec(doc, id, "extrusion")?;
    let offset = if doc.tables.db.alive(id)?.entity.ns.hasattr("offset_vector") {
        let value = ns_vec(doc, id, "offset_vector")?;
        Some(Vec2::from_xy(value.x, value.y))
    } else {
        None
    };
    let pattern_lines: Vec<hatching::PatternLine> = lines
        .iter()
        .map(|l| hatching::PatternLine {
            angle: l.angle,
            base_point: vec2(l.base_point),
            offset: vec2(l.offset),
            dash_length_items: l.dashes.clone(),
        })
        .collect();
    let paths = hatch_boundary_paths(&hatch, ns_int(doc, id, "hatch_style")?)?;
    let boundary_paths: Vec<hatching::BoundaryPathSpec> =
        paths.into_iter().map(hatching::BoundaryPathSpec::Prebuilt).collect();
    let entity_kind = if dxftype == "MPOLYGON" {
        hatching::HatchEntityKind::MPolygon
    } else {
        hatching::HatchEntityKind::Hatch
    };
    let outcome = hatching::hatch_entity(&hatching::HatchEntitySpec {
        pattern_lines: &pattern_lines,
        elevation,
        extrusion,
        solid_fill: false,
        has_pattern: true,
        jiggle_origin: true,
        handle: handle.as_deref(),
        entity_kind,
        offset,
        boundary_paths: &boundary_paths,
        max_intersections,
    });
    match outcome.failure {
        Some(failure)
            if matches!(
                failure.error,
                hatching::HatchError::HatchLineDirectionError
                    | hatching::HatchError::DenseHatchingLinesError
            ) =>
        {
            Ok(hatching::HatchEntityOutcome { segments: outcome.segments, failure: None })
        }
        _ => Ok(outcome),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits3(x: u64, y: u64, z: u64) -> [u64; 3] {
        [x, y, z]
    }

    fn vec_bits(v: Vec3) -> [u64; 3] {
        [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
    }

    type PathBits = ([u64; 3], Vec<(u8, Vec<[u64; 3]>)>);

    fn path_bits(path: &Path) -> PathBits {
        let start = vec_bits(path.start());
        let elements = path
            .elements()
            .into_iter()
            .map(|e| (e.cmd, e.pts.into_iter().map(vec_bits).collect()))
            .collect();
        (start, elements)
    }

    fn fit_edge_path(
        fit_points: Vec<[f64; 2]>,
        periodic: i64,
        start_tangent: Option<[f64; 2]>,
        end_tangent: Option<[f64; 2]>,
        ocs: Option<&Ocs>,
    ) -> Path {
        let spline = Spline {
            degree: 3,
            rational: 0,
            periodic,
            knots: Vec::new(),
            control_points: Vec::new(),
            fit_points,
            weights: Vec::new(),
            start_tangent,
            end_tangent,
        };
        let boundary = BPath::Edges {
            flags: 1,
            edges: vec![Edge::Spline(spline)],
            source: Vec::new(),
        };
        from_hatch_boundary_path(&boundary, ocs, 0.0, Vec3::new()).unwrap()
    }

    fn control_edge_path(
        control_points: Vec<[f64; 2]>,
        knots: Vec<f64>,
    ) -> Path {
        let spline = Spline {
            degree: 3,
            rational: 0,
            periodic: 0,
            knots,
            control_points,
            fit_points: Vec::new(),
            weights: Vec::new(),
            start_tangent: None,
            end_tangent: None,
        };
        let boundary = BPath::Edges {
            flags: 1,
            edges: vec![Edge::Spline(spline)],
            source: Vec::new(),
        };
        from_hatch_boundary_path(&boundary, None, 0.0, Vec3::new()).unwrap()
    }

    fn fit4_points() -> Vec<[f64; 2]> {
        vec![
            [-0.080423, -0.134217],
            [0.979466, 1.311378],
            [2.213031, 1.192329],
            [3.037237, -0.035667],
        ]
    }

    fn fit4_path_bits_xyz() -> PathBits {
        (
            bits3(0xbfb4969a0ad8a116, 0xbfc12e05ccc89b0f, 0),
            vec![
                (
                    3,
                    vec![
                        bits3(0x3fdf03d69d4af19c, 0x3faec298ffef3e90, 0),
                        bits3(0x3fdf28e3106bb256, 0x3fef8b57dad0899a, 0),
                        bits3(0x3fef57c914b167ea, 0x3ff4fb677f6b1a2a, 0),
                    ],
                ),
                (
                    3,
                    vec![
                        bits3(0x3ff51edb19bcd7d7, 0x3ff89582cfc491f3, 0),
                        bits3(0x3ffe51d4dacfc57f, 0x3ff798c52b2573b6, 0),
                        bits3(0x4001b44998d045fd, 0x3ff313c792d1287c, 0),
                    ],
                ),
                (
                    3,
                    vec![
                        bits3(0x4004bd9ec3e85e4c, 0x3feb5e1ae2b0b18a, 0),
                        bits3(0x4004d9af28a8459d, 0x3fca144c4046d9e1, 0),
                        bits3(0x40084c42e9899bf6, 0xbfa242f1ed17c5ef, 0),
                    ],
                ),
                (
                    1,
                    vec![bits3(0xbfb4969a0ad8a116, 0xbfc12e05ccc89b0f, 0)],
                ),
            ],
        )
    }

    #[test]
    fn fit_only_both_tangents_match_python_exact_bits() {
        let expected = fit4_path_bits_xyz();
        let p0 = fit_edge_path(
            fit4_points(),
            0,
            Some([1.019554, 0.35059]),
            Some([0.717523, -0.398619]),
            None,
        );
        assert_eq!(path_bits(&p0), expected);

        let p1 = fit_edge_path(
            fit4_points(),
            1,
            Some([1.019554, 0.35059]),
            Some([0.717523, -0.398619]),
            None,
        );
        assert_eq!(path_bits(&p1), expected);

        let ocs = Ocs::new(Vec3::from_xyz(0.3, 0.2, 1.0));
        let ocs_path = fit_edge_path(
            fit4_points(),
            0,
            Some([1.019554, 0.35059]),
            Some([0.717523, -0.398619]),
            Some(&ocs),
        );
        let expected_ocs = (
            bits3(0x3fc32840d96b9dfa, 0x3f6990f1a13314a0, 0xbfa74eea7084faa2),
            vec![
                (
                    3,
                    vec![
                        bits3(0xbfd436affee249f0, 0x3fd7ccb4d85c1368, 0x3f94ddd6dfe457f0),
                        bits3(0xbff0aa970eb1fe67, 0xbfbbfa31af009e58, 0x3fd566048d959f9a),
                        bits3(0xbff91dbdc307dfa4, 0x3fc0b99b46fb607a, 0x3fdc778762f04f85),
                    ],
                ),
                (
                    3,
                    vec![
                        bits3(0xbffef54913738bc0, 0x3fd2fad561b24eb2, 0x3fe0ad49b519e594),
                        bits3(0xc001a4e1c4d999c6, 0x3fe9d41a3b038da5, 0x3fe001d67a0468ff),
                        bits3(0xc0014964de1fe91a, 0x3ff381bce964616d, 0x3fd9e1f48d95e17f),
                    ],
                ),
                (
                    3,
                    vec![
                        bits3(0xc000dc36e16f6e60, 0x3ffb5fc9394e4ebb, 0x3fd290af88ccc9e9),
                        bits3(0xbff9aed8067a77ad, 0x40007f7bc1cb4030, 0x3fb1b0f4e06a3d36),
                        bits3(0xbffa8269045b5137, 0x40045dafe1bfcb55, 0xbf88c69fb242e28d),
                    ],
                ),
                (
                    1,
                    vec![bits3(0x3fc32840d96b9dfa, 0x3f6990f1a13314a0, 0xbfa74eea7084faa2)],
                ),
            ],
        );
        assert_eq!(path_bits(&ocs_path), expected_ocs);
    }

    #[test]
    fn fit_only_single_and_zero_tangents_use_no_tangent_path() {
        let fit = vec![
            [0.0, 0.0],
            [0.4, 0.7],
            [0.7, 0.4],
            [1.0, 0.0],
        ];
        let expected: PathBits = (
            bits3(0, 0, 0),
            vec![
                (
                    3,
                    vec![
                        bits3(0x3fbc9b0da4f1398b, 0x3fd80ce8dc2196fc, 0),
                        bits3(0x3fcc9b0da4f1398c, 0x3fe80ce8dc2196fc, 0),
                        bits3(0x3fd999999999999a, 0x3fe6666666666665, 0),
                    ],
                ),
                (
                    3,
                    vec![
                        bits3(0x3fdf8b827a0e7085, 0x3fe5880f8c5d6d82, 0),
                        bits3(0x3fe351a90906b7ef, 0x3fe0e039400c36b1, 0),
                        bits3(0x3fe6666666666664, 0x3fd9999999999998, 0),
                    ],
                ),
                (
                    3,
                    vec![
                        bits3(0x3fea07f04be1ba22, 0x3fcffc742d945a91, 0),
                        bits3(0x3fed03f825f0dd13, 0x3fbffc742d945a93, 0),
                        bits3(0x3ff0000000000000, 0, 0),
                    ],
                ),
                (1, vec![bits3(0, 0, 0)]),
            ],
        );
        let variants = [
            (None, None),
            (Some([0.5, 0.25]), None),
            (None, Some([0.5, 0.25])),
            (Some([0.0, 0.0]), Some([0.5, 0.25])),
            (Some([0.5, 0.25]), Some([0.0, 0.0])),
            (Some([1e-13, 0.0]), Some([0.5, 0.25])),
            (Some([0.5, 0.25]), Some([0.0, -1e-13])),
        ];
        for (start_tangent, end_tangent) in variants {
            let path = fit_edge_path(fit.clone(), 0, start_tangent, end_tangent, None);
            assert_eq!(path_bits(&path), expected);
        }
    }

    #[test]
    fn control_point_spline_path_is_preserved() {
        let expected: PathBits = (
            bits3(0, 0, 0),
            vec![
                (
                    3,
                    vec![
                        bits3(0x3fd3333333333333, 0x3fe4cccccccccccd, 0),
                        bits3(0x3fe4cccccccccccd, 0x3fe199999999999a, 0),
                        bits3(0x3feccccccccccccd, 0xbfa999999999999a, 0),
                    ],
                ),
                (1, vec![bits3(0, 0, 0)]),
            ],
        );
        let control_points = vec![
            [0.0, 0.0],
            [0.3, 0.65],
            [0.65, 0.55],
            [0.9, -0.05],
        ];
        let explicit_knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let explicit = control_edge_path(control_points.clone(), explicit_knots);
        assert_eq!(path_bits(&explicit), expected);
        let default_knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let default = control_edge_path(control_points, default_knots);
        assert_eq!(path_bits(&default), expected);
    }

    fn render_line(angle: f64, offset: [f64; 2], dashes: Vec<f64>) -> crate::hatch::PatternLine {
        crate::hatch::PatternLine {
            angle,
            base_point: [0.0, 0.0],
            offset,
            dashes,
        }
    }

    fn square_hatch(doc: &mut Drawing, bound: bool, definition: Vec<crate::hatch::PatternLine>) -> Id {
        let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
        let vertices: Vec<Vec<f64>> = square.iter().map(|p| p.to_vec()).collect();
        let id = if bound {
            let layout = doc.tables.get(crate::tables::BLOCK_RECORD, &crate::pyval::PyVal::Str("*Model_Space".to_string())).unwrap()[0];
            crate::hatch_doc::add_hatch(doc, layout, 7, Vec::new()).unwrap()
        } else {
            crate::hatch_doc::new_docless(doc).unwrap()
        };
        crate::hatch_doc::hatch_mut(doc, id).unwrap().add_polyline_path(&vertices, true, Some(1)).unwrap();
        crate::hatch_doc::set_pattern_fill(
            doc,
            id,
            !bound,
            crate::hatch_doc::PatternFill {
                name: "X".to_string(),
                color: 7,
                angle: 0.0,
                scale: 1.0,
                double: 0,
                style: 1,
                pattern_type: 1,
                definition: Some(definition),
            },
        )
        .unwrap();
        id
    }

    fn line_bits(lines: &[(Vec3, Vec3)]) -> Vec<[Vec<u64>; 2]> {
        lines
            .iter()
            .map(|(a, b)| [vec_bits(*a).to_vec(), vec_bits(*b).to_vec()])
            .collect()
    }

    fn flat_expected(handle_seed_jiggle: (u64, u64)) -> Vec<[Vec<u64>; 2]> {
        let (x, y) = handle_seed_jiggle;
        let xy = |px: u64, py: u64| vec![px, py, 0];
        vec![
            [xy(x, y), xy(0x3fe005d3a83f121d, y)],
            [xy(0x3ff002e9d41f890f, y), xy(0x3ff802e9d41f890f, y)],
            [xy(x, 0x3ff002a5e281dcfc), xy(0x3fe005d3a83f121d, 0x3ff002a5e281dcfc)],
            [xy(0x3ff002e9d41f890f, 0x3ff002a5e281dcfc), xy(0x3ff802e9d41f890f, 0x3ff002a5e281dcfc)],
        ]
    }

    #[test]
    fn render_pattern_lines_uses_seeded_jiggle() {
        let mut doc = Drawing::new("AC1027").unwrap();
        let id = square_hatch(&mut doc, false, vec![render_line(0.0, [0.0, 1.0], vec![0.5, -0.5])]);
        let bits = line_bits(&render_pattern_lines(&mut doc, id).unwrap());
        let expected = vec![
            [
                vec![0x3f44b1ec32de5510, 0x3f485aa9ad9c35f4, 0],
                vec![0x3fe0052c7b0cb795, 0x3f485aa9ad9c35f4, 0],
            ],
            [
                vec![0x3ff002963d865bcb, 0x3f485aa9ad9c35f4, 0],
                vec![0x3ff802963d865bcb, 0x3f485aa9ad9c35f4, 0],
            ],
            [
                vec![0x3f44b1ec32de5510, 0x3ff0030b5535b387, 0],
                vec![0x3fe0052c7b0cb795, 0x3ff0030b5535b387, 0],
            ],
            [
                vec![0x3ff002963d865bcb, 0x3ff0030b5535b387, 0],
                vec![0x3ff802963d865bcb, 0x3ff0030b5535b387, 0],
            ],
        ];
        assert_eq!(bits, expected);

        let bound_id = square_hatch(&mut doc, true, vec![render_line(0.0, [0.0, 1.0], vec![0.5, -0.5])]);
        assert_eq!(doc.tables.db.handle_of(bound_id).unwrap().as_deref(), Some("2F"));
        let bound_bits = line_bits(&render_pattern_lines(&mut doc, bound_id).unwrap());
        assert_eq!(bound_bits, flat_expected((0x3f474ea0fc4874d2, 0x3f452f140ee7dc02)));
    }

    #[test]
    fn render_pattern_lines_applies_max_intersections() {
        let mut doc = Drawing::new("AC1027").unwrap();
        let id = square_hatch(&mut doc, true, vec![render_line(0.0, [0.0, 1.0], vec![0.5, -0.5])]);
        let outcome = render_pattern_lines_outcome(&mut doc, id, 4).unwrap();
        assert_eq!(outcome.failure, None);
        assert_eq!(outcome.segments.len(), 4);
        let outcome = render_pattern_lines_outcome(&mut doc, id, 3).unwrap();
        assert_eq!(outcome.failure, None);
        assert!(outcome.segments.is_empty());
        let outcome = render_pattern_lines_outcome(&mut doc, id, 0).unwrap();
        assert_eq!(outcome.failure, None);
        assert!(outcome.segments.is_empty());
    }

    #[test]
    fn render_pattern_lines_swallows_dense_error_with_partial_lines() {
        let mut doc = Drawing::new("AC1027").unwrap();
        let id = square_hatch(
            &mut doc,
            true,
            vec![
                render_line(0.0, [0.0, 1.0], vec![0.5, -0.5]),
                render_line(0.0, [0.0, 0.0], vec![0.5, -0.5]),
            ],
        );
        let outcome = render_pattern_lines_outcome(&mut doc, id, i64::MAX).unwrap();
        assert_eq!(outcome.failure, None);
        assert_eq!(outcome.segments.len(), 4);
    }

    #[test]
    fn render_pattern_lines_propagates_overflow_with_partial_lines() {
        let mut doc = Drawing::new("AC1027").unwrap();
        let id = square_hatch(
            &mut doc,
            true,
            vec![
                render_line(0.0, [0.0, 1.0], vec![0.5, -0.5]),
                render_line(0.0, [0.0, 1.0], vec![1e308, 1e308]),
            ],
        );
        let outcome = render_pattern_lines_outcome(&mut doc, id, i64::MAX).unwrap();
        let failure = outcome.failure.expect("overflow is not a HatchingError");
        assert_eq!(failure.error.name(), "OverflowError");
        assert_eq!(line_bits(&outcome.segments), flat_expected((0x3f474ea0fc4874d2, 0x3f452f140ee7dc02)));
        let err = render_pattern_lines(&mut doc, id).unwrap_err();
        assert_eq!(err, PyErr::Named("OverflowError"));
    }

    #[test]
    fn render_pattern_lines_applies_ocs_and_elevation() {
        let mut doc = Drawing::new("AC1027").unwrap();
        let id = square_hatch(&mut doc, true, vec![render_line(0.0, [0.0, 1.0], vec![0.5, -0.5])]);
        doc.tables.db.set_ns(id, "extrusion", serde_json::json!([0.3, 0.2, 1.0])).unwrap();
        doc.tables.db.set_ns(id, "elevation", serde_json::json!([0.0, 0.0, 1.5])).unwrap();
        let bits = line_bits(&render_pattern_lines(&mut doc, id).unwrap());
        let p = |x: u64, y: u64, z: u64| vec![x, y, z];
        let expected = vec![
            [p(0x3fdb08fdf1fe7629, 0x3fd2140020be3731, 0x3ff694afea00616f), p(0x3fc291c6a3851b24, 0x3fe65a14088c0a08, 0x3ff694afea00616f)],
            [p(0xbfc0ee6e9cf2b60e, 0x3ff1d514005c7c3d, 0x3ff694afea00616f), p(0xbfda3751eeb5439d, 0x3ff87d1dfc72f376, 0x3ff694afea00616f)],
            [p(0xbfd70f355babacaf, 0xbfcea2eed0bbc018, 0x3ffc01f9bd14f202), p(0xbfe467a7fdf3caa4, 0x3fc69d610ff7f9a8, 0x3ffc01f9bd14f202)],
            [p(0xbfed47b54e11bef0, 0x3fe2f76c3c2aecdc, 0x3ffc01f9bd14f202), p(0xbff313e14f17d99e, 0x3ff023c01a2beda6, 0x3ffc01f9bd14f202)],
        ];
        assert_eq!(bits, expected);
    }
}
