//! Graphic entities stored in BLOCKS (and later ENTITIES): definitions
//! generated from the Python classes (`tools/export_entity_defs.py`), the
//! simple loader, the export and the sub-entity (VERTEX/ATTRIB/SEQEND)
//! handling of `LinkedEntities`. Types without a definition are reported
//! as `Unsupported`.

use crate::entitydb::{ns_err, EntityDb, Extra, Id, Kind, Record, Res};
use crate::pyval::PyErr;
use crate::tables::{
    extract_xdict, finish_appdata, first_tag_type, is_truthy, line, load_record, sorted_reactors, value_text,
    write_names,
};
use dxf_codec::text::write_items;
use dxf_codec::xtags::XTags;
use dxf_entity::attr::Schema;
use dxf_entity::entity::Entity;
use dxf_entity::ns::Namespace;
use dxf_entity::pipeline::{is_r12, MappingEntry};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const RAW: &str = include_str!("../data/entity_defs.json");

const DXF12: &str = "AC1009";
const DXF2000: &str = "AC1015";
const MODEL_SPACE: &str = "*Model_Space";
const PAPER_SPACE: &str = "*Paper_Space";
const MODEL_SPACE_R12: &str = "$Model_Space";
const PAPER_SPACE_R12: &str = "$Paper_Space";

const POLYLINE_3D: i64 = 8;
const POLYMESH: i64 = 16;
const POLYFACE: i64 = 64;
const VERTEX_3D_POLYLINE: i64 = 32;
const VERTEX_POLYGON_MESH: i64 = 64;
const VERTEX_POLYFACE_MESH: i64 = 128;
const VERTEX_FACE_FLAGS: i64 = VERTEX_POLYGON_MESH + VERTEX_POLYFACE_MESH;
pub const BLK_NON_CONSTANT_ATTRIBUTES: i64 = 2;

#[derive(Debug, Clone)]
pub enum Ev {
    Marker(String),
    Names(Vec<String>),
}

#[derive(Debug)]
pub struct EntityDef {
    pub dxftype: String,
    pub schema: Schema,
    pub mapping: HashMap<i32, MappingEntry>,
    /// Names folded by `elevation_to_z_axis` at R12; empty: no folding.
    pub elevation: Vec<String>,
    pub min_version: String,
    /// r12, r2000, r2007; `None` for entities with a custom export.
    pub export: [Option<Vec<Ev>>; 3],
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().expect("string list").iter().map(|s| s.as_str().expect("string").to_string()).collect()
}

fn events(v: &Value) -> Option<Vec<Ev>> {
    let list = v.as_array()?;
    Some(
        list.iter()
            .map(|ev| match ev[0].as_str().expect("event kind") {
                "m" => Ev::Marker(ev[1].as_str().expect("marker").to_string()),
                _ => Ev::Names(strings(&ev[1])),
            })
            .collect(),
    )
}

fn build() -> HashMap<String, EntityDef> {
    let raw: Value = serde_json::from_str(RAW).expect("entity_defs.json");
    let mut out = HashMap::new();
    for (dxftype, e) in raw["entries"].as_object().expect("entries") {
        let mut mapping = HashMap::new();
        for pair in e["mapping"].as_array().expect("mapping") {
            let code = pair[0].as_i64().expect("code") as i32;
            let entry = match &pair[1] {
                Value::String(s) => MappingEntry::Single(s.clone()),
                other => MappingEntry::Multi(strings(other)),
            };
            mapping.insert(code, entry);
        }
        out.insert(
            dxftype.clone(),
            EntityDef {
                dxftype: dxftype.clone(),
                schema: Schema::from_json(&e["schema"]).expect("schema"),
                mapping,
                elevation: strings(&e["elevation"]),
                min_version: e["min_version"].as_str().expect("min_version").to_string(),
                export: [events(&e["export"]["r12"]), events(&e["export"]["r2000"]), events(&e["export"]["r2007"])],
            },
        );
    }
    out
}

pub fn def_of(dxftype: &str) -> Option<&'static EntityDef> {
    static DEFS: OnceLock<HashMap<String, EntityDef>> = OnceLock::new();
    DEFS.get_or_init(build).get(dxftype)
}

/// BLOCK and ENDBLK are plain `DXFEntity`s, all others `DXFGraphic`s.
fn is_graphic(dxftype: &str) -> bool {
    !matches!(dxftype, "BLOCK" | "ENDBLK")
}

fn slot(version: &str) -> usize {
    if version == DXF12 {
        0
    } else if version < "AC1021" {
        1
    } else {
        2
    }
}

// -- loading ---------------------------------------------------------------------

/// `elevation_to_z_axis`: folds a group 38 elevation into the vertices.
fn elevation_to_z_axis(ns: &mut Namespace, names: &[String]) -> Res<()> {
    if !ns.hasattr("elevation") {
        return Ok(());
    }
    let elevation = ns.attr("elevation").map_err(ns_err)?;
    ns.discard("elevation");
    if elevation.as_f64() == Some(0.0) {
        return Ok(());
    }
    for name in names {
        let Some(Value::Array(v)) = ns.get(name, Value::Null).map_err(ns_err)?.as_array().cloned().map(Value::Array)
        else {
            continue;
        };
        if v.len() == 3 && v[2].as_f64() == Some(0.0) {
            ns.set(name, json!([v[0], v[1], elevation])).map_err(ns_err)?;
        }
    }
    Ok(())
}

fn fix_block_name(ns: &mut Namespace) -> Res<()> {
    if ns.attr("name").map_err(ns_err)?.is_null() {
        ns.set("name", json!("")).map_err(ns_err)?;
    }
    let name = match ns.attr("name").map_err(ns_err)? {
        Value::String(s) => s.to_lowercase(),
        _ => return Err(PyErr::Unsupported),
    };
    if name == MODEL_SPACE.to_lowercase().as_str().replace('*', "$") {
        ns.set("name", json!(MODEL_SPACE)).map_err(ns_err)?;
    } else if name == PAPER_SPACE.to_lowercase().as_str().replace('*', "$") {
        ns.set("name", json!(PAPER_SPACE)).map_err(ns_err)?;
    }
    Ok(())
}

/// `factory.load` for BLOCKS section entities.
pub fn load_any(version: &str, tags: &XTags) -> Res<Record> {
    let dxftype = first_tag_type(tags)?;
    if dxftype == "SECTION" {
        return load_record(version, tags);
    }
    let xdict = extract_xdict(tags)?;
    let def = def_of(&dxftype).ok_or(PyErr::Unsupported)?;
    let mut entity = Entity::load(&dxftype, def.schema.clone(), &def.mapping, tags);
    finish_appdata(&mut entity);
    let r12 = is_r12(tags.subclasses.len(), Some(version));
    if r12 {
        if !def.elevation.is_empty() {
            elevation_to_z_axis(&mut entity.ns, &def.elevation)?;
        }
        if dxftype == "BLOCK" {
            fix_block_name(&mut entity.ns)?;
        }
    }
    Ok(Record { kind: Kind::Gfx, entity, pattern: None, xdict, base: Vec::new(), extra: Extra::default() })
}

/// `factory.new(dxftype, dxfattribs)` without a document.
pub fn new_gfx(dxftype: &str, attribs: Vec<(String, Value)>) -> Res<Record> {
    let def = def_of(dxftype).ok_or(PyErr::Unsupported)?;
    let mut ns = Namespace::new(def.schema.clone());
    if is_graphic(dxftype) {
        ns.set("layer", json!("0")).map_err(ns_err)?;
    }
    for (key, value) in attribs {
        ns.set(&key, value).map_err(ns_err)?;
    }
    let entity = Entity {
        dxftype: dxftype.to_string(),
        ns,
        appdata: Vec::new(),
        xdata: Vec::new(),
        reactors: HashSet::new(),
        alive: true,
    };
    Ok(Record { kind: Kind::Gfx, entity, pattern: None, xdict: None, base: Vec::new(), extra: Extra::default() })
}

/// `factory.create_db_entry` (no document stand-in needed).
pub fn create_db_entry(db: &mut EntityDb, dxftype: &str, attribs: Vec<(String, Value)>) -> Res<Id> {
    let record = new_gfx(dxftype, attribs)?;
    let id = db.push(record);
    bind(db, id)?;
    Ok(id)
}

// -- sub-entities -----------------------------------------------------------------

fn is_linked_type(dxftype: &str) -> bool {
    matches!(dxftype, "INSERT" | "POLYLINE")
}

/// `factory.bind` while loading (no post-bind hooks) including
/// `add_sub_entities_to_entitydb`.
pub fn bind(db: &mut EntityDb, id: Id) -> Res<()> {
    db.add(id)?;
    if !is_linked_type(&db.records[id].entity.dxftype) {
        return Ok(());
    }
    let missing = match db.records[id].extra.seqend {
        Some(seqend) => !db.records[seqend].entity.alive,
        None => true,
    };
    if missing {
        new_seqend(db, id)?;
    }
    let extra = &db.records[id].extra;
    let subs: Vec<Id> = extra.subs.iter().copied().chain(extra.seqend).collect();
    for sub in subs {
        if db.records[sub].entity.alive {
            db.add(sub)?;
        }
    }
    Ok(())
}

fn new_seqend(db: &mut EntityDb, parent: Id) -> Res<()> {
    let layer = db.alive(parent)?.entity.ns.attr("layer").map_err(ns_err)?;
    let seqend = create_db_entry(db, "SEQEND", vec![("layer".to_string(), layer)])?;
    link_seqend(db, parent, seqend)
}

pub fn link_seqend(db: &mut EntityDb, parent: Id, seqend: Id) -> Res<()> {
    let owner = db.alive(parent)?.entity.ns.attr("owner").map_err(ns_err)?;
    db.set_ns(seqend, "owner", owner)?;
    if let Some(old) = db.records[parent].extra.seqend {
        db.destroy_tree(old);
    }
    db.records[parent].extra.seqend = Some(seqend);
    Ok(())
}

pub fn link_entity(db: &mut EntityDb, parent: Id, sub: Id) -> Res<()> {
    let record = db.alive(parent)?;
    let handle = record.entity.ns.attr("handle").map_err(ns_err)?;
    let paperspace = record.entity.ns.attr("paperspace").map_err(ns_err)?;
    if !is_graphic(&db.alive(sub)?.entity.dxftype) {
        return Err(PyErr::AssertionError);
    }
    db.set_owner(sub, handle, paperspace.as_i64().unwrap_or(0))?;
    db.records[parent].extra.subs.push(sub);
    Ok(())
}

/// `entity_linker()` of `subentity.py`.
#[derive(Default)]
pub struct Linker {
    main: Option<Id>,
    expected: &'static str,
}

impl Linker {
    /// Returns true if `id` is linked to a parent entity.
    pub fn link(&mut self, db: &mut EntityDb, id: Id) -> Res<bool> {
        let dxftype = db.records[id].entity.dxftype.clone();
        if let Some(main) = self.main {
            if dxftype == "SEQEND" {
                link_seqend(db, main, id)?;
                self.main = None;
            } else if dxftype == self.expected {
                link_entity(db, main, id)?;
            } else {
                return Err(PyErr::DxfStructureError);
            }
            return Ok(true);
        }
        if is_linked_type(&dxftype) {
            let follows = dxftype != "INSERT"
                || is_truthy(&db.alive(id)?.entity.ns.get("attribs_follow", json!(0)).map_err(ns_err)?);
            if follows {
                self.main = Some(id);
                self.expected = if dxftype == "INSERT" { "ATTRIB" } else { "VERTEX" };
            }
        }
        Ok(false)
    }
}

// -- export -----------------------------------------------------------------------

fn int_attr(ns: &Namespace, key: &str) -> Res<i64> {
    match ns.attr(key).map_err(ns_err)? {
        Value::Number(n) => n.as_i64().ok_or(PyErr::Unsupported),
        Value::Null => Err(PyErr::TypeError),
        _ => Err(PyErr::Unsupported),
    }
}

fn greater_than_one(ns: &Namespace, key: &str) -> Res<bool> {
    match ns.attr(key).map_err(ns_err)? {
        Value::Number(n) => Ok(n.as_f64().is_some_and(|x| x > 1.0)),
        Value::Null => Err(PyErr::TypeError),
        _ => Err(PyErr::Unsupported),
    }
}

/// `AcDbEntity` events shared by all graphic entities: everything up to and
/// including the first name list of a plain entity's recorded export.
fn graphic_prefix(slot: usize) -> Vec<Ev> {
    let line = def_of("LINE").expect("LINE definition");
    let mut prefix = Vec::new();
    for ev in line.export[slot].as_ref().expect("LINE export") {
        let done = matches!(ev, Ev::Names(_));
        prefix.push(ev.clone());
        if done {
            break;
        }
    }
    prefix
}

fn write_events(ns: &Namespace, events: &[Ev], version: &str, out: &mut String) -> Res<()> {
    for ev in events {
        match ev {
            Ev::Marker(marker) => line(out, 100, marker),
            Ev::Names(names) => write_names(ns, names, version, out)?,
        }
    }
    Ok(())
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn write_base(db: &EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    let record = &db.records[id];
    let entity = &record.entity;
    let ns = &entity.ns;
    line(out, 0, &entity.dxftype);
    line(out, 5, &value_text(&ns.get("handle", Value::Null).map_err(ns_err)?)?);
    if version < DXF2000 {
        return Ok(());
    }
    for (_, group) in &entity.appdata {
        out.push_str(&write_items(group));
    }
    if record.xdict.is_some() {
        return Err(PyErr::AssertionError);
    }
    if !entity.reactors.is_empty() {
        let handles = sorted_reactors(entity)?;
        line(out, 102, "{ACAD_REACTORS");
        for handle in handles {
            line(out, 330, &handle);
        }
        line(out, 102, "}");
    }
    line(out, 330, &value_text(&ns.get("owner", json!("0")).map_err(ns_err)?)?);
    Ok(())
}

fn export_sub_entities(db: &mut EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    let extra = &db.records[id].extra;
    let subs: Vec<Id> = extra.subs.iter().copied().chain(extra.seqend).collect();
    for sub in subs {
        if db.records[sub].entity.alive {
            export_entity(db, sub, version, out)?;
        }
    }
    Ok(())
}

fn block_name_text(ns: &Namespace, version: &str) -> Res<String> {
    match ns.attr("name").map_err(ns_err)? {
        Value::String(s) => {
            if version == DXF12 {
                let lower = s.to_lowercase();
                if lower == MODEL_SPACE.to_lowercase() {
                    return Ok(MODEL_SPACE_R12.to_string());
                }
                if lower == PAPER_SPACE.to_lowercase() {
                    return Ok(PAPER_SPACE_R12.to_string());
                }
            }
            Ok(s)
        }
        Value::Null if version == DXF12 => Err(PyErr::AttributeError),
        Value::Null => Ok("None".to_string()),
        _ => Err(PyErr::Unsupported),
    }
}

/// `DXFEntity.export_dxf` for the supported entity types (includes the
/// sub-entities of INSERT and POLYLINE).
pub fn export_entity(db: &mut EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    let dxftype = db.alive(id)?.entity.dxftype.clone();
    let def = def_of(&dxftype).ok_or(PyErr::Unsupported)?;
    if version < def.min_version.as_str() {
        return Ok(());
    }
    let slot = slot(version);
    let not_r12 = version > DXF12;
    write_base(db, id, version, out)?;
    if matches!(dxftype.as_str(), "SOLID" | "TRACE" | "3DFACE") {
        let ns = &mut db.records[id].entity.ns;
        if !ns.hasattr("vtx3") {
            let vtx2 = ns.attr("vtx2").map_err(ns_err)?;
            ns.set("vtx3", vtx2).map_err(ns_err)?;
        }
    }
    let ns = &db.records[id].entity.ns;
    if let Some(events) = &def.export[slot] {
        write_events(ns, events, version, out)?;
    } else {
        match dxftype.as_str() {
            "BLOCK" => {
                if not_r12 {
                    line(out, 100, "AcDbEntity");
                }
                if ns.hasattr("paperspace") {
                    line(out, 67, "1");
                }
                write_names(ns, &names(&["layer"]), version, out)?;
                if not_r12 {
                    line(out, 100, "AcDbBlockBegin");
                }
                let name = block_name_text(ns, version)?;
                line(out, 2, &name);
                write_names(ns, &names(&["flags", "base_point"]), version, out)?;
                line(out, 3, &name);
                write_names(ns, &names(&["xref_path", "description"]), version, out)?;
            }
            "ENDBLK" => {
                if not_r12 {
                    line(out, 100, "AcDbEntity");
                }
                if ns.hasattr("paperspace") {
                    line(out, 67, "1");
                }
                write_names(ns, &names(&["layer"]), version, out)?;
                if not_r12 {
                    line(out, 100, "AcDbBlockEnd");
                }
            }
            "INSERT" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                if not_r12 {
                    let multi = greater_than_one(ns, "column_count")? || greater_than_one(ns, "row_count")?;
                    line(out, 100, if multi { "AcDbMInsertBlock" } else { "AcDbBlockReference" });
                }
                let attribs_follow = !db.records[id].extra.subs.is_empty();
                if attribs_follow {
                    line(out, 66, "1");
                }
                let list = names(&[
                    "name",
                    "insert",
                    "xscale",
                    "yscale",
                    "zscale",
                    "rotation",
                    "column_count",
                    "row_count",
                    "column_spacing",
                    "row_spacing",
                    "extrusion",
                ]);
                write_names(&db.records[id].entity.ns, &list, version, out)?;
                write_tail(db, id, version, out)?;
                if attribs_follow {
                    export_sub_entities(db, id, version, out)?;
                }
                return Ok(());
            }
            "POLYLINE" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                if not_r12 {
                    let flags = int_attr(ns, "flags")?;
                    let mode = if flags & POLYLINE_3D != 0 {
                        "AcDb3dPolyline"
                    } else if flags & POLYMESH != 0 {
                        "AcDbPolygonMesh"
                    } else if flags & POLYFACE != 0 {
                        "AcDbPolyFaceMesh"
                    } else {
                        "AcDb2dPolyline"
                    };
                    line(out, 100, mode);
                }
                line(out, 66, "1");
                let list = names(&[
                    "elevation",
                    "flags",
                    "default_start_width",
                    "default_end_width",
                    "m_count",
                    "n_count",
                    "m_smooth_density",
                    "n_smooth_density",
                    "smooth_type",
                    "thickness",
                    "extrusion",
                ]);
                write_names(ns, &list, version, out)?;
                write_tail(db, id, version, out)?;
                export_sub_entities(db, id, version, out)?;
                return Ok(());
            }
            "VERTEX" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                if not_r12 {
                    let flags = int_attr(ns, "flags")?;
                    if flags & VERTEX_FACE_FLAGS == VERTEX_POLYFACE_MESH {
                        line(out, 100, "AcDbFaceRecord");
                    } else {
                        line(out, 100, "AcDbVertex");
                        let mode = if flags & VERTEX_3D_POLYLINE != 0 {
                            "AcDb3dPolylineVertex"
                        } else if flags & VERTEX_FACE_FLAGS == VERTEX_FACE_FLAGS {
                            "AcDbPolyFaceMeshVertex"
                        } else if flags & VERTEX_POLYGON_MESH != 0 {
                            "AcDbPolygonMeshVertex"
                        } else {
                            "AcDb2dVertex"
                        };
                        line(out, 100, mode);
                    }
                }
                let list = names(&[
                    "location",
                    "start_width",
                    "end_width",
                    "bulge",
                    "flags",
                    "tangent",
                    "vtx0",
                    "vtx1",
                    "vtx2",
                    "vtx3",
                    "vertex_identifier",
                ]);
                write_names(ns, &list, version, out)?;
            }
            _ => return Err(PyErr::Unsupported),
        }
    }
    write_tail(db, id, version, out)
}

/// XDATA is written at the end of the entity.
fn write_tail(db: &EntityDb, id: Id, _version: &str, out: &mut String) -> Res<()> {
    for (_, group) in &db.records[id].entity.xdata {
        out.push_str(&write_items(group));
    }
    Ok(())
}
