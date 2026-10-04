//! Document level IMAGE / WIPEOUT / UNDERLAY behaviour: `add_image`,
//! `add_wipeout`, `add_underlay`, the IMAGEDEF / IMAGEDEF_REACTOR / RASTERVARIABLES /
//! WIPEOUTVARIABLES / underlay definition objects, the reactor links and the
//! `post_load_hook` of IMAGE.

use crate::drawing::Drawing;
use crate::entities::{bind, create_db_entry, new_gfx};
use crate::entitydb::{ns_err, EntityDb, Extra, Id, Kind, Obj, Record, Res};
use crate::layout_core;
use crate::objects::{dict_add, dict_entries, new_object};
use crate::pyval::PyErr;
use dxf_entity::attr::Schema;
use dxf_entity::entity::Entity;
use dxf_entity::ns::Namespace;
use dxf_math::vec3::Vec3;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const RAW: &str = include_str!("../data/image_doc_defs.json");
const DXF2000: &str = "AC1015";
const USE_CLIPPING_BOUNDARY: i64 = 4;
const UNDERLAY_CLIPPING: i64 = 1;
const IMAGE_DEF_HANDLE: &str = "image_def_handle";
const IMAGE_REACTOR_HANDLE: &str = "image_def_reactor_handle";
const UNDERLAY_DEF_HANDLE: &str = "underlay_def_handle";
const RASTER_UNITS: [(&str, i64); 9] = [("none", 0), ("mm", 1), ("cm", 2), ("m", 3), ("km", 4), ("in", 5), ("ft", 6), ("yd", 7), ("mi", 8)];

fn zero_division() -> PyErr {
    PyErr::Named("ZeroDivisionError")
}

fn version_error() -> PyErr {
    PyErr::Named("DXFVersionError")
}

fn schemas() -> &'static HashMap<String, Schema> {
    static CELL: OnceLock<HashMap<String, Schema>> = OnceLock::new();
    CELL.get_or_init(|| {
        let v: Value = serde_json::from_str(RAW).expect("image_doc_defs.json");
        v.as_object()
            .expect("defs")
            .iter()
            .map(|(k, s)| (k.clone(), Schema::from_json(s).expect("schema")))
            .collect()
    })
}

/// A flat OBJECTS entry of a type missing from `object_defs.json`.
pub(crate) fn new_local(doc: &mut Drawing, dxftype: &str, attribs: &[(&str, Value)]) -> Res<Id> {
    let schema = schemas().get(dxftype).ok_or(PyErr::Unsupported)?;
    let mut ns = Namespace::new(schema.clone());
    for (key, value) in attribs {
        ns.set(key, value.clone()).map_err(ns_err)?;
    }
    let entity = Entity { dxftype: dxftype.to_string(), ns, appdata: Vec::new(), xdata: Vec::new(), reactors: HashSet::new(), alive: true };
    let db = &mut doc.tables.db;
    let id = db.push(Record { kind: Kind::Object, entity, pattern: None, xdict: None, base: Vec::new(), extra: Default::default() });
    db.add(id)?;
    doc.objects.add_object(id);
    Ok(id)
}

fn dict_get(db: &mut EntityDb, dict: Id, key: &str) -> Res<Option<Id>> {
    let handle = dict_entries(db, dict)?.iter().find(|(k, _)| k == key).map(|(_, h)| h.clone());
    Ok(handle.and_then(|h| db.get(&h)))
}

fn dict_has(db: &mut EntityDb, dict: Id, key: &str) -> Res<bool> {
    Ok(dict_entries(db, dict)?.iter().any(|(k, _)| k == key))
}

fn handle(db: &EntityDb, id: Id) -> Res<String> {
    db.handle_of(id)?.ok_or(PyErr::Unsupported)
}

fn add_reactor(db: &mut EntityDb, id: Id, reactor: &str) -> Res<()> {
    db.alive_mut(id)?.entity.reactors.insert(reactor.to_string());
    Ok(())
}

fn discard_reactor(db: &mut EntityDb, id: Id, reactor: &str) {
    if db.records[id].entity.alive {
        db.records[id].entity.reactors.remove(reactor);
    }
}

/// The entity behind a handle attribute (`db.get`, no alive filter).
fn linked(db: &EntityDb, id: Id, key: &str) -> Option<Id> {
    let record = db.alive(id).ok()?;
    match record.entity.ns.get(key, Value::Null).ok()? {
        Value::String(h) => db.get(&h),
        _ => None,
    }
}

fn is_underlay(dxftype: &str) -> bool {
    matches!(dxftype, "PDFUNDERLAY" | "DWFUNDERLAY" | "DGNUNDERLAY")
}

fn float(value: &Value) -> Res<f64> {
    value.as_f64().ok_or(PyErr::TypeError)
}

fn vec3_json(v: &Value) -> Res<Value> {
    let items = v.as_array().ok_or(PyErr::TypeError)?;
    let at = |i: usize| items.get(i).map(float).transpose();
    let x = at(0)?.ok_or(PyErr::TypeError)?;
    let y = at(1)?.ok_or(PyErr::TypeError)?;
    Ok(json!([x, y, at(2)?.unwrap_or(0.0)]))
}

fn points(vertices: &[Value]) -> Res<Vec<[f64; 2]>> {
    vertices
        .iter()
        .map(|v| {
            let items = v.as_array().ok_or(PyErr::TypeError)?;
            match (items.first(), items.get(1)) {
                (Some(x), Some(y)) => Ok([float(x)?, float(y)?]),
                _ => Err(PyErr::Unsupported),
            }
        })
        .collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= (1e-9 * b.abs()).max(1e-9 * a.abs()).max(1e-12)
}

fn flags_of(ns: &Namespace) -> Res<i64> {
    ns.get("flags", json!(0)).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)
}

fn set_flag(db: &mut EntityDb, id: Id, flag: i64, state: bool) -> Res<()> {
    let flags = flags_of(&db.alive(id)?.entity.ns)?;
    let flags = if state { flags | flag } else { flags & !flag };
    db.set_ns(id, "flags", json!(flags))
}

/// `ImageBase.reset_boundary_path` on the namespace.
fn reset_ns(ns: &mut Namespace) -> Res<Vec<[f64; 2]>> {
    let size = ns.attr("image_size").map_err(ns_err)?;
    let coords = size.as_array().ok_or(PyErr::TypeError)?;
    let at = |i: usize| coords.get(i).and_then(Value::as_f64).ok_or(PyErr::Unsupported);
    let boundary = vec![[-0.5, -0.5], [at(0)? - 0.5, at(1)? - 0.5]];
    let flags = flags_of(ns)?;
    ns.set("flags", json!(flags & !USE_CLIPPING_BOUNDARY)).map_err(ns_err)?;
    ns.set("clipping", json!(0)).map_err(ns_err)?;
    ns.set("clipping_boundary_type", json!(1)).map_err(ns_err)?;
    ns.set("count_boundary_points", json!(2)).map_err(ns_err)?;
    Ok(boundary)
}

fn reset_image_boundary(db: &mut EntityDb, id: Id) -> Res<()> {
    let record = db.alive_mut(id)?;
    let boundary = reset_ns(&mut record.entity.ns)?;
    record.extra.boundary = boundary;
    Ok(())
}

fn set_image_boundary(db: &mut EntityDb, id: Id, vertices: Vec<[f64; 2]>) -> Res<()> {
    if vertices.is_empty() {
        return reset_image_boundary(db, id);
    }
    let mut path = vertices;
    let (first, last) = (path[0], path[path.len() - 1]);
    if path.len() > 2 && !(close(last[0], first[0]) && close(last[1], first[1])) {
        path.push(first);
    }
    let count = path.len();
    db.alive_mut(id)?.extra.boundary = path;
    set_flag(db, id, USE_CLIPPING_BOUNDARY, true)?;
    db.set_ns(id, "clipping", json!(1))?;
    db.set_ns(id, "clipping_boundary_type", json!(if count < 3 { 1 } else { 2 }))?;
    db.set_ns(id, "count_boundary_points", json!(count))
}

/// `set_boundary_path` of IMAGE, WIPEOUT and the underlays.
pub fn set_boundary_path(doc: &mut Drawing, id: Id, vertices: &[Value]) -> Res<()> {
    let db = &mut doc.tables.db;
    let dxftype = db.alive(id)?.entity.dxftype.clone();
    let path = points(vertices)?;
    if is_underlay(&dxftype) {
        if path.is_empty() {
            return reset_boundary_path(doc, id);
        }
        db.alive_mut(id)?.extra.boundary = path;
        return set_flag(db, id, UNDERLAY_CLIPPING, true);
    }
    match dxftype.as_str() {
        "IMAGE" | "WIPEOUT" => set_image_boundary(db, id, path),
        _ => Err(PyErr::Unsupported),
    }
}

pub fn reset_boundary_path(doc: &mut Drawing, id: Id) -> Res<()> {
    let db = &mut doc.tables.db;
    let dxftype = db.alive(id)?.entity.dxftype.clone();
    if is_underlay(&dxftype) {
        db.alive_mut(id)?.extra.boundary = Vec::new();
        return set_flag(db, id, UNDERLAY_CLIPPING, false);
    }
    match dxftype.as_str() {
        "IMAGE" | "WIPEOUT" => reset_image_boundary(db, id),
        _ => Err(PyErr::Unsupported),
    }
}

/// `Image.destroy` / `Underlay.destroy`: the links to the definition go first.
pub fn destroy_entity(db: &mut EntityDb, id: Id) {
    if !db.records[id].entity.alive {
        return;
    }
    let dxftype = db.records[id].entity.dxftype.clone();
    if dxftype == "IMAGE" {
        if let Some(reactor) = linked(db, id, IMAGE_REACTOR_HANDLE).filter(|&r| db.records[r].entity.alive) {
            if let (Some(def), Ok(Some(h))) = (linked(db, id, IMAGE_DEF_HANDLE).filter(|&d| db.records[d].entity.alive), db.handle_of(reactor)) {
                discard_reactor(db, def, &h);
            }
            db.destroy_tree(reactor);
        }
    } else if is_underlay(&dxftype) {
        if let (Some(def), Ok(Some(h))) = (linked(db, id, UNDERLAY_DEF_HANDLE), db.handle_of(id)) {
            discard_reactor(db, def, &h);
        }
    }
    db.destroy_tree(id);
}

/// `BaseLayout.delete_entity`.
pub fn delete_entity(doc: &mut Drawing, record: Id, id: Id) -> Res<()> {
    let db = &mut doc.tables.db;
    layout_core::unlink_entity(db, record, id)?;
    destroy_entity(db, id);
    Ok(())
}

fn create_reactor(doc: &mut Drawing, image: Id) -> Res<()> {
    let owner = handle(&doc.tables.db, image)?;
    let reactor = new_local(doc, "IMAGEDEF_REACTOR", &[("owner", json!(owner)), ("image_handle", json!(owner))])?;
    let db = &mut doc.tables.db;
    let reactor_handle = handle(db, reactor)?;
    db.set_ns(image, IMAGE_REACTOR_HANDLE, json!(reactor_handle))?;
    let def = linked(db, image, IMAGE_DEF_HANDLE).ok_or(PyErr::AttributeError)?;
    add_reactor(db, def, &reactor_handle)
}

/// `post_bind_hook` of a freshly bound IMAGE or underlay.
fn post_bind(doc: &mut Drawing, id: Id) -> Res<()> {
    let db = &mut doc.tables.db;
    let dxftype = db.alive(id)?.entity.dxftype.clone();
    if dxftype == "IMAGE" {
        if linked(db, id, IMAGE_REACTOR_HANDLE).is_some() {
            return Ok(());
        }
        return create_reactor(doc, id);
    }
    if is_underlay(&dxftype) {
        if let Some(def) = linked(db, id, UNDERLAY_DEF_HANDLE) {
            let h = handle(db, id)?;
            add_reactor(db, def, &h)?;
        }
    }
    Ok(())
}

/// `BaseLayout.add_entity`: an entity without handle is bound first.
pub fn add_entity(doc: &mut Drawing, record: Id, id: Id) -> Res<()> {
    let bound = doc.tables.db.handle_of(id)?.is_some();
    layout_core::add_entity(&mut doc.tables.db, record, id)?;
    if bound {
        return Ok(());
    }
    post_bind(doc, id)
}

/// `DXFEntity.copy`: an IMAGE copy has its own IMAGEDEF_REACTOR.
pub fn copy_entity(doc: &mut Drawing, id: Id) -> Res<Id> {
    let db = &mut doc.tables.db;
    let copy = layout_core::copy_entity(db, id)?;
    if db.records[copy].entity.dxftype == "IMAGE" {
        db.records[copy].entity.ns.discard(IMAGE_REACTOR_HANDLE);
    }
    Ok(copy)
}

/// `EntityDB.duplicate_entity`.
pub fn duplicate_entity(doc: &mut Drawing, id: Id) -> Res<Id> {
    let copy = layout_core::duplicate_entity(&mut doc.tables.db, id)?;
    if doc.tables.db.records[copy].entity.dxftype == "IMAGE" {
        doc.tables.db.records[copy].entity.ns.discard(IMAGE_REACTOR_HANDLE);
    }
    post_bind(doc, copy)?;
    Ok(copy)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    Leave,
    Run,
    Sabotage,
}

/// `Image.post_load_hook`: `true` if a fixing command is returned.
pub fn post_load(doc: &mut Drawing, id: Id, fix: Fix) -> Res<bool> {
    let db = &mut doc.tables.db;
    if db.alive(id)?.entity.dxftype != "IMAGE" {
        return Err(PyErr::Unsupported);
    }
    if linked(db, id, IMAGE_DEF_HANDLE).is_none() {
        destroy_entity(db, id);
        return Ok(false);
    }
    if linked(db, id, IMAGE_REACTOR_HANDLE).is_some() {
        return Ok(false);
    }
    match fix {
        Fix::Leave => {}
        Fix::Run => {
            if create_reactor(doc, id).is_err() {
                destroy_entity(&mut doc.tables.db, id);
            }
        }
        Fix::Sabotage => destroy_entity(db, id),
    }
    Ok(true)
}

fn check_r2000(doc: &Drawing) -> Res<()> {
    if doc.version.as_str() < DXF2000 {
        return Err(version_error());
    }
    Ok(())
}

fn merge(attribs: &[(String, Value)], head: Vec<(String, Value)>, tail: Vec<(String, Value)>) -> Vec<(String, Value)> {
    head.into_iter().chain(attribs.iter().cloned()).chain(tail).collect()
}

/// `layout.add_image(image_def, insert, size_in_units, rotation, dxfattribs)`.
pub fn add_image(doc: &mut Drawing, layout: Id, def: Id, insert: &Value, size: &Value, rotation: f64, attribs: &[(String, Value)]) -> Res<Id> {
    check_r2000(doc)?;
    let db = &mut doc.tables.db;
    let image_size = db.alive(def)?.entity.ns.attr("image_size").map_err(ns_err)?;
    let pixels = image_size.as_array().ok_or(PyErr::TypeError)?;
    let (x_pixels, y_pixels) = (float(&pixels[0])?, float(&pixels[1])?);
    let units = size.as_array().ok_or(PyErr::TypeError)?;
    let (x_units, y_units) = (float(units.first().ok_or(PyErr::TypeError)?)?, float(units.get(1).ok_or(PyErr::TypeError)?)?);
    if x_pixels == 0.0 || y_pixels == 0.0 {
        return Err(zero_division());
    }
    let x_angle = rotation * (std::f64::consts::PI / 180.0);
    let y_angle = x_angle + std::f64::consts::PI / 2.0;
    let u = Vec3::from_angle(x_angle, x_units / x_pixels);
    let v = Vec3::from_angle(y_angle, y_units / y_pixels);
    let mut tail = vec![
        ("insert".to_string(), vec3_json(insert)?),
        ("u_pixel".to_string(), json!([u.x, u.y, u.z])),
        ("v_pixel".to_string(), json!([v.x, v.y, v.z])),
    ];
    if !attribs.iter().any(|(k, _)| k == "image_size") {
        tail.insert(0, ("image_size".to_string(), image_size.clone()));
    }
    let all = merge(attribs, vec![("flags".to_string(), json!(3))], tail);
    let mut record = new_gfx("IMAGE", all)?;
    record.extra.boundary = reset_ns(&mut record.entity.ns)?;
    let def_handle = handle(db, def)?;
    record.entity.ns.set(IMAGE_DEF_HANDLE, json!(def_handle)).map_err(ns_err)?;
    let id = db.push(record);
    bind(db, id)?;
    post_bind(doc, id)?;
    layout_core::add_entity(&mut doc.tables.db, layout, id)?;
    Ok(id)
}

fn wipeout_defaults() -> Vec<(String, Value)> {
    vec![
        ("layer".to_string(), json!("0")),
        ("flags".to_string(), json!(7)),
        ("clipping".to_string(), json!(1)),
        ("brightness".to_string(), json!(50)),
        ("contrast".to_string(), json!(50)),
        ("fade".to_string(), json!(0)),
        ("image_size".to_string(), json!([1, 1])),
        (IMAGE_DEF_HANDLE.to_string(), json!("0")),
        (IMAGE_REACTOR_HANDLE.to_string(), json!("0")),
        ("clip_mode".to_string(), json!(0)),
    ]
}

/// `layout.add_wipeout(vertices, dxfattribs)`.
pub fn add_wipeout(doc: &mut Drawing, layout: Id, vertices: &[Value], attribs: &[(String, Value)]) -> Res<Id> {
    let db = &mut doc.tables.db;
    let mut record = new_gfx("WIPEOUT", merge(attribs, wipeout_defaults(), Vec::new()))?;
    record.extra.boundary = reset_ns(&mut record.entity.ns)?;
    let id = db.push(record);
    bind(db, id)?;
    layout_core::add_entity(db, layout, id)?;
    set_masking_area(doc, id, vertices)?;
    let rootdict = doc.rootdict;
    if !dict_has(&mut doc.tables.db, rootdict, "ACAD_WIPEOUT_VARS")? {
        doc.set_wipeout_variables(0)?;
    }
    Ok(id)
}

fn set_masking_area(doc: &mut Drawing, id: Id, vertices: &[Value]) -> Res<()> {
    let db = &mut doc.tables.db;
    for (key, value) in wipeout_defaults() {
        db.set_ns(id, &key, value)?;
    }
    let path = points(vertices)?;
    if path.is_empty() {
        return Err(PyErr::Unsupported);
    }
    let mut min = path[0];
    let mut max = path[0];
    for p in &path {
        for axis in 0..2 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    let (xs, ys) = (max[0] - min[0], max[1] - min[1]);
    db.set_ns(id, "insert", json!([min[0], min[1], 0.0]))?;
    db.set_ns(id, "u_pixel", json!([xs, 0.0, 0.0]))?;
    db.set_ns(id, "v_pixel", json!([0.0, ys, 0.0]))?;
    if xs == 0.0 || ys == 0.0 {
        return Err(zero_division());
    }
    let boundary = path.iter().map(|p| [(p[0] - min[0]) / xs - 0.5, 0.5 - (p[1] - min[1]) / ys]).collect();
    set_image_boundary(db, id, boundary)
}

/// `layout.add_underlay(underlay_def, insert, scale, rotation, dxfattribs)`.
pub fn add_underlay(doc: &mut Drawing, layout: Id, def: Id, insert: &Value, scale: &Value, rotation: f64, attribs: &[(String, Value)]) -> Res<Id> {
    check_r2000(doc)?;
    let db = &mut doc.tables.db;
    let def_type = db.alive(def)?.entity.dxftype.clone();
    let dxftype = def_type.replace("DEFINITION", "UNDERLAY");
    let def_handle = handle(db, def)?;
    let tail = vec![
        ("insert".to_string(), vec3_json(insert)?),
        (UNDERLAY_DEF_HANDLE.to_string(), json!(def_handle)),
        ("rotation".to_string(), json!(rotation)),
    ];
    let id = create_db_entry(db, &dxftype, merge(attribs, Vec::new(), tail))?;
    layout_core::add_entity(db, layout, id)?;
    let (x, y, z) = match scale {
        Value::Number(_) => (scale.clone(), scale.clone(), scale.clone()),
        Value::Array(items) if items.len() == 3 => (items[0].clone(), items[1].clone(), items[2].clone()),
        Value::Array(_) => return Err(PyErr::ValueError),
        _ => return Err(PyErr::TypeError),
    };
    db.set_ns(id, "scale_x", x)?;
    db.set_ns(id, "scale_y", y)?;
    db.set_ns(id, "scale_z", z)?;
    let h = handle(db, id)?;
    add_reactor(db, def, &h)?;
    Ok(id)
}

impl Drawing {
    pub(crate) fn required_dict_local(&mut self, name: &str) -> Res<Id> {
        let root = self.rootdict;
        let db = &mut self.tables.db;
        if let Some(id) = dict_get(db, root, name)? {
            return match db.records[id].extra.obj {
                Some(Obj::Dict { .. }) => Ok(id),
                _ => Err(PyErr::DxfStructureError),
            };
        }
        let owner = handle(db, root)?;
        let id = new_object(db, &mut self.objects, "DICTIONARY", &[("owner", json!(owner)), ("hard_owned", json!(false))])?;
        dict_add(db, root, name, id)?;
        Ok(id)
    }

    /// `ObjectsSection.set_raster_variables`.
    pub fn set_raster_variables(&mut self, frame: Value, quality: Value, units: &str) -> Res<()> {
        let units = RASTER_UNITS.iter().find(|(k, _)| *k == units).map_or(0, |(_, v)| *v);
        let root = self.rootdict;
        let db = &mut self.tables.db;
        if !dict_has(db, root, "ACAD_IMAGE_VARS")? {
            let owner = handle(db, root)?;
            let attribs = [("owner", json!(owner)), ("frame", frame), ("quality", quality), ("units", json!(units))];
            let id = new_object(db, &mut self.objects, "RASTERVARIABLES", &attribs)?;
            add_reactor(db, id, &owner)?;
            return dict_add(db, root, "ACAD_IMAGE_VARS", id);
        }
        let id = dict_get(db, root, "ACAD_IMAGE_VARS")?.ok_or(PyErr::AttributeError)?;
        db.set_ns(id, "frame", frame)?;
        db.set_ns(id, "quality", quality)?;
        db.set_ns(id, "units", json!(units))
    }

    /// `Drawing.add_image_def`.
    pub fn add_image_def(&mut self, filename: &str, size: Value, name: Option<&str>) -> Res<Id> {
        let root = self.rootdict;
        if !dict_has(&mut self.tables.db, root, "ACAD_IMAGE_VARS")? {
            self.set_raster_variables(json!(0), json!(1), "m")?;
        }
        let key = name.unwrap_or(filename);
        let dict = self.required_dict_local("ACAD_IMAGE_DICT")?;
        let owner = handle(&self.tables.db, dict)?;
        let id = new_local(self, "IMAGEDEF", &[("owner", json!(owner)), ("filename", json!(filename)), ("image_size", size)])?;
        let db = &mut self.tables.db;
        add_reactor(db, id, &owner)?;
        dict_add(db, dict, key, id)?;
        Ok(id)
    }

    /// `Drawing.set_wipeout_variables`.
    pub fn set_wipeout_variables(&mut self, frame: i64) -> Res<()> {
        let root = self.rootdict;
        let db = &mut self.tables.db;
        match dict_get(db, root, "ACAD_WIPEOUT_VARS")? {
            None => {
                let owner = handle(db, root)?;
                let id = new_object(db, &mut self.objects, "WIPEOUTVARIABLES", &[("owner", json!(owner)), ("frame", json!(frame))])?;
                add_reactor(db, id, &owner)?;
                dict_add(db, root, "ACAD_WIPEOUT_VARS", id)?;
            }
            Some(id) => db.set_ns(id, "frame", json!(frame))?,
        }
        let vars = self.required_dict_local("AcDbVariableDictionary")?;
        let db = &mut self.tables.db;
        let value = frame.to_string();
        match dict_get(db, vars, "WIPEOUTFRAME")? {
            Some(id) => db.set_ns(id, "value", json!(value)),
            None => {
                let owner = handle(db, vars)?;
                let id = new_object(db, &mut self.objects, "DICTIONARYVAR", &[("owner", json!(owner)), ("value", json!(value))])?;
                dict_add(db, vars, "WIPEOUTFRAME", id)
            }
        }
    }

    /// `Drawing.add_underlay_def`; `counter` is the underlay key generator.
    pub fn add_underlay_def(&mut self, filename: &str, fmt: &str, name: Option<&str>, counter: &mut u64) -> Res<Id> {
        let fmt = if fmt == "ext" {
            let chars: Vec<char> = filename.chars().collect();
            chars[chars.len().saturating_sub(3)..].iter().collect()
        } else {
            fmt.to_string()
        };
        let fmt = fmt.to_uppercase();
        if !matches!(fmt.as_str(), "PDF" | "DWF" | "DGN") {
            return Err(PyErr::DxfValueError);
        }
        let name = name.unwrap_or(match fmt.as_str() {
            "PDF" => "1",
            "DGN" => "default",
            _ => "Model",
        });
        let dict = self.required_dict_local(&format!("ACAD_{fmt}DEFINITIONS"))?;
        let owner = handle(&self.tables.db, dict)?;
        let id = new_local(self, &format!("{fmt}DEFINITION"), &[("owner", json!(owner)), ("filename", json!(filename)), ("name", json!(name))])?;
        let db = &mut self.tables.db;
        add_reactor(db, id, &owner)?;
        let key = loop {
            let key = format!("Underlay{:05}", *counter);
            *counter += 1;
            if !dict_has(db, dict, &key)? {
                break key;
            }
        };
        dict_add(db, dict, &key, id)?;
        Ok(id)
    }
}
