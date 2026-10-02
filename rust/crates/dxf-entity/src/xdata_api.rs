//! `ezdxf.entities.xdata` (`XData`, `XDataUserList`, `XDataUserDict`,
//! `transform_xdata_tags`), `find_begin_and_end_of_encoded_xdata_tags` and
//! `RoundtripXRecord` (`acad_xrec_roundtrip.py`) as an op-script session.
//!
//! Errors are Python exception type names (`DXFValueError`, `KeyError`,
//! `NotFoundException`, ...). User values travel as JSON: strings, numbers,
//! booleans, null and `{"v": [x, y, z]}` for `Vec3`.
//!
//! `XDataUserList.entity()` / `XDataUserDict.entity()` run against a modelled
//! entity (`e_*` ops): an `xdata` slot that is `None` until the context manager
//! creates the `XData`.
//!
//! Not ported: the identity-only `update_keys` helper.

use crate::gfx_api;
use dxf_codec::tag::{
    cast_tag_value, is_binary_data, is_point_code, is_valid_xdata_code, DxfBinaryTag, DxfTag,
    DxfVertex, TagValue,
};
use dxf_codec::text::{compile_text, items_from_json, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_math::{Matrix44, Vec3};
use serde_json::{json, Value};
use std::collections::HashMap;

pub type Res<T> = Result<T, String>;

const VALUE_ERR: &str = "DXFValueError";
const TYPE_ERR: &str = "DXFTypeError";
const MARKER: i32 = 1001;
const LIST_NAME: i32 = 1000;
const MAX_STR: usize = 255;

fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

fn str_of_item(item: &CompiledItem) -> Option<&str> {
    match item {
        CompiledItem::Tag(DxfTag { value: TagValue::Str(s), .. }) => Some(s),
        _ => None,
    }
}

fn tag(code: i32, value: TagValue) -> CompiledItem {
    CompiledItem::Tag(DxfTag::new(code, value))
}

fn marker(appid: &str) -> CompiledItem {
    tag(MARKER, TagValue::Str(appid.to_string()))
}

fn is_brace(item: &CompiledItem, brace: &str) -> bool {
    code_of(item) == 1002 && str_of_item(item) == Some(brace)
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
                .map(|x| x.as_f64().ok_or("TypeError".to_string()))
                .collect::<Res<Vec<f64>>>()?;
            out.push(CompiledItem::Vertex(DxfVertex::new(code, coords)));
        } else {
            out.push(tag(code, cast_tag_value(code, value).map_err(|e| e.to_string())?));
        }
    }
    Ok(out)
}

/// `tuples_to_tags`: raw tags, no value cast.
fn raw_items_from_pairs(pairs: &Value) -> Res<Vec<CompiledItem>> {
    let mut out = Vec::new();
    for pair in pairs.as_array().ok_or("TypeError")? {
        let code = pair[0].as_i64().ok_or("TypeError")? as i32;
        if is_point_code(code) {
            let coords = pair[1]
                .as_array()
                .ok_or("TypeError")?
                .iter()
                .map(|x| x.as_f64().ok_or("TypeError".to_string()))
                .collect::<Res<Vec<f64>>>()?;
            out.push(CompiledItem::Vertex(DxfVertex::new(code, coords)));
        } else {
            out.push(tag(code, TagValue::from_json(&pair[1]).map_err(|e| e.to_string())?));
        }
    }
    Ok(out)
}

fn freeze(items: &[CompiledItem]) -> Value {
    Value::Array(items.iter().map(|i| i.to_json()).collect())
}

/// `get_start_and_end_of_named_list_in_xdata`: `Ok(None)` = `NotFoundException`.
pub fn named_list_range(name: &str, tags: &[CompiledItem]) -> Res<Option<(usize, usize)>> {
    let mut start = None;
    let mut level = 0;
    for (index, item) in tags.iter().enumerate() {
        if start.is_none() && code_of(item) == LIST_NAME && str_of_item(item) == Some(name) {
            let next = tags.get(index + 1).ok_or("IndexError")?;
            if is_brace(next, "{") {
                start = Some(index);
                continue;
            }
        }
        let Some(first) = start else { continue };
        if is_brace(item, "{") {
            level += 1;
        } else if is_brace(item, "}") {
            level -= 1;
        }
        if level == 0 {
            return Ok(Some((first, index + 1)));
        }
    }
    match start {
        None => Ok(None),
        Some(_) => Err("DXFStructureError".to_string()),
    }
}

/// `find_begin_and_end_of_encoded_xdata_tags`.
pub fn find_encoded_range(name: &str, tags: &[CompiledItem]) -> Res<(usize, usize)> {
    let begin = format!("{name}_BEGIN");
    let end_name = format!("{name}_END");
    let (mut start, mut end) = (None, None);
    for (index, item) in tags.iter().enumerate() {
        if code_of(item) != LIST_NAME {
            continue;
        }
        let value = str_of_item(item);
        if value == Some(begin.as_str()) {
            start = Some(index);
        } else if value == Some(end_name.as_str()) {
            end = Some(index + 1);
            break;
        }
    }
    match (start, end) {
        (Some(s), Some(e)) => Ok((s, e)),
        (None, Some(_)) | (Some(_), None) => Err("DXFStructureError".to_string()),
        (None, None) => Err("NotFoundException".to_string()),
    }
}

fn xdata_list(name: &str, tags: Vec<CompiledItem>) -> Vec<CompiledItem> {
    let mut out = Vec::new();
    if !name.is_empty() {
        out.push(tag(LIST_NAME, TagValue::Str(name.to_string())));
    }
    out.push(tag(1002, TagValue::Str("{".into())));
    out.extend(tags);
    out.push(tag(1002, TagValue::Str("}".into())));
    out
}

fn vec3_of(item: &CompiledItem) -> Res<Vec3> {
    match item {
        CompiledItem::Vertex(v) if v.coords.len() >= 2 => {
            Ok(Vec3::from_xyz(v.coords[0], v.coords[1], v.coords.get(2).copied().unwrap_or(0.0)))
        }
        _ => Err("TypeError".to_string()),
    }
}

fn vertex_of(code: i32, v: Vec3) -> CompiledItem {
    CompiledItem::Vertex(DxfVertex::new(code, vec![v.x, v.y, v.z]))
}

/// `transform_xdata_tags`.
pub fn transform_xdata_tags(tags: &[CompiledItem], m: &Matrix44) -> Res<Vec<CompiledItem>> {
    let mut out = Vec::new();
    for item in tags {
        match code_of(item) {
            1011 => {
                let v = vec3_of(item)?;
                let r = m.transform(v.x, v.y, v.z);
                out.push(vertex_of(1011, Vec3::from_xyz(r[0], r[1], r[2])));
            }
            1012 => {
                let v = vec3_of(item)?;
                let r = m.transform_direction(v.x, v.y, v.z);
                out.push(vertex_of(1012, Vec3::from_xyz(r[0], r[1], r[2])));
            }
            1013 => {
                let v = vec3_of(item)?;
                let length = v.magnitude();
                if length > 1e-12 {
                    let r = m.transform_direction(v.x, v.y, v.z);
                    out.push(vertex_of(1013, Vec3::from_xyz(r[0], r[1], r[2]).normalize(length)));
                } else {
                    out.push(item.clone());
                }
            }
            1041 | 1042 => {
                let x = match item {
                    CompiledItem::Tag(DxfTag { value: TagValue::Float(f), .. }) => *f,
                    CompiledItem::Tag(DxfTag { value: TagValue::Int(i), .. }) => *i as f64,
                    _ => return Err("TypeError".to_string()),
                };
                let r = m.transform_direction(x, 0.0, 0.0);
                out.push(tag(code_of(item), TagValue::Float(Vec3::from_xyz(r[0], r[1], r[2]).magnitude())));
            }
            _ => out.push(item.clone()),
        }
    }
    Ok(out)
}

#[derive(Clone, Default)]
pub struct XData {
    pub data: Vec<(String, Vec<CompiledItem>)>,
}

impl XData {
    pub fn from_groups(groups: &[Vec<CompiledItem>], safe: bool) -> Res<Self> {
        let mut x = Self::default();
        for group in groups {
            let tags: Vec<CompiledItem> = if safe {
                group.iter().filter(|t| is_valid_xdata_code(code_of(t))).cloned().collect()
            } else {
                group.clone()
            };
            x.put(tags)?;
        }
        Ok(x)
    }

    fn put(&mut self, tags: Vec<CompiledItem>) -> Res<()> {
        let Some(first) = tags.first() else { return Ok(()) };
        let appid = match first {
            CompiledItem::Tag(t) => t.value.as_dxf_string(),
            _ => return Err(TYPE_ERR.to_string()),
        };
        if !tags.iter().all(|t| is_valid_xdata_code(code_of(t))) {
            return Err(VALUE_ERR.to_string());
        }
        match self.data.iter_mut().find(|(k, _)| *k == appid) {
            Some(slot) => slot.1 = tags,
            None => self.data.push((appid, tags)),
        }
        Ok(())
    }

    pub fn contains(&self, appid: &str) -> bool {
        self.data.iter().any(|(k, _)| k == appid)
    }

    pub fn add(&mut self, appid: &str, tags: Vec<CompiledItem>) -> Res<()> {
        let mut data = tags;
        if data.first() != Some(&marker(appid)) {
            data.insert(0, marker(appid));
        }
        self.put(data)
    }

    pub fn get(&self, appid: &str) -> Res<&Vec<CompiledItem>> {
        self.data.iter().find(|(k, _)| k == appid).map(|(_, g)| g).ok_or_else(|| VALUE_ERR.to_string())
    }

    fn get_mut(&mut self, appid: &str) -> Res<&mut Vec<CompiledItem>> {
        self.data.iter_mut().find(|(k, _)| k == appid).map(|(_, g)| g).ok_or_else(|| VALUE_ERR.to_string())
    }

    pub fn discard(&mut self, appid: &str) {
        self.data.retain(|(k, _)| k != appid);
    }

    pub fn has_xlist(&self, appid: &str, name: &str) -> Res<bool> {
        match self.get_xlist(appid, name) {
            Ok(_) => Ok(true),
            Err(e) if e == VALUE_ERR => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub fn get_xlist(&self, appid: &str, name: &str) -> Res<Vec<CompiledItem>> {
        let group = self.get(appid)?;
        match named_list_range(name, group)? {
            Some((s, e)) => Ok(group[s..e].to_vec()),
            None => Err(VALUE_ERR.to_string()),
        }
    }

    pub fn set_xlist(&mut self, appid: &str, name: &str, tags: Vec<CompiledItem>) -> Res<()> {
        if !self.contains(appid) {
            let mut data = vec![marker(appid)];
            data.extend(xdata_list(name, tags));
            return self.add(appid, data);
        }
        self.replace_xlist(appid, name, tags)
    }

    pub fn discard_xlist(&mut self, appid: &str, name: &str) -> Res<()> {
        let Ok(group) = self.get_mut(appid) else { return Ok(()) };
        let Some((s, e)) = named_list_range(name, group)? else { return Ok(()) };
        group.drain(s..e);
        let data = group.clone();
        self.add(appid, data)
    }

    /// The stored tags are mutated in place before `add` validates, like the oracle.
    pub fn replace_xlist(&mut self, appid: &str, name: &str, tags: Vec<CompiledItem>) -> Res<()> {
        let group = self.get_mut(appid)?;
        if let Some((s, e)) = named_list_range(name, group)? {
            group.drain(s..e);
        }
        group.extend(xdata_list(name, tags));
        let data = group.clone();
        self.add(appid, data)
    }

    pub fn transform(&mut self, m: &Matrix44) -> Res<()> {
        let mut out = Vec::new();
        for (k, g) in &self.data {
            out.push((k.clone(), transform_xdata_tags(g, m)?));
        }
        self.data = out;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum UVal {
    Str(String),
    Int(i64),
    Float(f64),
    Vec3([f64; 3]),
    Bool(bool),
    Null,
    Other(Value),
}

impl UVal {
    pub fn from_json(v: &Value) -> Self {
        match v {
            Value::String(s) => Self::Str(s.clone()),
            Value::Bool(b) => Self::Bool(*b),
            Value::Null => Self::Null,
            Value::Number(n) => match n.as_i64() {
                Some(i) => Self::Int(i),
                None => Self::Float(n.as_f64().unwrap_or(f64::NAN)),
            },
            Value::Object(o) => match o.get("v").and_then(Value::as_array) {
                Some(a) if a.len() == 3 => {
                    let c: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
                    Self::Vec3([c[0], c[1], c[2]])
                }
                _ => Self::Other(v.clone()),
            },
            _ => Self::Other(v.clone()),
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Self::Str(s) => json!(s),
            Self::Int(i) => json!(i),
            Self::Float(f) => json!(f),
            Self::Vec3(v) => json!({"v": v}),
            Self::Bool(b) => json!(b),
            Self::Null => Value::Null,
            Self::Other(v) => v.clone(),
        }
    }
}

#[derive(Clone)]
pub struct UList {
    pub appid: String,
    pub name: String,
    pub data: Vec<UVal>,
}

impl UList {
    pub fn load(xdata: &XData, name: &str, appid: &str) -> Res<Self> {
        let tags = match xdata.get_xlist(appid, name) {
            Ok(t) => t,
            Err(e) if e == VALUE_ERR => Vec::new(),
            Err(e) => return Err(e),
        };
        let mut data = Vec::new();
        if tags.len() >= 3 {
            for item in &tags[2..tags.len() - 1] {
                data.push(Self::parse(item)?);
            }
        }
        Ok(Self { appid: appid.to_string(), name: name.to_string(), data })
    }

    fn parse(item: &CompiledItem) -> Res<UVal> {
        let code = code_of(item);
        match (code, item) {
            (1000, CompiledItem::Tag(t)) => Ok(UVal::Str(t.value.as_dxf_string())),
            (1010, CompiledItem::Vertex(_)) => {
                let v = vec3_of(item)?;
                Ok(UVal::Vec3([v.x, v.y, v.z]))
            }
            (1040, CompiledItem::Tag(t)) => match &t.value {
                TagValue::Float(f) => Ok(UVal::Float(*f)),
                TagValue::Int(i) => Ok(UVal::Float(*i as f64)),
                TagValue::Str(s) => dxf_codec::pynum::py_float_parse(s).map(UVal::Float).ok_or("ValueError".to_string()),
            },
            (1071, CompiledItem::Tag(t)) => match &t.value {
                TagValue::Int(i) => Ok(UVal::Int(*i)),
                TagValue::Float(f) => Ok(UVal::Int(*f as i64)),
                TagValue::Str(s) => dxf_codec::pynum::py_int_parse(s).map(UVal::Int).ok_or("ValueError".to_string()),
            },
            _ => Err(VALUE_ERR.to_string()),
        }
    }

    pub fn commit(&self, xdata: &mut XData) -> Res<()> {
        let mut data = Vec::new();
        for value in &self.data {
            match value {
                UVal::Str(s) => {
                    if s.chars().count() > MAX_STR {
                        return Err(VALUE_ERR.to_string());
                    }
                    if s.contains('\n') || s.contains('\r') {
                        return Err(VALUE_ERR.to_string());
                    }
                    data.push(tag(1000, TagValue::Str(s.clone())));
                }
                UVal::Vec3(v) => data.push(CompiledItem::Vertex(DxfVertex::new(1010, v.to_vec()))),
                UVal::Float(f) => data.push(tag(1040, TagValue::Float(*f))),
                UVal::Int(i) => data.push(tag(1071, TagValue::Int(*i))),
                _ => return Err(TYPE_ERR.to_string()),
            }
        }
        xdata.set_xlist(&self.appid, &self.name, data)
    }
}

#[derive(Clone)]
pub struct UDict {
    pub list: UList,
    pub map: Vec<(UVal, UVal)>,
}

impl UDict {
    pub fn load(xdata: &XData, name: &str, appid: &str) -> Res<Self> {
        let list = UList::load(xdata, name, appid)?;
        let mut map: Vec<(UVal, UVal)> = Vec::new();
        for pair in list.data.chunks_exact(2) {
            match map.iter_mut().find(|(k, _)| *k == pair[0]) {
                Some(slot) => slot.1 = pair[1].clone(),
                None => map.push((pair[0].clone(), pair[1].clone())),
            }
        }
        Ok(Self { list, map })
    }

    pub fn set(&mut self, key: UVal, value: UVal) -> Res<()> {
        if !matches!(key, UVal::Str(_)) {
            return Err(TYPE_ERR.to_string());
        }
        match self.map.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.map.push((key, value)),
        }
        Ok(())
    }

    pub fn commit(&mut self, xdata: &mut XData) -> Res<()> {
        self.list.data.clear();
        for (k, v) in &self.map {
            self.list.data.push(k.clone());
            self.list.data.push(v.clone());
        }
        self.list.commit(xdata)
    }
}

/// `RoundtripXRecord.find_section`: `(-1, -1)` when absent.
pub fn find_section(tags: &[CompiledItem], key: &str) -> (i64, i64) {
    let mut start: i64 = -1;
    for (index, item) in tags.iter().enumerate() {
        if code_of(item) != 102 {
            continue;
        }
        if str_of_item(item) == Some(key) {
            start = index as i64;
        } else if start != -1 {
            return (start, index as i64);
        }
    }
    if start != -1 {
        return (start, tags.len() as i64);
    }
    (-1, -1)
}

#[derive(Default)]
struct State {
    xdata: HashMap<String, XData>,
    lists: HashMap<String, (String, UList)>,
    dicts: HashMap<String, (String, UDict)>,
    rt: HashMap<String, Vec<CompiledItem>>,
    entities: HashMap<String, Option<XData>>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn opt_s<'a>(step: &'a Value, key: &str, default: &'a str) -> &'a str {
    step.get(key).and_then(Value::as_str).unwrap_or(default)
}

fn split_text(text: &str) -> Res<XTags> {
    let items = compile_text(text).map_err(|e| e.to_string())?;
    XTags::split(items).map_err(|e| e.to_string())
}

fn matrix(spec: &Value) -> Res<Matrix44> {
    let args: Vec<f64> = spec["args"].as_array().ok_or("TypeError")?.iter().filter_map(Value::as_f64).collect();
    gfx_api::transform_matrix(s(spec, "op"), &args)
}

fn pyindex(index: i64, len: usize) -> Res<usize> {
    let i = if index < 0 { index + len as i64 } else { index };
    if i < 0 || i >= len as i64 {
        return Err("IndexError".to_string());
    }
    Ok(i as usize)
}

fn slice_bounds(slice: &Value, len: usize) -> (usize, usize) {
    let clamp = |v: &Value, default: i64| -> usize {
        let mut i = v.as_i64().unwrap_or(default);
        if i < 0 {
            i += len as i64;
        }
        i.clamp(0, len as i64) as usize
    };
    (clamp(&slice[0], 0), clamp(&slice[1], len as i64))
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    let x = opt_s(step, "x", "x").to_string();
    if op.starts_with("x_") && !matches!(op, "x_new" | "x_tags_transform" | "x_find_encoded") && !st.xdata.contains_key(&x) {
        return Err("KeyError".to_string());
    }
    match op {
        "x_new" => {
            let xd = match step.get("text").and_then(Value::as_str) {
                Some(text) => {
                    let xt = split_text(text)?;
                    XData::from_groups(&xt.xdata, step.get("safe").and_then(Value::as_bool).unwrap_or(false))?
                }
                None => XData::default(),
            };
            st.xdata.insert(x, xd);
            Ok(Value::Null)
        }
        "x_clone" => {
            let c = st.xdata[&x].clone();
            st.xdata.insert(s(step, "into").to_string(), c);
            Ok(Value::Null)
        }
        "x_len" => Ok(json!(st.xdata[&x].data.len())),
        "x_has" => Ok(json!(st.xdata[&x].contains(s(step, "appid")))),
        "x_add" => {
            let items = items_from_pairs(&step["tags"])?;
            st.xdata.get_mut(&x).unwrap().add(s(step, "appid"), items).map(|_| Value::Null)
        }
        "x_get" => st.xdata[&x].get(s(step, "appid")).map(|g| freeze(g)),
        "x_discard" => {
            st.xdata.get_mut(&x).unwrap().discard(s(step, "appid"));
            Ok(Value::Null)
        }
        "x_export" => Ok(Value::Array(st.xdata[&x].data.iter().map(|(_, g)| freeze(g)).collect())),
        "x_has_xlist" => st.xdata[&x].has_xlist(s(step, "appid"), s(step, "name")).map(|b| json!(b)),
        "x_get_xlist" => st.xdata[&x].get_xlist(s(step, "appid"), s(step, "name")).map(|g| freeze(&g)),
        "x_set_xlist" | "x_replace_xlist" => {
            let items = items_from_pairs(&step["tags"])?;
            let xd = st.xdata.get_mut(&x).unwrap();
            let (appid, name) = (s(step, "appid"), s(step, "name"));
            if op == "x_set_xlist" { xd.set_xlist(appid, name, items) } else { xd.replace_xlist(appid, name, items) }
                .map(|_| Value::Null)
        }
        "x_discard_xlist" => st.xdata.get_mut(&x).unwrap().discard_xlist(s(step, "appid"), s(step, "name")).map(|_| Value::Null),
        "x_transform" => {
            let m = matrix(&step["m"])?;
            st.xdata.get_mut(&x).unwrap().transform(&m).map(|_| Value::Null)
        }
        "x_tags_transform" => {
            let tags = raw_items_from_pairs(&step["tags"])?;
            transform_xdata_tags(&tags, &matrix(&step["m"])?).map(|t| freeze(&t))
        }
        "x_find_encoded" => {
            let items = compile_text(s(step, "text")).map_err(|e| e.to_string())?;
            find_encoded_range(s(step, "name"), &items).map(|(a, b)| json!([a, b]))
        }
        "l_new" => {
            let l = s(step, "l").to_string();
            let xname = step.get("x").and_then(Value::as_str).map(String::from).unwrap_or_else(|| "x".to_string());
            st.xdata.entry(xname.clone()).or_default();
            let list = UList::load(&st.xdata[&xname], opt_s(step, "name", "DefaultList"), opt_s(step, "appid", "EZDXF"))?;
            st.lists.insert(l, (xname, list));
            Ok(Value::Null)
        }
        "l_len" | "l_get" | "l_set" | "l_insert" | "l_del" | "l_append" | "l_extend" | "l_clear" | "l_commit"
        | "l_ctx_extend" | "l_all" => {
            let (xname, list) = st.lists.get_mut(s(step, "l")).expect("list");
            run_list_op(op, step, list, st.xdata.get_mut(xname).unwrap())
        }
        "d_new" => {
            let d = s(step, "d").to_string();
            let xname = step.get("x").and_then(Value::as_str).map(String::from).unwrap_or_else(|| "x".to_string());
            st.xdata.entry(xname.clone()).or_default();
            let dict = UDict::load(&st.xdata[&xname], opt_s(step, "name", "DefaultDict"), opt_s(step, "appid", "EZDXF"))?;
            st.dicts.insert(d, (xname, dict));
            Ok(Value::Null)
        }
        "d_len" | "d_get" | "d_set" | "d_del" | "d_discard" | "d_clear" | "d_commit" | "d_has" | "d_keys"
        | "d_values" | "d_ctx_set" | "d_update" => {
            let (xname, dict) = st.dicts.get_mut(s(step, "d")).expect("dict");
            run_dict_op(op, step, dict, st.xdata.get_mut(xname).unwrap())
        }
        "e_new" => {
            let xd = match step.get("text").and_then(Value::as_str) {
                Some(text) => Some(XData::from_groups(&split_text(text)?.xdata, false)?),
                None => None,
            };
            st.entities.insert(s(step, "e").to_string(), xd);
            Ok(Value::Null)
        }
        "e_has_xdata" => Ok(json!(st.entities[s(step, "e")].is_some())),
        "e_get" => {
            let xd = st.entities[s(step, "e")].as_ref().ok_or("AttributeError")?;
            xd.get(s(step, "appid")).map(|g| freeze(g))
        }
        "e_ctx_list" | "e_ctx_dict" => {
            let slot = st.entities.get_mut(s(step, "e")).expect("entity");
            let xd = slot.get_or_insert_with(XData::default);
            let (appid, name_default) = (opt_s(step, "appid", "EZDXF"), if op == "e_ctx_list" { "DefaultList" } else { "DefaultDict" });
            let name = opt_s(step, "name", name_default);
            let fail = step.get("fail").and_then(Value::as_bool).unwrap_or(false);
            if op == "e_ctx_list" {
                let mut list = UList::load(xd, name, appid)?;
                list.data.extend(step["values"].as_array().expect("values").iter().map(UVal::from_json));
                if fail {
                    return Err("RuntimeError".to_string());
                }
                list.commit(xd).map(|_| Value::Null)
            } else {
                let mut dict = UDict::load(xd, name, appid)?;
                for pair in step["items"].as_array().expect("items") {
                    dict.set(UVal::from_json(&pair[0]), UVal::from_json(&pair[1]))?;
                }
                if fail {
                    return Err("RuntimeError".to_string());
                }
                dict.commit(xd).map(|_| Value::Null)
            }
        }
        "r_new" => {
            let items = match step.get("text").and_then(Value::as_str) {
                Some(t) => compile_text(t).map_err(|e| e.to_string())?,
                None => Vec::new(),
            };
            st.rt.insert(s(step, "r").to_string(), items);
            Ok(Value::Null)
        }
        "r_has" => {
            let key = s(step, "key");
            Ok(json!(st.rt[s(step, "r")].iter().any(|i| code_of(i) == 102 && str_of_item(i) == Some(key))))
        }
        "r_set" => {
            let new = items_from_json(&step["tags"]).map_err(|e| e.to_string())?;
            let key = s(step, "key");
            let tags = st.rt.get_mut(s(step, "r")).unwrap();
            let (start, end) = find_section(tags, key);
            if start == -1 {
                tags.push(tag(102, TagValue::Str(key.to_string())));
                tags.extend(new);
            } else {
                tags.splice(start as usize + 1..end as usize, new);
            }
            Ok(Value::Null)
        }
        "r_get" => {
            let tags = &st.rt[s(step, "r")];
            let (start, end) = find_section(tags, s(step, "key"));
            Ok(if start == -1 { json!([]) } else { freeze(&tags[start as usize + 1..end as usize]) })
        }
        "r_discard" => {
            let key = s(step, "key");
            let tags = st.rt.get_mut(s(step, "r")).unwrap();
            let (start, end) = find_section(tags, key);
            if start != -1 {
                tags.drain(start as usize..end as usize);
            }
            Ok(Value::Null)
        }
        "r_tags" => Ok(freeze(&st.rt[s(step, "r")])),
        "r_find" => {
            let items = compile_text(s(step, "text")).map_err(|e| e.to_string())?;
            let (a, b) = find_section(&items, s(step, "key"));
            Ok(json!([a, b]))
        }
        _ => Err(format!("unknown xdata op: {op}")),
    }
}

fn run_list_op(op: &str, step: &Value, list: &mut UList, xdata: &mut XData) -> Res<Value> {
    match op {
        "l_len" => Ok(json!(list.data.len())),
        "l_all" => Ok(Value::Array(list.data.iter().map(UVal::to_json).collect())),
        "l_get" => {
            if let Some(slice) = step.get("slice") {
                let (a, b) = slice_bounds(slice, list.data.len());
                let part = if a < b { &list.data[a..b] } else { &[] };
                return Ok(Value::Array(part.iter().map(UVal::to_json).collect()));
            }
            let i = pyindex(step["index"].as_i64().ok_or("TypeError")?, list.data.len())?;
            Ok(list.data[i].to_json())
        }
        "l_set" => {
            let i = pyindex(step["index"].as_i64().ok_or("TypeError")?, list.data.len())?;
            list.data[i] = UVal::from_json(&step["value"]);
            Ok(Value::Null)
        }
        "l_insert" => {
            let len = list.data.len() as i64;
            let mut i = step["index"].as_i64().ok_or("TypeError")?;
            if i < 0 {
                i += len;
            }
            list.data.insert(i.clamp(0, len) as usize, UVal::from_json(&step["value"]));
            Ok(Value::Null)
        }
        "l_del" => {
            let i = pyindex(step["index"].as_i64().ok_or("TypeError")?, list.data.len())?;
            list.data.remove(i);
            Ok(Value::Null)
        }
        "l_append" => {
            list.data.push(UVal::from_json(&step["value"]));
            Ok(Value::Null)
        }
        "l_extend" | "l_ctx_extend" => {
            list.data.extend(step["values"].as_array().expect("values").iter().map(UVal::from_json));
            if op == "l_ctx_extend" {
                list.commit(xdata)?;
            }
            Ok(Value::Null)
        }
        "l_clear" => {
            list.data.clear();
            Ok(Value::Null)
        }
        _ => list.commit(xdata).map(|_| Value::Null),
    }
}

fn run_dict_op(op: &str, step: &Value, dict: &mut UDict, xdata: &mut XData) -> Res<Value> {
    let key = || UVal::from_json(&step["key"]);
    match op {
        "d_len" => Ok(json!(dict.map.len())),
        "d_has" => Ok(json!(dict.map.iter().any(|(k, _)| *k == key()))),
        "d_get" => {
            let k = key();
            dict.map.iter().find(|(kk, _)| *kk == k).map(|(_, v)| v.to_json()).ok_or("KeyError".to_string())
        }
        "d_set" => dict.set(key(), UVal::from_json(&step["value"])).map(|_| Value::Null),
        "d_del" => {
            let k = key();
            let pos = dict.map.iter().position(|(kk, _)| *kk == k).ok_or("KeyError")?;
            dict.map.remove(pos);
            Ok(Value::Null)
        }
        "d_discard" => {
            let k = key();
            dict.map.retain(|(kk, _)| *kk != k);
            Ok(Value::Null)
        }
        "d_clear" => {
            dict.map.clear();
            Ok(Value::Null)
        }
        "d_keys" => Ok(Value::Array(dict.map.iter().map(|(k, _)| k.to_json()).collect())),
        "d_values" => Ok(Value::Array(dict.map.iter().map(|(_, v)| v.to_json()).collect())),
        "d_ctx_set" | "d_update" => {
            for pair in step["items"].as_array().expect("items") {
                dict.set(UVal::from_json(&pair[0]), UVal::from_json(&pair[1]))?;
            }
            if op == "d_ctx_set" {
                dict.commit(xdata)?;
            }
            Ok(Value::Null)
        }
        _ => dict.commit(xdata).map(|_| Value::Null),
    }
}

/// Replays one `{"steps": [...]}` case; every step yields `{"ok": v}` or `{"error": name}`.
pub fn run_session(case: &Value) -> Value {
    let mut st = State::default();
    Value::Array(
        case["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .map(|step| match run_step(&mut st, step) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            })
            .collect(),
    )
}
