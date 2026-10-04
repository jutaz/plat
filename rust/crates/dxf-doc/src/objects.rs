//! OBJECTS section (`ezdxf.sections.objects.ObjectsSection`): typed DXF
//! objects generated from the Python classes (`tools/export_object_defs.py`)
//! and `DXFTagStorage` for all types Python does not register. Registered
//! types without a definition are reported as `Unsupported`.

use crate::entities::{events, find_subclass, mapping_of, slot, write_base, write_events, write_tail, Ev};
use crate::entitydb::{ns_err, parse_hex_py, EntityDb, Extra, Id, Kind, Obj, Record, Res};
use crate::pyval::PyErr;
use crate::view::typed_json;
use crate::tables::{code_of, extract_xdict, write_names, finish_appdata, first_tag_type, line, py_err, value_text};
use crate::tabledefs::defs as table_defs;
use dxf_codec::tag::{DxfTag, TagValue};
use dxf_codec::text::{write_items, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_entity::attr::Schema;
use dxf_entity::entity::Entity;
use dxf_entity::pipeline::{fast_load, is_r12, MappingEntry};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const RAW: &str = include_str!("../data/object_defs.json");

const DXF2000: &str = "AC1015";
const DICT_KEY_CODE: i64 = 3;
const DICT_VALUE_CODE: i32 = 350;
const DICT_SEARCH_CODES: [i64; 2] = [350, 360];
const XRECORD_CLONING_CODE: i32 = 280;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObjKind {
    Flat,
    Dictionary,
    Xrecord,
    Fieldlist,
    Sortents,
    Mlinestyle,
    Material,
    Visualstyle,
    Group,
    Spatialfilter,
    Idbuffer,
    Vba,
    Geodata,
}

#[derive(Debug)]
struct ObjDef {
    kind: ObjKind,
    schema: Schema,
    loads: Vec<(usize, HashMap<i32, MappingEntry>)>,
    min_version: String,
    export: [Option<Vec<Ev>>; 3],
}

struct Defs {
    registered: HashSet<String>,
    entries: HashMap<String, ObjDef>,
}

fn defs() -> &'static Defs {
    static DEFS: OnceLock<Defs> = OnceLock::new();
    DEFS.get_or_init(|| {
        let raw: Value = serde_json::from_str(RAW).expect("object_defs.json");
        let registered = raw["registered"]
            .as_array()
            .expect("registered")
            .iter()
            .map(|v| v.as_str().expect("name").to_string())
            .collect();
        let mut entries = HashMap::new();
        for (dxftype, e) in raw["entries"].as_object().expect("entries") {
            let kind = match e["kind"].as_str().expect("kind") {
                "flat" => ObjKind::Flat,
                "dictionary" => ObjKind::Dictionary,
                "fieldlist" => ObjKind::Fieldlist,
                "sortents" => ObjKind::Sortents,
                "mlinestyle" => ObjKind::Mlinestyle,
                "material" => ObjKind::Material,
                "visualstyle" => ObjKind::Visualstyle,
                "group" => ObjKind::Group,
                "spatialfilter" => ObjKind::Spatialfilter,
                "idbuffer" => ObjKind::Idbuffer,
                "vba" => ObjKind::Vba,
                "geodata" => ObjKind::Geodata,
                _ => ObjKind::Xrecord,
            };
            let loads = e["loads"]
                .as_array()
                .expect("loads")
                .iter()
                .map(|l| (l[0].as_u64().expect("selector") as usize, mapping_of(&l[1])))
                .collect();
            entries.insert(
                dxftype.clone(),
                ObjDef {
                    kind,
                    schema: Schema::from_json(&e["schema"]).expect("schema"),
                    loads,
                    min_version: e["min_version"].as_str().expect("min_version").to_string(),
                    export: [
                        events(&e["export"]["r12"]),
                        events(&e["export"]["r2000"]),
                        events(&e["export"]["r2007"]),
                    ],
                },
            );
        }
        Defs { registered, entries }
    })
}

fn is_str_item(item: &CompiledItem, code: i32) -> bool {
    matches!(item, CompiledItem::Tag(t) if t.code == code)
}

/// `Dictionary.load_dict`: entries stay unresolved handle strings.
fn load_dict(unprocessed: &[Value]) -> (Vec<(String, String)>, i32) {
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut handle: Option<String> = None;
    let mut key: Option<String> = None;
    let mut value_code = DICT_VALUE_CODE;
    for item in unprocessed {
        let code = item[1].as_i64().unwrap_or(-1);
        let value = item[2].as_str().map(str::to_string);
        if DICT_SEARCH_CODES.contains(&code) {
            value_code = code as i32;
            handle = value;
        } else if code == DICT_KEY_CODE {
            key = value;
        }
        if let (Some(k), Some(h)) = (&key, &handle) {
            if !k.is_empty() && !h.is_empty() {
                match entries.iter_mut().find(|(ek, _)| ek == k) {
                    Some(slot) => slot.1 = h.clone(),
                    None => entries.push((k.clone(), h.clone())),
                }
                handle = None;
                key = None;
            }
        }
    }
    (entries, value_code)
}

const MLINE_COUNT_CODE: i32 = 71;
const VSTYLE_XDATA_ANCHOR: i32 = 291;
const MATRIX_LEN: usize = 16;
const SPATIAL_FILTER_SUBCLASS: &str = "AcDbSpatialFilter";
const SPATIAL_MATRIX_CODE: i32 = 40;
const SPATIAL_MATRIX_VALUES: usize = 12;
const SPATIAL_IDENTITY: [f64; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
const GROUP_ITEM_CODE: i64 = 340;

/// `SpatialFilter._load_boundary_data`: matrices load only from at least 24
/// group 40 values (`IndexError` otherwise, which Python turns into a warning).
fn load_spatial(tags: &[CompiledItem]) -> Obj {
    let mut vertices: Vec<[f64; 2]> = Vec::new();
    let mut values: Vec<f64> = Vec::new();
    for item in tags {
        match item {
            CompiledItem::Vertex(v) if v.code == 10 => {
                vertices.push([v.coords.first().copied().unwrap_or(0.0), v.coords.get(1).copied().unwrap_or(0.0)])
            }
            CompiledItem::Tag(t) if t.code == SPATIAL_MATRIX_CODE => match &t.value {
                TagValue::Float(x) => values.push(*x),
                TagValue::Int(n) => values.push(*n as f64),
                TagValue::Str(_) => {}
            },
            _ => {}
        }
    }
    let (mut inverse, mut transform) = (SPATIAL_IDENTITY, SPATIAL_IDENTITY);
    if values.len() >= 2 * SPATIAL_MATRIX_VALUES {
        let tail = &values[values.len() - 2 * SPATIAL_MATRIX_VALUES..];
        inverse.copy_from_slice(&tail[..SPATIAL_MATRIX_VALUES]);
        transform.copy_from_slice(&tail[SPATIAL_MATRIX_VALUES..]);
    }
    Obj::Spatial { vertices, inverse, transform }
}
/// Fetch and export order of the mapper matrices (the last one reuses 43).
const MATERIAL_MATRIX_CODES: [i32; 7] = [43, 47, 49, 142, 144, 147, 43];

/// `fetch_matrix`: 16 values of one group code make a matrix; anything else
/// leaves the tags untouched.
fn fetch_matrix(tags: Vec<Value>, code: i32) -> (Vec<Value>, Option<Vec<f64>>) {
    let mut values: Vec<f64> = Vec::new();
    let mut remaining: Vec<Value> = Vec::new();
    let mut active = true;
    for tag in &tags {
        if active && tag[1].as_i64() == Some(code as i64) {
            values.push(tag[2].as_f64().unwrap_or(0.0));
            if values.len() == MATRIX_LEN {
                active = false;
            }
        } else {
            remaining.push(tag.clone());
        }
    }
    if values.len() == MATRIX_LEN {
        (remaining, Some(values))
    } else {
        (tags, None)
    }
}

fn load_matrices(unprocessed: &[Value]) -> Vec<Option<Vec<f64>>> {
    let mut tags = unprocessed.to_vec();
    let mut matrices = Vec::new();
    for code in MATERIAL_MATRIX_CODES {
        let (rest, matrix) = fetch_matrix(tags, code);
        tags = rest;
        matrices.push(matrix);
    }
    matrices
}
const SORT_HANDLE_CODE: i64 = 331;

/// `MLineStyleElements.parse_tags`: a color or linetype tag before the first
/// offset tag raises `TypeError` like the oracle's `None` collector.
fn mline_elements(tags: &[CompiledItem]) -> Res<Vec<[TagValue; 3]>> {
    let mut out: Vec<[TagValue; 3]> = Vec::new();
    let mut collector: Option<[TagValue; 3]> = None;
    for item in tags {
        let CompiledItem::Tag(tag) = item else {
            continue;
        };
        match tag.code {
            49 => {
                out.extend(collector.take());
                collector = Some([tag.value.clone(), TagValue::Int(0), TagValue::Str("BYLAYER".into())]);
            }
            62 => collector.as_mut().ok_or(PyErr::TypeError)?[1] = tag.value.clone(),
            6 => collector.as_mut().ok_or(PyErr::TypeError)?[2] = tag.value.clone(),
            _ => {}
        }
    }
    out.extend(collector);
    Ok(out)
}

/// `SortEntsTable.load_table`: pairs of 331/5 tags (a trailing odd tag is dropped).
fn load_sort_table(unprocessed: &[Value]) -> Res<Vec<(String, String)>> {
    let mut table: Vec<(String, String)> = Vec::new();
    for pair in unprocessed.chunks_exact(2) {
        if pair[0][1].as_i64() != Some(SORT_HANDLE_CODE) || pair[1][1].as_i64() != Some(5) {
            return Err(PyErr::DxfStructureError);
        }
        let key = pair[0][2].as_str().ok_or(PyErr::Unsupported)?.to_string();
        let value = pair[1][2].as_str().ok_or(PyErr::Unsupported)?.to_string();
        match table.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => table.push((key, value)),
        }
    }
    Ok(table)
}

const VBA_DATA_CODE: i32 = 310;
const VBA_CHUNK: usize = 127;
const GEO_VERSION_CODE: i32 = 90;
const GEO_DEFAULT_VERSION: i64 = 2;
const GEO_CSD_CHUNK: usize = 255;
const GEO_FACE_LEN: usize = 3;

fn handles_of(sub: &[CompiledItem]) -> Vec<String> {
    sub.iter()
        .filter(|i| code_of(i) == 330)
        .filter_map(|i| match i {
            CompiledItem::Tag(t) => match &t.value {
                TagValue::Str(s) => Some(s.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// `GeoData.load_coordinate_system_definition` + `load_mesh_data` (version > 1).
fn load_geo(unprocessed: &[Value], version: i64) -> Res<Obj> {
    let (src, target) = if version < 2 { (12, 13) } else { (13, 14) };
    let mut lines = String::new();
    let (mut source, mut dest): (Vec<[f64; 2]>, Vec<[f64; 2]>) = (Vec::new(), Vec::new());
    let mut faces: Vec<Vec<i64>> = Vec::new();
    let mut face: Vec<i64> = Vec::new();
    for item in unprocessed {
        let code = item[1].as_i64().unwrap_or(-1);
        match (item[0].as_str(), code) {
            (Some("tag"), 301 | 303) => lines.push_str(&item[2].as_str().unwrap_or("").replace("^J", "\n")),
            (Some("vertex"), c) if c == src || c == target => {
                let coords: Vec<f64> = item[2].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
                let [x, y] = coords[..] else { return Err(PyErr::ValueError) };
                if c == src { source.push([x, y]) } else { dest.push([x, y]) }
            }
            (Some("tag"), 97..=99) => {
                if code == 97 && !face.is_empty() {
                    if face.len() != GEO_FACE_LEN {
                        return Err(PyErr::DxfStructureError);
                    }
                    faces.push(std::mem::take(&mut face));
                }
                face.push(item[2].as_i64().unwrap_or(0));
            }
            _ => {}
        }
    }
    if !face.is_empty() {
        faces.push(face);
    }
    if source.len() != dest.len() {
        return Err(PyErr::DxfStructureError);
    }
    Ok(Obj::Geo { csd: lines, source, target: dest, faces })
}

/// `split_mtext_string(text, size)`.
fn split_mtext(text: &str, size: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut chunks = Vec::new();
    let mut pos = 0;
    loop {
        let end = (pos + size).min(chars.len());
        let mut chunk: Vec<char> = chars.get(pos..end).unwrap_or(&[]).to_vec();
        if chunk.is_empty() {
            return chunks;
        }
        if chunk.len() < size {
            chunks.push(chunk.into_iter().collect());
            return chunks;
        }
        pos += size;
        if chunk.last() == Some(&'^') {
            chunk.pop();
            pos -= 1;
        }
        chunks.push(chunk.into_iter().collect());
    }
}

fn tag_line(out: &mut String, code: i32, value: &TagValue) {
    out.push_str(&write_items(&[CompiledItem::Tag(DxfTag { code, value: value.clone() })]));
}

fn load_typed(def: &ObjDef, dxftype: &str, version: &str, tags: &XTags, xdict: Option<String>) -> Res<Record> {
    let mut entity = Entity::load(dxftype, def.schema.clone(), &HashMap::new(), tags);
    finish_appdata(&mut entity);
    // Loading without an owner tag leaves the key unset (`rewire` skips `None`).
    if entity.ns.attr("owner").map_err(ns_err)?.is_null() {
        entity.ns.discard("owner");
    }
    let mut obj = None;
    if def.kind == ObjKind::Xrecord {
        let sub = tags.subclasses.get(1).ok_or(PyErr::DxfStructureError)?;
        let mut start = 1;
        if sub.len() > 1 && version >= DXF2000 && matches!(&sub[1], CompiledItem::Tag(t) if t.code == XRECORD_CLONING_CODE) {
            if let CompiledItem::Tag(t) = &sub[1] {
                entity.ns.set("cloning", t.value.to_json()).map_err(ns_err)?;
                start = 2;
            }
        }
        obj = Some(Obj::Xrecord(sub[start.min(sub.len())..].to_vec()));
    } else {
        let r12 = is_r12(tags.subclasses.len(), Some(version));
        let mut subclasses = tags.subclasses.clone();
        if def.kind == ObjKind::Mlinestyle {
            let sub = subclasses.get(1).ok_or(PyErr::DxfStructureError)?;
            if let Some(index) = sub.iter().position(|i| code_of(i) == MLINE_COUNT_CODE) {
                obj = Some(Obj::MLine(mline_elements(&sub[index + 1..])?));
                subclasses[1].truncate(index);
            } else {
                obj = Some(Obj::MLine(Vec::new()));
            }
        }
        if def.kind == ObjKind::Spatialfilter {
            match find_subclass(&subclasses, SPATIAL_FILTER_SUBCLASS).cloned() {
                Some(found) => {
                    obj = Some(load_spatial(&found));
                    subclasses = vec![subclasses[0].clone(), found];
                }
                None => {
                    obj = Some(Obj::Spatial { vertices: Vec::new(), inverse: SPATIAL_IDENTITY, transform: SPATIAL_IDENTITY });
                    subclasses = vec![subclasses[0].clone()];
                }
            }
        }
        if def.kind == ObjKind::Visualstyle {
            let sub = subclasses.get(1).filter(|s| !s.is_empty()).ok_or(PyErr::DxfStructureError)?;
            let index = sub
                .iter()
                .position(|i| code_of(i) == VSTYLE_XDATA_ANCHOR)
                .ok_or(PyErr::DxfValueError)?;
            obj = Some(Obj::VStyle(sub[index + 1..].to_vec()));
            subclasses[1].truncate(index + 1);
        }
        if def.kind == ObjKind::Idbuffer {
            let index = if dxftype == "LAYER_FILTER" { 2 } else { 1 };
            let sub = subclasses.get(index).ok_or(PyErr::DxfStructureError)?;
            obj = Some(Obj::Handles(handles_of(sub)));
        }
        if def.kind == ObjKind::Vba {
            let sub = subclasses.get(1).ok_or(PyErr::IndexError)?;
            let data = sub.iter().filter_map(|i| match i {
                CompiledItem::Binary(b) if b.code == VBA_DATA_CODE => Some(b.data.clone()),
                _ => None,
            });
            obj = Some(Obj::Bytes(data.flatten().collect()));
        }
        if def.kind == ObjKind::Geodata {
            let version = match subclasses.get(1).and_then(|sub| sub.get(1)) {
                Some(CompiledItem::Tag(t)) if t.code == GEO_VERSION_CODE => t.value.to_json().as_i64().unwrap_or(GEO_DEFAULT_VERSION),
                _ => GEO_DEFAULT_VERSION,
            };
            let loaded = fast_load(&def.loads[0].1, &subclasses, def.loads[0].0, r12).map_err(|e| py_err(&e))?;
            for (key, value) in loaded.values {
                if key == "handle" || key == "owner" {
                    continue;
                }
                entity.ns.unprotected_set(&key, value);
            }
            if version > 1 {
                obj = Some(load_geo(&loaded.unprocessed, version)?);
            } else {
                entity.ns.discard("north_direction");
                obj = Some(Obj::Geo { csd: String::new(), source: Vec::new(), target: Vec::new(), faces: Vec::new() });
            }
        }
        if def.kind == ObjKind::Fieldlist {
            if subclasses.len() < 3 {
                return Err(PyErr::DxfStructureError);
            }
            let handles = subclasses[1].iter().filter(|i| code_of(i) == 330).filter_map(|i| match i {
                CompiledItem::Tag(t) => match &t.value {
                    TagValue::Str(s) => Some(s.clone()),
                    _ => None,
                },
                _ => None,
            });
            obj = Some(Obj::Handles(handles.collect()));
        }
        for (index, (selector, mapping)) in def.loads.iter().enumerate().filter(|_| def.kind != ObjKind::Geodata) {
            let loaded = fast_load(mapping, &subclasses, *selector, r12).map_err(|e| py_err(&e))?;
            for (key, value) in loaded.values {
                if key == "handle" || key == "owner" {
                    continue;
                }
                entity.ns.unprotected_set(&key, value);
            }
            if index == 0 && def.kind == ObjKind::Group {
                let mut handles: Vec<String> = Vec::new();
                for item in &loaded.unprocessed {
                    if item[1].as_i64() != Some(GROUP_ITEM_CODE) {
                        continue;
                    }
                    let handle = item[2].as_str().ok_or(PyErr::Unsupported)?.to_string();
                    if !handles.contains(&handle) {
                        handles.push(handle);
                    }
                }
                obj = Some(Obj::Group(handles));
            }
            if index == 0 && def.kind == ObjKind::Material {
                obj = Some(Obj::Material(load_matrices(&loaded.unprocessed)));
            }
            if index == 0 && def.kind == ObjKind::Sortents {
                obj = Some(Obj::Sort(load_sort_table(&loaded.unprocessed)?));
            }
            if index == 0 && def.kind == ObjKind::Dictionary {
                let (entries, value_code) = load_dict(&loaded.unprocessed);
                obj = Some(Obj::Dict { entries, value_code });
            }
        }
        if def.kind == ObjKind::Dictionary && obj.is_none() {
            obj = Some(Obj::Dict { entries: Vec::new(), value_code: DICT_VALUE_CODE });
        }
    }
    let extra = Extra { obj, ..Extra::default() };
    Ok(Record { kind: Kind::Object, entity, pattern: None, xdict, base: Vec::new(), extra: extra.into() })
}

/// `DXFTagStorage.load`: the tags stay as they are.
fn load_storage(dxftype: &str, tags: &XTags, xdict: Option<String>) -> Res<Record> {
    let empty = HashMap::new();
    let mut entity = Entity::load(dxftype, table_defs().foreign_schema.clone(), &empty, tags);
    finish_appdata(&mut entity);
    let paperspace = match find_subclass(&tags.subclasses, "AcDbEntity") {
        Some(sub) => match sub.iter().find(|i| is_str_item(i, 67)) {
            Some(CompiledItem::Tag(t)) => t.value.to_json(),
            _ => json!(0),
        },
        None => json!(0),
    };
    entity.ns.unprotected_set("paperspace", paperspace);
    let subclasses = tags.subclasses.iter().skip(1).cloned().collect();
    let obj = Obj::Storage { subclasses, embedded: tags.embedded.clone() };
    let base = tags.subclasses[0].clone();
    Ok(Record {
        kind: Kind::Object,
        entity,
        pattern: None,
        xdict,
        base,
        extra: Extra { obj: Some(obj), ..Extra::default() }.into(),
    })
}

/// `factory.load` for an entity of the OBJECTS section.
pub fn load_object(version: &str, tags: &XTags) -> Res<Record> {
    let dxftype = first_tag_type(tags)?;
    let xdict = extract_xdict(tags)?;
    let d = defs();
    if let Some(def) = d.entries.get(&dxftype) {
        return load_typed(def, &dxftype, version, tags, xdict);
    }
    if d.registered.contains(&dxftype) {
        return Err(PyErr::Unsupported);
    }
    load_storage(&dxftype, tags, xdict)
}

/// `EntityDB.add` after loading (`factory.bind` while `doc.is_loading`).
pub fn bind_object(db: &mut EntityDb, id: Id) -> Res<()> {
    db.add(id)
}

const LAYOUT_MODEL_FLAG: i64 = 1024;

/// `DXFLayout.export_entity`: the model type flag follows the layout name.
fn set_model_type_flag(db: &mut EntityDb, id: Id) -> Res<()> {
    let ns = &mut db.records[id].entity.ns;
    let is_model = match ns.attr("name").map_err(ns_err)? {
        Value::String(name) => name.to_uppercase() == "MODEL",
        _ => return Err(PyErr::Unsupported),
    };
    let flags = ns.get("plot_layout_flags", json!(0)).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
    let flags = if is_model { flags | LAYOUT_MODEL_FLAG } else { flags & !LAYOUT_MODEL_FLAG };
    ns.set("plot_layout_flags", json!(flags)).map_err(ns_err)
}

fn export_typed(db: &mut EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    let dxftype = db.records[id].entity.dxftype.clone();
    let def = defs().entries.get(&dxftype).ok_or(PyErr::Unsupported)?;
    if version < def.min_version.as_str() {
        return Ok(());
    }
    if dxftype == "LAYOUT" {
        set_model_type_flag(db, id)?;
    }
    if def.kind == ObjKind::Group {
        // `preprocess_export` purges through `doc.layouts`, which the stand-in
        // document of the oracle does not have (`TypeError`).
        if !db.groups_resolved {
            return Err(PyErr::TypeError);
        }
        return export_group(db, id, version, out);
    }
    let record = &db.records[id];
    write_base(db, id, version, out)?;
    let ns = &record.entity.ns;
    // `export_base_class` writes the stored `None` owner literally.
    if version >= DXF2000 && ns.hasattr("owner") && ns.attr("owner").map_err(ns_err)?.is_null() && out.ends_with("330\n0\n") {
        out.truncate(out.len() - "330\n0\n".len());
        line(out, 330, "None");
    }
    match (&record.extra.obj, def.kind) {
        (Some(Obj::Xrecord(payload)), _) => {
            line(out, 100, "AcDbXrecord");
            let cloning = value_text(&ns.attr("cloning").map_err(ns_err)?)?;
            line(out, XRECORD_CLONING_CODE, &cloning);
            out.push_str(&write_items(payload));
        }
        (Some(Obj::Dict { entries, value_code }), _) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            let split = events.iter().position(|e| matches!(e, Ev::Names(_))).map_or(0, |p| p + 1);
            write_events(ns, &events[..split], version, out)?;
            for (key, handle) in entries {
                line(out, DICT_KEY_CODE as i32, key);
                line(out, *value_code, handle);
            }
            write_events(ns, &events[split..], version, out)?;
        }
        (Some(Obj::Handles(handles)), ObjKind::Idbuffer) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            write_events(ns, events, version, out)?;
            for handle in handles {
                line(out, 330, handle);
            }
        }
        (Some(Obj::Bytes(data)), _) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            write_events(ns, events, version, out)?;
            line(out, 90, &data.len().to_string());
            for chunk in data.chunks(VBA_CHUNK) {
                out.push_str(&write_items(&[CompiledItem::Binary(dxf_codec::tag::DxfBinaryTag { code: VBA_DATA_CODE, data: chunk.to_vec() })]));
            }
        }
        (Some(Obj::Geo { csd, source, target, faces }), _) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            let [marker, main, tail] = events else { return Err(PyErr::Unsupported) };
            write_events(ns, std::slice::from_ref(marker), version, out)?;
            write_events(ns, std::slice::from_ref(main), version, out)?;
            let mut chunks = split_mtext(&csd.replace('\n', "^J"), GEO_CSD_CHUNK);
            if chunks.is_empty() {
                chunks.push(String::new());
            }
            let last = chunks.pop().unwrap_or_default();
            for chunk in &chunks {
                line(out, 303, chunk);
            }
            line(out, 301, &last);
            write_events(ns, std::slice::from_ref(tail), version, out)?;
            if source.len() != target.len() {
                return Err(PyErr::DxfStructureError);
            }
            let version_no = ns.attr("version").map_err(ns_err)?.as_i64().unwrap_or(GEO_DEFAULT_VERSION);
            let (src, dst) = if version_no < 2 { (12, 13) } else { (13, 14) };
            line(out, 93, &source.len().to_string());
            for (s, t) in source.iter().zip(target) {
                for (code, point) in [(src, s), (dst, t)] {
                    tag_line(out, code, &TagValue::Float(point[0]));
                    tag_line(out, code + 10, &TagValue::Float(point[1]));
                }
            }
            line(out, 96, &faces.len().to_string());
            for face in faces {
                let [f1, f2, f3] = face[..] else { return Err(PyErr::DxfStructureError) };
                for (code, index) in [(97, f1), (98, f2), (99, f3)] {
                    line(out, code, &index.to_string());
                }
            }
        }
        (Some(Obj::Handles(handles)), _) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            let split = events.iter().position(|e| matches!(e, Ev::Names(_))).map_or(0, |p| p + 1);
            write_events(ns, &events[..split], version, out)?;
            for handle in handles {
                line(out, 330, handle);
            }
            write_events(ns, &events[split..], version, out)?;
        }
        (Some(Obj::Sort(table)), _) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            write_events(ns, events, version, out)?;
            line(out, 330, &value_text(&ns.attr("block_record_handle").map_err(ns_err)?)?);
            for (handle, sort_handle) in table {
                line(out, SORT_HANDLE_CODE as i32, handle);
                line(out, 5, sort_handle);
            }
        }
        (Some(Obj::Spatial { vertices, inverse, transform }), _) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            let (markers, names) = events.split_at(events.len().saturating_sub(1));
            write_events(ns, markers, version, out)?;
            line(out, 70, &vertices.len().to_string());
            for [x, y] in vertices {
                tag_line(out, 10, &TagValue::Float(*x));
                tag_line(out, 20, &TagValue::Float(*y));
            }
            write_events(ns, names, version, out)?;
            for (flag, distance, code) in [
                ("has_front_clipping_plane", "front_clipping_plane_distance", 72),
                ("has_back_clipping_plane", "back_clipping_plane_distance", 73),
            ] {
                let enabled = ns.attr(flag).map_err(ns_err)?;
                line(out, code, &value_text(&enabled)?);
                if enabled.as_i64().map_or(true, |n| n != 0) {
                    line(out, code - 32, &value_text(&ns.attr(distance).map_err(ns_err)?)?);
                }
            }
            for value in inverse.iter().chain(transform.iter()) {
                tag_line(out, SPATIAL_MATRIX_CODE, &TagValue::Float(*value));
            }
        }
        (Some(Obj::Material(matrices)), _) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            let mut names_seen = 0;
            for event in events {
                write_events(ns, std::slice::from_ref(event), version, out)?;
                if !matches!(event, Ev::Names(_)) {
                    continue;
                }
                names_seen += 1;
                let Some(code) = MATERIAL_MATRIX_CODES.get(names_seen - 1) else {
                    continue;
                };
                for value in matrices[names_seen - 1].iter().flatten() {
                    tag_line(out, *code, &TagValue::Float(*value));
                }
            }
        }
        (Some(Obj::VStyle(xdata)), _) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            write_events(ns, events, version, out)?;
            out.push_str(&write_items(xdata));
        }
        (Some(Obj::MLine(elements)), _) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            write_events(ns, events, version, out)?;
            line(out, MLINE_COUNT_CODE, &elements.len().to_string());
            for [offset, color, linetype] in elements {
                tag_line(out, 49, offset);
                tag_line(out, 62, color);
                tag_line(out, 6, linetype);
            }
        }
        _ => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            write_events(ns, events, version, out)?;
        }
    }
    write_tail(db, id, version, out)
}

/// `DXFGroup.export_entity`; the entities are written in handle order.
fn export_group(db: &EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    write_base(db, id, version, out)?;
    line(out, 100, "AcDbGroup");
    let ns = &db.records[id].entity.ns;
    let names = ["description", "unnamed", "selectable"].map(String::from);
    write_names(ns, &names, version, out)?;
    if let Some(Obj::Group(handles)) = &db.records[id].extra.obj {
        let mut sorted = handles.clone();
        sorted.sort();
        for handle in sorted {
            line(out, GROUP_ITEM_CODE as i32, &handle);
        }
    }
    write_tail(db, id, version, out)
}

pub(crate) fn export_storage(db: &EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    write_base(db, id, version, out)?;
    if let Some(Obj::Storage { subclasses, embedded }) = &db.records[id].extra.obj {
        for sub in subclasses {
            out.push_str(&write_items(sub));
        }
        for tags in embedded.iter().flatten() {
            out.push_str(&write_items(tags));
        }
    }
    write_tail(db, id, version, out)
}

/// `DXFEntity.export_dxf` of an object.
pub fn export_object(db: &mut EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    match db.records[id].extra.obj {
        Some(Obj::Storage { .. }) => export_storage(db, id, version, out),
        _ if crate::xref_more::is_local_object(&db.records[id].entity.dxftype) => crate::xref_more::export_local(db, id, version, out),
        _ => export_typed(db, id, version, out),
    }
}

/// Extra JSON view fields of an object record.
pub fn object_view(db: &EntityDb, id: Id) -> Value {
    let items = |tags: &[CompiledItem]| Value::Array(tags.iter().map(CompiledItem::to_json).collect());
    match &db.records[id].extra.obj {
        Some(Obj::Dict { entries, value_code }) => json!({"dict": entries, "value_code": value_code}),
        Some(Obj::Xrecord(tags)) => json!({"payload": items(tags)}),
        Some(Obj::Sort(table)) => json!({"table": table}),
        Some(Obj::Handles(handles)) => json!({"handles": handles}),
        Some(Obj::Bytes(data)) => json!({"data": data}),
        Some(Obj::Geo { csd, source, target, faces }) => json!({
            "csd": csd,
            "source": source,
            "target": target,
            "faces": faces,
        }),
        Some(Obj::Material(matrices)) => json!({
            "matrices": matrices.iter().map(|m| m.as_ref().map(|v| v.iter().map(|x| typed_json(&json!(x))).collect::<Vec<_>>())).collect::<Vec<_>>(),
        }),
        Some(Obj::Group(handles)) => {
            let mut sorted = handles.clone();
            sorted.sort();
            json!({"handles": sorted})
        }
        Some(Obj::Spatial { vertices, inverse, transform }) => {
            let floats = |v: &[f64]| v.iter().map(|x| typed_json(&json!(x))).collect::<Vec<_>>();
            json!({
                "vertices": vertices.iter().map(|v| floats(v)).collect::<Vec<_>>(),
                "inverse": floats(inverse),
                "transform": floats(transform),
            })
        }
        Some(Obj::VStyle(xdata)) => json!({"xdata": items(xdata)}),
        Some(Obj::MLine(elements)) => json!({
            "elements": elements.iter().map(|e| e.iter().map(|v| typed_json(&v.to_json())).collect::<Vec<_>>()).collect::<Vec<_>>(),
        }),
        Some(Obj::Storage { subclasses, embedded }) => json!({
            "storage": subclasses.iter().map(|s| items(s)).collect::<Vec<_>>(),
            "embedded": embedded.as_ref().map(|e| e.iter().map(|s| items(s)).collect::<Vec<_>>()),
        }),
        None => Value::Null,
    }
}

const OBJECT_TABLE_NAMES: [&str; 11] = [
    "ACAD_COLOR",
    "ACAD_GROUP",
    "ACAD_LAYOUT",
    "ACAD_MATERIAL",
    "ACAD_MLEADERSTYLE",
    "ACAD_MLINESTYLE",
    "ACAD_PLOTSETTINGS",
    "ACAD_PLOTSTYLENAME",
    "ACAD_SCALELIST",
    "ACAD_TABLESTYLE",
    "ACAD_VISUALSTYLE",
];

#[derive(Debug, Clone, Default)]
pub struct ObjectsSection {
    ids: Vec<Id>,
}

/// `ObjectsSection.new_entity` for a DICTIONARY-like or flat object.
pub(crate) fn new_object(db: &mut EntityDb, section: &mut ObjectsSection, dxftype: &str, attribs: &[(&str, Value)]) -> Res<Id> {
    let def = defs().entries.get(dxftype).ok_or(PyErr::Unsupported)?;
    let mut ns = dxf_entity::ns::Namespace::new(def.schema.clone());
    if dxftype == "MATERIAL" {
        for (key, value) in [("diffuse_color_method", json!(1)), ("diffuse_color_value", json!(-1023410177))] {
            ns.set(key, value).map_err(ns_err)?;
        }
    }
    for (key, value) in attribs {
        ns.set(key, value.clone()).map_err(ns_err)?;
    }
    let entity = Entity { dxftype: dxftype.to_string(), ns, appdata: Vec::new(), xdata: Vec::new(), reactors: HashSet::new(), alive: true };
    let obj = match def.kind {
        ObjKind::Dictionary => Some(Obj::Dict { entries: Vec::new(), value_code: DICT_VALUE_CODE }),
        ObjKind::Sortents => Some(Obj::Sort(Vec::new())),
        ObjKind::Xrecord => Some(Obj::Xrecord(Vec::new())),
        ObjKind::Mlinestyle => Some(Obj::MLine(Vec::new())),
        ObjKind::Material => Some(Obj::Material(vec![None; 7])),
        ObjKind::Idbuffer => Some(Obj::Handles(Vec::new())),
        ObjKind::Vba => Some(Obj::Bytes(Vec::new())),
        ObjKind::Geodata => Some(Obj::Geo { csd: String::new(), source: Vec::new(), target: Vec::new(), faces: Vec::new() }),
        _ => None,
    };
    let id = db.push(Record { kind: Kind::Object, entity, pattern: None, xdict: None, base: Vec::new(), extra: Extra { obj, ..Extra::default() }.into() });
    db.add(id)?;
    section.ids.push(id);
    Ok(id)
}

pub(crate) fn dict_entries(db: &mut EntityDb, id: Id) -> Res<&mut Vec<(String, String)>> {
    match &mut db.alive_mut(id)?.extra.obj {
        Some(Obj::Dict { entries, .. }) => Ok(entries),
        _ => Err(PyErr::Unsupported),
    }
}

/// `Dictionary.add` of an entity that is not a handle string.
pub(crate) fn dict_add(db: &mut EntityDb, dict: Id, key: &str, entity: Id) -> Res<()> {
    let handle = db.handle_of(entity)?.ok_or(PyErr::Unsupported)?;
    let entries = dict_entries(db, dict)?;
    match entries.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = handle,
        None => entries.push((key.to_string(), handle)),
    }
    Ok(())
}

impl ObjectsSection {
    /// `ObjectsSection(doc, entities)`: the first entity has to be the head.
    pub fn new(db: &EntityDb, ids: Option<Vec<Id>>) -> Res<Self> {
        let Some(ids) = ids else {
            return Ok(Self::default());
        };
        let first = *ids.first().ok_or(PyErr::Named("StopIteration"))?;
        let head = &db.records[first];
        let is_objects = head.entity.dxftype == "SECTION"
            && matches!(head.base.get(1), Some(CompiledItem::Tag(t)) if t.code == 2
                && matches!(&t.value, TagValue::Str(s) if s == "OBJECTS"));
        if !is_objects {
            return Err(PyErr::DxfStructureError);
        }
        Ok(Self { ids: ids[1..].to_vec() })
    }

    /// `ObjectsSection.rootdict`.
    pub fn rootdict(&mut self, db: &mut EntityDb) -> Res<Id> {
        if let Some(&first) = self.ids.first() {
            return Ok(first);
        }
        new_object(db, self, "DICTIONARY", &[("owner", json!("0")), ("hard_owned", json!(false))])
    }

    /// `ObjectsSection.setup_object_management_tables`.
    pub fn setup_object_management_tables(&mut self, db: &mut EntityDb, rootdict: Id) -> Res<()> {
        let root_handle = db.handle_of(rootdict)?.ok_or(PyErr::Unsupported)?;
        for name in OBJECT_TABLE_NAMES {
            let entry = dict_entries(db, rootdict)?.iter().find(|(k, _)| k == name).map(|(_, h)| h.clone());
            let existing = entry.as_deref().and_then(|h| db.get(h)).filter(|&id| db.records[id].entity.alive);
            if let Some(id) = existing {
                if db.records[id].entity.dxftype == "DICTIONARY" || db.records[id].entity.dxftype == "ACDBDICTIONARYWDFLT" {
                    continue;
                }
            }
            let created = if name == "ACAD_PLOTSTYLENAME" {
                let dict = new_object(
                    db,
                    self,
                    "ACDBDICTIONARYWDFLT",
                    &[("owner", json!(root_handle)), ("default", json!("0")), ("hard_owned", json!(false))],
                )?;
                let dict_handle = db.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
                let placeholder = new_object(db, self, "ACDBPLACEHOLDER", &[("owner", json!(dict_handle))])?;
                let placeholder_handle = db.handle_of(placeholder)?.ok_or(PyErr::Unsupported)?;
                db.set_ns(dict, "default", json!(placeholder_handle))?;
                dict_add(db, dict, "Normal", placeholder)?;
                dict_add(db, rootdict, name, dict)?;
                dict
            } else {
                let dict = new_object(db, self, "DICTIONARY", &[("owner", json!(root_handle)), ("hard_owned", json!(false))])?;
                dict_add(db, rootdict, name, dict)?;
                dict
            };
            let Some(old) = entry.filter(|h| parse_hex_py(h).is_some()) else { continue };
            if db.reset_handle(created, &old)? {
                dict_add(db, rootdict, name, created)?;
            }
        }
        Ok(())
    }

    /// `ObjectsSection.add_object`.
    pub fn add_object(&mut self, id: Id) {
        self.ids.push(id);
    }

    /// `ObjectsSection.delete_entity` without the database part.
    pub fn remove(&mut self, id: Id) {
        self.ids.retain(|&i| i != id);
    }

    /// `ObjectsSection.purge`: drops destroyed objects from the entity space.
    pub fn purge(&mut self, db: &EntityDb) {
        self.ids.retain(|&i| db.records[i].entity.alive);
    }

    pub fn ids(&self) -> &[Id] {
        &self.ids
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn export_dxf(&self, db: &mut EntityDb, version: &str, out: &mut String) -> Res<()> {
        out.push_str("  0\nSECTION\n  2\nOBJECTS\n");
        for &id in &self.ids {
            if db.records[id].entity.alive {
                export_object(db, id, version, out)?;
            }
        }
        line(out, 0, "ENDSEC");
        Ok(())
    }
}
