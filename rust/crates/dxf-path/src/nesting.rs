//! Port of `ezdxf.path.nesting` (bounding box proxy polygon detection).

use crate::*;
use dxf_math::bbox::BBox;
use serde_json::Value;

/// Nested polygon structure: leaves are paths, inner nodes are lists.
#[derive(Debug, Clone)]
pub enum Node {
    Path(Path),
    List(Vec<Node>),
}

struct BoxStruct {
    bbox: BBox,
    path: Path,
}

fn area(item: &BoxStruct) -> f64 {
    let s = item.bbox.size();
    s[0] * s[1]
}

fn separate(exterior: &BBox, candidates: Vec<BoxStruct>) -> Result<(Vec<BoxStruct>, Vec<BoxStruct>), GeoError> {
    let (mut holes, mut outside) = (vec![], vec![]);
    for c in candidates {
        if exterior.inside(c.bbox.center())? {
            holes.push(c);
        } else {
            outside.push(c);
        }
    }
    Ok((holes, outside))
}

enum Raw {
    Box(BoxStruct),
    List(Vec<Raw>),
}

fn polygon_structure(mut outside: Vec<BoxStruct>) -> Result<Vec<Raw>, GeoError> {
    let mut polygons = vec![];
    while let Some(exterior) = outside.pop() {
        let (holes, rest) = separate(&exterior.bbox, outside)?;
        outside = rest;
        let mut polygon = vec![Raw::Box(exterior)];
        if !holes.is_empty() {
            polygon.extend(polygon_structure(holes)?);
        }
        polygons.push(Raw::List(polygon));
    }
    Ok(polygons)
}

fn as_nested(raw: Vec<Raw>) -> Vec<Node> {
    raw.into_iter()
        .map(|r| match r {
            Raw::Box(b) => Node::Path(b.path),
            Raw::List(l) => Node::List(as_nested(l)),
        })
        .collect()
}

pub fn make_polygon_structure(paths: &[Path]) -> Result<Vec<Node>, GeoError> {
    let mut boxed: Vec<BoxStruct> = paths
        .iter()
        .filter_map(|p| {
            let bbox = p.bbox();
            bbox.has_data().then(|| BoxStruct { bbox, path: p.clone() })
        })
        .collect();
    boxed.sort_by(|a, b| area(a).partial_cmp(&area(b)).unwrap_or(std::cmp::Ordering::Equal));
    Ok(as_nested(polygon_structure(boxed)?))
}

pub fn winding_deconstruction(polygons: &[Node]) -> (Vec<Path>, Vec<Path>) {
    fn deconstruct(nodes: &[Node], level: usize, ccw: &mut Vec<Path>, cw: &mut Vec<Path>) {
        for n in nodes {
            match n {
                Node::List(l) => deconstruct(l, level + 1, ccw, cw),
                Node::Path(p) => {
                    if level % 2 == 1 {
                        ccw.push(p.clone())
                    } else {
                        cw.push(p.clone())
                    }
                }
            }
        }
    }
    let (mut ccw, mut cw) = (vec![], vec![]);
    deconstruct(polygons, 0, &mut ccw, &mut cw);
    (ccw, cw)
}

pub fn flatten_polygons(polygons: &[Node]) -> Vec<Path> {
    let mut out = vec![];
    for n in polygons {
        match n {
            Node::List(l) => out.extend(flatten_polygons(l)),
            Node::Path(p) => out.push(p.clone()),
        }
    }
    out
}

pub fn group_paths(paths: &[Path]) -> Result<Vec<Vec<Path>>, GeoError> {
    let polys = make_polygon_structure(paths)?;
    Ok(polys
        .iter()
        .map(|n| match n {
            Node::List(l) => flatten_polygons(l),
            Node::Path(p) => vec![p.clone()],
        })
        .collect())
}

fn node_from_json(v: &Value) -> Result<Node, PyErr> {
    match v {
        Value::Array(a) => Ok(Node::List(a.iter().map(node_from_json).collect::<Result<_,_>>()?)),
        _ => Ok(Node::Path(try_path_from_json(v)?)),
    }
}

fn nodes_from_json(v: &Value) -> Result<Vec<Node>, PyErr> {
    v.as_array().expect("nodes").iter().map(node_from_json).collect()
}

fn node_to_json(n: &Node) -> Value {
    match n {
        Node::Path(p) => path_to_json(p),
        Node::List(l) => Value::Array(l.iter().map(node_to_json).collect()),
    }
}

fn paths_json(p: &[Path]) -> Value {
    Value::Array(p.iter().map(path_to_json).collect())
}

fn paths_from_json(v: &Value) -> Result<Vec<Path>, PyErr> {
    v.as_array().expect("paths").iter().map(try_path_from_json).collect()
}

pub fn run(fn_: &str, a: &[Value]) -> Option<Result<Value, PyErr>> {
    match fn_ {
        "make_polygon_structure" | "group_paths" | "flatten_polygons" | "winding_deconstruction" => Some((|| -> Result<Value, PyErr> {
            Ok(match fn_ {
                "make_polygon_structure" => {
                    let nodes = make_polygon_structure(&paths_from_json(&a[0])?).map_err(geo_err)?;
                    Value::Array(nodes.iter().map(node_to_json).collect())
                }
                "group_paths" => {
                    let groups = group_paths(&paths_from_json(&a[0])?).map_err(geo_err)?;
                    Value::Array(groups.iter().map(|g| paths_json(g)).collect())
                }
                "flatten_polygons" => paths_json(&flatten_polygons(&nodes_from_json(&a[0])?)),
                "winding_deconstruction" => {
                    let (ccw, cw) = winding_deconstruction(&nodes_from_json(&a[0])?);
                    Value::Array(vec![paths_json(&ccw), paths_json(&cw)])
                }
                _ => unreachable!(),
            })
        })()),
        _ => None,
    }
}
