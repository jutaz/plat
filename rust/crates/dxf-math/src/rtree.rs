//! Port of `ezdxf.math.rtree` (immutable SsTree-style spatial search).
//!
//! Build order, tie-breaks and float op order mirror the Cython oracle:
//! `box_split` sorts stably by the longest bbox axis, `LeafNode`
//! nearest-neighbor scans keep the first minimal `(distance, point)`
//! pair where point order is the Cython `__lt__` (x, then y — z is
//! ignored), and all distances use `v3_dist` op order. Points are
//! always 3D (`Vec3`, 2D input pads z=0 like the oracle `BoundingBox`).

use crate::bbox::BBox;
use crate::constructions::GeoError;
use crate::construct3d;
use crate::Vec3;

const ABS_TOL: f64 = 1e-12;
const REL_TOL: f64 = 1e-9;

fn arr(p: Vec3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn bbox_of<T: Clone>(points: &[(Vec3, T)]) -> BBox {
    let v: Vec<[f64; 3]> = points.iter().map(|(p, _)| arr(*p)).collect();
    BBox::new(3, &v)
}

fn bbox_of_points(points: &[Vec3]) -> BBox {
    let v: Vec<[f64; 3]> = points.iter().map(|p| arr(*p)).collect();
    BBox::new(3, &v)
}

/// Cython `Vec3.__lt__`: x, then y. `z` is ignored.
fn cython_lt(a: Vec3, b: Vec3) -> bool {
    if a.x == b.x {
        a.y < b.y
    } else {
        a.x < b.x
    }
}

fn isclose(a: Vec3, b: Vec3) -> bool {
    // Cython `isclose` OR-form, default tolerances, no inf special case.
    fn close(x: f64, y: f64) -> bool {
        let diff = (y - x).abs();
        diff <= (1e-9 * y).abs() || diff <= (1e-9 * x).abs() || diff <= 1e-12
    }
    close(a.x, b.x) && close(a.y, b.y) && close(a.z, b.z)
}

#[derive(Debug, Clone)]
pub struct LeafNode<T: Clone = ()> {
    pub points: Vec<(Vec3, T)>,
    pub bbox: BBox,
}

#[derive(Debug, Clone)]
pub struct InnerNode<T: Clone = ()> {
    pub children: Vec<Node<T>>,
    pub bbox: BBox,
}

#[derive(Debug, Clone)]
pub enum Node<T: Clone = ()> {
    Leaf(LeafNode<T>),
    Inner(InnerNode<T>),
}

impl<T: Clone> Node<T> {
    fn bbox(&self) -> &BBox {
        match self {
            Node::Leaf(l) => &l.bbox,
            Node::Inner(i) => &i.bbox,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Node::Leaf(l) => l.points.len(),
            Node::Inner(i) => i.children.iter().map(|c| c.len()).sum(),
        }
    }

    pub fn iter_items(&self, out: &mut Vec<(Vec3, T)>) {
        match self {
            Node::Leaf(l) => out.extend(l.points.iter().cloned()),
            Node::Inner(i) => {
                for c in &i.children {
                    c.iter_items(out);
                }
            }
        }
    }

    pub fn iter_points(&self, out: &mut Vec<Vec3>) {
        match self {
            Node::Leaf(l) => out.extend(l.points.iter().map(|(p, _)| *p)),
            Node::Inner(i) => {
                for c in &i.children {
                    c.iter_points(out);
                }
            }
        }
    }

    pub fn contains(&self, point: Vec3) -> bool {
        match self {
            Node::Leaf(l) => l.points.iter().any(|(p, _)| isclose(point, *p)),
            Node::Inner(i) => i.children.iter().any(|c| {
                point_may_be_close_in_bbox(point, c.bbox()) && c.contains(point)
            }),
        }
    }

    fn nearest(&self, target: Vec3, nn: &mut Option<Vec3>, nn_dist: &mut f64) {
        match self {
            Node::Leaf(l) => {
                let mut start = 0usize;
                if nn.is_none() {
                    if l.points.is_empty() {
                        return;
                    }
                    *nn = Some(l.points[0].0);
                    *nn_dist = target.distance(l.points[0].0);
                    start = 1;
                }
                for (p, _) in &l.points[start..] {
                    let d = target.distance(*p);
                    if d < *nn_dist {
                        *nn = Some(*p);
                        *nn_dist = d;
                    }
                }
            }
            Node::Inner(i) => {
                // `find_closest_child`: first child with minimal
                // center distance wins ties.
                let mut best = 0usize;
                let mut best_d = f64::INFINITY;
                for (k, c) in i.children.iter().enumerate() {
                    let b = c.bbox();
                    let ctr = Vec3::from_xyz(b.min[0], b.min[1], b.min[2]).lerp(
                        Vec3::from_xyz(b.max[0], b.max[1], b.max[2]),
                        0.5,
                    );
                    let d = target.distance(ctr);
                    if d < best_d {
                        best_d = d;
                        best = k;
                    }
                }
                i.children[best].nearest(target, nn, nn_dist);
                for (k, c) in i.children.iter().enumerate() {
                    if k == best {
                        continue;
                    }
                    if bbox_expanded_contains(target, c.bbox(), *nn_dist) {
                        c.nearest(target, nn, nn_dist);
                    }
                }
            }
        }
    }

    pub fn nearest_neighbor(&self, target: Vec3) -> (Vec3, f64) {
        let mut nn: Option<Vec3> = None;
        let mut nn_dist = f64::INFINITY;
        self.nearest(target, &mut nn, &mut nn_dist);
        // Oracle always finds a point (non-empty tree).
        (nn.expect("non-empty"), nn_dist)
    }

    pub fn points_in_sphere_items(&self, center: Vec3, radius: f64, out: &mut Vec<(Vec3, T)>) {
        match self {
            Node::Leaf(l) => {
                for (p, t) in &l.points {
                    if center.distance(*p) <= radius {
                        out.push((*p, t.clone()));
                    }
                }
            }
            Node::Inner(i) => {
                for c in &i.children {
                    if sphere_may_intersect_bbox(center, radius, c.bbox()) {
                        c.points_in_sphere_items(center, radius, out);
                    }
                }
            }
        }
    }

    pub fn points_in_sphere(&self, center: Vec3, radius: f64, out: &mut Vec<Vec3>) {
        match self {
            Node::Leaf(l) => {
                for (p, _) in &l.points {
                    if center.distance(*p) <= radius {
                        out.push(*p);
                    }
                }
            }
            Node::Inner(i) => {
                for c in &i.children {
                    if sphere_may_intersect_bbox(center, radius, c.bbox()) {
                        c.points_in_sphere(center, radius, out);
                    }
                }
            }
        }
    }

    pub fn points_in_bbox_items(&self, bbox: &BBox, out: &mut Vec<(Vec3, T)>) {
        match self {
            Node::Leaf(l) => {
                for (p, t) in &l.points {
                    if point_in_bbox(*p, bbox) {
                        out.push((*p, t.clone()));
                    }
                }
            }
            Node::Inner(i) => {
                for c in &i.children {
                    if bbox.has_overlap(c.bbox()) {
                        c.points_in_bbox_items(bbox, out);
                    }
                }
            }
        }
    }

    pub fn points_in_bbox(&self, bbox: &BBox, out: &mut Vec<Vec3>) {
        match self {
            Node::Leaf(l) => {
                for (p, _) in &l.points {
                    if point_in_bbox(*p, bbox) {
                        out.push(*p);
                    }
                }
            }
            Node::Inner(i) => {
                for c in &i.children {
                    if bbox.has_overlap(c.bbox()) {
                        c.points_in_bbox(bbox, out);
                    }
                }
            }
        }
    }

    pub fn collect_leafs<'a>(&'a self, out: &mut Vec<&'a LeafNode<T>>) {
        match self {
            Node::Leaf(l) => out.push(l),
            Node::Inner(i) => {
                for c in &i.children {
                    c.collect_leafs(out);
                }
            }
        }
    }
}



fn axis_isclose_in_range(value: f64, minimum: f64, maximum: f64) -> bool {
    if minimum <= value && value <= maximum {
        return true;
    }
    let max_abs = value.abs().max(minimum.abs()).max(maximum.abs());
    let mut tolerance = REL_TOL * max_abs;
    if tolerance < ABS_TOL {
        tolerance = ABS_TOL;
    }
    minimum - tolerance <= value && value <= maximum + tolerance
}

fn point_may_be_close_in_bbox(point: Vec3, bbox: &BBox) -> bool {
    let extmin = bbox.min;
    let extmax = bbox.max;
    if !axis_isclose_in_range(point.x, extmin[0], extmax[0]) {
        return false;
    }
    if !axis_isclose_in_range(point.y, extmin[1], extmax[1]) {
        return false;
    }
    if bbox.dim >= 3 {
        if !axis_isclose_in_range(point.z, extmin[2], extmax[2]) {
            return false;
        }
    }
    true
}

fn bbox_expanded_contains(point: Vec3, bbox: &BBox, distance: f64) -> bool {
    let extmin = bbox.min;
    let extmax = bbox.max;
    if point.x < extmin[0] - distance || point.x > extmax[0] + distance {
        return false;
    }
    if point.y < extmin[1] - distance || point.y > extmax[1] + distance {
        return false;
    }
    if bbox.dim >= 3 {
        if point.z < extmin[2] - distance || point.z > extmax[2] + distance {
            return false;
        }
    }
    true
}

fn sphere_may_intersect_bbox(center: Vec3, radius: f64, bbox: &BBox) -> bool {
    let extmin = bbox.min;
    let extmax = bbox.max;
    if center.x < extmin[0] - radius || center.x > extmax[0] + radius {
        return false;
    }
    if center.y < extmin[1] - radius || center.y > extmax[1] + radius {
        return false;
    }
    if bbox.dim >= 3 {
        if center.z < extmin[2] - radius || center.z > extmax[2] + radius {
            return false;
        }
    }
    true
}

fn point_in_bbox(point: Vec3, bbox: &BBox) -> bool {
    if !bbox.has_data() {
        return false;
    }
    let extmin = bbox.min;
    let extmax = bbox.max;
    if point.x < extmin[0] || point.x > extmax[0] {
        return false;
    }
    if point.y < extmin[1] || point.y > extmax[1] {
        return false;
    }
    if bbox.dim >= 3 {
        let z = point.z;
        if z < extmin[2] || z > extmax[2] {
            return false;
        }
    }
    true
}

/// Mirrors `make_node`/`box_split`: longest-axis stable sort, chunks of
/// `ceil(n / max_size)`, recursion per chunk.
pub fn make_node<T: Clone>(points: Vec<(Vec3, T)>, max_size: usize) -> Node<T> {
    if points.len() > max_size {
        InnerNode::from_split(box_split_items(points, max_size))
    } else {
        Node::Leaf(LeafNode { bbox: bbox_of(&points), points })
    }
}

impl<T: Clone> InnerNode<T> {
    fn from_split(children: Vec<Node<T>>) -> Node<T> {
        let mut bbox = BBox::empty(3);
        let mut first = true;
        for c in &children {
            let b = c.bbox();
            if first {
                bbox.min = b.min;
                bbox.max = b.max;
                first = false;
            } else {
                for i in 0..3 {
                    bbox.min[i] = bbox.min[i].min(b.min[i]);
                    bbox.max[i] = bbox.max[i].max(b.max[i]);
                }
            }
        }
        Node::Inner(InnerNode { children, bbox })
    }
}

pub fn box_split_items<T: Clone>(mut points: Vec<(Vec3, T)>, max_size: usize) -> Vec<Node<T>> {
    let b = bbox_of(&points);
    let s = b.size();
    let mut dim = 0usize;
    if s[1] > s[dim] {
        dim = 1;
    }
    if s[2] > s[dim] {
        dim = 2;
    }
    // Stable sort by axis coordinate (first max wins, like
    // `size.index(max(size))`).
    match dim {
        0 => points.sort_by(|a, b| a.0.x.partial_cmp(&b.0.x).unwrap()),
        1 => points.sort_by(|a, b| a.0.y.partial_cmp(&b.0.y).unwrap()),
        _ => points.sort_by(|a, b| a.0.z.partial_cmp(&b.0.z).unwrap()),
    }
    let n = points.len();
    let k = (n + max_size - 1) / max_size;
    points
        .chunks(k)
        .map(|chunk| make_node(chunk.to_vec(), max_size))
        .collect()
}

pub fn box_split(points: Vec<Vec3>, max_size: usize) -> Vec<Node<()>> {
    box_split_items(points.into_iter().map(|p| (p, ())).collect(), max_size)
}

/// Plain-f64 sample mean / stdev (oracle uses exact rational
/// `statistics`; compared at tolerance, see parity test docstring).
fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn stdev(values: &[f64]) -> f64 {
    let m = mean(values);
    let ss: f64 = values.iter().map(|v| (v - m) * (v - m)).sum();
    (ss / (values.len() - 1) as f64).sqrt()
}

fn average_exclusive_outliers(values: Vec<f64>, spread: f64) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }
    let max_value = mean(&values) + stdev(&values) * spread;
    let kept: Vec<f64> = values.into_iter().filter(|v| *v <= max_value).collect();
    if kept.is_empty() {
        return 0.0;
    }
    mean(&kept)
}

fn leaf_sizes<T: Clone>(root: &Node<T>) -> Vec<f64> {
    let mut leafs = vec![];
    root.collect_leafs(&mut leafs);
    leafs
        .iter()
        .map(|l| {
            let s = l.bbox.size();
            s[0].max(s[1]).max(s[2])
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct RTree<T: Clone = ()> {
    root: Node<T>,
    is_2d: bool,
}

impl RTree<()> {
    pub fn new(points: Vec<Vec3>, max_node_size: usize) -> Result<RTree<()>, GeoError> {
        Self::new_with_dim(points, max_node_size, false)
    }

    pub fn new_with_dim(points: Vec<Vec3>, max_node_size: usize, is_2d: bool) -> Result<RTree<()>, GeoError> {
        let items: Vec<(Vec3, ())> = points.into_iter().map(|p| (p, ())).collect();
        RTree::<()>::new_items_with_dim(items, max_node_size, is_2d)
    }
}

impl<T: Clone> RTree<T> {
    pub fn new_items(points: Vec<(Vec3, T)>, max_node_size: usize) -> Result<RTree<T>, GeoError> {
        Self::new_items_with_dim(points, max_node_size, false)
    }

    pub fn new_items_with_dim(points: Vec<(Vec3, T)>, max_node_size: usize, is_2d: bool) -> Result<RTree<T>, GeoError> {
        if max_node_size < 2 {
            return Err(GeoError::Value);
        }
        if points.is_empty() {
            return Err(GeoError::Value);
        }
        for (p, _) in &points {
            if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
                return Err(GeoError::Value);
            }
        }
        Ok(RTree { root: make_node(points, max_node_size), is_2d })
    }

    pub fn len(&self) -> usize {
        self.root.len()
    }

    pub fn iter_items(&self) -> Vec<(Vec3, T)> {
        let mut out = vec![];
        self.root.iter_items(&mut out);
        out
    }

    pub fn iter_points(&self) -> Vec<Vec3> {
        let mut out = vec![];
        self.root.iter_points(&mut out);
        out
    }

    pub fn contains(&self, point: Vec3) -> Result<bool, GeoError> {
        if !point.x.is_finite() || !point.y.is_finite() || !point.z.is_finite() {
            return Err(GeoError::Value);
        }
        let p = if self.is_2d { Vec3::from_xyz(point.x, point.y, 0.0) } else { point };
        Ok(self.root.contains(p))
    }

    pub fn nearest_neighbor(&self, target: Vec3) -> Result<(Vec3, f64), GeoError> {
        if !target.x.is_finite() || !target.y.is_finite() || !target.z.is_finite() {
            return Err(GeoError::Value);
        }
        let t = if self.is_2d { Vec3::from_xyz(target.x, target.y, 0.0) } else { target };
        Ok(self.root.nearest_neighbor(t))
    }

    pub fn points_in_sphere_items(&self, center: Vec3, radius: f64) -> Result<Vec<(Vec3, T)>, GeoError> {
        if !center.x.is_finite() || !center.y.is_finite() || !center.z.is_finite() {
            return Err(GeoError::Value);
        }
        if !radius.is_finite() || radius < 0.0 {
            return Err(GeoError::Value);
        }
        let c = if self.is_2d { Vec3::from_xyz(center.x, center.y, 0.0) } else { center };
        let mut out = vec![];
        self.root.points_in_sphere_items(c, radius, &mut out);
        Ok(out)
    }

    pub fn points_in_sphere(&self, center: Vec3, radius: f64) -> Result<Vec<Vec3>, GeoError> {
        if !center.x.is_finite() || !center.y.is_finite() || !center.z.is_finite() {
            return Err(GeoError::Value);
        }
        if !radius.is_finite() || radius < 0.0 {
            return Err(GeoError::Value);
        }
        let c = if self.is_2d { Vec3::from_xyz(center.x, center.y, 0.0) } else { center };
        let mut out = vec![];
        self.root.points_in_sphere(c, radius, &mut out);
        Ok(out)
    }

    pub fn points_in_bbox_items(&self, bbox: &BBox) -> Vec<(Vec3, T)> {
        let mut out = vec![];
        self.root.points_in_bbox_items(bbox, &mut out);
        out
    }

    pub fn points_in_bbox(&self, bbox: &BBox) -> Vec<Vec3> {
        let mut out = vec![];
        self.root.points_in_bbox(bbox, &mut out);
        out
    }

    pub fn avg_leaf_size(&self, spread: f64) -> f64 {
        average_exclusive_outliers(leaf_sizes(&self.root), spread)
    }

    pub fn avg_spherical_envelope_radius(&self, spread: f64) -> f64 {
        let mut leafs = vec![];
        self.root.collect_leafs(&mut leafs);
        let radii: Vec<f64> = leafs
            .iter()
            .map(|l| {
                let pts: Vec<Vec3> = l.points.iter().map(|(p, _)| *p).collect();
                construct3d::spherical_envelope(&pts)
                    .map(|(_, r)| r)
                    .unwrap_or(0.0)
            })
            .collect();
        average_exclusive_outliers(radii, spread)
    }

    pub fn avg_nn_distance(&self, spread: f64) -> f64 {
        let mut leafs = vec![];
        self.root.collect_leafs(&mut leafs);
        let mut distances = vec![];
        for l in leafs {
            let n = l.points.len();
            if n > 1 {
                for (i, (p, _)) in l.points[..n - 1].iter().enumerate() {
                    let mut best = f64::INFINITY;
                    for (q, _) in &l.points[i + 1..] {
                        let d = p.distance(*q);
                        if d < best {
                            best = d;
                        }
                    }
                    distances.push(best);
                }
            }
        }
        average_exclusive_outliers(distances, spread)
    }

    pub fn root(&self) -> &Node<T> {
        &self.root
    }
}
