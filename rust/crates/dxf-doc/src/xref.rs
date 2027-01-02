//! `ezdxf.xref` (Loader, registry, resource mapping, conflict policies) for
//! the entity types the upstream tests exercise: table entries, block layouts,
//! paperspace layouts with viewports (UCS, VISUALSTYLE, SUN), MATERIAL,
//! MLINESTYLE, MLEADERSTYLE, IMAGE / WIPEOUT / UNDERLAY (+ definitions and
//! variables), MLINE, MULTILEADER, DIMENSION (geometry block copied) and the
//! usual graphic entities.
//!
//! Also ported: MTEXT with R2000 linked columns, extension dictionaries and
//! the DIMENSION geometry transform (own `insert` / extrusion).
//!
//! Not ported: GROUP objects (oracle `xref.py` only has a TODO; a loaded
//! GROUP is not transferred, same here) and classes.

use crate::drawing::{required_dict_pub, Drawing, Layout};
use crate::entities;
use crate::entitydb::{ns_err, EntityDb, Id, Kind, Obj, Record, Res};
use crate::layout_core;
use crate::objects::{dict_add, dict_entries, new_object};
use crate::pyval::{PyErr, PyVal};
use crate::xref_more::{copy_settings, create_image_reactor, is_underlay, Mapper, DEFINITIONS, MORE_GRAPHICS};
use crate::tables::{BLOCK_RECORD, DIMSTYLE, LAYER, LTYPE, STYLE};
use dxf_codec::tag::TagValue;
use dxf_codec::text::CompiledItem;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const APPID: usize = 2;
const NO_BLOCK: &str = "0";
const MODEL: &str = "MODEL";
const STYLE_HANDLE_CODE: i32 = 340;
const XDATA_HANDLE_CODE: i32 = 1005;
const XDATA_LAYER_CODE: i32 = 1003;
const HARD_OWNER_CODES: std::ops::Range<i32> = 360..370;
const TRANSLATABLE_POINTER_CODES: [std::ops::Range<i32>; 4] = [330..370, 390..400, 480..482, 1005..1006];
const DEFAULT_LINETYPES: [&str; 3] = ["CONTINUOUS", "BYLAYER", "BYBLOCK"];
const MATERIAL_SYSTEM: [&str; 3] = ["GLOBAL", "BYLAYER", "BYBLOCK"];
const STANDARD: &str = "STANDARD";
const DIM_LINETYPE_ATTRIBS: [&str; 3] = ["dimltype", "dimltex1", "dimltex2"];
const MLEADER_STYLE_HANDLE_ATTRIBS: [&str; 4] =
    ["leader_linetype_handle", "arrow_head_handle", "text_style_handle", "block_record_handle"];

pub const ACAD_MATERIAL: &str = "ACAD_MATERIAL";
pub const ACAD_MLINESTYLE: &str = "ACAD_MLINESTYLE";
const MLEADER_HANDLE_ATTRIBS: [&str; 5] =
    ["style_handle", "leader_linetype_handle", "arrow_head_handle", "text_style_handle", "block_record_handle"];
pub const ACAD_MLEADERSTYLE: &str = "ACAD_MLEADERSTYLE";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    Keep,
    XrefPrefix,
    NumPrefix,
}

/// Graphic entities without a resource beyond layer, linetype and material.
const PLAIN_GRAPHICS: [&str; 13] = [
    "LINE", "POINT", "CIRCLE", "ARC", "ELLIPSE", "SOLID", "TRACE", "3DFACE", "SHAPE", "LWPOLYLINE", "VERTEX", "SEQEND",
    "POLYLINE",
];
const TEXT_LIKE: [&str; 4] = ["TEXT", "ATTRIB", "ATTDEF", "MTEXT"];
/// Graphic entities with a DIMSTYLE reference.
const DIM_STYLED: [&str; 2] = ["LEADER", "TOLERANCE"];

enum Command {
    Resources(Vec<Id>),
    Entities(Vec<Id>, Id),
    Block(Id),
    /// Source LAYOUT object, source block record, source content.
    Paperspace(Id, Id, Vec<Id>),
}

const UCS: usize = 5;
const PAPER_SPACE: &str = "*Paper_Space";
const LAYOUT_DICT: &str = "ACAD_LAYOUT";
const VISUALSTYLE_DICT: &str = "ACAD_VISUALSTYLE";
const VIEWPORT_REGISTERED_HANDLES: [&str; 6] =
    ["ucs_handle", "base_ucs_handle", "visual_style_handle", "background_handle", "shade_plot_handle", "sun_handle"];
const VIEWPORT_MAPPED_HANDLES: [&str; 5] =
    ["clipping_boundary_handle", "ucs_handle", "base_ucs_handle", "visual_style_handle", "sun_handle"];

fn layout_error() -> PyErr {
    PyErr::Named("LayoutError")
}

fn internal_error() -> PyErr {
    PyErr::Named("InternalError")
}

pub struct Loader {
    policy: ConflictPolicy,
    sdoc_filename: Option<String>,
    commands: Vec<Command>,
}

fn unsupported<T>() -> Res<T> {
    Err(PyErr::Unsupported)
}

fn entity_error() -> PyErr {
    PyErr::Named("EntityError")
}

fn table_entry_error() -> PyErr {
    PyErr::Named("DXFTableEntryError")
}

fn str_of(value: Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s),
        _ => None,
    }
}

/// `entity.dxf.get(key)`: `None` if the attribute is not set.
fn opt_str(db: &EntityDb, id: Id, key: &str) -> Res<Option<String>> {
    Ok(str_of(db.alive(id)?.entity.ns.get(key, Value::Null).map_err(ns_err)?))
}

/// `entity.dxf.<key>`: falls back to the DXF default.
fn attr_str(db: &EntityDb, id: Id, key: &str) -> Res<String> {
    Ok(str_of(db.alive(id)?.entity.ns.attr(key).map_err(ns_err)?).unwrap_or_default())
}

/// `entity.extension_dict.dictionary`: resolved in memory, or by handle for a
/// loaded entity (second loading stage).
fn extension_dict(db: &EntityDb, id: Id) -> Option<Id> {
    let record = &db.records[id];
    let dict = match (&record.extra.xdict, &record.xdict) {
        (Some(dict), _) => Some(*dict),
        (None, Some(handle)) => db.get(handle),
        _ => None,
    };
    dict.filter(|&d| db.records[d].entity.alive)
}

fn handle_str(db: &EntityDb, id: Id) -> Res<String> {
    db.handle_of(id)?.ok_or(PyErr::AssertionError)
}

fn is_hard_owned(entity: &dxf_entity::entity::Entity) -> bool {
    match entity.ns.attr("hard_owned") {
        Ok(Value::Bool(b)) => b,
        Ok(Value::Number(n)) => n.as_i64().is_some_and(|n| n != 0),
        _ => false,
    }
}

/// Group code 1005 handles of the `DSTYLE` override list in the ACAD XDATA.
fn dstyle_handles(tags: &[CompiledItem]) -> Vec<String> {
    let is_dstyle = |item: &CompiledItem| matches!(item, CompiledItem::Tag(t) if t.code == 1000 && matches!(&t.value, TagValue::Str(s) if s == "DSTYLE"));
    let Some(start) = tags.iter().position(is_dstyle) else { return Vec::new() };
    tags[start + 1..]
        .iter()
        .filter_map(|item| match item {
            CompiledItem::Tag(t) if t.code == XDATA_HANDLE_CODE => match &t.value {
                TagValue::Str(s) => Some(s.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn upper(name: &str) -> String {
    name.to_uppercase()
}

fn pystr(name: &str) -> PyVal {
    PyVal::Str(name.to_string())
}

/// Style handle (tag 340) of a complex linetype pattern, "0" if absent.
fn pattern_style_handle(record: &Record) -> String {
    for item in record.pattern.iter().flatten() {
        if let CompiledItem::Tag(tag) = item {
            if let (STYLE_HANDLE_CODE, TagValue::Str(s)) = (tag.code, &tag.value) {
                return s.clone();
            }
        }
    }
    "0".to_string()
}

fn set_pattern_style_handle(record: &mut Record, handle: &str) {
    for item in record.pattern.iter_mut().flatten() {
        if let CompiledItem::Tag(tag) = item {
            if tag.code == STYLE_HANDLE_CODE {
                tag.value = TagValue::Str(handle.to_string());
                return;
            }
        }
    }
}

// -- collections (ObjectCollection) -------------------------------------------------

fn collection_dict(doc: &mut Drawing, dict_name: &str) -> Res<Id> {
    required_dict_pub(&mut doc.tables.db, doc.rootdict, dict_name)
}

/// `ObjectCollection.get`: case-insensitive name lookup, the entry handle.
pub fn collection_get(doc: &mut Drawing, dict_name: &str, name: &str) -> Res<Option<Id>> {
    let dict = collection_dict(doc, dict_name)?;
    let lower = name.to_lowercase();
    let handle =
        dict_entries(&mut doc.tables.db, dict)?.iter().find(|(k, _)| k.to_lowercase() == lower).map(|(_, h)| h.clone());
    Ok(handle.and_then(|h| doc.tables.db.get(&h)))
}

pub fn collection_len(doc: &mut Drawing, dict_name: &str) -> Res<usize> {
    let dict = collection_dict(doc, dict_name)?;
    Ok(dict_entries(&mut doc.tables.db, dict)?.len())
}

/// `ObjectCollection.new` for MATERIAL, MLINESTYLE and MLEADERSTYLE.
pub fn collection_new(doc: &mut Drawing, dict_name: &str, dxftype: &str, name: &str) -> Res<Id> {
    if collection_get(doc, dict_name, name)?.is_some() {
        return Err(PyErr::DxfValueError);
    }
    let dict = collection_dict(doc, dict_name)?;
    let owner = doc.tables.db.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
    let id = new_object(
        &mut doc.tables.db,
        &mut doc.objects,
        dxftype,
        &[("name", json!(name)), ("owner", json!(owner.clone()))],
    )?;
    doc.tables.db.alive_mut(id)?.entity.reactors.insert(owner);
    dict_add(&mut doc.tables.db, dict, name, id)?;
    Ok(id)
}

/// `objects.add_xrecord(owner_handle)`: stored in the OBJECTS section only.
pub fn add_owned_xrecord(doc: &mut Drawing, owner: Id, tags: Vec<CompiledItem>) -> Res<Id> {
    let handle = handle_str(&doc.tables.db, owner)?;
    let id = new_object(&mut doc.tables.db, &mut doc.objects, "XRECORD", &[("owner", json!(handle))])?;
    doc.tables.db.alive_mut(id)?.extra.obj = Some(Obj::Xrecord(tags));
    Ok(id)
}

/// `entity.new_extension_dict()` followed by `add_xrecord(name)` / `add_dictionary_var(name, value)`.
pub fn add_xdict_entry(doc: &mut Drawing, entity: Id, name: &str, xrecord: Option<Vec<CompiledItem>>, var: Option<&str>) -> Res<()> {
    if doc.tables.db.alive(entity)?.extra.xdict.is_none() {
        layout_core::new_extension_dict(&mut doc.tables.db, &mut doc.objects, entity)?;
    }
    if let Some(tags) = xrecord {
        let object = layout_core::xdict_add(&mut doc.tables.db, &mut doc.objects, entity, name, "xrecord")?;
        doc.tables.db.alive_mut(object)?.extra.obj = Some(Obj::Xrecord(tags));
    }
    if let Some(value) = var {
        let dict = doc.tables.db.alive(entity)?.extra.xdict.ok_or(PyErr::AttributeError)?;
        let owner = handle_str(&doc.tables.db, dict)?;
        let object = new_object(&mut doc.tables.db, &mut doc.objects, "DICTIONARYVAR", &[("owner", json!(owner)), ("value", json!(value))])?;
        dict_add(&mut doc.tables.db, dict, name, object)?;
    }
    Ok(())
}

/// `entity.get_extension_dict().add_dictionary(name)` (hard owned) holding one
/// DICTIONARYVAR `var` = `value`.
pub fn add_xdict_sub_dictionary(doc: &mut Drawing, entity: Id, name: &str, var: &str, value: &str) -> Res<()> {
    let xdict = doc.tables.db.alive(entity)?.extra.xdict.ok_or(PyErr::AttributeError)?;
    let owner = handle_str(&doc.tables.db, xdict)?;
    let sub = new_object(&mut doc.tables.db, &mut doc.objects, "DICTIONARY", &[("owner", json!(owner)), ("hard_owned", json!(true))])?;
    dict_add(&mut doc.tables.db, xdict, name, sub)?;
    let sub_handle = handle_str(&doc.tables.db, sub)?;
    let object = new_object(&mut doc.tables.db, &mut doc.objects, "DICTIONARYVAR", &[("owner", json!(sub_handle)), ("value", json!(value))])?;
    dict_add(&mut doc.tables.db, sub, var, object)
}

/// `MLineStyle.elements.append(offset)`: color 0, linetype BYLAYER.
pub fn mline_append_element(doc: &mut Drawing, id: Id, offset: f64) -> Res<()> {
    match &mut doc.tables.db.alive_mut(id)?.extra.obj {
        Some(Obj::MLine(elements)) => {
            elements.push([TagValue::Float(offset), TagValue::Int(0), TagValue::Str("BYLAYER".to_string())]);
            Ok(())
        }
        _ => unsupported(),
    }
}

// -- registry -------------------------------------------------------------------------

#[derive(Default)]
struct Registry {
    /// Layout key -> (source handle, source entity) in registration order.
    blocks: Vec<(String, Vec<(String, Id)>)>,
    appids: Vec<String>,
}

impl Registry {
    fn new() -> Self {
        Self { blocks: vec![(NO_BLOCK.to_string(), Vec::new())], appids: Vec::new() }
    }

    fn add_entity(&mut self, sdoc: &Drawing, id: Id, key: &str) -> Res<()> {
        let handle = handle_str(&sdoc.tables.db, id)?;
        let pos = match self.blocks.iter().position(|(k, _)| k == key) {
            Some(pos) => pos,
            None => {
                self.blocks.push((key.to_string(), Vec::new()));
                self.blocks.len() - 1
            }
        };
        if self.blocks[pos].1.iter().any(|(h, _)| *h == handle) {
            return Ok(());
        }
        self.blocks[pos].1.push((handle, id));
        self.register(sdoc, id)
    }

    fn add_handle(&mut self, sdoc: &Drawing, handle: Option<String>) -> Res<()> {
        let Some(handle) = handle.filter(|h| h != "0") else { return Ok(()) };
        let Some(id) = sdoc.tables.db.get(&handle) else { return Ok(()) };
        if layout_core::is_graphic_entity(&sdoc.tables.db, id) {
            return Err(entity_error());
        }
        self.add_entity(sdoc, id, NO_BLOCK)
    }

    fn add_table_entry(&mut self, sdoc: &Drawing, idx: usize, name: &str) -> Res<()> {
        if let Ok(ids) = sdoc.tables.get(idx, &pystr(name)) {
            self.add_entity(sdoc, ids[0], NO_BLOCK)?;
        }
        Ok(())
    }

    fn add_layer(&mut self, sdoc: &Drawing, name: &str) -> Res<()> {
        if name == "0" {
            return Ok(());
        }
        self.add_table_entry(sdoc, LAYER, name)
    }

    fn add_linetype(&mut self, sdoc: &Drawing, name: &str) -> Res<()> {
        if DEFAULT_LINETYPES.contains(&upper(name).as_str()) {
            return Ok(());
        }
        self.add_table_entry(sdoc, LTYPE, name)
    }

    fn add_block_name(&mut self, sdoc: &Drawing, name: &str) -> Res<()> {
        self.add_table_entry(sdoc, BLOCK_RECORD, name)
    }

    fn register(&mut self, sdoc: &Drawing, id: Id) -> Res<()> {
        let db = &sdoc.tables.db;
        let record = db.alive(id)?;
        for (appid, _) in &record.entity.xdata {
            let appid = upper(appid);
            if !self.appids.contains(&appid) {
                self.appids.push(appid);
            }
        }
        let owned: Vec<String> = record
            .entity
            .appdata
            .iter()
            .flat_map(|(_, tags)| tags.iter())
            .filter_map(|item| match item {
                CompiledItem::Tag(tag) if HARD_OWNER_CODES.contains(&tag.code) => match &tag.value {
                    TagValue::Str(s) => Some(s.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        for handle in owned {
            self.add_handle(sdoc, Some(handle))?;
        }
        let dxftype = record.entity.dxftype.clone();
        if layout_core::is_graphic_entity(db, id) {
            let text_like = TEXT_LIKE.contains(&dxftype.as_str());
            let dim_styled = DIM_STYLED.contains(&dxftype.as_str());
            let more = MORE_GRAPHICS.contains(&dxftype.as_str()) || dxftype == "VIEWPORT";
            let mleader = matches!(dxftype.as_str(), "MULTILEADER" | "MLEADER");
            let dimension = dxftype == "DIMENSION";
            if !(text_like || dim_styled || more || mleader || dimension || dxftype == "HATCH" || dxftype == "INSERT" || PLAIN_GRAPHICS.contains(&dxftype.as_str())) {
                return unsupported();
            }
            match dxftype.as_str() {
                "MULTILEADER" | "MLEADER" => {
                    for key in MLEADER_HANDLE_ATTRIBS {
                        self.add_handle(sdoc, opt_str(db, id, key)?)?;
                    }
                    if let Some(m) = &record.extra.mleader {
                        for (_, handle) in &m.arrow_heads {
                            self.add_handle(sdoc, Some(handle.clone()))?;
                        }
                        if let Some(mtext) = &m.context.mtext {
                            self.add_handle(sdoc, Some(mtext.style_handle.clone()))?;
                        }
                        if let Some(block) = &m.context.block {
                            self.add_handle(sdoc, block.block_record_handle.clone())?;
                        }
                    }
                }
                "IMAGE" => {
                    let def = opt_str(db, id, "image_def_handle")?;
                    if def.as_deref().and_then(|h| db.get(h)).is_some_and(|d| db.records[d].entity.dxftype == "IMAGEDEF") {
                        self.add_handle(sdoc, def)?;
                    }
                }
                "MLINE" => self.add_handle(sdoc, opt_str(db, id, "style_handle")?)?,
                t if is_underlay(t) => {
                    let def = opt_str(db, id, "underlay_def_handle")?;
                    if def.as_deref().and_then(|h| db.get(h)).is_some_and(|d| DEFINITIONS.contains(&db.records[d].entity.dxftype.as_str())) {
                        self.add_handle(sdoc, def)?;
                    }
                }
                _ => {}
            }
            if dim_styled {
                self.add_table_entry(sdoc, DIMSTYLE, &attr_str(db, id, "dimstyle")?)?;
            }
            self.add_layer(sdoc, &attr_str(db, id, "layer")?)?;
            self.add_linetype(sdoc, &attr_str(db, id, "linetype")?)?;
            self.add_handle(sdoc, opt_str(db, id, "material_handle")?)?;
            if dxftype == "VIEWPORT" {
                for layer_name in &record.extra.frozen {
                    self.add_layer(sdoc, layer_name)?;
                }
                // the clipping boundary is a graphic entity and must not be registered here
                for key in VIEWPORT_REGISTERED_HANDLES {
                    self.add_handle(sdoc, opt_str(db, id, key)?)?;
                }
            }
            if dimension {
                self.add_table_entry(sdoc, DIMSTYLE, &attr_str(db, id, "dimstyle")?)?;
                let geometry = attr_str(db, id, "geometry")?;
                if sdoc.tables.has(BLOCK_RECORD, &PyVal::Str(geometry.clone()))? {
                    self.add_block_name(sdoc, &geometry)?;
                }
                let handles: Vec<String> = record
                    .entity
                    .xdata
                    .iter()
                    .filter(|(appid, _)| upper(appid) == "ACAD")
                    .flat_map(|(_, tags)| dstyle_handles(tags))
                    .collect();
                if sdoc.version == "AC1009" && !handles.is_empty() {
                    return unsupported();
                }
                for handle in handles {
                    self.add_handle(sdoc, Some(handle))?;
                }
            }
            if text_like && db.alive(id)?.entity.ns.hasattr("style") {
                self.add_table_entry(sdoc, STYLE, &attr_str(db, id, "style")?)?;
            }
            if let Some(embedded) = &record.extra.embedded {
                if let Ok(Value::String(style)) = embedded.ns.attr("style") {
                    self.add_table_entry(sdoc, STYLE, &style)?;
                }
            }
            if matches!(dxftype.as_str(), "INSERT" | "POLYLINE") {
                let extra = &record.extra;
                let subs: Vec<Id> = extra.subs.iter().copied().chain(extra.seqend).collect();
                for sub in subs.into_iter().filter(|&s| db.records[s].entity.alive) {
                    self.register(sdoc, sub)?;
                }
            }
            if dxftype == "INSERT" {
                self.add_block_name(sdoc, &attr_str(db, id, "name")?)?;
            }
            if let Some(cols) = &record.extra.columns {
                for &column in &cols.linked {
                    self.register(sdoc, column)?;
                }
            }
            return Ok(());
        }
        match dxftype.as_str() {
            "BLOCK" | "ENDBLK" => Ok(()),
            "BLOCK_RECORD" => {
                let key = handle_str(db, id)?;
                let (Some(block), Some(endblk)) = (record.extra.block, record.extra.endblk) else {
                    return Err(PyErr::Named("DXFInternalEzdxfError"));
                };
                self.add_entity(sdoc, block, &key)?;
                self.add_entity(sdoc, endblk, &key)?;
                for entity in layout_core::entities(db, id) {
                    self.add_entity(sdoc, entity, &key)?;
                }
                Ok(())
            }
            "LAYER" => {
                self.add_linetype(sdoc, &attr_str(db, id, "linetype")?)?;
                self.add_handle(sdoc, opt_str(db, id, "material_handle")?)
            }
            "LTYPE" => {
                let handle = pattern_style_handle(record);
                if let Some(style) = sdoc.tables.by_handle(STYLE, &PyVal::Str(handle))? {
                    self.add_entity(sdoc, style, NO_BLOCK)?;
                }
                Ok(())
            }
            "STYLE" | "MATERIAL" | "XRECORD" | "UCS" | "VISUALSTYLE" | "SUN" => Ok(()),
            "LAYOUT" => {
                for key in ["shade_plot_handle", "ucs_handle", "base_ucs_handle"] {
                    self.add_handle(sdoc, opt_str(db, id, key)?)?;
                }
                Ok(())
            }
            t if DEFINITIONS.contains(&t) => Ok(()),
            "DIMSTYLE" => {
                if let Some(name) = opt_str(db, id, "dimtxsty")?.filter(|n| !n.is_empty()) {
                    self.add_table_entry(sdoc, STYLE, &name)?;
                }
                for key in DIM_LINETYPE_ATTRIBS {
                    if let Some(name) = opt_str(db, id, key)? {
                        self.add_table_entry(sdoc, LTYPE, &name)?;
                    }
                }
                Ok(())
            }
            "MLINESTYLE" => {
                let names: Vec<String> = match &record.extra.obj {
                    Some(Obj::MLine(elements)) => elements
                        .iter()
                        .filter_map(|e| match &e[2] {
                            TagValue::Str(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                for name in names {
                    self.add_linetype(sdoc, &name)?;
                }
                Ok(())
            }
            "MLEADERSTYLE" => {
                for key in MLEADER_STYLE_HANDLE_ATTRIBS {
                    self.add_handle(sdoc, opt_str(db, id, key)?)?;
                }
                Ok(())
            }
            _ => unsupported(),
        }
    }
}

// -- transfer -------------------------------------------------------------------------

struct Transfer {
    policy: ConflictPolicy,
    xref_prefix: String,
    layer_mapping: HashMap<String, String>,
    linetype_mapping: HashMap<String, String>,
    text_style_mapping: HashMap<String, String>,
    dim_style_mapping: HashMap<String, String>,
    block_name_mapping: HashMap<String, String>,
    handle_mapping: HashMap<String, String>,
    replace_handles: HashMap<String, String>,
    /// Copies of tables entries and graphic entities by layout key.
    copied_blocks: Vec<(String, Vec<(String, Id)>)>,
    copied_objects: Vec<(String, Id)>,
}

fn lookup(map: &HashMap<String, String>, name: &str) -> String {
    map.get(name).cloned().unwrap_or_else(|| name.to_string())
}

/// `except const.DXFError` of `CopyMachine.copy_entity`: covers the `DXFError`
/// class family only, not `RecursionError` or plain `ValueError`.
fn is_dxf_error(e: &PyErr) -> bool {
    match e {
        PyErr::DxfStructureError | PyErr::DxfValueError | PyErr::DxfKeyError | PyErr::DxfAttributeError => true,
        PyErr::Named(name) => name.starts_with("DXF") || *name == "CopyNotSupported",
        _ => false,
    }
}

pub(crate) fn copy_unbound(sdb: &EntityDb, tdb: &mut EntityDb, id: Id) -> Res<Id> {
    let record = sdb.alive(id)?;
    if !record.extra.children.is_empty() {
        return unsupported();
    }
    let xdict = extension_dict(sdb, id);
    let hard_entries: Vec<(String, String)> = match &record.extra.obj {
        Some(Obj::Dict { entries, .. }) if is_hard_owned(&record.entity) => entries.clone(),
        _ => Vec::new(),
    };
    let mut copy = record.clone();
    copy.xdict = None;
    copy.extra.xdict = None;
    if let Some(Obj::Dict { entries, .. }) = &mut copy.extra.obj {
        if is_hard_owned(&record.entity) {
            entries.clear();
        }
    }
    if let Some(dict) = xdict {
        copy.extra.xdict = Some(copy_unbound(sdb, tdb, dict)?);
    }
    for (key, handle) in hard_entries {
        let Some(entry) = sdb.get(&handle).filter(|&e| sdb.records[e].entity.alive) else { continue };
        if matches!(sdb.records[entry].extra.obj, Some(Obj::Storage { .. })) {
            continue;
        }
        copy.extra.children.push((key, copy_unbound(sdb, tdb, entry)?));
    }
    copy.entity.ns.unprotected_set("handle", Value::Null);
    copy.entity.ns.unprotected_set("owner", Value::Null);
    copy.entity.reactors.clear();
    copy.extra.block = None;
    copy.extra.endblk = None;
    copy.extra.space.clear();
    copy.extra.has_layout = false;
    let subs = std::mem::take(&mut copy.extra.subs);
    let seqend = copy.extra.seqend.take();
    for sub in subs.into_iter().filter(|&s| sdb.records[s].entity.alive) {
        let new_sub = copy_unbound(sdb, tdb, sub)?;
        copy.extra.subs.push(new_sub);
    }
    if let Some(seqend) = seqend.filter(|&s| sdb.records[s].entity.alive) {
        copy.extra.seqend = Some(copy_unbound(sdb, tdb, seqend)?);
    }
    // `MTextColumns.deep_copy`: the linked MTEXT columns are copied, too
    if let Some(cols) = copy.extra.columns.as_mut() {
        let linked = std::mem::take(&mut cols.linked);
        cols.linked_handles = None;
        for column in linked {
            cols.linked.push(copy_unbound(sdb, tdb, column)?);
        }
    }
    Ok(tdb.push(copy))
}

impl Transfer {
    fn get_handle(&self, handle: &str) -> String {
        self.handle_mapping.get(handle).cloned().unwrap_or_else(|| "0".to_string())
    }

    fn get_entity_copy(&self, owner: &str, handle: &str) -> Option<Id> {
        let block = self.copied_blocks.iter().find(|(k, _)| k == owner)?;
        block.1.iter().find(|(h, _)| h == handle).map(|(_, id)| *id)
    }

    fn copy_blocks(&mut self, reg: &Registry, sdoc: &Drawing, tdoc: &mut Drawing) -> Res<()> {
        for (key, entries) in &reg.blocks {
            let mut copies = Vec::new();
            for (handle, id) in entries {
                let clone = match copy_unbound(&sdoc.tables.db, &mut tdoc.tables.db, *id) {
                    Ok(clone) => clone,
                    Err(e) if is_dxf_error(&e) => continue,
                    Err(e) => return Err(e),
                };
                let dxftype = tdoc.tables.db.records[clone].entity.dxftype.clone();
                let dimension_copies = if dxftype == "DIMENSION" {
                    match Self::prepare_dimension_virtual_content(sdoc, &mut tdoc.tables.db, *id) {
                        Ok(copies) => copies,
                        Err(e) if is_dxf_error(&e) => continue,
                        Err(e) => return Err(e),
                    }
                } else {
                    None
                };
                entities::bind(&mut tdoc.tables.db, clone)?;
                self.handle_mapping.insert(handle.clone(), handle_str(&tdoc.tables.db, clone)?);
                if dxftype == "IMAGE" {
                    create_image_reactor(tdoc, clone)?;
                }
                if dxftype == "DIMENSION" {
                    Self::bind_virtual_geometry(tdoc, clone, dimension_copies)?;
                }
                if tdoc.tables.db.records[clone].kind == Kind::Object {
                    self.copied_objects.push((handle.clone(), clone));
                } else {
                    copies.push((handle.clone(), clone));
                }
            }
            self.copied_blocks.push((key.clone(), copies));
        }
        Ok(())
    }

    /// `Dimension.copy_data`: the virtual geometry content is built before the
    /// copy is bound, so `CopyMachine.copy_entity` can catch `DXFError` there.
    fn prepare_dimension_virtual_content(
        sdoc: &Drawing,
        tdb: &mut EntityDb,
        src: Id,
    ) -> Res<Option<Vec<crate::xref_more::VirtualCopy>>> {
        let sdb = &sdoc.tables.db;
        let geometry = opt_str(sdb, src, "geometry")?.unwrap_or_else(|| "*".to_string());
        let Some(block) = sdoc.blocks.get(&sdoc.tables, &pystr(&geometry))? else { return Ok(None) };
        let content = layout_core::entities(sdb, block);
        if content.is_empty() {
            return Ok(None);
        }
        let copies = crate::xref_more::dimension_virtual_content(sdb, tdb, src, &content)?;
        Ok(Some(copies))
    }

    /// `Dimension.post_bind_hook`: the copy gets its own anonymous geometry
    /// block holding copies of the source block content.
    fn bind_virtual_geometry(
        tdoc: &mut Drawing,
        clone: Id,
        copies: Option<Vec<crate::xref_more::VirtualCopy>>,
    ) -> Res<()> {
        tdoc.tables.db.alive_mut(clone)?.entity.ns.discard("insert");
        let Some(mut copies) = copies else { return Ok(()) };
        let record = tdoc.blocks.new_anonymous_block(&mut tdoc.tables, "D", &PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]))?;
        let to_ocs = crate::xref_more::dimension_ocs_to_ocs_matrix(&tdoc.tables.db, clone)?;
        crate::xref_more::bind_virtual_copies(tdoc, record, &mut copies, to_ocs.as_ref())?;
        let name = attr_str(&tdoc.tables.db, record, "name")?;
        tdoc.tables.db.set_ns(clone, "geometry", json!(name))
    }

    fn replace_handle_mapping(&mut self, old: String, new: String) {
        self.replace_handles.insert(old, new);
    }

    fn redirect_handle_mapping(&mut self) {
        let redirected: Vec<(String, String)> = self
            .handle_mapping
            .iter()
            .filter_map(|(source, target)| self.replace_handles.get(target).map(|new| (source.clone(), new.clone())))
            .collect();
        self.handle_mapping.extend(redirected);
    }

    fn register_table_resources(&mut self, reg: &Registry, tdoc: &mut Drawing) -> Res<()> {
        for appid in &reg.appids {
            let _ = tdoc.tables.new_op(APPID, &pystr(appid), Vec::new());
        }
        let entries: Vec<Id> = self
            .copied_blocks
            .iter()
            .filter(|(k, _)| k == NO_BLOCK)
            .flat_map(|(_, v)| v.iter().map(|(_, id)| *id))
            .collect();
        for clone in entries {
            let record = tdoc.tables.db.alive(clone)?;
            if record.kind != Kind::Entry {
                continue;
            }
            if !matches!(record.entity.ns.attr("owner").map_err(ns_err)?, Value::Null) {
                continue;
            }
            match record.entity.dxftype.as_str() {
                "LAYER" => self.add_layer_entry(tdoc, clone)?,
                "LTYPE" => self.add_linetype_entry(tdoc, clone)?,
                "STYLE" => {
                    let shape_file = attr_str(&tdoc.tables.db, clone, "name")?.is_empty()
                        && tdoc.tables.db.alive(clone)?.entity.ns.attr("flags").map_err(ns_err)?.as_i64().unwrap_or(0)
                            & 1
                            != 0;
                    if shape_file {
                        self.add_shape_file_entry(tdoc, clone)?;
                    } else {
                        let old = attr_str(&tdoc.tables.db, clone, "name")?;
                        self.add_table_entry(tdoc, STYLE, clone)?;
                        if tdoc.tables.db.records[clone].entity.alive {
                            let new = attr_str(&tdoc.tables.db, clone, "name")?;
                            self.text_style_mapping.insert(old, new);
                        }
                    }
                }
                "DIMSTYLE" => {
                    let old = attr_str(&tdoc.tables.db, clone, "name")?;
                    self.add_table_entry(tdoc, DIMSTYLE, clone)?;
                    if tdoc.tables.db.records[clone].entity.alive {
                        let new = attr_str(&tdoc.tables.db, clone, "name")?;
                        self.dim_style_mapping.insert(old, new);
                    }
                }
                "BLOCK_RECORD" => self.add_block_record_entry(tdoc, clone)?,
                // name mapping is not supported for UCS table entries
                "UCS" => self.add_table_entry(tdoc, UCS, clone)?,
                _ => return unsupported(),
            }
        }
        Ok(())
    }

    fn add_block_record_entry(&mut self, tdoc: &mut Drawing, record: Id) -> Res<()> {
        let old_name = attr_str(&tdoc.tables.db, record, "name")?;
        let name_up = upper(&old_name);
        let source_handle = self
            .copied_blocks
            .iter()
            .find(|(k, _)| k == NO_BLOCK)
            .and_then(|(_, v)| v.iter().find(|(_, id)| *id == record))
            .map(|(h, _)| h.clone())
            .ok_or(PyErr::AssertionError)?;
        if name_up.len() > 1 && name_up.starts_with('*') {
            let type_char = &name_up[1..2];
            let new = tdoc.blocks.anonymous_block_name(&tdoc.tables, type_char)?;
            tdoc.tables.db.set_ns(record, "name", json!(new))?;
            if tdoc.tables.has(BLOCK_RECORD, &pystr(&new))? {
                return Err(table_entry_error());
            }
            let head = tdoc.tables.tables[BLOCK_RECORD].head.ok_or(PyErr::Unsupported)?;
            let head_handle = handle_str(&tdoc.tables.db, head)?;
            tdoc.tables.db.set_ns(record, "owner", json!(head_handle))?;
            tdoc.tables.append(BLOCK_RECORD, record)?;
        } else {
            self.add_table_entry(tdoc, BLOCK_RECORD, record)?;
        }
        if !tdoc.tables.db.records[record].entity.alive {
            return Ok(());
        }
        let new_name = attr_str(&tdoc.tables.db, record, "name")?;
        self.block_name_mapping.insert(old_name, new_name);
        self.restore_block_content(tdoc, record, &source_handle)?;
        tdoc.tables.db.records[record].extra.has_layout = true;
        Ok(())
    }

    fn restore_block_content(&mut self, tdoc: &mut Drawing, record: Id, source_handle: &str) -> Res<()> {
        let content: Vec<Id> = self
            .copied_blocks
            .iter()
            .find(|(k, _)| k == source_handle)
            .map(|(_, v)| v.iter().map(|(_, id)| *id).collect())
            .unwrap_or_default();
        let (mut block, mut endblk) = (None, None);
        for id in content {
            match tdoc.tables.db.records[id].entity.dxftype.as_str() {
                "BLOCK" => block = Some(id),
                "ENDBLK" => endblk = Some(id),
                _ if layout_core::is_graphic_entity(&tdoc.tables.db, id) => {
                    layout_core::add_entity(&mut tdoc.tables.db, record, id)?;
                }
                _ => {}
            }
        }
        let (Some(block), Some(endblk)) = (block, endblk) else { return Err(internal_error()) };
        let handle = tdoc.tables.db.alive(record)?.entity.ns.attr("handle").map_err(ns_err)?;
        let extra = &mut tdoc.tables.db.records[record].extra;
        extra.block = Some(block);
        extra.endblk = Some(endblk);
        tdoc.tables.db.set_ns(block, "owner", handle.clone())?;
        tdoc.tables.db.set_ns(endblk, "owner", handle)
    }

    fn destroy_replaced(&mut self, tdoc: &mut Drawing, clone: Id, existing: Id) -> Res<()> {
        let old = handle_str(&tdoc.tables.db, clone)?;
        let new = handle_str(&tdoc.tables.db, existing)?;
        self.replace_handle_mapping(old, new);
        tdoc.tables.db.destroy_tree(clone);
        Ok(())
    }

    fn add_layer_entry(&mut self, tdoc: &mut Drawing, layer: Id) -> Res<()> {
        let name = attr_str(&tdoc.tables.db, layer, "name")?;
        let name_up = upper(&name);
        let special = name_up == "0" || name_up == "DEFPOINTS" || (name_up.starts_with('*') && name_up.len() > 1);
        if special {
            if let Ok(ids) = tdoc.tables.get(LAYER, &pystr(&name_up)) {
                return self.destroy_replaced(tdoc, layer, ids[0]);
            }
        }
        self.add_table_entry(tdoc, LAYER, layer)?;
        if tdoc.tables.db.records[layer].entity.alive {
            let new = attr_str(&tdoc.tables.db, layer, "name")?;
            self.layer_mapping.insert(name, new);
        }
        Ok(())
    }

    fn add_linetype_entry(&mut self, tdoc: &mut Drawing, linetype: Id) -> Res<()> {
        let name = attr_str(&tdoc.tables.db, linetype, "name")?;
        if DEFAULT_LINETYPES.contains(&upper(&name).as_str()) {
            let standard = tdoc.tables.get(LTYPE, &pystr(&name))?[0];
            return self.destroy_replaced(tdoc, linetype, standard);
        }
        self.add_table_entry(tdoc, LTYPE, linetype)?;
        if tdoc.tables.db.records[linetype].entity.alive {
            let new = attr_str(&tdoc.tables.db, linetype, "name")?;
            self.linetype_mapping.insert(name, new);
        }
        Ok(())
    }

    fn add_shape_file_entry(&mut self, tdoc: &mut Drawing, style: Id) -> Res<()> {
        let font = attr_str(&tdoc.tables.db, style, "font")?;
        if font.is_empty() {
            return Ok(());
        }
        let shape_file = match tdoc.tables.find_shx(&pystr(&font))? {
            Some(id) => id,
            None => tdoc.tables.add_shx(&pystr(&font), Vec::new())?,
        };
        let old = handle_str(&tdoc.tables.db, style)?;
        let new = handle_str(&tdoc.tables.db, shape_file)?;
        self.replace_handle_mapping(old, new);
        Ok(())
    }

    fn unique_name(&self, name: &str, xref: &str, has: &dyn Fn(&str) -> Res<bool>) -> Res<String> {
        let mut index = 0;
        loop {
            let candidate = format!("{xref}${index}${name}");
            if !has(&candidate)? {
                return Ok(candidate);
            }
            index += 1;
        }
    }

    fn add_table_entry(&mut self, tdoc: &mut Drawing, idx: usize, entity: Id) -> Res<()> {
        let name = attr_str(&tdoc.tables.db, entity, "name")?;
        let exists = tdoc.tables.has(idx, &pystr(&name))?;
        match self.policy {
            ConflictPolicy::Keep if exists => {
                let existing = tdoc.tables.get(idx, &pystr(&name))?[0];
                return self.destroy_replaced(tdoc, entity, existing);
            }
            ConflictPolicy::Keep => {}
            ConflictPolicy::XrefPrefix => {
                let tables = &tdoc.tables;
                let new = self.unique_name(&name, &self.xref_prefix, &|n| tables.has(idx, &pystr(n)))?;
                tdoc.tables.db.set_ns(entity, "name", json!(new))?;
            }
            ConflictPolicy::NumPrefix if exists => {
                let tables = &tdoc.tables;
                let new = self.unique_name(&name, "", &|n| tables.has(idx, &pystr(n)))?;
                tdoc.tables.db.set_ns(entity, "name", json!(new))?;
            }
            ConflictPolicy::NumPrefix => {}
        }
        let name = attr_str(&tdoc.tables.db, entity, "name")?;
        if tdoc.tables.has(idx, &pystr(&name))? {
            return Err(table_entry_error());
        }
        let head = tdoc.tables.tables[idx].head.ok_or(PyErr::Unsupported)?;
        let head_handle = handle_str(&tdoc.tables.db, head)?;
        tdoc.tables.db.set_ns(entity, "owner", json!(head_handle))?;
        tdoc.tables.append(idx, entity)
    }

    fn register_object_resources(&mut self, tdoc: &mut Drawing) -> Res<()> {
        let objects: Vec<Id> = self.copied_objects.iter().map(|(_, id)| *id).collect();
        for entry in objects {
            match tdoc.tables.db.alive(entry)?.entity.dxftype.as_str() {
                "MATERIAL" => self.add_collection_entry(tdoc, ACAD_MATERIAL, entry, &MATERIAL_SYSTEM)?,
                "MLINESTYLE" => self.add_collection_entry(tdoc, ACAD_MLINESTYLE, entry, &[STANDARD])?,
                "MLEADERSTYLE" => self.add_collection_entry(tdoc, ACAD_MLEADERSTYLE, entry, &[STANDARD])?,
                "XRECORD" | "DICTIONARYVAR" | "DICTIONARY" | "ACDBPLACEHOLDER" => {}
                t if DEFINITIONS.contains(&t) => {}
                "SUN" => {}
                "VISUALSTYLE" => self.add_visualstyle_entry(tdoc, entry)?,
                "LAYOUT" => self.create_empty_paperspace_layout(tdoc, entry)?,
                _ => return unsupported(),
            }
        }
        Ok(())
    }

    fn add_visualstyle_entry(&mut self, tdoc: &mut Drawing, style: Id) -> Res<()> {
        let dict = required_dict_pub(&mut tdoc.tables.db, tdoc.rootdict, VISUALSTYLE_DICT)?;
        let name = attr_str(&tdoc.tables.db, style, "description")?;
        let existing = dict_entries(&mut tdoc.tables.db, dict)?.iter().find(|(k, _)| *k == name).map(|(_, h)| h.clone());
        if let Some(existing) = existing.and_then(|h| tdoc.tables.db.get(&h)) {
            return self.destroy_replaced(tdoc, style, existing);
        }
        dict_add(&mut tdoc.tables.db, dict, &name, style)?;
        let owner = handle_str(&tdoc.tables.db, dict)?;
        tdoc.tables.db.set_ns(style, "owner", json!(owner))
    }

    /// The layout content is not copied here; the new paperspace is empty.
    fn create_empty_paperspace_layout(&mut self, tdoc: &mut Drawing, layout: Id) -> Res<()> {
        let mut count = 0;
        while tdoc.blocks.contains(&tdoc.tables, &pystr(&format!("{PAPER_SPACE}{count}")))? {
            count += 1;
        }
        let origin = PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]);
        let record = tdoc.blocks.new_block(&mut tdoc.tables, &pystr(&format!("{PAPER_SPACE}{count}")), &origin, Vec::new())?;
        let record_handle = handle_str(&tdoc.tables.db, record)?;
        tdoc.tables.db.set_ns(layout, "block_record_handle", json!(record_handle))?;
        let mut paperspace = tdoc.layout_of(layout)?;

        let base = paperspace.name.clone();
        let mut index = 1;
        let mut name = base.clone();
        while tdoc.layouts_contains(&name) {
            index += 1;
            name = format!("{base} ({index})");
        }
        let taborder = tdoc.layouts.len() as i64 + 1;
        tdoc.tables.db.set_ns(layout, "taborder", json!(taborder))?;
        let dict = required_dict_pub(&mut tdoc.tables.db, tdoc.rootdict, LAYOUT_DICT)?;
        let owner = handle_str(&tdoc.tables.db, dict)?;
        tdoc.tables.db.set_ns(layout, "name", json!(name))?;
        tdoc.tables.db.set_ns(layout, "owner", json!(owner))?;
        paperspace.name = name.clone();
        let key = name.to_uppercase();
        match tdoc.layouts.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => *slot = (key, paperspace),
            None => tdoc.layouts.push((key, paperspace)),
        }
        dict_add(&mut tdoc.tables.db, dict, &name, layout)
    }

    fn add_collection_entry(&mut self, tdoc: &mut Drawing, dict_name: &str, entry: Id, system: &[&str]) -> Res<()> {
        let name = attr_str(&tdoc.tables.db, entry, "name")?;
        let dict = collection_dict(tdoc, dict_name)?;
        if system.contains(&upper(&name).as_str()) {
            let handle = dict_entries(&mut tdoc.tables.db, dict)?.iter().find(|(k, _)| *k == name).map(|(_, h)| h.clone());
            if let Some(special) = handle.and_then(|h| tdoc.tables.db.get(&h)) {
                return self.destroy_replaced(tdoc, entry, special);
            }
        }
        let has = |doc: &mut Drawing, n: &str| -> Res<bool> { Ok(collection_get(doc, dict_name, n)?.is_some()) };
        match self.policy {
            ConflictPolicy::Keep => {
                if let Some(existing) = collection_get(tdoc, dict_name, &name)? {
                    return self.destroy_replaced(tdoc, entry, existing);
                }
            }
            ConflictPolicy::XrefPrefix => {
                let new = self.unique_collection_name(tdoc, &name, &self.xref_prefix.clone(), &has)?;
                tdoc.tables.db.set_ns(entry, "name", json!(new))?;
            }
            ConflictPolicy::NumPrefix => {
                if has(tdoc, &name)? {
                    let new = self.unique_collection_name(tdoc, &name, "", &has)?;
                    tdoc.tables.db.set_ns(entry, "name", json!(new))?;
                }
            }
        }
        let key = attr_str(&tdoc.tables.db, entry, "name")?;
        dict_add(&mut tdoc.tables.db, dict, &key, entry)?;
        let owner = handle_str(&tdoc.tables.db, dict)?;
        tdoc.tables.db.set_ns(entry, "owner", json!(owner))
    }

    fn unique_collection_name(
        &self,
        tdoc: &mut Drawing,
        name: &str,
        xref: &str,
        has: &dyn Fn(&mut Drawing, &str) -> Res<bool>,
    ) -> Res<String> {
        let mut index = 0;
        loop {
            let candidate = format!("{xref}${index}${name}");
            if !has(tdoc, &candidate)? {
                return Ok(candidate);
            }
            index += 1;
        }
    }

    // -- resource mapping ----------------------------------------------------------

    fn map_existing_handle(&self, sdoc: &Drawing, tdoc: &mut Drawing, src: Id, clone: Id, key: &str) -> Res<()> {
        let Some(handle) = opt_str(&sdoc.tables.db, src, key)?.filter(|h| !h.is_empty()) else { return Ok(()) };
        let new = self.get_handle(&handle);
        if !new.is_empty() && new != "0" {
            return tdoc.tables.db.set_ns(clone, key, json!(new));
        }
        tdoc.tables.db.records[clone].entity.ns.discard(key);
        Ok(())
    }

    fn map_base(&self, sdoc: &Drawing, tdoc: &mut Drawing, src: Id, clone: Id) -> Res<()> {
        let new_owner = handle_str(&tdoc.tables.db, clone)?;
        let mut owned: Vec<String> = Vec::new();
        for (_, tags) in tdoc.tables.db.records[clone].entity.appdata.iter_mut() {
            for item in tags.iter_mut() {
                let CompiledItem::Tag(tag) = item else { continue };
                let TagValue::Str(value) = &tag.value else { continue };
                if !TRANSLATABLE_POINTER_CODES.iter().any(|r| r.contains(&tag.code)) {
                    continue;
                }
                let handle = self.get_handle(value);
                if HARD_OWNER_CODES.contains(&tag.code) {
                    owned.push(handle.clone());
                }
                tag.value = TagValue::Str(handle);
            }
        }
        for handle in owned {
            if let Some(object) = tdoc.tables.db.get(&handle) {
                tdoc.tables.db.set_ns(object, "owner", json!(new_owner.clone()))?;
            }
        }
        if let Some(dict) = tdoc.tables.db.records[clone].extra.xdict {
            let src_dict = extension_dict(&sdoc.tables.db, src).ok_or(PyErr::AssertionError)?;
            self.map_base(sdoc, tdoc, src_dict, dict)?;
        }
        let record = &mut tdoc.tables.db.records[clone];
        for (_, tags) in record.entity.xdata.iter_mut() {
            for item in tags.iter_mut() {
                let CompiledItem::Tag(tag) = item else { continue };
                let TagValue::Str(value) = &tag.value else { continue };
                match tag.code {
                    XDATA_HANDLE_CODE => tag.value = TagValue::Str(self.get_handle(value)),
                    XDATA_LAYER_CODE => tag.value = TagValue::Str(lookup(&self.layer_mapping, value)),
                    _ => {}
                }
            }
        }
        let mapped: HashSet<String> = sdoc.tables.db.alive(src)?
            .entity
            .reactors
            .iter()
            .map(|h| self.get_handle(h))
            .filter(|h| h != "0")
            .collect();
        if !mapped.is_empty() {
            record.entity.reactors = mapped;
        }
        Ok(())
    }

    fn map_resources(&self, sdoc: &mut Drawing, tdoc: &mut Drawing, src: Id, clone: Id) -> Res<()> {
        self.map_base(sdoc, tdoc, src, clone)?;
        let dxftype = sdoc.tables.db.alive(src)?.entity.dxftype.clone();
        if layout_core::is_graphic_entity(&sdoc.tables.db, src) {
            let layer = lookup(&self.layer_mapping, &attr_str(&sdoc.tables.db, src, "layer")?);
            tdoc.tables.db.set_ns(clone, "layer", json!(layer))?;
            let has = |key: &str| sdoc.tables.db.records[src].entity.ns.hasattr(key);
            if has("linetype") {
                let name = lookup(&self.linetype_mapping, &attr_str(&sdoc.tables.db, src, "linetype")?);
                tdoc.tables.db.set_ns(clone, "linetype", json!(name))?;
            }
            if has("material_handle") {
                let handle = self.get_handle(&attr_str(&sdoc.tables.db, src, "material_handle")?);
                tdoc.tables.db.set_ns(clone, "material_handle", json!(handle))?;
            }
            let ns = &mut tdoc.tables.db.records[clone].entity.ns;
            ns.discard("visualstyle_handle");
            ns.discard("plotstyle_handle");
        }
        if matches!(dxftype.as_str(), "INSERT" | "POLYLINE") {
            let sources = Self::all_subs(&sdoc.tables.db, src);
            let clones = Self::all_subs(&tdoc.tables.db, clone);
            for (s, c) in sources.into_iter().zip(clones) {
                self.map_resources(sdoc, tdoc, s, c)?;
            }
        }
        let mapper = Mapper { policy: self.policy, xref_prefix: &self.xref_prefix, handle_mapping: &self.handle_mapping };
        match dxftype.as_str() {
            "VIEWPORT" => {
                for key in VIEWPORT_MAPPED_HANDLES {
                    self.map_existing_handle(sdoc, tdoc, src, clone, key)?;
                }
                if let Some(sun) = opt_str(&tdoc.tables.db, clone, "sun_handle")?.and_then(|h| tdoc.tables.db.get(&h)) {
                    let owner = handle_str(&tdoc.tables.db, clone)?;
                    tdoc.tables.db.set_ns(sun, "owner", json!(owner))?;
                }
                let frozen: Vec<String> =
                    sdoc.tables.db.records[src].extra.frozen.iter().map(|n| lookup(&self.layer_mapping, n)).collect();
                tdoc.tables.db.records[clone].extra.frozen = frozen;
                for key in ["background_handle", "shade_plot_handle"] {
                    self.map_existing_handle(sdoc, tdoc, src, clone, key)?;
                }
                let ns = &mut tdoc.tables.db.records[clone].entity.ns;
                for num in 1..=4 {
                    ns.discard(&format!("ref_vp_object_{num}"));
                }
            }
            "LAYOUT" => {
                for key in ["ucs_handle", "base_ucs_handle", "viewport_handle"] {
                    self.map_existing_handle(sdoc, tdoc, src, clone, key)?;
                }
                let shade = opt_str(&sdoc.tables.db, src, "shade_plot_handle")?.filter(|h| !h.is_empty() && h != "0");
                match shade {
                    Some(handle) => {
                        let new = self.get_handle(&handle);
                        tdoc.tables.db.set_ns(clone, "shade_plot_handle", json!(new))?;
                    }
                    None => tdoc.tables.db.records[clone].entity.ns.discard("shade_plot_handle"),
                }
            }
            "DIMENSION" => {
                let style = lookup(&self.dim_style_mapping, &attr_str(&sdoc.tables.db, src, "dimstyle")?);
                tdoc.tables.db.set_ns(clone, "dimstyle", json!(style))?;
                let geometry = lookup(&self.block_name_mapping, &attr_str(&sdoc.tables.db, src, "geometry")?);
                tdoc.tables.db.set_ns(clone, "geometry", json!(geometry))?;
            }
            "MULTILEADER" | "MLEADER" => {
                for key in MLEADER_HANDLE_ATTRIBS {
                    let handle = self.get_handle(&attr_str(&sdoc.tables.db, src, key)?);
                    tdoc.tables.db.set_ns(clone, key, json!(handle))?;
                }
                if let Some(m) = tdoc.tables.db.records[clone].extra.mleader.as_mut() {
                    for (_, handle) in m.arrow_heads.iter_mut() {
                        *handle = self.get_handle(handle);
                    }
                    for attrib in m.attribs.iter_mut() {
                        attrib.handle = self.get_handle(&attrib.handle);
                    }
                    if let Some(mtext) = m.context.mtext.as_mut() {
                        mtext.style_handle = self.get_handle(&mtext.style_handle);
                    }
                    if let Some(block) = m.context.block.as_mut() {
                        let old = block.block_record_handle.clone().unwrap_or_default();
                        block.block_record_handle = Some(self.get_handle(&old));
                    }
                }
            }
            "IMAGE" => mapper.map_image(sdoc, tdoc, src, clone)?,
            "MLINE" => mapper.map_mline(sdoc, tdoc, src, clone)?,
            t if is_underlay(t) => mapper.map_underlay(sdoc, tdoc, src, clone)?,
            "BLOCK" | "INSERT" => {
                let name = lookup(&self.block_name_mapping, &attr_str(&sdoc.tables.db, src, "name")?);
                tdoc.tables.db.set_ns(clone, "name", json!(name))?;
            }
            "TEXT" | "ATTRIB" | "ATTDEF" | "MTEXT" => {
                if tdoc.tables.db.records[clone].entity.ns.hasattr("style") {
                    let style = lookup(&self.text_style_mapping, &attr_str(&tdoc.tables.db, clone, "style")?);
                    tdoc.tables.db.set_ns(clone, "style", json!(style))?;
                }
                if let Some(embedded) = &mut tdoc.tables.db.records[clone].extra.embedded {
                    if let Ok(Value::String(style)) = embedded.ns.attr("style") {
                        let _ = embedded.ns.set("style", json!(lookup(&self.text_style_mapping, &style)));
                    }
                }
                if dxftype == "MTEXT" {
                    let sources = sdoc.tables.db.records[src].extra.columns.as_ref().map(|c| c.linked.clone());
                    let clones = tdoc.tables.db.records[clone].extra.columns.as_ref().map(|c| c.linked.clone());
                    for (s, c) in sources.unwrap_or_default().into_iter().zip(clones.unwrap_or_default()) {
                        self.map_resources(sdoc, tdoc, s, c)?;
                    }
                }
            }
            "LEADER" | "TOLERANCE" => {
                if dxftype == "LEADER" {
                    let has = sdoc.tables.db.records[src].entity.ns.hasattr("annotation_handle");
                    if has {
                        let handle = self.get_handle(&attr_str(&sdoc.tables.db, src, "annotation_handle")?);
                        tdoc.tables.db.set_ns(clone, "annotation_handle", json!(handle))?;
                    }
                }
                // upstream Leader keeps its dimstyle name (only registers it)
                if dxftype == "TOLERANCE" {
                    let name = lookup(&self.dim_style_mapping, &attr_str(&sdoc.tables.db, src, "dimstyle")?);
                    tdoc.tables.db.set_ns(clone, "dimstyle", json!(name))?;
                }
            }
            "HATCH" => {
                let mut hatch = tdoc.tables.db.records[clone].extra.hatch.take();
                if let Some(hatch) = &mut hatch {
                    for path in &mut hatch.paths {
                        let (crate::hatch::Path::Polyline { source, .. } | crate::hatch::Path::Edges { source, .. }) = path;
                        let mapped: Vec<String> = source
                            .iter()
                            .map(|h| self.get_handle(h))
                            .filter(|h| tdoc.tables.db.get(h).is_some())
                            .collect();
                        *source = mapped;
                    }
                }
                tdoc.tables.db.records[clone].extra.hatch = hatch;
            }
            "LAYER" => {
                // upstream assigns the mapped linetype to the SOURCE layer
                let linetype = lookup(&self.linetype_mapping, &attr_str(&sdoc.tables.db, src, "linetype")?);
                sdoc.tables.db.set_ns(src, "linetype", json!(linetype))?;
                self.map_existing_handle(sdoc, tdoc, src, clone, "material_handle")?;
                let ns = &mut tdoc.tables.db.records[clone].entity.ns;
                ns.discard("plotstyle_handle");
                ns.discard("unknown1");
                tdoc.tables.set_required_layer_attributes(clone)?;
            }
            "LTYPE" => {
                let handle = pattern_style_handle(&sdoc.tables.db.records[src]);
                if handle != "0" {
                    let new = self.get_handle(&handle);
                    set_pattern_style_handle(&mut tdoc.tables.db.records[clone], &new);
                }
            }
            "DIMSTYLE" => {
                if let Some(name) = opt_str(&sdoc.tables.db, src, "dimtxsty")?.filter(|n| !n.is_empty()) {
                    tdoc.tables.db.set_ns(clone, "dimtxsty", json!(lookup(&self.text_style_mapping, &name)))?;
                }
                for key in DIM_LINETYPE_ATTRIBS {
                    if let Some(name) = opt_str(&sdoc.tables.db, src, key)?.filter(|n| !n.is_empty()) {
                        tdoc.tables.db.set_ns(clone, key, json!(lookup(&self.linetype_mapping, &name)))?;
                    }
                }
            }
            "MLINESTYLE" => {
                // upstream remaps the elements of the SOURCE style
                if let Some(Obj::MLine(elements)) = &mut sdoc.tables.db.records[src].extra.obj {
                    for element in elements.iter_mut() {
                        if let TagValue::Str(name) = &element[2] {
                            element[2] = TagValue::Str(lookup(&self.linetype_mapping, name));
                        }
                    }
                }
            }
            "MLEADERSTYLE" => {
                for key in MLEADER_STYLE_HANDLE_ATTRIBS {
                    if sdoc.tables.db.records[src].entity.ns.hasattr(key) {
                        let handle = self.get_handle(&attr_str(&sdoc.tables.db, src, key)?);
                        tdoc.tables.db.set_ns(clone, key, json!(handle))?;
                    } else {
                        tdoc.tables.db.records[clone].entity.ns.discard(key);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn all_subs(db: &EntityDb, id: Id) -> Vec<Id> {
        let extra = &db.records[id].extra;
        extra.subs.iter().copied().chain(extra.seqend).collect()
    }

    fn map_all(&self, sdoc: &mut Drawing, tdoc: &mut Drawing) -> Res<()> {
        let objects: Vec<(String, Id)> = self.copied_objects.clone();
        let blocks: Vec<(String, Id)> =
            self.copied_blocks.iter().flat_map(|(_, v)| v.iter().cloned()).collect();
        for (handle, clone) in objects.into_iter().chain(blocks) {
            let src = sdoc.tables.db.get(&handle).ok_or(PyErr::AssertionError)?;
            if tdoc.tables.db.records[clone].entity.alive {
                self.map_resources(sdoc, tdoc, src, clone)?;
            }
        }
        Ok(())
    }
}

// -- loader ---------------------------------------------------------------------------

/// `get_xref_name`: the stem of the source filename or "".
fn xref_name(filename: Option<&str>) -> String {
    filename
        .filter(|f| !f.is_empty())
        .and_then(|f| Path::new(f).file_stem())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Loader {
    /// `sdoc_filename` stands for `sdoc.filename` (documents carry no filename).
    pub fn new(policy: ConflictPolicy, sdoc_filename: Option<String>) -> Self {
        Self { policy, sdoc_filename, commands: Vec::new() }
    }

    fn model_record(doc: &Drawing) -> Res<Id> {
        doc.layouts.iter().find(|(k, _)| k == MODEL).map(|(_, l)| l.block_record).ok_or(PyErr::KeyError)
    }

    /// `Loader.load_modelspace()` into the modelspace of `tdoc`.
    pub fn load_modelspace(&mut self, sdoc: &Drawing, tdoc: &Drawing) -> Res<()> {
        let entities = layout_core::entities(&sdoc.tables.db, Self::model_record(sdoc)?);
        self.commands.push(Command::Entities(entities, Self::model_record(tdoc)?));
        Ok(())
    }

    fn is_block_layout(doc: &Drawing, record: Id) -> bool {
        let db = &doc.tables.db;
        let rec = &db.records[record];
        rec.entity.dxftype == "BLOCK_RECORD"
            && rec.extra.has_layout
            && !doc.layouts.iter().any(|(_, l)| l.block_record == record)
            && attr_str(db, record, "name").is_ok_and(|n| !n.to_lowercase().starts_with("*paper_space"))
    }

    /// `Loader.load_block_layout`: `None` stands for a non-layout argument.
    pub fn load_block_layout(&mut self, sdoc: &Drawing, record: Option<Id>) -> Res<()> {
        match record {
            Some(record) if Self::is_block_layout(sdoc, record) => {
                self.commands.push(Command::Block(record));
                Ok(())
            }
            _ => Err(layout_error()),
        }
    }

    /// `Loader.load_block_layout_into`: the content goes into `target`.
    pub fn load_block_layout_into(&mut self, sdoc: &Drawing, tdoc: &Drawing, record: Id, target: Id) -> Res<()> {
        if !Self::is_block_layout(sdoc, record) || !tdoc.tables.db.records[target].entity.alive {
            return Err(layout_error());
        }
        let entities = layout_core::entities(&sdoc.tables.db, record);
        self.commands.push(Command::Entities(entities, target));
        Ok(())
    }

    /// `Loader.load_entities(entities, target)`: `target` may be any layout, paperspace included.
    pub fn load_entities(&mut self, _sdoc: &Drawing, tdoc: &Drawing, entities: Vec<Id>, target: Id) -> Res<()> {
        if !tdoc.tables.db.records[target].entity.alive {
            return Err(layout_error());
        }
        self.commands.push(Command::Entities(entities, target));
        Ok(())
    }

    fn paperspace_of(doc: &Drawing, name: &str) -> Res<Layout> {
        let layout = doc.layouts_get(name)?;
        if layout.name.to_uppercase() == MODEL {
            return Err(PyErr::Named("DXFTypeError"));
        }
        Ok(layout)
    }

    /// `Loader.load_paperspace_layout`: loads the layout `name` of `sdoc` as a new layout.
    pub fn load_paperspace_layout(&mut self, sdoc: &Drawing, name: &str) -> Res<()> {
        let layout = Self::paperspace_of(sdoc, name)?;
        let entities = layout_core::entities(&sdoc.tables.db, layout.block_record);
        self.commands.push(Command::Paperspace(layout.object, layout.block_record, entities));
        Ok(())
    }

    /// `Loader.load_paperspace_layout_into`: the content of `name` goes into `target`.
    pub fn load_paperspace_layout_into(&mut self, sdoc: &Drawing, tdoc: &Drawing, name: &str, target: Id) -> Res<()> {
        let layout = Self::paperspace_of(sdoc, name)?;
        let entities = layout_core::entities(&sdoc.tables.db, layout.block_record);
        self.load_entities(sdoc, tdoc, entities, target)
    }

    /// `_reorganize_paperspace_viewports` for a paperspace layout of `tdoc`.
    fn reorganize_viewports(tdoc: &mut Drawing, record: Id) -> Res<()> {
        let Some(name) = tdoc.layouts.iter().find(|(_, l)| l.block_record == record).map(|(_, l)| l.name.clone()) else {
            return Ok(());
        };
        if name.to_uppercase() == MODEL {
            return Ok(());
        }
        let main = match tdoc.main_viewport(&name)? {
            Some(vp) => vp,
            None => tdoc.add_new_main_viewport(&name)?,
        };
        for vp in tdoc.layout_viewports(&name)? {
            let id = tdoc.tables.db.alive(vp)?.entity.ns.attr("id").map_err(ns_err)?.as_i64();
            if id == Some(1) && vp != main {
                layout_core::delete_entity(&mut tdoc.tables.db, record, vp)?;
            }
        }
        let handle = handle_str(&tdoc.tables.db, main)?;
        tdoc.layout_set(&name, "viewport_handle", json!(handle))
    }

    fn load_table(&mut self, sdoc: &Drawing, idx: usize, names: &[String]) {
        let ids = names.iter().filter_map(|n| sdoc.tables.get(idx, &pystr(n)).ok().map(|ids| ids[0])).collect();
        self.commands.push(Command::Resources(ids));
    }

    fn load_collection(&mut self, sdoc: &mut Drawing, dict_name: &str, names: &[String]) -> Res<()> {
        let mut ids = Vec::new();
        for name in names {
            ids.extend(collection_get(sdoc, dict_name, name)?);
        }
        self.commands.push(Command::Resources(ids));
        Ok(())
    }

    pub fn load_layers(&mut self, sdoc: &Drawing, names: &[String]) {
        self.load_table(sdoc, LAYER, names);
    }

    pub fn load_linetypes(&mut self, sdoc: &Drawing, names: &[String]) {
        self.load_table(sdoc, LTYPE, names);
    }

    pub fn load_text_styles(&mut self, sdoc: &Drawing, names: &[String]) {
        self.load_table(sdoc, STYLE, names);
    }

    pub fn load_dim_styles(&mut self, sdoc: &Drawing, names: &[String]) {
        self.load_table(sdoc, DIMSTYLE, names);
    }

    pub fn load_materials(&mut self, sdoc: &mut Drawing, names: &[String]) -> Res<()> {
        self.load_collection(sdoc, ACAD_MATERIAL, names)
    }

    pub fn load_mline_styles(&mut self, sdoc: &mut Drawing, names: &[String]) -> Res<()> {
        self.load_collection(sdoc, ACAD_MLINESTYLE, names)
    }

    pub fn load_mleader_styles(&mut self, sdoc: &mut Drawing, names: &[String]) -> Res<()> {
        self.load_collection(sdoc, ACAD_MLEADERSTYLE, names)
    }

    /// `Loader.execute(xref_prefix)`; an empty prefix keeps the filename stem.
    pub fn execute(&mut self, sdoc: &mut Drawing, tdoc: &mut Drawing, xref_prefix: &str) -> Res<()> {
        let mut registry = Registry::new();
        for command in &self.commands {
            match command {
                Command::Resources(ids) => {
                    for &id in ids {
                        registry.add_entity(sdoc, id, NO_BLOCK)?;
                    }
                }
                Command::Entities(ids, _) => {
                    for &id in ids {
                        let owner = attr_str(&sdoc.tables.db, id, "owner")?;
                        registry.add_entity(sdoc, id, &owner)?;
                    }
                }
                Command::Block(record) => registry.add_entity(sdoc, *record, NO_BLOCK)?,
                Command::Paperspace(layout, record, ids) => {
                    registry.add_entity(sdoc, *layout, NO_BLOCK)?;
                    let key = handle_str(&sdoc.tables.db, *record)?;
                    for &id in ids {
                        registry.add_entity(sdoc, id, &key)?;
                    }
                }
            }
        }
        let prefix = if xref_prefix.is_empty() { xref_name(self.sdoc_filename.as_deref()) } else { xref_prefix.to_string() };
        let mut transfer = Transfer {
            policy: self.policy,
            xref_prefix: prefix,
            layer_mapping: HashMap::new(),
            linetype_mapping: HashMap::new(),
            text_style_mapping: HashMap::new(),
            dim_style_mapping: HashMap::new(),
            block_name_mapping: HashMap::new(),
            handle_mapping: HashMap::new(),
            replace_handles: HashMap::new(),
            copied_blocks: Vec::new(),
            copied_objects: Vec::new(),
        };
        transfer.copy_blocks(&registry, sdoc, tdoc)?;
        for id in std::mem::take(&mut tdoc.tables.db.pending_objects) {
            tdoc.objects.add_object(id);
        }
        for (_, id) in &transfer.copied_objects {
            tdoc.objects.add_object(*id);
        }
        transfer.register_table_resources(&registry, tdoc)?;
        transfer.register_object_resources(tdoc)?;
        transfer.redirect_handle_mapping();
        transfer.map_all(sdoc, tdoc)?;
        copy_settings(sdoc, tdoc)?;
        for command in &self.commands {
            let (ids, layout) = match command {
                Command::Entities(ids, layout) => (ids, *layout),
                Command::Paperspace(layout, _, ids) => {
                    let handle = handle_str(&sdoc.tables.db, *layout)?;
                    let copy = tdoc.tables.db.get(&transfer.get_handle(&handle)).ok_or(PyErr::AssertionError)?;
                    let name = attr_str(&tdoc.tables.db, copy, "name")?;
                    (ids, tdoc.layouts_get(&name)?.block_record)
                }
                _ => continue,
            };
            for &id in ids {
                let owner = attr_str(&sdoc.tables.db, id, "owner")?;
                let handle = handle_str(&sdoc.tables.db, id)?;
                let Some(clone) = transfer.get_entity_copy(&owner, &handle) else { continue };
                if layout_core::is_graphic_entity(&tdoc.tables.db, clone) {
                    layout_core::add_entity(&mut tdoc.tables.db, layout, clone)?;
                }
            }
            Self::reorganize_viewports(tdoc, layout)?;
        }
        tdoc.tables.db.purge();
        Ok(())
    }
}

/// `xref.load_modelspace(sdoc, tdoc, conflict_policy=...)`.
pub fn load_modelspace(
    sdoc: &mut Drawing,
    tdoc: &mut Drawing,
    policy: ConflictPolicy,
    sdoc_filename: Option<String>,
) -> Res<()> {
    let mut loader = Loader::new(policy, sdoc_filename);
    loader.load_modelspace(sdoc, tdoc)?;
    loader.execute(sdoc, tdoc, "")
}

#[cfg(test)]
mod xref_copy_error_tests {
    use super::*;
    use serde_json::{json, Map};

    fn model_record(doc: &Drawing) -> Id {
        doc.tables.get(BLOCK_RECORD, &pystr("*Model_Space")).unwrap()[0]
    }

    fn new_block(doc: &mut Drawing, name: &str) -> Id {
        let null = PyVal::List(vec![PyVal::Float(0.0); 3]);
        let Drawing { tables, blocks, .. } = doc;
        blocks.new_block(tables, &pystr(name), &null, Vec::new()).unwrap()
    }

    fn add_entity(doc: &mut Drawing, block: Id, entity: Value) -> Id {
        let id = crate::explode_doc::materialize_new_entity_from_json(&mut doc.tables.db, &entity).unwrap();
        layout_core::add_entity(&mut doc.tables.db, block, id).unwrap();
        id
    }

    fn dimension_source(with_midpoint: bool, extrusion: [f64; 3]) -> Drawing {
        let mut doc = Drawing::new("AC1027").unwrap();
        let msp = model_record(&doc);
        let geom = new_block(&mut doc, "SRC_GEOM");
        add_entity(
            &mut doc,
            geom,
            json!({
                "type": "LINE",
                "attribs": {"layer": "0", "start": [0.0, 0.0, 0.0], "end": [1.0, 0.5, 0.0]}
            }),
        );
        let mut dim = Map::new();
        dim.insert("layer".into(), json!("0"));
        dim.insert("dimtype".into(), json!(32));
        dim.insert("geometry".into(), json!("SRC_GEOM"));
        dim.insert("defpoint".into(), json!([1.0, 0.5, 0.0]));
        dim.insert("defpoint2".into(), json!([0.25, 0.0, 0.0]));
        dim.insert("defpoint3".into(), json!([2.0, 0.0, 0.0]));
        dim.insert("extrusion".into(), json!(extrusion));
        dim.insert("insert".into(), json!([0.25, -0.2, 0.1]));
        if with_midpoint {
            dim.insert("text_midpoint".into(), json!([0.75, 0.5, 0.25]));
        }
        let dim_id = add_entity(
            &mut doc,
            msp,
            json!({"type": "DIMENSION", "attribs": Value::Object(dim)}),
        );
        if extrusion == [0.0, 0.0, 0.0] {
            doc.tables.db.records[dim_id]
                .entity
                .ns
                .unprotected_set("extrusion", json!([0.0, 0.0, 0.0]));
        }
        add_entity(
            &mut doc,
            msp,
            json!({
                "type": "LINE",
                "attribs": {"layer": "0", "start": [5.0, 0.0, 0.0], "end": [6.0, 0.5, 0.0]}
            }),
        );
        doc
    }

    #[test]
    fn xref_copy_skips_dxf_error_dimension_like_copy_machine() {
        let mut sdoc = dimension_source(false, [0.0, 0.0, 1.0]);
        let source_entities = layout_core::entities(&sdoc.tables.db, model_record(&sdoc));
        let mut tdoc = Drawing::new("AC1027").unwrap();
        let target_msp = model_record(&tdoc);
        let result = load_modelspace(&mut sdoc, &mut tdoc, ConflictPolicy::XrefPrefix, Some("src.dxf".into()));
        assert_eq!(result, Ok(()));
        let target_entities = layout_core::entities(&tdoc.tables.db, target_msp);
        assert_eq!(target_entities.len(), 1);
        assert_eq!(tdoc.tables.db.alive(target_entities[0]).unwrap().entity.dxftype, "LINE");
        assert_eq!(layout_core::entities(&sdoc.tables.db, model_record(&sdoc)), source_entities);
    }

    #[test]
    fn xref_copy_propagates_non_dxf_error_without_binding_clone() {
        let mut sdoc = dimension_source(true, [0.0, 0.0, 0.0]);
        let mut tdoc = Drawing::new("AC1027").unwrap();
        let target_msp = model_record(&tdoc);
        let result = load_modelspace(&mut sdoc, &mut tdoc, ConflictPolicy::XrefPrefix, Some("src.dxf".into()));
        assert_eq!(result, Err(PyErr::ValueError));
        let bound_dims = tdoc
            .tables
            .db
            .items()
            .filter(|(_, id)| tdoc.tables.db.records[*id].entity.dxftype == "DIMENSION")
            .count();
        assert_eq!(bound_dims, 0, "failed DIMENSION copy must not bind a clone");
        assert!(layout_core::entities(&tdoc.tables.db, target_msp).is_empty());
    }

    #[test]
    fn xref_copy_error_family_matches_dxf_error_only() {
        assert!(is_dxf_error(&PyErr::DxfStructureError));
        assert!(is_dxf_error(&PyErr::DxfValueError));
        assert!(is_dxf_error(&PyErr::DxfKeyError));
        assert!(is_dxf_error(&PyErr::DxfAttributeError));
        assert!(is_dxf_error(&PyErr::Named("DXFTableEntryError")));
        assert!(is_dxf_error(&PyErr::Named("DXFTypeError")));
        assert!(!is_dxf_error(&PyErr::ValueError));
        assert!(!is_dxf_error(&PyErr::TypeError));
        assert!(!is_dxf_error(&PyErr::Named("RecursionError")));
    }

    #[test]
    fn xref_dimension_registers_new_layer_before_dimstyle_and_geometry_block() {
        let mut sdoc = Drawing::new("AC1027").unwrap();
        sdoc.tables
            .add_layer(
                &pystr("DIM_NEW_LAYER"),
                Some(PyVal::Int(7)),
                None,
                None,
                None,
                None,
                Vec::new(),
            )
            .unwrap();
        let msp = model_record(&sdoc);
        let geom = new_block(&mut sdoc, "DIM_GEOM");
        add_entity(
            &mut sdoc,
            geom,
            json!({
                "type": "LINE",
                "attribs": {"layer": "0", "start": [0.0, 0.0, 0.0], "end": [1.0, 0.5, 0.0]}
            }),
        );
        let mut dim = Map::new();
        dim.insert("layer".into(), json!("DIM_NEW_LAYER"));
        dim.insert("dimtype".into(), json!(32));
        dim.insert("geometry".into(), json!("DIM_GEOM"));
        dim.insert("defpoint".into(), json!([1.0, 0.5, 0.0]));
        dim.insert("defpoint2".into(), json!([0.25, 0.0, 0.0]));
        dim.insert("defpoint3".into(), json!([2.0, 0.0, 0.0]));
        dim.insert("extrusion".into(), json!([0.0, 0.0, 1.0]));
        dim.insert("insert".into(), json!([0.25, -0.2, 0.1]));
        dim.insert("text_midpoint".into(), json!([0.75, 0.5, 0.25]));
        add_entity(
            &mut sdoc,
            msp,
            json!({"type": "DIMENSION", "attribs": Value::Object(dim)}),
        );
        add_entity(
            &mut sdoc,
            msp,
            json!({
                "type": "LINE",
                "attribs": {"layer": "0", "start": [5.0, 0.0, 0.0], "end": [6.0, 0.5, 0.0]}
            }),
        );

        let mut tdoc = Drawing::new("AC1027").unwrap();
        let result =
            load_modelspace(&mut sdoc, &mut tdoc, ConflictPolicy::XrefPrefix, Some("src.dxf".into()));
        assert_eq!(result, Ok(()));

        let layer = tdoc.tables.get(LAYER, &pystr("src$0$DIM_NEW_LAYER")).unwrap()[0];
        let dimstyle = tdoc.tables.get(DIMSTYLE, &pystr("src$0$Standard")).unwrap()[0];
        let geometry = tdoc.tables.get(BLOCK_RECORD, &pystr("src$0$DIM_GEOM")).unwrap()[0];
        let handle_num = |doc: &Drawing, id: Id| {
            u64::from_str_radix(&handle_str(&doc.tables.db, id).unwrap(), 16).unwrap()
        };
        let (layer_handle, dimstyle_handle, geometry_handle) = (
            handle_num(&tdoc, layer),
            handle_num(&tdoc, dimstyle),
            handle_num(&tdoc, geometry),
        );
        assert!(
            layer_handle < dimstyle_handle && dimstyle_handle < geometry_handle,
            "DIMENSION must register a new layer before dimstyle and geometry block: \
             layer={layer_handle:X} dimstyle={dimstyle_handle:X} geometry={geometry_handle:X}"
        );
    }

    #[test]
    fn xref_viewport_registers_frozen_layer_before_sun_handle() {
        let mut sdoc = Drawing::new("AC1027").unwrap();
        sdoc.tables
            .add_layer(
                &pystr("VPF_T"),
                Some(PyVal::Int(3)),
                None,
                None,
                None,
                None,
                Vec::new(),
            )
            .unwrap();
        sdoc.new_layout("VP_REG").unwrap();
        let vp =
            crate::layer_ovr::add_viewport(&mut sdoc, "VP_REG", &[5.0, 5.0], [4.0, 3.0], &[0.0, 0.0], 10.0, 2)
                .unwrap();
        sdoc.tables.db.records[vp].extra.frozen = vec!["VPF_T".to_string()];
        let owner = handle_str(&sdoc.tables.db, sdoc.rootdict).unwrap();
        let sun = crate::layer_ovr::objects_new_entity(
            &mut sdoc,
            "SUN",
            &[("owner".to_string(), json!(owner))],
        )
        .unwrap();
        let sun_handle = handle_str(&sdoc.tables.db, sun).unwrap();
        sdoc.tables.db.set_ns(vp, "sun_handle", json!(sun_handle)).unwrap();

        let mut tdoc = Drawing::new("AC1027").unwrap();
        let mut loader = Loader::new(ConflictPolicy::Keep, Some("vpb2_test.dxf".into()));
        loader.load_paperspace_layout(&sdoc, "VP_REG").unwrap();
        loader.execute(&mut sdoc, &mut tdoc, "").unwrap();

        let layer = tdoc
            .tables
            .get(LAYER, &pystr("VPF_T"))
            .expect("VIEWPORT frozen layer VPF_T must be registered and copied")[0];
        let copied_sun = tdoc
            .tables
            .db
            .items()
            .find(|(_, id)| tdoc.tables.db.records[*id].entity.dxftype == "SUN")
            .map(|(_, id)| id)
            .expect("SUN object must be copied");
        let handle_num = |id: Id| {
            u64::from_str_radix(&handle_str(&tdoc.tables.db, id).unwrap(), 16).unwrap()
        };
        let (layer_handle, sun_handle) = (handle_num(layer), handle_num(copied_sun));
        assert!(
            layer_handle < sun_handle,
            "VIEWPORT frozen layer must register before viewport handle resources: \
             layer={layer_handle:X} sun={sun_handle:X}"
        );
        let mut frozen_viewport = None;
        for id in tdoc.layout_viewports("VP_REG").unwrap() {
            let record = &tdoc.tables.db.records[id];
            if record.entity.dxftype == "VIEWPORT"
                && record.extra.frozen.iter().any(|name| name == "VPF_T")
            {
                frozen_viewport = Some(id);
            }
        }
        let copied_vp = frozen_viewport.expect("copied VIEWPORT must freeze VPF_T");
        assert_eq!(
            tdoc.tables.db.records[copied_vp].extra.frozen,
            vec!["VPF_T".to_string()]
        );
    }

    #[test]
    fn xref_missing_source_paperspace_is_key_error() {
        let sdoc = Drawing::new("AC1027").unwrap();
        let tdoc = Drawing::new("AC1027").unwrap();
        let target = tdoc.layouts_get("Layout1").unwrap().block_record;
        let mut loader = Loader::new(ConflictPolicy::Keep, Some("vpr_test.dxf".into()));
        assert_eq!(
            loader.load_paperspace_layout(&sdoc, "VPL_RV_MISSING"),
            Err(PyErr::KeyError)
        );
        assert_eq!(
            loader.load_paperspace_layout_into(&sdoc, &tdoc, "VPL_RV_MISSING", target),
            Err(PyErr::KeyError)
        );
    }
}
