//! JSON bridge for the mesh (532) and cache (545) parity cases.

use std::collections::{BTreeMap, HashSet, VecDeque};

use serde_json::{json, Value};

use crate::entities::{self, Kind, Model, Val};
use crate::mesh;
use crate::pyfmt;
use dxf_math::Vec3;
use dxf_render::mesh::{self as rm, MeshBuilder};

type R<T> = Result<T, &'static str>;

fn r9(v: f64) -> f64 {
    format!("{:.9}", v).parse::<f64>().unwrap() + 0.0
}

fn p3(v: Vec3) -> Value {
    json!([r9(v.x), r9(v.y), r9(v.z)])
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn lines_of(v: &Value) -> Vec<String> {
    match v.as_str() {
        Some(s) => pyfmt::splitlines(s),
        None => v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect(),
    }
}

fn mesh_from_spec(spec: &Value) -> R<MeshBuilder> {
    if let Some(center) = spec.get("cube").and_then(Value::as_bool) {
        let mut m = rm::cube(center);
        if spec.get("dup_last").and_then(Value::as_bool).unwrap_or(false) {
            let last = m.faces.last().unwrap().clone();
            m.faces.push(last);
        }
        return Ok(m);
    }
    if let Some(level) = spec.get("menger").and_then(Value::as_i64) {
        let defs = dxf_render::menger::menger_sponge(Vec3::from_xyz(0.0, 0.0, 0.0), 1.0, level, 0)?;
        return dxf_render::menger::menger_mesh(&defs);
    }
    let vs: Vec<Vec3> = spec["vertices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            let a: Vec<f64> = v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            Vec3::from_xyz(a[0], a[1], a[2])
        })
        .collect();
    let faces = spec["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect())
        .collect();
    Ok(MeshBuilder::from_parts(vs, faces))
}

fn meshes_json(m: &Model, body: usize, merge: bool) -> R<Value> {
    let meshes = mesh::mesh_from_body(m, body, merge)?;
    let mut out = vec![];
    for mesh in &meshes {
        let faces: Vec<Value> =
            mesh.faces_as_vertices()?.iter().map(|f| json!(f.iter().map(|v| p3(*v)).collect::<Vec<_>>())).collect();
        out.push(json!({"nv": mesh.vertices.len(), "faces": faces}));
    }
    Ok(json!(out))
}

fn summary(m: &Model, body: usize) -> R<Value> {
    let mut seen = HashSet::from([body]);
    let mut queue = VecDeque::from([body]);
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut doubles = vec![];
    let mut refs = vec![];
    while let Some(n) = queue.pop_front() {
        let ent = &m.ents[n];
        *counts.entry(ent.kind.type_name()).or_default() += 1;
        if ent.kind == Kind::Face {
            doubles.push(m.get(n, "double_sided")?);
        }
        if ent.kind == Kind::Vertex {
            refs.push(m.get(n, "ref_count")?);
        }
        for s in m.entities_of(n) {
            if seen.insert(s) {
                queue.push_back(s);
            }
        }
    }
    let flag = |v: &Val| matches!(v, Val::Bool(true));
    let transform = match m.get_ref(body, "transform")? {
        None => Value::Null,
        Some(t) => match m.get(t, "matrix")? {
            Val::Mat(a) => json!(a.iter().map(|x| r9(*x)).collect::<Vec<_>>()),
            _ => Value::Null,
        },
    };
    let verts: Vec<Value> = mesh::vertices_from_body(m, body)?.into_iter().map(p3).collect();
    Ok(json!({
        "counts": counts,
        "transform": transform,
        "manifold": mesh::is_manifold(m, body)?,
        "double_sided": doubles.iter().map(flag).collect::<Vec<_>>(),
        "ref_counts": refs.iter().map(|v| match v { Val::Int(i) => *i, _ => -1 }).collect::<Vec<_>>(),
        "merged": meshes_json(m, body, true)?,
        "split": meshes_json(m, body, false)?,
        "vertices": verts,
    }))
}

fn mesh_case(spec: &Value) -> R<Value> {
    let mut m = Model::default();
    if let Some(sat) = spec.get("sat") {
        let bodies = entities::load_sat(&mut m, &lines_of(sat), "")?;
        return summary_loaded(&mut m, bodies[0]);
    }
    if let Some(sab) = spec.get("sab").and_then(Value::as_str) {
        let bodies = entities::load_sab(&mut m, &unhex(sab), "")?;
        return summary_loaded(&mut m, bodies[0]);
    }
    let mesh = mesh_from_spec(spec)?;
    let body = mesh::body_from_mesh(&mut m, &mesh, 6)?;
    summary(&m, body)
}

fn summary_loaded(m: &mut Model, body: usize) -> R<Value> {
    let direct = summary(m, body)?;
    let mesh = mesh::mesh_from_body(m, body, true)?.remove(0);
    let again = mesh::body_from_mesh(m, &mesh, 6)?;
    Ok(json!({"loaded": direct, "roundtrip": summary(m, again)?}))
}

#[derive(PartialEq, Eq, Debug)]
enum Key {
    Zero,
    Str(String),
    Seq(Vec<String>),
    Bytes(Vec<u8>),
}

fn typed(v: &Value) -> (Key, Option<&'static str>) {
    let t = v["t"].as_str().unwrap();
    let d = &v["v"];
    match t {
        "str" => match d.as_str().unwrap() {
            "" => (Key::Zero, Some("sat")),
            s => (Key::Str(s.to_string()), Some("sat")),
        },
        "list" | "tuple" => (Key::Seq(d.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()), Some("sat")),
        _ => {
            let b = unhex(d.as_str().unwrap());
            if b.is_empty() {
                (Key::Zero, Some("sab"))
            } else {
                (Key::Bytes(b), Some("sab"))
            }
        }
    }
}

fn cache_case(spec: &Value) -> R<Value> {
    if let Some(pairs) = spec.get("pairs") {
        let eq: Vec<bool> = pairs
            .as_array()
            .unwrap()
            .iter()
            .map(|p| typed(&p[0]).0 == typed(&p[1]).0)
            .collect();
        return Ok(json!(eq));
    }
    let mut m = Model::default();
    let mut entries: Vec<(Key, usize)> = vec![];
    let mut out = vec![];
    for item in spec["steps"].as_array().unwrap() {
        let empty = match item["t"].as_str().unwrap() {
            "str" => item["v"].as_str().unwrap().is_empty(),
            "list" | "tuple" => item["v"].as_array().unwrap().is_empty(),
            _ => item["v"].as_str().unwrap().is_empty(),
        };
        let mut n = 0;
        if !empty {
            let (key, kind) = typed(item);
            match entries.iter().find(|(k, _)| *k == key) {
                Some((_, len)) => n = *len,
                None => {
                    let bodies = if kind == Some("sab") {
                        entities::load_sab(&mut m, &unhex(item["v"].as_str().unwrap()), "")?
                    } else {
                        entities::load_sat(&mut m, &lines_of(&item["v"]), "")?
                    };
                    n = bodies.len();
                    entries.push((key, n));
                }
            }
        }
        out.push(json!([n, entries.len()]));
    }
    Ok(json!(out))
}

/// `AcisCache.hits` / `misses` after replaying `get_bodies` calls (empty data counts as neither).
fn cache_counters(spec: &Value) -> R<Value> {
    let mut m = Model::default();
    let mut entries: Vec<Key> = vec![];
    let (mut hits, mut misses) = (0, 0);
    for item in spec["steps"].as_array().unwrap() {
        let empty = match item["t"].as_str().unwrap() {
            "list" | "tuple" => item["v"].as_array().unwrap().is_empty(),
            _ => item["v"].as_str().unwrap().is_empty(),
        };
        if empty {
            continue;
        }
        let (key, kind) = typed(item);
        if entries.contains(&key) {
            hits += 1;
            continue;
        }
        misses += 1;
        if kind == Some("sab") {
            entities::load_sab(&mut m, &unhex(item["v"].as_str().unwrap()), "")?;
        } else {
            entities::load_sat(&mut m, &lines_of(&item["v"]), "")?;
        }
        entries.push(key);
    }
    Ok(json!([hits, misses]))
}

pub fn run(fn_: &str, a: &[Value]) -> Option<Value> {
    let r = match fn_ {
        "mesh_case" => mesh_case(&a[0]),
        "cache_case" => cache_case(&a[0]),
        "cache_counters" => cache_counters(&a[0]),
        _ => return None,
    };
    Some(match r {
        Ok(v) => v,
        Err(e) => json!({"error": e}),
    })
}
