//! Entity-level operations that produce other entities or reshape entity
//! data without a Drawing: `virtual_entities` (render/polyline.py),
//! `ezdxf.upright`, `virtual_boundary_path_entities` (explode.py),
//! LWPOLYLINE point-array ops, VERTEX attribs/format, hyperlink xdata and
//! `ezdxf.urecord`.
//!
//! Entities cross the bridge as canonical dumps: `{"type", "attribs", ...}`
//! with vectors as `[x, y, z]` lists. Errors are Python exception names.

use dxf_math::{bulge, ellipse, Ocs, Vec3};
use serde_json::{json, Map, Value};

pub type Res = Result<Value, String>;

const GRAPHIC_PROPERTIES: [&str; 8] = [
    "layer",
    "linetype",
    "color",
    "lineweight",
    "ltscale",
    "true_color",
    "color_name",
    "transparency",
];
const FORMAT_CODES: &str = "xysebv";
const Z_AXIS: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };

fn num(v: &Value) -> Result<f64, String> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

fn vec3(v: &Value) -> Result<Vec3, String> {
    let a = v.as_array().ok_or("TypeError")?;
    let n: Vec<f64> = a.iter().map(num).collect::<Result<_, _>>()?;
    match n.len() {
        2 => Ok(Vec3::from_xyz(n[0], n[1], 0.0)),
        3 => Ok(Vec3::from_xyz(n[0], n[1], n[2])),
        _ => Err("ValueError".into()),
    }
}

fn vj(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn attrs_of(e: &Value) -> Map<String, Value> {
    e.get("attribs").and_then(|a| a.as_object()).cloned().unwrap_or_default()
}

fn graphic_properties(attribs: &Map<String, Value>) -> Map<String, Value> {
    // `Entity.new()` always materialises the default layer "0".
    let mut out = Map::new();
    out.insert("layer".into(), json!("0"));
    for key in GRAPHIC_PROPERTIES {
        if let Some(v) = attribs.get(key) {
            out.insert(key.to_string(), v.clone());
        }
    }
    out
}

fn dump(dxftype: &str, attribs: Map<String, Value>) -> Value {
    json!({"type": dxftype, "attribs": attribs})
}

fn flags_of(attribs: &Map<String, Value>) -> i64 {
    attribs.get("flags").and_then(|v| v.as_i64()).unwrap_or(0)
}

// ---------------------------------------------------------------------
// virtual_entities: LWPOLYLINE / POLYLINE
// ---------------------------------------------------------------------

fn polyline_entities(
    points: &[(f64, f64, f64)],
    elevation: f64,
    extrusion: Option<Vec3>,
    gp: &Map<String, Value>,
) -> Vec<Value> {
    let extrusion = extrusion.filter(|e| !e.is_null());
    let ocs = Ocs::new(extrusion.unwrap_or(Z_AXIS));
    let mut out = Vec::new();
    let mut prev: Option<Vec3> = None;
    let mut prev_bulge = 0.0;
    for &(x, y, b) in points {
        let point = Vec3::from_xyz(x, y, elevation);
        let Some(p) = prev else {
            prev = Some(point);
            prev_bulge = b;
            continue;
        };
        let mut attribs = gp.clone();
        if prev_bulge != 0.0 {
            if let Ok((c, sa, ea, r)) = bulge::bulge_to_arc((p.x, p.y), (point.x, point.y), prev_bulge) {
                if r > 0.0 {
                    attribs.insert("center".into(), vj(Vec3::from_xyz(c.0, c.1, elevation)));
                    attribs.insert("radius".into(), json!(r));
                    attribs.insert("start_angle".into(), json!(sa.to_degrees()));
                    attribs.insert("end_angle".into(), json!(ea.to_degrees()));
                    if let Some(e) = extrusion {
                        attribs.insert("extrusion".into(), vj(e));
                    }
                    out.push(dump("ARC", attribs));
                }
            }
        } else {
            attribs.insert("start".into(), vj(ocs.to_wcs(p)));
            attribs.insert("end".into(), vj(ocs.to_wcs(point)));
            out.push(dump("LINE", attribs));
        }
        prev = Some(point);
        prev_bulge = b;
    }
    out
}

pub fn virtual_lwpolyline(case: &Value) -> Res {
    let attribs = attrs_of(case);
    let mut pts = Vec::new();
    for p in case.get("points").and_then(|v| v.as_array()).ok_or("TypeError")? {
        let a = p.as_array().ok_or("TypeError")?;
        let g = |i: usize| a.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0);
        pts.push((g(0), g(1), g(4)));
    }
    if pts.len() < 2 {
        return Ok(json!([]));
    }
    if flags_of(&attribs) & 1 != 0 {
        pts.push(pts[0]);
    }
    let elevation = attribs.get("elevation").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let extrusion = attribs.get("extrusion").map(vec3).transpose()?;
    Ok(Value::Array(polyline_entities(&pts, elevation, extrusion, &graphic_properties(&attribs))))
}

fn location(v: &Value) -> Result<Vec3, String> {
    match attrs_of(v).get("location") {
        Some(l) => vec3(l),
        None => Err("DXFValueError".into()),
    }
}

pub fn virtual_polyline(case: &Value) -> Res {
    let attribs = attrs_of(case);
    let vertices: Vec<Value> = case.get("vertices").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let flags = flags_of(&attribs);
    let gp = graphic_properties(&attribs);
    let out = if flags & (8 | 16 | 64) == 0 {
        polyline2d(&attribs, &vertices, flags, &gp)?
    } else if flags & 8 != 0 {
        polyline3d(&vertices, flags, &gp)?
    } else if flags & 16 != 0 {
        polymesh(&attribs, &vertices, flags, &gp)?
    } else {
        polyface(&vertices, &gp)?
    };
    Ok(Value::Array(out))
}

fn polyline2d(
    attribs: &Map<String, Value>,
    vertices: &[Value],
    flags: i64,
    gp: &Map<String, Value>,
) -> Result<Vec<Value>, String> {
    if vertices.len() < 2 {
        return Ok(vec![]);
    }
    let mut pts = Vec::new();
    for v in vertices {
        let l = location(v)?;
        let b = attrs_of(v).get("bulge").and_then(|b| b.as_f64()).unwrap_or(0.0);
        pts.push((l.x, l.y, b));
    }
    if flags & 1 != 0 {
        pts.push(pts[0]);
    }
    let elevation = match attribs.get("elevation") {
        Some(e) => vec3(e)?.z,
        None => 0.0,
    };
    let extrusion = attribs.get("extrusion").map(vec3).transpose()?;
    Ok(polyline_entities(&pts, elevation, extrusion, gp))
}

fn polyline3d(vertices: &[Value], flags: i64, gp: &Map<String, Value>) -> Result<Vec<Value>, String> {
    if vertices.len() < 2 {
        return Ok(vec![]);
    }
    let locs: Vec<Vec3> = vertices.iter().map(location).collect::<Result<_, _>>()?;
    let n = locs.len();
    let start: i64 = if flags & 1 != 0 { -1 } else { 0 };
    let at = |i: i64| locs[(if i < 0 { i + n as i64 } else { i }) as usize];
    let mut out = Vec::new();
    for i in start..(n as i64 - 1) {
        let mut a = gp.clone();
        a.insert("start".into(), vj(at(i)));
        a.insert("end".into(), vj(at(i + 1)));
        out.push(dump("LINE", a));
    }
    Ok(out)
}

fn polymesh(
    attribs: &Map<String, Value>,
    vertices: &[Value],
    flags: i64,
    gp: &Map<String, Value>,
) -> Result<Vec<Value>, String> {
    let m_count = attribs.get("m_count").and_then(|v| v.as_i64()).unwrap_or(0);
    let n_count = attribs.get("n_count").and_then(|v| v.as_i64()).unwrap_or(0);
    // MeshVertexCache calls next() inside the generator: StopIteration
    // surfaces as RuntimeError (PEP 479).
    if m_count > 0 && n_count > 0 && vertices.len() < (m_count * n_count) as usize {
        return Err("RuntimeError".into());
    }
    let m_range = m_count - i64::from(flags & 1 == 0);
    let n_range = n_count - i64::from(flags & 32 == 0);
    let mut out = Vec::new();
    for m in 0..m_range.max(0) {
        for n in 0..n_range.max(0) {
            let nm = (m + 1) % m_count;
            let nn = (n + 1) % n_count;
            let mesh = |a: i64, b: i64| location(&vertices[(a * n_count + b) as usize]);
            let mut a = gp.clone();
            a.insert("vtx0".into(), vj(mesh(m, n)?));
            a.insert("vtx1".into(), vj(mesh(nm, n)?));
            a.insert("vtx2".into(), vj(mesh(nm, nn)?));
            a.insert("vtx3".into(), vj(mesh(m, nn)?));
            out.push(dump("3DFACE", a));
        }
    }
    Ok(out)
}

fn polyface(vertices: &[Value], base: &Map<String, Value>) -> Result<Vec<Value>, String> {
    let names = ["vtx0", "vtx1", "vtx2", "vtx3"];
    let mut out = Vec::new();
    for face in vertices {
        let fa = attrs_of(face);
        if flags_of(&fa) & 192 != 128 {
            continue;
        }
        let mut a = base.clone();
        for (k, v) in graphic_properties(&fa) {
            a.insert(k, v);
        }
        let mut invisible = 0i64;
        let mut pos = 1i64;
        for name in names {
            let Some(raw) = fa.get(name) else { continue };
            let mut index = raw.as_i64().ok_or("TypeError")?;
            if index < 0 {
                index = -index;
                invisible += pos;
            }
            // python 0-based list: index - 1 == -1 wraps to the last vertex
            let n = vertices.len() as i64;
            let mut i = index - 1;
            if i < 0 {
                i += n;
            }
            if i < 0 || i >= n {
                return Err("IndexError".into());
            }
            a.insert(name.into(), vj(location(&vertices[i as usize])?));
            pos <<= 1;
        }
        if !a.contains_key("vtx3") {
            let v2 = a.get("vtx2").cloned().ok_or("KeyError")?;
            a.insert("vtx3".into(), v2);
        }
        a.insert("invisible".into(), json!(invisible));
        out.push(dump("3DFACE", a));
    }
    Ok(out)
}

// ---------------------------------------------------------------------
// VERTEX attribs / format, LWPOLYLINE point arrays
// ---------------------------------------------------------------------

fn codes(format: &str) -> Vec<char> {
    format.to_lowercase().chars().filter(|c| FORMAT_CODES.contains(*c)).collect()
}

pub fn vertex_attribs(case: &Value) -> Res {
    let data = case.get("data").and_then(|v| v.as_array()).ok_or("TypeError")?;
    let format = case.get("format").and_then(|v| v.as_str()).unwrap_or("xyseb");
    let mut attribs = Map::new();
    let mut loc = Vec3::from_xyz(0.0, 0.0, 0.0);
    for (code, value) in codes(format).into_iter().zip(data) {
        match code {
            'v' => loc = vec3(value)?,
            'b' => {
                attribs.insert("bulge".into(), json!(num(value)?));
            }
            's' => {
                attribs.insert("start_width".into(), json!(num(value)?));
            }
            'e' => {
                attribs.insert("end_width".into(), json!(num(value)?));
            }
            'x' => loc.x = num(value)?,
            'y' => loc.y = num(value)?,
            _ => {}
        }
    }
    attribs.insert("location".into(), vj(loc));
    Ok(Value::Object(attribs))
}

pub fn vertex_format(case: &Value) -> Res {
    let a = attrs_of(case);
    let loc = match a.get("location") {
        Some(l) => vec3(l)?,
        None => Vec3::new(),
    };
    let get = |k: &str| a.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let format = case.get("format").and_then(|v| v.as_str()).unwrap_or("xyz");
    let mut out = Vec::new();
    for c in format.to_lowercase().chars() {
        out.push(match c {
            'x' => json!(loc.x),
            'y' => json!(loc.y),
            'z' => json!(loc.z),
            'v' => vj(loc),
            'b' => json!(get("bulge")),
            's' => json!(get("start_width")),
            'e' => json!(get("end_width")),
            _ => return Err("KeyError".into()),
        });
    }
    Ok(Value::Array(out))
}

/// VERTEX flags for the POLYLINE mode (`const.VERTEX_FLAGS`).
fn vertex_flags(polyline_flags: i64) -> i64 {
    if polyline_flags & 8 != 0 {
        32
    } else if polyline_flags & 16 != 0 {
        64
    } else if polyline_flags & 64 != 0 {
        64 | 128
    } else {
        0
    }
}

/// `Polyline.append_formatted_vertices` on a virtual polyline: VERTEX
/// dumps (without handle/owner).
pub fn append_formatted_vertices(case: &Value) -> Res {
    let attribs = attrs_of(case);
    let extra = case.get("dxfattribs").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let format = case.get("format").and_then(|v| v.as_str()).unwrap_or("xy");
    let mut out = Vec::new();
    for p in case.get("points").and_then(|v| v.as_array()).ok_or("TypeError")? {
        let mut v = vertex_attribs(&json!({"data": p, "format": format}))?
            .as_object()
            .cloned()
            .unwrap_or_default();
        let flags = extra.get("flags").and_then(|f| f.as_i64()).unwrap_or(0) | vertex_flags(flags_of(&attribs));
        v.insert("flags".into(), json!(flags));
        v.insert("layer".into(), attribs.get("layer").cloned().unwrap_or(json!("0")));
        if let Some(lt) = attribs.get("linetype") {
            v.insert("linetype".into(), lt.clone());
        }
        for (k, val) in &extra {
            if !["flags", "owner", "layer", "linetype"].contains(&k.as_str()) {
                v.insert(k.clone(), val.clone());
            }
        }
        v.insert("paperspace".into(), json!(0));
        out.push(dump("VERTEX", v));
    }
    Ok(Value::Array(out))
}

fn compile_array(data: &[Value], format: &str) -> Result<[f64; 5], String> {
    let mut a = [0.0; 5];
    for (code, value) in codes(format).into_iter().zip(data) {
        if code == 'v' {
            let v = vec3(value)?;
            a[0] = v.x;
            a[1] = v.y;
        } else {
            let idx = "xyseb".find(code).ok_or("ValueError")?;
            a[idx] = num(value)?;
        }
    }
    Ok(a)
}

fn format_point(p: &[f64; 5], format: &str) -> Value {
    let mut out = Vec::new();
    for c in format.to_lowercase().chars().filter(|c| FORMAT_CODES.contains(*c)) {
        out.push(match c {
            'x' => json!(p[0]),
            'y' => json!(p[1]),
            's' => json!(p[2]),
            'e' => json!(p[3]),
            'b' => json!(p[4]),
            _ => json!([p[0], p[1]]),
        });
    }
    Value::Array(out)
}

fn slice_indices(len: i64, s: &Value) -> Result<Vec<usize>, String> {
    let get = |i: usize| s.get(i).and_then(|v| v.as_i64());
    let step = get(2).unwrap_or(1);
    if step == 0 {
        return Err("ValueError".into());
    }
    let (lo, hi) = if step > 0 { (0, len) } else { (-1, len - 1) };
    let clamp = |v: i64| {
        if v < 0 {
            (v + len).max(lo)
        } else {
            v.min(hi)
        }
    };
    let (start, stop) = if step > 0 {
        (get(0).map_or(lo, clamp), get(1).map_or(hi, clamp))
    } else {
        (get(0).map_or(hi, clamp), get(1).map_or(lo, clamp))
    };
    let mut out = Vec::new();
    let mut i = start;
    while (step > 0 && i < stop) || (step < 0 && i > stop) {
        out.push(i as usize);
        i += step;
    }
    Ok(out)
}

fn pt_json(p: &[f64; 5]) -> Value {
    json!(p)
}

fn lw_index(points: &[[f64; 5]], idx: &Value) -> Result<usize, String> {
    let i = idx.as_i64().ok_or("TypeError")?;
    let n = points.len() as i64;
    let j = if i < 0 { i + n } else { i };
    if j < 0 || j >= n {
        return Err("IndexError".into());
    }
    Ok(j as usize)
}

fn point_args(step: &Value) -> Result<Vec<Value>, String> {
    Ok(step.get("point").and_then(|v| v.as_array()).ok_or("TypeError")?.clone())
}

fn step_format(step: &Value) -> &str {
    step.get("format").and_then(|v| v.as_str()).unwrap_or("xyseb")
}

pub fn lwpoints_session(case: &Value) -> Res {
    let mut points: Vec<[f64; 5]> = Vec::new();
    if let Some(a) = case.get("points").and_then(|v| v.as_array()) {
        for p in a {
            points.push(compile_array(p.as_array().ok_or("TypeError")?, "xyseb")?);
        }
    }
    let mut results = Vec::new();
    for step in case.get("steps").and_then(|v| v.as_array()).ok_or("TypeError")? {
        let op = step.get("op").and_then(|v| v.as_str()).unwrap_or("?");
        let r: Res = (|| match op {
            "len" => Ok(json!(points.len())),
            "points" => Ok(Value::Array(points.iter().map(pt_json).collect())),
            "get" => Ok(pt_json(&points[lw_index(&points, &step["index"])?])),
            "slice" => {
                let ix = slice_indices(points.len() as i64, &step["slice"])?;
                Ok(Value::Array(ix.iter().map(|&i| pt_json(&points[i])).collect()))
            }
            "set" => {
                if step.get("index").is_some_and(|v| v.is_array()) {
                    return Err("TypeError".into());
                }
                let i = lw_index(&points, &step["index"])?;
                points[i] = compile_array(&point_args(step)?, "xyseb")?;
                Ok(Value::Null)
            }
            "insert" => {
                let pt = compile_array(&point_args(step)?, step_format(step))?;
                let n = points.len() as i64;
                let pos = step["pos"].as_i64().ok_or("TypeError")?;
                let p = if pos < 0 { (pos + n).max(0) } else { pos.min(n) };
                points.insert(p as usize, pt);
                Ok(Value::Null)
            }
            "del" => {
                // `_del_points((index,))` keeps the raw index: negative or
                // out-of-range values match nothing and delete nothing.
                let drop: Vec<usize> = match step.get("slice") {
                    Some(s) if s.is_array() => slice_indices(points.len() as i64, s)?,
                    _ => step["index"].as_i64().filter(|i| *i >= 0).map(|i| i as usize).into_iter().collect(),
                };
                let kept: Vec<[f64; 5]> =
                    points.iter().enumerate().filter(|(i, _)| !drop.contains(i)).map(|(_, p)| *p).collect();
                points = kept;
                Ok(Value::Null)
            }
            "append" => {
                points.push(compile_array(&point_args(step)?, step_format(step))?);
                Ok(Value::Null)
            }
            "append_points" => {
                let mut new = Vec::new();
                for p in step["points"].as_array().ok_or("TypeError")? {
                    new.push(compile_array(p.as_array().ok_or("TypeError")?, step_format(step))?);
                }
                points.extend(new);
                Ok(Value::Null)
            }
            "set_points" => {
                let mut new = Vec::new();
                for p in step["points"].as_array().ok_or("TypeError")? {
                    new.push(compile_array(p.as_array().ok_or("TypeError")?, step_format(step))?);
                }
                points = new;
                Ok(Value::Null)
            }
            "clear" => {
                points.clear();
                Ok(Value::Null)
            }
            "get_points" => {
                let f = step.get("format").and_then(|v| v.as_str()).unwrap_or("xyseb");
                Ok(Value::Array(points.iter().map(|p| format_point(p, f)).collect()))
            }
            "vertices" => Ok(Value::Array(points.iter().map(|p| json!([p[0], p[1]])).collect())),
            "format_point" => {
                let p = compile_array(&point_args(step)?, "xyseb")?;
                Ok(format_point(&p, step_format(step)))
            }
            "compile_array" => Ok(pt_json(&compile_array(&point_args(step)?, step_format(step))?)),
            _ => Err("ValueError".into()),
        })();
        results.push(match r {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e}),
        });
    }
    Ok(Value::Array(results))
}

// ---------------------------------------------------------------------
// upright
// ---------------------------------------------------------------------

fn flip_deg(angle: f64) -> f64 {
    (if angle >= 0.0 { 180.0 } else { -180.0 }) - angle
}

fn flip3(v: Vec3) -> Vec3 {
    Vec3::from_xyz(-v.x, v.y, -v.z)
}

fn flip2(v: &Value) -> Result<Value, String> {
    let a = v.as_array().ok_or("TypeError")?;
    Ok(json!([-num(&a[0])?, num(&a[1])?]))
}

fn flip_existing(attribs: &mut Map<String, Value>, name: &str) -> Result<(), String> {
    if let Some(v) = attribs.get(name) {
        let f = flip3(vec3(v)?);
        attribs.insert(name.into(), vj(f));
    }
    Ok(())
}

fn flip_thickness(attribs: &mut Map<String, Value>) {
    if let Some(t) = attribs.get("thickness").and_then(|v| v.as_f64()) {
        attribs.insert("thickness".into(), json!(-t));
    }
}

fn flip_elevation(attribs: &mut Map<String, Value>) -> Result<(), String> {
    match attribs.get("elevation") {
        Some(Value::Array(_)) => {
            let v = vec3(&attribs["elevation"])?;
            attribs.insert("elevation".into(), vj(v.neg()));
        }
        Some(v) => {
            let f = num(v)?;
            attribs.insert("elevation".into(), json!(-f));
        }
        None => {}
    }
    Ok(())
}

fn flip_arc_angles(attribs: &mut Map<String, Value>) {
    let start = attribs.get("start_angle").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let end = attribs.get("end_angle").and_then(|v| v.as_f64()).unwrap_or(360.0);
    attribs.insert("end_angle".into(), json!(flip_deg(start)));
    attribs.insert("start_angle".into(), json!(flip_deg(end)));
}

fn flip_edge(edge: &mut Value) -> Result<(), String> {
    let kind = edge.get("type").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let get = |e: &Value, k: &str| e.get(k).cloned().unwrap_or(Value::Null);
    match kind.as_str() {
        "line" => {
            edge["start"] = flip2(&get(edge, "start"))?;
            edge["end"] = flip2(&get(edge, "end"))?;
        }
        "arc" => {
            edge["center"] = flip2(&get(edge, "center"))?;
            let (s, e) = (num(&get(edge, "start_angle"))?, num(&get(edge, "end_angle"))?);
            edge["end_angle"] = json!(flip_deg(s));
            edge["start_angle"] = json!(flip_deg(e));
            edge["ccw"] = json!(!get(edge, "ccw").as_bool().unwrap_or(true));
        }
        "ellipse" => {
            edge["center"] = flip2(&get(edge, "center"))?;
            edge["major_axis"] = flip2(&get(edge, "major_axis"))?;
            let (s, e) = (num(&get(edge, "start_angle"))?, num(&get(edge, "end_angle"))?);
            let full = dxf_math::remainder(e - s, 360.0).map_err(|_| "ValueError".to_string())?.abs() < 1e-9;
            if e != s && full {
                edge["start_angle"] = json!(0.0);
                edge["end_angle"] = json!(360.0);
            } else {
                edge["start_angle"] = json!((360.0 - e).rem_euclid(360.0));
                edge["end_angle"] = json!((360.0 - s).rem_euclid(360.0));
            }
            edge["ccw"] = json!(!get(edge, "ccw").as_bool().unwrap_or(true));
        }
        "spline" => {
            for k in ["start_tangent", "end_tangent"] {
                if !get(edge, k).is_null() {
                    edge[k] = flip2(&get(edge, k))?;
                }
            }
            for k in ["control_points", "fit_points"] {
                let flipped: Vec<Value> = get(edge, k)
                    .as_array()
                    .map(|a| a.iter().map(flip2).collect::<Result<_, _>>())
                    .transpose()?
                    .unwrap_or_default();
                edge[k] = Value::Array(flipped);
            }
        }
        _ => return Err("TypeError".into()),
    }
    Ok(())
}

fn flip_path(path: &mut Value) -> Result<(), String> {
    match path.get("type").and_then(|v| v.as_str()) {
        Some("polyline") => {
            let vs: Vec<Value> = path["vertices"]
                .as_array()
                .ok_or("TypeError")?
                .iter()
                .map(|v| {
                    let a = v.as_array().ok_or("TypeError")?;
                    let b = a.get(2).and_then(|b| b.as_f64()).unwrap_or(0.0);
                    Ok(json!([-num(&a[0])?, num(&a[1])?, -b]))
                })
                .collect::<Result<_, String>>()?;
            path["vertices"] = Value::Array(vs);
        }
        Some("edge") => {
            for e in path["edges"].as_array_mut().ok_or("TypeError")? {
                flip_edge(e)?;
            }
        }
        _ => return Err("TypeError".into()),
    }
    Ok(())
}

pub fn upright(case: &Value) -> Res {
    let mut e = case["entity"].clone();
    let dxftype = e.get("type").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut a = attrs_of(&e);
    let Some(ext) = a.get("extrusion") else { return Ok(e) };
    let ext = vec3(ext)?.normalize(1.0);
    if !ext.isclose(Vec3::from_xyz(0.0, 0.0, -1.0), 1e-9, 1e-12) {
        return Ok(e);
    }
    match dxftype.as_str() {
        "CIRCLE" | "ARC" => {
            flip_existing(&mut a, "center")?;
            flip_thickness(&mut a);
            a.remove("extrusion");
            if dxftype == "ARC" {
                flip_arc_angles(&mut a);
            }
        }
        "SOLID" | "TRACE" => {
            for n in ["vtx0", "vtx1", "vtx2", "vtx3"] {
                flip_existing(&mut a, n)?;
            }
            flip_thickness(&mut a);
            a.remove("extrusion");
        }
        "INSERT" => {
            flip_existing(&mut a, "insert")?;
            let g = |k: &str, d: f64| a.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
            let (rot, xs, zs) = (g("rotation", 0.0), g("xscale", 1.0), g("zscale", 1.0));
            a.insert("rotation".into(), json!(-rot));
            a.insert("xscale".into(), json!(-xs));
            a.insert("zscale".into(), json!(-zs));
            if let Some(cs) = a.get("column_spacing").and_then(|v| v.as_f64()) {
                a.insert("column_spacing".into(), json!(-cs));
            }
            a.remove("extrusion");
        }
        "ELLIPSE" => {
            let sp = a.get("start_param").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let ep = a.get("end_param").and_then(|v| v.as_f64()).unwrap_or(std::f64::consts::TAU);
            // params are radians? Python upright for ellipse uses start_param/end_param directly as angles? Actually ezdxf Ellipse uses start_param/end_param in radians. Upstream only changed ellipse edge (boundary path), not ELLIPSE entity? Wait diff upright ellipse edge only. ELLIPSE entity handling unchanged (start_param/end_param flip). Keep.
            a.insert("end_param".into(), json!(-sp));
            a.insert("start_param".into(), json!(-ep));
            a.remove("extrusion");
        }
        "LWPOLYLINE" => {
            let pts: Vec<Value> = e["points"]
                .as_array()
                .ok_or("TypeError")?
                .iter()
                .map(|p| {
                    let p = p.as_array().ok_or("TypeError")?;
                    Ok(json!([-num(&p[0])?, num(&p[1])?, num(&p[2])?, num(&p[3])?, -num(&p[4])?]))
                })
                .collect::<Result<_, String>>()?;
            e["points"] = Value::Array(pts);
            finalize_polyline(&mut a)?;
        }
        "POLYLINE" => {
            if flags_of(&a) & (8 | 16 | 64) != 0 {
                return Ok(e);
            }
            for v in e["vertices"].as_array_mut().ok_or("TypeError")? {
                let mut va = attrs_of(v);
                flip_existing(&mut va, "location")?;
                if let Some(b) = va.get("bulge").and_then(|b| b.as_f64()) {
                    va.insert("bulge".into(), json!(-b));
                }
                v["attribs"] = Value::Object(va);
            }
            finalize_polyline(&mut a)?;
        }
        "HATCH" | "MPOLYGON" => {
            for p in e["paths"].as_array_mut().ok_or("TypeError")? {
                flip_path(p)?;
            }
            if let Some(pat) = e.get("pattern").and_then(|v| v.as_array()).cloned() {
                let mut out = Vec::new();
                for line in pat {
                    let arr = line.as_array().cloned().unwrap_or_default();
                    let angle = arr.get(0).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let base = arr.get(1).cloned().unwrap_or(json!([0.0, 0.0]));
                    let offset = arr.get(2).cloned().unwrap_or(json!([0.0, 0.0]));
                    let dashes = arr.get(3).cloned().unwrap_or(Value::Array(vec![]));
                    let fb = flip2(&base)?;
                    let fo = flip2(&offset)?;
                    out.push(json!([flip_deg(angle).rem_euclid(360.0), fb, fo, dashes]));
                }
                e["pattern"] = Value::Array(out);
            }
            if let Some(pa) = a.get("pattern_angle").and_then(|v| v.as_f64()) {
                a.insert("pattern_angle".into(), json!((-pa).rem_euclid(360.0)));
            }
            if let Some(g) = e.get("gradient").cloned() {
                if let Some(obj) = g.as_object() {
                    let mut go = obj.clone();
                    if let Some(rot) = go.get("rotation").and_then(|v| v.as_f64()) {
                        go.insert("rotation".into(), json!(flip_deg(rot).rem_euclid(360.0)));
                    }
                    e["gradient"] = Value::Object(go);
                }
            }
            if let Some(seeds) = e.get("seeds").and_then(|v| v.as_array()).cloned() {
                let mut out = Vec::new();
                for s in seeds {
                    let a = s.as_array().cloned().unwrap_or_default();
                    let x = a.get(0).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let y = a.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    out.push(json!([-x, y]));
                }
                e["seeds"] = Value::Array(out);
            }
            if let Some(ov) = a.get("offset_vector").cloned() {
                a.insert("offset_vector".into(), flip2(&ov)?);
            }
            flip_elevation(&mut a)?;
            a.remove("extrusion");
        }
        _ => return Ok(e),
    }
    e["attribs"] = Value::Object(a);
    Ok(e)
}

fn finalize_polyline(a: &mut Map<String, Value>) -> Result<(), String> {
    flip_thickness(a);
    flip_elevation(a)?;
    a.remove("extrusion");
    Ok(())
}

// ---------------------------------------------------------------------
// virtual_boundary_path_entities
// ---------------------------------------------------------------------

fn v2_of(v: &Value) -> Result<(f64, f64), String> {
    let a = v.as_array().ok_or("TypeError")?;
    Ok((num(&a[0])?, num(&a[1])?))
}

pub fn virtual_boundary_paths(case: &Value) -> Res {
    let attribs = attrs_of(case);
    let gp = graphic_properties(&attribs);
    let elevation = match attribs.get("elevation") {
        Some(e) => vec3(e)?.z,
        None => 0.0,
    };
    let ocs = Ocs::new(match attribs.get("extrusion") {
        Some(e) => vec3(e)?,
        None => Z_AXIS,
    });
    let uz = ocs.uz();
    let to_wcs = |x: f64, y: f64| ocs.to_wcs(Vec3::from_xyz(x, y, elevation));
    let mut entities = Vec::new();
    for path in case["paths"].as_array().ok_or("TypeError")? {
        match path.get("type").and_then(|v| v.as_str()) {
            // upstream calls LWPolyline.append_formatted_vertices, which does
            // not exist: the oracle raises AttributeError for polyline paths.
            Some("polyline") => return Err("AttributeError".into()),
            Some("edge") => {
                let mut list = Vec::new();
                for edge in path["edges"].as_array().ok_or("TypeError")? {
                    list.push(virtual_edge(edge, &gp, uz, elevation, &to_wcs, &ocs)?);
                }
                entities.push(Value::Array(list));
            }
            _ => {}
        }
    }
    Ok(Value::Array(entities))
}

fn virtual_edge(
    edge: &Value,
    gp: &Map<String, Value>,
    uz: Vec3,
    elevation: f64,
    to_wcs: &dyn Fn(f64, f64) -> Vec3,
    ocs: &Ocs,
) -> Result<Value, String> {
    let mut a = gp.clone();
    let p = |k: &str| v2_of(&edge[k]);
    let f = |k: &str| num(&edge[k]);
    match edge["type"].as_str() {
        Some("line") => {
            let (s, e) = (p("start")?, p("end")?);
            a.insert("start".into(), vj(to_wcs(s.0, s.1)));
            a.insert("end".into(), vj(to_wcs(e.0, e.1)));
            Ok(dump("LINE", a))
        }
        Some("arc") => {
            let c = p("center")?;
            a.insert("center".into(), vj(Vec3::from_xyz(c.0, c.1, elevation)));
            a.insert("radius".into(), json!(f("radius")?));
            a.insert("start_angle".into(), json!(f("start_angle")?));
            a.insert("end_angle".into(), json!(f("end_angle")?));
            a.insert("extrusion".into(), vj(uz));
            Ok(dump("ARC", a))
        }
        Some("ellipse") => {
            let c = p("center")?;
            let m = p("major_axis")?;
            let ratio = f("ratio")?;
            let sp = ellipse::angle_to_param(ratio, f("start_angle")?.to_radians())
                .map_err(|_| "ZeroDivisionError".to_string())?;
            let ep = ellipse::angle_to_param(ratio, f("end_angle")?.to_radians())
                .map_err(|_| "ZeroDivisionError".to_string())?;
            a.insert("center".into(), vj(to_wcs(c.0, c.1)));
            a.insert("major_axis".into(), vj(ocs.to_wcs(Vec3::from_xyz(m.0, m.1, 0.0))));
            a.insert("ratio".into(), json!(ratio));
            a.insert("start_param".into(), json!(sp));
            a.insert("end_param".into(), json!(ep));
            a.insert("extrusion".into(), vj(uz));
            Ok(dump("ELLIPSE", a))
        }
        Some("spline") => {
            a.insert("degree".into(), edge["degree"].clone());
            let pts = |k: &str| -> Result<Vec<Value>, String> {
                edge[k]
                    .as_array()
                    .map(|l| l.iter().map(|v| v2_of(v).map(|(x, y)| vj(to_wcs(x, y)))).collect::<Result<_, _>>())
                    .transpose()
                    .map(|o| o.unwrap_or_default())
            };
            let weights = edge["weights"].as_array().cloned().unwrap_or_default();
            let fit = pts("fit_points")?;
            for (key, name) in [("start_tangent", "start_tangent"), ("end_tangent", "end_tangent")] {
                if edge.get(key).is_some_and(|v| !v.is_null()) {
                    let (x, y) = v2_of(&edge[key])?;
                    let d = ocs.to_wcs(Vec3::from_xyz(x, y, 0.0));
                    if d.is_null() {
                        return Err("DXFValueError".into());
                    }
                    a.insert(name.into(), vj(d));
                }
            }
            let mut d = dump("SPLINE", a);
            d["knots"] = edge["knot_values"].clone();
            d["control_points"] = Value::Array(pts("control_points")?);
            d["weights"] = Value::Array(weights);
            d["fit_points"] = Value::Array(fit);
            Ok(d)
        }
        _ => Err("TypeError".into()),
    }
}

// ---------------------------------------------------------------------
// BoundaryPaths conversions (arc/ellipse edge helpers, close_gaps)
// ---------------------------------------------------------------------

fn py_isclose(a: f64, b: f64, rel: f64, abs: f64) -> bool {
    (a - b).abs() <= (rel * a.abs().max(b.abs())).max(abs)
}

fn edge_f(edge: &Value, k: &str, default: f64) -> f64 {
    edge.get(k).and_then(|v| v.as_f64()).unwrap_or(default)
}

fn edge_ccw(edge: &Value) -> bool {
    edge.get("ccw").and_then(|v| v.as_bool()).unwrap_or(true)
}

/// Start/end point of an arc or ellipse edge in OCS (ConstructionArc /
/// ConstructionEllipse), without the ccw swap.
fn edge_points(edge: &Value) -> Result<((f64, f64), (f64, f64)), String> {
    if edge["type"].as_str() == Some("line") {
        return Ok((v2_of(&edge["start"])?, v2_of(&edge["end"])?));
    }
    let (cx, cy) = v2_of(&edge["center"])?;
    match edge["type"].as_str() {
        Some("arc") => {
            let r = num(&edge["radius"])?;
            let at = |deg: f64| {
                let v = Vec3::from_deg_angle(deg, r);
                (cx + v.x, cy + v.y)
            };
            Ok((at(num(&edge["start_angle"])?), at(num(&edge["end_angle"])?)))
        }
        Some("ellipse") => {
            let ratio = num(&edge["ratio"])?;
            let (mx, my) = v2_of(&edge["major_axis"])?;
            let to_param = |k: &str| -> Result<f64, String> {
                ellipse::angle_to_param(ratio, num(&edge[k])?.to_radians())
                    .map_err(|_| "ZeroDivisionError".to_string())
            };
            let g = ellipse::EllipseGeom::new(
                Vec3::from_xyz(cx, cy, 0.0),
                Vec3::from_xyz(mx, my, 0.0),
                Z_AXIS,
                ratio,
                to_param("start_angle")?,
                to_param("end_angle")?,
                true,
            )
            .map_err(|_| "ZeroDivisionError".to_string())?;
            let s = g.start_point().map_err(|_| "ZeroDivisionError".to_string())?;
            let e = g.end_point().map_err(|_| "ZeroDivisionError".to_string())?;
            Ok(((s.x, s.y), (e.x, e.y)))
        }
        _ => Err("AttributeError".into()),
    }
}

fn real_points(edge: &Value) -> Result<((f64, f64), (f64, f64)), String> {
    let (s, e) = edge_points(edge)?;
    let ccw = edge["type"].as_str() == Some("line") || edge_ccw(edge);
    Ok(if ccw { (s, e) } else { (e, s) })
}

pub(crate) fn polyline_to_edges(path: &Value) -> Result<Value, String> {
    let mut vs: Vec<(f64, f64, f64)> = Vec::new();
    for v in path["vertices"].as_array().ok_or("TypeError")? {
        let a = v.as_array().ok_or("TypeError")?;
        vs.push((num(&a[0])?, num(&a[1])?, a.get(2).and_then(|b| b.as_f64()).unwrap_or(0.0)));
    }
    if path["closed"].as_bool().unwrap_or(false) && !vs.is_empty() {
        vs.push(vs[0]);
    }
    let mut edges = Vec::new();
    let mut prev: Option<(f64, f64)> = None;
    let mut prev_bulge = 0.0;
    for (x, y, b) in vs {
        let Some(p) = prev else {
            prev = Some((x, y));
            prev_bulge = b;
            continue;
        };
        if prev_bulge != 0.0 {
            let (c, sa, ea, r) =
                bulge::bulge_to_arc(p, (x, y), prev_bulge).map_err(|_| "ValueError".to_string())?;
            let chk = Vec3::from_angle(sa, r);
            let ccw = py_isclose(c.0 + chk.x, p.0, 1e-9, 1e-9) && py_isclose(c.1 + chk.y, p.1, 1e-9, 1e-9);
            let start = sa.to_degrees().rem_euclid(360.0);
            let mut end = ea.to_degrees().rem_euclid(360.0);
            if py_isclose(start, end, 1e-9, 0.0) && py_isclose(start, 0.0, 1e-9, 0.0) {
                end = 360.0;
            }
            edges.push(json!({
                "type": "arc", "center": [c.0, c.1], "radius": r,
                "start_angle": start, "end_angle": end, "ccw": ccw,
            }));
        } else {
            // upstream stores plain tuples here, which have no `.distance()`
            edges.push(json!({"type": "line", "start": [p.0, p.1], "end": [x, y], "tuple": true}));
        }
        prev = Some((x, y));
        prev_bulge = b;
    }
    Ok(json!({"type": "edge", "edges": edges}))
}

fn close_gaps(path: &mut Value, tol: f64) -> Result<(), String> {
    let edges = path["edges"].as_array().ok_or("TypeError")?.clone();
    if edges.len() < 2 {
        return Ok(());
    }
    if edges.iter().any(|e| e.get("tuple").is_some()) {
        return Err("AttributeError".into());
    }
    let mut out = vec![edges[0].clone()];
    let mut end = real_points(&edges[0])?.1;
    let n = edges.len();
    for i in 1..=n {
        let edge = &edges[i % n];
        let start = real_points(edge)?.0;
        if Vec3::from_xyz(end.0, end.1, 0.0).distance(Vec3::from_xyz(start.0, start.1, 0.0)) > tol {
            out.push(json!({"type": "line", "start": [end.0, end.1], "end": [start.0, start.1]}));
        }
        if i != n {
            out.push(edge.clone());
        }
        end = real_points(edge)?.1;
    }
    path["edges"] = Value::Array(out);
    Ok(())
}

pub fn boundary_ops(case: &Value) -> Res {
    let mut paths: Vec<Value> = case["paths"].as_array().ok_or("TypeError")?.clone();
    for op in case["ops"].as_array().ok_or("TypeError")? {
        match op["op"].as_str().unwrap_or("") {
            "polyline_to_edge_paths" => {
                let just_with_bulge = op.get("just_with_bulge").and_then(|v| v.as_bool()).unwrap_or(true);
                for p in paths.iter_mut() {
                    if p["type"].as_str() != Some("polyline") {
                        continue;
                    }
                    let has_bulge = p["vertices"]
                        .as_array()
                        .map(|vs| vs.iter().any(|v| v.get(2).and_then(|b| b.as_f64()).unwrap_or(0.0) != 0.0))
                        .unwrap_or(false);
                    if just_with_bulge && !has_bulge {
                        continue;
                    }
                    *p = polyline_to_edges(p)?;
                }
            }
            "arc_edges_to_ellipse_edges" => {
                for p in paths.iter_mut().filter(|p| p["type"].as_str() == Some("edge")) {
                    for e in p["edges"].as_array_mut().ok_or("TypeError")? {
                        if e["type"].as_str() != Some("arc") {
                            continue;
                        }
                        let r = num(&e["radius"])?;
                        *e = json!({
                            "type": "ellipse", "center": e["center"], "ratio": 1.0,
                            "major_axis": [r, 0.0],
                            "start_angle": e["start_angle"], "end_angle": e["end_angle"],
                            "ccw": e["ccw"],
                        });
                    }
                }
            }
            "close_gaps" => {
                let tol = num(&op["tol"])?;
                for p in paths.iter_mut().filter(|p| p["type"].as_str() == Some("edge")) {
                    close_gaps(p, tol)?;
                }
            }
            _ => return Err("ValueError".into()),
        }
    }
    for p in paths.iter_mut().filter(|p| p["type"].as_str() == Some("edge")) {
        for e in p["edges"].as_array_mut().ok_or("TypeError")? {
            if let Some(o) = e.as_object_mut() {
                o.remove("tuple");
            }
        }
    }
    let mut real = Vec::new();
    for p in paths.iter().filter(|p| p["type"].as_str() == Some("edge")) {
        for e in p["edges"].as_array().ok_or("TypeError")? {
            let (s, t) = real_points(e)?;
            real.push(json!([[s.0, s.1], [t.0, t.1]]));
        }
    }
    Ok(json!({"paths": paths, "real_points": real}))
}

// ---------------------------------------------------------------------
// hyperlink (DXFGraphic.set/get/has_hyperlink over PE_URL xdata)
// ---------------------------------------------------------------------

const PE_URL: &str = "PE_URL";

pub fn hyperlink_session(case: &Value) -> Res {
    use crate::{attr::Schema, entity::Entity};
    let schema = Schema::from_json(&json!({}))?;
    let mut entity = Entity::load(
        "LINE",
        schema,
        &std::collections::HashMap::new(),
        &dxf_codec::xtags::XTags::empty(),
    );
    let mut results = Vec::new();
    for step in case["steps"].as_array().ok_or("TypeError")? {
        let r: Res = (|| match step["op"].as_str().unwrap_or("?") {
            "set" => {
                let link = step["link"].as_str().ok_or("TypeError")?;
                let mut x = vec![json!(["tag", 1001, PE_URL]), json!(["tag", 1000, link])];
                let desc = step.get("description").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
                if let Some(d) = desc {
                    x.push(json!(["tag", 1002, "{"]));
                    x.push(json!(["tag", 1000, d]));
                    if let Some(l) = step.get("location").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                        x.push(json!(["tag", 1000, l]));
                    }
                    x.push(json!(["tag", 1002, "}"]));
                }
                entity.discard_xdata(PE_URL)?;
                entity.set_xdata(PE_URL, &Value::Array(x))?;
                Ok(Value::Null)
            }
            "has" => Ok(json!(entity.has_xdata(PE_URL)?)),
            "get" => {
                let mut out = [String::new(), String::new(), String::new()];
                if entity.has_xdata(PE_URL)? {
                    let tags = entity.get_xdata(PE_URL)?;
                    let strs: Vec<String> = tags
                        .iter()
                        .filter(|t| t[1] == json!(1000))
                        .map(|t| t[2].as_str().unwrap_or("").to_string())
                        .collect();
                    for (i, s) in strs.into_iter().take(3).enumerate() {
                        out[i] = s;
                    }
                }
                Ok(json!(out))
            }
            "xdata" => Ok(if entity.has_xdata(PE_URL)? {
                Value::Array(entity.get_xdata(PE_URL)?.iter().map(|t| json!([t[1], t[2]])).collect())
            } else {
                Value::Null
            }),
            _ => Err("ValueError".into()),
        })();
        results.push(match r {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e}),
        });
    }
    Ok(Value::Array(results))
}

// ---------------------------------------------------------------------
// urecord
// ---------------------------------------------------------------------

const STR_CODE: i64 = 1;
const INT_CODE: i64 = 90;
const FLOAT_CODE: i64 = 40;
const VEC3_CODE: i64 = 10;
const COLLECTION_CODE: i64 = 302;
const MAX_STR: usize = 2049;

fn is_number(v: &Value) -> bool {
    matches!(v.get(0).and_then(|t| t.as_str()), Some("int") | Some("float"))
}

fn key_eq(a: &Value, b: &Value) -> bool {
    if is_number(a) && is_number(b) {
        return a[1].as_f64() == b[1].as_f64();
    }
    a == b
}

/// `dict(take2(items))` with Python key equality; unhashable keys raise.
fn items_to_dict(items: Vec<Value>) -> Result<Value, String> {
    let mut pairs: Vec<(Value, Value)> = Vec::new();
    let mut it = items.into_iter();
    while let (Some(k), Some(v)) = (it.next(), it.next()) {
        if matches!(k.get(0).and_then(|t| t.as_str()), Some("list") | Some("dict")) {
            return Err("TypeError".into());
        }
        match pairs.iter_mut().find(|(pk, _)| key_eq(pk, &k)) {
            Some(slot) => slot.1 = v,
            None => pairs.push((k, v)),
        }
    }
    Ok(json!(["dict", pairs.into_iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()]))
}

pub fn parse_items(tags: &[Value]) -> Res {
    let mut stack: Vec<Vec<Value>> = Vec::new();
    let mut items: Vec<Value> = Vec::new();
    for tag in tags {
        let code = tag[0].as_i64().ok_or("TypeError")?;
        let value = &tag[1];
        match code {
            STR_CODE => items.push(json!(["str", value.as_str().map_or_else(|| value.to_string(), String::from)])),
            INT_CODE => items.push(json!(["int", value.as_i64().ok_or("ValueError")?])),
            FLOAT_CODE => items.push(json!(["float", num(value)?])),
            VEC3_CODE => items.push(json!(["vec3", vj(vec3(value)?)])),
            COLLECTION_CODE if matches!(value.as_str(), Some("[") | Some("{")) => {
                stack.push(std::mem::take(&mut items));
            }
            COLLECTION_CODE if matches!(value.as_str(), Some("]") | Some("}")) => {
                let mut prev = stack.pop().ok_or("DXFStructureError")?;
                let done = std::mem::take(&mut items);
                if value.as_str() == Some("}") {
                    prev.push(items_to_dict(done)?);
                } else {
                    prev.push(json!(["list", done]));
                }
                items = prev;
            }
            _ => return Err("DXFValueError".into()),
        }
    }
    if !stack.is_empty() {
        return Err("DXFStructureError".into());
    }
    Ok(Value::Array(items))
}

fn tags_from_list(items: &[Value], out: &mut Vec<Value>) -> Result<(), String> {
    for item in items {
        let kind = item.get(0).and_then(|t| t.as_str()).unwrap_or("");
        match kind {
            "str" => {
                let s = item[1].as_str().ok_or("TypeError")?;
                if s.chars().count() > MAX_STR || s.contains('\n') || s.contains('\r') {
                    return Err("DXFValueError".into());
                }
                out.push(json!([STR_CODE, s]));
            }
            "int" => out.push(json!([INT_CODE, item[1]])),
            "float" => out.push(json!([FLOAT_CODE, item[1]])),
            "vec3" => out.push(json!([VEC3_CODE, item[1]])),
            "vec2" => out.push(json!([VEC3_CODE, vj(vec3(&item[1])?)])),
            "list" | "tuple" => {
                out.push(json!([COLLECTION_CODE, "["]));
                tags_from_list(item[1].as_array().ok_or("TypeError")?, out)?;
                out.push(json!([COLLECTION_CODE, "]"]));
            }
            "dict" => {
                out.push(json!([COLLECTION_CODE, "{"]));
                let mut flat = Vec::new();
                for kv in item[1].as_array().ok_or("TypeError")? {
                    flat.push(kv[0].clone());
                    flat.push(kv[1].clone());
                }
                tags_from_list(&flat, out)?;
                out.push(json!([COLLECTION_CODE, "}"]));
            }
            _ => return Err("DXFTypeError".into()),
        }
    }
    Ok(())
}

pub fn compile_user_record(case: &Value) -> Res {
    let mut out = vec![json!([2, case["name"]])];
    tags_from_list(case["data"].as_array().ok_or("TypeError")?, &mut out)?;
    Ok(Value::Array(out))
}

/// `parse_xrecord` incl. its `and` (not `or`) name check.
pub fn parse_xrecord(case: &Value) -> Res {
    let tags = case["tags"].as_array().ok_or("TypeError")?;
    if let Some(first) = tags.first() {
        if first[0].as_i64() != Some(2) && first[1] != case["name"] {
            return Err("DXFTypeError".into());
        }
        return parse_items(&tags[1..]);
    }
    Ok(json!([]))
}

const BINARY_CHUNK: usize = 127;

pub fn parse_binary_data(case: &Value) -> Res {
    let tags = case["tags"].as_array().ok_or("TypeError")?;
    if tags.first().and_then(|t| t[0].as_i64()) != Some(160) {
        return Ok(json!(""));
    }
    let hex: String = tags.iter().filter(|t| t[0].as_i64() == Some(310)).filter_map(|t| t[1].as_str()).collect();
    Ok(json!(hex.to_uppercase()))
}

pub fn binary_record_tags(case: &Value) -> Res {
    let hex = case["data"].as_str().ok_or("TypeError")?;
    let mut out = vec![json!([160, hex.len() / 2])];
    let mut i = 0;
    while i < hex.len() {
        let end = (i + BINARY_CHUNK * 2).min(hex.len());
        out.push(json!([310, hex[i..end].to_uppercase()]));
        i = end;
    }
    Ok(Value::Array(out))
}

pub fn run(case: &Value) -> Value {
    let id = case.get("id").cloned().unwrap_or(Value::Null);
    let r: Res = match case.get("ty").and_then(|v| v.as_str()).unwrap_or("") {
        "virtual_lwpolyline" => virtual_lwpolyline(case),
        "virtual_polyline" => virtual_polyline(case),
        "vertex_attribs" => vertex_attribs(case),
        "vertex_format" => vertex_format(case),
        "append_formatted_vertices" => append_formatted_vertices(case),
        "lwpoints" => lwpoints_session(case),
        "upright" => upright(case),
        "virtual_boundary_paths" => virtual_boundary_paths(case),
        "boundary_ops" => boundary_ops(case),
        "hyperlink" => hyperlink_session(case),
        "parse_items" => parse_items(case["tags"].as_array().map(|v| v.as_slice()).unwrap_or(&[])),
        "compile_user_record" => compile_user_record(case),
        "parse_xrecord" => parse_xrecord(case),
        "parse_binary_data" => parse_binary_data(case),
        "binary_record_tags" => binary_record_tags(case),
        _ => Err("ValueError".into()),
    };
    let value = match r {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    };
    json!({"id": id, "value": value})
}
