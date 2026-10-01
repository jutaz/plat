//! Port of the geometry parts of `ezdxf.addons.menger_sponge` and
//! `ezdxf.addons.sierpinski_pyramid` (no layout rendering).

use crate::forms::{Err, VALUE_ERROR};
use crate::mesh::{Face, Kind, MeshBuilder};
use dxf_math::Vec3;
use std::collections::HashMap;
use std::f64::consts::PI;

type Defs = Vec<(Vec3, f64)>;

const ORIGINAL: [(i32, i32, i32); 20] = [
    (0, 0, 0), (1, 0, 0), (2, 0, 0), (0, 1, 0), (2, 1, 0), (0, 2, 0), (1, 2, 0), (2, 2, 0),
    (0, 0, 1), (2, 0, 1), (0, 2, 1), (2, 2, 1),
    (0, 0, 2), (1, 0, 2), (2, 0, 2), (0, 1, 2), (2, 1, 2), (0, 2, 2), (1, 2, 2), (2, 2, 2),
];

const V1: [(i32, i32, i32); 14] = [
    (0, 0, 0), (2, 0, 0), (1, 1, 0), (0, 2, 0), (2, 2, 0),
    (1, 0, 1), (0, 1, 1), (2, 1, 1), (1, 2, 1),
    (0, 0, 2), (2, 0, 2), (1, 1, 2), (0, 2, 2), (2, 2, 2),
];

const V2: [(i32, i32, i32); 13] = [
    (1, 0, 0), (0, 1, 0), (2, 1, 0), (1, 2, 0),
    (0, 0, 1), (2, 0, 1), (1, 1, 1), (0, 2, 1), (2, 2, 1),
    (1, 0, 2), (0, 1, 2), (2, 1, 2), (1, 2, 2),
];

const JERUSALEM: [(i32, i32, i32); 72] = [
    (0, 0, 0), (1, 0, 0), (2, 0, 0), (3, 0, 0), (4, 0, 0), (0, 1, 0), (1, 1, 0), (3, 1, 0), (4, 1, 0), (0, 2, 0),
    (4, 2, 0), (0, 3, 0), (1, 3, 0), (3, 3, 0), (4, 3, 0), (0, 4, 0), (1, 4, 0), (2, 4, 0), (3, 4, 0), (4, 4, 0),
    (0, 0, 1), (1, 0, 1), (3, 0, 1), (4, 0, 1), (0, 1, 1), (1, 1, 1), (3, 1, 1), (4, 1, 1), (0, 3, 1), (1, 3, 1),
    (3, 3, 1), (4, 3, 1), (0, 4, 1), (1, 4, 1), (3, 4, 1), (4, 4, 1), (0, 0, 2), (4, 0, 2), (0, 4, 2), (4, 4, 2),
    (0, 0, 3), (1, 0, 3), (3, 0, 3), (4, 0, 3), (0, 1, 3), (1, 1, 3), (3, 1, 3), (4, 1, 3), (0, 3, 3), (1, 3, 3),
    (3, 3, 3), (4, 3, 3), (0, 4, 3), (1, 4, 3), (3, 4, 3), (4, 4, 3), (0, 0, 4), (1, 0, 4), (2, 0, 4), (3, 0, 4),
    (4, 0, 4), (0, 1, 4), (1, 1, 4), (3, 1, 4), (4, 1, 4), (0, 2, 4), (4, 2, 4), (0, 3, 4), (1, 3, 4), (3, 3, 4),
    (4, 3, 4), (0, 4, 4),
];

const CUBE_VERTICES: [(f64, f64, f64); 8] = [
    (0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 1.0, 0.0), (0.0, 1.0, 0.0),
    (0.0, 0.0, 1.0), (1.0, 0.0, 1.0), (1.0, 1.0, 1.0), (0.0, 1.0, 1.0),
];

pub fn cube_faces() -> Vec<Face> {
    vec![vec![0, 3, 2, 1], vec![4, 5, 6, 7], vec![0, 1, 5, 4], vec![1, 2, 6, 5], vec![3, 7, 6, 2], vec![0, 4, 7, 3]]
}

fn schema(kind: i64) -> (Vec<(i32, i32, i32)>, f64) {
    match kind {
        0 => (ORIGINAL.to_vec(), 3.0),
        1 => (V1.to_vec(), 3.0),
        2 => (V2.to_vec(), 3.0),
        _ => {
            // the Jerusalem schema has 74 cubes; the table above is split to keep lines short
            let mut v = JERUSALEM.to_vec();
            v.extend_from_slice(&[(1, 4, 4), (2, 4, 4), (3, 4, 4), (4, 4, 4)]);
            (v, 5.0)
        }
    }
}

fn subdivide(location: Vec3, length: f64, kind: i64) -> Defs {
    let (cubes, size) = schema(kind);
    let step = length / size;
    cubes
        .iter()
        .map(|&(x, y, z)| {
            (Vec3::from_xyz(location.x + x as f64 * step, location.y + y as f64 * step, location.z + z as f64 * step), step)
        })
        .collect()
}

pub fn menger_sponge(location: Vec3, length: f64, level: i64, kind: i64) -> Result<Defs, Err> {
    if !(0..=3).contains(&kind) || level < 1 {
        return Err(VALUE_ERROR);
    }
    let mut cubes = subdivide(location, length, kind);
    for _ in 0..level - 1 {
        let mut next = Vec::new();
        for (loc, len) in &cubes {
            next.extend(subdivide(*loc, *len, kind));
        }
        cubes = next;
    }
    Ok(cubes)
}

pub fn menger_vertices(defs: &Defs) -> Vec<Vec<Vec3>> {
    defs.iter()
        .map(|(l, len)| {
            CUBE_VERTICES
                .iter()
                .map(|&(xf, yf, zf)| Vec3::from_xyz(l.x + xf * len, l.y + yf * len, l.z + zf * len))
                .collect()
        })
        .collect()
}

pub fn menger_cubes(defs: &Defs) -> Result<Vec<MeshBuilder>, Err> {
    let faces = cube_faces();
    menger_vertices(defs)
        .iter()
        .map(|v| {
            let mut m = MeshBuilder::new(Kind::Merger, 6);
            m.add_mesh(Some(v), &faces)?;
            Ok(m.copy_plain())
        })
        .collect()
}

pub fn menger_mesh(defs: &Defs) -> Result<MeshBuilder, Err> {
    let faces = cube_faces();
    let mut m = MeshBuilder::new(Kind::Merger, 6);
    for v in menger_vertices(defs) {
        m.add_mesh(Some(&v), &faces)?;
    }
    let mut ledger: Vec<(Vec<usize>, Vec<Face>)> = Vec::new();
    let mut pos: HashMap<Vec<usize>, usize> = HashMap::new();
    for face in &m.faces {
        let mut key = face.clone();
        key.sort_unstable();
        match pos.get(&key) {
            Some(&i) => ledger[i].1.push(face.clone()),
            None => {
                pos.insert(key.clone(), ledger.len());
                ledger.push((key, vec![face.clone()]));
            }
        }
    }
    let faces: Vec<Face> = ledger.into_iter().filter(|(_, f)| f.len() == 1).map(|(_, mut f)| f.remove(0)).collect();
    Ok(MeshBuilder::from_parts(m.vertices.clone(), faces))
}

// ---- Sierpinski pyramid ----

fn height4() -> f64 {
    1.0 / 2.0f64.sqrt()
}

fn height3() -> f64 {
    6.0f64.sqrt() / 3.0
}

fn dy1_factor() -> f64 {
    (PI / 6.0).tan() / 2.0
}

fn dy2_factor() -> f64 {
    0.5 / (PI / 6.0).cos()
}

fn pyramid_step(location: Vec3, length: f64, sides: i64) -> Result<Defs, Err> {
    let (x, y, z) = (location.x, location.y, location.z);
    let (len2, len4) = (length / 2.0, length / 4.0);
    match sides {
        3 => {
            let dy1 = length * dy1_factor() * 0.5;
            let dy2 = length * dy2_factor() * 0.5;
            Ok(vec![
                (Vec3::from_xyz(x - len4, y - dy1, z), len2),
                (Vec3::from_xyz(x + len4, y - dy1, z), len2),
                (Vec3::from_xyz(x, y + dy2, z), len2),
                (Vec3::from_xyz(x, y, z + len2 * height3()), len2),
            ])
        }
        4 => Ok(vec![
            (Vec3::from_xyz(x - len4, y - len4, z), len2),
            (Vec3::from_xyz(x + len4, y - len4, z), len2),
            (Vec3::from_xyz(x - len4, y + len4, z), len2),
            (Vec3::from_xyz(x + len4, y + len4, z), len2),
            (Vec3::from_xyz(x, y, z + len2 * height4()), len2),
        ]),
        _ => Err(VALUE_ERROR),
    }
}

pub fn sierpinski_pyramid(location: Vec3, length: f64, level: i64, sides: i64) -> Result<Defs, Err> {
    if level < 1 {
        return Err(VALUE_ERROR);
    }
    let mut pyramids = pyramid_step(location, length, sides)?;
    for _ in 0..level - 1 {
        let mut next = Vec::new();
        for (loc, len) in &pyramids {
            next.extend(pyramid_step(*loc, *len, sides)?);
        }
        pyramids = next;
    }
    Ok(pyramids)
}

pub fn sierpinski_vertices(defs: &Defs, sides: i64) -> Result<Vec<Vec<Vec3>>, Err> {
    defs.iter()
        .map(|(l, length)| {
            let (x, y, z) = (l.x, l.y, l.z);
            let len2 = length / 2.0;
            match sides {
                4 => Ok(vec![
                    Vec3::from_xyz(x - len2, y - len2, z),
                    Vec3::from_xyz(x + len2, y - len2, z),
                    Vec3::from_xyz(x + len2, y + len2, z),
                    Vec3::from_xyz(x - len2, y + len2, z),
                    Vec3::from_xyz(x, y, z + length * height4()),
                ]),
                3 => {
                    let dy1 = length * dy1_factor();
                    let dy2 = length * dy2_factor();
                    Ok(vec![
                        Vec3::from_xyz(x - len2, y - dy1, z),
                        Vec3::from_xyz(x + len2, y - dy1, z),
                        Vec3::from_xyz(x, y + dy2, z),
                        Vec3::from_xyz(x, y, z + length * height3()),
                    ])
                }
                _ => Err(VALUE_ERROR),
            }
        })
        .collect()
}

pub fn sierpinski_faces(sides: i64) -> Result<Vec<Face>, Err> {
    match sides {
        4 => Ok(vec![vec![3, 2, 1, 0], vec![0, 1, 4], vec![1, 2, 4], vec![2, 3, 4], vec![3, 0, 4]]),
        3 => Ok(vec![vec![2, 1, 0], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]]),
        _ => Err(VALUE_ERROR),
    }
}

pub fn sierpinski_pyramids(defs: &Defs, sides: i64) -> Result<Vec<MeshBuilder>, Err> {
    let faces = sierpinski_faces(sides)?;
    sierpinski_vertices(defs, sides)?
        .iter()
        .map(|v| {
            let mut m = MeshBuilder::plain();
            m.add_mesh(Some(v), &faces)?;
            Ok(m)
        })
        .collect()
}

pub fn sierpinski_mesh(defs: &Defs, sides: i64) -> Result<MeshBuilder, Err> {
    let faces = sierpinski_faces(sides)?;
    let mut m = MeshBuilder::new(Kind::Merger, 6);
    for v in sierpinski_vertices(defs, sides)? {
        m.add_mesh(Some(&v), &faces)?;
    }
    Ok(m.copy_plain())
}
