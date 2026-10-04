//! Graphic entities stored in BLOCKS (and later ENTITIES): definitions
//! generated from the Python classes (`tools/export_entity_defs.py`), the
//! simple loader, the export and the sub-entity (VERTEX/ATTRIB/SEQEND)
//! handling of `LinkedEntities`. Types without a definition are reported
//! as `Unsupported`.

use crate::hatch::Hatch;
use crate::entitydb::{MColumns, ns_err, Embedded, MlineVertex, EntityDb, Extra, Id, Kind, Obj, Record, Res};
use crate::pyval::PyErr;
use crate::tables::{
    code_of, extract_xdict, finish_appdata, first_tag_type, is_truthy, line, load_record, py_err, sorted_reactors,
    value_text, write_names,
};
use dxf_codec::pynum::py_float_repr;
use dxf_codec::tag::TagValue;
use dxf_codec::text::{write_items, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_entity::attr::Schema;
use dxf_entity::entity::{loaded_value, Entity};
use dxf_entity::ns::Namespace;
use dxf_entity::pipeline::{is_r12, MappingEntry};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const RAW: &str = include_str!("../data/entity_defs.json");

const DXF12: &str = "AC1009";
const DXF2000: &str = "AC1015";
const DXF2010: &str = "AC1024";
const DXF2013: &str = "AC1027";
const DXF2018: &str = "AC1032";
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
pub const ATTRIB_CONST: i64 = 2;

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
    /// Loaded by the full `DXFGraphic.load_dxf_attribs` (AcDbEntity subclass
    /// plus one entity subclass); `mapping` is the entity subclass mapping.
    pub graphic: bool,
    /// Loaded by the ATTRIB/ATTDEF loader: `text_mapping` (AcDbText) then
    /// `mapping` (AcDbAttribute / AcDbAttributeDefinition).
    pub attrib: bool,
    pub text_mapping: HashMap<i32, MappingEntry>,
    /// Surface types: subclass 4 mapping and the codes of its matrices.
    pub mapping4: HashMap<i32, MappingEntry>,
    pub matrix_codes: Vec<i32>,
    /// Loaded by the VIEWPORT loader (frozen layers, R12 MVIEW xdata).
    pub viewport: bool,
    /// Loaded by the HATCH loader (paths, pattern, gradient, seeds).
    pub hatch: bool,
    pub gfx2: bool,
    pub spline: bool,
    pub image: bool,
    /// DIMENSION types: `text_mapping` is AcDbDimension (subclass 2), `mapping`
    /// the type specific subclass 3.
    pub dimension: bool,
    pub mesh: bool,
    pub leader: bool,
    pub underlay: bool,
    /// Subclass 2 is kept as raw tags.
    pub rawsub: bool,
    pub mline: bool,
    pub mleader: bool,
    /// ACIS container entities (BODY, REGION, 3DSOLID, SURFACE).
    pub modeler: bool,
    /// `DXFTagStorage` entity: the tags stay as they are.
    pub tagstorage: bool,
}

/// Group codes of misplaced graphic attributes that `recover=True` accepts.
const RECOVER: [(i32, &str); 15] = [
    (8, "layer"),
    (6, "linetype"),
    (62, "color"),
    (67, "paperspace"),
    (370, "lineweight"),
    (48, "ltscale"),
    (60, "invisible"),
    (420, "true_color"),
    (430, "color_name"),
    (440, "transparency"),
    (284, "shadow_mode"),
    (347, "material_handle"),
    (348, "visualstyle_handle"),
    (380, "plotstyle_enum"),
    (390, "plotstyle_handle"),
];
/// `BASE_CLASS_CODES`: never copied into the AcDbEntity subclass.
const BASE_CLASS_CODES: [i32; 4] = [0, 5, 102, 330];
const MTEXT_COLUMN_APPID: &str = "ACAD";
const MTEXT_CHUNK_SIZE: usize = 250;
const PROXY_GRAPHIC_DATA: i32 = 310;
const PROXY_LENGTH_R2010: i32 = 92;
const PROXY_LENGTH_R2013: i32 = 160;
const PROXY_CHUNK_SIZE: usize = 127;

thread_local! {
    /// Proxy graphic data taken out of the AcDbEntity subclass by the last
    /// `load_acdb_entity` call.
    static LOADED_PROXY_GRAPHIC: std::cell::RefCell<Option<Vec<u8>>> = const { std::cell::RefCell::new(None) };
}
const FROZEN_LAYER_GROUP_CODE: i32 = 331;
const VSF_FAST_ZOOM: i64 = 0x80;
const VSF_SNAP_MODE: i64 = 0x100;
const VSF_GRID_MODE: i64 = 0x200;
const VSF_ISOMETRIC_SNAP_STYLE: i64 = 0x400;
const VSF_HIDE_PLOT_MODE: i64 = 0x800;

pub(crate) fn strings(v: &Value) -> Vec<String> {
    v.as_array().expect("string list").iter().map(|s| s.as_str().expect("string").to_string()).collect()
}

pub(crate) fn events(v: &Value) -> Option<Vec<Ev>> {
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

pub(crate) fn mapping_of(pairs: &Value) -> HashMap<i32, MappingEntry> {
    let mut mapping = HashMap::new();
    for pair in pairs.as_array().expect("mapping") {
        let code = pair[0].as_i64().expect("code") as i32;
        let entry = match &pair[1] {
            Value::String(s) => MappingEntry::Single(s.clone()),
            other => MappingEntry::Multi(strings(other)),
        };
        mapping.insert(code, entry);
    }
    mapping
}

/// `acdb_entity_group_codes`: the AcDbEntity subclass mapping.
fn entity_mapping() -> &'static HashMap<i32, MappingEntry> {
    static MAPPING: OnceLock<HashMap<i32, MappingEntry>> = OnceLock::new();
    MAPPING.get_or_init(|| {
        let raw: Value = serde_json::from_str(RAW).expect("entity_defs.json");
        mapping_of(&raw["graphic_mapping"])
    })
}

fn build() -> HashMap<String, EntityDef> {
    let raw: Value = serde_json::from_str(RAW).expect("entity_defs.json");
    let mut out = HashMap::new();
    for (dxftype, e) in raw["entries"].as_object().expect("entries") {
        let mapping = mapping_of(&e["mapping"]);
        out.insert(
            dxftype.clone(),
            EntityDef {
                dxftype: dxftype.clone(),
                schema: Schema::from_json(&e["schema"]).expect("schema"),
                mapping,
                elevation: strings(&e["elevation"]),
                min_version: e["min_version"].as_str().expect("min_version").to_string(),
                export: [events(&e["export"]["r12"]), events(&e["export"]["r2000"]), events(&e["export"]["r2007"])],
                graphic: e["loader"].as_str() == Some("graphic"),
                attrib: e["loader"].as_str() == Some("attrib"),
                text_mapping: e.get("text_mapping").map(mapping_of).unwrap_or_default(),
                mapping4: e.get("mapping4").map(mapping_of).unwrap_or_default(),
                matrix_codes: e
                    .get("matrix_codes")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().map(|c| c.as_i64().expect("matrix code") as i32).collect())
                    .unwrap_or_default(),
                viewport: e["loader"].as_str() == Some("viewport"),
                hatch: e["loader"].as_str() == Some("hatch"),
                gfx2: e["loader"].as_str() == Some("gfx2"),
                spline: e["loader"].as_str() == Some("spline"),
                image: e["loader"].as_str() == Some("image"),
                dimension: e["loader"].as_str() == Some("dimension"),
                mesh: e["loader"].as_str() == Some("mesh"),
                leader: e["loader"].as_str() == Some("leader"),
                underlay: e["loader"].as_str() == Some("underlay"),
                rawsub: e["loader"].as_str() == Some("rawsub"),
                mline: e["loader"].as_str() == Some("mline"),
                mleader: e["loader"].as_str() == Some("mleader"),
                modeler: e["loader"].as_str() == Some("modeler"),
                tagstorage: e["loader"].as_str() == Some("tagstorage"),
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

pub(crate) fn slot(version: &str) -> usize {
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
    let mut extra = Extra::default();
    LOADED_PROXY_GRAPHIC.with(|cell| *cell.borrow_mut() = None);
    let mut entity = if def.graphic || def.attrib || def.viewport || def.hatch || def.gfx2 || def.spline || def.image || def.dimension || def.tagstorage || def.mesh || def.modeler || def.leader || def.underlay || def.rawsub || def.mline || def.mleader {
        let mut entity = Entity::load(&dxftype, def.schema.clone(), &HashMap::new(), tags);
        finish_appdata(&mut entity);
        if def.mleader {
            load_mleader(def, version, tags, &mut entity, &mut extra)?;
        } else if def.mline {
            load_mline(def, version, tags, &mut entity, &mut extra)?;
        } else if def.rawsub {
            let (subclasses, _) = load_acdb_entity(version, tags, &mut entity)?;
            extra.raw = subclasses.get(2).cloned();
        } else if def.underlay {
            load_underlay(def, version, tags, &mut entity, &mut extra)?;
        } else if def.leader {
            load_leader(def, version, tags, &mut entity, &mut extra)?;
        } else if def.modeler {
            load_modeler(def, version, tags, &mut entity, &mut extra)?;
        } else if def.mesh {
            load_mesh(def, version, tags, &mut entity, &mut extra)?;
        } else if def.tagstorage {
            load_tagstorage(def, version, tags, &mut entity, &mut extra)?;
        } else if def.dimension {
            load_dimension(def, version, tags, &mut entity)?;
        } else if def.image {
            load_image(def, version, tags, &mut entity, &mut extra)?;
        } else if def.spline {
            load_spline(def, version, tags, &mut entity, &mut extra)?;
        } else if def.gfx2 {
            load_gfx2(def, version, tags, &mut entity)?;
        } else if def.hatch {
            load_hatch(def, version, tags, &mut entity, &mut extra)?;
        } else if def.attrib {
            load_attrib(def, version, tags, &mut entity, &mut extra)?;
        } else if def.viewport {
            load_viewport(def, version, tags, &mut entity, &mut extra)?;
        } else {
            load_graphic(def, version, tags, &mut entity, &mut extra)?;
        }
        extra.proxy_graphic = LOADED_PROXY_GRAPHIC.with(|cell| cell.borrow_mut().take());
        entity
    } else {
        let mut entity = Entity::load(&dxftype, def.schema.clone(), &def.mapping, tags);
        finish_appdata(&mut entity);
        entity
    };
    let r12 = is_r12(tags.subclasses.len(), Some(version));
    if r12 {
        if !def.elevation.is_empty() {
            elevation_to_z_axis(&mut entity.ns, &def.elevation)?;
        }
        if dxftype == "BLOCK" {
            fix_block_name(&mut entity.ns)?;
        }
    }
    entity.ns.shrink();
    Ok(Record { kind: Kind::Gfx, entity, pattern: None, xdict, base: Vec::new(), extra: extra.into() })
}

fn is_entity_marker(item: &CompiledItem) -> bool {
    matches!(item, CompiledItem::Tag(t) if t.code == 100 && matches!(&t.value, TagValue::Str(s) if s == "AcDbEntity"))
}

/// `SubclassProcessor.fast_load_dxfattribs`: loads `tags` into the namespace
/// and returns the unprocessed tags.
fn load_group(
    ns: &mut Namespace,
    mapping: &HashMap<i32, MappingEntry>,
    tags: &[CompiledItem],
    r12: bool,
    recover: bool,
) -> Res<Vec<CompiledItem>> {
    let mut unprocessed = Vec::new();
    if tags.is_empty() {
        return Ok(unprocessed);
    }
    let mut processed: HashSet<&str> = HashSet::new();
    let start = usize::from(matches!(code_of(&tags[0]), 0 | 100));
    for item in &tags[start..] {
        let name = match mapping.get(&code_of(item)) {
            None => None,
            Some(MappingEntry::Single(name)) => Some(name.as_str()),
            Some(MappingEntry::Multi(names)) => {
                let pick = names.iter().find(|n| !processed.contains(n.as_str()));
                if let Some(pick) = pick {
                    processed.insert(pick.as_str());
                }
                pick.map(|n| n.as_str())
            }
        };
        match name {
            Some(name) if name.starts_with('*') => {}
            Some(name) => ns.unprotected_set(name, loaded_value(item).map_err(|e| py_err(&e))?),
            None => unprocessed.push(item.clone()),
        }
    }
    if r12 || !recover {
        return Ok(unprocessed);
    }
    let mut rest = Vec::new();
    for item in unprocessed {
        let name = RECOVER.iter().find(|(code, _)| *code == code_of(&item)).map(|(_, name)| *name);
        match (name, &item) {
            (Some(name), CompiledItem::Tag(t)) if !ns.hasattr(name) => {
                ns.set(name, t.value.to_json()).map_err(ns_err)?;
            }
            _ => rest.push(item),
        }
    }
    Ok(rest)
}

pub(crate) fn number_of(item: &CompiledItem) -> Res<f64> {
    match item {
        CompiledItem::Tag(t) => match &t.value {
            TagValue::Int(n) => Ok(*n as f64),
            TagValue::Float(x) => Ok(*x),
            TagValue::Str(_) => Err(PyErr::Unsupported),
        },
        _ => Err(PyErr::Unsupported),
    }
}

/// `LWPolylinePoints.from_tags`: (vertices, unprocessed tags).
const NULL_VECTOR_TOL: f64 = 1e-12;

fn load_vertices(tags: &[CompiledItem]) -> Res<(Vec<[f64; 5]>, Vec<CompiledItem>)> {
    let mut vertices = Vec::new();
    let mut rest = Vec::new();
    let mut point: Option<[f64; 2]> = None;
    let mut attribs: HashMap<i32, f64> = HashMap::new();
    let build = |point: [f64; 2], attribs: &HashMap<i32, f64>| {
        let get = |code| attribs.get(&code).copied().unwrap_or(0.0);
        [point[0], point[1], get(40), get(41), get(42)]
    };
    for item in tags {
        let code = code_of(item);
        if !matches!(code, 10 | 20 | 40 | 41 | 42) {
            rest.push(item.clone());
        } else if code == 10 {
            let CompiledItem::Vertex(v) = item else {
                return Err(PyErr::Unsupported);
            };
            if v.coords.len() < 2 {
                return Err(PyErr::Unsupported);
            }
            if let Some(previous) = point {
                vertices.push(build(previous, &attribs));
            }
            point = Some([v.coords[0], v.coords[1]]);
            attribs.clear();
        } else {
            attribs.insert(code, number_of(item)?);
        }
    }
    if let Some(last) = point {
        vertices.push(build(last, &attribs));
    }
    Ok((vertices, rest))
}

/// `DXFGraphic.load_dxf_attribs`: loads the AcDbEntity subclass and returns
/// the subclasses (with the base class tags appended to AcDbEntity).
fn load_acdb_entity(version: &str, tags: &XTags, entity: &mut Entity) -> Res<(Vec<Vec<CompiledItem>>, bool)> {
    let r12 = is_r12(tags.subclasses.len(), Some(version));
    let mut subclasses = tags.subclasses.clone();
    if !r12 {
        let moved: Vec<CompiledItem> =
            subclasses[0].iter().filter(|i| !BASE_CLASS_CODES.contains(&code_of(i))).cloned().collect();
        let first = subclasses[1].first().ok_or(PyErr::IndexError)?;
        if is_entity_marker(first) {
            subclasses[1].extend(moved);
        }
    }
    let length_code = if version < DXF2013 { PROXY_LENGTH_R2010 } else { PROXY_LENGTH_R2013 };
    let acdb_index = usize::from(!r12);
    let mut proxy = Vec::new();
    let mut found = false;
    subclasses[acdb_index].retain(|item| {
        let code = code_of(item);
        if code == length_code {
            return false;
        }
        if code != PROXY_GRAPHIC_DATA {
            return true;
        }
        if let CompiledItem::Binary(b) = item {
            proxy.extend_from_slice(&b.data);
        }
        found = true;
        false
    });
    LOADED_PROXY_GRAPHIC.with(|cell| *cell.borrow_mut() = found.then_some(proxy));
    let acdb_entity = &subclasses[acdb_index];
    load_group(&mut entity.ns, entity_mapping(), acdb_entity, r12, false)?;
    Ok((subclasses, r12))
}

/// `SubclassProcessor.find_subclass`.
pub(crate) fn find_subclass<'a>(subclasses: &'a [Vec<CompiledItem>], name: &str) -> Option<&'a Vec<CompiledItem>> {
    subclasses.iter().find(|s| {
        matches!(s.first(), Some(CompiledItem::Tag(t)) if matches!(&t.value, TagValue::Str(v) if v == name))
    })
}

/// `Attrib.load_dxf_attribs` / `AttDef.load_dxf_attribs`.
fn load_attrib(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let empty = Vec::new();
    for (index, mapping) in [(2, &def.text_mapping), (3, &def.mapping)] {
        let source = if r12 { &subclasses[0] } else { subclasses.get(index).unwrap_or(&empty) };
        load_group(&mut entity.ns, mapping, source, r12, true)?;
    }
    extra.xrecord = find_subclass(&subclasses, "AcDbXrecord").cloned();
    if let Some(object) = tags.embedded.as_ref().and_then(|e| e.first()).filter(|o| !o.is_empty()) {
        let mtext = def_of("MTEXT").ok_or(PyErr::Unsupported)?;
        let mut ns = Namespace::new(mtext.schema.clone());
        let source = if r12 { &subclasses[0] } else { object };
        let rest = load_group(&mut ns, &mtext.mapping, source, r12, false)?;
        let mut parts = String::new();
        let mut tail = String::new();
        for item in &rest {
            match (code_of(item), item) {
                (1, CompiledItem::Tag(t)) => tail = item_text_of(t)?,
                (3, CompiledItem::Tag(t)) => parts.push_str(&item_text_of(t)?),
                _ => {}
            }
        }
        parts.push_str(&tail);
        extra.embedded = Some(Embedded { ns, text: parts.replace('\r', "").replace('\n', "\\P") });
    }
    Ok(())
}

/// A value of an XDATA tag.
enum Xv {
    Str(String),
    Num(Value),
    Vertex(Vec<f64>),
}

fn xv_of(item: &CompiledItem) -> Res<Xv> {
    match item {
        CompiledItem::Tag(t) => Ok(match &t.value {
            TagValue::Str(s) => Xv::Str(s.clone()),
            TagValue::Int(n) => Xv::Num(json!(n)),
            TagValue::Float(x) => Xv::Num(json!(x)),
        }),
        CompiledItem::Vertex(v) => Ok(Xv::Vertex(v.coords.clone())),
        CompiledItem::Binary(_) => Err(PyErr::Unsupported),
    }
}

fn is_list_marker(item: &CompiledItem, marker: &str) -> bool {
    matches!(item, CompiledItem::Tag(t) if t.code == 1002 && matches!(&t.value, TagValue::Str(s) if s == marker))
}

/// `get_start_and_end_of_named_list_in_xdata`: `None` when the list is absent.
fn named_list_range(name: &str, tags: &[CompiledItem]) -> Res<Option<(usize, usize)>> {
    let mut start = None;
    let mut level = 0;
    for (index, tag) in tags.iter().enumerate() {
        let named = matches!(tag, CompiledItem::Tag(t) if t.code == 1000 && matches!(&t.value, TagValue::Str(s) if s == name));
        if start.is_none() && named {
            let next = tags.get(index + 1).ok_or(PyErr::IndexError)?;
            if is_list_marker(next, "{") {
                start = Some(index);
                continue;
            }
        }
        let Some(first) = start else { continue };
        if is_list_marker(tag, "{") {
            level += 1;
        } else if is_list_marker(tag, "}") {
            level -= 1;
        }
        if level == 0 {
            return Ok(Some((first, index + 1)));
        }
    }
    match start {
        None => Ok(None),
        Some(_) => Err(PyErr::DxfStructureError),
    }
}

fn xv_truthy(v: &Xv) -> Res<bool> {
    match v {
        Xv::Str(s) => Ok(!s.is_empty()),
        Xv::Num(n) => Ok(is_truthy(n)),
        Xv::Vertex(_) => Err(PyErr::Unsupported),
    }
}

fn xv_number(v: &Xv) -> Res<Value> {
    match v {
        Xv::Num(n) => Ok(n.clone()),
        _ => Err(PyErr::Unsupported),
    }
}

fn xv_point3(v: &Xv) -> Res<Value> {
    match v {
        Xv::Vertex(c) if c.len() == 3 => Ok(json!(c)),
        _ => Err(PyErr::Unsupported),
    }
}

/// `Viewport.load_xdata_into_dxf_namespace` (R12).
fn load_viewport_xdata(def: &EntityDef, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    if entity.xdata.is_empty() {
        return Err(PyErr::AttributeError);
    }
    let Some((_, group)) = entity.xdata.iter().find(|(appid, _)| appid == "ACAD") else {
        return Ok(());
    };
    let Some((start, end)) = named_list_range("MVIEW", group)? else {
        return Ok(());
    };
    let all: Vec<Xv> = group[start..end].iter().map(xv_of).collect::<Res<_>>()?;
    let lo = 3.min(all.len());
    let hi = all.len().saturating_sub(2).max(lo);
    let tags = &all[lo..hi];
    let at = |i: usize| tags.get(i).ok_or(PyErr::IndexError);
    let mut flags = 0;
    for (index, bit) in [
        (11, VSF_FAST_ZOOM),
        (13, VSF_SNAP_MODE),
        (14, VSF_GRID_MODE),
        (15, VSF_ISOMETRIC_SNAP_STYLE),
        (24, VSF_HIDE_PLOT_MODE),
    ] {
        if xv_truthy(at(index)?)? {
            flags |= bit;
        }
    }
    // Python assigns to the constructor's placeholder namespace (`self.dxf` is
    // replaced by the loaded one afterwards): the values are validated and lost.
    let mut scratch = Namespace::new(def.schema.clone());
    let mut set = |name: &str, value: Value| scratch.set(name, value).map_err(ns_err);
    set("view_target_point", xv_point3(at(0)?)?)?;
    set("view_direction_vector", xv_point3(at(1)?)?)?;
    set("view_twist_angle", xv_number(at(2)?)?)?;
    set("view_height", xv_number(at(3)?)?)?;
    set("view_center_point", json!([xv_number(at(4)?)?, xv_number(at(5)?)?]))?;
    set("perspective_lens_length", xv_number(at(6)?)?)?;
    set("front_clip_plane_z_value", xv_number(at(7)?)?)?;
    set("back_clip_plane_z_value", xv_number(at(8)?)?)?;
    set("render_mode", xv_number(at(9)?)?)?;
    set("circle_zoom", xv_number(at(10)?)?)?;
    set("ucs_icon", xv_number(at(12)?)?)?;
    set("snap_angle", xv_number(at(17)?)?)?;
    set("snap_base_point", json!([xv_number(at(18)?)?, xv_number(at(19)?)?]))?;
    set("snap_spacing", json!([xv_number(at(20)?)?, xv_number(at(21)?)?]))?;
    set("grid_spacing", json!([xv_number(at(22)?)?, xv_number(at(23)?)?]))?;
    set("flags", json!(flags))?;
    let mut frozen = Vec::new();
    for v in tags.iter().skip(26) {
        match v {
            Xv::Str(s) => frozen.push(s.clone()),
            _ => return Err(PyErr::Unsupported),
        }
    }
    extra.frozen = frozen;
    entity.xdata.retain(|(appid, _)| appid != "ACAD");
    Ok(())
}

/// `Viewport.load_dxf_attribs`.
fn load_viewport(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let empty = Vec::new();
    let source = if r12 { &subclasses[0] } else { subclasses.get(2).unwrap_or(&empty) };
    let rest = load_group(&mut entity.ns, &def.mapping, source, r12, false)?;
    if r12 {
        return load_viewport_xdata(def, entity, extra);
    }
    for item in &rest {
        if let (FROZEN_LAYER_GROUP_CODE, CompiledItem::Tag(t)) = (code_of(item), item) {
            extra.frozen.push(item_text_of(t)?);
        }
    }
    Ok(())
}

/// `DXFPolygon.load_dxf_attribs` (HATCH).
fn load_hatch(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let own = subclasses.get(2).ok_or(PyErr::IndexError)?;
    let (hatch, rest) = Hatch::load_polygon(own, def.dxftype != "MPOLYGON")?;
    extra.hatch = Some(hatch);
    load_group(&mut entity.ns, &def.mapping, &rest, r12, true)?;
    Ok(())
}

const IMAGE_BOUNDARY_CODE: i32 = 14;
const IMAGE_USE_CLIPPING_BOUNDARY: i64 = 4;

/// `ImageBase.reset_boundary_path`: the default rectangle of the image size.
fn reset_boundary_path(ns: &mut Namespace) -> Res<Vec<[f64; 2]>> {
    let size = ns.attr("image_size").map_err(ns_err)?;
    let coords = size.as_array().ok_or(PyErr::TypeError)?;
    let at = |i: usize| coords.get(i).and_then(Value::as_f64).ok_or(PyErr::Unsupported);
    let boundary = vec![[-0.5, -0.5], [at(0)? - 0.5, at(1)? - 0.5]];
    let flags = ns.get("flags", json!(0)).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
    ns.set("flags", json!(flags & !IMAGE_USE_CLIPPING_BOUNDARY)).map_err(ns_err)?;
    ns.set("clipping", json!(0)).map_err(ns_err)?;
    ns.set("clipping_boundary_type", json!(1)).map_err(ns_err)?;
    ns.set("count_boundary_points", json!(2)).map_err(ns_err)?;
    Ok(boundary)
}

/// `ImageBase.load_dxf_attribs` (IMAGE, WIPEOUT).
fn load_image(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let own = subclasses.get(2).ok_or(PyErr::IndexError)?;
    let mut boundary: Vec<[f64; 2]> = Vec::new();
    let mut rest = Vec::new();
    for item in own {
        if code_of(item) != IMAGE_BOUNDARY_CODE {
            rest.push(item.clone());
            continue;
        }
        let CompiledItem::Vertex(v) = item else {
            return Err(PyErr::Unsupported);
        };
        boundary.push([v.coords.first().copied().unwrap_or(0.0), v.coords.get(1).copied().unwrap_or(0.0)]);
    }
    let source: &[CompiledItem] = if r12 { &subclasses[0] } else { &rest };
    load_group(&mut entity.ns, &def.mapping, source, r12, true)?;
    if boundary.len() < 2 {
        boundary = reset_boundary_path(&mut entity.ns)?;
    }
    extra.boundary = boundary;
    Ok(())
}

/// `Spline.load_dxf_attribs`: fit/control points, knots and weights are taken
/// out of the subclass, null start/end tangents are dropped.
fn load_spline(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let own = subclasses.get(2).filter(|s| !s.is_empty()).ok_or(PyErr::DxfStructureError)?;
    let mut data = crate::entitydb::SplineData::default();
    let mut rest = Vec::new();
    for item in own {
        match (code_of(item), item) {
            (10 | 11, CompiledItem::Vertex(v)) => {
                let at = |i: usize| v.coords.get(i).copied().unwrap_or(0.0);
                let point = [at(0), at(1), at(2)];
                if code_of(item) == 10 {
                    data.control_points.push(point);
                } else {
                    data.fit_points.push(point);
                }
            }
            (40, _) => data.knots.push(number_of(item)?),
            (41, _) => data.weights.push(number_of(item)?),
            (12 | 13, CompiledItem::Vertex(v)) if v.coords.iter().take(3).all(|c| c.abs() <= NULL_VECTOR_TOL) => {}
            (12 | 13, CompiledItem::Vertex(_)) => rest.push(item.clone()),
            (10 | 11 | 12 | 13, _) => return Err(PyErr::Unsupported),
            _ => rest.push(item.clone()),
        }
    }
    extra.spline = Some(data);
    let source: &[CompiledItem] = if r12 { &subclasses[0] } else { &rest };
    load_group(&mut entity.ns, &def.mapping, source, r12, true)?;
    if def.dxftype == "HELIX" {
        let empty = Vec::new();
        let source = if r12 { &subclasses[0] } else { subclasses.get(3).unwrap_or(&empty) };
        load_group(&mut entity.ns, &def.text_mapping, source, r12, true)?;
    }
    Ok(())
}

const MLINE_HAS_VERTICES: i64 = 1;

pub(crate) fn vec3_of(item: &CompiledItem) -> Res<[f64; 3]> {
    let CompiledItem::Vertex(v) = item else { return Err(PyErr::Unsupported) };
    let at = |i: usize| v.coords.get(i).copied().unwrap_or(0.0);
    Ok([at(0), at(1), at(2)])
}

/// `MultiLeader.load_dxf_attribs`.
fn load_mleader(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, _) = load_acdb_entity(version, tags, entity)?;
    let own = subclasses.get(2).filter(|s| !s.is_empty()).ok_or(PyErr::DxfStructureError)?;
    let (mleader, rest) = crate::mleader::MLeader::load(own)?;
    extra.mleader = Some(Box::new(mleader));
    load_group(&mut entity.ns, &def.mapping, &rest, false, true)?;
    Ok(())
}

/// `MLine.load_dxf_attribs` and `MLineVertex.load`.
fn load_mline(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let source: &[CompiledItem] = if r12 { &subclasses[0] } else { subclasses.get(2).map_or(&[], |s| s.as_slice()) };
    let rest = load_group(&mut entity.ns, &def.mapping, source, r12, false)?;

    let mut vertices: Vec<MlineVertex> = Vec::new();
    let mut line_params: Vec<f64> = Vec::new();
    let mut line_count = 0i64;
    let mut fill_params: Vec<f64> = Vec::new();
    let mut fill_count = 0i64;
    for item in &rest {
        let code = code_of(item);
        if code == 11 {
            vertices.push(MlineVertex { location: vec3_of(item)?, ..MlineVertex::default() });
            line_params = Vec::new();
            line_count = 0;
            fill_params = Vec::new();
            fill_count = 0;
            continue;
        }
        let Some(vertex) = vertices.last_mut() else { continue };
        match code {
            12 => vertex.line_direction = vec3_of(item)?,
            13 => vertex.miter_direction = vec3_of(item)?,
            74 => {
                line_count = int_item(item)?;
                if line_count == 0 {
                    vertex.line_params.push(Vec::new());
                } else {
                    line_params = Vec::new();
                }
            }
            41 => {
                line_params.push(number_of(item)?);
                line_count -= 1;
                if line_count == 0 {
                    vertex.line_params.push(std::mem::take(&mut line_params));
                }
            }
            75 => {
                fill_count = int_item(item)?;
                if fill_count == 0 {
                    vertex.fill_params.push(Vec::new());
                } else {
                    fill_params = Vec::new();
                }
            }
            42 => {
                fill_params.push(number_of(item)?);
                fill_count -= 1;
                if fill_count == 0 {
                    vertex.fill_params.push(fill_params.clone());
                }
            }
            _ => {}
        }
    }
    extra.mline = vertices;
    Ok(())
}

const UNDERLAY_CLIPPING: i64 = 1;

/// `Underlay.load_dxf_attribs`: the clipping path (11) is taken out of the subclass.
fn load_underlay(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let own = subclasses.get(2).filter(|s| !s.is_empty()).ok_or(PyErr::DxfStructureError)?;
    let mut boundary: Vec<[f64; 2]> = Vec::new();
    let mut rest = Vec::new();
    for item in own {
        if code_of(item) != 11 {
            rest.push(item.clone());
            continue;
        }
        let CompiledItem::Vertex(v) = item else { return Err(PyErr::Unsupported) };
        boundary.push([v.coords.first().copied().unwrap_or(0.0), v.coords.get(1).copied().unwrap_or(0.0)]);
    }
    let source: &[CompiledItem] = if r12 { &subclasses[0] } else { &rest };
    load_group(&mut entity.ns, &def.mapping, source, r12, false)?;
    if boundary.len() < 2 {
        boundary.clear();
        let flags = entity.ns.get("flags", json!(0)).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
        entity.ns.set("flags", json!(flags & !UNDERLAY_CLIPPING)).map_err(ns_err)?;
    }
    extra.boundary = boundary;
    Ok(())
}

/// `Leader.load_dxf_attribs`: the vertices (10) and their count (76) are taken out.
fn load_leader(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let own = subclasses.get(2).filter(|s| !s.is_empty()).ok_or(PyErr::DxfStructureError)?;
    let mut rest = Vec::new();
    for item in own {
        match (code_of(item), item) {
            (10, CompiledItem::Vertex(v)) => extra.vertices.push(v.coords.clone()),
            (10, _) => return Err(PyErr::Unsupported),
            (76, _) => {}
            _ => rest.push(item.clone()),
        }
    }
    let source: &[CompiledItem] = if r12 { &subclasses[0] } else { &rest };
    load_group(&mut entity.ns, &def.mapping, source, r12, true)?;
    Ok(())
}

/// `Body.load_dxf_attribs` and the 3DSOLID / SURFACE subclass 3.
fn load_modeler(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let empty = Vec::new();
    let source = if r12 { &subclasses[0] } else { subclasses.get(2).unwrap_or(&empty) };
    load_group(&mut entity.ns, &def.mapping, source, r12, false)?;
    extra.binary_doc = version >= DXF2013;
    if version < DXF2013 {
        let mut lines: Vec<String> = Vec::new();
        let mut open = false;
        for item in subclasses.get(2).ok_or(PyErr::IndexError)? {
            let CompiledItem::Tag(t) = item else { continue };
            let TagValue::Str(text) = &t.value else { continue };
            match t.code {
                1 => {
                    lines.push(text.clone());
                    open = true;
                }
                3 if !open => return Err(PyErr::TypeError),
                3 => lines.last_mut().ok_or(PyErr::TypeError)?.push_str(text),
                _ => {}
            }
        }
        if lines.iter().any(|l| !l.is_ascii()) {
            return Err(PyErr::Unsupported);
        }
        extra.sat = lines.iter().map(|l| dxf_codec::acis::decode_line(l)).collect();
    }
    let source = if r12 { &subclasses[0] } else { subclasses.get(3).unwrap_or(&empty) };
    load_group(&mut entity.ns, &def.text_mapping, source, r12, false)?;
    if !def.matrix_codes.is_empty() {
        let source = if r12 { &subclasses[0] } else { subclasses.get(4).unwrap_or(&empty) };
        load_group(&mut entity.ns, &def.mapping4, source, r12, false)?;
        let own = subclasses.get(4).ok_or(PyErr::IndexError)?;
        for code in &def.matrix_codes {
            let values = own.iter().filter(|i| code_of(i) == *code).map(number_of).collect::<Res<Vec<f64>>>()?;
            let matrix: [f64; 16] = values.try_into().map_err(|_| PyErr::DxfStructureError)?;
            extra.matrices.push(matrix);
        }
    }
    Ok(())
}

/// The subclass 4 export of the SURFACE subclasses.
fn write_surface_subclass(ns: &Namespace, m: &[[f64; 16]], dxftype: &str, version: &str, out: &mut String) -> Res<()> {
    let sweep = ["draft_angle", "draft_start_distance", "draft_end_distance", "twist_angle", "scale_factor", "align_angle"];
    let flags = [
        "solid", "sweep_alignment_flags", "unknown1", "align_start", "bank", "base_point_set",
        "sweep_entity_transform_computed", "path_entity_transform_computed", "reference_vector_for_controlling_twist",
    ];
    match dxftype {
        "EXTRUDEDSURFACE" => {
            line(out, 100, "AcDbExtrudedSurface");
            write_names(ns, &names(&["class_id", "sweep_vector"]), version, out)?;
            write_matrix(&m[0], 40, out);
            write_names(ns, &names(&sweep), version, out)?;
            write_matrix(&m[1], 46, out);
            write_matrix(&m[2], 47, out);
            write_names(ns, &names(&flags), version, out)?;
        }
        "LOFTEDSURFACE" => {
            line(out, 100, "AcDbLoftedSurface");
            write_matrix(&m[0], 40, out);
            let all = [
                "plane_normal_lofting_type", "start_draft_angle", "end_draft_angle", "start_draft_magnitude",
                "end_draft_magnitude", "arc_length_parameterization", "no_twist", "align_direction", "simple_surfaces",
                "closed_surfaces", "solid", "ruled_surface", "virtual_guide",
            ];
            write_names(ns, &names(&all), version, out)?;
        }
        "REVOLVEDSURFACE" => {
            line(out, 100, "AcDbRevolvedSurface");
            write_names(ns, &names(&["class_id", "axis_point", "axis_vector", "revolve_angle", "start_angle"]), version, out)?;
            write_matrix(&m[0], 42, out);
            let tail = ["draft_angle", "start_draft_distance", "end_draft_distance", "twist_angle", "solid", "close_to_axis"];
            write_names(ns, &names(&tail), version, out)?;
        }
        _ => {
            line(out, 100, "AcDbSweptSurface");
            write_names(ns, &names(&["swept_entity_id", "path_entity_id"]), version, out)?;
            write_matrix(&m[0], 40, out);
            write_matrix(&m[1], 41, out);
            write_names(ns, &names(&sweep), version, out)?;
            write_matrix(&m[2], 46, out);
            write_matrix(&m[3], 47, out);
            let mut tail = flags;
            tail[1] = "sweep_alignment";
            write_names(ns, &names(&tail), version, out)?;
        }
    }
    Ok(())
}

/// `export_matrix`: 16 values of one group code.
fn write_matrix(matrix: &[f64; 16], code: i32, out: &mut String) {
    for value in matrix {
        line(out, code, &py_float_repr(*value));
    }
}

/// `Body.export_sat_data`.
fn write_sat(sat: &[String], out: &mut String) {
    let py_space = |c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c);
    let lines: Vec<String> = sat
        .iter()
        .map(|l| dxf_codec::acis::encode_line(&l.trim_end_matches(py_space).replace('\n', "")))
        .collect();
    for (code, text) in dxf_codec::acis::textlines_to_tags(&lines) {
        line(out, code, &text);
    }
}

/// Index of the first item with `code`.
fn tag_index(items: &[CompiledItem], code: i32) -> Res<usize> {
    items.iter().position(|i| code_of(i) == code).ok_or(PyErr::DxfValueError)
}

/// `Tags.collect_consecutive_tags` of one group code, starting at `start`.
fn consecutive(items: &[CompiledItem], start: usize, code: i32) -> Vec<&CompiledItem> {
    items.iter().skip(start).take_while(|i| code_of(i) == code).collect()
}

pub(crate) fn int_item(item: &CompiledItem) -> Res<i64> {
    match item {
        CompiledItem::Tag(t) => match t.value {
            TagValue::Int(n) => Ok(n),
            _ => Err(PyErr::Unsupported),
        },
        _ => Err(PyErr::Unsupported),
    }
}

/// `array.array("B" | "I" | "L")` rejects negative values.
fn unsigned(values: &[i64]) -> Res<()> {
    if values.iter().any(|v| *v < 0) {
        return Err(PyErr::OverflowError);
    }
    Ok(())
}

fn remove_range(items: &mut Vec<CompiledItem>, from: usize, to: usize) {
    let to = to.min(items.len());
    if from < to {
        items.drain(from..to);
    }
}

/// `Mesh.load_dxf_attribs`: the mesh data tags are taken out of the subclass.
fn load_mesh(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let mut own = subclasses.get(2).filter(|s| !s.is_empty()).ok_or(PyErr::DxfStructureError)?.clone();
    let missing = |r: Res<usize>| r.map_err(|_| PyErr::DxfStructureError);
    let mut data = crate::entitydb::MeshData::default();

    let at = missing(tag_index(&own, 92))?;
    let mut coords = Vec::new();
    for item in consecutive(&own, at + 1, 10) {
        let CompiledItem::Vertex(v) = item else { return Err(PyErr::Unsupported) };
        coords.push(v.coords.clone());
    }
    let count = coords.len();
    if !coords.is_empty() && coords.iter().all(|c| c.len() == 2) {
        return Err(PyErr::TypeError);
    }
    for c in coords {
        let [x, y, z] = c[..] else { return Err(PyErr::Unsupported) };
        data.vertices.push([x, y, z]);
    }
    remove_range(&mut own, at, at + 1 + count);

    let at = missing(tag_index(&own, 93))?;
    let values: Vec<i64> = consecutive(&own, at + 1, 90).into_iter().map(int_item).collect::<Res<_>>()?;
    let (mut counter, mut face) = (0i64, Vec::new());
    for value in values {
        if counter == 0 {
            counter = value;
            if !face.is_empty() {
                unsigned(&face)?;
                data.faces.push(std::mem::take(&mut face));
            }
        } else {
            counter -= 1;
            face.push(value);
        }
    }
    if !face.is_empty() {
        unsigned(&face)?;
        data.faces.push(face);
    }
    let tag_count = data.faces.len() + data.faces.iter().map(Vec::len).sum::<usize>();
    remove_range(&mut own, at, at + 1 + tag_count);

    let at = missing(tag_index(&own, 94))?;
    data.edges = consecutive(&own, at + 1, 90).into_iter().map(int_item).collect::<Res<_>>()?;
    unsigned(&data.edges)?;
    remove_range(&mut own, at, at + 1 + data.edges.len());

    let at = missing(tag_index(&own, 95))?;
    for item in consecutive(&own, at + 1, 140) {
        data.creases.push(number_of(item)? as f32);
    }
    remove_range(&mut own, at, at + 1 + data.creases.len());

    let source: &[CompiledItem] = if r12 { &subclasses[0] } else { &own };
    load_group(&mut entity.ns, &def.mapping, source, r12, true)?;
    extra.mesh = Some(data);
    Ok(())
}

/// `AcadTableBlockContent`: raw tag storage with the block reference and table
/// attributes loaded from subclass 2 and 3.
fn load_tagstorage(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let r12 = is_r12(tags.subclasses.len(), Some(version));
    let empty = Vec::new();
    for (index, mapping) in [(2, &def.text_mapping), (3, &def.mapping)] {
        let source = if r12 { &tags.subclasses[0] } else { tags.subclasses.get(index).unwrap_or(&empty) };
        load_group(&mut entity.ns, mapping, source, r12, false)?;
    }
    let paperspace = match find_subclass(&tags.subclasses, "AcDbEntity") {
        Some(sub) => match sub.iter().find(|i| code_of(i) == 67) {
            Some(CompiledItem::Tag(t)) => t.value.to_json(),
            _ => json!(0),
        },
        None => json!(0),
    };
    entity.ns.unprotected_set("paperspace", paperspace);
    extra.obj = Some(Obj::Storage { subclasses: tags.subclasses.iter().skip(1).cloned().collect(), embedded: tags.embedded.clone() });
    Ok(())
}

/// `Dimension.load_dxf_attribs` and the ARC_DIMENSION / LARGE_RADIAL_DIMENSION
/// variants, which recover misplaced graphic attributes in subclass 3.
fn load_dimension(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let empty = Vec::new();
    let recover_own = def.dxftype != "DIMENSION";
    for (index, mapping, recover) in [(2, &def.text_mapping, true), (3, &def.mapping, recover_own)] {
        let source = if r12 { &subclasses[0] } else { subclasses.get(index).unwrap_or(&empty) };
        load_group(&mut entity.ns, mapping, source, r12, recover)?;
    }
    Ok(())
}

/// `Dimension.export_entity` up to the type specific subclass; returns the
/// dimtype without binary flags.
fn write_dimension_head(ns: &Namespace, slot: usize, version: &str, out: &mut String) -> Res<i64> {
    write_events(ns, &graphic_prefix(slot), version, out)?;
    if version == DXF12 {
        write_names(ns, &names(DIMENSION_R12), version, out)?;
        return Ok(0);
    }
    line(out, 100, "AcDbDimension");
    let dimtype = int_attr(ns, "dimtype")? & 15;
    write_names(ns, &names(DIMENSION_R2000), version, out)?;
    Ok(dimtype)
}

const DIMENSION_R12: &[&str] = &[
    "geometry", "dimstyle", "defpoint", "text_midpoint", "insert", "dimtype", "text", "defpoint2", "defpoint3",
    "defpoint4", "defpoint5", "leader_length", "angle", "horizontal_direction", "oblique_angle", "text_rotation",
];
const DIMENSION_R2000: &[&str] = &[
    "version", "geometry", "dimstyle", "defpoint", "text_midpoint", "insert", "dimtype", "attachment_point",
    "line_spacing_style", "line_spacing_factor", "actual_measurement", "unknown1", "flip_arrow_1", "flip_arrow_2",
    "text", "oblique_angle", "text_rotation", "horizontal_direction", "extrusion",
];

/// The subclass of a DIMENSION selected by its dimtype.
fn write_dimension_body(ns: &Namespace, dimtype: i64, version: &str, out: &mut String) -> Res<()> {
    let (marker, list, empty_tail): (&str, &[&str], bool) = match dimtype {
        0 => ("AcDbAlignedDimension", &["defpoint2", "defpoint3", "angle"], true),
        1 => ("AcDbAlignedDimension", &["defpoint2", "defpoint3", "angle"], false),
        2 => ("AcDb2LineAngularDimension", &["defpoint2", "defpoint3", "defpoint4", "defpoint5"], false),
        3 => ("AcDbDiametricDimension", &["defpoint4", "leader_length"], false),
        4 => ("AcDbRadialDimension", &["defpoint4", "leader_length"], false),
        5 => ("AcDb3PointAngularDimension", &["defpoint2", "defpoint3", "defpoint4", "defpoint5"], false),
        6 => ("AcDbOrdinateDimension", &["defpoint2", "defpoint3"], false),
        _ => return Ok(()),
    };
    line(out, 100, marker);
    write_names(ns, &names(list), version, out)?;
    if empty_tail {
        line(out, 100, "AcDbRotatedDimension");
    }
    Ok(())
}

/// XLINE/RAY: the own subclass is taken by index, a missing one loads nothing.
fn load_gfx2(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;
    let source: &[CompiledItem] = if r12 { &subclasses[0] } else { subclasses.get(2).map_or(&[], |s| s.as_slice()) };
    load_group(&mut entity.ns, &def.mapping, source, r12, true)?;
    Ok(())
}

fn item_f64(item: &CompiledItem) -> Res<f64> {
    match item {
        CompiledItem::Tag(t) => match t.value {
            TagValue::Float(f) => Ok(f),
            TagValue::Int(i) => Ok(i as f64),
            _ => Err(PyErr::Unsupported),
        },
        _ => Err(PyErr::Unsupported),
    }
}

fn item_i64(item: &CompiledItem) -> Res<i64> {
    match item {
        CompiledItem::Tag(dxf_codec::tag::DxfTag { value: TagValue::Int(i), .. }) => Ok(*i),
        _ => Err(PyErr::Unsupported),
    }
}

/// `load_columns_from_embedded_object`.
fn load_embedded_columns(ns: &mut Namespace, object: &[CompiledItem]) -> Res<MColumns> {
    let mut cols = MColumns { column_type: 1, count: 1, ..MColumns::default() };
    let insert_set = ns.get("insert", Value::Null).map_err(ns_err)? != Value::Null;
    let direction_set = ns.get("text_direction", Value::Null).map_err(ns_err)? != Value::Null;
    let width_set = ns.get("width", Value::Null).map_err(ns_err)? != Value::Null;
    for item in object {
        match (code_of(item), item) {
            (10, CompiledItem::Vertex(v)) if !direction_set => {
                let c = |i: usize| v.coords.get(i).copied().unwrap_or(0.0);
                ns.set("text_direction", json!([c(0), c(1), c(2)])).map_err(ns_err)?;
                ns.discard("rotation");
            }
            (11, CompiledItem::Vertex(v)) if !insert_set => {
                let c = |i: usize| v.coords.get(i).copied().unwrap_or(0.0);
                ns.set("insert", json!([c(0), c(1), c(2)])).map_err(ns_err)?;
            }
            (40, _) if !width_set => ns.set("width", json!(item_f64(item)?)).map_err(ns_err)?,
            (41, _) => {
                cols.defined_height = item_f64(item)?;
                ns.set("defined_height", json!(cols.defined_height)).map_err(ns_err)?;
            }
            (42, _) => cols.total_width = item_f64(item)?,
            (43, _) => cols.total_height = item_f64(item)?,
            (44, _) => cols.width = item_f64(item)?,
            (45, _) => cols.gutter_width = item_f64(item)?,
            (71, _) => {
                cols.column_type = item_i64(item)?;
                if !(0..=2).contains(&cols.column_type) {
                    return Err(PyErr::ValueError);
                }
            }
            (72, _) => cols.count = item_i64(item)?,
            (73, _) => cols.auto_height = item_i64(item)? != 0,
            (74, _) => cols.reversed_column_flow = item_i64(item)? != 0,
            (46, _) => cols.heights.push(item_f64(item)?),
            _ => {}
        }
    }
    if cols.count == 0 {
        if !cols.heights.is_empty() {
            cols.count = cols.heights.len() as i64;
        } else if cols.total_width > 0.0 {
            let wg = (cols.width + cols.gutter_width).abs();
            if wg > 1e-6 {
                cols.count = ((cols.total_width + cols.gutter_width) / wg).round_ties_even() as i64;
            }
        }
    }
    Ok(cols)
}

/// `MText.export_embedded_object`.
fn write_embedded_columns(ns: &Namespace, cols: &MColumns, out: &mut String) -> Res<()> {
    line(out, EMBEDDED_OBJ_MARKER, "Embedded Object");
    line(out, 70, "1");
    for (code, key) in [(10, "text_direction"), (11, "insert")] {
        let Value::Array(point) = ns.attr(key).map_err(ns_err)? else {
            return Err(PyErr::Unsupported);
        };
        for (i, c) in point.iter().enumerate() {
            line(out, code + 10 * i as i32, &py_float_repr(c.as_f64().ok_or(PyErr::Unsupported)?));
        }
    }
    line(out, 40, &value_text(&ns.attr("width").map_err(ns_err)?)?);
    line(out, 41, &py_float_repr(cols.defined_height));
    line(out, 42, &py_float_repr(cols.total_width));
    line(out, 43, &py_float_repr(cols.total_height));
    line(out, 71, &cols.column_type.to_string());
    let count = if cols.column_type == 2 && cols.auto_height { 0 } else { cols.count };
    line(out, 72, &count.to_string());
    line(out, 44, &py_float_repr(cols.width));
    line(out, 45, &py_float_repr(cols.gutter_width));
    line(out, 73, &(cols.auto_height as i32).to_string());
    line(out, 74, &(cols.reversed_column_flow as i32).to_string());
    for h in &cols.heights {
        line(out, 46, &py_float_repr(*h));
    }
    Ok(())
}

/// Loader of the types using the full `DXFGraphic.load_dxf_attribs`.
fn load_graphic(def: &EntityDef, version: &str, tags: &XTags, entity: &mut Entity, extra: &mut Extra) -> Res<()> {
    let (subclasses, r12) = load_acdb_entity(version, tags, entity)?;

    let own = subclasses.get(2).filter(|s| !s.is_empty()).ok_or(PyErr::DxfStructureError)?;
    let own: Vec<CompiledItem> = match def.dxftype.as_str() {
        "LWPOLYLINE" => {
            let (points, rest) = load_vertices(own)?;
            extra.lw = points;
            rest
        }
        _ => {
            let mut parts = Vec::new();
            let mut tail = String::new();
            let mut rest = Vec::new();
            for item in own {
                match (code_of(item), item) {
                    (1, CompiledItem::Tag(t)) => tail = item_text_of(t)?,
                    (3, CompiledItem::Tag(t)) => parts.push(item_text_of(t)?),
                    _ => rest.push(item.clone()),
                }
            }
            parts.push(tail);
            let text = parts.concat();
            if def.dxftype == "MTEXT" || !text.is_empty() {
                extra.text = Some(text.replace('\r', "").replace('\n', "\\P"));
            }
            rest
        }
    };
    let source: &[CompiledItem] = if r12 { &subclasses[0] } else { &own };
    load_group(&mut entity.ns, &def.mapping, source, r12, true)?;
    if def.dxftype == "MTEXT" {
        if let Some(object) = tags.embedded.as_ref().and_then(|e| e.first()).filter(|o| !o.is_empty()) {
            extra.columns = Some(load_embedded_columns(&mut entity.ns, object)?);
        } else if let Some((_, acad)) = entity.xdata.iter().find(|(appid, _)| appid == MTEXT_COLUMN_APPID) {
            extra.columns = load_columns_from_xdata(acad)?;
        }
    }
    Ok(())
}

/// `MText.post_load_hook`: link the column MTEXTs (DXF < R2018) and unlink
/// them from the layout entity space.
pub fn mtext_post_load(db: &mut EntityDb, version: &str) -> Res<()> {
    let mains: Vec<Id> = db
        .items()
        .map(|(_, id)| id)
        .filter(|&id| db.records[id].entity.dxftype == "MTEXT")
        .collect();
    for &id in &mains {
        destroy_text_frames(db, id)?;
    }
    let mains: Vec<Id> = mains.into_iter().filter(|&id| db.records[id].extra.columns.is_some()).collect();
    for id in mains {
        let handles = db.records[id].extra.columns.as_mut().and_then(|c| c.linked_handles.take());
        if version < DXF2018 {
            let found: Vec<Id> = handles
                .unwrap_or_default()
                .iter()
                .filter_map(|h| db.get(h))
                .collect();
            if let Some(cols) = db.records[id].extra.columns.as_mut() {
                cols.linked = found;
            }
        } else if let Some(cols) = db.records[id].extra.columns.as_mut() {
            cols.linked_handles = handles;
        }
        let linked = db.records[id].extra.columns.as_ref().map(|c| c.linked.clone()).unwrap_or_default();
        match crate::layout_core::get_layout(db, id)? {
            Some(record) => {
                for mtext in linked {
                    crate::layout_core::unlink_entity(db, record, mtext)?;
                }
            }
            None => {
                for mtext in linked {
                    db.set_owner(mtext, Value::Null, 0)?;
                }
            }
        }
    }
    Ok(())
}

const TEXT_BORDERS: &str = "ACAD_MTEXT_TEXT_BORDERS";

/// `extract_mtext_text_frame_handles` + `destroy_text_frame_entity`: the
/// frame LWPOLYLINEs (until R2018) are destroyed, their XDATA removed.
fn destroy_text_frames(db: &mut EntityDb, id: Id) -> Res<()> {
    let Some(pos) = db.records[id].entity.xdata.iter().position(|(appid, _)| appid == MTEXT_COLUMN_APPID) else {
        return Ok(());
    };
    let group = &db.records[id].entity.xdata[pos].1;
    let mut index = Vec::new();
    let mut tags: Vec<XTag> = Vec::new();
    for (i, item) in group.iter().enumerate() {
        if let CompiledItem::Tag(t) = item {
            index.push(i);
            tags.push((t.code, t.value.clone()));
        }
    }
    let Some((start, end)) = find_xdata_range(TEXT_BORDERS, &tags)? else {
        return Ok(());
    };
    let handles: Vec<String> = tags[start..end]
        .iter()
        .filter(|(code, _)| *code == XDATA_HANDLE)
        .map(|(_, v)| xdata_text(v).to_string())
        .collect();
    let (from, to) = (index[start], index[end - 1] + 1);
    let group = &mut db.records[id].entity.xdata[pos].1;
    group.drain(from..to);
    if group.len() < 2 {
        db.records[id].entity.xdata.remove(pos);
    }
    for handle in handles {
        if let Some(frame) = db.get(&handle) {
            db.destroy_tree(frame);
        }
    }
    Ok(())
}

type XTag = (i32, TagValue);

const COLUMN_INFO: &str = "ACAD_MTEXT_COLUMN_INFO";
const COLUMN_HANDLES: &str = "ACAD_MTEXT_COLUMNS";
const COLUMN_DEFINED_HEIGHT: &str = "ACAD_MTEXT_DEFINED_HEIGHT";
const XDATA_STRING: i32 = 1000;
const XDATA_HANDLE: i32 = 1005;
const XDATA_REAL: i32 = 1040;
const XDATA_INT: i32 = 1070;

fn xdata_text(value: &TagValue) -> &str {
    match value {
        TagValue::Str(s) => s,
        _ => "",
    }
}

fn xdata_f64(value: &TagValue) -> Res<f64> {
    match value {
        TagValue::Float(f) => Ok(*f),
        TagValue::Int(i) => Ok(*i as f64),
        _ => Err(PyErr::TypeError),
    }
}

fn xdata_i64(value: &TagValue) -> Res<i64> {
    match value {
        TagValue::Int(i) => Ok(*i),
        TagValue::Float(f) => Ok(*f as i64),
        _ => Err(PyErr::TypeError),
    }
}

/// `find_begin_and_end_of_encoded_xdata_tags`: `Ok(None)` is the
/// `NotFoundException`.
fn find_xdata_range(name: &str, tags: &[XTag]) -> Res<Option<(usize, usize)>> {
    let begin = format!("{name}_BEGIN");
    let end_name = format!("{name}_END");
    let (mut start, mut end) = (None, None);
    for (index, (code, value)) in tags.iter().enumerate() {
        if *code != XDATA_STRING {
            continue;
        }
        if xdata_text(value) == begin {
            start = Some(index);
        } else if xdata_text(value) == end_name {
            end = Some(index + 1);
            break;
        }
    }
    match (start, end) {
        (Some(s), Some(e)) => Ok(Some((s, e))),
        (None, None) => Ok(None),
        _ => Err(PyErr::DxfStructureError),
    }
}

/// `load_mtext_column_info`.
fn load_column_info(tags: &[XTag]) -> Res<Option<MColumns>> {
    let Some((start, end)) = find_xdata_range(COLUMN_INFO, tags)? else {
        return Ok(None);
    };
    let mut cols = MColumns { column_type: 1, count: 1, ..MColumns::default() };
    let mut height_count = 0;
    let mut group_code: Option<TagValue> = None;
    for (code, value) in &tags[start + 1..end] {
        if height_count > 0 {
            if *code == XDATA_REAL {
                cols.heights.push(xdata_f64(value)?);
                height_count -= 1;
                continue;
            }
            height_count = 0;
        }
        let Some(group) = group_code.take() else {
            group_code = Some(value.clone());
            continue;
        };
        match xdata_i64(&group).ok() {
            Some(75) => {
                cols.column_type = xdata_i64(value)?;
                if !(0..=2).contains(&cols.column_type) {
                    return Err(PyErr::ValueError);
                }
            }
            Some(79) => cols.auto_height = xdata_i64(value)? != 0,
            Some(76) => cols.count = xdata_i64(value)?,
            Some(78) => cols.reversed_column_flow = xdata_i64(value)? != 0,
            Some(48) => cols.width = xdata_f64(value)?,
            Some(49) => cols.gutter_width = xdata_f64(value)?,
            Some(50) => height_count = xdata_i64(value)?,
            _ => {}
        }
    }
    Ok(Some(cols))
}

/// `load_columns_from_xdata` for the ACAD XDATA group (with its 1001 tag).
fn load_columns_from_xdata(group: &[CompiledItem]) -> Res<Option<MColumns>> {
    let tags: Vec<XTag> = group
        .iter()
        .filter_map(|item| match item {
            CompiledItem::Tag(t) => Some((t.code, t.value.clone())),
            _ => None,
        })
        .collect();
    let mut cols = match load_column_info(&tags) {
        Ok(Some(cols)) => cols,
        Ok(None) | Err(PyErr::DxfStructureError) => return Ok(None),
        Err(e) => return Err(e),
    };
    cols.linked_handles = match find_xdata_range(COLUMN_HANDLES, &tags) {
        Ok(None) => Some(Vec::new()),
        Ok(Some((start, end))) => Some(
            tags[start..end].iter().filter(|(code, _)| *code == XDATA_HANDLE).map(|(_, v)| xdata_text(v).to_string()).collect(),
        ),
        Err(_) => None,
    };
    cols.total_width = if cols.count > 0 {
        cols.count as f64 * cols.width + (cols.count - 1) as f64 * cols.gutter_width
    } else {
        0.0
    };
    if !cols.heights.is_empty() {
        cols.total_height = cols.heights.iter().copied().fold(f64::MIN, f64::max);
    } else {
        match find_xdata_range(COLUMN_DEFINED_HEIGHT, &tags) {
            Ok(None) => cols.defined_height = 0.0,
            Ok(Some((start, end))) => {
                let mut height = 0.0;
                for (code, value) in &tags[start..end] {
                    if *code == XDATA_REAL {
                        height = xdata_f64(value)?;
                    }
                }
                cols.defined_height = height;
            }
            Err(_) => {}
        }
        cols.total_height = cols.defined_height;
    }
    Ok(Some(cols))
}

fn item_text_of(tag: &dxf_codec::tag::DxfTag) -> Res<String> {
    match &tag.value {
        TagValue::Str(s) => Ok(s.clone()),
        _ => Err(PyErr::Unsupported),
    }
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
    Ok(Record { kind: Kind::Gfx, entity, pattern: None, xdict: None, base: Vec::new(), extra: Default::default() })
}

/// `DXFTagStorage.from_text(text)` of any entity text, or `DXFTagStorage()`
/// for `None`: the type comes from the structure tag, the tags stay as they
/// are and only `paperspace` is loaded.
pub fn new_tag_storage(tags: Option<&XTags>) -> Res<Record> {
    let mut record = new_gfx("ACAD_TABLE", Vec::new())?;
    record.entity.ns.discard("layer");
    let Some(tags) = tags else {
        record.entity.dxftype = "DXFENTITY".to_string();
        record.extra.obj = Some(Obj::Storage { subclasses: Vec::new(), embedded: None });
        return Ok(record);
    };
    record.entity.dxftype = first_tag_type(tags)?;
    let mut loaded = Entity::load(&record.entity.dxftype, record.entity.ns.schema_clone(), &HashMap::new(), tags);
    finish_appdata(&mut loaded);
    record.entity.reactors = loaded.reactors;
    record.entity.appdata = loaded.appdata;
    record.entity.xdata = loaded.xdata;
    let paperspace = match find_subclass(&tags.subclasses, "AcDbEntity") {
        Some(sub) => match sub.iter().find(|i| code_of(i) == 67) {
            Some(CompiledItem::Tag(t)) => t.value.to_json(),
            _ => json!(0),
        },
        None => json!(0),
    };
    record.entity.ns.unprotected_set("paperspace", paperspace);
    for item in tags.subclasses.first().into_iter().flatten() {
        let CompiledItem::Tag(t) = item else { continue };
        match t.code {
            5 => record.entity.ns.unprotected_set("handle", t.value.to_json()),
            330 => record.entity.ns.unprotected_set("owner", t.value.to_json()),
            _ => {}
        }
    }
    record.extra.obj = Some(Obj::Storage { subclasses: tags.subclasses.iter().skip(1).cloned().collect(), embedded: tags.embedded.clone() });
    Ok(record)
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
    bind_linked(db, id)?;
    bind_xdict(db, id)?;
    bind_children(db, id)
}

/// `factory.bind`: update the owner of the extension dictionary and bind it.
fn bind_xdict(db: &mut EntityDb, id: Id) -> Res<()> {
    let Some(dict) = db.records[id].extra.xdict.filter(|&d| db.records[d].entity.alive) else { return Ok(()) };
    let handle = db.handle_of(id)?.map_or(Value::Null, Value::String);
    db.set_ns(dict, "owner", handle)?;
    let bound = db.handle_of(dict)?.is_some_and(|h| db.get(&h) == Some(dict));
    if !bound {
        bind(db, dict)?;
        db.pending_objects.push(dict);
    }
    Ok(())
}

/// `Dictionary.post_bind_hook`: bind the copies of the hard owned entries.
fn bind_children(db: &mut EntityDb, id: Id) -> Res<()> {
    let children = std::mem::take(&mut db.records[id].extra.children);
    let owner = db.handle_of(id)?;
    for (key, child) in children {
        db.set_ns(child, "owner", owner.clone().map_or(Value::Null, Value::String))?;
        bind(db, child)?;
        db.pending_objects.push(child);
        let handle = db.handle_of(child)?.ok_or(PyErr::Unsupported)?;
        match &mut db.records[id].extra.obj {
            Some(Obj::Dict { entries, .. }) => entries.push((key, handle)),
            _ => return Err(PyErr::Unsupported),
        }
    }
    Ok(())
}

fn bind_linked(db: &mut EntityDb, id: Id) -> Res<()> {
    if db.records[id].entity.dxftype == "MTEXT" {
        // `MText.add_sub_entities_to_entitydb`: virtual linked columns only
        let linked = db.records[id].extra.columns.as_ref().map(|c| c.linked.clone()).unwrap_or_default();
        for column in linked {
            if db.records[column].entity.alive && db.handle_of(column)?.is_none() {
                db.add(column)?;
            }
        }
        return Ok(());
    }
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

pub(crate) fn write_events(ns: &Namespace, events: &[Ev], version: &str, out: &mut String) -> Res<()> {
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

pub(crate) fn write_base(db: &EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    let record = &db.records[id];
    let entity = &record.entity;
    let ns = &entity.ns;
    line(out, 0, &entity.dxftype);
    if db.write_handles || version >= DXF2000 {
        line(out, 5, &value_text(&ns.get("handle", Value::Null).map_err(ns_err)?)?);
    }
    if version < DXF2000 {
        return Ok(());
    }
    for (_, group) in &entity.appdata {
        out.push_str(&write_items(group));
    }
    db.write_xdict(id, out)?;
    if !entity.reactors.is_empty() {
        let handles = sorted_reactors(entity)?;
        line(out, 102, "{ACAD_REACTORS");
        for handle in handles {
            line(out, 330, &handle);
        }
        line(out, 102, "}");
    }
    // `DXFNamespace.get` falls back to the default for a `None` value too.
    let owner = match ns.get("owner", json!("0")).map_err(ns_err)? {
        Value::Null => json!("0"),
        owner => owner,
    };
    line(out, 330, &value_text(&owner)?);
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
/// `DXFGraphic.export_entity` writes the proxy graphic data at the end of the
/// AcDbEntity subclass.
pub fn export_entity(db: &mut EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    let linked = prepare_linked_columns(db, id, version)?;
    let Some(linked) = linked else {
        return Ok(());
    };
    export_entity_single(db, id, version, out)?;
    // Linked MTEXT entities are not stored in the layout entity space.
    for mtext in linked {
        if db.handle_of(mtext)?.is_none() {
            return Err(PyErr::DxfStructureError);
        }
        export_entity(db, mtext, version, out)?;
    }
    Ok(())
}

fn column_xdata(cols: &MColumns, handles: &[String]) -> Value {
    let manual = cols.column_type == 2 && !cols.auto_height;
    let mut t = vec![
        json!(["tag", XDATA_STRING, "ACAD_MTEXT_COLUMN_INFO_BEGIN"]),
        json!(["tag", XDATA_INT, 75]), json!(["tag", XDATA_INT, cols.column_type]),
        json!(["tag", XDATA_INT, 79]), json!(["tag", XDATA_INT, cols.auto_height as i64]),
        json!(["tag", XDATA_INT, 76]), json!(["tag", XDATA_INT, cols.count]),
        json!(["tag", XDATA_INT, 78]), json!(["tag", XDATA_INT, cols.reversed_column_flow as i64]),
        json!(["tag", XDATA_INT, 48]), json!(["tag", XDATA_REAL, cols.width]),
        json!(["tag", XDATA_INT, 49]), json!(["tag", XDATA_REAL, cols.gutter_width]),
    ];
    if manual {
        t.push(json!(["tag", XDATA_INT, 50]));
        t.push(json!(["tag", XDATA_INT, cols.heights.len()]));
        t.extend(cols.heights.iter().map(|h| json!(["tag", XDATA_REAL, h])));
    }
    t.push(json!(["tag", XDATA_STRING, "ACAD_MTEXT_COLUMN_INFO_END"]));
    t.push(json!(["tag", XDATA_STRING, "ACAD_MTEXT_COLUMNS_BEGIN"]));
    t.push(json!(["tag", XDATA_INT, 47]));
    t.push(json!(["tag", XDATA_INT, cols.count]));
    t.extend(handles.iter().map(|h| json!(["tag", XDATA_HANDLE, h])));
    t.push(json!(["tag", XDATA_STRING, "ACAD_MTEXT_COLUMNS_END"]));
    if !manual {
        t.extend(defined_height_xdata(cols));
    }
    Value::Array(t)
}

fn defined_height_xdata(cols: &MColumns) -> Vec<Value> {
    vec![
        json!(["tag", XDATA_STRING, "ACAD_MTEXT_DEFINED_HEIGHT_BEGIN"]),
        json!(["tag", XDATA_INT, 46]),
        json!(["tag", XDATA_REAL, cols.defined_height]),
        json!(["tag", XDATA_STRING, "ACAD_MTEXT_DEFINED_HEIGHT_END"]),
    ]
}

/// `MText.preprocess_export` plus `set_column_xdata` and
/// `set_linked_columns_xdata` (DXF < R2018). `None`: do not export at all.
fn prepare_linked_columns(db: &mut EntityDb, id: Id, version: &str) -> Res<Option<Vec<Id>>> {
    let record = db.alive(id)?;
    if record.entity.dxftype != "MTEXT" || version >= DXF2018 {
        return Ok(Some(Vec::new()));
    }
    let Some(cols) = record.extra.columns.clone() else {
        return Ok(Some(Vec::new()));
    };
    if !cols.linked.iter().all(|&m| db.records[m].entity.alive) {
        return Ok(None);
    }
    let common: Vec<(String, Value)> = db.records[id]
        .entity
        .ns
        .ordered_items()
        .into_iter()
        .filter(|(k, _)| !matches!(k.as_str(), "handle" | "insert" | "rect_width" | "rect_height"))
        .collect();
    for &mtext in &cols.linked {
        for (key, value) in &common {
            db.alive_mut(mtext)?.entity.ns.set(key, value.clone()).map_err(ns_err)?;
        }
    }
    if cols.column_type == 0 {
        return Ok(Some(cols.linked));
    }
    let mut handles = Vec::new();
    for &mtext in &cols.linked {
        handles.push(db.handle_of(mtext)?.ok_or(PyErr::DxfStructureError)?);
    }
    let handles = match cols.linked_handles.as_ref().filter(|h| !h.is_empty()) {
        Some(h) => h.clone(),
        None => handles,
    };
    let xdata = column_xdata(&cols, &handles);
    let entity = &mut db.alive_mut(id)?.entity;
    entity.discard_xdata(MTEXT_COLUMN_APPID).map_err(|_| PyErr::Unsupported)?;
    entity.set_xdata(MTEXT_COLUMN_APPID, &xdata).map_err(|_| PyErr::Unsupported)?;
    let manual = cols.column_type == 2 && !cols.auto_height;
    for &mtext in &cols.linked {
        let entity = &mut db.alive_mut(mtext)?.entity;
        entity.discard_xdata(MTEXT_COLUMN_APPID).map_err(|_| PyErr::Unsupported)?;
        if !manual {
            let tags = Value::Array(defined_height_xdata(&cols));
            entity.set_xdata(MTEXT_COLUMN_APPID, &tags).map_err(|_| PyErr::Unsupported)?;
        }
    }
    Ok(Some(cols.linked))
}

fn export_entity_single(db: &mut EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    let start = out.len();
    export_entity_body(db, id, version, out)?;
    let Some(data) = db.records[id].extra.proxy_graphic.as_ref().filter(|d| !d.is_empty()) else {
        return Ok(());
    };
    if version <= DXF12 || out.len() == start {
        return Ok(());
    }
    let mut block = String::new();
    let code = if version < DXF2013 { PROXY_LENGTH_R2010 } else { PROXY_LENGTH_R2013 };
    line(&mut block, code, &data.len().to_string());
    for chunk in data.chunks(PROXY_CHUNK_SIZE) {
        let hex: String = chunk.iter().map(|b| format!("{b:02X}")).collect();
        line(&mut block, PROXY_GRAPHIC_DATA, &hex);
    }
    let text = out[start..].to_string();
    let lines: Vec<&str> = text.split('\n').collect();
    let mut at = lines.len();
    let mut seen_entity = false;
    for i in (0..lines.len().saturating_sub(1)).step_by(2) {
        if lines[i].trim() != "100" {
            continue;
        }
        if lines[i + 1] == "AcDbEntity" {
            seen_entity = true;
        } else if seen_entity {
            at = i;
            break;
        }
    }
    let offset: usize = lines[..at.min(lines.len())].iter().map(|l| l.len() + 1).sum();
    let offset = offset.min(text.len());
    out.truncate(start);
    out.push_str(&text[..offset]);
    out.push_str(&block);
    out.push_str(&text[offset..]);
    Ok(())
}

fn export_entity_body(db: &mut EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    let dxftype = db.alive(id)?.entity.dxftype.clone();
    let def = def_of(&dxftype).ok_or(PyErr::Unsupported)?;
    if version < def.min_version.as_str() {
        return Ok(());
    }
    if matches!(db.records[id].extra.obj, Some(Obj::Storage { .. })) {
        return crate::objects::export_storage(db, id, version, out);
    }
    if def.modeler {
        let extra = &db.records[id].extra;
        if extra.acis_skip {
            return Ok(());
        }
        if version >= DXF2013 {
            // `Body.sab` reads `doc.acdsdata`, which the stand-in document lacks
            if !db.has_doc {
                return if extra.binary_doc { Err(PyErr::AttributeError) } else { Ok(()) };
            }
        }
        if version < DXF2013 && extra.sat.is_empty() {
            return Ok(());
        }
    }
    if dxftype == "LEADER" && db.records[id].extra.vertices.len() < 2 {
        return Ok(());
    }
    if dxftype == "MPOLYGON" {
        let edges = db.records[id].extra.hatch.as_ref().map_or(false, |h| h.paths.iter().any(|p| matches!(p, crate::hatch::Path::Edges { .. })));
        if edges {
            return Ok(());
        }
    }
    if dxftype == "MLINE" {
        if db.records[id].extra.mline.len() < 2 {
            return Ok(());
        }
        let ns = &mut db.records[id].entity.ns;
        let flags = ns.get("flags", json!(0)).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
        ns.set("flags", json!(flags | MLINE_HAS_VERTICES)).map_err(ns_err)?;
    }
    if dxftype == "MESH" {
        let empty = db.records[id].extra.mesh.as_ref().map_or(true, |m| m.vertices.is_empty() || m.faces.is_empty());
        if empty {
            return Ok(());
        }
    }
    if dxftype == "LWPOLYLINE" && db.records[id].extra.lw.is_empty() {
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
    if dxftype == "ELLIPSE" {
        let ratio = db.records[id].entity.ns.attr("ratio").map_err(ns_err)?;
        let valid = ratio.as_f64().map(dxf_math::ellipse::is_valid_ratio).ok_or(PyErr::TypeError)?;
        if !valid {
            return Err(PyErr::AssertionError);
        }
    }
    let arc_dimtype = if dxftype == "ARC_DIMENSION" {
        let ns = &mut db.records[id].entity.ns;
        let original = int_attr(ns, "dimtype")?;
        let bits = if version > DXF2013 { 8 } else { 5 };
        ns.set("dimtype", json!((original & !0xF) | bits)).map_err(ns_err)?;
        Some(original)
    } else {
        None
    };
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
            "DIMENSION" => {
                let dimtype = write_dimension_head(ns, slot, version, out)?;
                if not_r12 {
                    write_dimension_body(ns, dimtype, version, out)?;
                }
            }
            "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" => {
                write_dimension_head(ns, slot, version, out)?;
                if dxftype == "ARC_DIMENSION" {
                    line(out, 100, "AcDbArcDimension");
                    let list = [
                        "defpoint2", "defpoint3", "defpoint4", "start_angle", "end_angle", "is_partial", "has_leader",
                        "leader_point1", "leader_point2",
                    ];
                    write_names(ns, &names(&list), version, out)?;
                } else {
                    line(out, 100, "AcDbRadialDimensionLarge");
                    write_names(ns, &names(&["chord_point", "override_center", "jog_point", "unknown2"]), version, out)?;
                }
            }
            "IMAGE" | "WIPEOUT" => {
                let boundary = db.records[id].extra.boundary.clone();
                let ns = &mut db.records[id].entity.ns;
                if dxftype == "WIPEOUT" {
                    ns.set("image_def_reactor_handle", json!("0")).map_err(ns_err)?;
                    ns.set("image_def_handle", json!("0")).map_err(ns_err)?;
                }
                ns.set("count_boundary_points", json!(boundary.len())).map_err(ns_err)?;
                let ns = &db.records[id].entity.ns;
                write_events(ns, &graphic_prefix(slot), version, out)?;
                line(out, 100, if dxftype == "IMAGE" { "AcDbRasterImage" } else { "AcDbWipeout" });
                write_names(
                    ns,
                    &names(&[
                        "class_version", "insert", "u_pixel", "v_pixel", "image_size", "image_def_handle", "flags",
                        "clipping", "brightness", "contrast", "fade", "image_def_reactor_handle",
                        "clipping_boundary_type", "count_boundary_points",
                    ]),
                    version,
                    out,
                )?;
                for [x, y] in &boundary {
                    line(out, IMAGE_BOUNDARY_CODE, &py_float_repr(*x));
                    line(out, IMAGE_BOUNDARY_CODE + 10, &py_float_repr(*y));
                }
                if version >= DXF2010 {
                    write_names(ns, &names(&["clip_mode"]), version, out)?;
                }
            }
            "BODY" | "REGION" | "3DSOLID" | "SURFACE" | "EXTRUDEDSURFACE" | "LOFTEDSURFACE" | "REVOLVEDSURFACE"
            | "SWEPTSURFACE" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                line(out, 100, "AcDbModelerGeometry");
                if version >= DXF2013 {
                    if ns.hasattr("version") {
                        write_names(ns, &names(&["version"]), version, out)?;
                    }
                    write_names(ns, &names(&["flags", "uid"]), version, out)?;
                } else {
                    write_names(ns, &names(&["version"]), version, out)?;
                    write_sat(&db.records[id].extra.sat, out);
                }
                if dxftype == "3DSOLID" && version > "AC1018" {
                    line(out, 100, "AcDb3dSolid");
                    write_names(ns, &names(&["history_handle"]), version, out)?;
                } else if dxftype.ends_with("SURFACE") {
                    line(out, 100, "AcDbSurface");
                    write_names(ns, &names(&["u_count", "v_count"]), version, out)?;
                    if dxftype != "SURFACE" {
                        write_surface_subclass(ns, &db.records[id].extra.matrices, &dxftype, version, out)?;
                    }
                }
            }
            "MESH" => {
                let data = db.records[id].extra.mesh.clone().unwrap_or_default();
                write_events(ns, &graphic_prefix(slot), version, out)?;
                line(out, 100, "AcDbSubDMesh");
                write_names(ns, &names(&["version", "blend_crease", "subdivision_levels"]), version, out)?;
                line(out, 92, &data.vertices.len().to_string());
                for [x, y, z] in &data.vertices {
                    line(out, 10, &py_float_repr(*x));
                    line(out, 20, &py_float_repr(*y));
                    line(out, 30, &py_float_repr(*z));
                }
                line(out, 93, &(data.faces.len() + data.faces.iter().map(Vec::len).sum::<usize>()).to_string());
                for face in &data.faces {
                    line(out, 90, &face.len().to_string());
                    for index in face {
                        line(out, 90, &index.to_string());
                    }
                }
                let edge_count = data.edges.len() / 2;
                line(out, 94, &edge_count.to_string());
                for index in &data.edges {
                    line(out, 90, &index.to_string());
                }
                line(out, 95, &data.creases.len().to_string());
                for i in 0..edge_count {
                    line(out, 140, &py_float_repr(f64::from(data.creases.get(i).copied().unwrap_or(0.0))));
                }
                line(out, 90, "0");
            }
            "PDFUNDERLAY" | "DWFUNDERLAY" | "DGNUNDERLAY" | "PDFREFERENCE" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                line(out, 100, "AcDbUnderlayReference");
                let head = ["underlay_def_handle", "insert", "scale_x", "scale_y", "scale_z", "rotation", "extrusion", "flags", "contrast", "fade"];
                write_names(ns, &names(&head), version, out)?;
                for [x, y] in &db.records[id].extra.boundary {
                    line(out, 11, &py_float_repr(*x));
                    line(out, 21, &py_float_repr(*y));
                }
            }
            "MULTILEADER" | "MLEADER" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                let mleader = db.records[id].extra.mleader.as_ref().ok_or(PyErr::Unsupported)?;
                mleader.write(ns, version, out)?;
            }
            "MLINE" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                line(out, 100, "AcDbMline");
                write_names(ns, &names(&["style_name", "style_handle", "scale_factor", "justification", "flags"]), version, out)?;
                let vertices = &db.records[id].extra.mline;
                line(out, 72, &vertices.len().to_string());
                write_names(ns, &names(&["style_element_count"]), version, out)?;
                let write_vertex = |out: &mut String, code: i32, v: &[f64; 3]| {
                    for (i, value) in v.iter().enumerate() {
                        line(out, code + 10 * i as i32, &py_float_repr(*value));
                    }
                };
                write_vertex(out, 10, &vertices[0].location);
                write_names(ns, &names(&["extrusion"]), version, out)?;
                for vertex in vertices {
                    write_vertex(out, 11, &vertex.location);
                    write_vertex(out, 12, &vertex.line_direction);
                    write_vertex(out, 13, &vertex.miter_direction);
                    for (line_params, fill_params) in vertex.line_params.iter().zip(&vertex.fill_params) {
                        line(out, 74, &line_params.len().to_string());
                        for p in line_params {
                            line(out, 41, &py_float_repr(*p));
                        }
                        line(out, 75, &fill_params.len().to_string());
                        for p in fill_params {
                            line(out, 42, &py_float_repr(*p));
                        }
                    }
                }
            }
            "OLE2FRAME" | "ACAD_PROXY_ENTITY" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                if let Some(raw) = &db.records[id].extra.raw {
                    out.push_str(&write_items(raw));
                }
            }
            "LEADER" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                line(out, 100, "AcDbLeader");
                let head = ["dimstyle", "has_arrowhead", "path_type", "annotation_type", "hookline_direction", "has_hookline", "text_height", "text_width"];
                write_names(ns, &names(&head), version, out)?;
                let vertices = db.records[id].extra.vertices.clone();
                line(out, 76, &vertices.len().to_string());
                for vertex in &vertices {
                    for (i, value) in vertex.iter().enumerate() {
                        line(out, 10 + 10 * i as i32, &py_float_repr(*value));
                    }
                }
                let tail = ["block_color", "annotation_handle", "normal_vector", "horizontal_direction", "leader_offset_block_ref", "leader_offset_annotation_placement"];
                write_names(ns, &names(&tail), version, out)?;
            }
            "SPLINE" | "HELIX" => {
                let data = db.records[id].extra.spline.clone().unwrap_or_default();
                write_events(ns, &graphic_prefix(slot), version, out)?;
                line(out, 100, "AcDbSpline");
                write_names(ns, &names(&["extrusion", "flags", "degree"]), version, out)?;
                line(out, 72, &data.knots.len().to_string());
                line(out, 73, &data.control_points.len().to_string());
                line(out, 74, &data.fit_points.len().to_string());
                let tail = names(&[
                    "knot_tolerance",
                    "control_point_tolerance",
                    "fit_tolerance",
                    "start_tangent",
                    "end_tangent",
                ]);
                write_names(ns, &tail, version, out)?;
                for value in &data.knots {
                    line(out, 40, &py_float_repr(*value));
                }
                for value in &data.weights {
                    line(out, 41, &py_float_repr(*value));
                }
                for (code, points) in [(10, &data.control_points), (11, &data.fit_points)] {
                    for [x, y, z] in points {
                        line(out, code, &py_float_repr(*x));
                        line(out, code + 10, &py_float_repr(*y));
                        line(out, code + 20, &py_float_repr(*z));
                    }
                }
                if dxftype == "HELIX" {
                    line(out, 100, "AcDbHelix");
                    let helix = [
                        "major_release_number", "maintenance_release_number", "axis_base_point", "start_point",
                        "axis_vector", "radius", "turns", "turn_height", "handedness", "constrain",
                    ];
                    write_names(ns, &names(&helix), version, out)?;
                }
            }
            "LWPOLYLINE" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                line(out, 100, "AcDbPolyline");
                line(out, 90, &db.records[id].extra.lw.len().to_string());
                write_names(ns, &names(&["flags", "const_width", "elevation", "thickness"]), version, out)?;
                for [x, y, start_width, end_width, bulge] in &db.records[id].extra.lw {
                    line(out, 10, &py_float_repr(*x));
                    line(out, 20, &py_float_repr(*y));
                    if *start_width != 0.0 || *end_width != 0.0 {
                        line(out, 40, &py_float_repr(*start_width));
                        line(out, 41, &py_float_repr(*end_width));
                    }
                    if *bulge != 0.0 {
                        line(out, 42, &py_float_repr(*bulge));
                    }
                }
                write_names(ns, &names(&["extrusion"]), version, out)?;
            }
            "ATTRIB" | "ATTDEF" => {
                let attdef = dxftype == "ATTDEF";
                write_events(ns, &graphic_prefix(slot), version, out)?;
                if not_r12 {
                    line(out, 100, "AcDbText");
                }
                let text = if attdef {
                    names(&[
                        "insert", "height", "text", "thickness", "rotation", "oblique", "style", "width",
                        "text_generation_flag", "halign", "align_point", "extrusion",
                    ])
                } else {
                    names(&[
                        "insert", "height", "text", "thickness", "rotation", "oblique", "style", "width", "halign",
                        "align_point", "text_generation_flag", "extrusion",
                    ])
                };
                write_names(ns, &text, version, out)?;
                if not_r12 {
                    line(out, 100, if attdef { "AcDbAttributeDefinition" } else { "AcDbAttribute" });
                }
                let attrib = if attdef {
                    names(&["prompt", "tag", "flags", "field_length", "valign", "lock_position"])
                } else {
                    names(&["tag", "flags", "field_length", "valign", "lock_position"])
                };
                write_names(ns, &attrib, version, out)?;
                if version >= DXF2018 {
                    write_attrib_2018(db, id, version, out)?;
                }
            }
            "VIEWPORT" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                if !not_r12 {
                    write_names(ns, &names(&["center", "width", "height", "status", "id"]), version, out)?;
                    write_viewport_mview(ns, &db.records[id].extra.frozen, out)?;
                } else {
                    line(out, 100, "AcDbViewport");
                    let first = names(&[
                        "center", "width", "height", "status", "id", "view_center_point", "snap_base_point",
                        "snap_spacing", "grid_spacing", "view_direction_vector", "view_target_point",
                        "perspective_lens_length", "front_clip_plane_z_value", "back_clip_plane_z_value",
                        "view_height", "snap_angle", "view_twist_angle", "circle_zoom",
                    ]);
                    write_names(ns, &first, version, out)?;
                    let frozen = &db.records[id].extra.frozen;
                    for name in frozen {
                        if let Some(handle) = db.layer_handles.get(&name.to_lowercase()) {
                            line(out, FROZEN_LAYER_GROUP_CODE, handle);
                        }
                    }
                    let rest = names(&[
                        "flags", "clipping_boundary_handle", "plot_style_name", "render_mode", "ucs_per_viewport",
                        "ucs_icon", "ucs_origin", "ucs_x_axis", "ucs_y_axis", "ucs_handle", "base_ucs_handle",
                        "ucs_ortho_type", "elevation", "shade_plot_mode", "grid_frequency", "background_handle",
                        "shade_plot_handle", "visual_style_handle", "default_lighting_flag", "default_lighting_type",
                        "view_brightness", "view_contrast", "ambient_light_color_1", "ambient_light_color_2",
                        "ambient_light_color_3", "sun_handle", "ref_vp_object_1", "ref_vp_object_2",
                        "ref_vp_object_3", "ref_vp_object_4",
                    ]);
                    write_names(ns, &rest, version, out)?;
                }
            }
            "MTEXT" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                line(out, 100, "AcDbMText");
                let first = names(&["insert", "char_height", "width", "defined_height", "attachment_point", "flow_direction"]);
                write_names(ns, &first, version, out)?;
                write_mtext_content(db.records[id].extra.text.as_deref().unwrap_or(""), out);
                let rest = names(&[
                    "style",
                    "extrusion",
                    "text_direction",
                    "rect_width",
                    "rect_height",
                    "rotation",
                    "line_spacing_style",
                    "line_spacing_factor",
                    "box_fill_scale",
                    "bg_fill",
                    "bg_fill_color",
                    "bg_fill_true_color",
                    "bg_fill_color_name",
                    "bg_fill_transparency",
                ]);
                write_names(ns, &rest, version, out)?;
                if let Some(cols) = db.records[id].extra.columns.as_ref().filter(|c| c.column_type != 0) {
                    if version >= DXF2018 {
                        write_embedded_columns(ns, cols, out)?;
                    }
                }
            }
            "MPOLYGON" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                let record = &mut db.records[id];
                let ns = &record.entity.ns;
                let hatch = record.extra.hatch.as_mut().ok_or(PyErr::Unsupported)?;
                line(out, 100, "AcDbMPolygon");
                write_names(ns, &names(&["version", "elevation", "extrusion", "pattern_name", "solid_fill"]), version, out)?;
                hatch.write_paths(true, version, out)?;
                write_names(ns, &names(&["pattern_type"]), version, out)?;
                let solid = ns.get("solid_fill", json!(0)).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
                if solid == 0 {
                    write_names(ns, &names(&["pattern_angle", "pattern_scale", "pattern_double"]), version, out)?;
                }
                write_names(ns, &names(&["annotated_boundary", "pixel_size"]), version, out)?;
                if solid == 0 {
                    let lines = hatch.pattern.as_deref().unwrap_or(&[]);
                    if lines.is_empty() {
                        line(out, 78, "0");
                    }
                    Hatch::write_pattern_lines(lines, out);
                }
                if version > "AC1015" {
                    write_names(ns, &names(&["fill_color"]), version, out)?;
                }
                write_names(ns, &names(&["offset_vector", "degenerated_loops"]), version, out)?;
                hatch.write_mpolygon_gradient(version, out);
            }
            "HATCH" => {
                write_events(ns, &graphic_prefix(slot), version, out)?;
                let record = &mut db.records[id];
                let ns = &record.entity.ns;
                let hatch = record.extra.hatch.as_mut().ok_or(PyErr::Unsupported)?;
                line(out, 100, "AcDbHatch");
                let first = names(&["elevation", "extrusion", "pattern_name", "solid_fill", "associative"]);
                write_names(ns, &first, version, out)?;
                hatch.write_paths(false, version, out)?;
                write_names(ns, &names(&["hatch_style", "pattern_type"]), version, out)?;
                if let Some(lines) = &hatch.pattern {
                    write_names(ns, &names(&["pattern_angle", "pattern_scale", "pattern_double"]), version, out)?;
                    Hatch::write_pattern_lines(lines, out);
                }
                write_names(ns, &names(&["pixel_size"]), version, out)?;
                hatch.write_seeds(out);
                hatch.write_gradient(version, out);
            }
            _ => return Err(PyErr::Unsupported),
        }
    }
    if let Some(original) = arc_dimtype {
        db.records[id].entity.ns.set("dimtype", json!(original)).map_err(ns_err)?;
    }
    write_tail(db, id, version, out)
}

/// `Viewport.dxftags`: the R12 MVIEW XDATA block.
fn write_viewport_mview(ns: &Namespace, frozen: &[String], out: &mut String) -> Res<()> {
    let flags = int_attr(ns, "flags")?;
    let flag = |bit: i64| if flags & bit != 0 { "1" } else { "0" };
    let attr = |name: &str| ns.attr(name).map_err(ns_err);
    let vertex = |name: &str, out: &mut String| -> Res<()> {
        let Value::Array(point) = attr(name)? else { return Err(PyErr::Unsupported) };
        for (i, c) in point.iter().enumerate() {
            line(out, 1010 + 10 * i as i32, &py_float_repr(c.as_f64().ok_or(PyErr::Unsupported)?));
        }
        Ok(())
    };
    let component = |name: &str, index: usize| -> Res<String> {
        let Value::Array(point) = attr(name)? else { return Err(PyErr::Unsupported) };
        Ok(py_float_repr(point.get(index).and_then(Value::as_f64).ok_or(PyErr::Unsupported)?))
    };
    line(out, 1001, "ACAD");
    line(out, 1000, "MVIEW");
    line(out, 1002, "{");
    line(out, 1070, "16");
    vertex("view_target_point", out)?;
    vertex("view_direction_vector", out)?;
    line(out, 1040, &value_text(&attr("view_twist_angle")?)?);
    line(out, 1040, &value_text(&attr("view_height")?)?);
    line(out, 1040, &component("view_center_point", 0)?);
    line(out, 1040, &component("view_center_point", 1)?);
    line(out, 1040, &value_text(&attr("perspective_lens_length")?)?);
    line(out, 1040, &value_text(&attr("front_clip_plane_z_value")?)?);
    line(out, 1040, &value_text(&attr("back_clip_plane_z_value")?)?);
    line(out, 1070, &value_text(&attr("render_mode")?)?);
    line(out, 1070, &value_text(&attr("circle_zoom")?)?);
    line(out, 1070, flag(VSF_FAST_ZOOM));
    line(out, 1070, &value_text(&attr("ucs_icon")?)?);
    line(out, 1070, flag(VSF_SNAP_MODE));
    line(out, 1070, flag(VSF_GRID_MODE));
    line(out, 1070, flag(VSF_ISOMETRIC_SNAP_STYLE));
    line(out, 1070, "0");
    line(out, 1040, &value_text(&attr("snap_angle")?)?);
    line(out, 1040, &component("snap_base_point", 0)?);
    line(out, 1040, &component("snap_base_point", 1)?);
    line(out, 1040, &component("snap_spacing", 0)?);
    line(out, 1040, &component("snap_spacing", 1)?);
    line(out, 1040, &component("grid_spacing", 0)?);
    line(out, 1040, &component("grid_spacing", 1)?);
    line(out, 1070, flag(VSF_HIDE_PLOT_MODE));
    line(out, 1002, "{");
    for name in frozen {
        line(out, 1003, name);
    }
    line(out, 1002, "}");
    line(out, 1002, "}");
    Ok(())
}

/// `export_mtext_content` on the `chunks` of `text`.
fn write_mtext_content(text: &str, out: &mut String) {
    let mut chunks = split_mtext(&text.replace('\r', "").replace('\n', "\\P"));
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    let tail = chunks.pop().unwrap_or_default();
    for chunk in chunks {
        line(out, 3, &chunk);
    }
    line(out, 1, &tail);
}

const EMBEDDED_OBJ_MARKER: i32 = 101;

/// Names of the embedded MTEXT export, before and after the content.
const EMBEDDED_FIRST: [&str; 6] = ["insert", "char_height", "width", "defined_height", "attachment_point", "flow_direction"];
const EMBEDDED_REST: [&str; 14] = [
    "style",
    "extrusion",
    "text_direction",
    "rect_width",
    "rect_height",
    "rotation",
    "line_spacing_style",
    "line_spacing_factor",
    "box_fill_scale",
    "bg_fill",
    "bg_fill_color",
    "bg_fill_true_color",
    "bg_fill_color_name",
    "bg_fill_transparency",
];

/// `EmbeddedMText.set_required_dxf_attributes`.
fn set_required_embedded(ns: &mut Namespace) -> Res<()> {
    let required = [
        ("insert", json!([0.0, 0.0, 0.0])),
        ("char_height", json!(2.5)),
        ("width", json!(0.0)),
        ("defined_height", json!(0.0)),
        ("attachment_point", json!(1)),
        ("flow_direction", json!(5)),
        ("style", json!("Standard")),
        ("line_spacing_style", json!(1)),
        ("line_spacing_factor", json!(1.0)),
    ];
    for (key, default) in required {
        if !ns.hasattr(key) {
            ns.set(key, default).map_err(ns_err)?;
        }
    }
    Ok(())
}

/// `BaseAttrib.export_dxf_r2018_features`.
fn write_attrib_2018(db: &mut EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    let record = &mut db.records[id];
    let ns = &record.entity.ns;
    let attribute_type = ns.attr("attribute_type").map_err(ns_err)?;
    line(out, 71, &value_text(&attribute_type)?);
    line(out, 72, "0");
    if ns.hasattr("align_point") {
        let Value::Array(point) = ns.attr("align_point").map_err(ns_err)? else {
            return Err(PyErr::Unsupported);
        };
        for (i, c) in point.iter().enumerate() {
            let x = c.as_f64().ok_or(PyErr::Unsupported)?;
            line(out, 11 + 10 * i as i32, &py_float_repr(x));
        }
    }
    if let Some(xrecord) = record.extra.xrecord.as_ref().filter(|x| !x.is_empty()) {
        out.push_str(&write_items(xrecord));
    }
    if let Some(embedded) = record.extra.embedded.as_mut() {
        line(out, EMBEDDED_OBJ_MARKER, "Embedded Object");
        set_required_embedded(&mut embedded.ns)?;
        write_names(&embedded.ns, &names(&EMBEDDED_FIRST), version, out)?;
        write_mtext_content(&embedded.text, out);
        write_names(&embedded.ns, &names(&EMBEDDED_REST), version, out)?;
    }
    Ok(())
}

/// `split_mtext_string`: chunks of at most 250 characters, never ending in
/// '^' (a full chunk hands that character to the next one).
fn split_mtext(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut chunks = Vec::new();
    let mut pos = 0;
    loop {
        let end = (pos + MTEXT_CHUNK_SIZE).min(chars.len());
        let chunk = &chars[pos.min(chars.len())..end];
        if chunk.is_empty() {
            return chunks;
        }
        if chunk.len() < MTEXT_CHUNK_SIZE {
            chunks.push(chunk.iter().collect());
            return chunks;
        }
        pos += MTEXT_CHUNK_SIZE;
        if chunk[chunk.len() - 1] == '^' {
            pos -= 1;
            chunks.push(chunk[..chunk.len() - 1].iter().collect());
        } else {
            chunks.push(chunk.iter().collect());
        }
    }
}

/// XDATA is written at the end of the entity.
pub(crate) fn write_tail(db: &EntityDb, id: Id, _version: &str, out: &mut String) -> Res<()> {
    for (_, group) in &db.records[id].entity.xdata {
        out.push_str(&write_items(group));
    }
    Ok(())
}
