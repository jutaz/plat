//! Port of `ezdxf.addons.geo` (`__geo_interface__` mappings).
//!
//! Mappings are `serde_json::Value` trees. A parsed `Vec3` is a 3-number array, a
//! parsed polygon is `[exterior, holes]`. Errors are Python exception names.

use dxf_backends::pynum::py_round_n;
use dxf_entity::extents::{geo_source, hatch_polyline_path, GeoSource};
use dxf_math::construct::{gps_to_world_mercator, world_mercator_to_gps};
use dxf_math::{Matrix44, Vec3};
use dxf_path::nesting::{make_polygon_structure, Node};
use dxf_path::Path;
use serde_json::{json, Map, Value};

pub type Err = &'static str;
pub type R<T> = Result<T, Err>;

pub const TYPE: &str = "type";
pub const COORDINATES: &str = "coordinates";
pub const GEOMETRIES: &str = "geometries";
pub const GEOMETRY: &str = "geometry";
pub const FEATURES: &str = "features";
pub const PROPERTIES: &str = "properties";
pub const MAX_FLATTENING_DISTANCE: f64 = 0.1;

const HATCH_STYLE_OUTERMOST: i64 = 1;
const HATCH_STYLE_IGNORE: i64 = 2;
const BOUNDARY_PATH_EXTERNAL: i64 = 1;
const BOUNDARY_PATH_POLYLINE: i64 = 2;
const BOUNDARY_PATH_OUTERMOST: i64 = 16;
const FLATTENING_SEGMENTS: i64 = 4;

fn jv(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map_or(true, |x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn is_real(v: &Value) -> bool {
    matches!(v, Value::Number(_) | Value::Bool(_))
}

fn real(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(*b as i64 as f64),
        _ => None,
    }
}

/// `Vec3(x)` for a JSON sequence.
fn to_vec3(v: &Value) -> R<Vec3> {
    let a = v.as_array().ok_or("TypeError")?;
    let n: Vec<f64> = a.iter().map(|x| real(x).ok_or("TypeError")).collect::<R<_>>()?;
    match n.len() {
        2 => Ok(Vec3::from_xyz(n[0], n[1], 0.0)),
        3 => Ok(Vec3::from_xyz(n[0], n[1], n[2])),
        _ => Err("TypeError"),
    }
}

/// `Vec3.list(items)`.
fn vec3_list(v: &Value) -> R<Vec<Vec3>> {
    match v {
        Value::Array(a) => a.iter().map(to_vec3).collect(),
        Value::String(s) if s.is_empty() => Ok(vec![]),
        Value::Object(o) if o.is_empty() => Ok(vec![]),
        _ => Err("TypeError"),
    }
}

fn vec_of(v: &Value) -> R<Vec3> {
    let a = v.as_array().filter(|a| a.len() == 3).ok_or("AttributeError")?;
    let n: Vec<f64> = a.iter().map(|x| real(x).ok_or("AttributeError")).collect::<R<_>>()?;
    Ok(Vec3::from_xyz(n[0], n[1], n[2]))
}

fn key<'a>(m: &'a Value, k: &str) -> R<&'a Value> {
    m.as_object().ok_or("TypeError")?.get(k).ok_or("KeyError")
}

fn type_of(m: &Value) -> R<&str> {
    match key(m, TYPE)? {
        Value::String(s) => Ok(s),
        _ => Ok(""),
    }
}

// ---------------------------------------------------------------------------
// parse

pub fn is_coordinate_sequence(c: &Value) -> R<bool> {
    let items: &Vec<Value> = match c {
        Value::Array(a) => a,
        Value::String(s) if !s.is_empty() => return Ok(false),
        _ => return Err("ValueError"),
    };
    let first = items.first().ok_or("ValueError")?;
    match first {
        Value::Array(a) => Ok(is_real(a.first().ok_or("ValueError")?)),
        Value::String(s) if s.is_empty() => Err("ValueError"),
        Value::String(_) => Ok(false),
        Value::Object(o) if o.is_empty() => Err("ValueError"),
        Value::Object(_) => Err("KeyError"),
        _ => Err("TypeError"),
    }
}

pub fn parse_polygon(c: &Value) -> R<Value> {
    if is_coordinate_sequence(c)? {
        let ext = vec3_list(c)?;
        return Ok(json!([ext.into_iter().map(jv).collect::<Vec<_>>(), []]));
    }
    let a = match c {
        Value::Array(a) => a,
        _ => return Err("TypeError"),
    };
    let ext = vec3_list(&a[0])?;
    let holes = a[1..].iter().map(|h| vec3_list(h).map(|l| Value::Array(l.into_iter().map(jv).collect()))).collect::<R<Vec<_>>>()?;
    Ok(json!([ext.into_iter().map(jv).collect::<Vec<_>>(), holes]))
}

fn jlist(l: Vec<Vec3>) -> Value {
    Value::Array(l.into_iter().map(jv).collect())
}

pub fn parse(mapping: &Value) -> R<Value> {
    let obj = mapping.as_object().ok_or("AttributeError")?;
    let mut out = obj.clone();
    let type_ = match obj.get(TYPE) {
        None | Some(Value::Null) => return Err("ValueError"),
        Some(Value::String(s)) => s.as_str(),
        Some(_) => return Err("TypeError"),
    };
    match type_ {
        "FeatureCollection" => match obj.get(FEATURES).filter(|v| truthy(v)) {
            Some(Value::Array(f)) => {
                out.insert(FEATURES.into(), Value::Array(f.iter().map(parse).collect::<R<_>>()?));
            }
            Some(v) => return Err(iter_err(v)),
            None => return Err("ValueError"),
        },
        "GeometryCollection" => match obj.get(GEOMETRIES).filter(|v| truthy(v)) {
            Some(Value::Array(g)) => {
                out.insert(GEOMETRIES.into(), Value::Array(g.iter().map(parse).collect::<R<_>>()?));
            }
            Some(v) => return Err(iter_err(v)),
            None => return Err("ValueError"),
        },
        "Feature" => match obj.get(GEOMETRY) {
            Some(g) => {
                let v = if truthy(g) { parse(g)? } else { Value::Null };
                out.insert(GEOMETRY.into(), v);
            }
            None => return Err("ValueError"),
        },
        "Point" | "LineString" | "Polygon" | "MultiPoint" | "MultiLineString" | "MultiPolygon" => {
            let c = match obj.get(COORDINATES) {
                None | Some(Value::Null) => return Err("ValueError"),
                Some(c) => c,
            };
            let parsed = match type_ {
                "Point" => jv(to_vec3(c)?),
                "LineString" | "MultiPoint" => jlist(vec3_list(c)?),
                "Polygon" => parse_polygon(c)?,
                "MultiLineString" => Value::Array(
                    iter_items(c)?.iter().map(|v| vec3_list(v).map(jlist)).collect::<R<_>>()?,
                ),
                _ => Value::Array(iter_items(c)?.iter().map(parse_polygon).collect::<R<_>>()?),
            };
            out.insert(COORDINATES.into(), parsed);
        }
        _ => return Err("TypeError"),
    }
    Ok(Value::Object(out))
}

/// Error of iterating a truthy non-list: str/dict yield str items (`.get` fails).
fn iter_err(v: &Value) -> Err {
    match v {
        Value::String(_) | Value::Object(_) => "AttributeError",
        _ => "TypeError",
    }
}

fn iter_items(v: &Value) -> R<Vec<Value>> {
    match v {
        Value::Array(a) => Ok(a.clone()),
        Value::String(s) if s.is_empty() => Ok(vec![]),
        Value::Object(o) if o.is_empty() => Ok(vec![]),
        _ => Err("TypeError"),
    }
}

// ---------------------------------------------------------------------------
// rebuild

fn vertices_out(coords: &Value, places: i64) -> R<Value> {
    let vs = coords.as_array().ok_or("TypeError")?.iter().map(vec_of).collect::<R<Vec<_>>>()?;
    let any_z = vs.iter().any(|v| v.z != 0.0);
    Ok(Value::Array(vs.into_iter().map(|v| vertex_out(v, any_z, places)).collect()))
}

fn vertex_out(v: Vec3, three_d: bool, places: i64) -> Value {
    let (x, y) = (py_round_n(v.x, places), py_round_n(v.y, places));
    if three_d {
        json!([x, y, py_round_n(v.z, places)])
    } else {
        json!([x, y])
    }
}

fn polygon_out(c: &Value, places: i64) -> R<Value> {
    let a = c.as_array().filter(|a| a.len() == 2).ok_or("ValueError")?;
    let mut rings = vec![vertices_out(&a[0], places)?];
    for h in a[1].as_array().ok_or("TypeError")? {
        rings.push(vertices_out(h, places)?);
    }
    Ok(Value::Array(rings))
}

/// `_rebuild`; note nested calls in the oracle use the default `places=6`.
pub fn rebuild(mapping: &Value, places: i64) -> R<Value> {
    let obj = mapping.as_object().ok_or("TypeError")?;
    let mut out = obj.clone();
    let type_ = type_of(mapping)?;
    match type_ {
        "FeatureCollection" => {
            let f = key(mapping, FEATURES)?.as_array().ok_or("TypeError")?;
            out.insert(FEATURES.into(), Value::Array(f.iter().map(|x| rebuild(x, 6)).collect::<R<_>>()?));
        }
        "GeometryCollection" => {
            let g = key(mapping, GEOMETRIES)?.as_array().ok_or("TypeError")?;
            out.insert(GEOMETRIES.into(), Value::Array(g.iter().map(|x| rebuild(x, 6)).collect::<R<_>>()?));
        }
        "Feature" => {
            out.insert(GEOMETRY.into(), rebuild(key(mapping, GEOMETRY)?, 6)?);
        }
        "Point" => {
            let v = vec_of(key(mapping, COORDINATES)?)?;
            out.insert(COORDINATES.into(), vertex_out(v, v.z != 0.0, places));
        }
        "LineString" | "MultiPoint" => {
            out.insert(COORDINATES.into(), vertices_out(key(mapping, COORDINATES)?, places)?);
        }
        "MultiLineString" => {
            let lines = key(mapping, COORDINATES)?.as_array().ok_or("TypeError")?;
            out.insert(
                COORDINATES.into(),
                Value::Array(lines.iter().map(|l| vertices_out(l, places)).collect::<R<_>>()?),
            );
        }
        "Polygon" => {
            out.insert(COORDINATES.into(), polygon_out(key(mapping, COORDINATES)?, places)?);
        }
        "MultiPolygon" => {
            let polys = key(mapping, COORDINATES)?.as_array().ok_or("TypeError")?;
            out.insert(
                COORDINATES.into(),
                Value::Array(polys.iter().map(|p| polygon_out(p, places)).collect::<R<_>>()?),
            );
        }
        _ => {}
    }
    Ok(Value::Object(out))
}

// ---------------------------------------------------------------------------
// traversal

/// `GeoProxy.__iter__` as an in-order visitor (the oracle is a lazy generator).
pub fn walk(node: &mut Value, visit: &mut dyn FnMut(&mut Value) -> R<()>) -> R<()> {
    let type_ = type_of(node)?.to_string();
    match type_.as_str() {
        "FeatureCollection" => {
            let n = key(node, FEATURES)?.as_array().ok_or("TypeError")?.len();
            for i in 0..n {
                walk(&mut node[FEATURES][i], visit)?;
            }
            Ok(())
        }
        "GeometryCollection" => {
            let n = key(node, GEOMETRIES)?.as_array().ok_or("TypeError")?.len();
            for i in 0..n {
                walk(&mut node[GEOMETRIES][i], visit)?;
            }
            Ok(())
        }
        "Feature" => {
            let g = key(node, GEOMETRY)?;
            if g.is_null() {
                return Err("TypeError");
            }
            if type_of(g)? == "GeometryCollection" {
                walk(&mut node[GEOMETRY], visit)
            } else {
                visit(&mut node[GEOMETRY])
            }
        }
        _ => visit(node),
    }
}

/// `iter_features`: (feature, geometry) pairs; feature is `{}` when absent.
pub fn iter_features(root: &Value) -> R<Vec<(Value, Value)>> {
    fn rec(node: &Value, current: &mut Value, out: &mut Vec<(Value, Value)>) -> R<()> {
        match type_of(node)? {
            "FeatureCollection" => {
                for f in key(node, FEATURES)?.as_array().ok_or("TypeError")? {
                    rec(f, current, out)?;
                }
            }
            "GeometryCollection" => {
                for g in key(node, GEOMETRIES)?.as_array().ok_or("TypeError")? {
                    rec(g, current, out)?;
                }
            }
            "Feature" => {
                *current = node.clone();
                let g = key(node, GEOMETRY)?;
                if g.is_null() {
                    return Err("TypeError");
                }
                if type_of(g)? == "GeometryCollection" {
                    rec(g, current, out)?;
                } else {
                    out.push((current.clone(), g.clone()));
                }
            }
            _ => out.push((current.clone(), node.clone())),
        }
        Ok(())
    }
    let mut out = vec![];
    rec(root, &mut json!({}), &mut out)?;
    Ok(out)
}

pub type Pred<'a> = &'a dyn Fn(&Value) -> bool;

/// `GeoProxy.filter(func)`; `func` receives the (sub-)mapping of a Point, LineString
/// or Polygon and the like.
pub fn filter(root: &mut Value, func: Pred) -> R<()> {
    fn multi_entity(root: &mut Value, type_: &str, func: Pred) -> R<bool> {
        let mut kept = vec![];
        for e in key(root, COORDINATES)?.as_array().ok_or("TypeError")? {
            if func(&json!({ TYPE: type_, COORDINATES: e })) {
                kept.push(e.clone());
            }
        }
        let any = !kept.is_empty();
        root[COORDINATES] = Value::Array(kept);
        Ok(any)
    }
    fn check(root: &mut Value, func: Pred) -> R<bool> {
        match type_of(root)? {
            "FeatureCollection" => {
                let items = key(root, FEATURES)?.as_array().ok_or("TypeError")?.clone();
                let mut kept = vec![];
                for mut f in items {
                    if check(&mut f, func)? {
                        kept.push(f);
                    }
                }
                let any = !kept.is_empty();
                root[FEATURES] = Value::Array(kept);
                Ok(any)
            }
            "GeometryCollection" => {
                let items = key(root, GEOMETRIES)?.as_array().ok_or("TypeError")?.clone();
                let mut kept = vec![];
                for mut g in items {
                    if check(&mut g, func)? {
                        kept.push(g);
                    }
                }
                let any = !kept.is_empty();
                root[GEOMETRIES] = Value::Array(kept);
                Ok(any)
            }
            "Feature" => {
                let mut g = key(root, GEOMETRY)?.clone();
                if g.is_null() {
                    return Err("TypeError");
                }
                let ok = check(&mut g, func)?;
                root[GEOMETRY] = if ok { g } else { json!({}) };
                Ok(truthy(&root[GEOMETRY]))
            }
            "MultiPoint" => multi_entity(root, "Point", func),
            "MultiLineString" => multi_entity(root, "LineString", func),
            "MultiPolygon" => multi_entity(root, "Polygon", func),
            _ => Ok(func(root)),
        }
    }
    if !check(root, func)? {
        *root = json!({});
    }
    Ok(())
}

fn transform_coords(c: &Value, f: &dyn Fn(Vec3) -> Vec3) -> R<Value> {
    match c {
        Value::Array(a) if a.first().map_or(false, is_real) => Ok(jv(f(to_vec3(c)?))),
        Value::Array(a) => Ok(Value::Array(a.iter().map(|x| transform_coords(x, f)).collect::<R<_>>()?)),
        _ => Err("TypeError"),
    }
}

pub fn apply(root: &mut Value, f: &dyn Fn(Vec3) -> Vec3) -> R<()> {
    walk(root, &mut |e| {
        let c = e.as_object().ok_or("TypeError")?.get(COORDINATES).ok_or("KeyError")?;
        let t = transform_coords(c, f)?;
        e[COORDINATES] = t;
        Ok(())
    })
}

pub fn crs_to_wcs(m: &Matrix44) -> impl Fn(Vec3) -> Vec3 + '_ {
    let a = m.as_array();
    move |v| {
        let d = m.ucs_direction_from_wcs(v.x - a[12], v.y - a[13], v.z - a[14]);
        Vec3::from_xyz(d[0], d[1], d[2])
    }
}

pub fn wcs_to_crs(m: &Matrix44) -> impl Fn(Vec3) -> Vec3 + '_ {
    move |v| {
        let r = m.transform(v.x, v.y, v.z);
        Vec3::from_xyz(r[0], r[1], r[2])
    }
}

pub fn wgs84_4326_to_3395(v: Vec3) -> Vec3 {
    let (x, y) = gps_to_world_mercator(v.x, v.y).unwrap_or((v.x, v.y));
    Vec3::from_xyz(x, y, 0.0)
}

pub fn wgs84_3395_to_4326(v: Vec3, tol: f64) -> Vec3 {
    let (x, y) = world_mercator_to_gps(v.x, v.y, tol).unwrap_or((v.x, v.y));
    Vec3::from_xyz(x, y, 0.0)
}

pub fn dms2dd(d: f64, m: f64, s: f64) -> f64 {
    d + m / 60.0 + s / 3600.0
}

/// Python `divmod(a, b)` for floats.
fn float_divmod(a: f64, b: f64) -> (f64, f64) {
    let mut m = a % b;
    let mut div = (a - m) / b;
    if m != 0.0 {
        if (b < 0.0) != (m < 0.0) {
            m += b;
            div -= 1.0;
        }
    } else {
        m = 0.0_f64.copysign(b);
    }
    let floordiv = if div != 0.0 {
        let f = div.floor();
        if div - f > 0.5 {
            f + 1.0
        } else {
            f
        }
    } else {
        0.0_f64.copysign(a / b)
    };
    (floordiv, m)
}

pub fn dd2dms(dd: f64) -> (f64, f64, f64) {
    let (m, s) = float_divmod(dd * 3600.0, 60.0);
    let (d, m) = float_divmod(m, 60.0);
    (d, m, s)
}

// ---------------------------------------------------------------------------
// mapping builders

fn has_clockwise(points: &[Vec3]) -> R<bool> {
    let p2: Vec<(f64, f64)> = points.iter().map(|p| (p.x, p.y)).collect();
    dxf_math::construct::has_clockwise_orientation(&p2).map_err(|_| "ValueError")
}

fn close(a: Vec3, b: Vec3) -> bool {
    a.isclose(b, 1e-9, 1e-12)
}

pub fn linear_ring(mut points: Vec<Vec3>, ccw: bool) -> R<Vec<Vec3>> {
    if points.len() < 3 {
        return Err("ValueError");
    }
    if !close(points[0], points[points.len() - 1]) {
        points.push(points[0]);
    }
    if has_clockwise(&points)? == ccw {
        points.reverse();
    }
    Ok(points)
}

pub fn line_string_mapping(points: Vec<Vec3>) -> Value {
    json!({ TYPE: "LineString", COORDINATES: jlist(points) })
}

pub fn polygon_mapping(points: Vec<Vec3>, holes: Vec<Vec<Vec3>>) -> R<Value> {
    let exterior = linear_ring(points, true)?;
    let holes = holes.into_iter().map(|h| linear_ring(h, false).map(jlist)).collect::<R<Vec<_>>>()?;
    Ok(json!({ TYPE: "Polygon", COORDINATES: [jlist(exterior), holes] }))
}

fn line_string_or_polygon(points: Vec<Vec3>, force_line_string: bool) -> R<Value> {
    let n = points.len();
    if n < 2 {
        return Err("ValueError");
    }
    if n == 2 || force_line_string {
        return Ok(line_string_mapping(points));
    }
    if close(points[0], points[n - 1]) {
        polygon_mapping(points, vec![])
    } else {
        Ok(line_string_mapping(points))
    }
}

pub fn join_multi_single_type_mappings(geometries: &[Value]) -> R<Value> {
    let mut types: Vec<String> = vec![];
    let mut data = vec![];
    for g in geometries {
        let t = key(g, TYPE)?.as_str().unwrap_or("").to_string();
        if !types.contains(&t) {
            types.push(t);
        }
        data.push(key(g, COORDINATES)?.clone());
    }
    match types.len() {
        0 => Ok(json!({})),
        1 => Ok(json!({ TYPE: format!("Multi{}", types[0]), COORDINATES: data })),
        _ => Err("TypeError"),
    }
}

pub fn geometry_collection_mapping(geometries: &[Value]) -> Value {
    json!({ TYPE: "GeometryCollection", GEOMETRIES: geometries })
}

fn pe(e: String) -> Err {
    match e.as_str() {
        "ValueError" => "ValueError",
        "ZeroDivisionError" => "ZeroDivisionError",
        "IndexError" => "IndexError",
        "KeyError" => "KeyError",
        "AttributeError" => "AttributeError",
        _ => "TypeError",
    }
}

fn path_vertices(mut path: Path, distance: f64) -> R<Vec<Vec3>> {
    path.close()?;
    path.flattening(distance, FLATTENING_SEGMENTS)
}

fn hatch_mapping(spec: &Value, distance: f64, force_line_string: bool) -> R<Value> {
    let attribs = spec.get("attribs").cloned().unwrap_or(json!({}));
    let style = attribs.get("hatch_style").and_then(Value::as_i64).unwrap_or(0);
    let elevation = match attribs.get("elevation") {
        Some(v) => to_vec3(v)?.z,
        None => 0.0,
    };
    let extrusion = match attribs.get("extrusion") {
        Some(v) => to_vec3(v)?,
        None => Vec3::from_xyz(0.0, 0.0, 1.0),
    };
    let mut paths: Vec<(i64, usize, Path)> = vec![];
    for (i, p) in spec.get("paths").and_then(Value::as_array).cloned().unwrap_or_default().iter().enumerate() {
        let flags = p.get("flags").and_then(Value::as_i64).unwrap_or(1);
        let closed = p.get("closed").and_then(Value::as_bool).unwrap_or(true);
        let verts: Vec<(f64, f64, f64)> = p["vertices"]
            .as_array()
            .ok_or("TypeError")?
            .iter()
            .map(|v| {
                let a = v.as_array().ok_or("TypeError")?;
                let g = |i: usize| a.get(i).and_then(real).unwrap_or(0.0);
                Ok((g(0), g(1), g(2)))
            })
            .collect::<R<_>>()?;
        let path = hatch_polyline_path(&verts, closed, extrusion, elevation).map_err(pe)?;
        let kind = if flags & BOUNDARY_PATH_EXTERNAL != 0 {
            0
        } else if flags & BOUNDARY_PATH_OUTERMOST != 0 {
            1
        } else {
            2
        };
        paths.push((kind, i, path));
    }
    paths.sort_by_key(|(k, i, _)| (*k, *i));
    let ignore = match style {
        0 => 3,
        HATCH_STYLE_OUTERMOST => 2,
        _ => 1,
    };
    let boundaries: Vec<Path> = paths.into_iter().filter(|(k, _, _)| *k < ignore).map(|(_, _, p)| p).collect();
    let count = boundaries.len();
    if count == 0 {
        return Err("ValueError");
    }
    if count == 1 || style == HATCH_STYLE_IGNORE {
        let pts = path_vertices(boundaries[0].clone(), distance)?;
        return line_string_or_polygon(pts, force_line_string);
    }
    if force_line_string {
        let mut geometries = vec![];
        for b in &boundaries {
            geometries.push(line_string_or_polygon(path_vertices(b.clone(), distance)?, true)?);
        }
        return join_multi_single_type_mappings(&geometries);
    }
    let mut polygons = vec![];
    for node in make_polygon_structure(&boundaries).map_err(|_| "ValueError")? {
        let Node::List(l) = node else { return Err("TypeError") };
        let Some(Node::Path(ext)) = l.first() else { return Err("TypeError") };
        let mut holes = vec![];
        for h in &l[1..] {
            let Node::List(hl) = h else { return Err("TypeError") };
            let Some(Node::Path(hp)) = hl.first() else { return Err("TypeError") };
            holes.push(path_vertices(hp.clone(), distance)?);
        }
        polygons.push(polygon_mapping(path_vertices(ext.clone(), distance)?, holes)?);
    }
    if polygons.len() > 1 {
        return join_multi_single_type_mappings(&polygons);
    }
    polygons.into_iter().next().ok_or("IndexError")
}

/// `geo.mapping(entity, distance, force_line_string)` for an entity spec.
pub fn mapping(spec: &Value, distance: f64, force_line_string: bool) -> R<Value> {
    let ty = spec.get("type").and_then(Value::as_str).ok_or("TypeError")?;
    if ty == "HATCH" || ty == "MPOLYGON" {
        return hatch_mapping(spec, distance, force_line_string);
    }
    match geo_source(spec, distance).map_err(pe)? {
        GeoSource::Point(p) => Ok(json!({ TYPE: "Point", COORDINATES: jv(p) })),
        GeoSource::Points(pts) => line_string_or_polygon(pts, force_line_string),
        GeoSource::Other(_) => Err("TypeError"),
    }
}

pub fn collection(specs: &[Value], distance: f64, force_line_string: bool) -> R<Value> {
    let m = specs.iter().map(|s| mapping(s, distance, force_line_string)).collect::<R<Vec<_>>>()?;
    let mut types: Vec<&str> = vec![];
    for g in &m {
        let t = key(g, TYPE)?.as_str().unwrap_or("");
        if !types.contains(&t) {
            types.push(t);
        }
    }
    if types.len() > 1 {
        Ok(geometry_collection_mapping(&m))
    } else {
        join_multi_single_type_mappings(&m)
    }
}

// ---------------------------------------------------------------------------
// DXF entity conversion (attribute dumps)

pub const POLYGON_HATCH: i64 = 1;
pub const POLYGON_POLYLINE: i64 = 2;
pub const POLYGON_MPOLYGON: i64 = 4;

/// `factory.new(ty, dxfattribs)`: only MPOLYGON supports `fill_color`.
fn base_entity(ty: &str, attribs: &Map<String, Value>) -> R<Map<String, Value>> {
    if ty != "MPOLYGON" && attribs.contains_key("fill_color") {
        return Err("DXFAttributeError");
    }
    let mut m = Map::new();
    m.insert("type".into(), json!(ty));
    m.insert("layer".into(), attribs.get("layer").cloned().unwrap_or(json!("0")));
    m.insert("color".into(), attribs.get("color").cloned().unwrap_or(json!(256)));
    if ty == "MPOLYGON" {
        m.insert("fill_color".into(), attribs.get("fill_color").cloned().unwrap_or(Value::Null));
    }
    Ok(m)
}

fn lwpolyline(vertices: &Value, attribs: &Map<String, Value>) -> R<Value> {
    let mut m = base_entity("LWPOLYLINE", attribs)?;
    let pts: Vec<Value> = vertices
        .as_array()
        .ok_or("TypeError")?
        .iter()
        .map(|v| to_vec3(v).map(|v| json!([v.x, v.y])))
        .collect::<R<_>>()?;
    m.insert("points".into(), Value::Array(pts));
    Ok(Value::Object(m))
}

fn dxf_polygon(ty: &str, exterior: &Value, holes: &[Value], attribs: &Map<String, Value>) -> R<Value> {
    let mut m = base_entity(ty, attribs)?;
    m.insert("hatch_style".into(), json!(HATCH_STYLE_OUTERMOST));
    let path = |v: &Value, flags: i64| -> R<Value> {
        // `add_polyline_path` unpacks a 3-sequence as (x, y, bulge)
        let verts: Vec<Value> = v
            .as_array()
            .ok_or("TypeError")?
            .iter()
            .map(|p| to_vec3(p).map(|p| json!([p.x, p.y, p.z])))
            .collect::<R<_>>()?;
        Ok(json!({ "flags": flags | BOUNDARY_PATH_POLYLINE, "closed": true, "vertices": verts }))
    };
    let mut paths = vec![path(exterior, BOUNDARY_PATH_EXTERNAL)?];
    for h in holes {
        paths.push(path(h, BOUNDARY_PATH_OUTERMOST)?);
    }
    m.insert("paths".into(), Value::Array(paths));
    Ok(Value::Object(m))
}

fn polygon_entities(c: &Value, polygon: i64, attribs: &Map<String, Value>, out: &mut Vec<Value>) -> R<()> {
    let a = c.as_array().filter(|a| a.len() == 2).ok_or("ValueError")?;
    let holes = a[1].as_array().ok_or("TypeError")?;
    if polygon == POLYGON_MPOLYGON {
        out.push(dxf_polygon("MPOLYGON", &a[0], holes, attribs)?);
        return Ok(());
    }
    if polygon & POLYGON_HATCH != 0 {
        out.push(dxf_polygon("HATCH", &a[0], holes, attribs)?);
    }
    if polygon & POLYGON_POLYLINE != 0 {
        out.push(lwpolyline(&a[0], attribs)?);
        for h in holes {
            out.push(lwpolyline(h, attribs)?);
        }
    }
    Ok(())
}

/// `GeoProxy.to_dxf_entities`; `assign_layers` selects the post-process function.
pub fn to_dxf_entities(root: &Value, polygon: i64, attribs: &Value, assign_layers: bool) -> R<Vec<Value>> {
    if !(1..=4).contains(&polygon) {
        return Err("ValueError");
    }
    let attribs = attribs.as_object().cloned().unwrap_or_default();
    let mut out = vec![];
    for (feature, geometry) in iter_features(root)? {
        let mut ents = vec![];
        let c = geometry.get(COORDINATES);
        match geometry.get(TYPE).and_then(Value::as_str).unwrap_or("") {
            "Point" => {
                let mut m = base_entity("POINT", &attribs)?;
                m.insert("location".into(), c.cloned().ok_or("TypeError")?);
                ents.push(Value::Object(m));
            }
            "LineString" => ents.push(lwpolyline(c.ok_or("TypeError")?, &attribs)?),
            "Polygon" => polygon_entities(c.ok_or("TypeError")?, polygon, &attribs, &mut ents)?,
            "MultiPoint" => {
                for p in c.and_then(Value::as_array).ok_or("TypeError")? {
                    let mut m = base_entity("POINT", &attribs)?;
                    m.insert("location".into(), p.clone());
                    ents.push(Value::Object(m));
                }
            }
            "MultiLineString" => {
                for l in c.and_then(Value::as_array).ok_or("TypeError")? {
                    ents.push(lwpolyline(l, &attribs)?);
                }
            }
            "MultiPolygon" => {
                for p in c.and_then(Value::as_array).ok_or("TypeError")? {
                    polygon_entities(p, polygon, &attribs, &mut ents)?;
                }
            }
            _ => {}
        }
        for mut e in ents {
            if assign_layers {
                let layer = feature.get(PROPERTIES).and_then(|p| p.get("layer")).filter(|l| truthy(l));
                if let Some(l) = layer {
                    e["layer"] = l.clone();
                }
            }
            out.push(e);
        }
    }
    Ok(out)
}
