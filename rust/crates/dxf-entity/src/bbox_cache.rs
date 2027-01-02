//! `ezdxf.bbox.Cache` with the cache-aware `extents` / `multi_flat` /
//! `multi_recursive` pipeline. Entities carry an optional handle and a unique id
//! (the Python `entity.uuid`); virtual entities created by INSERT decomposition
//! get a fresh id each time, exactly like the virtual entities in Python.

use crate::extents::{
    box_json, boxes_json, make_primitive, parse_blocks, parse_ent, prim_bbox, prim_is_empty, recursive_decompose, union,
    Blocks, Ent,
};
use dxf_math::bbox::BBox;
use serde_json::{json, Value};
use std::collections::HashMap;

type R<T> = Result<T, String>;

const HATCH: &str = "HATCH";
const NO_HANDLE: &str = "0";

pub struct Keyed {
    pub ent: Ent,
    pub dxftype: String,
    pub handle: Option<String>,
    pub uuid: u64,
}

#[derive(Default)]
pub struct Cache {
    boxes: HashMap<String, BBox>,
    use_uuid: bool,
    pub hits: u64,
    pub misses: u64,
}

impl Cache {
    pub fn new(uuid: bool) -> Cache {
        Cache { use_uuid: uuid, ..Default::default() }
    }

    pub fn has_data(&self) -> bool {
        !self.boxes.is_empty()
    }

    fn key(&self, e: &Keyed) -> Option<String> {
        if e.dxftype == HATCH {
            return None;
        }
        match e.handle.as_deref() {
            None | Some(NO_HANDLE) => self.use_uuid.then(|| format!("uuid:{}", e.uuid)),
            Some(h) => Some(format!("handle:{h}")),
        }
    }

    pub fn get(&mut self, e: &Keyed) -> Option<BBox> {
        let found = self.key(e).and_then(|k| self.boxes.get(&k).copied());
        if found.is_some() {
            self.hits += 1;
        } else {
            self.misses += 1;
        }
        found
    }

    pub fn store(&mut self, e: &Keyed, b: BBox) {
        if let Some(k) = self.key(e) {
            self.boxes.insert(k, b);
        }
    }

    pub fn invalidate(&mut self, entities: &[&Keyed]) {
        for e in entities {
            if let Some(k) = self.key(e) {
                self.boxes.remove(&k);
            }
        }
    }
}

pub struct Ids(u64);

impl Ids {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

fn dxftype_of(e: &Ent) -> String {
    match e {
        Ent::Line { .. } => "LINE".into(),
        Ent::Point { .. } => "POINT".into(),
        Ent::Circle { .. } => "CIRCLE".into(),
        Ent::Arc { .. } => "ARC".into(),
        Ent::Ellipse { .. } => "ELLIPSE".into(),
        Ent::Lw { .. } => "LWPOLYLINE".into(),
        Ent::Poly { .. } => "POLYLINE".into(),
        Ent::Spline { .. } => "SPLINE".into(),
        Ent::Solid { ty, .. } => ty.clone(),
        Ent::Face { .. } => "3DFACE".into(),
        Ent::Insert(_) => "INSERT".into(),
        Ent::Other(t) => t.clone(),
    }
}

/// `disassemble.recursive_decompose`: top level non-INSERT entities keep their
/// identity, everything created from an INSERT is a new virtual entity.
pub fn decompose(ents: Vec<Keyed>, blocks: &Blocks, ids: &mut Ids) -> R<Vec<Keyed>> {
    let mut out = Vec::new();
    for k in ents {
        if !matches!(k.ent, Ent::Insert(_)) {
            out.push(k);
            continue;
        }
        for e in recursive_decompose(vec![k.ent], blocks)? {
            out.push(Keyed { dxftype: dxftype_of(&e), ent: e, handle: None, uuid: ids.next() });
        }
    }
    Ok(out)
}

fn stop_to_runtime(x: String) -> String {
    if x == "StopIteration" {
        "RuntimeError".to_string()
    } else {
        x
    }
}

fn multi_recursive(ents: Vec<Keyed>, blocks: &Blocks, cache: &mut Option<Cache>, ids: &mut Ids) -> R<Vec<BBox>> {
    let mut out = Vec::new();
    for k in decompose(ents, blocks, ids)? {
        if k.dxftype == HATCH {
            // HatchPrimitive is never empty; a HATCH without boundary paths has no box
            if let Some(c) = cache {
                c.get(&k);
            }
            continue;
        }
        let p = make_primitive(&k.ent).map_err(stop_to_runtime)?;
        if prim_is_empty(&p) {
            continue;
        }
        let b = match cache {
            Some(c) => match c.get(&k) {
                Some(b) => b,
                None => {
                    let b = prim_bbox(&p, false)?;
                    if b.has_data() {
                        c.store(&k, b);
                    }
                    b
                }
            },
            None => prim_bbox(&p, false)?,
        };
        if b.has_data() {
            out.push(b);
        }
    }
    Ok(out)
}

fn multi_flat(ents: &[Keyed], blocks: &Blocks, cache: &mut Option<Cache>, ids: &mut Ids) -> R<Vec<BBox>> {
    let mut out = Vec::new();
    for k in ents {
        let mut b = cache.as_mut().and_then(|c| c.get(k));
        if b.is_none() {
            let single = Keyed { ent: k.ent.clone(), dxftype: k.dxftype.clone(), handle: k.handle.clone(), uuid: k.uuid };
            let nb = union(&multi_recursive(vec![single], blocks, cache, ids)?)?;
            if let Some(c) = cache {
                c.store(k, nb);
            }
            b = Some(nb);
        }
        let b = b.unwrap();
        if b.has_data() {
            out.push(b);
        }
    }
    Ok(out)
}

fn run_inner(case: &Value) -> R<Value> {
    let blocks = parse_blocks(case)?;
    let mut ids = Ids(0);
    let specs = case.get("entities").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut ents: Vec<Keyed> = Vec::new();
    for s in &specs {
        let ent = parse_ent(s)?;
        ents.push(Keyed {
            dxftype: dxftype_of(&ent),
            ent,
            handle: s.get("handle").and_then(Value::as_str).map(str::to_string),
            uuid: ids.next(),
        });
    }
    if case.get("flatten").and_then(Value::as_bool).unwrap_or(false) {
        ents = decompose(ents, &blocks, &mut ids)?;
    }
    let mut cache = case
        .get("use_cache")
        .and_then(Value::as_bool)
        .unwrap_or(true)
        .then(|| Cache::new(case.get("uuid").and_then(Value::as_bool).unwrap_or(false)));
    let mut last = Value::Null;
    for o in case.get("ops").and_then(Value::as_array).cloned().unwrap_or_default() {
        match o.get("op").and_then(Value::as_str).unwrap_or("") {
            "invalidate" => {
                let idx: Vec<usize> = o
                    .get("indices")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|i| i.as_u64().map(|i| i as usize)).collect())
                    .unwrap_or_default();
                let picked = idx.iter().map(|i| ents.get(*i).ok_or("IndexError".to_string())).collect::<R<Vec<_>>>()?;
                cache.as_mut().ok_or("AttributeError")?.invalidate(&picked);
            }
            "extents" => last = box_json(&union(&multi_flat(&ents, &blocks, &mut cache, &mut ids)?)?),
            "multi_flat" => last = boxes_json(&multi_flat(&ents, &blocks, &mut cache, &mut ids)?),
            _ => {
                let all: Vec<Keyed> = ents
                    .iter()
                    .map(|k| Keyed { ent: k.ent.clone(), dxftype: k.dxftype.clone(), handle: k.handle.clone(), uuid: k.uuid })
                    .collect();
                last = boxes_json(&multi_recursive(all, &blocks, &mut cache, &mut ids)?)
            }
        }
    }
    Ok(json!({
        "hits": cache.as_ref().map(|c| c.hits),
        "misses": cache.as_ref().map(|c| c.misses),
        "has_data": cache.as_ref().map(|c| c.has_data()),
        "last": last,
    }))
}

pub fn run(c: &Value) -> Value {
    let id = c.get("id").cloned().unwrap_or(Value::Null);
    let value = match run_inner(c) {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    };
    json!({"id": id, "value": value})
}
