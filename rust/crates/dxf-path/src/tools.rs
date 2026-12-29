//! Port of the entity-free parts of `ezdxf.path.tools`.

use crate::nesting::group_paths;
use crate::*;
use dxf_math::bbox::BBox;
use dxf_math::bezier::cubic_bezier_arc_parameters;
use dxf_math::construct3d::{angle_between, inscribe_circle_tangent_length, linear_vertex_spacing};
use dxf_math::earcut::earcut_2d;
use dxf_math::ucs::Ucs;
use dxf_math::{Matrix44, Ocs, Vec3};
use serde_json::{json, Value};
use std::f64::consts::{PI, TAU};

const ISCLOSE_REL: f64 = 1e-9;
const ISCLOSE_ABS: f64 = 1e-12;

fn close(a: Vec3, b: Vec3) -> bool {
    a.isclose(b, ISCLOSE_REL, ISCLOSE_ABS)
}

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// `Vec3.normalize(length)`: a zero vector raises ZeroDivisionError.
fn normalize(v: Vec3, length: f64) -> Option<Vec3> {
    if v.magnitude() == 0.0 {
        return None;
    }
    Some(v.normalize(length))
}

// ---- multi path / single paths / transform ----

pub fn to_multi_path(paths: &[Path]) -> Result<Path, PyErr> {
    let mut mp = Path::default();
    for p in paths {
        mp.extend_multi_path(p)?;
    }
    Ok(mp)
}

pub fn single_paths(paths: &[Path]) -> Vec<Path> {
    let mut out = vec![];
    for p in paths {
        if p.has_sub_paths() {
            out.extend(p.sub_paths());
        } else {
            out.push(p.clone());
        }
    }
    out
}

pub fn transform_paths(paths: &[Path], m: &Matrix44) -> Result<Vec<Path>, PyErr> {
    paths.iter().map(|p| p.transform(m)).collect()
}

/// Oracle quirk: upstream reads `ocs.matrix`, which `ezdxf.math.OCS` only sets
/// when the extrusion differs from Z_AXIS; otherwise it raises AttributeError.
/// For the Z axis the matrix is missing too, so the identity path never occurs
/// either: Python raises AttributeError for transform==False and works for
/// transform==True is NOT the case; see the parity test for the observed split.
pub fn transform_paths_to_ocs(paths: &[Path], extrusion: Vec3) -> Result<Vec<Path>, PyErr> {
    if !extrusion.x.is_finite() || !extrusion.y.is_finite() || !extrusion.z.is_finite() || extrusion.magnitude() == 0.0 {
        return Err("ValueError");
    }
    let ocs = Ocs::new(extrusion);
    let m = ocs.matrix.as_array();
    let mut t = [0.0; 16];
    for i in 0..4 {
        for j in 0..4 {
            t[j * 4 + i] = m[i * 4 + j];
        }
    }
    transform_paths(paths, &Matrix44::from_slice(&t).expect("matrix"))
}

// ---- bounding boxes ----

pub fn cubic_bezier_bbox(cp: [Vec3; 4], abs_tol: f64) -> Result<BBox, PyErr> {
    dxf_math::bezier_more::cubic_bezier_bbox_points(&cp, abs_tol).map_err(|e| e.name())
}

pub fn quadratic_bezier_bbox(cp: [Vec3; 3], abs_tol: f64) -> Result<BBox, PyErr> {
    dxf_math::bezier_more::quadratic_bezier_bbox_points(&cp, abs_tol).map_err(|e| e.name())
}

pub fn precise_bbox(path: &Path) -> Result<BBox, PyErr> {
    if path.len() == 0 {
        return Ok(BBox::empty(3));
    }
    let mut start = path.start();
    let mut pts = vec![arr(start)];
    for e in path.elements() {
        match e.cmd {
            LINE_TO | MOVE_TO => pts.push(arr(e.end())),
            CURVE4_TO => {
                let bb = cubic_bezier_bbox([start, e.pts[0], e.pts[1], e.pts[2]], 1e-12)?;
                pts.push(bb.min);
                pts.push(bb.max);
            }
            CURVE3_TO => {
                let bb = quadratic_bezier_bbox([start, e.pts[0], e.pts[1]], 1e-12)?;
                pts.push(bb.min);
                pts.push(bb.max);
            }
            _ => {}
        }
        start = e.end();
    }
    Ok(BBox::new(3, &pts))
}

pub fn bbox(paths: &[Path], fast: bool) -> Result<BBox, PyErr> {
    let mut b = BBox::empty(3);
    for p in paths {
        if fast {
            let cv: Vec<[f64; 3]> = p.control_vertices().into_iter().map(arr).collect();
            b.extend(&cv).map_err(|e| e.name())?;
        } else {
            let bb = precise_bbox(p)?;
            if bb.has_data() {
                b.extend(&[bb.min, bb.max]).map_err(|e| e.name())?;
            }
        }
    }
    Ok(b)
}

// ---- fit_paths_into_box ----

#[derive(Clone, Copy)]
enum Scale {
    /// the `math.inf` sentinel object (tested by identity in the oracle)
    Sentinel,
    Value(f64),
}

impl Scale {
    fn val(self) -> f64 {
        match self {
            Scale::Sentinel => f64::INFINITY,
            Scale::Value(v) => v,
        }
    }
}

fn uniform_scaling(cur: [f64; 3], tgt: [f64; 3]) -> Result<[f64; 3], PyErr> {
    const TOL: f64 = 1e-6;
    let s: Vec<Scale> = (0..3)
        .map(|i| if cur[i] > TOL && tgt[i] > TOL { Scale::Value(tgt[i] / cur[i]) } else { Scale::Sentinel })
        .collect();
    // min(): first element wins unless a later one is strictly smaller
    let mut m = s[0];
    for &x in &s[1..] {
        if x.val() < m.val() {
            m = x;
        }
    }
    if let Scale::Sentinel = m {
        return Err("ArithmeticError");
    }
    let u = m.val();
    Ok([0, 1, 2].map(|i| if tgt[i] > TOL { u } else { 0.0 }))
}

fn non_uniform_scaling(cur: [f64; 3], tgt: [f64; 3]) -> [f64; 3] {
    const TOL: f64 = 1e-6;
    [0, 1, 2].map(|i| if cur[i] > TOL { tgt[i] / cur[i] } else { 1.0 })
}

pub fn fit_paths_into_box(paths: &[Path], size: Vec3, uniform: bool, source_box: Option<BBox>) -> Result<Vec<Path>, PyErr> {
    if paths.is_empty() {
        return Ok(vec![]);
    }
    let current = match source_box { Some(b) => b, None => bbox(paths, true)? };
    if !current.has_data() || current.size() == [0.0, 0.0, 0.0] {
        return Ok(paths.to_vec());
    }
    let tgt = arr(size);
    if tgt == [0.0, 0.0, 0.0] || tgt[0].min(tgt[1]).min(tgt[2]) < 0.0 {
        return Err("ValueError");
    }
    let s = if uniform { uniform_scaling(current.size(), tgt)? } else { non_uniform_scaling(current.size(), tgt) };
    transform_paths(paths, &Matrix44::scale(s[0], Some(s[1]), Some(s[2])))
}

// ---- misc ----

pub fn have_close_control_vertices(a: &Path, b: &Path, rel_tol: f64, abs_tol: f64) -> Result<bool, PyErr> {
    let (a, b) = (a.control_vertices(), b.control_vertices());
    // Vec3.isclose() raises the error in Python, so two empty paths accept any tolerance.
    if (rel_tol < 0.0 || abs_tol < 0.0) && !a.is_empty() && !b.is_empty() {
        return Err("ValueError");
    }
    Ok(a.iter().zip(&b).all(|(x, y)| x.isclose(*y, rel_tol, abs_tol)))
}

fn all_lines_to_curve(path: &Path, count: i64) -> Result<Path, PyErr> {
    let els = path.elements();
    let size = els.len();
    if size == 0 {
        return Ok(Path::default());
    }
    let mut start = path.start();
    let mut np = Path::new(path.start())?;
    for e in &els {
        if e.cmd == LINE_TO {
            if close(start, e.end()) {
                if size == 1 {
                    np.append_element(e)?;
                    return Ok(np);
                }
            } else {
                let v = linear_vertex_spacing(start, e.end(), count).map_err(crate::math_err)?;
                if count == 3 {
                    np.curve3_to(v[2], v[1])?;
                } else {
                    np.curve4_to(v[3], v[1], v[2])?;
                }
            }
        } else {
            np.append_element(e)?;
        }
        start = e.end();
    }
    Ok(np)
}

pub fn lines_to_curve3(path: &Path) -> Result<Path, PyErr> {
    all_lines_to_curve(path, 3)
}

pub fn lines_to_curve4(path: &Path) -> Result<Path, PyErr> {
    all_lines_to_curve(path, 4)
}

// ---- fillet / chamfer ----

/// `Ok(None)` means the Python oracle raised ZeroDivisionError and the caller
/// falls back to a straight line. Other errors propagate (Python does not catch them).
fn local_fillet_ucs(
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    radius: f64,
) -> Result<Option<(Vec3, f64, Ucs)>, PyErr> {
    let dir1 = match normalize(p0.sub(p1), 1.0) {
        Some(v) => v,
        None => return Ok(None), // ZeroDivisionError in Python
    };
    let dir2 = match normalize(p2.sub(p1), 1.0) {
        Some(v) => v,
        None => return Ok(None),
    };
    if close(dir1, dir2) || close(dir1, dir2.neg()) {
        return Ok(None);
    }
    let angle = match angle_between(dir1, dir2) {
        Ok(v) => v,
        Err(dxf_math::construct2d::MathError::ZeroDivision) => return Ok(None),
        Err(e) => return Err(crate::math_err(e)),
    };
    let tangent_length = match inscribe_circle_tangent_length(dir1, dir2, radius) {
        Ok(v) => v,
        Err(dxf_math::construct2d::MathError::ZeroDivision) => return Ok(None),
        Err(e) => return Err(crate::math_err(e)),
    };
    let arc_start = p1.add(dir1.mul(tangent_length));
    let local_z = dir2.cross(dir1);
    let radius_vec = match normalize(local_z.cross(dir1.neg()), radius) {
        Some(v) => v,
        None => return Ok(None),
    };
    let center = arc_start.add(radius_vec);
    let ucs = match Ucs::new(center, Some(radius_vec.neg()), None, Some(local_z)) {
        Ok(u) => u,
        Err(e) if e.name() == "ZeroDivisionError" => return Ok(None),
        Err(e) => return Err(e.name()),
    };
    Ok(Some((arc_start, PI - angle, ucs)))
}

fn check_points(points: &[Vec3]) -> Result<(), PyErr> {
    if points.len() < 3 {
        return Err("ValueError");
    }
    Ok(())
}

pub fn fillet(points: &[Vec3], radius: f64) -> Result<Path, PyErr> {
    check_points(points)?;
    if radius <= 0.0 {
        return Err("ValueError");
    }
    let mut p = Path::new(points[0])?;
    for i in 0..points.len() - 2 {
        let (p0, p1, p3) = (points[i], points[i + 1], points[i + 2]);
        let Some((start_point, angle, ucs)) = local_fillet_ucs(p0, p1, p3, radius)? else {
            p.line_to(p1)?;
            continue;
        };
        p.line_to(start_point)?;
        for params in cubic_bezier_arc_parameters(0.0, angle, 1).map_err(geo_err)? {
            let mut w: Vec<Vec3> = Vec::with_capacity(params.len());
            for v in &params {
                w.push(ucs.to_wcs(v.mul(radius)).map_err(geo_err)?);
            }
            p.curve4_to(w[3], w[1], w[2])?;
        }
    }
    p.line_to(*points.last().unwrap())?;
    Ok(p)
}

fn segment_count(angle: f64, count: i64) -> i64 {
    let count = count.max(4);
    ((angle / (TAU / count as f64)) as i64).max(1)
}

pub fn polygonal_fillet(points: &[Vec3], radius: f64, count: i64) -> Result<Path, PyErr> {
    check_points(points)?;
    if radius <= 0.0 {
        return Err("ValueError");
    }
    let mut p = Path::new(points[0])?;
    for i in 0..points.len() - 2 {
        let (p0, p1, p3) = (points[i], points[i + 1], points[i + 2]);
        let Some((_, angle, ucs)) = local_fillet_ucs(p0, p1, p3, radius)? else {
            p.line_to(p1)?;
            continue;
        };
        let segments = segment_count(angle, count);
        let delta = angle / segments as f64;
        for k in 0..=segments {
            p.line_to(ucs.to_wcs(Vec3::from_angle(k as f64 * delta, radius)).map_err(geo_err)?)?;
        }
    }
    p.line_to(*points.last().unwrap())?;
    Ok(p)
}

fn chamfer_dirs(p0: Vec3, p1: Vec3, p3: Vec3) -> Option<(Vec3, Vec3)> {
    let dir1 = normalize(p0.sub(p1), 1.0)?;
    let dir2 = normalize(p3.sub(p1), 1.0)?;
    if close(dir1, dir2) || close(dir1, dir2.neg()) {
        return None;
    }
    Some((dir1, dir2))
}

pub fn chamfer(points: &[Vec3], length: f64) -> Result<Path, PyErr> {
    check_points(points)?;
    let mut p = Path::new(points[0])?;
    for i in 0..points.len() - 2 {
        let (p0, p1, p3) = (points[i], points[i + 1], points[i + 2]);
        let dist = match chamfer_dirs(p0, p1, p3) {
            None => None,
            Some((d1, d2)) => match angle_between(d1, d2) {
                Ok(a) => {
                    let s = (a / 2.0).sin();
                    if s == 0.0 {
                        None // ZeroDivisionError in Python
                    } else {
                        Some((d1, d2, ((length / 2.0) / s).abs()))
                    }
                }
                Err(dxf_math::construct2d::MathError::ZeroDivision) => None,
                Err(e) => return Err(crate::math_err(e)),
            },
        };
        let Some((dir1, dir2, a)) = dist else {
            p.line_to(p1)?;
            continue;
        };
        p.line_to(p1.add(dir1.mul(a)))?;
        p.line_to(p1.add(dir2.mul(a)))?;
    }
    p.line_to(*points.last().unwrap())?;
    Ok(p)
}

pub fn chamfer2(points: &[Vec3], a: f64, b: f64) -> Result<Path, PyErr> {
    check_points(points)?;
    let mut p = Path::new(points[0])?;
    for i in 0..points.len() - 2 {
        let (p0, p1, p3) = (points[i], points[i + 1], points[i + 2]);
        let Some((dir1, dir2)) = chamfer_dirs(p0, p1, p3) else {
            p.line_to(p1)?;
            continue;
        };
        p.line_to(p1.add(dir1.mul(a)))?;
        p.line_to(p1.add(dir2.mul(b)))?;
    }
    p.line_to(*points.last().unwrap())?;
    Ok(p)
}

// ---- triangulate / is_rectangular ----

pub fn triangulate(paths: &[Path], max_sagitta: f64, min_segments: i64) -> Result<Vec<[(f64, f64); 3]>, PyErr> {
    let mut out = vec![];
    for polygon in group_paths(&single_paths(paths)).map_err(|_| "ValueError")? {
        let flat = |p: &Path| -> Result<Vec<(f64, f64)>, PyErr> {
            Ok(p.flattening(max_sagitta, min_segments)?.iter().map(|v| (v.x, v.y)).collect())
        };
        let exterior = flat(&polygon[0])?;
        let holes = polygon[1..].iter().map(flat).collect::<Result<Vec<_>, _>>()?;
        out.extend(earcut_2d(&exterior, &holes).map_err(crate::math_err)?);
    }
    Ok(out)
}

/// `math.isclose(a, b)` with the default `rel_tol=1e-9, abs_tol=0`.
fn math_isclose(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    if a.is_infinite() || b.is_infinite() {
        return false;
    }
    let diff = (b - a).abs();
    diff <= (ISCLOSE_REL * b).abs() || diff <= (ISCLOSE_REL * a).abs()
}

pub fn is_rectangular(path: &Path, aligned: bool) -> bool {
    let mut pts = path.control_vertices();
    if pts.len() < 4 {
        return false;
    }
    if close(pts[0], *pts.last().unwrap()) {
        pts.pop();
    }
    if pts.len() != 4 {
        return false;
    }
    if aligned {
        let side = pts[1].sub(pts[0]);
        if !(side.x.abs() < 1e-12 || side.y.abs() < 1e-12) {
            return false;
        }
    }
    math_isclose(pts[0].distance(pts[1]), pts[2].distance(pts[3]))
        && math_isclose(pts[1].distance(pts[2]), pts[3].distance(pts[0]))
        && math_isclose(pts[0].distance(pts[2]), pts[1].distance(pts[3]))
}

// ---- Bezier helpers ----

pub fn reverse_bezier_curves(curves: &[Vec<Vec3>]) -> Result<Vec<Vec<Vec3>>, PyErr> {
    dxf_math::bezier_more::reverse_bezier_curves(curves).map_err(|e| e.name())
}

pub fn add_bezier4p(path: &mut Path, curves: &[Vec<Vec3>]) -> Result<(), PyErr> {
    let (rel, abs) = (1e-15, 0.0);
    let Some(last) = curves.last() else { return Ok(()); };
    let curves = if close(path.end(), *last.last().unwrap()) { reverse_bezier_curves(curves)? } else { curves.to_vec() };
    for c in &curves {
        let (start, c1, c2, end) = (c[0], c[1], c[2], c[3]);
        if !close(start, path.end()) {
            path.line_to(start)?;
        }
        if start.isclose(c1, rel, abs) && end.isclose(c2, rel, abs) {
            path.line_to(end)?;
        } else {
            path.curve4_to(end, c1, c2)?;
        }
    }
    Ok(())
}

pub fn add_bezier3p(path: &mut Path, curves: &[Vec<Vec3>]) -> Result<(), PyErr> {
    let (rel, abs) = (1e-15, 0.0);
    let Some(last) = curves.last() else { return Ok(()); };
    let curves = if close(path.end(), *last.last().unwrap()) { reverse_bezier_curves(curves)? } else { curves.to_vec() };
    for c in &curves {
        let (start, ctrl, end) = (c[0], c[1], c[2]);
        if !start.isclose(path.end(), rel, abs) {
            path.line_to(start)?;
        }
        if start.isclose(ctrl, rel, abs) || end.isclose(ctrl, rel, abs) {
            path.line_to(end)?;
        } else {
            path.curve3_to(end, ctrl)?;
        }
    }
    Ok(())
}

const IS_CLOSE_TOL: f64 = 1e-10;

fn py_mod(a: f64, m: f64) -> f64 {
    ((a % m) + m) % m
}

fn linspace(start: f64, end: f64, n: i64) -> Result<Vec<f64>, PyErr> {
    if n <= 0 {
        return Err("ValueError");
    }
    if n == 1 {
        return Ok(vec![start]);
    }
    let step = (end - start) / ((n - 1) as f64);
    Ok((0..n).map(|i| start + step * (i as f64)).collect())
}

pub fn add_ellipse(
    path: &mut Path,
    ellipse: &dxf_math::ellipse::EllipseGeom,
    segments: i64,
    reset: bool,
) -> Result<(), PyErr> {
    let raw_span = ellipse.end_param - ellipse.start_param;
    if raw_span.is_infinite() {
        return Err("OverflowError");
    }
    if raw_span.is_nan() {
        return Err("ValueError");
    }
    if ellipse.param_span().abs() < 1e-9 {
        return Ok(());
    }
    if path.is_empty() && reset {
        path.set_start(ellipse.start_point().map_err(|e| e.name())?)?;
    }
    let curves = dxf_math::bezier::cubic_bezier_from_ellipse(
        ellipse.center,
        ellipse.major_axis,
        ellipse.extrusion,
        ellipse.ratio,
        ellipse.start_param,
        ellipse.end_param,
        segments,
    )
    .map_err(|e| e.name())?;
    let curves: Vec<Vec<Vec3>> = curves
        .into_iter()
        .map(|c| vec![c[0], c[1], c[2], c[3]])
        .collect();
    add_bezier4p(path, &curves)
}

pub fn add_2d_polyline(
    path: &mut Path,
    points: &[[f64; 3]],
    close: bool,
    ocs: &Ocs,
    elevation: f64,
    segments: i64,
) -> Result<(), PyErr> {
    if !path.is_empty() {
        return Err("ValueError");
    }

    let mut prev_point: Option<Vec3> = None;
    let mut prev_bulge: f64 = 0.0;
    for &[x, y, b] in points {
        // Bulge values near 0 but != 0 cause crashes! #329
        let mut bulge = b;
        if bulge.abs() < 1e-6 {
            bulge = 0.0;
        }
        let point = Vec3::from_xyz(x, y, 0.0);
        if prev_point.is_none() {
            path.set_start(point)?;
            prev_point = Some(point);
            prev_bulge = bulge;
            continue;
        }

        let p0 = prev_point.unwrap();
        if prev_bulge != 0.0 {
            bulge_to(path, p0, point, prev_bulge, segments)?;
        } else {
            path.line_to(point)?;
        }
        prev_point = Some(point);
        prev_bulge = bulge;
    }

    if close && !path.start().isclose(path.end(), IS_CLOSE_TOL, 0.0) {
        if prev_bulge != 0.0 {
            bulge_to(path, path.end(), path.start(), prev_bulge, segments)?;
        } else {
            path.line_to(path.start())?;
        }
    }

    if ocs.transform || elevation != 0.0 {
        path.to_wcs(ocs, elevation)?;
    }
    Ok(())
}

fn bulge_to(path: &mut Path, p1: Vec3, p2: Vec3, bulge: f64, segments: i64) -> Result<(), PyErr> {
    if p1.isclose(p2, IS_CLOSE_TOL, 0.0) {
        return Ok(());
    }
    // each cubic_bezier adds 3 segments, need 1 minimum
    let num_bez = (segments as f64 / 3.0).ceil() as i64;
    let (center, start_angle, end_angle, radius) =
        dxf_math::bulge::bulge_to_arc((p1.x, p1.y), (p2.x, p2.y), bulge).map_err(|_| "ValueError")?;
    // normalize angles into range 0 .. 2pi
    let start_angle = py_mod(start_angle, TAU);
    let mut end_angle = py_mod(end_angle, TAU);
    if start_angle > end_angle {
        end_angle += TAU;
    }
    let angles = linspace(start_angle, end_angle, num_bez + 1)?;
    let mut curves: Vec<Vec<Vec3>> = Vec::new();
    for i in 0..num_bez {
        let ellipse = dxf_math::ellipse::EllipseGeom::from_arc(
            Vec3::from_xyz(center.0, center.1, 0.0),
            radius,
            Vec3::from_xyz(0.0, 0.0, 1.0),
            angles[i as usize].to_degrees(),
            angles[(i + 1) as usize].to_degrees(),
            true,
        )
        .map_err(|e| e.name())?;
        let segs = dxf_math::bezier::cubic_bezier_from_ellipse(
            ellipse.center,
            ellipse.major_axis,
            ellipse.extrusion,
            ellipse.ratio,
            ellipse.start_param,
            ellipse.end_param,
            1,
        )
        .map_err(|e| e.name())?;
        for c in segs {
            curves.push(vec![c[0], c[1], c[2], c[3]]);
        }
    }
    let curve0 = curves.first().ok_or("IndexError")?;
    let cp0 = curve0[0];
    if cp0.isclose(p2, IS_CLOSE_TOL, 0.0) {
        curves = reverse_bezier_curves(&curves)?;
    }
    add_bezier4p(path, &curves)
}

// ---- runner dispatch ----

fn paths_from(v: &Value) -> Result<Vec<Path>, PyErr> {
    v.as_array().expect("paths").iter().map(|x| path_from_json(x)).collect()
}

fn paths_to(p: &[Path]) -> Value {
    Value::Array(p.iter().map(path_to_json).collect())
}

fn vecs_from(v: &Value) -> Result<Vec<Vec3>, PyErr> {
    v.as_array().ok_or("TypeError")?.iter().map(vec_from_json).collect()
}

fn curves_from(v: &Value) -> Result<Vec<Vec<Vec3>>, PyErr> {
    v.as_array().ok_or("TypeError")?.iter().map(vecs_from).collect()
}

fn curves_to(c: &[Vec<Vec3>]) -> Value {
    Value::Array(c.iter().map(|pts| Value::Array(pts.iter().map(|p| vec_to_json(*p)).collect())).collect())
}

fn bb_json(b: &BBox) -> Value {
    if b.has_data() {
        json!([b.min, b.max])
    } else {
        Value::Null
    }
}

fn f64_tok(v: &Value) -> Result<f64, PyErr> {
    if let Some(x) = v.as_f64() { return Ok(x); }
    if let Some(s) = v.as_str() { return match s { "nan" => Ok(f64::NAN), "inf" => Ok(f64::INFINITY), "-inf" => Ok(f64::NEG_INFINITY), _ => Err("ValueError") }; }
    Err("ValueError")
}
fn matrix_from(v: &Value) -> Result<Matrix44, PyErr> {
    let arr = v.as_array().ok_or("TypeError")?;
    let mut vals = Vec::with_capacity(arr.len());
    for x in arr { vals.push(f64_tok(x)?); }
    Matrix44::from_slice(&vals).map_err(|_| "ValueError")
}

pub fn run(fn_: &str, a: &[Value]) -> Option<Result<Value, PyErr>> {
    let supported = matches!(
        fn_,
        "to_multi_path"
            | "single_paths"
            | "transform_paths"
            | "transform_paths_to_ocs"
            | "bbox"
            | "precise_bbox"
            | "fit_paths_into_box"
            | "have_close_control_vertices"
            | "lines_to_curve3"
            | "lines_to_curve4"
            | "fillet"
            | "polygonal_fillet"
            | "chamfer"
            | "chamfer2"
            | "triangulate"
            | "triangulate_set"
            | "is_rectangular"
            | "add_bezier4p"
            | "add_bezier3p"
            | "add_ellipse"
            | "add_2d_polyline"
            | "cubic_bezier_bbox"
            | "quadratic_bezier_bbox"
            | "reverse_bezier_curves"
    );
    if !supported {
        return None;
    }
    let f = |i: usize| -> Result<f64, PyErr> { f64_tok(&a[i]) };
    let n = |i: usize| -> Result<i64, PyErr> { a[i].as_i64().ok_or("TypeError") };
    let flag = |i: usize| -> Result<bool, PyErr> { a[i].as_bool().ok_or("TypeError") };
    Some((|| -> Result<Value, PyErr> {
        Ok(match fn_ {
            "to_multi_path" => path_to_json(&to_multi_path(&paths_from(&a[0])?)?),
            "single_paths" => paths_to(&single_paths(&paths_from(&a[0])?)),
            "transform_paths" => paths_to(&transform_paths(&paths_from(&a[0])?, &matrix_from(&a[1])?)?),
            "transform_paths_to_ocs" => paths_to(&transform_paths_to_ocs(&paths_from(&a[0])?, vec_from_json(&a[1])?)?),
            "bbox" => bb_json(&bbox(&paths_from(&a[0])?, flag(1)?)?),
            "precise_bbox" => bb_json(&precise_bbox(&path_from_json(&a[0])?)?),
            "fit_paths_into_box" => {
                let src = match a[3].as_array() {
                    Some(pts) => {
                        let p: Result<Vec<[f64; 3]>, PyErr> = pts.iter().map(|v| Ok(arr(vec_from_json(v)?))).collect();
                        Some(BBox::new(3, &p?))
                    }
                    None => None,
                };
                paths_to(&fit_paths_into_box(&paths_from(&a[0])?, vec_from_json(&a[1])?, flag(2)?, src)?)
            }
            "have_close_control_vertices" => {
                json!(have_close_control_vertices(&path_from_json(&a[0])?, &path_from_json(&a[1])?, f(2)?, f(3)?)?)
            }
            "lines_to_curve3" => path_to_json(&lines_to_curve3(&path_from_json(&a[0])?)?),
            "lines_to_curve4" => path_to_json(&lines_to_curve4(&path_from_json(&a[0])?)?),
            "fillet" => path_to_json(&fillet(&vecs_from(&a[0])?, f(1)?)?),
            "polygonal_fillet" => path_to_json(&polygonal_fillet(&vecs_from(&a[0])?, f(1)?, n(2)?)?),
            "chamfer" => path_to_json(&chamfer(&vecs_from(&a[0])?, f(1)?)?),
            "chamfer2" => path_to_json(&chamfer2(&vecs_from(&a[0])?, f(1)?, f(2)?)?),
            "triangulate" => {
                let ts = triangulate(&paths_from(&a[0])?, f(1)?, n(2)?)?;
                Value::Array(ts.iter().map(|t| json!([[t[0].0, t[0].1], [t[1].0, t[1].1], [t[2].0, t[2].1]])).collect())
            }
            "triangulate_set" => {
                let ts = triangulate(&paths_from(&a[0])?, f(1)?, n(2)?)?;
                let mut tris: Vec<Vec<(f64, f64)>> = ts
                    .iter()
                    .map(|t| {
                        let mut v = t.to_vec();
                        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                        v
                    })
                    .collect();
                tris.sort_by(|a, b| a.partial_cmp(b).unwrap());
                Value::Array(tris.iter().map(|t| Value::Array(t.iter().map(|p| json!([p.0, p.1])).collect())).collect())
            }
            "is_rectangular" => json!(is_rectangular(&path_from_json(&a[0])?, flag(1)?)),
            "add_bezier4p" => {
                let mut p = path_from_json(&a[0])?;
                add_bezier4p(&mut p, &curves_from(&a[1])?)?;
                path_to_json(&p)
            }
            "add_bezier3p" => {
                let mut p = path_from_json(&a[0])?;
                add_bezier3p(&mut p, &curves_from(&a[1])?)?;
                path_to_json(&p)
            }
            "add_ellipse" => {
                let mut p = path_from_json(&a[0])?;
                let e = &a[1];
                let center = vec_from_json(&e["center"])?;
                let major_axis = vec_from_json(&e["major_axis"])?;
                let ratio = f64_tok(&e["ratio"])?;
                let start_param = match e.get("start_param") { Some(v) => f64_tok(v)?, None => 0.0 };
                let end_param = match e.get("end_param") { Some(v) => f64_tok(v)?, None => TAU };
                let extrusion = match e.get("extrusion") { Some(v) => vec_from_json(v)?, None => Vec3::from_xyz(0.0, 0.0, 1.0) };
                let ellipse = dxf_math::ellipse::EllipseGeom::new(
                    center, major_axis, extrusion, ratio, start_param, end_param, true,
                )
                .map_err(|e| e.name())?;
                add_ellipse(&mut p, &ellipse, n(2)?, flag(3)?)?;
                path_to_json(&p)
            }
            "add_2d_polyline" => {
                let mut p = path_from_json(&a[0])?;
                let pts_arr = a[1].as_array().ok_or("TypeError")?;
                let mut pts: Vec<[f64; 3]> = Vec::with_capacity(pts_arr.len());
                for pt in pts_arr {
                    let arr = pt.as_array().ok_or("TypeError")?;
                    if arr.len() != 3 {
                        return Err("ValueError");
                    }
                    pts.push([f64_tok(&arr[0])?, f64_tok(&arr[1])?, f64_tok(&arr[2])?]);
                }
                let close = flag(2)?;
                let ocs = Ocs::try_new(vec_from_json(&a[3])?).map_err(|e| e.name())?;
                let elevation = f(4)?;
                let segments = if a.len() > 5 { n(5)? } else { 1 };
                add_2d_polyline(&mut p, &pts, close, &ocs, elevation, segments)?;
                path_to_json(&p)
            }
            "cubic_bezier_bbox" => {
                let c = vecs_from(&a[0])?;
                bb_json(&cubic_bezier_bbox([c[0], c[1], c[2], c[3]], f(1)?)?)
            }
            "quadratic_bezier_bbox" => {
                let c = vecs_from(&a[0])?;
                bb_json(&quadratic_bezier_bbox([c[0], c[1], c[2]], f(1)?)?)
            }
            "reverse_bezier_curves" => curves_to(&reverse_bezier_curves(&curves_from(&a[0])?)?),
            _ => unreachable!("supported name"),
        })
    })())
}
