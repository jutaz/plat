//! Vertex generation of `ezdxf.render.curves.Bezier` / `Spline` (the layout
//! calls are dropped; the polyline kind is reported as `is3d`).

use dxf_math::bezier::Bezier as Bezier4P;
use dxf_math::bspline::{closed_uniform_bspline, open_uniform_bspline, BSpline};
use dxf_math::constructions::GeoError;
use dxf_math::bspline;
use dxf_math::Vec3;

#[derive(Default)]
pub struct BezierCurve {
    points: Vec<(Vec3, Option<Vec3>, Vec3, Option<i64>)>,
}

impl BezierCurve {
    pub fn start(&mut self, point: Vec3, tangent: Vec3) {
        self.points.push((point, None, tangent, None));
    }

    pub fn append(&mut self, point: Vec3, tangent1: Vec3, tangent2: Option<Vec3>, segments: i64) {
        let t2 = tangent2.unwrap_or_else(|| tangent1.neg());
        self.points.push((point, Some(tangent1), t2, Some(segments)));
    }

    /// Mirrors `Bezier.render`: (vertices, force3d-or-any-z).
    pub fn render(&self, force3d: bool) -> Result<(Vec<Vec3>, bool), GeoError> {
        if self.points.len() < 2 {
            return Err(GeoError::Value);
        }
        let mut out: Vec<Vec3> = vec![];
        for w in self.points.windows(2) {
            let (start, _, start_tangent, _) = w[0];
            let (end, end_tangent, _, count) = w[1];
            let end_tangent = end_tangent.ok_or(GeoError::Type)?;
            let cps = [start, start.add(start_tangent), end.add(end_tangent), end];
            let curve = Bezier4P::new(&cps, 4)?;
            out.extend(curve.approximate(count.ok_or(GeoError::Type)?)?);
        }
        let is3d = force3d || out.iter().any(|p| p.z != 0.0);
        Ok((out, is3d))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SplineKind {
    FitPoints,
    Open,
    Uniform,
    Closed,
    OpenRational,
    UniformRational,
    ClosedRational,
}

/// Mirrors the `Spline.render_*` family: (vertices, is3d).
pub fn render_spline(
    kind: SplineKind,
    points: Vec<Vec3>,
    segments: i64,
    degree: i64,
    method: &str,
    weights: Option<Vec<f64>>,
) -> Result<(Vec<Vec3>, bool), GeoError> {
    let order = degree + 1;
    // Oracle: empty control points fail `order > count` (the dxf-math
    // closed factory indexes into the empty list instead).
    if points.is_empty() && kind != SplineKind::FitPoints {
        return Err(GeoError::DxfValue);
    }
    let spline: BSpline = match kind {
        SplineKind::FitPoints => {
            let s = bspline::global_bspline_interpolation(&points, degree, None, method)?;
            let v = s.approximate(segments)?;
            let is3d = v.iter().any(|p| p.z != 0.0);
            return Ok((v, is3d));
        }
        SplineKind::Open => BSpline::new(points, order, None, None)?,
        SplineKind::Uniform => open_uniform_bspline(points, order, None)?,
        SplineKind::Closed => closed_uniform_bspline(points, order, None)?,
        SplineKind::OpenRational => BSpline::new(points, order, None, weights)?,
        SplineKind::UniformRational | SplineKind::ClosedRational => {
            closed_uniform_bspline(points, order, weights)?
        }
    };
    Ok((spline.approximate(segments)?, true))
}

/// Mirrors the Cython `cubic_bezier_from_ellipse`: control points of each
/// segment.
pub fn cubic_bezier_from_ellipse(
    center: Vec3,
    major: Vec3,
    extrusion: Vec3,
    ratio: f64,
    start_param: f64,
    end_param: f64,
    segments: i64,
) -> Result<Vec<[Vec3; 4]>, GeoError> {
    use dxf_math::ellipse::{ellipse_minor_axis, EllipseGeom};
    let e = EllipseGeom::new(center, major, extrusion, ratio, start_param, end_param, true)?;
    let span = e.param_span();
    if span.abs() < 1e-9 {
        return Ok(vec![]);
    }
    let y_axis = ellipse_minor_axis(major, extrusion, ratio)?;
    let start = py_mod(start_param, std::f64::consts::TAU);
    let mut end = start + span;
    while start > end {
        end += std::f64::consts::TAU;
    }
    Ok(dxf_math::bezier::cubic_bezier_arc_parameters(start, end, segments)?
        .into_iter()
        .map(|cps| cps.map(|p| center.add(major.mul(p.x)).add(y_axis.mul(p.y))))
        .collect())
}

/// Python float `%` (sign of the divisor).
fn py_mod(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r != 0.0 && (r < 0.0) != (b < 0.0) {
        r + b
    } else {
        r
    }
}

/// Mirrors `R12Spline.approximate` (pure math; `render` needs a layout).
pub fn r12spline_approximate(
    points: Vec<Vec3>,
    degree: i64,
    closed: bool,
    segments: i64,
    ucs: Option<&dxf_math::ucs::Ucs>,
) -> Result<Vec<Vec3>, GeoError> {
    if points.is_empty() {
        return Err(GeoError::DxfValue);
    }
    let order = degree + 1;
    let spline = if closed {
        closed_uniform_bspline(points, order, None)?
    } else {
        BSpline::new(points, order, None, None)?
    };
    let v = spline.approximate(segments)?;
    match ucs {
        Some(u) => v.into_iter().map(|p| u.to_ocs(p)).collect(),
        None => Ok(v),
    }
}
