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

fn arr(p: Vec3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn bbox_of(points: &[Vec3]) -> BBox {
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
pub struct LeafNode {
    pub points: Vec<Vec3>,
    pub bbox: BBox,
}

#[derive(Debug, Clone)]
pub struct InnerNode {
    pub children: Vec<Node>,
    pub bbox: BBox,
}

#[derive(Debug, Clone)]
pub enum Node {
    Leaf(LeafNode),
    Inner(InnerNode),
}

impl Node {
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

    pub fn iter_points(&self, out: &mut Vec<Vec3>) {
        match self {
            Node::Leaf(l) => out.extend_from_slice(&l.points),
            Node::Inner(i) => {
                for c in &i.children {
                    c.iter_points(out);
                }
            }
        }
    }

    pub fn contains(&self, point: Vec3) -> bool {
        match self {
            Node::Leaf(l) => l.points.iter().any(|p| isclose(point, *p)),
            Node::Inner(i) => i.children.iter().any(|c| {
                c.bbox().inside(arr(point)) && c.contains(point)
            }),
        }
    }

    fn nearest(&self, target: Vec3, nn: &mut Option<Vec3>, nn_dist: &mut f64) {
        match self {
            Node::Leaf(l) => {
                for p in &l.points {
                    let d = target.distance(*p);
                    let replace = match *nn {
                        None => true,
                        Some(q) => {
                            d < *nn_dist || (d == *nn_dist && cython_lt(*p, q))
                        }
                    };
                    if replace {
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
                    let mut grown = c.bbox().clone();
                    grown.grow(*nn_dist).expect("grow");
                    if grown.inside(arr(target)) {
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

    fn sphere_hit(center: Vec3, radius: f64, b: &BBox) -> bool {
        // `is_sphere_intersecting_bbox` op order.
        let dx = center.x - b.center()[0];
        let dy = center.y - b.center()[1];
        let dz = center.z - b.center()[2];
        let s = b.size();
        let ix = s[0] * 0.5 + radius;
        let iy = s[1] * 0.5 + radius;
        let iz = s[2] * 0.5 + radius;
        if dx.abs() > ix {
            return false;
        }
        if dy.abs() > iy {
            return false;
        }
        if dz.abs() > iz {
            return false;
        }
        true
    }

    pub fn points_in_sphere(&self, center: Vec3, radius: f64, out: &mut Vec<Vec3>) {
        match self {
            Node::Leaf(l) => {
                for p in &l.points {
                    if center.distance(*p) <= radius {
                        out.push(*p);
                    }
                }
            }
            Node::Inner(i) => {
                for c in &i.children {
                    if Self::sphere_hit(center, radius, c.bbox()) {
                        c.points_in_sphere(center, radius, out);
                    }
                }
            }
        }
    }

    pub fn points_in_bbox(&self, bbox: &BBox, out: &mut Vec<Vec3>) {
        match self {
            Node::Leaf(l) => {
                for p in &l.points {
                    if bbox.inside(arr(*p)) {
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

    pub fn collect_leafs<'a>(&'a self, out: &mut Vec<&'a LeafNode>) {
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

/// Mirrors `make_node`/`box_split`: longest-axis stable sort, chunks of
/// `ceil(n / max_size)`, recursion per chunk.
pub fn make_node(points: Vec<Vec3>, max_size: usize) -> Node {
    if points.len() > max_size {
        InnerNode::from_split(box_split(points, max_size))
    } else {
        Node::Leaf(LeafNode { bbox: bbox_of(&points), points })
    }
}

impl InnerNode {
    fn from_split(children: Vec<Node>) -> Node {
        let mut bbox = BBox::empty(3);
        for c in &children {
            let b = c.bbox();
            bbox.extend(&[b.min, b.max]);
        }
        Node::Inner(InnerNode { children, bbox })
    }
}

pub fn box_split(mut points: Vec<Vec3>, max_size: usize) -> Vec<Node> {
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
        0 => points.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap()),
        1 => points.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap()),
        _ => points.sort_by(|a, b| a.z.partial_cmp(&b.z).unwrap()),
    }
    let n = points.len();
    let k = (n + max_size - 1) / max_size;
    points
        .chunks(k)
        .map(|chunk| make_node(chunk.to_vec(), max_size))
        .collect()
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

fn leaf_sizes(root: &Node) -> Vec<f64> {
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
pub struct RTree {
    root: Node,
}

impl RTree {
    pub fn new(points: Vec<Vec3>, max_node_size: usize) -> Result<RTree, GeoError> {
        if max_node_size < 2 {
            return Err(GeoError::Value);
        }
        if points.is_empty() {
            return Err(GeoError::Value);
        }
        Ok(RTree { root: make_node(points, max_node_size) })
    }

    pub fn len(&self) -> usize {
        self.root.len()
    }

    pub fn iter_points(&self) -> Vec<Vec3> {
        let mut out = vec![];
        self.root.iter_points(&mut out);
        out
    }

    pub fn contains(&self, point: Vec3) -> bool {
        self.root.contains(point)
    }

    pub fn nearest_neighbor(&self, target: Vec3) -> (Vec3, f64) {
        self.root.nearest_neighbor(target)
    }

    pub fn points_in_sphere(&self, center: Vec3, radius: f64) -> Vec<Vec3> {
        let mut out = vec![];
        self.root.points_in_sphere(center, radius, &mut out);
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
                construct3d::spherical_envelope(&l.points)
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
                for (i, p) in l.points[..n - 1].iter().enumerate() {
                    let mut best = f64::INFINITY;
                    for q in &l.points[i + 1..] {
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

    pub fn root(&self) -> &Node {
        &self.root
    }
}
