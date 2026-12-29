//! Port of `ezdxf.edgeminer` (pure part, no entity dependencies).
//!
//! Mirrors the oracle's float op order. Where the oracle iterates Python
//! `set`s (hash order) this port iterates in first-occurrence order; the
//! affected functions return order-independent result sets (see the parity
//! test docstring).

use dxf_math::bbox::BBox;
use dxf_math::construct3d::distance_point_line_3d;
use dxf_math::Vec3;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

pub const GAP_TOL: f64 = 1e-9;
pub const ABS_TOL: f64 = 1e-9;
pub const TIMEOUT: f64 = 60.0;
const MAX_NODE_SIZE: usize = 5;

/// Python exception type the oracle would raise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmError {
    Type,
    Value,
    Index,
    ZeroDivision,
    Timeout,
}

impl EmError {
    pub fn name(self) -> &'static str {
        match self {
            EmError::Type => "TypeError",
            EmError::Value => "ValueError",
            EmError::Index => "IndexError",
            EmError::ZeroDivision => "ZeroDivisionError",
            EmError::Timeout => "TimeoutError",
        }
    }
}

/// `Vec3(seq)`: 2 or 3 components, anything else is a TypeError.
pub fn vec3_from_seq(seq: &[f64]) -> Result<Vec3, EmError> {
    Vec3::from_seq(seq).map_err(|_| EmError::Type)
}

// ---------------------------------------------------------------------------
// Edge
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum Payload {
    None,
    Str(String),
    Wrapper(Rc<Vec<Edge>>),
}

#[derive(Debug, Clone)]
pub struct Edge {
    pub id: usize,
    pub start: Vec3,
    pub end: Vec3,
    pub is_reverse: bool,
    pub length: f64,
    pub payload: Payload,
}

impl Edge {
    pub fn reversed(&self) -> Edge {
        Edge {
            id: self.id,
            start: self.end,
            end: self.start,
            is_reverse: !self.is_reverse,
            length: self.length,
            payload: self.payload.clone(),
        }
    }

    pub fn repr(&self) -> String {
        let content = match &self.payload {
            Payload::None => self.id.to_string(),
            Payload::Str(s) => s.clone(),
            Payload::Wrapper(w) => {
                let inner: Vec<String> = w.iter().map(|e| e.repr()).collect();
                format!("[{}]", inner.join(","))
            }
        };
        format!("Edge({content})")
    }
}

static EDGE_ID: AtomicUsize = AtomicUsize::new(0);

pub fn make_edge(start: Vec3, end: Vec3, length: f64, payload: Payload) -> Edge {
    let length = if length < 0.0 { start.distance(end) } else { length };
    Edge {
        id: EDGE_ID.fetch_add(1, Ordering::SeqCst) + 1,
        start,
        end,
        is_reverse: false,
        length,
        payload,
    }
}

pub fn isclose(a: Vec3, b: Vec3, gap_tol: f64) -> bool {
    a.distance(b) <= gap_tol
}

// ---------------------------------------------------------------------------
// spatial index (copy of dxf_math::rtree with an edge-index payload per point)
// ---------------------------------------------------------------------------

type Pt = (Vec3, usize);

fn arr(p: Vec3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn bbox_of(points: &[Pt]) -> BBox {
    let v: Vec<[f64; 3]> = points.iter().map(|p| arr(p.0)).collect();
    BBox::new(3, &v)
}

fn cython_lt(a: Vec3, b: Vec3) -> bool {
    if a.x == b.x {
        a.y < b.y
    } else {
        a.x < b.x
    }
}

#[derive(Clone)]
enum TNode {
    Leaf { pts: Vec<Pt>, bbox: BBox },
    Inner { children: Vec<TNode>, bbox: BBox },
}

impl TNode {
    fn bbox(&self) -> &BBox {
        match self {
            TNode::Leaf { bbox, .. } | TNode::Inner { bbox, .. } => bbox,
        }
    }

    fn make(points: Vec<Pt>, max_size: usize) -> TNode {
        if points.len() > max_size {
            let children = Self::box_split(points, max_size);
            let mut bbox = BBox::empty(3);
            for c in &children {
                let b = c.bbox();
                bbox.extend(&[b.min, b.max]);
            }
            TNode::Inner { children, bbox }
        } else {
            TNode::Leaf { bbox: bbox_of(&points), pts: points }
        }
    }

    fn box_split(mut points: Vec<Pt>, max_size: usize) -> Vec<TNode> {
        let s = bbox_of(&points).size();
        let mut dim = 0usize;
        if s[1] > s[dim] {
            dim = 1;
        }
        if s[2] > s[dim] {
            dim = 2;
        }
        match dim {
            0 => points.sort_by(|a, b| a.0.x.partial_cmp(&b.0.x).unwrap()),
            1 => points.sort_by(|a, b| a.0.y.partial_cmp(&b.0.y).unwrap()),
            _ => points.sort_by(|a, b| a.0.z.partial_cmp(&b.0.z).unwrap()),
        }
        let n = points.len();
        let k = (n + max_size - 1) / max_size;
        points.chunks(k).map(|c| TNode::make(c.to_vec(), max_size)).collect()
    }

    fn collect(&self, out: &mut Vec<Pt>) {
        match self {
            TNode::Leaf { pts, .. } => out.extend_from_slice(pts),
            TNode::Inner { children, .. } => {
                for c in children {
                    c.collect(out);
                }
            }
        }
    }

    fn nearest(&self, target: Vec3, nn: &mut Option<Pt>, nn_dist: &mut f64) -> Result<(), EmError> {
        match self {
            TNode::Leaf { pts, .. } => {
                // oracle: `min((distance, p))` per leaf (ties by `Vec3.__lt__`),
                // then a strict `distance < nn_dist` across leaves
                let mut local: Option<(f64, Pt)> = None;
                for p in pts {
                    let d = target.distance(p.0);
                    let replace = match local {
                        None => true,
                        Some((bd, q)) => d < bd || (d == bd && cython_lt(p.0, q.0)),
                    };
                    if replace {
                        local = Some((d, *p));
                    }
                }
                if let Some((d, p)) = local {
                    if d < *nn_dist {
                        *nn = Some(p);
                        *nn_dist = d;
                    }
                }
            }
            TNode::Inner { children, .. } => {
                let mut best = 0usize;
                let mut best_d = f64::INFINITY;
                for (k, c) in children.iter().enumerate() {
                    let b = c.bbox();
                    let ctr = Vec3::from_xyz(b.min[0], b.min[1], b.min[2])
                        .lerp(Vec3::from_xyz(b.max[0], b.max[1], b.max[2]), 0.5);
                    let d = target.distance(ctr);
                    if d < best_d {
                        best_d = d;
                        best = k;
                    }
                }
                children[best].nearest(target, nn, nn_dist)?;
                for (k, c) in children.iter().enumerate() {
                    if k == best {
                        continue;
                    }
                    let mut grown = *c.bbox();
                    grown.grow(*nn_dist).expect("grow");
                    if grown.inside(arr(target)).map_err(|_| EmError::Value)? {
                        c.nearest(target, nn, nn_dist)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn sphere_hit(center: Vec3, radius: f64, b: &BBox) -> bool {
        let extmin = b.min;
        let extmax = b.max;
        if center.x < extmin[0] - radius || center.x > extmax[0] + radius {
            return false;
        }
        if center.y < extmin[1] - radius || center.y > extmax[1] + radius {
            return false;
        }
        if center.z < extmin[2] - radius || center.z > extmax[2] + radius {
            return false;
        }
        true
    }

    fn in_sphere(&self, center: Vec3, radius: f64, out: &mut Vec<Pt>) {
        match self {
            TNode::Leaf { pts, .. } => {
                for p in pts {
                    if center.distance(p.0) <= radius {
                        out.push(*p);
                    }
                }
            }
            TNode::Inner { children, .. } => {
                for c in children {
                    if Self::sphere_hit(center, radius, c.bbox()) {
                        c.in_sphere(center, radius, out);
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct Tree {
    root: TNode,
}

impl Tree {
    /// RTree cannot be empty (ValueError in the oracle).
    fn new(points: Vec<Pt>) -> Result<Tree, EmError> {
        if points.is_empty() {
            return Err(EmError::Value);
        }
        for (p, _) in &points {
            if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
                return Err(EmError::Value);
            }
        }
        Ok(Tree { root: TNode::make(points, MAX_NODE_SIZE) })
    }

    fn points(&self) -> Vec<Pt> {
        let mut out = vec![];
        self.root.collect(&mut out);
        out
    }

    fn in_sphere(&self, center: Vec3, radius: f64) -> Result<Vec<Pt>, EmError> {
        if !center.x.is_finite() || !center.y.is_finite() || !center.z.is_finite() {
            return Err(EmError::Value);
        }
        if !radius.is_finite() || radius < 0.0 {
            return Err(EmError::Value);
        }
        let mut out = vec![];
        self.root.in_sphere(center, radius, &mut out);
        Ok(out)
    }

    fn nearest(&self, target: Vec3) -> Option<Pt> {
        if !target.x.is_finite() || !target.y.is_finite() || !target.z.is_finite() {
            return None;
        }
        let mut nn = None;
        let mut d = f64::INFINITY;
        let _ = self.root.nearest(target, &mut nn, &mut d);
        nn
    }
}

/// `filter_close_vertices` over the points of a tree (set order of the oracle
/// is not reproducible; the first-occurrence order is used instead).
pub fn filter_close_vertices(points: &[Vec3], gap_tol: f64) -> Result<Vec<Vec3>, EmError> {
    let tree = Tree::new(points.iter().map(|p| (*p, 0usize)).collect())?;
    filter_tree(&tree, gap_tol)
}

fn filter_tree(tree: &Tree, gap_tol: f64) -> Result<Vec<Vec3>, EmError> {
    let mut todo: Vec<Vec3> = vec![];
    for (p, _) in tree.points() {
        if !todo.contains(&p) {
            todo.push(p);
        }
    }
    let first = todo.pop().expect("non-empty");
    let mut merged: Vec<Vec3> = vec![first];
    for vertex in &todo {
        for (cand, _) in tree.in_sphere(*vertex, gap_tol)? {
            if merged.contains(&cand) {
                continue;
            }
            if !merged.iter().any(|v| isclose(cand, *v, gap_tol)) {
                merged.push(cand);
            }
        }
    }
    Ok(merged)
}

// ---------------------------------------------------------------------------
// Deposit
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct Deposit {
    pub gap_tol: f64,
    edges: Vec<Edge>,
    tree: Tree,
}

impl Deposit {
    pub fn new(edges: Vec<Edge>, gap_tol: f64) -> Result<Deposit, EmError> {
        let mut pts: Vec<Pt> = Vec::with_capacity(edges.len() * 2);
        for (i, e) in edges.iter().enumerate() {
            pts.push((e.start, i));
            pts.push((e.end, i));
        }
        let tree = Tree::new(pts)?;
        Ok(Deposit { gap_tol, edges, tree })
    }

    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    fn vertices_in_sphere(&self, center: Vec3, radius: f64) -> Result<Vec<Pt>, EmError> {
        self.tree.in_sphere(center, radius)
    }

    /// `Counter[degree] = count`; ZeroDivisionError when a vertex has degree 0
    /// (negative gap_tol).
    pub fn degree_counter(&self) -> Result<BTreeMap<usize, usize>, EmError> {
        let mut counter: BTreeMap<usize, usize> = BTreeMap::new();
        for e in &self.edges {
            for v in [e.start, e.end] {
                *counter.entry(self.vertices_in_sphere(v, self.gap_tol)?.len()).or_insert(0) += 1;
            }
        }
        let mut out = BTreeMap::new();
        for (k, v) in counter {
            if k == 0 {
                return Err(EmError::ZeroDivision);
            }
            out.insert(k, v / k);
        }
        Ok(out)
    }

    pub fn max_degree(&self) -> Result<usize, EmError> {
        let c = self.degree_counter()?;
        c.keys().max().copied().ok_or(EmError::Value)
    }

    pub fn degree(&self, vertex: Vec3) -> Result<usize, EmError> {
        Ok(self.vertices_in_sphere(vertex, self.gap_tol)?.len())
    }

    pub fn unique_vertices(&self) -> Result<Vec<Vec3>, EmError> {
        filter_tree(&self.tree, self.gap_tol)
    }

    /// Edges in rtree result order; `radius < 0` selects `gap_tol`.
    pub fn edges_linked_to(&self, vertex: Vec3, radius: f64) -> Result<Vec<&Edge>, EmError> {
        let radius = if radius < 0.0 { self.gap_tol } else { radius };
        Ok(self.vertices_in_sphere(vertex, radius)?
            .into_iter()
            .map(|(_, i)| &self.edges[i])
            .collect())
    }

    pub fn find_nearest_edge(&self, vertex: Vec3) -> Result<Option<&Edge>, EmError> {
        if !vertex.x.is_finite() || !vertex.y.is_finite() || !vertex.z.is_finite() {
            return Err(EmError::Value);
        }
        if self.edges.is_empty() {
            return Ok(None);
        }
        let Some(nearest) = self.tree.nearest(vertex) else {
            return Ok(None);
        };
        let nearest = nearest.0;
        let edges = self.edges_linked_to(nearest, -1.0)?;
        let mut best: Option<(&Edge, f64)> = None;
        for e in edges {
            let d = match distance_point_line_3d(vertex, e.start, e.end) {
                Ok(d) => d,
                Err(dxf_math::construct2d::MathError::ZeroDivision) => e.start.distance(vertex),
                Err(_) => return Err(EmError::Value),
            };
            if best.map_or(true, |(_, bd)| d < bd) {
                best = Some((e, d));
            }
        }
        Ok(best.map(|(e, _)| e))
    }

    /// Ids of the network containing `edge`; empty for a solitary edge.
    pub fn find_network(&self, edge: &Edge) -> Result<HashSet<usize>, EmError> {
        let mut todo: Vec<Edge> = vec![edge.clone()];
        let mut network: HashSet<usize> = HashSet::from([edge.id]);
        while let Some(e) = todo.pop() {
            for v in [e.start, e.end] {
                let mut fresh: Vec<&Edge> = vec![];
                let mut seen: HashSet<usize> = HashSet::new();
                for l in self.edges_linked_to(v, -1.0)? {
                    if !network.contains(&l.id) && seen.insert(l.id) {
                        fresh.push(l);
                    }
                }
                for l in fresh {
                    network.insert(l.id);
                    todo.push(l.clone());
                }
            }
        }
        if network.len() > 1 {
            Ok(network)
        } else {
            Ok(HashSet::new())
        }
    }

    pub fn find_all_networks(&self) -> Result<Vec<HashSet<usize>>, EmError> {
        let mut edges: Vec<&Edge> = unique_by_id(&self.edges);
        let mut networks: Vec<HashSet<usize>> = vec![];
        while !edges.is_empty() {
            let edge = edges.remove(0);
            let network = self.find_network(edge)?;
            if !network.is_empty() {
                edges.retain(|e| !network.contains(&e.id));
                networks.push(network);
            }
        }
        networks.sort_by_key(|n| n.len());
        Ok(networks)
    }

    pub fn find_leafs(&self) -> Result<Vec<&Edge>, EmError> {
        let mut out = vec![];
        for e in &self.edges {
            if self.edges_linked_to(e.start, -1.0)?.len() == 1
                || self.edges_linked_to(e.end, -1.0)?.len() == 1
            {
                out.push(e);
            }
        }
        Ok(out)
    }
}

fn unique_by_id(edges: &[Edge]) -> Vec<&Edge> {
    let mut seen = HashSet::new();
    edges.iter().filter(|e| seen.insert(e.id)).collect()
}

// ---------------------------------------------------------------------------
// chain helpers
// ---------------------------------------------------------------------------

pub fn is_forward_connected(a: &Edge, b: &Edge, gap_tol: f64) -> bool {
    isclose(a.end, b.start, gap_tol)
}

pub fn is_chain(edges: &[Edge], gap_tol: f64) -> bool {
    edges.windows(2).all(|w| is_forward_connected(&w[0], &w[1], gap_tol))
}

/// IndexError for an empty sequence (`edges[-1]`).
pub fn is_loop(edges: &[Edge], gap_tol: f64) -> Result<bool, EmError> {
    if !is_chain(edges, gap_tol) {
        return Ok(false);
    }
    match (edges.first(), edges.last()) {
        (Some(f), Some(l)) => Ok(isclose(l.end, f.start, gap_tol)),
        _ => Err(EmError::Index),
    }
}

fn is_loop_fast(edges: &[Edge], gap_tol: f64) -> bool {
    isclose(edges[edges.len() - 1].end, edges[0].start, gap_tol)
}

/// CPython 3.12 `sum()` of floats (Neumaier compensated).
pub fn length(edges: &[Edge]) -> f64 {
    let mut f = 0.0f64;
    let mut c = 0.0f64;
    for e in edges {
        let x = e.length;
        let t = f + x;
        if f.abs() >= x.abs() {
            c += (f - t) + x;
        } else {
            c += (x - t) + f;
        }
        f = t;
    }
    if c != 0.0 && c.is_finite() {
        f += c;
    }
    f
}

fn sorted_by_length(chains: &[Vec<Edge>]) -> Vec<usize> {
    let keys: Vec<f64> = chains.iter().map(|c| length(c)).collect();
    let mut idx: Vec<usize> = (0..chains.len()).collect();
    idx.sort_by(|a, b| keys[*a].partial_cmp(&keys[*b]).unwrap_or(std::cmp::Ordering::Equal));
    idx
}

pub fn shortest_chain(chains: &[Vec<Edge>]) -> Vec<Edge> {
    sorted_by_length(chains).first().map_or(vec![], |i| chains[*i].clone())
}

pub fn longest_chain(chains: &[Vec<Edge>]) -> Vec<Edge> {
    sorted_by_length(chains).last().map_or(vec![], |i| chains[*i].clone())
}

pub fn reverse_chain(chain: &[Edge]) -> Vec<Edge> {
    chain.iter().rev().map(|e| e.reversed()).collect()
}

pub fn find_sequential_chain(edges: &[Edge], gap_tol: f64) -> Vec<Edge> {
    if edges.len() < 2 {
        return edges.to_vec();
    }
    let mut chain = vec![edges[0].clone()];
    for edge in &edges[1..] {
        let last = chain.last().unwrap();
        if is_forward_connected(last, edge, gap_tol) {
            chain.push(edge.clone());
            continue;
        }
        let rev = edge.reversed();
        if is_forward_connected(last, &rev, gap_tol) {
            chain.push(rev);
            continue;
        }
        break;
    }
    chain
}

pub fn find_all_sequential_chains(edges: &[Edge], gap_tol: f64) -> Vec<Vec<Edge>> {
    let mut rest = edges;
    let mut out = vec![];
    while !rest.is_empty() {
        let chain = find_sequential_chain(rest, gap_tol);
        rest = &rest[chain.len()..];
        out.push(chain);
    }
    out
}

pub fn unique_chains(chains: &[Vec<Edge>]) -> Vec<Vec<Edge>> {
    let mut seen: HashSet<Vec<usize>> = HashSet::new();
    let mut out = vec![];
    for c in chains {
        let mut key: Vec<usize> = c.iter().map(|e| e.id).collect();
        key.sort_unstable();
        key.dedup();
        if seen.insert(key) {
            out.push(c.clone());
        }
    }
    out
}

pub fn subtract_edges(base: &[Edge], edges: &[Edge]) -> Vec<Edge> {
    let ids: HashSet<usize> = edges.iter().map(|e| e.id).collect();
    base.iter().filter(|e| !ids.contains(&e.id)).cloned().collect()
}

/// Rotated to start with the smallest id; ValueError for an empty chain.
pub fn loop_key(edges: &[Edge], reverse: bool) -> Result<Vec<usize>, EmError> {
    let mut ids: Vec<usize> = if reverse {
        edges.iter().rev().map(|e| e.id).collect()
    } else {
        edges.iter().map(|e| e.id).collect()
    };
    let min = *ids.iter().min().ok_or(EmError::Value)?;
    let index = ids.iter().position(|i| *i == min).unwrap();
    ids.rotate_left(index);
    Ok(ids)
}

fn chain_key(edges: &[Edge], reverse: bool) -> Vec<usize> {
    if reverse {
        edges.iter().rev().map(|e| e.id).collect()
    } else {
        edges.iter().map(|e| e.id).collect()
    }
}

// ---------------------------------------------------------------------------
// simple chains
// ---------------------------------------------------------------------------

fn simple_forward_chain(dep: &Deposit, edge: &Edge) -> Result<Vec<Edge>, EmError> {
    let gap = dep.gap_tol;
    let mut chain = vec![edge.clone()];
    loop {
        let last = chain.last().unwrap().clone();
        let linked = dep.edges_linked_to(last.end, gap)?;
        if linked.len() != 2 {
            return Ok(chain);
        }
        let next = if linked[0].id == last.id { linked[1] } else { linked[0] };
        if isclose(last.end, next.start, gap) {
            chain.push(next.clone());
        } else {
            chain.push(next.reversed());
        }
        if is_loop_fast(&chain, gap) {
            return Ok(chain);
        }
    }
}

pub fn find_simple_chain(dep: &Deposit, start: &Edge) -> Result<Vec<Edge>, EmError> {
    let forward = simple_forward_chain(dep, start)?;
    if is_loop_fast(&forward, dep.gap_tol) {
        return Ok(forward);
    }
    let mut backwards = simple_forward_chain(dep, &start.reversed())?;
    if backwards.len() == 1 {
        return Ok(forward);
    }
    backwards.reverse();
    backwards.pop();
    let mut out: Vec<Edge> = backwards.iter().map(|e| e.reversed()).collect();
    out.extend(forward);
    Ok(out)
}

pub fn find_all_simple_chains(dep: &Deposit) -> Result<Vec<Vec<Edge>>, EmError> {
    let mut edges: Vec<Edge> = unique_by_id(dep.edges()).into_iter().cloned().collect();
    let mut out = vec![];
    while !edges.is_empty() {
        let first = edges.remove(0);
        let chain = find_simple_chain(dep, &first)?;
        let ids: HashSet<usize> = chain.iter().map(|e| e.id).collect();
        edges.retain(|e| !ids.contains(&e.id));
        out.push(chain);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// wrapping
// ---------------------------------------------------------------------------

pub fn is_wrapped_chain(edge: &Edge) -> bool {
    matches!(edge.payload, Payload::Wrapper(_))
}

fn wrap_unchecked(edges: &[Edge]) -> Edge {
    make_edge(
        edges[0].start,
        edges[edges.len() - 1].end,
        length(edges),
        Payload::Wrapper(Rc::new(edges.to_vec())),
    )
}

/// ValueError: less than two edges; not a chain; closed loop.
pub fn wrap_simple_chain(chain: &[Edge], gap_tol: f64) -> Result<Edge, EmError> {
    if chain.len() < 2 || !is_chain(chain, gap_tol) || is_loop_fast(chain, gap_tol) {
        return Err(EmError::Value);
    }
    Ok(wrap_unchecked(chain))
}

fn unwrap_wrapped(edge: &Edge) -> Vec<Edge> {
    let Payload::Wrapper(w) = &edge.payload else { unreachable!() };
    if edge.is_reverse {
        w.iter().rev().map(|e| e.reversed()).collect()
    } else {
        w.to_vec()
    }
}

pub fn unwrap_simple_chain(edge: &Edge) -> Vec<Edge> {
    if is_wrapped_chain(edge) {
        unwrap_wrapped(edge)
    } else {
        vec![edge.clone()]
    }
}

pub fn flatten_edge(edge: &Edge, out: &mut Vec<Edge>) {
    if is_wrapped_chain(edge) {
        for e in unwrap_wrapped(edge) {
            flatten_edge(&e, out);
        }
    } else {
        out.push(edge.clone());
    }
}

pub fn flatten_chain(chain: &[Edge]) -> Vec<Edge> {
    let mut out = vec![];
    for e in chain {
        flatten_edge(e, &mut out);
    }
    out
}

// ---------------------------------------------------------------------------
// loop finder
// ---------------------------------------------------------------------------

struct Watchdog {
    timeout: f64,
    start: Instant,
}

impl Watchdog {
    fn new(timeout: f64) -> Watchdog {
        Watchdog { timeout, start: Instant::now() }
    }

    fn has_timed_out(&self) -> bool {
        self.start.elapsed().as_secs_f64() > self.timeout
    }
}

pub struct LoopFinder {
    timeout: f64,
    solutions: Vec<(Vec<usize>, Vec<Edge>)>,
}

impl LoopFinder {
    pub fn new(dep: &Deposit, timeout: f64) -> Result<LoopFinder, EmError> {
        if dep.edges().len() < 2 {
            return Err(EmError::Value);
        }
        Ok(LoopFinder { timeout, solutions: vec![] })
    }

    pub fn len(&self) -> usize {
        self.solutions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.solutions.is_empty()
    }

    pub fn solutions(&self) -> impl Iterator<Item = &Vec<Edge>> {
        self.solutions.iter().map(|(_, s)| s)
    }

    pub fn find_any_loop(&mut self, dep: &Deposit, start: Option<&Edge>) -> Result<Vec<Edge>, EmError> {
        let start = start.unwrap_or(&dep.edges()[0]).clone();
        self.search(dep, &start, true)?;
        Ok(self.solutions.first().map_or(vec![], |(_, s)| s.clone()))
    }

    pub fn search(&mut self, dep: &Deposit, start: &Edge, stop_at_first_loop: bool) -> Result<(), EmError> {
        let gap = dep.gap_tol;
        let start_point = start.start;
        let watchdog = Watchdog::new(self.timeout);
        let mut todo: Vec<Vec<Edge>> = vec![vec![start.clone()]];
        while let Some(chain) = {
            if !todo.is_empty() && watchdog.has_timed_out() {
                return Err(EmError::Timeout);
            }
            todo.pop()
        } {
            let end_point = chain[chain.len() - 1].end;
            let chain_ids: HashSet<usize> = chain.iter().map(|e| e.id).collect();
            let mut seen: HashSet<usize> = HashSet::new();
            let survivors: Vec<&Edge> = dep.edges_linked_to(end_point, gap)?
                .into_iter()
                .filter(|e| !chain_ids.contains(&e.id) && seen.insert(e.id))
                .collect();
            for edge in survivors {
                let next = if isclose(end_point, edge.start, gap) { edge.clone() } else { edge.reversed() };
                let last_point = next.end;
                if isclose(last_point, start_point, gap) {
                    let mut sol = chain.clone();
                    sol.push(next);
                    self.add_solution(sol)?;
                    if stop_at_first_loop {
                        return Ok(());
                    }
                } else if !chain.iter().any(|e| isclose(last_point, e.end, gap)) {
                    let mut c = chain.clone();
                    c.push(next);
                    todo.push(c);
                }
            }
        }
        Ok(())
    }

    fn add_solution(&mut self, loop_: Vec<Edge>) -> Result<(), EmError> {
        let key = loop_key(&loop_, false)?;
        let rkey = loop_key(&loop_, true)?;
        if self.solutions.iter().any(|(k, _)| *k == key || *k == rkey) {
            return Ok(());
        }
        self.solutions.push((key, loop_));
        Ok(())
    }
}

pub fn find_loop(dep: &Deposit, timeout: f64) -> Result<Vec<Edge>, EmError> {
    let chains = find_all_simple_chains(dep)?;
    if chains.is_empty() {
        return Ok(vec![]);
    }
    let gap = dep.gap_tol;
    let mut packed: Vec<Edge> = vec![];
    for chain in chains {
        if chain.len() > 1 {
            if is_loop_fast(&chain, gap) {
                return Ok(chain);
            }
            packed.push(wrap_unchecked(&chain));
        } else {
            packed.push(chain[0].clone());
        }
    }
    let d2 = Deposit::new(packed, gap)?;
    if d2.edges().len() < 2 {
        return Ok(vec![]);
    }
    let mut finder = LoopFinder::new(&d2, timeout)?;
    let loop_ = finder.find_any_loop(&d2, None)?;
    Ok(flatten_chain(&loop_))
}

pub fn find_all_loops(dep: &Deposit, timeout: f64) -> Result<Vec<Vec<Edge>>, EmError> {
    let chains = find_all_simple_chains(dep)?;
    if chains.is_empty() {
        return Ok(vec![]);
    }
    let gap = dep.gap_tol;
    let mut solutions: Vec<Vec<Edge>> = vec![];
    let mut packed: Vec<Edge> = vec![];
    for chain in chains {
        if chain.len() > 1 {
            if is_loop_fast(&chain, gap) {
                solutions.push(chain);
            } else {
                packed.push(wrap_unchecked(&chain));
            }
        } else {
            packed.push(chain[0].clone());
        }
    }
    if packed.is_empty() {
        return Ok(solutions);
    }
    let d2 = Deposit::new(packed, gap)?;
    if d2.edges().len() < 2 {
        return Ok(vec![]);
    }
    let mut finder = LoopFinder::new(&d2, timeout)?;
    for e in d2.edges() {
        finder.search(&d2, e, false)?;
    }
    solutions.extend(finder.solutions().cloned());
    Ok(solutions.iter().map(|c| flatten_chain(c)).collect())
}

// ---------------------------------------------------------------------------
// open chains
// ---------------------------------------------------------------------------

struct OpenChainFinder<'a> {
    dep: &'a Deposit,
    keys: HashSet<Vec<usize>>,
    solutions: Vec<Vec<Edge>>,
    watchdog: Watchdog,
}

impl<'a> OpenChainFinder<'a> {
    fn unvisited(&self, point: Vec3, chain: &[Edge]) -> Result<Vec<Edge>, EmError> {
        let ids: HashSet<usize> = chain.iter().map(|e| e.id).collect();
        let mut seen = HashSet::new();
        Ok(self.dep.edges_linked_to(point, -1.0)?
            .into_iter()
            .filter(|e| !ids.contains(&e.id) && seen.insert(e.id))
            .cloned()
            .collect())
    }

    fn search(&mut self, edge: &Edge) -> Result<(), EmError> {
        let forward = self.forward_search(edge)?;
        self.reverse_search(forward)
    }

    fn forward_search(&mut self, edge: &Edge) -> Result<Vec<Vec<Edge>>, EmError> {
        let gap = self.dep.gap_tol;
        let mut forward: Vec<Vec<Edge>> = vec![];
        let mut todo: Vec<Vec<Edge>> = vec![vec![edge.clone()]];
        while !todo.is_empty() {
            if self.watchdog.has_timed_out() {
                return Err(EmError::Timeout);
            }
            let chain = todo.pop().unwrap();
            let start_point = chain[chain.len() - 1].end;
            let backwards = self.unvisited(start_point, &chain)?;
            if backwards.is_empty() {
                forward.push(chain);
                continue;
            }
            for e in backwards {
                let e = if isclose(start_point, e.start, gap) { e } else { e.reversed() };
                let last_point = e.end;
                if !chain.iter().any(|c| isclose(last_point, c.end, gap)) {
                    let mut n = chain.clone();
                    n.push(e);
                    todo.push(n);
                }
            }
        }
        Ok(forward)
    }

    fn reverse_search(&mut self, forward: Vec<Vec<Edge>>) -> Result<(), EmError> {
        let gap = self.dep.gap_tol;
        let mut todo = forward;
        while !todo.is_empty() {
            if self.watchdog.has_timed_out() {
                return Err(EmError::Timeout);
            }
            let chain = todo.pop().unwrap();
            let start_point = chain[0].start;
            let backwards = self.unvisited(start_point, &chain)?;
            if backwards.is_empty() {
                self.add_solution(chain);
                continue;
            }
            for e in backwards {
                let e = if isclose(start_point, e.end, gap) { e } else { e.reversed() };
                let new_start = e.start;
                if !chain.iter().any(|c| isclose(new_start, c.end, gap)) {
                    let mut n = vec![e];
                    n.extend(chain.iter().cloned());
                    todo.push(n);
                }
            }
        }
        Ok(())
    }

    fn add_solution(&mut self, solution: Vec<Edge>) {
        let key = chain_key(&solution, false);
        if self.keys.contains(&key) {
            return;
        }
        self.keys.insert(key);
        let rkey = chain_key(&solution, true);
        if self.keys.contains(&rkey) {
            return;
        }
        self.keys.insert(rkey);
        self.solutions.push(solution);
    }
}

pub fn find_all_open_chains(dep: &Deposit, timeout: f64) -> Result<Vec<Vec<Edge>>, EmError> {
    let mut finder = OpenChainFinder {
        dep,
        keys: HashSet::new(),
        solutions: vec![],
        watchdog: Watchdog::new(timeout),
    };
    for edge in dep.find_leafs()? {
        finder.search(edge)?;
    }
    let mut sols = finder.solutions;
    sols.sort_by_key(|s| s.len());
    Ok(sols)
}

// ---------------------------------------------------------------------------
// coincident edges
// ---------------------------------------------------------------------------

pub fn line_checker(abs_tol: f64) -> impl Fn(&Edge, &Edge) -> bool {
    move |a: &Edge, b: &Edge| {
        let c = |p: Vec3, q: Vec3| p.isclose(q, 1e-9, abs_tol);
        (c(a.start, b.start) && c(a.end, b.end)) || (c(a.start, b.end) && c(a.end, b.start))
    }
}

pub fn filter_coincident_edges(dep: &Deposit, eq_fn: &dyn Fn(&Edge, &Edge) -> bool) -> Result<Vec<Edge>, EmError> {
    let mut edges: Vec<Edge> = unique_by_id(dep.edges()).into_iter().cloned().collect();
    let mut unique: Vec<Edge> = vec![];
    while !edges.is_empty() {
        let edge = edges.remove(0);
        let mut candidates: Vec<&Edge> = dep.edges_linked_to(edge.start, -1.0)?;
        candidates.extend(dep.edges_linked_to(edge.end, -1.0)?);
        let mut seen = HashSet::new();
        let candidates: Vec<&Edge> = candidates
            .into_iter()
            .filter(|c| c.id != edge.id && seen.insert(c.id))
            .collect();
        for c in candidates {
            if eq_fn(&edge, c) {
                edges.retain(|e| e.id != c.id);
            }
        }
        unique.push(edge);
    }
    Ok(unique)
}

// ---------------------------------------------------------------------------
// angle sort / loop by edge
// ---------------------------------------------------------------------------

const TAU: f64 = std::f64::consts::TAU;

/// Python `x % y` for floats.
fn py_mod(x: f64, y: f64) -> f64 {
    let m = x % y;
    if m != 0.0 {
        if (y < 0.0) != (m < 0.0) {
            m + y
        } else {
            m
        }
    } else {
        0.0f64.copysign(y)
    }
}

/// ValueError when an edge is not connected to the end vertex of `base`.
pub fn sort_edges_to_base(edges: &[Edge], base: &Edge, gap_tol: f64) -> Result<Vec<Edge>, EmError> {
    let (cx, cy) = (base.end.x, base.end.y);
    let base_angle = (base.start.y - cy).atan2(base.start.x - cx);
    let mut keyed: Vec<(f64, &Edge)> = vec![];
    for e in edges {
        let (sx, sy, ex, ey) = (e.start.x, e.start.y, e.end.x, e.end.y);
        let edge_angle = if (cx - sx).hypot(cy - sy) <= gap_tol {
            (ey - sy).atan2(ex - sx)
        } else if (cx - ex).hypot(cy - ey) <= gap_tol {
            (sy - ey).atan2(sx - ex)
        } else {
            return Err(EmError::Value);
        };
        keyed.push((py_mod(edge_angle - base_angle, TAU), e));
    }
    keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    Ok(keyed.into_iter().map(|(_, e)| e.clone()).collect())
}

pub fn find_loop_by_edge(dep: &Deposit, start: &Edge, clockwise: bool) -> Result<Vec<Edge>, EmError> {
    if dep.edges().len() < 2 {
        return Ok(vec![]);
    }
    let gap = dep.gap_tol;
    let mut chain = vec![start.clone()];
    let mut chain_set: HashSet<usize> = HashSet::from([start.id]);
    let start_point = start.start;
    loop {
        let last = chain.last().unwrap().clone();
        let end_point = last.end;
        let mut seen = HashSet::new();
        let survivors: Vec<Edge> = dep.edges_linked_to(end_point, gap)?.into_iter().cloned().collect::<Vec<_>>()
            .into_iter()
            .filter(|e| !chain_set.contains(&e.id) && seen.insert(e.id))
            .collect();
        let mut next = match survivors.len() {
            0 => return Ok(vec![]),
            1 => survivors[0].clone(),
            _ => {
                let sorted = sort_edges_to_base(&survivors, &last, gap)?;
                if clockwise {
                    sorted[sorted.len() - 1].clone()
                } else {
                    sorted[0].clone()
                }
            }
        };
        if !isclose(next.start, end_point, gap) {
            next = next.reversed();
        }
        chain.push(next.clone());
        if isclose(next.end, start_point, gap) {
            return Ok(chain);
        }
        chain_set.insert(next.id);
    }
}

/// Table lookup helper kept public for the runner.
pub type IdIndex = HashMap<usize, usize>;

#[cfg(test)]
mod tests {
    use super::*;

    fn e(s: (f64, f64), t: (f64, f64)) -> Edge {
        make_edge(Vec3::from_xy(s.0, s.1), Vec3::from_xy(t.0, t.1), -1.0, Payload::None)
    }

    fn square() -> Vec<Edge> {
        vec![
            e((0.0, 0.0), (1.0, 0.0)),
            e((1.0, 0.0), (1.0, 1.0)),
            e((1.0, 1.0), (0.0, 1.0)),
            e((0.0, 1.0), (0.0, 0.0)),
        ]
    }

    #[test]
    fn square_is_a_loop() {
        let s = square();
        assert!(is_loop(&s, GAP_TOL).unwrap());
        assert_eq!(length(&s), 4.0);
        assert_eq!(is_loop(&[], GAP_TOL), Err(EmError::Index));
    }

    #[test]
    fn deposit_degrees_and_loops() {
        let dep = Deposit::new(square(), GAP_TOL).unwrap();
        assert_eq!(dep.degree(Vec3::from_xy(0.0, 0.0)).unwrap(), 2);
        assert_eq!(dep.max_degree(), Ok(2));
        assert_eq!(find_all_loops(&dep, TIMEOUT).unwrap().len(), 1);
        assert_eq!(find_loop(&dep, TIMEOUT).unwrap().len(), 4);
        assert!(find_all_open_chains(&dep, TIMEOUT).unwrap().is_empty());
    }

    #[test]
    fn empty_deposit_is_value_error() {
        assert_eq!(Deposit::new(vec![], GAP_TOL).err(), Some(EmError::Value));
    }

    #[test]
    fn wrap_unwrap_roundtrip() {
        let s = square();
        let w = wrap_simple_chain(&s[..3], GAP_TOL).unwrap();
        assert_eq!(unwrap_simple_chain(&w.reversed()).len(), 3);
        assert_eq!(wrap_simple_chain(&s, GAP_TOL).err(), Some(EmError::Value));
    }

    #[test]
    fn timeout_is_reported() {
        let dep = Deposit::new(square(), GAP_TOL).unwrap();
        let mut f = LoopFinder::new(&dep, -1.0).unwrap();
        assert_eq!(f.search(&dep, &dep.edges()[0].clone(), false), Err(EmError::Timeout));
    }
}
