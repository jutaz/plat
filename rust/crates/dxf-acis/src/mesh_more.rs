//! JSON bridge for the `PolyhedronFaceBuilder` structure checks of test_532 and
//! `AcisCache.from_dxf_entity` (545).

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::entities::{self, Kind, Model, Val};
use crate::mesh::PolyhedronFaceBuilder;
use dxf_math::Vec3;
use dxf_render::mesh as rm;

type R<T> = Result<T, &'static str>;

fn ordered_set(items: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut seen = HashSet::new();
    items.filter(|i| seen.insert(*i)).collect()
}

struct Facts {
    coedges: Vec<usize>,
    edges: Vec<usize>,
    vertices: Vec<usize>,
    points: Vec<usize>,
}

fn collect(m: &Model, faces: &[usize]) -> R<Facts> {
    let mut coedges = vec![];
    let mut edges = vec![];
    let mut vertices = vec![];
    let mut points = vec![];
    for &f in faces {
        let lp = m.get_ref(f, "loop")?.ok_or("AttributeError")?;
        for c in m.coedges(lp)? {
            coedges.push(c);
            let e = m.get_ref(c, "edge")?.ok_or("AttributeError")?;
            edges.push(e);
            for name in ["start_vertex", "end_vertex"] {
                let v = m.get_ref(e, name)?.ok_or("AttributeError")?;
                vertices.push(v);
                points.push(m.get_ref(v, "point")?.ok_or("AttributeError")?);
            }
        }
    }
    Ok(Facts {
        coedges: ordered_set(coedges.into_iter()),
        edges: ordered_set(edges.into_iter()),
        vertices: ordered_set(vertices.into_iter()),
        points: ordered_set(points.into_iter()),
    })
}

fn bool_of(m: &Model, e: usize, name: &str) -> R<bool> {
    match m.get(e, name)? {
        Val::Bool(b) => Ok(b),
        _ => Err("TypeError"),
    }
}

fn disjoint(a: &[usize], b: &[usize]) -> bool {
    let s: HashSet<usize> = a.iter().copied().collect();
    !b.iter().any(|x| s.contains(x))
}

/// test_532 `TestPolyhedronFaceBuilder` on `forms.cube()`.
fn builder_case(_spec: &Value) -> R<Value> {
    let mut m = Model::default();
    let builder = PolyhedronFaceBuilder::new(&rm::cube(true))?;
    let faces = builder.acis_faces(&mut m)?;
    let f = collect(&m, &faces)?;

    let mut planes = HashSet::new();
    let mut all_plane_surfaces = true;
    let mut single_loop = true;
    for &face in &faces {
        let s = m.get_ref(face, "surface")?;
        planes.extend(s);
        all_plane_surfaces &= s.map(|s| m.ents[s].kind == Kind::Plane).unwrap_or(false);
        let lp = m.get_ref(face, "loop")?.ok_or("AttributeError")?;
        single_loop &= m.get_ref(lp, "next_loop")?.is_none();
    }

    let mut loop_set = true;
    let mut partner_ok = true;
    for &c in &f.coedges {
        loop_set &= m.get_ref(c, "loop")?.is_some();
        match m.get_ref(c, "partner_coedge")? {
            None => partner_ok = false,
            Some(p) => {
                partner_ok &= bool_of(&m, c, "sense")? != bool_of(&m, p, "sense")?;
                partner_ok &= m.get_ref(p, "partner_coedge")? == Some(c);
            }
        }
    }
    let mut parent_coedge = true;
    let mut straight = true;
    let mut unit_dirs = true;
    for &e in &f.edges {
        parent_coedge &= matches!(m.get_ref(e, "coedge")?, Some(c) if m.ents[c].kind == Kind::Coedge);
        match m.get_ref(e, "curve")? {
            Some(c) if m.ents[c].kind == Kind::StraightCurve => {
                if let Val::Vec3(d) = m.get(c, "direction")? {
                    unit_dirs &= (Vec3::from_xyz(d[0], d[1], d[2]).magnitude() - 1.0).abs() < 1e-9;
                }
            }
            _ => straight = false,
        }
    }

    let faces2 = builder.acis_faces(&mut m)?;
    let f2 = collect(&m, &faces2)?;
    let independent = disjoint(&faces, &faces2)
        && disjoint(&f.coedges, &f2.coedges)
        && disjoint(&f.edges, &f2.edges)
        && disjoint(&f.vertices, &f2.vertices)
        && disjoint(&f.points, &f2.points);

    Ok(json!({
        "faces": faces.len(),
        "planes": planes.len(),
        "all_plane_surfaces": all_plane_surfaces,
        "single_loop": single_loop,
        "coedges": f.coedges.len(),
        "loop_set": loop_set,
        "partner_ok": partner_ok,
        "edges": f.edges.len(),
        "parent_coedge": parent_coedge,
        "straight": straight,
        "unit_dirs": unit_dirs,
        "vertices": f.vertices.len(),
        "points": f.points.len(),
        "independent": independent,
    }))
}

/// `AcisCache.from_dxf_entity`: non-BODY entities give no bodies, BODY entities load `acis_data`.
fn from_entity_case(spec: &Value) -> R<Value> {
    if !spec["body"].as_bool().unwrap_or(false) {
        return Ok(json!(0));
    }
    let data: Vec<String> = match spec["sat"].as_array() {
        Some(a) => a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect(),
        None => vec![],
    };
    if data.is_empty() {
        return Ok(json!(0));
    }
    let mut m = Model::default();
    let bodies = entities::load_sat(&mut m, &data, "")?;
    Ok(json!(bodies.len()))
}

pub fn run(fn_: &str, a: &[Value]) -> Option<Value> {
    let r = match fn_ {
        "builder_case" => builder_case(&a[0]),
        "from_entity_case" => from_entity_case(&a[0]),
        _ => return None,
    };
    Some(match r {
        Ok(v) => v,
        Err(e) => json!({"error": e}),
    })
}
