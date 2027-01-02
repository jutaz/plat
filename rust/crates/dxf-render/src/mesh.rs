//! Port of `ezdxf.render.mesh` (pure topology/geometry; no DXF entity rendering).
//!
//! Python's `id(face)` identities become face indices, `hash(indices)` face
//! fingerprints become the index tuple itself (collision free).

use crate::forms::{Err, INDEX_ERROR, VALUE_ERROR, ZERO_DIVISION};
use dxf_math::bbox::BBox;
use dxf_math::construct2d::{area, MathError};
use dxf_math::construct3d::{is_face_normal_pointing_outwards, is_planar_face, normal_vector_3p, safe_normal_vector};
use dxf_math::earcut::earcut_3d;
use dxf_math::ocs::Ocs;
use dxf_math::ucs::axis_rotate;
use dxf_math::{Matrix44, Vec3};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

pub const NODE_MERGING_ERROR: Err = "NodeMergingError";
pub const DEGENERATED_PATH_ERROR: Err = "DegeneratedPathError";
pub const NON_MANIFOLD_MESH_ERROR: Err = "NonManifoldMeshError";
pub const MULTIPLE_MESHES_ERROR: Err = "MultipleMeshesError";
pub const ASSERTION_ERROR: Err = "AssertionError";
const PLANE_EPSILON: f64 = 1e-9;

pub type Face = Vec<usize>;
pub type Edge = (usize, usize);

pub fn me(e: MathError) -> Err {
    match e {
        MathError::ZeroDivision => ZERO_DIVISION,
        MathError::Value => VALUE_ERROR,
        MathError::Intersection => "IntersectionError",
        MathError::Assertion => ASSERTION_ERROR,
    }
}

fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::from_xyz(x, y, z)
}

/// Mirrors `Vec3.normalize()` raising ZeroDivisionError for the null vector.
fn unit(v: Vec3) -> Result<Vec3, Err> {
    if v.magnitude() == 0.0 {
        return Err(ZERO_DIVISION);
    }
    Ok(v.normalize(1.0))
}

/// Mirrors `Vec3.sum()`: plain left fold from the null vector.
pub fn vsum(vs: &[Vec3]) -> Vec3 {
    let mut r = v3(0.0, 0.0, 0.0);
    for v in vs {
        r.x += v.x;
        r.y += v.y;
        r.z += v.z;
    }
    r
}

/// CPython `round(v, n)` (format/parse is bit-identical, see dxf-math `round6`).
fn round_n(v: f64, n: usize) -> f64 {
    format!("{:.*}", n, v).parse().unwrap_or(v)
}

pub fn round_vec(v: Vec3, n: usize) -> Vec3 {
    v3(round_n(v.x, n), round_n(v.y, n), round_n(v.z, n))
}

/// Hash key with Python float equality semantics (`-0.0 == 0.0`).
fn key_bits(v: Vec3) -> [u64; 3] {
    [(v.x + 0.0).to_bits(), (v.y + 0.0).to_bits(), (v.z + 0.0).to_bits()]
}

pub fn open_faces(faces: &[Face]) -> Vec<Face> {
    let mut out = Vec::new();
    for f in faces {
        if f.len() < 3 {
            continue;
        }
        if f[0] == f[f.len() - 1] {
            out.push(f[..f.len() - 1].to_vec());
        } else {
            out.push(f.clone());
        }
    }
    out
}

pub fn normalize_faces(faces: &[Face], close: bool) -> Vec<Face> {
    let mut out = Vec::new();
    for face in open_faces(faces) {
        let mut nf = vec![face[0]];
        for &i in &face[1..] {
            if *nf.last().unwrap() != i {
                nf.push(i);
            }
        }
        if nf.len() < 3 {
            continue;
        }
        if close {
            nf.push(nf[0]);
        }
        out.push(nf);
    }
    out
}

pub fn face_edges(face: &[usize]) -> Vec<Edge> {
    let n = face.len();
    (0..n).map(|i| (face[i], face[(i + 1) % n])).collect()
}

pub fn all_edges(faces: &[Face]) -> Vec<Edge> {
    open_faces(faces).iter().flat_map(|f| face_edges(f)).collect()
}

pub type EdgeStats = BTreeMap<Edge, (i64, i64)>;

pub fn get_edge_stats(faces: &[Face]) -> EdgeStats {
    let mut stats = EdgeStats::new();
    for (a, b) in all_edges(faces) {
        let (edge, orientation) = if a > b { ((b, a), -1) } else { ((a, b), 1) };
        let e = stats.entry(edge).or_insert((0, 0));
        e.0 += 1;
        e.1 += orientation;
    }
    stats
}

pub fn estimate_face_normals_direction(vertices: &[Vec3], faces: &[Face]) -> f64 {
    let n = vertices.len();
    if n == 0 {
        return 0.0;
    }
    let mesh_centroid = vsum(vertices).div(n as f64);
    let mut count = 0usize;
    let mut direction_sum = 0.0;
    for face in faces {
        if face.len() < 3 {
            continue;
        }
        let Some(fv) = face.iter().map(|&i| vertices.get(i).copied()).collect::<Option<Vec<_>>>() else {
            continue;
        };
        let face_centroid = vsum(&fv).div(face.len() as f64);
        let Ok(face_normal) = normal_vector_3p(fv[0], fv[1], fv[2]) else {
            continue;
        };
        let Ok(outward) = unit(face_centroid.sub(mesh_centroid)) else {
            continue;
        };
        direction_sum += face_normal.dot(outward);
        count += 1;
    }
    if count > 0 {
        direction_sum / count as f64
    } else {
        0.0
    }
}

pub fn volume6(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    a.z * (b.x * c.y - b.y * c.x) + a.y * (b.z * c.x - b.x * c.z) + a.x * (b.y * c.z - b.z * c.y)
}

pub fn area_3d(polygon: &[Vec3]) -> Result<f64, Err> {
    let n = match safe_normal_vector(polygon) {
        Ok(n) => n,
        Err(MathError::ZeroDivision) => return Ok(0.0),
        Err(e) => return Err(me(e)),
    };
    let ocs = Ocs::new(n);
    let pts: Vec<(f64, f64)> = polygon
        .iter()
        .map(|p| {
            let q = ocs.from_wcs(*p);
            (q.x, q.y)
        })
        .collect();
    Ok(area(&pts))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Plain,
    Merger,
    Average,
}

#[derive(Clone, Debug)]
pub struct MeshBuilder {
    pub vertices: Vec<Vec3>,
    pub faces: Vec<Face>,
    kind: Kind,
    precision: usize,
    ledger: HashMap<[u64; 3], (usize, usize)>,
}

impl MeshBuilder {
    pub fn new(kind: Kind, precision: usize) -> Self {
        Self { vertices: vec![], faces: vec![], kind, precision, ledger: HashMap::new() }
    }

    pub fn plain() -> Self {
        Self::new(Kind::Plain, 6)
    }

    pub fn from_parts(vertices: Vec<Vec3>, faces: Vec<Face>) -> Self {
        let mut m = Self::plain();
        m.vertices = vertices;
        m.faces = faces;
        m
    }

    /// `MeshTransformer.from_builder(other)`
    pub fn copy_plain(&self) -> Self {
        Self::from_parts(self.vertices.clone(), self.faces.clone())
    }

    pub fn bbox(&self) -> Option<(Vec3, Vec3)> {
        let pts: Vec<[f64; 3]> = self.vertices.iter().map(|v| [v.x, v.y, v.z]).collect();
        let b = BBox::new(3, &pts);
        if b.has_data() {
            Some((v3(b.min[0], b.min[1], b.min[2]), v3(b.max[0], b.max[1], b.max[2])))
        } else {
            None
        }
    }

    pub fn face_vertices_of(&self, face: &[usize]) -> Result<Vec<Vec3>, Err> {
        face.iter().map(|&i| self.vertices.get(i).copied().ok_or(INDEX_ERROR)).collect()
    }

    pub fn get_face_vertices(&self, index: usize) -> Result<Vec<Vec3>, Err> {
        let f = self.faces.get(index).ok_or(INDEX_ERROR)?;
        self.face_vertices_of(f)
    }

    fn normal_or_null(face: &[Vec3]) -> Vec3 {
        safe_normal_vector(face).unwrap_or(v3(0.0, 0.0, 0.0))
    }

    pub fn get_face_normal(&self, index: usize) -> Result<Vec3, Err> {
        Ok(Self::normal_or_null(&self.get_face_vertices(index)?))
    }

    pub fn face_normals(&self) -> Result<Vec<Vec3>, Err> {
        let mut out = vec![];
        for f in &self.faces {
            out.push(Self::normal_or_null(&self.face_vertices_of(f)?));
        }
        Ok(out)
    }

    pub fn open_faces(&self) -> Vec<Face> {
        open_faces(&self.faces)
    }

    pub fn add_face(&mut self, vertices: &[Vec3]) {
        let f = self.add_vertices(vertices);
        self.faces.push(f);
    }

    pub fn add_vertices(&mut self, vertices: &[Vec3]) -> Face {
        match self.kind {
            Kind::Plain => {
                let start = self.vertices.len();
                self.vertices.extend_from_slice(vertices);
                (start..self.vertices.len()).collect()
            }
            _ => {
                let mut indices = Vec::new();
                for &vertex in vertices {
                    if vertex.x.is_nan() || vertex.y.is_nan() || vertex.z.is_nan() {
                        // NaN never compares equal (Python isclose returns False for NaN);
                        // keep each NaN vertex distinct to preserve structure.
                        let index = self.vertices.len();
                        self.vertices.push(vertex);
                        indices.push(index);
                        continue;
                    }
                    let key = key_bits(round_vec(vertex, self.precision));
                    match self.ledger.get(&key).copied() {
                        None => {
                            let index = self.vertices.len();
                            self.vertices.push(vertex);
                            self.ledger.insert(key, (index, 1));
                            indices.push(index);
                        }
                        Some((index, count)) => {
                            if self.kind == Kind::Average {
                                let average = self.vertices[index].mul(count as f64).add(vertex);
                                let count = count + 1;
                                self.vertices[index] = average.div(count as f64);
                                self.ledger.insert(key, (index, count));
                            }
                            indices.push(index);
                        }
                    }
                }
                indices
            }
        }
    }

    pub fn index(&self, vertex: Vec3) -> Result<usize, Err> {
        let key = key_bits(round_vec(vertex, self.precision));
        self.ledger.get(&key).map(|e| e.0).ok_or(INDEX_ERROR)
    }

    pub fn add_mesh(&mut self, vertices: Option<&[Vec3]>, faces: &[Face]) -> Result<(), Err> {
        let vertices = vertices.ok_or(VALUE_ERROR)?;
        let indices = self.add_vertices(vertices);
        for fv in open_faces(faces) {
            let f = fv.iter().map(|&vi| indices.get(vi).copied().ok_or(INDEX_ERROR)).collect::<Result<Face, _>>()?;
            self.faces.push(f);
        }
        Ok(())
    }

    /// `cls.from_mesh(other)` for the merger classes.
    pub fn rebuilt(kind: Kind, precision: usize, other: &MeshBuilder) -> Result<Self, Err> {
        let mut m = Self::new(kind, precision);
        m.add_mesh(Some(&other.vertices), &other.faces)?;
        Ok(m)
    }

    pub fn faces_as_vertices(&self) -> Result<Vec<Vec<Vec3>>, Err> {
        self.faces.iter().map(|f| self.face_vertices_of(f)).collect()
    }

    pub fn tessellation(&self, max_vertex_count: usize) -> Result<Vec<Vec<Vec3>>, Err> {
        let mut out = Vec::new();
        for f in &self.faces {
            let face = self.face_vertices_of(f)?;
            if face.len() <= max_vertex_count {
                out.push(face);
            } else {
                for t in earcut_3d(&face, &[]).map_err(me)? {
                    out.push(t.to_vec());
                }
            }
        }
        Ok(out)
    }

    pub fn subdivide_ngons(&self, max_vertex_count: usize) -> Result<Vec<Vec<Vec3>>, Err> {
        let mut faces = Vec::new();
        for f in &self.faces {
            faces.push(self.face_vertices_of(f)?);
        }
        dxf_math::construct3d::subdivide_ngons(&faces, max_vertex_count as i64).map_err(me)
    }

    pub fn mesh_tessellation(&self, max_vertex_count: usize) -> Result<MeshBuilder, Err> {
        let mut m = Self::new(Kind::Merger, 6);
        for f in self.tessellation(max_vertex_count)? {
            m.add_face(&f);
        }
        Ok(m.copy_plain())
    }

    pub fn flip_normals(&mut self) {
        for f in &mut self.faces {
            f.reverse();
        }
    }

    pub fn normalize_faces(&mut self) {
        self.faces = normalize_faces(&self.faces, false);
    }

    pub fn optimize_vertices(&self, precision: usize) -> Result<MeshBuilder, Err> {
        Ok(Self::rebuilt(Kind::Merger, precision, self)?.copy_plain())
    }

    pub fn ledger_len(&self) -> usize {
        self.ledger.len()
    }

    pub fn subdivide(&self, level: i64, quads: bool) -> Result<MeshBuilder, Err> {
        let mut level = level.min(5);
        let mut mesh = self.clone();
        while level > 0 {
            mesh = subdivide_once(&mesh, quads)?;
            level -= 1;
        }
        Ok(mesh.copy_plain())
    }

    pub fn merge_coplanar_faces(&self, passes: i64) -> Result<MeshBuilder, Err> {
        let mut mesh = self.clone();
        for _ in 0..passes.max(0) {
            mesh = merge_adjacent_coplanar_faces(&mesh.vertices, &mesh.faces, 4)?;
        }
        Ok(mesh.copy_plain())
    }

    pub fn transform(&mut self, m: &Matrix44) {
        for v in &mut self.vertices {
            let t = m.transform(v.x, v.y, v.z);
            *v = v3(t[0], t[1], t[2]);
        }
    }

    pub fn translate(&mut self, t: Vec3) {
        for v in &mut self.vertices {
            *v = t.add(*v);
        }
    }

    pub fn scale(&mut self, sx: f64, sy: f64, sz: f64) {
        for v in &mut self.vertices {
            *v = v3(v.x * sx, v.y * sy, v.z * sz);
        }
    }

    pub fn scale_uniform(&mut self, s: f64) {
        for v in &mut self.vertices {
            *v = v.mul(s);
        }
    }

    pub fn rotate_x(&mut self, angle: f64) {
        let (c, s) = (angle.cos(), angle.sin());
        self.transform(&Matrix44::from_rows([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, c, s, 0.0],
            [0.0, -s, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]));
    }

    pub fn rotate_y(&mut self, angle: f64) {
        let (c, s) = (angle.cos(), angle.sin());
        self.transform(&Matrix44::from_rows([
            [c, 0.0, -s, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [s, 0.0, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]));
    }

    pub fn rotate_z(&mut self, angle: f64) {
        self.transform(&Matrix44::z_rotate(angle));
    }

    pub fn rotate_axis(&mut self, axis: Vec3, angle: f64) -> Result<(), Err> {
        let m = axis_rotate(axis, angle).map_err(|e| e.name())?;
        self.transform(&m);
        Ok(())
    }
}

/// Delegates to the canonical `dxf_math::construct3d::subdivide_face`.
pub fn subdivide_face(face: &[Vec3], quads: bool) -> Result<Vec<Vec<Vec3>>, Err> {
    dxf_math::construct3d::subdivide_face(face, quads).map_err(me)
}

fn subdivide_once(mesh: &MeshBuilder, quads: bool) -> Result<MeshBuilder, Err> {
    let mut new_mesh = MeshBuilder::new(Kind::Merger, 6);
    for vertices in mesh.faces_as_vertices()? {
        if vertices.len() < 3 {
            continue;
        }
        for f in subdivide_face(&vertices, quads)? {
            new_mesh.add_face(&f);
        }
    }
    Ok(new_mesh)
}

// --- Diagnose ---------------------------------------------------------------

pub fn edge_balance_broken(stats: &EdgeStats) -> bool {
    stats.values().any(|e| e.1 != 0)
}

pub fn is_manifold(stats: &EdgeStats) -> bool {
    stats.values().all(|e| e.0 < 3)
}

pub fn is_closed_surface(stats: &EdgeStats) -> bool {
    stats.values().all(|e| e.0 == 2)
}

pub fn has_non_planar_faces(m: &MeshBuilder) -> Result<bool, Err> {
    for f in &m.faces {
        let fv = m.face_vertices_of(f)?;
        if !is_planar_face(&fv, 1e-9).map_err(me)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn volume(m: &MeshBuilder) -> Result<f64, Err> {
    if !is_closed_surface(&get_edge_stats(&m.faces)) {
        return Ok(0.0);
    }
    let mut volume = 0.0;
    for face in m.tessellation(3)? {
        if face.len() < 3 {
            return Err(INDEX_ERROR);
        }
        volume += volume6(face[0], face[1], face[2]);
    }
    Ok(volume / 6.0)
}

pub fn surface_area(m: &MeshBuilder) -> Result<f64, Err> {
    let mut total = 0.0;
    for face in m.open_faces() {
        let polygon = m.face_vertices_of(&face)?;
        total += area_3d(&polygon)?;
    }
    Ok(total)
}

pub fn centroid(m: &MeshBuilder) -> Vec3 {
    if m.vertices.is_empty() {
        v3(0.0, 0.0, 0.0)
    } else {
        vsum(&m.vertices).div(m.vertices.len() as f64)
    }
}

// --- coplanar merge ---------------------------------------------------------

fn face_orientation(vertices: &[Vec3], indices: &[usize], precision: usize) -> Result<Vec3, Err> {
    let vs = indices.iter().map(|&i| vertices.get(i).copied().ok_or(INDEX_ERROR)).collect::<Result<Vec<_>, _>>()?;
    if vs.len() < 2 {
        return Err(VALUE_ERROR);
    }
    for v2 in &vs[2..] {
        match normal_vector_3p(vs[0], vs[1], *v2) {
            Ok(n) => return Ok(round_vec(n, precision)),
            Err(MathError::ZeroDivision) => continue,
            Err(e) => return Err(me(e)),
        }
    }
    Ok(v3(0.0, 0.0, 0.0))
}

pub fn merge_adjacent_coplanar_faces(vertices: &[Vec3], faces: &[Face], precision: usize) -> Result<MeshBuilder, Err> {
    let mut ext: Vec<(Face, [u64; 3])> = Vec::new();
    let mut oriented: HashMap<[u64; 3], Vec<usize>> = HashMap::new();
    for face in faces {
        if face.len() < 3 {
            return Err(VALUE_ERROR);
        }
        let key = key_bits(face_orientation(vertices, face, precision)?);
        oriented.entry(key).or_default().push(ext.len());
        ext.push((face.clone(), key));
    }

    let mut mesh = MeshBuilder::new(Kind::Merger, 6);
    let mut done: HashSet<Face> = HashSet::new();
    for xi in 0..ext.len() {
        if done.contains(&ext[xi].0) {
            continue;
        }
        done.insert(ext[xi].0.clone());
        let mut face = ext[xi].0.clone();
        let mut face_set: HashSet<usize> = face.iter().copied().collect();
        for &pi in &oriented[&ext[xi].1] {
            let pf = &ext[pi].0;
            if done.contains(pf) {
                continue;
            }
            let pset: HashSet<usize> = pf.iter().copied().collect();
            let common = face_set.intersection(&pset).count();
            if common > 1 {
                if common == pf.len() {
                    face = merge_full_patch(&face, pf);
                } else {
                    match merge_connected_paths(&face, pf) {
                        Ok(f) => face = f,
                        Err(e) if e == NODE_MERGING_ERROR || e == DEGENERATED_PATH_ERROR => continue,
                        Err(e) => return Err(e),
                    }
                }
                done.insert(pf.clone());
                face_set = face.iter().copied().collect();
            }
        }
        let pts = face.iter().map(|&i| vertices.get(i).copied().ok_or(INDEX_ERROR)).collect::<Result<Vec<_>, _>>()?;
        let v0 = remove_colinear_face_vertices(&pts)?;
        mesh.add_face(&v0);
    }
    Ok(mesh)
}

fn get_direction(v1: Vec3, v2: Vec3) -> Result<Vec3, Err> {
    unit(v2.sub(v1))
}

fn close(a: Vec3, b: Vec3) -> bool {
    a.isclose(b, 1e-9, 1e-12)
}

pub fn remove_colinear_face_vertices(vertices: &[Vec3]) -> Result<Vec<Vec3>, Err> {
    if vertices.len() < 3 {
        return Ok(vertices.to_vec());
    }
    let mut vs = vec![vertices[0]];
    for v in &vertices[1..] {
        if !close(*v, *vs.last().unwrap()) {
            vs.push(*v);
        }
    }
    if vs.len() < 3 {
        if vs.len() == 1 {
            vs.push(vs[0]);
        }
        return Ok(vs);
    }

    let mut out = Vec::new();
    let mut start = vs[0];
    let mut prev_vertex = v3(0.0, 0.0, 0.0);
    let mut current_direction: Option<Vec3> = None;
    let mut start_index = 0usize;
    out.push(start);
    while current_direction.is_none() {
        start_index += 1;
        match vertices.get(start_index) {
            None => {
                out.push(prev_vertex);
                return Ok(out);
            }
            Some(v) => prev_vertex = *v,
        }
        current_direction = Some(get_direction(start, prev_vertex)?);
    }
    let mut cur = current_direction.unwrap();

    let mut yielded_anything = false;
    vs.push(start);
    for vertex in vs[start_index..].to_vec() {
        match get_direction(start, vertex) {
            Ok(d) => {
                if close(d, cur) {
                    prev_vertex = vertex;
                    continue;
                }
            }
            Err(_) => continue,
        }
        out.push(prev_vertex);
        yielded_anything = true;
        start = prev_vertex;
        cur = get_direction(start, vertex)?;
        prev_vertex = vertex;
    }
    if !yielded_anything {
        out.push(vs[vs.len() - 2]);
    }
    Ok(out)
}

pub fn merge_connected_paths(p1: &[usize], p2: &[usize]) -> Result<Vec<usize>, Err> {
    fn build(p: &[usize]) -> Result<HashMap<usize, usize>, Err> {
        let (first, last) = (p.first().ok_or(INDEX_ERROR)?, p.last().ok_or(INDEX_ERROR)?);
        let mut nodes: HashMap<usize, usize> = p.iter().copied().zip(p.iter().skip(1).copied()).collect();
        nodes.insert(*last, *first);
        Ok(nodes)
    }
    let mut current = build(p1)?;
    let mut other = build(p2)?;
    let mut node = p1[0];
    let finish = p1[0];
    let mut path = vec![node];
    loop {
        let next = *current.get(&node).ok_or(NODE_MERGING_ERROR)?;
        if other.contains_key(&next) {
            std::mem::swap(&mut current, &mut other);
        }
        if next == finish {
            break;
        }
        node = next;
        if path.contains(&node) {
            return Err(NODE_MERGING_ERROR);
        }
        path.push(node);
    }
    if path.len() < 3 {
        return Err(DEGENERATED_PATH_ERROR);
    }
    Ok(path)
}

pub fn merge_full_patch(path: &[usize], patch: &[usize]) -> Vec<usize> {
    let count = path.len();
    let mut out = Vec::new();
    for (pos, &node) in path.iter().enumerate() {
        let prev = path[(pos + count - 1) % count];
        let succ = path[(pos + 1) % count];
        if patch.contains(&prev) && patch.contains(&succ) {
            continue;
        }
        out.push(node);
    }
    out
}

// --- separate meshes ----------------------------------------------------------

/// Returns the faces grouped by shared edges: faces are in the same group when
/// they are connected directly or through other faces. Groups are ordered by
/// the minimum original face index and faces inside each group keep ascending
/// original index order. (internal API, mirrors upstream `group_connected_faces`)
pub fn group_connected_faces(faces: &[Face]) -> Vec<Vec<Face>> {
    let edges_by_face: Vec<Vec<Edge>> = faces
        .iter()
        .map(|face| {
            face_edges(face)
                .into_iter()
                .map(|(a, b)| if a <= b { (a, b) } else { (b, a) })
                .collect()
        })
        .collect();
    let mut linked_faces: HashMap<Edge, Vec<usize>> = HashMap::new();
    for (index, edges) in edges_by_face.iter().enumerate() {
        for &edge in edges {
            linked_faces.entry(edge).or_default().push(index);
        }
    }
    let mut groups: Vec<Vec<Face>> = Vec::new();
    let mut done = vec![false; faces.len()];
    for start in 0..faces.len() {
        if done[start] {
            continue;
        }
        done[start] = true;
        let mut group = vec![start];
        let mut cursor = 0;
        while cursor < group.len() {
            let index = group[cursor];
            for &edge in &edges_by_face[index] {
                if let Some(linked) = linked_faces.remove(&edge) {
                    for other in linked {
                        if !done[other] {
                            done[other] = true;
                            group.push(other);
                        }
                    }
                }
            }
            cursor += 1;
        }
        group.sort_unstable();
        groups.push(group.into_iter().map(|index| faces[index].clone()).collect());
    }
    groups
}

pub fn separate_meshes(m: &MeshBuilder) -> Result<Vec<MeshBuilder>, Err> {
    let groups = group_connected_faces(&open_faces(&m.faces));
    if groups.len() <= 1 {
        return Ok(vec![m.copy_plain()]);
    }
    let mut out = Vec::new();
    for group in &groups {
        let mut mesh = MeshBuilder::new(Kind::Merger, 6);
        for face in group {
            let mut face_vertices = Vec::with_capacity(face.len());
            for &index in face {
                face_vertices.push(m.vertices.get(index).copied().ok_or(INDEX_ERROR)?);
            }
            mesh.add_face(&face_vertices);
        }
        out.push(mesh.copy_plain());
    }
    Ok(out)
}

// --- orientation ----------------------------------------------------------------

pub fn have_away_pointing_normals(f0: &[Vec3], f1: &[Vec3]) -> Result<bool, Err> {
    if f0.len() < 3 || f1.len() < 3 {
        return Err(INDEX_ERROR);
    }
    let c0 = vsum(f0).div(f0.len() as f64);
    let c1 = vsum(f1).div(f1.len() as f64);
    let n0 = normal_vector_3p(f0[0], f0[1], f0[2]).map_err(me)?.mul(0.5);
    let n1 = normal_vector_3p(f1[0], f1[1], f1[2]).map_err(me)?.mul(0.5);
    let e0 = c0.add(n0);
    let e1 = c1.add(n1);
    Ok(e0.distance(e1) > c0.distance(c1))
}

const CUBE_FACES: [[usize; 4]; 6] = [[0, 3, 2, 1], [1, 2, 6, 5], [3, 7, 6, 2], [0, 4, 7, 3], [0, 1, 5, 4], [4, 5, 6, 7]];

/// `forms.cube(center)`
pub fn cube(center: bool) -> MeshBuilder {
    let (lo, hi) = if center { (-0.5, 0.5) } else { (0.0, 1.0) };
    let vertices = [
        v3(lo, lo, lo),
        v3(hi, lo, lo),
        v3(hi, hi, lo),
        v3(lo, hi, lo),
        v3(lo, lo, hi),
        v3(hi, lo, hi),
        v3(hi, hi, hi),
        v3(lo, hi, hi),
    ];
    let faces: Vec<Face> = CUBE_FACES.iter().map(|f| f.to_vec()).collect();
    let mut m = MeshBuilder::plain();
    m.add_mesh(Some(&vertices), &faces).expect("cube");
    m
}

pub fn face_normals_after_transformation(m: &Matrix44) -> Result<bool, Err> {
    let mut c = cube(true);
    c.transform(m);
    let faces = c.faces_as_vertices()?;
    have_away_pointing_normals(&faces[0], &faces[5])
}

pub struct FaceOrientationDetector {
    pub edge_mapping: HashMap<Edge, Vec<usize>>,
    pub reference: usize,
    pub is_manifold: bool,
    pub forward: Vec<usize>,
    pub backward: Vec<usize>,
    forward_set: HashSet<usize>,
    backward_set: HashSet<usize>,
    n_faces: usize,
}

impl FaceOrientationDetector {
    pub fn new(mesh: &MeshBuilder, reference: usize) -> Result<Self, Err> {
        let mut edge_mapping: HashMap<Edge, Vec<usize>> = HashMap::new();
        for (fi, face) in mesh.faces.iter().enumerate() {
            for e in face_edges(face) {
                edge_mapping.entry(e).or_default().push(fi);
            }
        }
        let mut fod = Self {
            edge_mapping,
            reference,
            is_manifold: true,
            forward: vec![],
            backward: vec![],
            forward_set: HashSet::new(),
            backward_set: HashSet::new(),
            n_faces: mesh.faces.len(),
        };
        fod.classify_faces(mesh, reference)?;
        Ok(fod)
    }

    pub fn classify_faces(&mut self, mesh: &MeshBuilder, reference: usize) -> Result<(), Err> {
        self.reference = reference;
        self.is_manifold = true;
        let mut forward: Vec<usize> = vec![];
        let mut backward: Vec<usize> = vec![];
        let mut fset: HashSet<usize> = HashSet::new();
        let mut bset: HashSet<usize> = HashSet::new();
        if reference >= mesh.faces.len() {
            return Err(INDEX_ERROR);
        }
        let mut queue: VecDeque<(usize, bool)> = VecDeque::new();
        queue.push_back((reference, true));
        while let Some((fi, orientation)) = queue.pop_front() {
            if orientation {
                if fset.insert(fi) {
                    forward.push(fi);
                }
            } else if bset.insert(fi) {
                backward.push(fi);
            }
            for edge in face_edges(&mesh.faces[fi]) {
                let linked = &self.edge_mapping[&edge];
                if linked.len() > 1 {
                    for &lf in linked {
                        if lf == fi {
                            continue;
                        }
                        if !fset.contains(&lf) && !bset.contains(&lf) {
                            queue.push_back((lf, !orientation));
                        }
                    }
                }
                let Some(linked) = self.edge_mapping.get(&(edge.1, edge.0)) else {
                    continue;
                };
                if linked.len() == 1 {
                    let lf = linked[0];
                    if !fset.contains(&lf) && !bset.contains(&lf) {
                        queue.push_back((lf, orientation));
                    }
                } else {
                    self.is_manifold = false;
                }
            }
        }
        self.forward = forward;
        self.backward = backward;
        self.forward_set = fset;
        self.backward_set = bset;
        Ok(())
    }

    pub fn has_uniform_face_normals(&self) -> bool {
        self.backward.is_empty()
    }

    pub fn count(&self) -> (usize, usize) {
        (self.forward.len(), self.backward.len())
    }

    pub fn all_reachable(&self) -> bool {
        self.n_faces == self.forward.len() + self.backward.len()
    }

    pub fn is_closed_surface(&self) -> bool {
        if !self.is_manifold {
            return false;
        }
        for edge in self.edge_mapping.keys() {
            let fw = self.edge_mapping.get(edge).map_or(0, |v| v.len());
            let bw = self.edge_mapping.get(&(edge.1, edge.0)).map_or(0, |v| v.len());
            if fw + bw != 2 {
                return false;
            }
        }
        true
    }

    pub fn is_reference_face_pointing_outwards(&self, mesh: &MeshBuilder) -> Result<bool, Err> {
        pointing_outwards(mesh, self.reference)
    }
}

fn pointing_outwards(mesh: &MeshBuilder, reference: usize) -> Result<bool, Err> {
    let faces = mesh.faces_as_vertices()?;
    let rf = faces.get(reference).ok_or(INDEX_ERROR)?;
    is_face_normal_pointing_outwards(&faces, rf, PLANE_EPSILON).map_err(me)
}

#[derive(Clone, Copy)]
pub enum Select {
    Reference,
    Majority,
}

pub fn unify_face_normals(mesh: &MeshBuilder, fod: &FaceOrientationDetector, select: Select) -> Result<MeshBuilder, Err> {
    if !fod.is_manifold {
        return Err(NON_MANIFOLD_MESH_ERROR);
    }
    if !fod.all_reachable() {
        return Err(MULTIPLE_MESHES_ERROR);
    }
    let mut new_mesh = mesh.copy_plain();
    if !fod.has_uniform_face_normals() {
        let (c0, c1) = fod.count();
        let backward = match select {
            Select::Reference => &fod.backward_set,
            Select::Majority => {
                if c0 >= c1 {
                    &fod.backward_set
                } else {
                    &fod.forward_set
                }
            }
        };
        for (i, f) in new_mesh.faces.iter_mut().enumerate() {
            if backward.contains(&i) {
                f.reverse();
            }
        }
    }
    Ok(new_mesh)
}

pub fn unify_face_normals_by_reference(mesh: &MeshBuilder, reference: usize, force_outwards: bool) -> Result<MeshBuilder, Err> {
    let fod = FaceOrientationDetector::new(mesh, reference)?;
    let mut m = unify_face_normals(mesh, &fod, Select::Reference)?;
    if force_outwards && !pointing_outwards(&m, reference)? {
        m.flip_normals();
    }
    Ok(m)
}

pub fn unify_face_normals_by_majority(mesh: &MeshBuilder) -> Result<MeshBuilder, Err> {
    let fod = FaceOrientationDetector::new(mesh, 0)?;
    unify_face_normals(mesh, &fod, Select::Majority)
}

pub fn normalize_mesh(mesh: &MeshBuilder) -> Result<MeshBuilder, Err> {
    let mut new_mesh = mesh.optimize_vertices(6)?.copy_plain();
    new_mesh.normalize_faces();
    let mut fod = FaceOrientationDetector::new(&new_mesh, 0)?;
    if !fod.is_manifold {
        return Err(NON_MANIFOLD_MESH_ERROR);
    }
    if !fod.all_reachable() {
        new_mesh = separate_meshes(&new_mesh)?.remove(0);
        fod = FaceOrientationDetector::new(&new_mesh, 0)?;
    }
    if !fod.has_uniform_face_normals() {
        new_mesh = unify_face_normals(&new_mesh, &fod, Select::Reference)?;
        fod = FaceOrientationDetector::new(&new_mesh, 0)?;
    }
    if fod.is_closed_surface() && !fod.is_reference_face_pointing_outwards(&new_mesh)? {
        new_mesh.flip_normals();
    }
    Ok(new_mesh)
}

// ---- entity-factory parts (render_mesh / render_polyface / render_3dfaces /
// render_normals / from_polyface) as pure data; layouts cross as lists.

pub const DXF_VALUE_ERROR: Err = "DXFValueError";
pub const TYPE_ERROR: Err = "TypeError";

/// Polyface/polymesh source for `MeshBuilder.from_polyface`.
pub enum PolySource {
    /// vertex locations, face records (signed 1-based indices, 0 = unused)
    Polyface(Vec<Vec3>, Vec<Vec<i64>>),
    /// m_count, n_count, vertex locations (row-major)
    Polymesh(usize, usize, Vec<Vec3>),
    Other,
}

impl MeshBuilder {
    pub fn from_polyface(kind: Kind, precision: usize, src: &PolySource) -> Result<MeshBuilder, Err> {
        let mut mesh = MeshBuilder::new(kind, precision);
        match src {
            PolySource::Other => return Err(TYPE_ERROR),
            PolySource::Polyface(vertices, records) => {
                for rec in records {
                    let mut face = vec![];
                    for &idx in rec.iter().filter(|&&i| i != 0) {
                        face.push(*vertices.get((idx.unsigned_abs() - 1) as usize).ok_or(INDEX_ERROR)?);
                    }
                    mesh.add_face(&face);
                }
            }
            PolySource::Polymesh(m_count, n_count, locs) => {
                let at = |m: usize, n: usize| locs.get(m * n_count + n).copied().ok_or(INDEX_ERROR);
                for m in 0..m_count.saturating_sub(1) {
                    for n in 0..n_count.saturating_sub(1) {
                        mesh.add_face(&[at(m, n)?, at(m, n + 1)?, at(m + 1, n + 1)?, at(m + 1, n)?]);
                    }
                }
            }
        }
        Ok(mesh)
    }

    fn transformed(&self, matrix: Option<&Matrix44>, ucs: Option<&dxf_math::ucs::Ucs>) -> MeshBuilder {
        let mut t = self.copy_plain();
        if let Some(m) = matrix {
            t.transform(m);
        }
        if let Some(u) = ucs {
            t.transform(&u.matrix);
        }
        t
    }

    /// `render_mesh`: transformed vertices + faces of the MESH entity.
    pub fn render_mesh(&self, matrix: Option<&Matrix44>, ucs: Option<&dxf_math::ucs::Ucs>) -> (Vec<Vec3>, Vec<Face>) {
        let t = self.transformed(matrix, ucs);
        (t.vertices, self.faces.clone())
    }

    /// `render_polyface` on an empty polyface: `(vertices, 1-based face records)`
    /// after the `PolyfaceBuilder` merge (precision 6).
    pub fn render_polyface(
        &self,
        matrix: Option<&Matrix44>,
        ucs: Option<&dxf_math::ucs::Ucs>,
    ) -> Result<(Vec<Vec3>, Vec<Vec<i64>>), Err> {
        let t = self.transformed(matrix, ucs);
        let mut vertices: Vec<Vec3> = vec![];
        let mut index: HashMap<[u64; 3], usize> = HashMap::new();
        let mut records = vec![];
        for face in t.tessellation(4)? {
            let mut rec = vec![];
            for v in face.iter().take(4) {
                let key = key_bits(round_vec(*v, 6));
                let idx = *index.entry(key).or_insert_with(|| {
                    vertices.push(*v);
                    vertices.len() - 1
                });
                rec.push(idx as i64 + 1);
            }
            records.push(rec);
        }
        Ok((vertices, records))
    }

    /// `render_3dfaces`: 3DFACE corner points (3 points repeat the last one).
    pub fn render_3dfaces(
        &self,
        matrix: Option<&Matrix44>,
        ucs: Option<&dxf_math::ucs::Ucs>,
    ) -> Result<Vec<Vec<Vec3>>, Err> {
        let t = self.transformed(matrix, ucs);
        let mut out = vec![];
        for mut face in t.tessellation(4)? {
            if face.len() != 3 && face.len() != 4 {
                return Err(DXF_VALUE_ERROR);
            }
            if face.len() == 3 {
                face.push(face[2]);
            }
            out.push(face);
        }
        Ok(out)
    }

    /// `render_normals`: LINE (start, end) pairs.
    pub fn render_normals(&self, length: f64, relative: bool) -> Result<Vec<(Vec3, Vec3)>, Err> {
        let mut out = vec![];
        for face in self.faces_as_vertices()? {
            let count = face.len();
            if count < 3 {
                continue;
            }
            let center = vsum(&face).div(count as f64);
            let Ok(n) = safe_normal_vector(&face) else { continue };
            let len = if relative { face[0].sub(center).magnitude() * length } else { length };
            out.push((center, center.add(n.mul(len))));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64, z: f64) -> Vec3 {
        Vec3::from_xyz(x, y, z)
    }

    #[test]
    fn group_connected_faces_matches_upstream_connectivity_and_order() {
        let faces = vec![
            vec![0, 1, 2],
            vec![10, 11, 12],
            vec![2, 1, 3],
            vec![12, 11, 13],
            vec![20, 21, 22],
        ];
        assert_eq!(
            group_connected_faces(&faces),
            vec![
                vec![vec![0, 1, 2], vec![2, 1, 3]],
                vec![vec![10, 11, 12], vec![12, 11, 13]],
                vec![vec![20, 21, 22]],
            ]
        );
        let chain = vec![
            vec![0, 1, 2],
            vec![10, 11, 12],
            vec![2, 1, 3],
            vec![2, 3, 6],
        ];
        assert_eq!(
            group_connected_faces(&chain),
            vec![
                vec![vec![0, 1, 2], vec![2, 1, 3], vec![2, 3, 6]],
                vec![vec![10, 11, 12]],
            ]
        );
        let reindexed = vec![vec![5, 1, 4], vec![4, 1, 9], vec![10, 11, 12]];
        assert_eq!(
            group_connected_faces(&reindexed),
            vec![
                vec![vec![5, 1, 4], vec![4, 1, 9]],
                vec![vec![10, 11, 12]],
            ]
        );
        let closed = vec![vec![0, 1, 2, 0], vec![3, 4, 5], vec![2, 1, 3]];
        assert_eq!(
            group_connected_faces(&closed),
            vec![
                vec![vec![0, 1, 2, 0], vec![2, 1, 3]],
                vec![vec![3, 4, 5]],
            ]
        );
        let mixed = vec![vec![], vec![0, 1], vec![0, 1, 2], vec![1, 0, 3]];
        assert_eq!(
            group_connected_faces(&mixed),
            vec![
                vec![vec![]],
                vec![vec![0, 1], vec![0, 1, 2], vec![1, 0, 3]],
            ]
        );
        assert_eq!(group_connected_faces(&[]), Vec::<Vec<Face>>::new());
    }

    #[test]
    fn separate_meshes_reordered_bridge_matches_upstream_sorted_grouping() {
        let vertices = vec![
            v(0.0, 0.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(1.0, 1.0, 0.0),
            v(4.0, 0.0, 0.5),
            v(5.0, 0.0, 0.5),
            v(5.0, 1.0, 0.5),
            v(0.0, 4.0, 0.25),
            v(1.0, 4.0, 0.25),
            v(1.0, 5.0, 0.25),
        ];
        let faces = vec![vec![0, 1, 2], vec![3, 4, 5], vec![6, 7, 8], vec![1, 2, 7, 6]];
        let m = MeshBuilder::from_parts(vertices, faces);
        let parts = separate_meshes(&m).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].faces, vec![vec![0, 1, 2], vec![3, 4, 5], vec![1, 2, 4, 3]]);
        assert_eq!(
            parts[0].vertices,
            vec![
                v(0.0, 0.0, 0.0),
                v(1.0, 0.0, 0.0),
                v(1.0, 1.0, 0.0),
                v(0.0, 4.0, 0.25),
                v(1.0, 4.0, 0.25),
                v(1.0, 5.0, 0.25),
            ]
        );
        assert_eq!(parts[1].faces, vec![vec![0, 1, 2]]);
        assert_eq!(
            parts[1].vertices,
            vec![v(4.0, 0.0, 0.5), v(5.0, 0.0, 0.5), v(5.0, 1.0, 0.5)]
        );
    }

    #[test]
    fn separate_meshes_groups_by_shared_edges_not_shared_vertices() {
        let vertices = vec![
            v(0.0, 0.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(0.0, 1.0, 0.0),
            v(-1.0, 0.0, 0.0),
            v(0.0, -1.0, 0.0),
        ];
        let faces = vec![vec![0, 1, 2], vec![0, 3, 4]];
        let m = MeshBuilder::from_parts(vertices, faces);
        let parts = separate_meshes(&m).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].faces, vec![vec![0, 1, 2]]);
        assert_eq!(
            parts[0].vertices,
            vec![v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0)]
        );
        assert_eq!(parts[1].faces, vec![vec![0, 1, 2]]);
        assert_eq!(
            parts[1].vertices,
            vec![v(0.0, 0.0, 0.0), v(-1.0, 0.0, 0.0), v(0.0, -1.0, 0.0)]
        );
    }

    #[test]
    fn separate_meshes_single_group_preserves_original_mesh() {
        let vertices = vec![
            v(0.0, 0.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(1.0, 1.0, 0.0),
            v(0.0, 1.0, 0.0),
            v(9.0, 9.0, 9.0),
        ];
        let faces = vec![vec![0, 1, 2, 0], vec![0, 2, 3]];
        let m = MeshBuilder::from_parts(vertices.clone(), faces.clone());
        let parts = separate_meshes(&m).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].faces, faces);
        assert_eq!(parts[0].vertices, vertices);
    }

    #[test]
    fn separate_meshes_missing_vertex_returns_index_error() {
        let vertices = vec![
            v(0.0, 0.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(1.0, 1.0, 0.0),
            v(4.0, 0.0, 0.5),
            v(5.0, 0.0, 0.5),
            v(5.0, 1.0, 0.5),
        ];
        let faces = vec![vec![0, 1, 2], vec![3, 4, 5], vec![1, 2, 99]];
        let m = MeshBuilder::from_parts(vertices, faces);
        assert_eq!(separate_meshes(&m).unwrap_err(), INDEX_ERROR);
    }
}
