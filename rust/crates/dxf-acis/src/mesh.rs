//! Mesh <-> ACIS body conversion (mirrors `ezdxf/acis/mesh.py`) over the arena `Model`.
//!
//! Entity attributes are assigned in the same order as the Python code so that
//! `vars()`-driven graph dumps and exporters see identical structures.
//! Not mirrored: `body_from_mesh` of an empty mesh (Python's `BoundingBox([])`
//! has no extents).

use std::collections::HashMap;

use crate::entities::{Kind, Model, Val};
use crate::sat::Res;
use dxf_math::bbox::BBox;
use dxf_math::{Matrix44, Vec3};
use dxf_render::mesh::{self as rm, Kind as MKind, MeshBuilder};

const CHAIN_LIMIT: usize = 1 << 24;
const TYPE_ERROR: &str = "TypeError";
const ATTRIBUTE_ERROR: &str = "AttributeError";

fn v3(v: [f64; 3]) -> Vec3 {
    Vec3::from_xyz(v[0], v[1], v[2])
}

fn arr(v: Vec3) -> Val {
    Val::Vec3([v.x, v.y, v.z])
}

fn some(o: Option<usize>) -> Res<usize> {
    o.ok_or(ATTRIBUTE_ERROR)
}

fn location(m: &Model, point: usize) -> Res<Vec3> {
    match m.get(point, "location")? {
        Val::Vec3(v) => Ok(v3(v)),
        _ => Err(TYPE_ERROR),
    }
}

fn need_kind(m: &Model, e: usize, kind: Kind) -> Res<()> {
    if m.ents[e].kind == kind {
        Ok(())
    } else {
        Err(TYPE_ERROR)
    }
}

fn body_matrix(m: &Model, body: usize) -> Res<Option<Matrix44>> {
    let Some(t) = m.get_ref(body, "transform")? else {
        return Ok(None);
    };
    match m.get(t, "matrix")? {
        Val::Mat(a) => Matrix44::from_slice(&a).map(Some).map_err(|_| "ValueError"),
        _ => Err(TYPE_ERROR),
    }
}

fn apply(mat: &Option<Matrix44>, vs: Vec<Vec3>) -> Vec<Vec3> {
    match mat {
        None => vs,
        Some(mx) => vs
            .into_iter()
            .map(|v| {
                let t = mx.transform(v.x, v.y, v.z);
                Vec3::from_xyz(t[0], t[1], t[2])
            })
            .collect(),
    }
}

fn first_coedge(m: &Model, face: usize) -> Option<usize> {
    let lp = m.get_ref(face, "loop").ok().flatten()?;
    m.get_ref(lp, "coedge").ok().flatten()
}

/// One entry per linked lump: its flat polygon faces.
pub fn flat_polygon_faces_from_body(m: &Model, body: usize) -> Res<Vec<Vec<Vec<Vec3>>>> {
    need_kind(m, body, Kind::Body)?;
    let mat = body_matrix(m, body)?;
    let mut out = vec![];
    let mut lump = m.get_ref(body, "lump")?;
    while let Some(l) = lump {
        if out.len() >= CHAIN_LIMIT {
            return Err("RuntimeError");
        }
        out.push(flat_polygon_faces_from_lump(m, l, &mat)?);
        lump = m.get_ref(l, "next_lump")?;
    }
    Ok(out)
}

fn straight_start(m: &Model, c: usize) -> Res<Option<Vec3>> {
    let edge = some(m.get_ref(c, "edge")?)?;
    let curve = some(m.get_ref(edge, "curve")?)?;
    if m.ents[curve].kind != Kind::StraightCurve {
        return Ok(None);
    }
    let sense = matches!(m.get(c, "sense")?, Val::Bool(true));
    let vertex = some(m.get_ref(edge, if sense { "end_vertex" } else { "start_vertex" })?)?;
    let point = some(m.get_ref(vertex, "point")?)?;
    location(m, point).map(Some)
}

fn flat_polygon_faces_from_lump(m: &Model, lump: usize, mat: &Option<Matrix44>) -> Res<Vec<Vec<Vec3>>> {
    need_kind(m, lump, Kind::Lump)?;
    let mut out = vec![];
    let Some(shell) = m.get_ref(lump, "shell")? else {
        return Ok(out);
    };
    let mut face = m.get_ref(shell, "face")?;
    while let Some(f) = face {
        if out.len() >= CHAIN_LIMIT {
            return Err("RuntimeError");
        }
        let is_plane = matches!(m.get_ref(f, "surface")?, Some(s) if m.ents[s].kind == Kind::Plane);
        let first = if is_plane { first_coedge(m, f) } else { None };
        let mut vertices = vec![];
        let mut co = first;
        while let Some(c) = co {
            match straight_start(m, c) {
                Ok(Some(v)) => vertices.push(v),
                _ => break,
            }
            co = m.get_ref(c, "next_coedge")?;
            if co == first {
                out.push(apply(mat, std::mem::take(&mut vertices)));
                break;
            }
        }
        face = m.get_ref(f, "next_face")?;
    }
    Ok(out)
}

pub fn mesh_from_body(m: &Model, body: usize, merge_lumps: bool) -> Res<Vec<MeshBuilder>> {
    need_kind(m, body, Kind::Body)?;
    let mut meshes = vec![];
    let mut builder = MeshBuilder::new(MKind::Merger, 6);
    for faces in flat_polygon_faces_from_body(m, body)? {
        for face in &faces {
            builder.add_face(face);
        }
        if !merge_lumps {
            meshes.push(builder.copy_plain());
            builder = MeshBuilder::new(MKind::Merger, 6);
        }
    }
    if merge_lumps {
        meshes.push(builder.copy_plain());
    }
    Ok(meshes)
}

pub fn vertices_from_body(m: &Model, body: usize) -> Res<Vec<Vec3>> {
    need_kind(m, body, Kind::Body)?;
    let mat = body_matrix(m, body)?;
    let mut out = vec![];
    let mut lump = m.get_ref(body, "lump")?;
    while let Some(l) = lump {
        if out.len() >= CHAIN_LIMIT {
            return Err("RuntimeError");
        }
        out.extend(vertices_from_lump(m, l, &mat)?);
        lump = m.get_ref(l, "next_lump")?;
    }
    Ok(out)
}

fn edge_vertices(m: &Model, c: usize, out: &mut Vec<Vec3>) -> Res<()> {
    let edge = some(m.get_ref(c, "edge")?)?;
    let sv = some(m.get_ref(edge, "start_vertex")?)?;
    out.push(location(m, some(m.get_ref(sv, "point")?)?)?);
    let ev = some(m.get_ref(edge, "end_vertex")?)?;
    out.push(location(m, some(m.get_ref(ev, "point")?)?)?);
    Ok(())
}

fn vertices_from_lump(m: &Model, lump: usize, mat: &Option<Matrix44>) -> Res<Vec<Vec3>> {
    need_kind(m, lump, Kind::Lump)?;
    let mut vertices = vec![];
    let Some(shell) = m.get_ref(lump, "shell")? else {
        return Ok(vertices);
    };
    let mut face = m.get_ref(shell, "face")?;
    while let Some(f) = face {
        let first = first_coedge(m, f);
        let mut co = first;
        while let Some(c) = co {
            if edge_vertices(m, c, &mut vertices).is_err() {
                break;
            }
            co = m.get_ref(c, "next_coedge")?;
            if co == first {
                break;
            }
        }
        face = m.get_ref(f, "next_face")?;
    }
    Ok(apply(mat, vertices))
}

pub fn body_from_mesh(m: &mut Model, mesh: &MeshBuilder, precision: usize) -> Res<usize> {
    let mut mesh = mesh.optimize_vertices(precision)?;
    let body = m.new_entity(Kind::Body);
    let pts: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| [v.x, v.y, v.z]).collect();
    let center = v3(BBox::new(3, &pts).center());
    if !center.is_null() {
        mesh.translate(center.neg());
        let t = m.new_entity(Kind::Transform);
        m.set(t, "matrix", Val::Mat(Matrix44::translate(center.x, center.y, center.z).as_array()));
        m.set_ref(body, "transform", Some(t));
    }
    for part in rm::separate_meshes(&mesh)? {
        let lump = lump_from_mesh(m, &part)?;
        m.append_lump(body, lump)?;
    }
    Ok(body)
}

pub fn lump_from_mesh(m: &mut Model, mesh: &MeshBuilder) -> Res<usize> {
    let lump = m.new_entity(Kind::Lump);
    let shell = m.new_entity(Kind::Shell);
    m.append_shell(lump, shell)?;
    for face in PolyhedronFaceBuilder::new(mesh)?.acis_faces(m)? {
        m.append_face(shell, face)?;
    }
    Ok(lump)
}

pub struct PolyhedronFaceBuilder {
    vertices: Vec<Vec3>,
    faces: Vec<Vec<usize>>,
    normals: Vec<Vec3>,
    double_sided: bool,
}

struct Ledger {
    vertices: Vec<usize>,
    coedges: HashMap<(usize, usize), usize>,
    edges: HashMap<(usize, usize), usize>,
}

impl PolyhedronFaceBuilder {
    pub fn new(mesh: &MeshBuilder) -> Res<Self> {
        let mut copy = mesh.copy_plain();
        copy.normalize_faces();
        let normals = copy.face_normals()?;
        let double_sided = rm::edge_balance_broken(&rm::get_edge_stats(&copy.faces));
        Ok(Self { vertices: copy.vertices, faces: copy.faces, normals, double_sided })
    }

    pub fn acis_faces(&self, m: &mut Model) -> Res<Vec<usize>> {
        let mut ledger = Ledger { vertices: vec![], coedges: HashMap::new(), edges: HashMap::new() };
        for &v in &self.vertices {
            let point = m.new_entity(Kind::Point);
            m.set(point, "location", arr(v));
            let vertex = m.new_entity(Kind::Vertex);
            m.set_ref(vertex, "point", Some(point));
            ledger.vertices.push(vertex);
        }
        let mut faces = vec![];
        for (face, normal) in self.faces.iter().zip(&self.normals) {
            if normal.is_null() {
                continue;
            }
            let acis_face = m.new_entity(Kind::Face);
            let Some(plane) = self.make_plane(m, face) else {
                continue;
            };
            m.set(plane, "normal", arr(*normal));
            let lp = self.make_loop(m, &mut ledger, face)?;
            m.append_loop(acis_face, lp)?;
            m.set_ref(acis_face, "surface", Some(plane));
            m.set(acis_face, "sense", Val::Bool(false));
            m.set(acis_face, "double_sided", Val::Bool(self.double_sided));
            faces.push(acis_face);
        }
        Ok(faces)
    }

    fn make_plane(&self, m: &mut Model, face: &[usize]) -> Option<usize> {
        let plane = m.new_entity(Kind::Plane);
        m.set(plane, "reverse_v", Val::Bool(false));
        let origin = self.vertices[face[0]];
        m.set(plane, "origin", arr(origin));
        let d = self.vertices[face[1]].sub(origin);
        if d.magnitude() == 0.0 {
            return None;
        }
        m.set(plane, "u_dir", arr(d.normalize(1.0)));
        Some(plane)
    }

    fn make_loop(&self, m: &mut Model, led: &mut Ledger, face: &[usize]) -> Res<usize> {
        let mut face2: Vec<usize> = face[1..].to_vec();
        if face[0] != face[face.len() - 1] {
            face2.push(face[0]);
        }
        let mut coedges = vec![];
        for (&i1, &i2) in face.iter().zip(&face2) {
            let coedge = m.new_entity(Kind::Coedge);
            let key = (i1.min(i2), i1.max(i2));
            match led.coedges.get(&key) {
                Some(&partner) => m.add_partner_coedge(partner, coedge)?,
                None => {
                    led.coedges.insert(key, coedge);
                }
            }
            let (edge, sense) = self.make_edge(m, led, i1, i2, coedge);
            m.set_ref(coedge, "edge", Some(edge));
            m.set(coedge, "sense", Val::Bool(sense));
            coedges.push(coedge);
        }
        let lp = m.new_entity(Kind::Loop);
        m.set_coedges(lp, &coedges, true)?;
        Ok(lp)
    }

    fn make_edge(&self, m: &mut Model, led: &mut Ledger, i1: usize, i2: usize, parent: usize) -> (usize, bool) {
        let (ex1, ex2, sense) = if i1 > i2 { (i2, i1, true) } else { (i1, i2, false) };
        if let Some(&e) = led.edges.get(&(ex1, ex2)) {
            return (e, sense);
        }
        let edge = m.new_entity(Kind::Edge);
        m.set_ref(edge, "coedge", Some(parent));
        m.set(edge, "sense", Val::Bool(false));
        let sv = Self::make_vertex(m, led, ex1, edge);
        m.set_ref(edge, "start_vertex", Some(sv));
        m.set(edge, "start_param", Val::Float(0.0));
        let ev = Self::make_vertex(m, led, ex2, edge);
        m.set_ref(edge, "end_vertex", Some(ev));
        let (p1, p2) = (self.vertices[ex1], self.vertices[ex2]);
        m.set(edge, "end_param", Val::Float(p1.distance(p2)));
        let ray = m.new_entity(Kind::StraightCurve);
        m.set(ray, "origin", arr(p1));
        let d = p2.sub(p1);
        let dir = if d.magnitude() == 0.0 { Vec3::from_xyz(0.0, 0.0, 0.0) } else { d.normalize(1.0) };
        m.set(ray, "direction", arr(dir));
        m.set_ref(edge, "curve", Some(ray));
        led.edges.insert((ex1, ex2), edge);
        (edge, sense)
    }

    fn make_vertex(m: &mut Model, led: &Ledger, index: usize, edge: usize) -> usize {
        let vertex = led.vertices[index];
        let count = match m.get(vertex, "ref_count") {
            Ok(Val::Int(n)) => n,
            _ => 0,
        };
        m.set(vertex, "ref_count", Val::Int(count + 1));
        if matches!(m.get_ref(vertex, "edge"), Ok(None)) {
            m.set_ref(vertex, "edge", Some(edge));
        }
        vertex
    }
}

/// `AcisDebugger.is_manifold`
pub fn is_manifold(m: &Model, root: usize) -> Res<bool> {
    let mut seen = std::collections::HashSet::from([root]);
    let mut queue = std::collections::VecDeque::from([root]);
    while let Some(n) = queue.pop_front() {
        if m.ents[n].kind == Kind::Coedge && m.partner_coedges(n)?.len() > 1 {
            return Ok(false);
        }
        for s in m.entities_of(n) {
            if seen.insert(s) {
                queue.push_back(s);
            }
        }
    }
    Ok(true)
}
