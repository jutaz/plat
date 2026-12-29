//! Port of `addons/pycsg.py` driven by explicit polygon (vertex) lists.
//! `CSG(mesh)` / `CSG.mesh()` need `render.MeshBuilder` and are not ported.
//!
//! `Polygon::cloned` recomputes the plane from the vertices like the oracle's
//! `Polygon.clone()` (after a flip the recomputed plane can differ in the last
//! bits from the flipped one), so `Polygon` deliberately has no `Clone` derive.

use crate::pyerr::{PyErr, PyResult};
use dxf_math::construct2d::MathError;
use dxf_math::construct3d::{best_fit_normal, normal_vector_3p};
use dxf_math::Vec3;

pub const PLANE_EPSILON: f64 = 1e-5;

const COPLANAR: u8 = 0;
const FRONT: u8 = 1;
const BACK: u8 = 2;
const SPANNING: u8 = 3;

fn map_err(e: MathError) -> PyErr {
    match e {
        MathError::ZeroDivision => PyErr::ZeroDivision,
        MathError::Value => PyErr::Value,
        MathError::Intersection => PyErr::Value,
        MathError::Assertion => PyErr::Assertion,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Plane {
    pub normal: Vec3,
    pub w: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    CoplanarFront,
    CoplanarBack,
    Front,
    Back,
}

#[derive(Debug)]
pub struct Polygon {
    pub vertices: Vec<Vec3>,
    pub plane: Plane,
    pub meshid: i64,
}

impl Plane {
    pub fn from_points(a: Vec3, b: Vec3, c: Vec3) -> PyResult<Plane> {
        let n = normal_vector_3p(a, b, c).map_err(map_err)?;
        Ok(Plane { normal: n, w: n.dot(a) })
    }

    pub fn flip(&mut self) {
        self.normal = self.normal.neg();
        self.w = -self.w;
    }

    pub fn split_polygon(&self, polygon: Polygon) -> PyResult<Vec<(Side, Polygon)>> {
        let mut polygon_type = COPLANAR;
        let mut types = Vec::with_capacity(polygon.vertices.len());
        for v in &polygon.vertices {
            let distance = self.normal.dot(*v) - self.w;
            let t = if distance < -PLANE_EPSILON {
                BACK
            } else if distance > PLANE_EPSILON {
                FRONT
            } else {
                COPLANAR
            };
            polygon_type |= t;
            types.push(t);
        }
        match polygon_type {
            COPLANAR => {
                let side = if self.normal.dot(polygon.plane.normal) > 0.0 { Side::CoplanarFront } else { Side::CoplanarBack };
                Ok(vec![(side, polygon)])
            }
            FRONT => Ok(vec![(Side::Front, polygon)]),
            BACK => Ok(vec![(Side::Back, polygon)]),
            _ => {
                debug_assert_eq!(polygon_type, SPANNING);
                let mut front_v = Vec::new();
                let mut back_v = Vec::new();
                let n = polygon.vertices.len();
                for i in 0..n {
                    let j = (i + 1) % n;
                    let (ti, tj) = (types[i], types[j]);
                    let (vi, vj) = (polygon.vertices[i], polygon.vertices[j]);
                    if ti != BACK {
                        front_v.push(vi);
                    }
                    if ti != FRONT {
                        back_v.push(vi);
                    }
                    if (ti | tj) == SPANNING {
                        let denom = self.normal.dot(vj - vi);
                        if denom == 0.0 {
                            return Err(PyErr::ZeroDivision);
                        }
                        let t = (self.w - self.normal.dot(vi)) / denom;
                        let p = vi.lerp(vj, t);
                        front_v.push(p);
                        back_v.push(p);
                    }
                }
                let mut out = Vec::new();
                if front_v.len() >= 3 {
                    out.push((Side::Front, Polygon::new(front_v, polygon.meshid)?));
                }
                if back_v.len() >= 3 {
                    out.push((Side::Back, Polygon::new(back_v, polygon.meshid)?));
                }
                Ok(out)
            }
        }
    }
}

impl Polygon {
    pub fn new(vertices: Vec<Vec3>, meshid: i64) -> PyResult<Polygon> {
        if vertices.len() < 3 {
            return Err(PyErr::Index);
        }
        let normal = match normal_vector_3p(vertices[0], vertices[1], vertices[2]) {
            Ok(n) => n,
            Err(MathError::ZeroDivision) => best_fit_normal(&vertices).map_err(map_err)?,
            Err(e) => return Err(map_err(e)),
        };
        let w = normal.dot(vertices[0]);
        Ok(Polygon { vertices, plane: Plane { normal, w }, meshid })
    }

    pub fn cloned(&self) -> PyResult<Polygon> {
        Polygon::new(self.vertices.clone(), self.meshid)
    }

    pub fn flip(&mut self) {
        self.vertices.reverse();
        self.plane.flip();
    }
}

pub fn clone_all(polygons: &[Polygon]) -> PyResult<Vec<Polygon>> {
    polygons.iter().map(Polygon::cloned).collect()
}

#[derive(Debug, Default)]
pub struct BspNode {
    pub plane: Option<Plane>,
    pub front: Option<Box<BspNode>>,
    pub back: Option<Box<BspNode>>,
    pub polygons: Vec<Polygon>,
}

impl BspNode {
    pub fn new(polygons: Vec<Polygon>) -> PyResult<BspNode> {
        let mut node = BspNode::default();
        if !polygons.is_empty() {
            node.build(polygons)?;
        }
        Ok(node)
    }

    pub fn cloned(&self) -> PyResult<BspNode> {
        Ok(BspNode {
            plane: self.plane,
            front: self.front.as_ref().map(|n| n.cloned().map(Box::new)).transpose()?,
            back: self.back.as_ref().map(|n| n.cloned().map(Box::new)).transpose()?,
            polygons: clone_all(&self.polygons)?,
        })
    }

    pub fn invert(&mut self) -> PyResult<()> {
        for p in &mut self.polygons {
            p.flip();
        }
        self.plane.as_mut().ok_or(PyErr::Assertion)?.flip();
        if let Some(f) = self.front.as_mut() {
            f.invert()?;
        }
        if let Some(b) = self.back.as_mut() {
            b.invert()?;
        }
        std::mem::swap(&mut self.front, &mut self.back);
        Ok(())
    }

    pub fn clip_polygons(&self, polygons: Vec<Polygon>) -> PyResult<Vec<Polygon>> {
        let Some(plane) = self.plane else {
            return Ok(polygons);
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        for polygon in polygons {
            for (side, p) in plane.split_polygon(polygon)? {
                match side {
                    Side::CoplanarFront | Side::Front => front.push(p),
                    Side::CoplanarBack | Side::Back => back.push(p),
                }
            }
        }
        if let Some(f) = &self.front {
            front = f.clip_polygons(front)?;
        }
        back = match &self.back {
            Some(b) => b.clip_polygons(back)?,
            None => Vec::new(),
        };
        front.extend(back);
        Ok(front)
    }

    pub fn clip_to(&mut self, bsp: &BspNode) -> PyResult<()> {
        let polys = std::mem::take(&mut self.polygons);
        self.polygons = bsp.clip_polygons(polys)?;
        if let Some(f) = self.front.as_mut() {
            f.clip_to(bsp)?;
        }
        if let Some(b) = self.back.as_mut() {
            b.clip_to(bsp)?;
        }
        Ok(())
    }

    /// Consumes the node's polygons (the oracle's `all_polygons()` aliases them,
    /// and every caller discards the tree afterwards).
    pub fn into_all_polygons(self) -> Vec<Polygon> {
        let mut out = self.polygons;
        if let Some(f) = self.front {
            out.extend(f.into_all_polygons());
        }
        if let Some(b) = self.back {
            out.extend(b.into_all_polygons());
        }
        out
    }

    pub fn all_polygons(&self) -> PyResult<Vec<Polygon>> {
        let mut out = clone_shallow(&self.polygons);
        if let Some(f) = &self.front {
            out.extend(f.all_polygons()?);
        }
        if let Some(b) = &self.back {
            out.extend(b.all_polygons()?);
        }
        Ok(out)
    }

    pub fn build(&mut self, polygons: Vec<Polygon>) -> PyResult<()> {
        if polygons.is_empty() {
            return Ok(());
        }
        let mut it = polygons.into_iter();
        let first = it.next().expect("non-empty");
        if self.plane.is_none() {
            self.plane = Some(first.plane);
        }
        let plane = self.plane.expect("plane");
        self.polygons.push(first);
        let mut front = Vec::new();
        let mut back = Vec::new();
        for poly in it {
            for (side, p) in plane.split_polygon(poly)? {
                match side {
                    Side::CoplanarFront | Side::CoplanarBack => self.polygons.push(p),
                    Side::Front => front.push(p),
                    Side::Back => back.push(p),
                }
            }
        }
        if !front.is_empty() {
            self.front.get_or_insert_with(Default::default).build(front)?;
        }
        if !back.is_empty() {
            self.back.get_or_insert_with(Default::default).build(back)?;
        }
        Ok(())
    }
}

/// Bitwise copy of polygons without recomputing the plane (a Python list copy
/// shares the objects; the copies here are only read or consumed).
fn clone_shallow(polygons: &[Polygon]) -> Vec<Polygon> {
    polygons
        .iter()
        .map(|p| Polygon { vertices: p.vertices.clone(), plane: p.plane, meshid: p.meshid })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsgOp {
    Union,
    Subtract,
    Intersect,
}

pub fn csg_inverse(polygons: &[Polygon]) -> PyResult<Vec<Polygon>> {
    let mut out = clone_all(polygons)?;
    for p in &mut out {
        p.flip();
    }
    Ok(out)
}

pub fn csg_op(op: CsgOp, this: &[Polygon], other: &[Polygon]) -> PyResult<Vec<Polygon>> {
    let mut a = BspNode::new(clone_all(this)?)?;
    let mut b = BspNode::new(clone_all(other)?)?;
    match op {
        CsgOp::Union => {
            a.clip_to(&b)?;
            b.clip_to(&a)?;
            b.invert()?;
            b.clip_to(&a)?;
            b.invert()?;
            a.build(b.into_all_polygons())?;
        }
        CsgOp::Subtract => {
            a.invert()?;
            a.clip_to(&b)?;
            b.clip_to(&a)?;
            b.invert()?;
            b.clip_to(&a)?;
            b.invert()?;
            a.build(b.into_all_polygons())?;
            a.invert()?;
        }
        CsgOp::Intersect => {
            a.invert()?;
            b.clip_to(&a)?;
            b.invert()?;
            a.clip_to(&b)?;
            b.clip_to(&a)?;
            a.build(b.into_all_polygons())?;
            a.invert()?;
        }
    }
    Ok(a.into_all_polygons())
}
