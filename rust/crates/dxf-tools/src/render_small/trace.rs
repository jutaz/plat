//! Port of the pure geometry of `ezdxf.render.trace`.

use dxf_math::bspline::BSpline;
use dxf_math::bulge::bulge_to_arc;
use dxf_math::constructions::{linspace, Arc, GeoError, Ray};
use dxf_math::ocs::Ocs;
use dxf_math::{Vec2, Vec3};
use std::f64::consts::PI;

pub type V = Vec2;
pub type Face = [V; 4];

const REL_TOL: f64 = 1e-9;
const ABS_TOL: f64 = 1e-12;
const MIN_MITER_ANGLE: f64 = PI / 4.0;
const MIN_MITER_RATIO: f64 = 0.7071067811865476; // cos(pi/4)

fn fclose(a: f64, b: f64, abs_tol: f64) -> bool {
    // mirrors math.isclose default rel_tol=1e-09
    if a == b {
        return true;
    }
    if !a.is_finite() || !b.is_finite() {
        return false;
    }
    let diff = (b - a).abs();
    diff <= (1e-9 * b).abs() || diff <= (1e-9 * a).abs() || diff <= abs_tol
}

fn py_min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

fn py_max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

fn visclose(a: V, b: V, abs_tol: f64) -> bool {
    a.isclose(b, REL_TOL, abs_tol)
}

fn visclose_rel0(a: V, b: V, abs_tol: f64) -> bool {
    a.isclose(b, 0.0, abs_tol)
}


#[derive(Debug, Clone, Copy)]
pub struct LinearStation {
    pub vertex: V,
    pub start_width: f64,
    pub end_width: f64,
}

#[derive(Debug, Clone)]
pub struct LinearTrace {
    pub stations: Vec<LinearStation>,
    pub abs_tol: f64,
}

impl Default for LinearTrace {
    fn default() -> Self {
        Self { stations: vec![], abs_tol: ABS_TOL }
    }
}

fn normal_offset_points(start: V, end: V, start_width: f64, end_width: f64) -> Result<Face, GeoError> {
    let dir_vector = (end - start).normalize(1.0)?;
    let ortho = dir_vector.orthogonal(true);
    let offset_start = ortho.normalize(start_width / 2.0)?;
    let offset_end = ortho.normalize(end_width / 2.0)?;
    Ok([start + offset_start, end + offset_end, start - offset_start, end - offset_end])
}

impl LinearTrace {
    pub fn is_started(&self) -> bool {
        !self.stations.is_empty()
    }

    pub fn add_station(&mut self, point: V, start_width: f64, end_width: Option<f64>) {
        let end_width = end_width.unwrap_or(start_width);
        if let Some(last) = self.stations.last() {
            if visclose(last.vertex, point, self.abs_tol) {
                self.stations.pop();
            }
        }
        self.stations.push(LinearStation { vertex: point, start_width, end_width });
    }

    fn offset_rays(&self, segments: &[Face], segment: usize) -> Result<(Ray, Ray), GeoError> {
        let mk = |v1: V, v2: V| -> Result<Ray, GeoError> {
            if visclose(v1, v2, self.abs_tol) {
                let d = self.stations[segment].vertex - self.stations[segment + 1].vertex;
                Ray::new((v1.x, v1.y), None, Some(d.y.atan2(d.x)))
            } else {
                Ray::new((v1.x, v1.y), Some((v2.x, v2.y)), None)
            }
        };
        let [left1, left2, right1, right2] = segments[segment];
        Ok((mk(left1, left2)?, mk(right1, right2)?))
    }

    pub fn faces(&self) -> Result<Vec<Face>, GeoError> {
        let stations = &self.stations;
        let count = stations.len();
        if count < 2 {
            return Ok(vec![]);
        }

        let intersect = |ray1: &Ray, ray2: &Ray, default: V| -> Result<V, GeoError> {
            let d1 = Vec2::from_xy(ray1.direction.0, ray1.direction.1);
            let d2 = Vec2::from_xy(ray2.direction.0, ray2.direction.1);
            let angle = d1.angle_between(d2)?.abs();
            if angle < 0.031415 || (PI - angle).abs() < 0.031415 {
                return Ok(default);
            }
            match ray1.intersect(ray2) {
                Err(GeoError::ParallelRays) => Ok(default),
                Ok(p) => Ok(Vec2::from_xy(p.0, p.1)),
                Err(e) => Err(e),
            }
        };

        let has_miter = |segment: usize, next_segment: usize| -> Result<bool, GeoError> {
            let end_width = stations[segment].end_width;
            let start_width = stations[next_segment].start_width;
            if fclose(end_width, start_width, self.abs_tol) {
                return Ok(true);
            }
            if end_width == 0.0 || start_width == 0.0 {
                return Ok(false);
            }
            if py_min(end_width, start_width) > MIN_MITER_RATIO * py_max(end_width, start_width) {
                return Ok(true);
            }
            let direction = stations[segment + 1].vertex - stations[segment].vertex;
            let next_direction = stations[next_segment + 1].vertex - stations[next_segment].vertex;
            let angle = direction.angle_between(next_direction)?;
            Ok(angle > MIN_MITER_ANGLE - 1e-6)
        };

        let is_closed = visclose(stations[0].vertex, stations[count - 1].vertex, self.abs_tol);
        let mut segments: Vec<Face> = Vec::with_capacity(count - 1);
        for i in 0..count - 1 {
            let s = stations[i];
            let e = stations[i + 1].vertex;
            segments.push(normal_offset_points(s.vertex, e, s.start_width, s.end_width)?);
        }

        let n = segments.len();
        let (mut offset_ray1, mut offset_ray2) = self.offset_rays(&segments, 0)?;
        let mut prev_offset_ray1 = offset_ray1;
        let mut prev_offset_ray2 = offset_ray2;
        let [_, last_up2_0, _, last_down2_0] = segments[n - 1];
        let (mut last_up2, mut last_down2) = (last_up2_0, last_down2_0);
        let mut out: Vec<Face> = Vec::with_capacity(n);

        for i in 0..n {
            let [up1, up2, down1, down2] = segments[i];
            let (vtx0, vtx1);
            if i == 0 {
                if is_closed && has_miter(n - 1, 0)? {
                    let (last_offset_ray1, last_offset_ray2) = self.offset_rays(&segments, n - 1)?;
                    vtx0 = intersect(&last_offset_ray1, &offset_ray1, up1)?;
                    vtx1 = intersect(&last_offset_ray2, &offset_ray2, down1)?;
                    last_up2 = vtx0;
                    last_down2 = vtx1;
                } else {
                    vtx0 = up1;
                    vtx1 = down1;
                }
                prev_offset_ray1 = offset_ray1;
                prev_offset_ray2 = offset_ray2;
            } else if has_miter(i - 1, i)? {
                vtx0 = intersect(&prev_offset_ray1, &offset_ray1, up1)?;
                vtx1 = intersect(&prev_offset_ray2, &offset_ray2, down1)?;
            } else {
                vtx0 = up1;
                vtx1 = down1;
            }

            let (vtx2, vtx3);
            if i < n - 1 {
                let (next_offset_ray1, next_offset_ray2) = self.offset_rays(&segments, i + 1)?;
                if has_miter(i, i + 1)? {
                    vtx2 = intersect(&next_offset_ray2, &offset_ray2, down2)?;
                    vtx3 = intersect(&next_offset_ray1, &offset_ray1, up2)?;
                } else {
                    vtx2 = down2;
                    vtx3 = up2;
                }
                prev_offset_ray1 = offset_ray1;
                prev_offset_ray2 = offset_ray2;
                offset_ray1 = next_offset_ray1;
                offset_ray2 = next_offset_ray2;
            } else {
                vtx2 = last_down2;
                vtx3 = last_up2;
            }
            out.push([vtx0, vtx1, vtx2, vtx3]);
        }
        Ok(out)
    }

    pub fn polygon(&self) -> Result<Vec<V>, GeoError> {
        polygon_from_faces(&self.faces()?)
    }

    pub fn hairlines(&self) -> Vec<Vec<V>> {
        let mut centerline: Vec<(V, V, bool)> = Vec::new();
        for i in 0..self.stations.len().saturating_sub(1) {
            let s = &self.stations[i];
            let ns = &self.stations[i + 1];
            let width = py_max(s.start_width.abs(), s.end_width.abs());
            centerline.push((s.vertex, ns.vertex, width <= self.abs_tol));
        }
        aggregate_hairlines(&centerline)
    }
}

fn polygon_from_faces(faces: &[Face]) -> Result<Vec<V>, GeoError> {
    fn merge(vs: &[V]) -> Vec<V> {
        let mut out = vec![];
        let Some(&first) = vs.first() else { return out };
        out.push(first);
        let mut prev = first;
        for &v in &vs[1..] {
            if !visclose(prev, v, ABS_TOL) {
                out.push(v);
                prev = v;
            }
        }
        out
    }
    let (mut fwd, mut bwd): (Vec<V>, Vec<V>) = (vec![], vec![]);
    for [up1, down1, down2, up2] in faces.iter().copied() {
        fwd.extend([down1, down2]);
        bwd.extend([up1, up2]);
    }
    let mut contour = merge(&fwd);
    let mut back = merge(&bwd);
    back.reverse();
    contour.extend(back);
    Ok(contour)
}

fn aggregate_hairlines(centerline: &[(V, V, bool)]) -> Vec<Vec<V>> {
    let mut out: Vec<Vec<V>> = vec![];
    let mut line: Vec<V> = vec![];
    for &(start, end, is_hairline) in centerline {
        if is_hairline {
            if line.is_empty() {
                line.push(start);
            }
            line.push(end);
        } else if !line.is_empty() {
            out.push(std::mem::take(&mut line));
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

#[derive(Debug, Clone, Default)]
pub struct CurvedTrace {
    pub stations: Vec<(V, V)>,
}

impl CurvedTrace {
    fn append(&mut self, point: V, normal: V, width: f64) -> Result<(), GeoError> {
        let normal = if visclose(V::from_xy(0.0, 0.0), normal, ABS_TOL) {
            V::from_xy(0.0, 0.0)
        } else {
            normal.normalize(width / 2.0)?
        };
        self.stations.push((point + normal, point - normal));
        Ok(())
    }

    pub fn from_spline(spline: &BSpline, start_width: f64, end_width: f64, segments: i64) -> Result<CurvedTrace, GeoError> {
        let mut t = CurvedTrace::default();
        let count = segments + 1;
        if count < 0 {
            return Err(GeoError::Value);
        }
        let ts = linspace(0.0, spline.max_t()?, count);
        let ws = linspace(start_width, end_width, count);
        for (tv, w) in ts.into_iter().zip(ws) {
            let d = spline.derivative(tv, 1)?;
            let (p, der) = (d[0], d[1]);
            let normal = Vec2::from_xy(der.x, der.y).orthogonal(true);
            t.append(Vec2::from_xy(p.x, p.y), normal, w)?;
        }
        Ok(t)
    }

    pub fn from_arc(arc: &Arc, start_width: f64, end_width: f64, segments: i64) -> Result<CurvedTrace, GeoError> {
        if arc.radius <= 0.0 {
            return Err(GeoError::Value);
        }
        let span_count = arc.angle_span() / 360.0 * segments as f64;
        if !span_count.is_finite() {
            return Err(GeoError::Value);
        }
        let mut t = CurvedTrace::default();
        let count = (span_count.ceil() as i64).max(3) + 1;
        let center = Vec2::from_xy(arc.center.0, arc.center.1);
        let angles = arc.angles(count)?;
        let verts = arc.vertices(&angles);
        let widths = linspace(start_width, end_width, count);
        for (p, w) in verts.into_iter().zip(widths) {
            let point = Vec2::from_xy(p.0, p.1);
            let radius = point - center;
            t.append(point, radius, w)?;
        }
        Ok(t)
    }

    pub fn faces(&self) -> Result<Vec<Face>, GeoError> {
        let mut out = vec![];
        if self.stations.len() < 2 {
            return Ok(out);
        }
        let mut prev: Option<(V, V)> = None;
        for &(vtx2, vtx3) in &self.stations {
            if let Some((vtx0, vtx1)) = prev {
                out.push([vtx0, vtx1, vtx2, vtx3]);
            }
            prev = Some((vtx3, vtx2));
        }
        Ok(out)
    }

    pub fn polygon(&self) -> Result<Vec<V>, GeoError> {
        polygon_from_faces(&self.faces()?)
    }

    pub fn hairlines(&self) -> Vec<Vec<V>> {
        let has_width = |st: &(V, V)| -> bool { !visclose_rel0(st.0, st.1, ABS_TOL) };
        let mid = |st: &(V, V)| -> V { st.0.lerp(st.1, 0.5) };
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
            Trace::Curved(t) => t.faces(),
        }
    }

    pub fn hairlines(&self) -> Vec<Vec<V>> {
        match self {
            Trace::Linear(t) => t.hairlines(),
            Trace::Curved(t) => t.hairlines(),
        }
    }

    pub fn polygon(&self) -> Result<Vec<V>, GeoError> {
        match self {
            Trace::Linear(t) => t.polygon(),
            Trace::Curved(t) => t.polygon(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TraceBuilder {
    pub traces: Vec<Trace>,
}

#[derive(Debug, Clone, Copy)]
pub struct PolyPoint {
    pub loc: V,
    pub start_width: f64,
    pub end_width: f64,
    pub bulge: f64,
    pub flags: i64,
}

#[derive(Debug, Clone)]
pub struct VirtualEntity {
    pub dxftype: String,
    pub vtx: [V; 4],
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
        let mut out = Vec::new();
        for face in self.faces()? {
            let mut f = Vec::with_capacity(4);
            for v in face {
                let p = ocs.to_wcs(Vec3::from_xyz(v.x, v.y, elevation));
                if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
                    return Err(GeoError::Value);
                }
                f.push(p);
            }
            out.push(f);
        }
        Ok(out)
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
            let mut pp = Vec::with_capacity(p.len());
            for v in p {
                let pt = ocs.to_wcs(Vec3::from_xyz(v.x, v.y, elevation));
                if !pt.x.is_finite() || !pt.y.is_finite() || !pt.z.is_finite() {
                    return Err(GeoError::Value);
                }
                pp.push(pt);
            }
            out.push(pp);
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

    pub fn virtual_entities(&self, dxftype: &str) -> Result<Vec<VirtualEntity>, GeoError> {
        if dxftype != "SOLID" && dxftype != "TRACE" && dxftype != "3DFACE" {
            return Err(GeoError::Type);
        }
        let mut out = Vec::new();
        for face in self.faces()? {
            let vtx = if dxftype != "3DFACE" {
                [face[0], face[1], face[3], face[2]]
            } else {
                face
            };
            out.push(VirtualEntity { dxftype: dxftype.to_string(), vtx });
        }
        Ok(out)
    }

    pub fn from_points(mut points: Vec<PolyPoint>, closed: bool, segments: i64) -> Result<TraceBuilder, GeoError> {
        if closed {
            let first = points.first().ok_or(GeoError::Index)?;
            let last = points.last().ok_or(GeoError::Index)?;
            if !visclose(first.loc, last.loc, ABS_TOL) {
                let p = PolyPoint { loc: first.loc, start_width: first.start_width, end_width: first.end_width, bulge: first.bulge, flags: first.flags };
                points.push(p);
            }
        }
        let mut trace = TraceBuilder::default();
        let (mut store_bulge, mut store_sw, mut store_ew) = (0.0, 0.0, 0.0);
        let mut store_point: V = V::from_xy(0.0, 0.0);
        let mut linear = LinearTrace::default();
        for p in &points {
            if store_bulge != 0.0 {
                let (center, sa, ea, radius) = bulge_to_arc((store_point.x, store_point.y), (p.loc.x, p.loc.y), store_bulge)?;
                if radius > 0.0 {
                    let arc = Arc::new(center, radius, sa.to_degrees(), ea.to_degrees(), true);
                    let start_pt = arc.start_point();
                    let (sw, ew) = if visclose(Vec2::from_xy(start_pt.0, start_pt.1), p.loc, ABS_TOL) {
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

    pub fn from_polyline_points(kind: &str, points: Vec<PolyPoint>, closed: bool, segments: i64) -> Result<TraceBuilder, GeoError> {
        // kind "lw" or "poly2d" - flags filtering applies to poly2d
        const VTX_EXTRA_VERTEX_CREATED: i64 = 1; // 1 bit (0x01)
        const VTX_SPLINE_FRAME_CONTROL_POINT: i64 = 16; // 0x10
        let filtered: Vec<PolyPoint> = if kind == "poly2d" {
            points.into_iter().filter(|p| {
                let flags = p.flags;
                let is_spline_vertex = (flags & VTX_EXTRA_VERTEX_CREATED) != 0 || (flags & VTX_SPLINE_FRAME_CONTROL_POINT) != 0;
                !is_spline_vertex
            }).collect()
        } else {
            points
        };
        TraceBuilder::from_points(filtered, closed, segments)
    }
}
