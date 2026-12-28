//! Port of the pure geometry of `ezdxf.render.trace`.

use dxf_math::bspline::BSpline;
use dxf_math::bulge::bulge_to_arc;
use dxf_math::constructions::{linspace, Arc, GeoError, Ray, V};
use dxf_math::ocs::Ocs;
use dxf_math::Vec3;
use std::f64::consts::PI;

pub type Face = [V; 4];

const REL_TOL: f64 = 1e-9;
const ABS_TOL: f64 = 1e-12;
const NULLVEC2: V = (0.0, 0.0);

fn fclose(a: f64, b: f64, abs_tol: f64) -> bool {
    let diff = (b - a).abs();
    diff <= (REL_TOL * b).abs() || diff <= (REL_TOL * a).abs() || diff <= abs_tol
}

fn isclose(a: V, b: V, abs_tol: f64) -> bool {
    fclose(a.0, b.0, abs_tol) && fclose(a.1, b.1, abs_tol)
}

fn add(a: V, b: V) -> V {
    (a.0 + b.0, a.1 + b.1)
}

fn sub(a: V, b: V) -> V {
    (a.0 - b.0, a.1 - b.1)
}

fn normalize(a: V, length: f64) -> Result<V, GeoError> {
    let h = a.0.hypot(a.1);
    if h == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
    let f = length / h;
    Ok((a.0 * f, a.1 * f))
}

fn orthogonal_ccw(a: V) -> V {
    (-a.1, a.0)
}

fn angle_between(a: V, b: V) -> Result<f64, GeoError> {
    let (a, b) = (normalize(a, 1.0)?, normalize(b, 1.0)?);
    let cos = a.0 * b.0 + a.1 * b.1;
    let cos = if cos < -1.0 {
        -1.0
    } else if cos > 1.0 {
        1.0
    } else {
        cos
    };
    Ok(cos.acos())
}

#[derive(Debug, Clone, Copy)]
pub struct LinearStation {
    pub vertex: V,
    pub start_width: f64,
    pub end_width: f64,
}

#[derive(Debug, Clone, Default)]
pub struct LinearTrace {
    pub stations: Vec<LinearStation>,
}

fn normal_offset_points(start: V, end: V, start_width: f64, end_width: f64) -> Result<Face, GeoError> {
    let dir = normalize(sub(end, start), 1.0)?;
    let ortho = orthogonal_ccw(dir);
    let os = normalize(ortho, start_width / 2.0)?;
    let oe = normalize(ortho, end_width / 2.0)?;
    Ok([add(start, os), add(end, oe), sub(start, os), sub(end, oe)])
}

fn intersect(r1: &Ray, r2: &Ray, default: V) -> Result<V, GeoError> {
    let angle = angle_between(r1.direction, r2.direction)?.abs();
    if angle < 0.031415 || (PI - angle).abs() < 0.031415 {
        return Ok(default);
    }
    match r1.intersect(r2) {
        Err(GeoError::ParallelRays) => Ok(default),
        other => other,
    }
}

impl LinearTrace {
    pub fn is_started(&self) -> bool {
        !self.stations.is_empty()
    }

    pub fn add_station(&mut self, point: V, start_width: f64, end_width: Option<f64>) {
        let end_width = end_width.unwrap_or(start_width);
        if let Some(last) = self.stations.last() {
            if isclose(last.vertex, point, ABS_TOL) {
                self.stations.pop();
            }
        }
        self.stations.push(LinearStation { vertex: point, start_width, end_width });
    }

    fn offset_rays(&self, segments: &[Face], segment: usize) -> Result<(Ray, Ray), GeoError> {
        let mk = |v1: V, v2: V| -> Result<Ray, GeoError> {
            if isclose(v1, v2, ABS_TOL) {
                let d = sub(self.stations[segment].vertex, self.stations[segment + 1].vertex);
                Ray::new(v1, None, Some(d.1.atan2(d.0)))
            } else {
                Ray::new(v1, Some(v2), None)
            }
        };
        let [l1, l2, r1, r2] = segments[segment];
        Ok((mk(l1, l2)?, mk(r1, r2)?))
    }

    pub fn faces(&self) -> Result<Vec<Face>, GeoError> {
        let st = &self.stations;
        let count = st.len();
        let mut out = vec![];
        if count < 2 {
            return Ok(out);
        }
        let is_closed = isclose(st[0].vertex, st[count - 1].vertex, ABS_TOL);
        let mut segments: Vec<Face> = vec![];
        for i in 0..count - 1 {
            let s = st[i];
            segments.push(normal_offset_points(s.vertex, st[i + 1].vertex, s.start_width, s.end_width)?);
        }
        let n = segments.len();
        let (mut ray1, mut ray2) = self.offset_rays(&segments, 0)?;
        let mut prev1 = ray1;
        let mut prev2 = ray2;
        let [_, last_up2_0, _, last_down2_0] = segments[n - 1];
        let (mut last_up2, mut last_down2) = (last_up2_0, last_down2_0);
        for i in 0..n {
            let [up1, up2, down1, down2] = segments[i];
            let (vtx0, vtx1);
            if i == 0 {
                if is_closed {
                    let (l1, l2) = self.offset_rays(&segments, n - 1)?;
                    vtx0 = intersect(&l1, &ray1, up1)?;
                    vtx1 = intersect(&l2, &ray2, down1)?;
                    last_up2 = vtx0;
                    last_down2 = vtx1;
                } else {
                    vtx0 = up1;
                    vtx1 = down1;
                }
                prev1 = ray1;
                prev2 = ray2;
            } else {
                vtx0 = intersect(&prev1, &ray1, up1)?;
                vtx1 = intersect(&prev2, &ray2, down1)?;
            }
            let (vtx2, vtx3);
            if i < n - 1 {
                let (n1, n2) = self.offset_rays(&segments, i + 1)?;
                vtx2 = intersect(&n2, &ray2, down2)?;
                vtx3 = intersect(&n1, &ray1, up2)?;
                prev1 = ray1;
                prev2 = ray2;
                ray1 = n1;
                ray2 = n2;
            } else {
                vtx2 = last_down2;
                vtx3 = last_up2;
            }
            out.push([vtx0, vtx1, vtx2, vtx3]);
        }
        Ok(out)
    }

    pub fn hairlines(&self) -> Vec<Vec<V>> {
        let mut centerline: Vec<(V, V, bool)> = Vec::new();
        for i in 0..self.stations.len().saturating_sub(1) {
            let s = &self.stations[i];
            let ns = &self.stations[i + 1];
            let width = s.start_width.abs().max(s.end_width.abs());
            centerline.push((s.vertex, ns.vertex, width <= ABS_TOL));
        }
        aggregate_hairlines(&centerline)
    }
}

#[derive(Debug, Clone, Default)]
pub struct CurvedTrace {
    pub stations: Vec<(V, V)>,
}

impl CurvedTrace {
    fn append(&mut self, point: V, normal: V, width: f64) -> Result<(), GeoError> {
        let normal = if isclose(NULLVEC2, normal, ABS_TOL) {
            NULLVEC2
        } else {
            normalize(normal, width / 2.0)?
        };
        self.stations.push((add(point, normal), sub(point, normal)));
        Ok(())
    }

    pub fn from_spline(spline: &BSpline, start_width: f64, end_width: f64, segments: i64) -> Result<CurvedTrace, GeoError> {
        let mut t = CurvedTrace::default();
        let count = segments + 1;
        let ts = linspace(0.0, spline.max_t()?, count);
        let ws = linspace(start_width, end_width, count);
        for (tv, w) in ts.into_iter().zip(ws) {
            let d = spline.derivative(tv, 1)?;
            let (p, der) = (d[0], d[1]);
            let normal = orthogonal_ccw((der.x, der.y));
            t.append((p.x, p.y), normal, w)?;
        }
        Ok(t)
    }

    pub fn from_arc(arc: &Arc, start_width: f64, end_width: f64, segments: i64) -> Result<CurvedTrace, GeoError> {
        if arc.radius <= 0.0 {
            return Err(GeoError::Value);
        }
        let mut t = CurvedTrace::default();
        let count = ((arc.angle_span() / 360.0 * segments as f64).ceil() as i64).max(3) + 1;
        let center = arc.center;
        let verts = arc.vertices(&arc.angles(count)?);
        for (p, w) in verts.into_iter().zip(linspace(start_width, end_width, count)) {
            t.append(p, sub(p, center), w)?;
        }
        Ok(t)
    }

    pub fn faces(&self) -> Vec<Face> {
        let mut out = vec![];
        if self.stations.len() < 2 {
            return out;
        }
        let mut prev: Option<(V, V)> = None;
        for &(vtx2, vtx3) in &self.stations {
            if let Some((vtx0, vtx1)) = prev {
                out.push([vtx0, vtx1, vtx2, vtx3]);
            }
            prev = Some((vtx3, vtx2));
        }
        out
    }

    pub fn hairlines(&self) -> Vec<Vec<V>> {
        let has_width = |st: &(V, V)| -> bool {
            let (a, b) = st;
            !( (a.0 - b.0).abs() <= ABS_TOL && (a.1 - b.1).abs() <= ABS_TOL )
        };
        let mid = |st: &(V, V)| -> V { ( (st.0.0 + st.1.0) * 0.5, (st.0.1 + st.1.1) * 0.5 ) };
        let mut centerline: Vec<(V, V, bool)> = Vec::new();
        for i in 0..self.stations.len().saturating_sub(1) {
            let s = &self.stations[i];
            let ns = &self.stations[i + 1];
            centerline.push((mid(s), mid(ns), !(has_width(s) || has_width(ns))));
        }
        aggregate_hairlines(&centerline)
    }
}

#[derive(Debug, Clone)]
pub enum Trace {
    Linear(LinearTrace),
    Curved(CurvedTrace),
}

impl Trace {
    pub fn faces(&self) -> Result<Vec<Face>, GeoError> {
        match self {
            Trace::Linear(t) => t.faces(),
            Trace::Curved(t) => Ok(t.faces()),
        }
    }

    pub fn hairlines(&self) -> Vec<Vec<V>> {
        match self {
            Trace::Linear(t) => t.hairlines(),
            Trace::Curved(t) => t.hairlines(),
        }
    }

    pub fn polygon(&self) -> Result<Vec<V>, GeoError> {
        fn merge(vs: &[V]) -> Vec<V> {
            let mut out = vec![];
            let Some(&first) = vs.first() else { return out };
            out.push(first);
            let mut prev = first;
            for &v in &vs[1..] {
                if !isclose(prev, v, ABS_TOL) {
                    out.push(v);
                    prev = v;
                }
            }
            out
        }
        let (mut fwd, mut bwd) = (vec![], vec![]);
        for [up1, down1, down2, up2] in self.faces()? {
            fwd.extend([down1, down2]);
            bwd.extend([up1, up2]);
        }
        let mut contour = merge(&fwd);
        contour.extend(merge(&bwd).into_iter().rev());
        Ok(contour)
    }
}

#[derive(Debug, Clone, Default)]
pub struct TraceBuilder {
    pub traces: Vec<Trace>,
}

pub struct PolyPoint {
    pub loc: V,
    pub start_width: f64,
    pub end_width: f64,
    pub bulge: f64,
}

impl TraceBuilder {
    pub fn faces(&self) -> Result<Vec<Face>, GeoError> {
        let mut out = vec![];
        for t in &self.traces {
            out.extend(t.faces()?);
        }
        Ok(out)
    }

    pub fn faces_wcs(&self, ocs: &Ocs, elevation: f64) -> Result<Vec<Vec<Vec3>>, GeoError> {
        Ok(self
            .faces()?
            .into_iter()
            .map(|f| f.iter().map(|v| ocs.to_wcs(Vec3::from_xyz(v.0, v.1, elevation))).collect())
            .collect())
    }

    pub fn polygons(&self) -> Result<Vec<Vec<V>>, GeoError> {
        self.traces.iter().map(|t| t.polygon()).collect()
    }

    pub fn hairlines(&self) -> Vec<Vec<V>> {
        let mut out = Vec::new();
        for t in &self.traces {
            out.extend(t.hairlines());
        }
        out
    }

    pub fn polygons_wcs(&self, ocs: &Ocs, elevation: f64) -> Result<Vec<Vec<Vec3>>, GeoError> {
        let mut out = vec![];
        for p in self.polygons()? {
            out.push(p.iter().map(|v| ocs.to_wcs(Vec3::from_xyz(v.0, v.1, elevation))).collect());
        }
        Ok(out)
    }

    pub fn close(&mut self) {
        if self.traces.len() < 2 {
            return;
        }
        if !matches!(self.traces[0], Trace::Linear(_)) || !matches!(self.traces[self.traces.len() - 1], Trace::Linear(_)) {
            return;
        }
        let Trace::Linear(first) = self.traces.remove(0) else { unreachable!() };
        let Some(Trace::Linear(last)) = self.traces.last_mut() else { unreachable!() };
        for s in first.stations {
            last.add_station(s.vertex, s.start_width, Some(s.end_width));
        }
    }

    pub fn from_points(mut points: Vec<PolyPoint>, closed: bool, segments: i64) -> Result<TraceBuilder, GeoError> {
        if closed {
            let first = points.first().ok_or(GeoError::Index)?;
            let last = points.last().ok_or(GeoError::Index)?;
            if !isclose(first.loc, last.loc, ABS_TOL) {
                let p = PolyPoint { loc: first.loc, start_width: first.start_width, end_width: first.end_width, bulge: first.bulge };
                points.push(p);
            }
        }
        let mut trace = TraceBuilder::default();
        let (mut store_bulge, mut store_sw, mut store_ew) = (0.0, 0.0, 0.0);
        let mut store_point: V = (0.0, 0.0);
        let mut linear = LinearTrace::default();
        for p in &points {
            if store_bulge != 0.0 {
                let (center, sa, ea, radius) = bulge_to_arc(store_point, p.loc, store_bulge).map_err(|_| GeoError::ZeroDivision)?;
                if radius > 0.0 {
                    let arc = Arc::new(center, radius, sa.to_degrees(), ea.to_degrees(), true);
                    let (sw, ew) = if isclose(arc.start_point(), p.loc, ABS_TOL) {
                        (store_ew, store_sw)
                    } else {
                        (store_sw, store_ew)
                    };
                    trace.traces.push(Trace::Curved(CurvedTrace::from_arc(&arc, sw, ew, segments)?));
                }
                store_bulge = 0.0;
            }
            if p.bulge != 0.0 {
                if linear.is_started() {
                    linear.add_station(p.loc, p.start_width, Some(p.end_width));
                    trace.traces.push(Trace::Linear(std::mem::take(&mut linear)));
                }
                store_bulge = p.bulge;
                store_sw = p.start_width;
                store_ew = p.end_width;
                store_point = p.loc;
                continue;
            }
            linear.add_station(p.loc, p.start_width, Some(p.end_width));
        }
        if linear.is_started() {
            trace.traces.push(Trace::Linear(linear));
        }
        if closed && trace.traces.len() > 1 {
            trace.close();
        }
        Ok(trace)
    }
}

fn aggregate_hairlines(centerline: &[(V, V, bool)]) -> Vec<Vec<V>> {
    let mut out = Vec::new();
    let mut line: Vec<V> = Vec::new();
    for (start, end, is_hair) in centerline {
        if *is_hair {
            if line.is_empty() {
                line.push(*start);
            }
            line.push(*end);
        } else if !line.is_empty() {
            out.push(std::mem::take(&mut line));
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}
