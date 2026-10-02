//! `GraphicsFactory.add_*` of the layouts plus the compound entity helpers
//! of POLYLINE and INSERT (vertices, attribs). Every conversion of an
//! argument happens before the entity is created, like in Python, so a
//! failing call consumes no handle unless Python creates the entity first.

use crate::entities::{create_db_entry, def_of, link_seqend, new_gfx};
use crate::entitydb::{ns_err, EntityDb, Id, Kind, Res};
use crate::layout_core;
use crate::pyval::{py_float, PyErr, PyVal};
use crate::tables::{dxf_type_error, put, to_json};
use serde_json::{json, Value};

const POLYLINE_3D: i64 = 8;
const POLYGON_MESH: i64 = 16;
const POLYFACE_MESH: i64 = 64;
const MESH_CLOSED_M: i64 = 1;
const MESH_CLOSED_N: i64 = 32;
const VERTEX_3D_POLYLINE: i64 = 32;
const VERTEX_POLYGON_MESH: i64 = 64;
const VERTEX_POLYFACE_MESH: i64 = 128;
const DXF2000: &str = "AC1015";
const VERTEX_NAMES: [&str; 4] = ["vtx0", "vtx1", "vtx2", "vtx3"];

pub type Attribs = Vec<(String, PyVal)>;

/// Positional and keyword arguments of one factory call.
#[derive(Default)]
pub struct Args {
    pub positional: Vec<PyVal>,
    pub height: Option<PyVal>,
    pub rotation: Option<PyVal>,
    pub close: Option<PyVal>,
}

impl Args {
    fn get(&self, index: usize) -> Res<&PyVal> {
        self.positional.get(index).ok_or(PyErr::TypeError)
    }

    fn opt(&self, index: usize) -> Option<&PyVal> {
        self.positional.get(index)
    }
}

/// `Vec3(value)` of a 2D/3D point; anything else is a `TypeError`.
pub fn vec3(value: &PyVal) -> Res<[f64; 3]> {
    let (PyVal::List(items) | PyVal::Tuple(items)) = value else {
        return Err(PyErr::TypeError);
    };
    if items.len() != 2 && items.len() != 3 {
        return Err(PyErr::TypeError);
    }
    let mut xyz = [0.0; 3];
    for (slot, item) in xyz.iter_mut().zip(items) {
        *slot = match item {
            PyVal::Int(i) => *i as f64,
            PyVal::Float(x) => *x,
            PyVal::Bool(b) => f64::from(u8::from(*b)),
            _ => return Err(PyErr::TypeError),
        };
    }
    Ok(xyz)
}

fn point(value: &PyVal) -> Res<Value> {
    Ok(json!(vec3(value)?))
}

fn truthy(value: &PyVal) -> bool {
    match value {
        PyVal::None => false,
        PyVal::Bool(b) => *b,
        PyVal::Int(i) => *i != 0,
        PyVal::Float(x) => *x != 0.0,
        PyVal::Str(s) => !s.is_empty(),
        PyVal::List(items) | PyVal::Tuple(items) => !items.is_empty(),
        PyVal::Bytes(b) => !b.is_empty(),
    }
}

/// `dict(dxfattribs or {})` converted to the namespace values.
fn base_attribs(attribs: &Attribs) -> Attribs {
    attribs.clone()
}

fn to_values(attribs: &Attribs) -> Res<Vec<(String, Value)>> {
    attribs.iter().map(|(k, v)| Ok((k.clone(), to_json(v)?))).collect()
}

fn int_attr(db: &EntityDb, id: Id, key: &str) -> Res<i64> {
    db.alive(id)?.entity.ns.attr(key).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)
}

/// `new_entity`: create in the database, then add to the layout.
pub fn new_entity(db: &mut EntityDb, layout: Id, dxftype: &str, attribs: &Attribs) -> Res<Id> {
    new_in(db, Some(layout), dxftype, attribs)
}

pub fn new_virtual(db: &mut EntityDb, dxftype: &str, attribs: &Attribs) -> Res<Id> {
    new_in(db, None, dxftype, attribs)
}

/// `VirtualLayout.new_entity` (`layout` is `None`): `factory.new`, the entity
/// is not bound to the database; the caller keeps it in its entity space.
fn new_in(db: &mut EntityDb, layout: Option<Id>, dxftype: &str, attribs: &Attribs) -> Res<Id> {
    let Some(layout) = layout else {
        if def_of(dxftype).is_none() {
            let mut record = new_gfx("POINT", Vec::new())?;
            record.entity.dxftype = "DXFENTITY".to_string();
            record.entity.ns.discard("layer");
            record.kind = Kind::Object;
            return Ok(db.push(record));
        }
        return Ok(db.push(new_gfx(dxftype, to_values(attribs)?)?));
    };
    if def_of(dxftype).is_none() {
        // the default class is created and bound, but is no graphic entity
        let mut record = new_gfx("POINT", Vec::new())?;
        record.entity.dxftype = "DXFENTITY".to_string();
        record.kind = Kind::Object;
        let id = db.push(record);
        db.add(id)?;
        return Err(dxf_type_error());
    }
    let entity = create_db_entry(db, dxftype, to_values(attribs)?)?;
    layout_core::add_entity(db, layout, entity)?;
    Ok(entity)
}

fn add_quadrilateral(db: &mut EntityDb, layout: Option<Id>, dxftype: &str, points: &PyVal, attribs: &Attribs) -> Res<Id> {
    let entity = new_in(db, layout, dxftype, attribs)?;
    let (PyVal::List(items) | PyVal::Tuple(items)) = points else {
        return Err(PyErr::TypeError);
    };
    if items.len() != 3 && items.len() != 4 {
        return Err(PyErr::DxfValueError);
    }
    let mut vertices: Vec<&PyVal> = items.iter().collect();
    if items.len() == 3 {
        vertices.push(&items[2]);
    }
    for (index, vertex) in vertices.into_iter().enumerate() {
        db.set_ns(entity, VERTEX_NAMES[index], point(vertex)?)?;
    }
    Ok(entity)
}

fn flag_state(db: &mut EntityDb, id: Id, flag: i64, state: bool) -> Res<()> {
    let flags = db.alive(id)?.entity.ns.get("flags", json!(0)).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
    let flags = if state { flags | flag } else { flags & !flag };
    db.set_ns(id, "flags", json!(flags))
}

fn vertex_flags(db: &EntityDb, polyline: Id) -> Res<i64> {
    let flags = int_attr(db, polyline, "flags")?;
    Ok(if flags & POLYLINE_3D != 0 {
        VERTEX_3D_POLYLINE
    } else if flags & POLYGON_MESH != 0 {
        VERTEX_POLYGON_MESH
    } else if flags & POLYFACE_MESH != 0 {
        VERTEX_POLYGON_MESH | VERTEX_POLYFACE_MESH
    } else {
        0
    })
}

/// `DXFGraphic._new_compound_entity`.
fn new_compound_entity(db: &mut EntityDb, parent: Id, dxftype: &str, mut attribs: Vec<(String, Value)>) -> Res<Id> {
    let record = db.alive(parent)?;
    let layer = record.entity.ns.attr("layer").map_err(ns_err)?;
    let owner = record.entity.ns.attr("owner").map_err(ns_err)?;
    let paperspace = record.entity.ns.attr("paperspace").map_err(ns_err)?;
    if !attribs.iter().any(|(k, _)| k == "layer") {
        attribs.push(("layer".to_string(), layer));
    }
    let entity = if db.handle_of(parent)?.is_none() {
        db.push(new_gfx(dxftype, attribs)?)
    } else {
        create_db_entry(db, dxftype, attribs)?
    };
    db.set_ns(entity, "owner", owner)?;
    db.set_ns(entity, "paperspace", paperspace)?;
    Ok(entity)
}

/// `Polyline.append_vertices`.
fn append_vertices(db: &mut EntityDb, polyline: Id, points: &PyVal) -> Res<()> {
    let flags = vertex_flags(db, polyline)?;
    let record = db.alive(polyline)?;
    let handle = record.entity.ns.attr("handle").map_err(ns_err)?;
    let layer = record.entity.ns.attr("layer").map_err(ns_err)?;
    let linetype = record.entity.ns.hasattr("linetype").then(|| record.entity.ns.attr("linetype")).transpose().map_err(ns_err)?;
    for item in points.iterate()? {
        let location = point(&item)?;
        let mut attribs = vec![
            ("flags".to_string(), json!(flags)),
            ("owner".to_string(), handle.clone()),
            ("layer".to_string(), layer.clone()),
        ];
        if let Some(linetype) = &linetype {
            attribs.push(("linetype".to_string(), linetype.clone()));
        }
        attribs.push(("location".to_string(), location));
        let vertex = new_compound_entity(db, polyline, "VERTEX", attribs)?;
        db.records[polyline].extra.subs.push(vertex);
    }
    Ok(())
}

fn add_polyline2d(db: &mut EntityDb, layout: Option<Id>, points: &PyVal, close: bool, attribs: &Attribs) -> Res<Id> {
    let mut attribs = base_attribs(attribs);
    let close = match attribs.iter().position(|(k, _)| k == "closed") {
        Some(pos) => truthy(&attribs.remove(pos).1),
        None => close,
    };
    let polyline = new_in(db, layout, "POLYLINE", &attribs)?;
    flag_state(db, polyline, MESH_CLOSED_M, close)?;
    flag_state(db, polyline, MESH_CLOSED_N, false)?;
    append_vertices(db, polyline, points)?;
    Ok(polyline)
}

fn add_ellipse(db: &mut EntityDb, layout: Option<Id>, version: &str, args: &Args, attribs: &Attribs) -> Res<Id> {
    if version < DXF2000 {
        return Err(PyErr::Named("DXFVersionError"));
    }
    let ratio = args.opt(2).map_or(Ok(1.0), py_float)?;
    if ratio.abs() > 1.0 {
        return Err(PyErr::DxfValueError);
    }
    let major = args.opt(1).map_or(Ok([1.0, 0.0, 0.0]), vec3)?;
    if major == [0.0; 3] {
        return Err(PyErr::DxfValueError);
    }
    let mut attribs = base_attribs(attribs);
    put(&mut attribs, "center", PyVal::List(vec3(args.get(0)?)?.iter().map(|x| PyVal::Float(*x)).collect()));
    put(&mut attribs, "major_axis", PyVal::List(major.iter().map(|x| PyVal::Float(*x)).collect()));
    put(&mut attribs, "ratio", PyVal::Float(ratio));
    put(&mut attribs, "start_param", PyVal::Float(args.opt(3).map_or(Ok(0.0), py_float)?));
    put(&mut attribs, "end_param", PyVal::Float(args.opt(4).map_or(Ok(std::f64::consts::TAU), py_float)?));
    new_in(db, layout, "ELLIPSE", &attribs)
}

fn floats(point: [f64; 3]) -> PyVal {
    PyVal::List(point.iter().map(|x| PyVal::Float(*x)).collect())
}

/// One `layout.add_*` call.
pub fn add(db: &mut EntityDb, version: &str, layout: Id, op: &str, args: &Args, attribs: &Attribs) -> Res<Id> {
    add_in(db, version, Some(layout), op, args, attribs)
}

/// `VirtualLayout.add_*`: the new entities are not bound to the database.
pub fn add_virtual(db: &mut EntityDb, version: &str, op: &str, args: &Args, attribs: &Attribs) -> Res<Id> {
    add_in(db, version, None, op, args, attribs)
}

fn add_in(db: &mut EntityDb, version: &str, layout: Option<Id>, op: &str, args: &Args, attribs: &Attribs) -> Res<Id> {
    let mut attribs = base_attribs(attribs);
    match op {
        "add_point" => {
            put(&mut attribs, "location", floats(vec3(args.get(0)?)?));
            new_in(db, layout, "POINT", &attribs)
        }
        "add_line" => {
            put(&mut attribs, "start", floats(vec3(args.get(0)?)?));
            put(&mut attribs, "end", floats(vec3(args.get(1)?)?));
            new_in(db, layout, "LINE", &attribs)
        }
        "add_circle" => {
            put(&mut attribs, "center", floats(vec3(args.get(0)?)?));
            put(&mut attribs, "radius", PyVal::Float(py_float(args.get(1)?)?));
            new_in(db, layout, "CIRCLE", &attribs)
        }
        "add_arc" => {
            put(&mut attribs, "center", floats(vec3(args.get(0)?)?));
            put(&mut attribs, "radius", PyVal::Float(py_float(args.get(1)?)?));
            let (start, end) = (py_float(args.get(2)?)?, py_float(args.get(3)?)?);
            let counter_clockwise = args.opt(4).is_none_or(truthy);
            let (start, end) = if counter_clockwise { (start, end) } else { (end, start) };
            put(&mut attribs, "start_angle", PyVal::Float(start));
            put(&mut attribs, "end_angle", PyVal::Float(end));
            new_in(db, layout, "ARC", &attribs)
        }
        "add_attdef" => {
            put(&mut attribs, "tag", PyVal::Str(args.get(0)?.py_str()));
            put(&mut attribs, "insert", floats(args.opt(1).map_or(Ok([0.0; 3]), vec3)?));
            put(&mut attribs, "text", PyVal::Str(args.opt(2).map_or(String::new(), PyVal::py_str)));
            if let Some(height) = &args.height {
                put(&mut attribs, "height", PyVal::Float(py_float(height)?));
            }
            if let Some(rotation) = &args.rotation {
                put(&mut attribs, "rotation", PyVal::Float(py_float(rotation)?));
            }
            new_in(db, layout, "ATTDEF", &attribs)
        }
        "add_ellipse" => add_ellipse(db, layout, version, args, &attribs),
        "add_solid" => add_quadrilateral(db, layout, "SOLID", args.get(0)?, &attribs),
        "add_trace" => add_quadrilateral(db, layout, "TRACE", args.get(0)?, &attribs),
        "add_3dface" => add_quadrilateral(db, layout, "3DFACE", args.get(0)?, &attribs),
        "add_text" => {
            put(&mut attribs, "text", PyVal::Str(args.get(0)?.py_str()));
            if let Some(height) = &args.height {
                put(&mut attribs, "height", PyVal::Float(py_float(height)?));
            }
            if let Some(rotation) = &args.rotation {
                put(&mut attribs, "rotation", PyVal::Float(py_float(rotation)?));
            }
            if !attribs.iter().any(|(k, _)| k == "insert") {
                attribs.push(("insert".to_string(), floats([0.0; 3])));
            }
            new_in(db, layout, "TEXT", &attribs)
        }
        "add_ray" | "add_xline" => {
            if version < DXF2000 {
                return Err(PyErr::Named("DXFVersionError"));
            }
            let start = vec3(args.get(0)?)?;
            let unit = vec3(args.get(1)?)?;
            let unit = dxf_math::Vec3::from_xyz(unit[0], unit[1], unit[2]);
            if unit.magnitude() == 0.0 {
                return Err(PyErr::Named("ZeroDivisionError"));
            }
            let unit = unit.normalize(1.0);
            put(&mut attribs, "start", floats(start));
            put(&mut attribs, "unit_vector", floats([unit.x, unit.y, unit.z]));
            new_in(db, layout, if op == "add_ray" { "RAY" } else { "XLINE" }, &attribs)
        }
        "add_shape" => {
            put(&mut attribs, "name", PyVal::Str(args.get(0)?.py_str()));
            put(&mut attribs, "insert", floats(args.opt(1).map_or(Ok([0.0; 3]), vec3)?));
            put(&mut attribs, "size", PyVal::Float(args.opt(2).map_or(Ok(1.0), py_float)?));
            new_in(db, layout, "SHAPE", &attribs)
        }
        "add_blockref" => {
            let name = args.get(0)?;
            if !matches!(name, PyVal::Str(_)) {
                return Err(PyErr::DxfValueError);
            }
            put(&mut attribs, "name", name.clone());
            put(&mut attribs, "insert", floats(vec3(args.get(1)?)?));
            new_in(db, layout, "INSERT", &attribs)
        }
        "add_polyline2d" => {
            let close = args.close.as_ref().is_some_and(truthy);
            add_polyline2d(db, layout, args.get(0)?, close, &attribs)
        }
        "add_polyline3d" => {
            let flags = match attribs.iter().find(|(k, _)| k == "flags") {
                Some((_, PyVal::Int(i))) => *i,
                Some((_, PyVal::Bool(b))) => i64::from(*b),
                Some(_) => return Err(PyErr::TypeError),
                None => 0,
            };
            put(&mut attribs, "flags", PyVal::Int(flags | POLYLINE_3D));
            let close = args.close.as_ref().is_some_and(truthy);
            add_polyline2d(db, layout, args.get(0)?, close, &attribs)
        }
        _ => Err(PyErr::Unsupported),
    }
}

/// Only INSERT has the attrib methods; a destroyed entity has no `dxf`.
pub(crate) fn require_insert(db: &EntityDb, insert: Id) -> Res<()> {
    if db.records[insert].entity.dxftype != "INSERT" {
        return Err(PyErr::AttributeError);
    }
    db.alive(insert).map(|_| ())
}

/// `Insert.attribs_follow`.
pub fn attribs_follow(db: &EntityDb, insert: Id) -> Res<bool> {
    require_insert(db, insert)?;
    Ok(!db.records[insert].extra.subs.is_empty())
}

/// `Insert.has_attrib(tag)`.
pub fn has_attrib(db: &EntityDb, insert: Id, tag: &PyVal) -> Res<bool> {
    require_insert(db, insert)?;
    Ok(find_attrib(db, insert, tag)?.is_some())
}

fn find_attrib(db: &EntityDb, insert: Id, tag: &PyVal) -> Res<Option<usize>> {
    let wanted = to_json(tag)?;
    for (index, &attrib) in db.records[insert].extra.subs.iter().enumerate() {
        if db.alive(attrib)?.entity.ns.attr("tag").map_err(ns_err)? == wanted {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// `Insert.add_attrib`.
pub fn add_attrib(db: &mut EntityDb, insert: Id, tag: &PyVal, text: &PyVal, location: Option<&PyVal>, attribs: &Attribs) -> Res<Id> {
    require_insert(db, insert)?;
    let mut attribs = base_attribs(attribs);
    put(&mut attribs, "tag", tag.clone());
    put(&mut attribs, "text", text.clone());
    put(&mut attribs, "insert", location.cloned().unwrap_or_else(|| PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)])));
    attach_attrib(db, insert, to_values(&attribs)?)
}

/// The creation half of `Insert.add_attrib`: the attribs are final.
pub(crate) fn attach_attrib(db: &mut EntityDb, insert: Id, attribs: Vec<(String, Value)>) -> Res<Id> {
    let attrib = new_compound_entity(db, insert, "ATTRIB", attribs)?;
    db.records[insert].extra.subs.push(attrib);
    let missing = db.records[insert].extra.seqend.is_none();
    if missing {
        let layer = db.alive(insert)?.entity.ns.attr("layer").map_err(ns_err)?;
        let seqend = create_db_entry(db, "SEQEND", vec![("layer".to_string(), layer)])?;
        link_seqend(db, insert, seqend)?;
    }
    Ok(attrib)
}

/// `Insert.delete_attrib`.
pub fn delete_attrib(db: &mut EntityDb, insert: Id, tag: &PyVal, ignore: bool) -> Res<()> {
    require_insert(db, insert)?;
    match find_attrib(db, insert, tag)? {
        Some(index) => {
            let attrib = db.records[insert].extra.subs.remove(index);
            db.destroy_tree(attrib);
            Ok(())
        }
        None if ignore => Ok(()),
        None => Err(PyErr::DxfKeyError),
    }
}

/// `Insert.delete_all_attribs`.
pub fn delete_all_attribs(db: &mut EntityDb, insert: Id) -> Res<()> {
    if db.records[insert].entity.dxftype != "INSERT" {
        return Err(PyErr::AttributeError);
    }
    if !db.records[insert].entity.alive {
        return Ok(());
    }
    for attrib in std::mem::take(&mut db.records[insert].extra.subs) {
        db.destroy_tree(attrib);
    }
    Ok(())
}
