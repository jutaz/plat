//! Port of `ezdxf.select`. Entities are explicit specs (see
//! `dxf_entity::extents`); selections are returned as entity indices.

use dxf_math::bbox::BBox;
use dxf_math::clipping::CohenSutherland;
use dxf_math::construct::is_point_in_polygon_2d;
use dxf_math::rtree::RTree;
use dxf_math::Vec3;
use serde_json::{json, Value};

type R<T> = Result<T, String>;
type P2 = (f64, f64);

const POLYGON_TOL: f64 = dxf_math::construct2d::TOLERANCE;
const REL_TOL: f64 = 1e-9;
const ABS_TOL: f64 = 1e-12;
const MIN_NODE_SIZE: i64 = 5;

fn num(v: &Value) -> R<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

fn p2(v: &Value) -> R<P2> {
    let a = v.as_array().ok_or("TypeError")?;
    if a.len() < 2 {
        return Err("IndexError".into());
    }
    let x = num(&a[0])?;
    let y = num(&a[1])?;
    if !x.is_finite() || !y.is_finite() {
        return Err("ValueError".into());
    }
    Ok((x, y))
}

fn p2_list(v: Option<&Value>) -> R<Vec<P2>> {
    v.and_then(|a| a.as_array()).ok_or("TypeError")?.iter().map(p2).collect()
}

fn close(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    let diff = (b - a).abs();
    diff <= REL_TOL * b.abs() || diff <= REL_TOL * a.abs() || diff <= ABS_TOL
}

fn isclose2(a: P2, b: P2) -> bool {
    close(a.0, b.0) && close(a.1, b.1)
}

fn box2d(pts: &[P2]) -> BBox {
    let v: Vec<[f64; 3]> = pts.iter().map(|p| [p.0, p.1, 0.0]).collect();
    BBox::new(2, &v)
}

fn rect_vertices(b: &BBox) -> [P2; 4] {
    let (a, c) = (b.min, b.max);
    [(a[0], a[1]), (c[0], a[1]), (c[0], c[1]), (a[0], c[1])]
}

fn center2(b: &BBox) -> P2 {
    let c = b.center();
    (c[0], c[1])
}

fn at(p: P2) -> [f64; 3] {
    [p.0, p.1, 0.0]
}

pub enum Shape {
    Window(BBox),
    Circle { center: P2, radius: f64, bbox: BBox },
    Polygon { vertices: Vec<P2>, bbox: BBox },
}

impl Shape {
    fn from_json(v: &Value) -> R<Shape> {
        let kind = v.get("kind").and_then(|k| k.as_str()).ok_or("TypeError")?;
        match kind {
            "window" => {
                let p1 = p2(v.get("p1").ok_or("TypeError")?)?;
                let p2_ = p2(v.get("p2").ok_or("TypeError")?)?;
                Ok(Shape::Window(box2d(&[p1, p2_])))
            }
            "circle" => {
                let center = p2(v.get("center").ok_or("TypeError")?)?;
                let radius = num(v.get("radius").ok_or("TypeError")?)?;
                if !radius.is_finite() || radius < 0.0 {
                    return Err("ValueError".into());
                }
                let bbox = box2d(&[(center.0 - radius, center.1 - radius), (center.0 + radius, center.1 + radius)]);
                Ok(Shape::Circle { center, radius, bbox })
            }
            "polygon" => {
                let mut vertices = p2_list(v.get("vertices"))?;
                if vertices.len() < 3 {
                    return Err("ValueError".into());
                }
                if isclose2(vertices[0], vertices[vertices.len() - 1]) {
                    vertices.pop();
                }
                if vertices.len() < 3 {
                    return Err("ValueError".into());
                }
                let bbox = box2d(&vertices);
                Ok(Shape::Polygon { vertices, bbox })
            }
            _ => Err("ValueError".into()),
        }
    }

    pub fn is_inside_bbox(&self, e: &BBox) -> R<bool> {
        Ok(match self {
            Shape::Window(w) => w.contains(e),
            Shape::Circle { center, radius, .. } => {
                rect_vertices(e).iter().all(|v| vertex_in_circle(*center, *radius, *v))
            }
            Shape::Polygon { vertices, bbox } => {
                if !bbox.has_overlap(e) {
                    return Ok(false);
                }
                for v in rect_vertices(e) {
                    if is_point_in_polygon_2d(v, vertices, POLYGON_TOL).map_err(|e| e.name().to_string())? < 0 {
                        return Ok(false);
                    }
                }
                let (min_x, min_y, max_x, max_y) = (e.min[0], e.min[1], e.max[0], e.max[1]);
                !vertices.iter().any(|v| min_x < v.0 && v.0 < max_x && min_y < v.1 && v.1 < max_y)
            }
        })
    }

    pub fn is_outside_bbox(&self, e: &BBox) -> R<bool> {
        Ok(!self.is_overlapping_bbox(e)?)
    }

    pub fn is_overlapping_bbox(&self, e: &BBox) -> R<bool> {
        Ok(match self {
            Shape::Window(w) => w.has_overlap(e),
            Shape::Circle { center, radius, bbox } => {
                if !bbox.has_overlap(e) {
                    return Ok(false);
                }
                let nearest = (
                    center.0.clamp(e.min[0], e.max[0]),
                    center.1.clamp(e.min[1], e.max[1]),
                );
                vertex_in_circle(*center, *radius, nearest)
            }
            Shape::Polygon { vertices, bbox } => {
                if !bbox.has_overlap(e) {
                    return Ok(false);
                }
                for v in rect_vertices(e) {
                    if is_point_in_polygon_2d(v, vertices, POLYGON_TOL).map_err(|e| e.name().to_string())? >= 0 {
                        return Ok(true);
                    }
                }
                let cs = clipper(e);
                (0..vertices.len()).any(|i| {
                    let start = vertices[(i + vertices.len() - 1) % vertices.len()];
                    !cs.clip_line(start, vertices[i]).is_empty()
                })
            }
        })
    }
}

fn vertex_in_circle(center: P2, radius: f64, v: P2) -> bool {
    dxf_math::Vec2::from_xy(v.0 - center.0, v.1 - center.1).magnitude() <= radius
}

fn clipper(e: &BBox) -> CohenSutherland {
    CohenSutherland::new((e.min[0], e.min[1]), (e.max[0], e.max[1]))
}

/// `bbox.extents((entity,), fast=True)` reduced to 2D; `None` if no data.
fn entity_bbox(spec: &Value, blocks: &Value) -> R<Option<BBox>> {
    let mut case = json!({"id": 0, "ty": "extents", "fast": true, "entities": [spec]});
    if !blocks.is_null() {
        case["blocks"] = blocks.clone();
    }
    let res = dxf_entity::extents::run(&case);
    let value = &res["value"];
    if let Some(e) = value.get("error").and_then(|e| e.as_str()) {
        return Err(e.to_string());
    }
    let ok = &value["ok"];
    if ok.is_null() {
        return Ok(None);
    }
    let lo = p2(&ok[0])?;
    let hi = p2(&ok[1])?;
    Ok(Some(box2d(&[lo, hi])))
}

fn boxes(case: &Value) -> R<Vec<Option<BBox>>> {
    let blocks = case.get("blocks").cloned().unwrap_or(Value::Null);
    case.get("entities")
        .and_then(|e| e.as_array())
        .ok_or("TypeError")?
        .iter()
        .map(|s| entity_bbox(s, &blocks))
        .collect()
}

fn select_by(boxes: &[Option<BBox>], test: impl Fn(&BBox) -> bool) -> Value {
    let idx: Vec<usize> = boxes
        .iter()
        .enumerate()
        .filter_map(|(i, b)| b.as_ref().filter(|b| test(b)).map(|_| i))
        .collect();
    json!(idx)
}

fn bbox_chained(boxes: &[Option<BBox>], start: usize) -> R<Value> {
    let empty = BBox::empty(2);
    let get = |i: usize| boxes[i].unwrap_or(empty);
    if start >= boxes.len() {
        return Err("IndexError".into());
    }
    let mut selected: Vec<usize> = vec![start];
    let mut restart = true;
    while restart {
        restart = false;
        for i in 0..boxes.len() {
            if selected.contains(&i) {
                continue;
            }
            let b = get(i);
            if selected.iter().any(|s| b.has_overlap(&get(*s))) {
                selected.push(i);
                restart = true;
            }
        }
    }
    Ok(json!(selected))
}

fn detection_points(spec: &Value, bbox: &Option<BBox>) -> R<Vec<P2>> {
    let attrs = spec.get("attribs").cloned().unwrap_or(Value::Null);
    let pt = |k: &str| -> R<P2> { attrs.get(k).map(p2).transpose().map(|p| p.unwrap_or((0.0, 0.0))) };
    match spec.get("type").and_then(|t| t.as_str()).ok_or("TypeError")? {
        "POINT" => Ok(vec![pt("location")?]),
        "LINE" => Ok(vec![pt("start")?, pt("end")?]),
        _ => Ok(bbox.as_ref().map(|b| rect_vertices(b).to_vec()).unwrap_or_default()),
    }
}

fn planar_index(case: &Value, boxes: &[Option<BBox>]) -> R<Value> {
    let specs = case.get("entities").and_then(|e| e.as_array()).ok_or("TypeError")?;
    let node_size = case.get("max_node_size").and_then(|n| n.as_i64()).unwrap_or(MIN_NODE_SIZE);
    let mut points: Vec<Vec3> = Vec::new();
    let mut owner: Vec<usize> = Vec::new();
    for (i, spec) in specs.iter().enumerate() {
        for p in detection_points(spec, &boxes[i])? {
            points.push(Vec3::from_xyz(p.0, p.1, 0.0));
            owner.push(i);
        }
    }
    let tree = RTree::new(points.clone(), node_size.max(MIN_NODE_SIZE) as usize).map_err(|e| e.name().to_string())?;
    let hits = match case.get("ty").and_then(|t| t.as_str()) {
        Some("psi_circle") => {
            let c = p2(case.get("center").ok_or("TypeError")?)?;
            tree.points_in_sphere(Vec3::from_xyz(c.0, c.1, 0.0), num(case.get("radius").ok_or("TypeError")?)?).map_err(|e| e.name().to_string())?
        }
        Some("psi_rect") => {
            let a = p2(case.get("p1").ok_or("TypeError")?)?;
            let b = p2(case.get("p2").ok_or("TypeError")?)?;
            tree.points_in_bbox(&BBox::new(3, &[at(a), at(b)]))
        }
        _ => return Err("ValueError".into()),
    };
    // Python yields a set of ids in arbitrary order; compare as sorted indices.
    let mut ids: Vec<usize> = hits
        .iter()
        .flat_map(|h| (0..points.len()).filter(|k| points[*k] == *h).map(|k| owner[k]).collect::<Vec<_>>())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(json!(ids))
}

pub fn run_inner(case: &Value) -> R<Value> {
    let ty = case.get("ty").and_then(|t| t.as_str()).unwrap_or("");
    let shape = || Shape::from_json(case.get("shape").ok_or("TypeError")?);
    match ty {
        "inside" | "outside" | "overlap" => {
            let shape = shape()?;
            let b = boxes(case)?;
            let mut out = Vec::new();
            for (i, e) in b.iter().enumerate() {
                let Some(e) = e.as_ref() else { continue; };
                let keep = match ty {
                    "inside" => shape.is_inside_bbox(e)?,
                    "outside" => shape.is_outside_bbox(e)?,
                    _ => shape.is_overlapping_bbox(e)?,
                };
                if keep { out.push(i); }
            }
            Ok(json!(out))
        }
        "fence" => {
            let vertices = p2_list(case.get("vertices"))?;
            if vertices.len() < 2 {
                return Err("ValueError".into());
            }
            let fb = box2d(&vertices);
            let b = boxes(case)?;
            let mut ids = Vec::new();
            for (i, eb) in b.iter().enumerate() {
                let e = match eb {
                    Some(e) => e,
                    None => continue,
                };
                if !fb.has_overlap(e) {
                    continue;
                }
                let mut any_inside = false;
                for v in &vertices {
                    match e.inside(at(*v)) {
                        Ok(true) => { any_inside = true; break; }
                        Ok(false) => {}
                        Err(e) => return Err(e.name().to_string()),
                    }
                }
                if any_inside {
                    ids.push(i);
                    continue;
                }
                if e.min[0] == e.max[0] && e.min[1] == e.max[1]
                    || isclose2((e.min[0], e.min[1]), (e.max[0], e.max[1]))
                {
                    continue;
                }
                let cs = clipper(e);
                if vertices.windows(2).any(|w| !cs.clip_line(w[0], w[1]).is_empty()) {
                    ids.push(i);
                }
            }
            Ok(json!(ids))
        }
        "point" => {
            let p = p2(case.get("location").ok_or("TypeError")?)?;
            let b = boxes(case)?;
            let mut ids = Vec::new();
            for (i, eb) in b.iter().enumerate() {
                if let Some(e) = eb {
                    if e.inside(at(p)).map_err(|_| "ValueError".to_string())? {
                        ids.push(i);
                    }
                }
            }
            Ok(json!(ids))
        }
        "chained" => {
            let start = case.get("start").and_then(|s| s.as_u64()).ok_or("TypeError")? as usize;
            bbox_chained(&boxes(case)?, start)
        }
        "psi_circle" | "psi_rect" => planar_index(case, &boxes(case)?),
        _ => Err("ValueError".into()),
    }
}
