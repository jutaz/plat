//! POLYLINE / POLYMESH / POLYFACE API of `src/ezdxf/entities/polyline.py`
//! on a virtual layout (no document): vertex creation and propagation,
//! list-like vertex access, mesh vertex access and cache, the polyface
//! builder (`append_face(s)`, `optimize`, `faces`, `indexed_faces`),
//! `DXFVertex.format`, `vertex_attribs`, export markers, 2D/3D transform
//! and the document-less part of `audit`.
//!
//! Not ported (needs a drawing/layout): `explode`, `virtual_entities` (see
//! `explode.rs`), `Polyline.audit` SEQEND creation and the entity database
//! registration. Errors are Python exception type names.

use crate::entity::{Entity, EntityDef, SubDef};
use crate::graphic;
use crate::ns::NsError;
use crate::pipeline::{self, DXF12};
use dxf_codec::xtags::XTags;
use dxf_math::{Matrix44, Ocs, OcsTransform, Vec3};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

type Res<T> = Result<T, String>;

const CLOSED: i64 = 1;
const POLYLINE_3D: i64 = 8;
const POLYMESH: i64 = 16;
const MESH_CLOSED_N: i64 = 32;
const POLYFACE: i64 = 64;
const ANY3D: i64 = POLYLINE_3D | POLYMESH | POLYFACE;
const VTX_3D_POLYLINE: i64 = 32;
const VTX_POLYGON_MESH: i64 = 64;
const VTX_POLYFACE: i64 = 128;
const VTX_FACE_FLAGS: i64 = VTX_POLYGON_MESH | VTX_POLYFACE;
const VERTEX_NAMES: [&str; 4] = ["vtx0", "vtx1", "vtx2", "vtx3"];
const FORMAT_CODES: &str = "xysebv";

const ENTITY_ATTRS: [&str; 15] = [
    "paperspace", "layer", "linetype", "material_handle", "color", "lineweight", "ltscale",
    "invisible", "true_color", "color_name", "transparency", "plotstyle_enum",
    "plotstyle_handle", "shadow_mode", "visualstyle_handle",
];
const POLYLINE_ATTRS: [&str; 11] = [
    "elevation", "flags", "default_start_width", "default_end_width", "m_count", "n_count",
    "m_smooth_density", "n_smooth_density", "smooth_type", "thickness", "extrusion",
];
const VERTEX_ATTRS: [&str; 11] = [
    "location", "start_width", "end_width", "bulge", "flags", "tangent", "vtx0", "vtx1", "vtx2",
    "vtx3", "vertex_identifier",
];
const VERTEX_DUMP: [&str; 17] = [
    "layer", "linetype", "flags", "location", "start_width", "end_width", "bulge", "color",
    "paperspace", "tangent", "vtx0", "vtx1", "vtx2", "vtx3", "vertex_identifier", "lineweight",
    "ltscale",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Polyline,
    Polymesh,
    Polyface,
}

impl Class {
    fn name(self) -> &'static str {
        match self {
            Class::Polyline => "Polyline",
            Class::Polymesh => "Polymesh",
            Class::Polyface => "Polyface",
        }
    }
}

pub struct PolyApi {
    pub poly: Entity,
    pub vertices: Vec<Entity>,
    pub class: Class,
    vdef: EntityDef,
}

struct Face {
    record: Entity,
    indices: Vec<usize>,
}

fn ns(e: NsError) -> String {
    e.to_string()
}

fn num(v: &Value) -> Res<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

fn to_vec3(v: &Value) -> Res<Vec3> {
    let a = v.as_array().ok_or("TypeError")?;
    let n: Vec<f64> = a.iter().map(num).collect::<Res<_>>()?;
    match n.len() {
        2 => Ok(Vec3::from_xyz(n[0], n[1], 0.0)),
        3 => Ok(Vec3::from_xyz(n[0], n[1], n[2])),
        _ => Err("TypeError".into()),
    }
}

fn vj(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn attr_vec(e: &Entity, key: &str) -> Res<Vec3> {
    to_vec3(&e.ns.attr(key).map_err(ns)?)
}

fn attr_f64(e: &Entity, key: &str) -> Res<f64> {
    num(&e.ns.attr(key).map_err(ns)?)
}

fn flags_of(e: &Entity) -> i64 {
    e.ns.attr("flags").ok().and_then(|v| v.as_i64()).unwrap_or(0)
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn attribs_of(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

/// Python list index normalisation for slices with step 1.
fn slice_bounds(len: usize, start: Option<i64>, stop: Option<i64>) -> (usize, usize) {
    let norm = |v: i64| -> usize {
        let v = if v < 0 { v + len as i64 } else { v };
        v.clamp(0, len as i64) as usize
    };
    let a = start.map(norm).unwrap_or(0);
    let b = stop.map(norm).unwrap_or(len);
    (a, b.max(a))
}

fn py_index(len: usize, index: i64) -> Res<usize> {
    let i = if index < 0 { index + len as i64 } else { index };
    if i < 0 || i >= len as i64 {
        return Err("IndexError".into());
    }
    Ok(i as usize)
}

/// `round(coord, precision)` as a hashable key (correctly rounded, ties to
/// even like the Python float rounding; `-0.0` equals `0.0`).
fn round_key(c: f64, precision: i64) -> u64 {
    let r = if precision >= 0 {
        format!("{:.*}", precision as usize, c).parse::<f64>().unwrap_or(c)
    } else {
        let s = 10f64.powi((-precision) as i32);
        (c / s).round_ties_even() * s
    };
    if r == 0.0 { 0.0f64.to_bits() } else { r.to_bits() }
}

/// `vertex_attribs(data, format)`.
pub fn vertex_attribs(data: &[Value], format: &str) -> Res<Map<String, Value>> {
    let codes: Vec<char> = format.to_lowercase().chars().filter(|c| FORMAT_CODES.contains(*c)).collect();
    let mut attribs = Map::new();
    let mut location = Vec3::new();
    for (code, value) in codes.iter().zip(data) {
        match code {
            'v' => location = to_vec3(value)?,
            'b' => {
                attribs.insert("bulge".into(), json!(num(value)?));
            }
            's' => {
                attribs.insert("start_width".into(), json!(num(value)?));
            }
            'e' => {
                attribs.insert("end_width".into(), json!(num(value)?));
            }
            'x' => location.x = num(value)?,
            'y' => location.y = num(value)?,
            _ => {}
        }
    }
    attribs.insert("location".into(), vj(location));
    Ok(attribs)
}

/// `DXFVertex.format(format)`.
pub fn vertex_format(v: &Entity, format: &str) -> Res<Value> {
    let loc = attr_vec(v, "location")?;
    let mut out = Vec::new();
    for code in format.to_lowercase().chars() {
        out.push(match code {
            'x' => json!(loc.x),
            'y' => json!(loc.y),
            'z' => json!(loc.z),
            'b' => v.ns.attr("bulge").map_err(ns)?,
            's' => v.ns.attr("start_width").map_err(ns)?,
            'e' => v.ns.attr("end_width").map_err(ns)?,
            'v' => vj(loc),
            _ => return Err("KeyError".into()),
        });
    }
    Ok(Value::Array(out))
}

fn is_face_record(v: &Entity) -> bool {
    flags_of(v) & VTX_FACE_FLAGS == VTX_POLYFACE
}

fn is_polyface_vertex(v: &Entity) -> bool {
    flags_of(v) & VTX_FACE_FLAGS == VTX_FACE_FLAGS
}

fn vertex_marker(flags: i64) -> &'static str {
    if flags & VTX_3D_POLYLINE != 0 {
        "AcDb3dPolylineVertex"
    } else if flags & VTX_FACE_FLAGS == VTX_FACE_FLAGS {
        "AcDbPolyFaceMeshVertex"
    } else if flags & VTX_POLYGON_MESH != 0 {
        "AcDbPolygonMeshVertex"
    } else {
        "AcDb2dVertex"
    }
}

pub fn dump_vertex(v: &Entity) -> Value {
    let mut m = Map::new();
    for name in VERTEX_DUMP {
        if v.ns.hasattr(name) {
            m.insert(name.into(), v.ns.attr(name).unwrap_or(Value::Null));
        }
    }
    let f = flags_of(v);
    m.insert("is_2d_polyline_vertex".into(), json!(f & (VTX_3D_POLYLINE | VTX_POLYGON_MESH | VTX_POLYFACE) == 0));
    m.insert("is_3d_polyline_vertex".into(), json!(f & VTX_3D_POLYLINE != 0));
    m.insert("is_polygon_mesh_vertex".into(), json!(f & VTX_POLYGON_MESH != 0));
    m.insert("is_poly_face_mesh_vertex".into(), json!(is_polyface_vertex(v)));
    m.insert("is_face_record".into(), json!(is_face_record(v)));
    Value::Object(m)
}

fn raw_indices(record: &Entity) -> Vec<usize> {
    VERTEX_NAMES
        .iter()
        .map(|n| record.ns.get(n, json!(0)).ok().and_then(|v| v.as_i64()).unwrap_or(0))
        .filter(|i| *i != 0)
        .map(|i| (i.abs() - 1) as usize)
        .collect()
}

impl PolyApi {
    pub fn new(def: &EntityDef, vdef: EntityDef, class: Class, attribs: &Map<String, Value>) -> Res<Self> {
        let mut poly = Entity::load(&def.dxftype, def.schema.clone(), &def.mapping, &XTags::empty());
        poly.ns.unprotected_set("owner", Value::Null);
        for (k, v) in attribs {
            if k == "handle" || k == "owner" {
                continue;
            }
            poly.ns.set(k, v.clone()).map_err(ns)?;
        }
        Ok(Self { poly, vertices: Vec::new(), class, vdef })
    }

    fn flags(&self) -> i64 {
        flags_of(&self.poly)
    }

    pub fn mode(&self) -> &'static str {
        graphic::polyline_mode(self.flags())
    }

    fn vertex_flags(&self) -> i64 {
        match self.mode() {
            "AcDb3dPolyline" => VTX_3D_POLYLINE,
            "AcDbPolygonMesh" => VTX_POLYGON_MESH,
            "AcDbPolyFaceMesh" => VTX_FACE_FLAGS,
            _ => 0,
        }
    }

    fn is_2d(&self) -> bool {
        self.flags() & ANY3D == 0
    }

    fn require(&self, class: Class) -> Res<()> {
        if self.class == class {
            Ok(())
        } else {
            Err("AttributeError".into())
        }
    }

    fn set_flag_state(&mut self, flag: i64, state: bool) -> Res<()> {
        let f = self.flags();
        let f = if state { f | flag } else { f & !flag };
        self.poly.ns.set("flags", json!(f)).map_err(ns)
    }

    pub fn close(&mut self, m: bool, n: bool) -> Res<()> {
        self.set_flag_state(CLOSED, m)?;
        self.set_flag_state(MESH_CLOSED_N, n)
    }

    /// `dxf.<key> = value` including the `on_layer_change` /
    /// `on_linetype_change` propagation to all vertices.
    pub fn set_attr(&mut self, key: &str, value: Value) -> Res<()> {
        self.poly.ns.set(key, value).map_err(ns)?;
        if key == "layer" || key == "linetype" {
            let stored = self.poly.ns.attr(key).map_err(ns)?;
            for v in &mut self.vertices {
                v.ns.set(key, stored.clone()).map_err(ns)?;
            }
        }
        Ok(())
    }

    /// `_new_compound_entity("VERTEX", attribs)` on a virtual layout.
    fn new_vertex(&self, attribs: &Map<String, Value>) -> Res<Entity> {
        let mut v = Entity::load("VERTEX", self.vdef.schema.clone(), &self.vdef.mapping, &XTags::empty());
        v.ns.unprotected_set("owner", Value::Null);
        for (k, val) in attribs {
            if k == "handle" || k == "owner" {
                continue;
            }
            v.ns.set(k, val.clone()).map_err(ns)?;
        }
        if !attribs.contains_key("layer") {
            v.ns.set("layer", self.poly.ns.attr("layer").map_err(ns)?).map_err(ns)?;
        }
        v.ns.unprotected_set("owner", self.poly.ns.get("owner", Value::Null).map_err(ns)?);
        v.ns.unprotected_set("paperspace", self.poly.ns.attr("paperspace").map_err(ns)?);
        Ok(v)
    }

    fn build_vertices(&self, points: &[Value], mut attribs: Map<String, Value>) -> Res<Vec<Entity>> {
        let flags = attribs.get("flags").and_then(Value::as_i64).unwrap_or(0) | self.vertex_flags();
        attribs.insert("flags".into(), json!(flags));
        attribs.insert("layer".into(), self.poly.ns.attr("layer").map_err(ns)?);
        if self.poly.ns.hasattr("linetype") {
            attribs.insert("linetype".into(), self.poly.ns.attr("linetype").map_err(ns)?);
        }
        let mut out = Vec::new();
        for p in points {
            attribs.insert("location".into(), vj(to_vec3(p)?));
            out.push(self.new_vertex(&attribs)?);
        }
        Ok(out)
    }

    pub fn append_vertices(&mut self, points: &[Value], attribs: Map<String, Value>) -> Res<()> {
        let built = self.build_vertices(points, attribs)?;
        self.vertices.extend(built);
        Ok(())
    }

    pub fn append_formatted_vertices(&mut self, points: &[Value], format: &str, attribs: Map<String, Value>) -> Res<()> {
        let mut attribs = attribs;
        let flags = attribs.get("flags").and_then(Value::as_i64).unwrap_or(0) | self.vertex_flags();
        attribs.insert("flags".into(), json!(flags));
        attribs.insert("layer".into(), self.poly.ns.attr("layer").map_err(ns)?);
        if self.poly.ns.hasattr("linetype") {
            attribs.insert("linetype".into(), self.poly.ns.attr("linetype").map_err(ns)?);
        }
        for point in points {
            let data = point.as_array().ok_or("TypeError")?;
            let mut a = vertex_attribs(data, format)?;
            for (k, v) in &attribs {
                a.insert(k.clone(), v.clone());
            }
            let v = self.new_vertex(&a)?;
            self.vertices.push(v);
        }
        Ok(())
    }

    pub fn insert_vertices(&mut self, pos: i64, points: &[Value], attribs: Map<String, Value>) -> Res<()> {
        let built = self.build_vertices(points, attribs)?;
        let (at, _) = slice_bounds(self.vertices.len(), Some(pos), Some(pos));
        self.vertices.splice(at..at, built);
        Ok(())
    }

    fn has_arc(&self) -> bool {
        self.is_2d()
            && self.vertices.iter().any(|v| {
                v.ns.hasattr("bulge") && v.ns.attr("bulge").ok().is_some_and(|b| truthy(&b))
            })
    }

    fn has_width(&self) -> bool {
        if !self.is_2d() {
            return false;
        }
        let set = |e: &Entity, k: &str| e.ns.hasattr(k) && e.ns.attr(k).ok().is_some_and(|v| truthy(&v));
        if set(&self.poly, "default_start_width") || set(&self.poly, "default_end_width") {
            return true;
        }
        self.vertices.iter().any(|v| set(v, "start_width") || set(v, "end_width"))
    }

    pub fn points(&self) -> Res<Vec<Vec3>> {
        self.vertices.iter().map(|v| attr_vec(v, "location")).collect()
    }

    pub fn points_in_wcs(&self) -> Res<Vec<Vec3>> {
        let points = self.points()?;
        if !self.is_2d() {
            return Ok(points);
        }
        let elevation = attr_vec(&self.poly, "elevation")?.z;
        let points: Vec<Vec3> = if elevation != 0.0 {
            points.into_iter().map(|p| Vec3::from_xyz(p.x, p.y, elevation)).collect()
        } else {
            points
        };
        let extrusion = attr_vec(&self.poly, "extrusion")?;
        if Vec3::from_xyz(0.0, 0.0, 1.0).isclose(extrusion, 1e-9, 1e-12) {
            return Ok(points);
        }
        if extrusion.magnitude() == 0.0 {
            return Err("ZeroDivisionError".into());
        }
        let ocs = Ocs::new(extrusion);
        Ok(points.into_iter().map(|p| ocs.to_wcs(p)).collect())
    }

    // -- polymesh --

    fn mesh_index(&self, m: i64, n: i64) -> Res<usize> {
        let m_count = self.poly.ns.attr("m_count").map_err(ns)?.as_i64().unwrap_or(0);
        let n_count = self.poly.ns.attr("n_count").map_err(ns)?.as_i64().unwrap_or(0);
        if 0 <= m && m < m_count && 0 <= n && n < n_count {
            return Ok((m * n_count + n) as usize);
        }
        Err("DXFIndexError".into())
    }

    pub fn get_mesh_vertex(&self, m: i64, n: i64) -> Res<&Entity> {
        self.require(Class::Polymesh)?;
        let idx = self.mesh_index(m, n)?;
        self.vertices.get(idx).ok_or_else(|| "IndexError".to_string())
    }

    pub fn set_mesh_vertex(&mut self, m: i64, n: i64, point: &Value, attribs: Map<String, Value>) -> Res<()> {
        self.require(Class::Polymesh)?;
        let idx = self.mesh_index(m, n)?;
        let mut attribs = attribs;
        attribs.insert("location".into(), point.clone());
        let v = self.vertices.get_mut(idx).ok_or("IndexError")?;
        for (k, val) in attribs {
            v.ns.set(&k, val).map_err(ns)?;
        }
        Ok(())
    }

    /// `MeshVertexCache(mesh)`: row-major consumption of the vertex list.
    fn cache_index(&self, m: i64, n: i64) -> Res<usize> {
        self.require(Class::Polymesh)?;
        let m_count = self.poly.ns.attr("m_count").map_err(ns)?.as_i64().unwrap_or(0);
        let n_count = self.poly.ns.attr("n_count").map_err(ns)?.as_i64().unwrap_or(0);
        if m_count.max(0) * n_count.max(0) > self.vertices.len() as i64 {
            return Err("StopIteration".into());
        }
        if 0 <= m && m < m_count && 0 <= n && n < n_count {
            return Ok((m * n_count + n) as usize);
        }
        Err("DXFIndexError".into())
    }

    // -- polyface --

    fn split_faces(&mut self) -> Res<(Vec<Option<Entity>>, Vec<Face>)> {
        let mut mesh = Vec::new();
        let mut faces = Vec::new();
        for v in std::mem::take(&mut self.vertices) {
            if is_polyface_vertex(&v) {
                mesh.push(Some(v));
            } else {
                faces.push(Face { indices: raw_indices(&v), record: v });
            }
        }
        Ok((mesh, faces))
    }

    fn rebuild(&mut self, mut arena: Vec<Option<Entity>>, faces: Vec<Face>, precision: i64) -> Res<()> {
        let mut order: Vec<usize> = Vec::new();
        let mut mapping: HashMap<[u64; 3], usize> = HashMap::new();
        let mut records = Vec::new();
        for mut face in faces {
            for (pos, &vi) in face.indices.iter().enumerate().take(4) {
                let vertex = arena.get(vi).and_then(|v| v.as_ref()).ok_or("IndexError")?;
                let loc = attr_vec(vertex, "location")?;
                let key = [round_key(loc.x, precision), round_key(loc.y, precision), round_key(loc.z, precision)];
                let index = *mapping.entry(key).or_insert_with(|| {
                    order.push(vi);
                    order.len() - 1
                });
                let name = VERTEX_NAMES[pos];
                let old = face.record.ns.get(name, json!(0)).map_err(ns)?.as_i64().unwrap_or(0);
                let sign = if old < 0 { -1 } else { 1 };
                face.record.ns.set(name, json!((index as i64 + 1) * sign)).map_err(ns)?;
            }
            records.push(face.record);
        }
        let nvertices = order.len() as i64;
        let nfaces = records.len() as i64;
        let mut out: Vec<Entity> = order.iter().map(|&vi| arena[vi].take().expect("unique")).collect();
        out.extend(records);
        self.vertices = out;
        self.poly.ns.set("m_count", json!(nvertices)).map_err(ns)?;
        self.poly.ns.set("n_count", json!(nfaces)).map_err(ns)
    }

    pub fn append_faces(&mut self, faces: &[Vec<Value>], attribs: Map<String, Value>) -> Res<()> {
        self.require(Class::Polyface)?;
        let backup = self.vertices.clone();
        let result = (|| {
            let (mut arena, mut face_list) = self.split_faces()?;
            for points in faces {
                let index = arena.len();
                let mut va = Map::new();
                va.insert("flags".into(), json!(self.vertex_flags()));
                va.insert("layer".into(), self.poly.ns.get("layer", json!("0")).map_err(ns)?);
                for p in points {
                    va.insert("location".into(), p.clone());
                    arena.push(Some(self.new_vertex(&va)?));
                }
                let mut ra = attribs.clone();
                ra.insert("flags".into(), json!(VTX_FACE_FLAGS - VTX_POLYGON_MESH));
                ra.insert("location".into(), json!([0.0, 0.0, 0.0]));
                let record = self.new_vertex(&ra)?;
                face_list.push(Face { record, indices: (index..index + points.len()).collect() });
            }
            self.rebuild(arena, face_list, 6)
        })();
        if result.is_err() {
            self.vertices = backup;
        }
        result
    }

    pub fn optimize(&mut self, precision: i64) -> Res<()> {
        self.require(Class::Polyface)?;
        let backup = self.vertices.clone();
        let (arena, faces) = self.split_faces()?;
        let result = self.rebuild(arena, faces, precision);
        if result.is_err() {
            self.vertices = backup;
        }
        result
    }

    fn indexed_faces(&self) -> Res<(Vec<&Entity>, Vec<(&Entity, Vec<usize>)>)> {
        self.require(Class::Polyface)?;
        let mut mesh = Vec::new();
        let mut faces = Vec::new();
        for v in &self.vertices {
            if is_polyface_vertex(v) {
                mesh.push(v);
            } else {
                faces.push((v, raw_indices(v)));
            }
        }
        Ok((mesh, faces))
    }

    // -- transform / export / audit --

    pub fn transform(&mut self, m: &Matrix44) -> Res<()> {
        if !self.is_2d() {
            for v in &mut self.vertices {
                if is_face_record(v) {
                    continue;
                }
                let l = attr_vec(v, "location")?;
                let t = m.transform(l.x, l.y, l.z);
                v.ns.set("location", json!(t)).map_err(ns)?;
            }
            return Ok(());
        }
        let extrusion = attr_vec(&self.poly, "extrusion")?;
        let ocs = OcsTransform::from_extrusion(extrusion, m).map_err(|e| e.name().to_string())?;
        if !ocs.scale_uniform && self.has_arc() {
            return Err("NonUniformScalingError".into());
        }
        let z_axis = if self.poly.ns.hasattr("elevation") { Some(attr_vec(&self.poly, "elevation")?.z) } else { None };
        let mut locs = Vec::new();
        for v in &self.vertices {
            let mut l = attr_vec(v, "location")?;
            if let Some(z) = z_axis {
                l.z = z;
            }
            locs.push(ocs.transform_vertex(l));
        }
        if let Some(first) = locs.first() {
            self.poly.ns.set("elevation", json!([0.0, 0.0, first.z])).map_err(ns)?;
        }
        for (v, loc) in self.vertices.iter_mut().zip(&locs) {
            v.ns.set("location", vj(*loc)).map_err(ns)?;
            for key in ["start_width", "end_width"] {
                if v.ns.hasattr(key) {
                    let w = ocs.transform_width(attr_f64(v, key)?);
                    v.ns.set(key, json!(w)).map_err(ns)?;
                }
            }
        }
        for key in ["default_start_width", "default_end_width"] {
            if self.poly.ns.hasattr(key) {
                let w = ocs.transform_width(attr_f64(&self.poly, key)?);
                self.poly.ns.set(key, json!(w)).map_err(ns)?;
            }
        }
        if self.poly.ns.hasattr("thickness") {
            let t = ocs.transform_thickness(attr_f64(&self.poly, "thickness")?);
            self.poly.ns.set("thickness", json!(t)).map_err(ns)?;
        }
        self.poly.ns.set("extrusion", vj(ocs.new_extrusion())).map_err(ns)
    }

    pub fn export(&self, version: &str) -> Res<Vec<Value>> {
        let entity_sub = SubDef { marker: Some("AcDbEntity".into()), attrs: ENTITY_ATTRS.iter().map(|s| s.to_string()).collect() };
        let base = SubDef { marker: None, attrs: vec![] };
        let defs = [base.clone(), entity_sub.clone(), SubDef { marker: Some(self.mode().into()), attrs: vec![] }];
        let mut out = self.poly.export(&defs, version, true)?;
        out.push(json!(["tag", 66, 1]));
        let names: Vec<String> = POLYLINE_ATTRS.iter().map(|s| s.to_string()).collect();
        out.extend(pipeline::export_attribs(&self.poly.ns.schema_clone(), &self.poly.ns.values_clone(), &names, version, true)?);
        for v in &self.vertices {
            let face = is_face_record(v);
            let marker = if face { "AcDbFaceRecord" } else { "AcDbVertex" };
            let defs = [base.clone(), entity_sub.clone(), SubDef { marker: Some(marker.into()), attrs: vec![] }];
            out.extend(v.export(&defs, version, true)?);
            if !face && version > DXF12 {
                out.push(json!(["tag", 100, vertex_marker(flags_of(v))]));
            }
            let names: Vec<String> = VERTEX_ATTRS.iter().map(|s| s.to_string()).collect();
            out.extend(pipeline::export_attribs(&v.ns.schema_clone(), &v.ns.values_clone(), &names, version, true)?);
        }
        // A virtual entity has no handle/owner: Python writes `str(None)`.
        for tag in &mut out {
            let code = tag.get(1).and_then(Value::as_i64);
            if matches!(code, Some(5) | Some(330)) && tag.get(0).and_then(Value::as_str) == Some("tag") {
                tag[2] = json!("None");
            }
        }
        Ok(out)
    }

    /// `Polyline.audit` without document: vertex owner and layer repair.
    pub fn audit(&mut self) -> Res<()> {
        let owner = self.poly.ns.get("handle", Value::Null).map_err(ns)?;
        let layer = self.poly.ns.attr("layer").map_err(ns)?;
        for v in &mut self.vertices {
            if v.ns.get("owner", Value::Null).map_err(ns)? != owner {
                v.ns.unprotected_set("owner", owner.clone());
            }
            if v.ns.attr("layer").map_err(ns)? != layer {
                v.ns.set("layer", layer.clone()).map_err(ns)?;
            }
        }
        Ok(())
    }

    fn state(&self) -> Res<Value> {
        let f = self.flags();
        Ok(json!({
            "flags": f,
            "mode": self.mode(),
            "is_2d_polyline": self.is_2d(),
            "is_3d_polyline": f & POLYLINE_3D != 0,
            "is_polygon_mesh": f & POLYMESH != 0,
            "is_poly_face_mesh": f & POLYFACE != 0,
            "is_closed": f & CLOSED != 0,
            "is_m_closed": f & CLOSED != 0,
            "is_n_closed": f & MESH_CLOSED_N != 0,
            "has_arc": self.has_arc(),
            "has_width": self.has_width(),
            "len": self.vertices.len(),
            "m_count": self.poly.ns.attr("m_count").map_err(ns)?,
            "n_count": self.poly.ns.attr("n_count").map_err(ns)?,
            "vertex_flags": self.vertex_flags(),
        }))
    }
}

fn points_of(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn opt_i64(step: &Value, key: &str) -> Option<i64> {
    step.get(key).and_then(Value::as_i64)
}

fn pos_pair(step: &Value) -> Res<(i64, i64)> {
    let a = step["pos"].as_array().ok_or("TypeError")?;
    Ok((a[0].as_i64().ok_or("TypeError")?, a[1].as_i64().ok_or("TypeError")?))
}

fn version_of(step: &Value) -> &str {
    step.get("writer_version").and_then(Value::as_str).unwrap_or(DXF12)
}

fn run_step(api: &mut PolyApi, step: &Value) -> Res<Value> {
    let op = step.get("op").and_then(Value::as_str).unwrap_or("?");
    let attribs = attribs_of(step.get("dxfattribs").unwrap_or(&Value::Null));
    match op {
        "state" => api.state(),
        "vertices" => Ok(Value::Array(api.vertices.iter().map(dump_vertex).collect())),
        "points" => {
            let pts = api.points()?;
            let (a, b) = slice_bounds(pts.len(), opt_i64(step, "start"), opt_i64(step, "stop"));
            Ok(Value::Array(pts[a..b].iter().map(|p| vj(*p)).collect()))
        }
        "points_wcs" => Ok(Value::Array(api.points_in_wcs()?.into_iter().map(vj).collect())),
        "append_vertices" => api.append_vertices(&points_of(&step["points"]), attribs).map(|_| Value::Null),
        "append_formatted" => {
            let fmt = step.get("format").and_then(Value::as_str).unwrap_or("xy");
            api.append_formatted_vertices(&points_of(&step["points"]), fmt, attribs).map(|_| Value::Null)
        }
        "append_vertex" => api.append_vertices(std::slice::from_ref(&step["point"]), attribs).map(|_| Value::Null),
        "insert_vertices" => {
            api.insert_vertices(opt_i64(step, "pos").ok_or("TypeError")?, &points_of(&step["points"]), attribs).map(|_| Value::Null)
        }
        "get_vertex" => {
            let i = py_index(api.vertices.len(), opt_i64(step, "index").ok_or("TypeError")?)?;
            Ok(dump_vertex(&api.vertices[i]))
        }
        "slice_vertices" => {
            let (a, b) = slice_bounds(api.vertices.len(), opt_i64(step, "start"), opt_i64(step, "stop"));
            Ok(Value::Array(api.vertices[a..b].iter().map(dump_vertex).collect()))
        }
        "del_vertex" => {
            let i = py_index(api.vertices.len(), opt_i64(step, "index").ok_or("TypeError")?)?;
            api.vertices.remove(i);
            Ok(Value::Null)
        }
        "del_slice" => {
            let (a, b) = slice_bounds(api.vertices.len(), opt_i64(step, "start"), opt_i64(step, "stop"));
            api.vertices.drain(a..b);
            Ok(Value::Null)
        }
        "set_attr" => api.set_attr(step["key"].as_str().ok_or("TypeError")?, step["value"].clone()).map(|_| Value::Null),
        "m_close" => api.set_flag_state(CLOSED, truthy(step.get("status").unwrap_or(&json!(true)))).map(|_| Value::Null),
        "n_close" => api.set_flag_state(MESH_CLOSED_N, truthy(step.get("status").unwrap_or(&json!(true)))).map(|_| Value::Null),
        "close" => api
            .close(truthy(step.get("m").unwrap_or(&json!(true))), truthy(step.get("n").unwrap_or(&json!(false))))
            .map(|_| Value::Null),
        "cast_class" => Ok(json!(match api.mode() {
            "AcDbPolyFaceMesh" => Class::Polyface.name(),
            "AcDbPolygonMesh" => Class::Polymesh.name(),
            _ => Class::Polyline.name(),
        })),
        "set_mesh_vertex" => {
            let (m, n) = pos_pair(step)?;
            api.set_mesh_vertex(m, n, &step["point"], attribs).map(|_| Value::Null)
        }
        "get_mesh_vertex" => {
            let (m, n) = pos_pair(step)?;
            api.get_mesh_vertex(m, n).map(dump_vertex)
        }
        "cache_get" => {
            let (m, n) = pos_pair(step)?;
            let idx = api.cache_index(m, n)?;
            Ok(vj(attr_vec(&api.vertices[idx], "location")?))
        }
        "cache_set" => {
            let (m, n) = pos_pair(step)?;
            let idx = api.cache_index(m, n)?;
            api.vertices[idx].ns.set("location", step["location"].clone()).map_err(ns)?;
            Ok(Value::Null)
        }
        "append_face" => {
            api.append_faces(&[points_of(&step["face"])], attribs).map(|_| Value::Null)
        }
        "append_faces" => {
            let faces: Vec<Vec<Value>> = points_of(&step["faces"]).iter().map(points_of).collect();
            api.append_faces(&faces, attribs).map(|_| Value::Null)
        }
        "optimize" => api.optimize(opt_i64(step, "precision").unwrap_or(6)).map(|_| Value::Null),
        "faces" => {
            let (mesh, faces) = api.indexed_faces()?;
            let mut out = Vec::new();
            for (record, indices) in faces {
                let mut face = Vec::new();
                for i in indices {
                    face.push(dump_vertex(mesh.get(i).ok_or("IndexError")?));
                }
                face.push(dump_vertex(record));
                out.push(Value::Array(face));
            }
            Ok(Value::Array(out))
        }
        "indexed_faces" => {
            let (mesh, faces) = api.indexed_faces()?;
            let mut proxies = Vec::new();
            for (record, indices) in &faces {
                let mut pts = Vec::new();
                for i in indices {
                    pts.push(vj(attr_vec(mesh.get(*i).ok_or("IndexError")?, "location")?));
                }
                proxies.push(json!({"indices": indices, "len": indices.len(), "points": pts, "record": dump_vertex(record)}));
            }
            Ok(json!({"vertices": mesh.iter().map(|v| dump_vertex(v)).collect::<Vec<_>>(), "faces": proxies}))
        }
        "face_edge_visible" | "face_vertex" => {
            let (mesh, faces) = api.indexed_faces()?;
            let (record, indices) = faces.get(opt_i64(step, "face").ok_or("TypeError")? as usize).ok_or("IndexError")?;
            let pos = opt_i64(step, "pos").ok_or("TypeError")?;
            if op == "face_vertex" {
                let i = indices.get(py_index(indices.len(), pos)?).copied().unwrap_or(0);
                return Ok(dump_vertex(mesh.get(i).ok_or("IndexError")?));
            }
            let name = VERTEX_NAMES[py_index(4, pos)?];
            let value = record.ns.attr(name).map_err(ns)?;
            if value.is_null() {
                return Err("TypeError".into());
            }
            Ok(json!(value.as_f64().unwrap_or(0.0) > 0.0))
        }
        "format" => {
            let i = py_index(api.vertices.len(), opt_i64(step, "index").ok_or("TypeError")?)?;
            vertex_format(&api.vertices[i], step["format"].as_str().unwrap_or("xyz"))
        }
        "vertex_attribs" => {
            let data = points_of(&step["data"]);
            vertex_attribs(&data, step.get("format").and_then(Value::as_str).unwrap_or("xyseb")).map(Value::Object)
        }
        "export" => api.export(version_of(step)).map(Value::Array),
        "transform" => {
            let values: Vec<f64> = points_of(&step["matrix"]).iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
            let m = Matrix44::from_slice(&values).map_err(|e| e.to_string())?;
            api.transform(&m)?;
            Ok(json!({
                "vertices": api.vertices.iter().map(dump_vertex).collect::<Vec<_>>(),
                "elevation": api.poly.ns.attr("elevation").map_err(ns)?,
                "extrusion": api.poly.ns.attr("extrusion").map_err(ns)?,
                "thickness": api.poly.ns.attr("thickness").map_err(ns)?,
            }))
        }
        "audit" => {
            api.audit()?;
            Ok(Value::Array(api.vertices.iter().map(|v| json!({"owner": v.ns.get("owner", Value::Null).unwrap_or(Value::Null), "layer": v.ns.attr("layer").unwrap_or(Value::Null)})).collect()))
        }
        _ => Err(format!("unknown poly op: {op}")),
    }
}

/// Mirrors `add_polyline2d/3d`, `add_polymesh`, `add_polyface`.
fn create(def: &EntityDef, vdef: EntityDef, spec: &Value) -> Res<PolyApi> {
    let kind = spec["kind"].as_str().ok_or("TypeError")?;
    let mut attribs = attribs_of(spec.get("dxfattribs").unwrap_or(&Value::Null));
    let or_flag = |attribs: &mut Map<String, Value>, flag: i64| {
        let f = attribs.get("flags").and_then(Value::as_i64).unwrap_or(0) | flag;
        attribs.insert("flags".into(), json!(f));
    };
    match kind {
        "polyline2d" | "polyline3d" => {
            if kind == "polyline3d" {
                or_flag(&mut attribs, POLYLINE_3D);
            }
            let mut api = PolyApi::new(def, vdef, Class::Polyline, &attribs)?;
            api.close(truthy(spec.get("close").unwrap_or(&Value::Null)), false)?;
            let points = points_of(&spec["points"]);
            match spec.get("format").and_then(Value::as_str) {
                Some(fmt) => api.append_formatted_vertices(&points, fmt, Map::new())?,
                None => api.append_vertices(&points, Map::new())?,
            }
            Ok(api)
        }
        "polymesh" => {
            or_flag(&mut attribs, POLYMESH);
            let size = spec.get("size").and_then(Value::as_array).cloned().unwrap_or_else(|| vec![json!(3), json!(3)]);
            let m = size[0].as_i64().unwrap_or(3).max(2);
            let n = size[1].as_i64().unwrap_or(3).max(2);
            attribs.insert("m_count".into(), json!(m));
            attribs.insert("n_count".into(), json!(n));
            let m_close = attribs.remove("m_close").is_some_and(|v| truthy(&v));
            let n_close = attribs.remove("n_close").is_some_and(|v| truthy(&v));
            let mut api = PolyApi::new(def, vdef, Class::Polymesh, &attribs)?;
            let points = vec![json!([0, 0, 0]); (m * n) as usize];
            api.append_vertices(&points, Map::new())?;
            api.close(m_close, n_close)?;
            Ok(api)
        }
        "polyface" => {
            or_flag(&mut attribs, POLYFACE);
            let m_close = attribs.remove("m_close").is_some_and(|v| truthy(&v));
            let n_close = attribs.remove("n_close").is_some_and(|v| truthy(&v));
            let mut api = PolyApi::new(def, vdef, Class::Polyface, &attribs)?;
            api.close(m_close, n_close)?;
            Ok(api)
        }
        other => Err(format!("unknown poly kind: {other}")),
    }
}

/// Runs one `ty: "poly"` case: `create` spec plus `steps`.
pub fn run_case(case: &Value) -> Value {
    let built = EntityDef::from_case(case)
        .and_then(|def| EntityDef::from_vertex_case(case).and_then(|vdef| create(&def, vdef, &case["create"])));
    let mut api = match built {
        Ok(a) => a,
        Err(e) => return json!({"error": e}),
    };
    let steps = case.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
    Value::Array(
        steps
            .iter()
            .map(|s| match run_step(&mut api, s) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            })
            .collect(),
    )
}
