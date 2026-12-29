//! Greiner-Hormann polygon boolean operations and helpers, port of the
//! Greiner-Hormann section of `ezdxf.math.clipping`.

use crate::clipping::{LocalSpace, P2, ConcaveClip};
use crate::construct::is_point_in_polygon_2d;
use crate::construct2d::{point_to_line_relation, MathError, TOLERANCE};
use crate::constructions::GeoError;

fn close(a: P2, b: P2, abs_tol: f64) -> bool {
    crate::ocs::py_isclose(a.0, b.0, abs_tol) && crate::ocs::py_isclose(a.1, b.1, abs_tol)
}

fn lerp_scalar_clamped(a: f64, b: f64, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    let result = a + (b - a) * t;
    let (lower, upper) = if a <= b { (a, b) } else { (b, a) };
    result.clamp(lower, upper)
}

fn lerp_point(p0: P2, p1: P2, t: f64) -> P2 {
    if t <= 0.0 {
        return p0;
    }
    if t >= 1.0 {
        return p1;
    }
    if t <= 0.5 {
        return (lerp_scalar_clamped(p0.0, p1.0, t), lerp_scalar_clamped(p0.1, p1.1, t));
    }
    let weight = 1.0 - t;
    (lerp_scalar_clamped(p1.0, p0.0, weight), lerp_scalar_clamped(p1.1, p0.1, weight))
}

pub fn line_intersection_validated(
    s1: P2, s2: P2, c1: P2, c2: P2, tol: f64, relative_tol: bool,
) -> Option<(P2, f64, f64)> {
    let space = LocalSpace::from_points(&[s1, s2, c1, c2]);
    let ls1 = space.to_local(s1);
    let ls2 = space.to_local(s2);
    let lc1 = space.to_local(c1);
    let lc2 = space.to_local(c2);
    let dx1 = ls2.0 - ls1.0;
    let dy1 = ls2.1 - ls1.1;
    let dx2 = lc2.0 - lc1.0;
    let dy2 = lc2.1 - lc1.1;
    let length1 = (dx1 * dx1 + dy1 * dy1).sqrt();
    let length2 = (dx2 * dx2 + dy2 * dy2).sqrt();
    if length1 == 0.0 || length2 == 0.0 {
        return None;
    }
    let den = dy2 * dx1 - dx2 * dy1;
    let parallel_rel_tol = TOLERANCE;
    if den.abs() <= parallel_rel_tol * length1 * length2 {
        return None;
    }
    let us = (dx2 * (ls1.1 - lc1.1) - dy2 * (ls1.0 - lc1.0)) / den;
    let uc = (dx1 * (ls1.1 - lc1.1) - dy1 * (ls1.0 - lc1.0)) / den;
    let (margin1, margin2) = if relative_tol { (tol, tol) } else { (tol / length1, tol / length2) };
    if !(margin1 < us && us < 1.0 - margin1) {
        return None;
    }
    if !(margin2 < uc && uc < 1.0 - margin2) {
        return None;
    }
    Some((lerp_point(s1, s2, us), us, uc))
}

/// Public `line_intersection` (relative_tol=False).
pub fn gh_line_intersection(s1: P2, s2: P2, c1: P2, c2: P2, tol: f64) -> Option<(P2, f64, f64)> {
    line_intersection_validated(s1, s2, c1, c2, tol, false)
}

// GHPolygon arena implementation
#[derive(Debug, Clone)]
struct GhNode {
    vtx: P2,
    alpha: f64,
    intersect: bool,
    entry: bool,
    checked: bool,
    next: usize,
    prev: usize,
    neighbor: Option<usize>,
}

struct GhArena { nodes: Vec<GhNode> }

impl GhArena {
    fn add(&mut self, first: &mut Option<usize>, vtx: P2) -> usize {
        let id = self.nodes.len();
        self.nodes.push(GhNode { vtx, alpha: 0.0, intersect: false, entry: true, checked: false, next: id, prev: id, neighbor: None });
        match *first {
            None => *first = Some(id),
            Some(f) => {
                let last = self.nodes[f].prev;
                self.nodes[id].next = f;
                self.nodes[id].prev = last;
                self.nodes[f].prev = id;
                self.nodes[last].next = id;
            }
        }
        id
    }
    fn next_non_intersect(&self, mut v: usize) -> Result<usize, MathError> {
        let mut steps = 0usize;
        while self.nodes[v].intersect {
            v = self.nodes[v].next;
            steps += 1;
            if steps > 1_000_000 {
                return Err(MathError::Intersection);
            }
        }
        Ok(v)
    }
    fn insert_sorted(&mut self, vertex_id: usize, start: usize, end: usize) {
        let alpha = self.nodes[vertex_id].alpha;
        let mut curr = start;
        while curr != end && self.nodes[curr].alpha < alpha { curr = self.nodes[curr].next; }
        let prev = self.nodes[curr].prev;
        self.nodes[vertex_id].next = curr;
        self.nodes[vertex_id].prev = prev;
        self.nodes[prev].next = vertex_id;
        self.nodes[curr].prev = vertex_id;
    }
    fn iter_from(&self, first: usize) -> Vec<usize> {
        let mut out = vec![];
        let mut s = first;
        loop {
            out.push(s);
            s = self.nodes[s].next;
            if s == first { break; }
        }
        out
    }
}

#[derive(Debug, Clone, Copy)]
struct GhPoly { first: Option<usize> }

fn gh_area2(points: &[P2]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let origin = points[0];
    let (ox, oy) = origin;
    let (mut x1, mut y1) = (0.0, 0.0);
    let mut area2 = 0.0;
    for point in &points[1..] {
        let x2 = point.0 - ox;
        let y2 = point.1 - oy;
        area2 += x1 * y2 - y1 * x2;
        x1 = x2;
        y1 = y2;
    }
    area2
}

fn gh_area_scale(points: &[P2]) -> f64 {
    if points.is_empty() {
        return 0.0;
    }
    let origin = points[0];
    let mut max_x: f64 = 0.0;
    let mut max_y: f64 = 0.0;
    for point in points {
        max_x = max_x.max((point.0 - origin.0).abs());
        max_y = max_y.max((point.1 - origin.1).abs());
    }
    max_x * max_y
}

fn gh_zero_area(points: &[P2]) -> bool {
    if points.len() < 3 {
        return true;
    }
    let scale = gh_area_scale(points);
    if scale == 0.0 {
        return true;
    }
    let machine_epsilon = 2.220446049250313e-16;
    gh_area2(points).abs() <= 8.0 * machine_epsilon * (points.len() as f64) * scale
}

fn validate_gh_polygon(points: &[P2]) -> Result<(), MathError> {
    for v in points {
        if !v.0.is_finite() || !v.1.is_finite() {
            return Err(MathError::Value);
        }
    }
    if points.len() < 3 {
        return Err(MathError::Value);
    }
    if gh_zero_area(points) {
        return Err(MathError::Value);
    }
    Ok(())
}

fn gh_is_inside(vertex: P2, poly: &GhPoly, arena: &GhArena, _abs_tol: f64) -> Result<bool, MathError> {
    let points = match poly.first {
        None => return Ok(false),
        Some(f) => {
            let mut pts: Vec<P2> = arena.iter_from(f).iter().map(|id| arena.nodes[*id].vtx).collect();
            if !pts.is_empty() && !(crate::ocs::py_isclose(pts[0].0, pts.last().unwrap().0, 1e-12) && crate::ocs::py_isclose(pts[0].1, pts.last().unwrap().1, 1e-12)) {
                pts.push(pts[0]);
            }
            pts
        }
    };
    if points.len() < 3 { return Ok(false); }
    let mut min_x = points[0].0; let mut max_x = points[0].0;
    let mut min_y = points[0].1; let mut max_y = points[0].1;
    for p in &points[1..] {
        if p.0 < min_x { min_x = p.0; } else if p.0 > max_x { max_x = p.0; }
        if p.1 < min_y { min_y = p.1; } else if p.1 > max_y { max_y = p.1; }
    }
    let span = (max_x - min_x).max(max_y - min_y);
    let tolerance = if span > 0.0 { TOLERANCE * span } else { TOLERANCE };
    Ok(is_point_in_polygon_2d(vertex, &points, tolerance)? >= 0)
}

pub fn gh_clip(p1: &[P2], p2: &[P2], s_entry: bool, c_entry: bool, abs_tol: f64) -> Result<Vec<Vec<P2>>, MathError> {
    validate_gh_polygon(p1)?;
    validate_gh_polygon(p2)?;
    let mut arena = GhArena { nodes: vec![] };
    let mut subj = GhPoly { first: None };
    let mut clip = GhPoly { first: None };
    for v in p1 {
        arena.add(&mut subj.first, *v);
    }
    for v in p2 {
        arena.add(&mut clip.first, *v);
    }
    let (Some(sf), Some(cf)) = (subj.first, clip.first) else { return Err(MathError::Value); };
    // Phase 1
    for sv in arena.iter_from(sf).clone() {
        if arena.nodes[sv].intersect { continue; }
        for cv in arena.iter_from(cf).clone() {
            if arena.nodes[cv].intersect { continue; }
            let sv_next = arena.next_non_intersect(arena.nodes[sv].next)?;
            let cv_next = arena.next_non_intersect(arena.nodes[cv].next)?;
            let r = line_intersection_validated(
                arena.nodes[sv].vtx, arena.nodes[sv_next].vtx,
                arena.nodes[cv].vtx, arena.nodes[cv_next].vtx,
                abs_tol, true,
            );
            let Some((ip, us, uc)) = r else { continue; };
            let sid = arena.nodes.len();
            arena.nodes.push(GhNode { vtx: ip, alpha: us, intersect: true, entry: false, checked: false, next: sid, prev: sid, neighbor: None });
            let cid = arena.nodes.len();
            arena.nodes.push(GhNode { vtx: ip, alpha: uc, intersect: true, entry: false, checked: false, next: cid, prev: cid, neighbor: None });
            arena.nodes[sid].neighbor = Some(cid);
            arena.nodes[cid].neighbor = Some(sid);
            arena.insert_sorted(sid, sv, sv_next);
            arena.insert_sorted(cid, cv, cv_next);
        }
    }
    // Phase 2
    let mut se = s_entry ^ gh_is_inside(arena.nodes[sf].vtx, &clip, &arena, abs_tol)?;
    for sv in arena.iter_from(sf) {
        if arena.nodes[sv].intersect {
            arena.nodes[sv].entry = se;
            se = !se;
        }
    }
    let mut ce = c_entry ^ gh_is_inside(arena.nodes[cf].vtx, &subj, &arena, abs_tol)?;
    for cv in arena.iter_from(cf) {
        if arena.nodes[cv].intersect {
            arena.nodes[cv].entry = ce;
            ce = !ce;
        }
    }
    // Phase 3
    let node_count = arena.iter_from(sf).len() + arena.iter_from(cf).len();
    let max_steps = (4 * node_count).max(16);
    let mut steps = 0usize;
    let mut out = vec![];
    loop {
        let start = arena.iter_from(sf).into_iter().find(|id| {
            let n = &arena.nodes[*id];
            n.intersect && !n.checked
        });
        let Some(mut current) = start else { break; };
        let mut clipped = vec![arena.nodes[current].vtx];
        let mut inner_steps = 0usize;
        loop {
            steps += 1;
            inner_steps += 1;
            if steps > max_steps || inner_steps > max_steps {
                return Err(MathError::Intersection);
            }
            arena.nodes[current].checked = true;
            if let Some(nb) = arena.nodes[current].neighbor {
                if !arena.nodes[nb].checked { arena.nodes[nb].checked = true; }
            }
            if arena.nodes[current].entry {
                loop {
                    current = arena.nodes[current].next;
                    clipped.push(arena.nodes[current].vtx);
                    if arena.nodes[current].intersect { break; }
                }
            } else {
                loop {
                    current = arena.nodes[current].prev;
                    clipped.push(arena.nodes[current].vtx);
                    if arena.nodes[current].intersect { break; }
                }
            }
            let Some(nb) = arena.nodes[current].neighbor else {
                return Err(MathError::Intersection);
            };
            current = nb;
            if arena.nodes[current].checked { break; }
        }
        out.push(clipped);
    }
    Ok(out)
}

pub fn greiner_hormann_union(p1: &[P2], p2: &[P2], abs_tol: f64) -> Result<Vec<Vec<P2>>, MathError> {
    gh_clip(p1, p2, false, false, abs_tol)
}
pub fn greiner_hormann_intersection(p1: &[P2], p2: &[P2], abs_tol: f64) -> Result<Vec<Vec<P2>>, MathError> {
    gh_clip(p1, p2, true, true, abs_tol)
}
pub fn greiner_hormann_difference(p1: &[P2], p2: &[P2], abs_tol: f64) -> Result<Vec<Vec<P2>>, MathError> {
    gh_clip(p1, p2, false, true, abs_tol)
}

// clip_arbitrary_polygons (used by greiner module consumers)
pub fn clip_arbitrary_polygons(clipper: &[P2], subject: &[P2]) -> Result<Vec<Vec<P2>>, GeoError> {
    // validate like GHPolygon.from_vec2
    for pts in [clipper, subject] {
        if pts.len() < 3 { return Err(GeoError::Value); }
        for v in pts {
            if !v.0.is_finite() || !v.1.is_finite() { return Err(GeoError::Value); }
        }
    }
    // zero area check
    fn area2(pts: &[P2]) -> f64 {
        let n = pts.len();
        let mut s = 0.0;
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i+1)%n];
            s += a.0*b.1 - a.1*b.0;
        }
        s
    }
    if area2(clipper).abs() < 1e-30 { return Err(GeoError::Value); }
    if area2(subject).abs() < 1e-30 { return Err(GeoError::Value); }
    if clipper.is_empty() || subject.is_empty() {
        return Err(GeoError::Assertion);
    }
    gh_clip(clipper, subject, true, true, TOLERANCE).map_err(|e| match e {
        MathError::ZeroDivision => GeoError::ZeroDivision,
        MathError::Value => GeoError::Value,
        MathError::Type => GeoError::Type,
        MathError::Assertion => GeoError::Assertion,
        MathError::Intersection => GeoError::Value,
    })
}

impl ConcaveClip {
    pub fn clip_polygon(&self, polygon: &[P2]) -> Result<Vec<Vec<P2>>, GeoError> {
        let mut vertices = polygon.to_vec();
        let abs_tol = self.abs_tol;
        if vertices.len() > 1 && close(vertices[0], *vertices.last().unwrap(), abs_tol) {
            vertices.pop();
        }
        if vertices.len() < 3 {
            return Ok(vec![]);
        }
        let pbox = Self::bbox_of(&vertices);
        let own = self.bb();
        if !Self::bbox_has_data(&own) || !Self::bbox_intersects(&own, &pbox) {
            return Ok(vec![]);
        }
        let result = clip_arbitrary_polygons(&self.poly, &vertices)?;
        if !result.is_empty() {
            return Ok(result);
        }
        // fallback like Python
        let clip = self.poly.clone();
        let subject = vertices.clone();
        let mut all_inside = true;
        for v in &subject {
            let inside = is_point_in_polygon_2d(*v, &clip, abs_tol).map_err(|e| match e {
                MathError::ZeroDivision => GeoError::ZeroDivision,
                MathError::Value => GeoError::Value,
                MathError::Type => GeoError::Type,
                MathError::Assertion => GeoError::Assertion,
                MathError::Intersection => GeoError::Value,
            })?;
            if inside < 0 { all_inside = false; break; }
        }
        let mut all_covering = true;
        for v in &clip {
            let inside = is_point_in_polygon_2d(*v, &subject, abs_tol).map_err(|e| match e {
                MathError::ZeroDivision => GeoError::ZeroDivision,
                MathError::Value => GeoError::Value,
                MathError::Type => GeoError::Type,
                MathError::Assertion => GeoError::Assertion,
                MathError::Intersection => GeoError::Value,
            })?;
            if inside < 0 { all_covering = false; break; }
        }
        // areas
        fn area2(pts: &[P2]) -> f64 {
            let n = pts.len();
            let mut s = 0.0;
            for i in 0..n { let a=pts[i]; let b=pts[(i+1)%n]; s += a.0*b.1 - a.1*b.0; }
            s
        }
        let clip_area = area2(&clip);
        let subject_area = area2(&subject);
        let mut is_covering = all_covering;
        if all_inside && all_covering {
            is_covering = clip_area.abs() < subject_area.abs();
        }
        if is_covering {
            let mut clipped = clip.clone();
            // remove closing dup
            if clipped.len() > 1 && close(clipped[0], *clipped.last().unwrap(), abs_tol) {
                clipped.pop();
            }
            if (clip_area > 0.0) != (subject_area > 0.0) {
                clipped.reverse();
            }
            return Ok(vec![clipped]);
        }
        if all_inside {
            return Ok(vec![subject]);
        }
        Ok(vec![])
    }
    pub fn inverted(inner: &[P2], outer: (P2, P2), abs_tol: f64) -> Result<ConcaveClip, GeoError> {
        let mut clip = inner.to_vec();
        if clip.len() > 1 && !close(clip[0], *clip.last().unwrap(), abs_tol) {
            clip.push(clip[0]);
        }
        if clip.len() < 4 {
            return Err(GeoError::Value);
        }
        let poly = crate::clipping::make_inverted_polygon(&clip, outer.0, outer.1, abs_tol)?;
        // build space/local from poly? Use normalize? Simpler: space origin from poly
        let space = crate::clipping::LocalSpace::from_points(&poly);
        let local_poly: Vec<P2> = poly.iter().map(|v| space.to_local(*v)).collect();
        let local_topology_tol = crate::clipping::local_topology_tolerance(&local_poly);
        Ok(ConcaveClip { poly, abs_tol, space, local_poly, local_topology_tol, bbox_override: Some(outer) })
    }
}
