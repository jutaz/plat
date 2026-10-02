//! Remaining entity-level helpers of upstream tests 101/102/103/110/227/249:
//! `ezdxf.entities.mesh` packed-data builders (`create_vertex_array`,
//! `create_face_list`, `create_edge_array`, `create_crease_array`,
//! `face_to_array`), `BoundaryPaths.all_to_spline_edges` / `is_valid`,
//! `SubclassProcessor.detect_implementation_version`, the `AppData` and
//! `Reactors` containers and the `DXFEntity.*_xdata_list` helpers.
//!
//! Cases are JSON; every session step yields `{"ok": v}` or `{"error": name}`
//! where `name` is the Python exception type name.

use crate::xdata_api::XData;
use dxf_codec::tag::{
    cast_tag_value, is_binary_data, is_point_code, DxfBinaryTag, DxfTag, DxfVertex, TagValue,
};
use dxf_codec::text::{compile_text, items_from_json, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_math::bspline::{open_uniform_knot_vector, BSpline};
use dxf_math::ellipse::{angle_to_param, EllipseGeom};
use dxf_math::Vec3;
use serde_json::{json, Value};
use std::collections::HashMap;

type Res<T> = Result<T, String>;

const MARKER_102: i32 = 102;
const REACTOR_CODE: i32 = 330;
const ACAD_REACTORS: &str = "{ACAD_REACTORS";

fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

fn tag(code: i32, value: TagValue) -> CompiledItem {
    CompiledItem::Tag(DxfTag::new(code, value))
}

fn str_value(item: &CompiledItem) -> Option<&str> {
    match item {
        CompiledItem::Tag(DxfTag { value: TagValue::Str(s), .. }) => Some(s),
        _ => None,
    }
}

fn s<'a>(v: &'a Value, key: &str) -> Res<&'a str> {
    v[key].as_str().ok_or_else(|| "TypeError".to_string())
}

fn num(v: &Value) -> Res<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

/// `dxftag(code, value)` over JSON `[code, value]` pairs.
fn items_from_pairs(pairs: &Value) -> Res<Vec<CompiledItem>> {
    let mut out = Vec::new();
    for pair in pairs.as_array().ok_or("TypeError")? {
        let code = pair[0].as_i64().ok_or("TypeError")? as i32;
        let value = &pair[1];
        if is_binary_data(code) {
            let hex = value.as_str().ok_or("TypeError")?;
            out.push(CompiledItem::Binary(DxfBinaryTag::from_hex(code, hex).map_err(|_| "Error".to_string())?));
        } else if is_point_code(code) {
            let coords = value
                .as_array()
                .ok_or("TypeError")?
                .iter()
                .map(num)
                .collect::<Res<Vec<f64>>>()?;
            out.push(CompiledItem::Vertex(DxfVertex::new(code, coords)));
        } else {
            out.push(tag(code, cast_tag_value(code, value).map_err(|e| e.to_string())?));
        }
    }
    Ok(out)
}

fn freeze(items: &[CompiledItem]) -> Value {
    Value::Array(items.iter().map(|i| i.to_json()).collect())
}

fn split_text(text: &str) -> Res<XTags> {
    let items = compile_text(text).map_err(|e| e.to_string())?;
    XTags::split(items).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- mesh

fn tag_index(tags: &[CompiledItem], code: i32) -> Res<usize> {
    tags.iter().position(|t| code_of(t) == code).ok_or_else(|| "DXFValueError".to_string())
}

/// `Tags.collect_consecutive_tags(codes=(code,), start=start)`.
fn collect_consecutive(tags: &[CompiledItem], code: i32, start: usize) -> Vec<&CompiledItem> {
    tags.iter().skip(start).take_while(|t| code_of(t) == code).collect()
}

fn int_of(item: &CompiledItem) -> i64 {
    match item {
        CompiledItem::Tag(DxfTag { value: TagValue::Int(i), .. }) => *i,
        _ => 0,
    }
}

fn float_of(item: &CompiledItem) -> f64 {
    match item {
        CompiledItem::Tag(DxfTag { value: TagValue::Float(f), .. }) => *f,
        CompiledItem::Tag(DxfTag { value: TagValue::Int(i), .. }) => *i as f64,
        _ => 0.0,
    }
}

/// `face_to_array`: unsigned array typecode by the largest index.
fn face_to_array(face: &[i64]) -> Res<(&'static str, Vec<i64>)> {
    let max = *face.iter().max().ok_or("ValueError")?;
    let typecode = if max < 256 {
        "B"
    } else if max < 65536 {
        "I"
    } else {
        "L"
    };
    if face.iter().any(|v| *v < 0) {
        return Err("OverflowError".into());
    }
    Ok((typecode, face.to_vec()))
}

fn mesh_case(case: &Value) -> Res<Value> {
    let op = s(case, "op")?;
    if op == "face_to_array" {
        let face: Vec<i64> = case["face"]
            .as_array()
            .ok_or("TypeError")?
            .iter()
            .map(|v| v.as_i64().ok_or_else(|| "TypeError".to_string()))
            .collect::<Res<_>>()?;
        let (typecode, values) = face_to_array(&face)?;
        return Ok(json!({"typecode": typecode, "values": values}));
    }
    let xt = split_text(s(case, "text")?)?;
    let tags = xt.subclasses.get(2).ok_or("IndexError")?;
    match op {
        "vertex_array" => {
            let start = tag_index(tags, 92)? + 1;
            let vertices = collect_consecutive(tags, 10, start);
            let mut rows: Vec<Vec<f64>> = Vec::new();
            for v in &vertices {
                match v {
                    CompiledItem::Vertex(x) => rows.push(x.coords.clone()),
                    _ => return Err("TypeError".into()),
                }
            }
            if let Some(first) = rows.first() {
                if rows.iter().any(|r| r.len() != first.len()) {
                    return Err("ValueError".into());
                }
                if first.len() != 3 {
                    return Err("TypeError".into());
                }
            }
            let mut out = Vec::new();
            for r in &rows {
                for (i, x) in r.iter().enumerate() {
                    out.push(json!([10 + 10 * i as i32, x]));
                }
            }
            Ok(json!({"len": rows.len(), "values": rows, "tags": out}))
        }
        "face_list" => {
            let start = tag_index(tags, 93)? + 1;
            let mut faces: Vec<(&'static str, Vec<i64>)> = Vec::new();
            let mut face: Vec<i64> = Vec::new();
            let mut counter: i64 = 0;
            for t in collect_consecutive(tags, 90, start) {
                let value = int_of(t);
                if counter == 0 {
                    counter = value;
                    if !face.is_empty() {
                        faces.push(face_to_array(&face)?);
                        face = Vec::new();
                    }
                } else {
                    counter -= 1;
                    face.push(value);
                }
            }
            if !face.is_empty() {
                faces.push(face_to_array(&face)?);
            }
            let tag_count: usize = faces.len() + faces.iter().map(|f| f.1.len()).sum::<usize>();
            let mut out = vec![json!([93, tag_count])];
            for (_, f) in &faces {
                out.push(json!([90, f.len()]));
                for i in f {
                    out.push(json!([90, i]));
                }
            }
            let faces_json: Vec<Value> = faces.iter().map(|(t, v)| json!({"typecode": t, "values": v})).collect();
            Ok(json!({"len": faces.len(), "tag_count": tag_count, "faces": faces_json, "tags": out}))
        }
        "edge_array" => {
            let start = tag_index(tags, 94)? + 1;
            let values: Vec<i64> = collect_consecutive(tags, 90, start).into_iter().map(int_of).collect();
            if values.iter().any(|v| *v < 0) {
                return Err("OverflowError".into());
            }
            let mut out = vec![json!([94, values.len() / 2])];
            out.extend(values.iter().map(|v| json!([90, v])));
            Ok(json!({"len": values.len() / 2, "values": values, "tags": out}))
        }
        "crease_array" => {
            let start = tag_index(tags, 95)? + 1;
            let values: Vec<f64> = collect_consecutive(tags, 140, start)
                .into_iter()
                .map(|t| float_of(t) as f32 as f64)
                .collect();
            Ok(json!({"len": values.len(), "values": values}))
        }
        _ => Err("ValueError".into()),
    }
}

// ------------------------------------------------------- boundary paths

fn v2(v: &Value) -> Res<(f64, f64)> {
    let a = v.as_array().ok_or("TypeError")?;
    Ok((num(a.first().ok_or("IndexError")?)?, num(a.get(1).ok_or("IndexError")?)?))
}

/// Mirrors `SplineEdge` defaults and `EdgePath.add_spline` knot fallback.
fn normalize_spline(e: &mut Value) -> Res<()> {
    let degree = e.get("degree").and_then(Value::as_i64).unwrap_or(3);
    let cps = e.get("control_points").cloned().unwrap_or(json!([]));
    let knots = match e.get("knot_values") {
        Some(k) if !k.is_null() => k.clone(),
        _ => {
            let n = cps.as_array().map_or(0, |a| a.len()) as i64;
            json!(open_uniform_knot_vector(n, degree + 1, false).map_err(|g| g.name().to_string())?)
        }
    };
    let weights = e.get("weights").cloned().filter(|w| !w.is_null()).unwrap_or(json!([]));
    let fit = e.get("fit_points").cloned().filter(|w| !w.is_null()).unwrap_or(json!([]));
    let overrides = e.get("set").cloned();
    let mut out = json!({
        "type": "spline", "degree": degree, "control_points": cps,
        "knot_values": knots, "weights": weights, "fit_points": fit,
    });
    if let Some(Value::Object(o)) = overrides {
        for (k, v) in o {
            out[k] = v;
        }
    }
    *e = out;
    Ok(())
}

fn edge_valid(e: &Value) -> bool {
    if e["type"].as_str() != Some("spline") {
        return true;
    }
    let cps = e["control_points"].as_array().map_or(0, |a| a.len()) as i64;
    if cps > 0 {
        let order = e["degree"].as_i64().unwrap_or(3) + 1;
        if order > cps {
            return false;
        }
        return e["knot_values"].as_array().map_or(0, |a| a.len()) as i64 == cps + order;
    }
    e["fit_points"].as_array().map_or(0, |a| a.len()) >= 2
}

fn ellipse_to_spline(e: &Value, count_num: f64) -> Res<Value> {
    let (cx, cy) = v2(&e["center"])?;
    let (mx, my) = v2(&e["major_axis"])?;
    let ratio = num(&e["ratio"])?;
    let zero_div = |_| "ZeroDivisionError".to_string();
    let start = angle_to_param(ratio, num(&e["start_angle"])?.to_radians()).map_err(zero_div)?;
    let end = angle_to_param(ratio, num(&e["end_angle"])?.to_radians()).map_err(zero_div)?;
    let ellipse = EllipseGeom::new(
        Vec3::from_xyz(cx, cy, 0.0),
        Vec3::from_xyz(mx, my, 0.0),
        Vec3::from_xyz(0.0, 0.0, 1.0),
        ratio,
        start,
        end,
        true,
    )
    .map_err(|g| g.name().to_string())?;
    let count = ((count_num * ellipse.param_span() / std::f64::consts::TAU) as i64).max(3);
    let mut tool = BSpline::ellipse_approximation(&ellipse, count).map_err(|g| g.name().to_string())?;
    let degree = tool.degree();
    if e["ccw"].as_bool() == Some(false) {
        tool = tool.reverse().map_err(|g| g.name().to_string())?;
    }
    let cps: Vec<Value> = tool.control_points().iter().map(|p| json!([p.x, p.y])).collect();
    Ok(json!({
        "type": "spline", "degree": degree, "control_points": cps,
        "knot_values": tool.knot_list(), "weights": tool.weight_list(), "fit_points": [],
    }))
}

fn boundary_case(case: &Value) -> Res<Value> {
    let mut paths: Vec<Value> = case["paths"].as_array().ok_or("TypeError")?.clone();
    for p in paths.iter_mut().filter(|p| p["type"].as_str() == Some("edge")) {
        for e in p["edges"].as_array_mut().ok_or("TypeError")? {
            if e["type"].as_str() == Some("spline") {
                normalize_spline(e)?;
            }
        }
    }
    for op in case["ops"].as_array().ok_or("TypeError")? {
        if op["op"].as_str() != Some("all_to_spline_edges") {
            return Err("ValueError".into());
        }
        let n = op.get("num").and_then(Value::as_f64).unwrap_or(64.0);
        for p in paths.iter_mut() {
            if p["type"].as_str() != Some("polyline") {
                continue;
            }
            let has_bulge = p["vertices"]
                .as_array()
                .map(|vs| vs.iter().any(|v| v.get(2).and_then(Value::as_f64).unwrap_or(0.0) != 0.0))
                .unwrap_or(false);
            if has_bulge {
                *p = crate::ops::polyline_to_edges(p)?;
            }
        }
        for p in paths.iter_mut().filter(|p| p["type"].as_str() == Some("edge")) {
            for e in p["edges"].as_array_mut().ok_or("TypeError")? {
                if e["type"].as_str() != Some("arc") {
                    continue;
                }
                let r = num(&e["radius"])?;
                *e = json!({
                    "type": "ellipse", "center": e["center"], "ratio": 1.0, "major_axis": [r, 0.0],
                    "start_angle": e["start_angle"], "end_angle": e["end_angle"], "ccw": e["ccw"],
                });
            }
        }
        for p in paths.iter_mut().filter(|p| p["type"].as_str() == Some("edge")) {
            for e in p["edges"].as_array_mut().ok_or("TypeError")? {
                if e["type"].as_str() == Some("ellipse") {
                    *e = ellipse_to_spline(e, n)?;
                }
            }
        }
    }
    let mut edge_valid_flags = Vec::new();
    for p in paths.iter_mut().filter(|p| p["type"].as_str() == Some("edge")) {
        let mut flags = Vec::new();
        for e in p["edges"].as_array_mut().ok_or("TypeError")? {
            if let Some(o) = e.as_object_mut() {
                o.remove("tuple");
            }
            flags.push(edge_valid(e));
        }
        edge_valid_flags.push(flags);
    }
    let valid = edge_valid_flags.iter().all(|f| f.iter().all(|v| *v));
    Ok(json!({"paths": paths, "edge_valid": edge_valid_flags, "valid": valid}))
}

// --------------------------------------------- detect_implementation_version

fn detect_case(case: &Value) -> Res<Value> {
    let xt = split_text(s(case, "text")?)?;
    if xt.subclasses.is_empty() {
        return Err("ValueError".into());
    }
    let index = case["subclass_index"].as_i64().ok_or("TypeError")?;
    let len = xt.subclasses.len() as i64;
    let pos = if index < 0 { index + len } else { index };
    let group_code = case["group_code"].as_i64().ok_or("TypeError")? as i32;
    let subclass = if (0..len).contains(&pos) { Some(&xt.subclasses[pos as usize]) } else { None };
    if let Some(sub) = subclass {
        if sub.len() > 1 && code_of(&sub[1]) == group_code {
            return Ok(match &sub[1] {
                CompiledItem::Tag(t) => t.value.to_json(),
                CompiledItem::Vertex(v) => json!(v.coords),
                CompiledItem::Binary(b) => json!(b.to_hex_string()),
            });
        }
    }
    Ok(case["default"].clone())
}

// ------------------------------------------------------------- AppData

fn uniform_appid(appid: &str) -> Res<String> {
    match appid.chars().next() {
        None => Err("IndexError".into()),
        Some('{') => Ok(appid.to_string()),
        Some(_) => Ok(format!("{{{appid}")),
    }
}

#[derive(Clone, Default)]
struct AppData {
    data: Vec<(String, Vec<CompiledItem>)>,
}

impl AppData {
    fn set(&mut self, tags: Vec<CompiledItem>) -> Res<()> {
        let Some(first) = tags.first() else { return Ok(()) };
        let key = match first {
            CompiledItem::Tag(t) => t.value.as_dxf_string(),
            _ => return Err("TypeError".into()),
        };
        match self.data.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = tags,
            None => self.data.push((key, tags)),
        }
        Ok(())
    }

    fn add(&mut self, appid: &str, mut data: Vec<CompiledItem>) -> Res<()> {
        let appid = uniform_appid(appid)?;
        let open = tag(MARKER_102, TagValue::Str(appid.clone()));
        let close = tag(MARKER_102, TagValue::Str("}".into()));
        if data.is_empty() {
            return Err("IndexError".into());
        }
        if data[0] != open {
            data.insert(0, open);
        }
        if data.last() != Some(&close) {
            data.push(close);
        }
        self.set(data)
    }
}

fn step_result(r: Res<Value>) -> Value {
    match r {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    }
}

fn appdata_session(case: &Value) -> Value {
    let mut slots: HashMap<String, AppData> = HashMap::new();
    let mut results = Vec::new();
    for step in case["steps"].as_array().cloned().unwrap_or_default() {
        let name = step.get("x").and_then(Value::as_str).unwrap_or("a").to_string();
        let r: Res<Value> = (|| {
            let op = s(&step, "op")?;
            if op == "new" {
                slots.insert(name.clone(), AppData::default());
                return Ok(Value::Null);
            }
            if op == "clone" {
                let c = slots.get(&name).ok_or("KeyError")?.clone();
                slots.insert(s(&step, "into")?.to_string(), c);
                return Ok(Value::Null);
            }
            let a = slots.get_mut(&name).ok_or("KeyError")?;
            match op {
                "set" => {
                    let tags = items_from_json(&step["tags"]).map_err(|e| e.to_string())?;
                    a.set(tags).map(|_| Value::Null)
                }
                "add" => {
                    let data = items_from_pairs(&step["data"])?;
                    a.add(s(&step, "appid")?, data).map(|_| Value::Null)
                }
                "get" => {
                    let key = uniform_appid(s(&step, "appid")?)?;
                    a.data
                        .iter()
                        .find(|(k, _)| *k == key)
                        .map(|(_, t)| freeze(t))
                        .ok_or_else(|| "DXFKeyError".to_string())
                }
                "contains" => {
                    let key = uniform_appid(s(&step, "appid")?)?;
                    Ok(json!(a.data.iter().any(|(k, _)| *k == key)))
                }
                "len" => Ok(json!(a.data.len())),
                "discard" => {
                    let key = uniform_appid(s(&step, "appid")?)?;
                    a.data.retain(|(k, _)| *k != key);
                    Ok(Value::Null)
                }
                "export" => Ok(Value::Array(a.data.iter().map(|(_, t)| freeze(t)).collect())),
                _ => Err("ValueError".into()),
            }
        })();
        results.push(step_result(r));
    }
    Value::Array(results)
}

// ------------------------------------------------------------- Reactors

fn parse_hex(s: &str) -> Res<i128> {
    let t = s.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("ValueError".into());
    }
    let v = i128::from_str_radix(t, 16).map_err(|_| "ValueError".to_string())?;
    Ok(if neg { -v } else { v })
}

#[derive(Clone, Default)]
struct Reactors {
    handles: Vec<String>,
}

impl Reactors {
    fn from_iter(handles: impl IntoIterator<Item = String>) -> Self {
        let mut r = Self::default();
        for h in handles {
            r.add(&h);
        }
        r
    }

    fn add(&mut self, h: &str) {
        if !self.handles.iter().any(|x| x == h) {
            self.handles.push(h.to_string());
        }
    }

    fn get(&self) -> Res<Vec<String>> {
        let mut keyed = Vec::new();
        for h in &self.handles {
            keyed.push((parse_hex(h)?, h.clone()));
        }
        keyed.sort_by_key(|(k, _)| *k);
        Ok(keyed.into_iter().map(|(_, h)| h).collect())
    }
}

fn handle_list(v: &Value) -> Res<Vec<String>> {
    if v.is_null() {
        return Ok(Vec::new());
    }
    v.as_array()
        .ok_or("TypeError")?
        .iter()
        .map(|h| h.as_str().map(str::to_string).ok_or_else(|| "TypeError".to_string()))
        .collect()
}

fn reactors_session(case: &Value) -> Value {
    let mut slots: HashMap<String, Reactors> = HashMap::new();
    let mut results = Vec::new();
    for step in case["steps"].as_array().cloned().unwrap_or_default() {
        let name = step.get("x").and_then(Value::as_str).unwrap_or("r").to_string();
        let r: Res<Value> = (|| {
            let op = s(&step, "op")?;
            match op {
                "new" => {
                    slots.insert(name.clone(), Reactors::from_iter(handle_list(&step["handles"])?));
                    return Ok(Value::Null);
                }
                "copy" => {
                    let c = slots.get(&name).ok_or("KeyError")?.clone();
                    slots.insert(s(&step, "into")?.to_string(), c);
                    return Ok(Value::Null);
                }
                "from_tags" => {
                    let r = if step["tags"].is_null() {
                        Reactors::default()
                    } else {
                        let tags = items_from_json(&step["tags"]).map_err(|e| e.to_string())?;
                        if tags.len() < 2 {
                            return Err("DXFStructureError".into());
                        }
                        let mut hs = Vec::new();
                        for t in &tags[1..tags.len() - 1] {
                            hs.push(str_value(t).ok_or("TypeError")?.to_string());
                        }
                        Reactors::from_iter(hs)
                    };
                    slots.insert(name.clone(), r);
                    return Ok(Value::Null);
                }
                _ => {}
            }
            let r = slots.get_mut(&name).ok_or("KeyError")?;
            match op {
                "len" => Ok(json!(r.handles.len())),
                "contains" => Ok(json!(r.handles.iter().any(|h| h == s(&step, "handle").unwrap_or("")))),
                "get" | "iter" => Ok(json!(r.get()?)),
                "set" => {
                    *r = Reactors::from_iter(handle_list(&step["handles"])?);
                    Ok(Value::Null)
                }
                "add" => {
                    r.add(s(&step, "handle")?);
                    Ok(Value::Null)
                }
                "discard" => {
                    let h = s(&step, "handle")?;
                    r.handles.retain(|x| x != h);
                    Ok(Value::Null)
                }
                "export" => {
                    let mut out = vec![json!([MARKER_102, ACAD_REACTORS])];
                    out.extend(r.get()?.into_iter().map(|h| json!([REACTOR_CODE, h])));
                    out.push(json!([MARKER_102, "}"]));
                    Ok(Value::Array(out))
                }
                _ => Err("ValueError".into()),
            }
        })();
        results.push(step_result(r));
    }
    Value::Array(results)
}

// ------------------------------------------------- DXFEntity xdata lists

fn truthy(x: &Option<XData>) -> bool {
    x.as_ref().is_some_and(|d| !d.data.is_empty())
}

fn xlist_session(case: &Value) -> Value {
    let mut xdata: Option<XData> = None;
    let mut results = Vec::new();
    for step in case["steps"].as_array().cloned().unwrap_or_default() {
        let r: Res<Value> = (|| {
            let op = s(&step, "op")?;
            let appid = s(&step, "appid")?;
            let name = step.get("name").and_then(Value::as_str).unwrap_or("");
            match op {
                "has_xdata" => Ok(json!(truthy(&xdata) && xdata.as_ref().unwrap().contains(appid))),
                "get_xdata" => match xdata.as_ref().filter(|_| truthy(&xdata)) {
                    Some(x) => Ok(freeze(&x.get(appid)?[1..])),
                    None => Err("DXFValueError".into()),
                },
                "set_xdata" => {
                    let tags = items_from_pairs(&step["tags"])?;
                    xdata.get_or_insert_with(XData::default).add(appid, tags).map(|_| Value::Null)
                }
                "discard_xdata" => {
                    if truthy(&xdata) {
                        xdata.as_mut().unwrap().discard(appid);
                    }
                    Ok(Value::Null)
                }
                "has_xdata_list" => {
                    if truthy(&xdata) && xdata.as_ref().unwrap().contains(appid) {
                        xdata.as_ref().unwrap().has_xlist(appid, name).map(|b| json!(b))
                    } else {
                        Ok(json!(false))
                    }
                }
                "get_xdata_list" => match xdata.as_ref().filter(|_| truthy(&xdata)) {
                    Some(x) => x.get_xlist(appid, name).map(|t| freeze(&t)),
                    None => Err("DXFValueError".into()),
                },
                "set_xdata_list" => {
                    let tags = items_from_pairs(&step["tags"])?;
                    xdata.get_or_insert_with(XData::default).set_xlist(appid, name, tags).map(|_| Value::Null)
                }
                "discard_xdata_list" => {
                    if truthy(&xdata) {
                        xdata.as_mut().unwrap().discard_xlist(appid, name)?;
                    }
                    Ok(Value::Null)
                }
                "replace_xdata_list" => {
                    let tags = items_from_pairs(&step["tags"])?;
                    match xdata.as_mut() {
                        Some(x) => x.replace_xlist(appid, name, tags).map(|_| Value::Null),
                        None => Err("AssertionError".into()),
                    }
                }
                _ => Err("ValueError".into()),
            }
        })();
        results.push(step_result(r));
    }
    Value::Array(results)
}

/// Runs one case; returns `{"id", "value"}`.
pub fn run(case: &Value) -> Value {
    let value = match case["ty"].as_str().unwrap_or("") {
        "mesh" => step_result(mesh_case(case)),
        "boundary" => step_result(boundary_case(case)),
        "detect" => step_result(detect_case(case)),
        "appdata" => appdata_session(case),
        "reactors" => reactors_session(case),
        "xlist" => xlist_session(case),
        _ => json!({"error": "ValueError"}),
    };
    json!({"id": case["id"], "value": value})
}
