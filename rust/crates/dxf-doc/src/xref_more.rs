//! `ezdxf.xref` resources of IMAGE, UNDERLAY and MLINE entities and the
//! raster / wipeout settings copy.

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::image_doc;
use crate::objects::{dict_add, dict_entries, new_object};
use crate::pyval::{PyErr, PyVal};
use crate::xref::{collection_get, ConflictPolicy, ACAD_MLINESTYLE};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub(crate) const MORE_GRAPHICS: [&str; 6] = ["IMAGE", "WIPEOUT", "MLINE", "PDFUNDERLAY", "DWFUNDERLAY", "DGNUNDERLAY"];
pub(crate) const DEFINITIONS: [&str; 4] = ["IMAGEDEF", "PDFDEFINITION", "DWFDEFINITION", "DGNDEFINITION"];
const IMAGE_DEF_HANDLE: &str = "image_def_handle";
const IMAGE_REACTOR_HANDLE: &str = "image_def_reactor_handle";
const UNDERLAY_DEF_HANDLE: &str = "underlay_def_handle";
const IMAGE_DICT: &str = "ACAD_IMAGE_DICT";
const IMAGE_VARS: &str = "ACAD_IMAGE_VARS";
const WIPEOUT_VARS: &str = "ACAD_WIPEOUT_VARS";
const REVERSE_RASTER_UNITS: [&str; 9] = ["none", "mm", "cm", "m", "km", "in", "ft", "yd", "mi"];

pub(crate) fn is_underlay(dxftype: &str) -> bool {
    matches!(dxftype, "PDFUNDERLAY" | "DWFUNDERLAY" | "DGNUNDERLAY")
}

/// The handle mapping, conflict policy and XREF name of a transfer.
pub(crate) struct Mapper<'a> {
    pub policy: ConflictPolicy,
    pub xref_prefix: &'a str,
    pub handle_mapping: &'a HashMap<String, String>,
}

/// The documents carry no underlay key generator: continue after the highest
/// `Underlay%05d` key of the definition dictionaries.
fn next_underlay_key(doc: &mut Drawing) -> Res<u64> {
    let mut next = 1;
    for fmt in ["PDF", "DWF", "DGN"] {
        let Some(dict) = dict_entry(doc, doc.rootdict, &format!("ACAD_{fmt}DEFINITIONS"))? else { continue };
        for (key, _) in dict_entries(&mut doc.tables.db, dict)?.iter() {
            if let Some(n) = key.strip_prefix("Underlay").and_then(|n| n.parse::<u64>().ok()) {
                next = next.max(n + 1);
            }
        }
    }
    Ok(next)
}

fn handle_of(doc: &Drawing, id: Id) -> Res<String> {
    doc.tables.db.handle_of(id)?.ok_or(PyErr::AssertionError)
}

fn opt_handle(doc: &Drawing, id: Id, key: &str) -> Res<Option<String>> {
    match doc.tables.db.alive(id)?.entity.ns.get(key, Value::Null).map_err(ns_err)? {
        Value::String(h) => Ok(Some(h)),
        _ => Ok(None),
    }
}

fn alive_entity(doc: &Drawing, handle: &str) -> Option<Id> {
    doc.tables.db.get(handle).filter(|&id| doc.tables.db.records[id].entity.alive)
}

fn dict_entry(doc: &mut Drawing, dict: Id, key: &str) -> Res<Option<Id>> {
    let handle = dict_entries(&mut doc.tables.db, dict)?.iter().find(|(k, _)| k == key).map(|(_, h)| h.clone());
    Ok(handle.and_then(|h| doc.tables.db.get(&h)))
}

fn has_key(doc: &mut Drawing, dict: Id, key: &str) -> Res<bool> {
    Ok(dict_entries(&mut doc.tables.db, dict)?.iter().any(|(k, _)| k == key))
}

fn add_reactor(doc: &mut Drawing, id: Id, reactor: &str) -> Res<()> {
    doc.tables.db.alive_mut(id)?.entity.reactors.insert(reactor.to_string());
    Ok(())
}

/// `Image.post_bind_hook` of a copy bound to another document: the new
/// IMAGEDEF_REACTOR is not linked to the IMAGEDEF yet.
pub(crate) fn create_image_reactor(tdoc: &mut Drawing, clone: Id) -> Res<()> {
    tdoc.tables.db.records[clone].entity.ns.discard(IMAGE_REACTOR_HANDLE);
    let owner = handle_of(tdoc, clone)?;
    let reactor = image_doc::new_local(tdoc, "IMAGEDEF_REACTOR", &[("owner", json!(owner)), ("image_handle", json!(owner))])?;
    let reactor_handle = handle_of(tdoc, reactor)?;
    tdoc.tables.db.set_ns(clone, IMAGE_REACTOR_HANDLE, json!(reactor_handle))
}

fn unique_key(doc: &mut Drawing, dict: Id, key: &str, xref: &str) -> Res<String> {
    let mut index = 0;
    loop {
        let candidate = format!("{xref}${index}${key}");
        if !has_key(doc, dict, &candidate)? {
            return Ok(candidate);
        }
        index += 1;
    }
}

impl Mapper<'_> {
    fn copy_of(&self, tdoc: &Drawing, source_handle: &str) -> Option<Id> {
        let handle = self.handle_mapping.get(source_handle).filter(|h| !h.is_empty())?;
        tdoc.tables.db.get(handle)
    }

    /// `ResourceMapper.map_acad_dict_entry`.
    fn map_acad_dict_entry(&self, tdoc: &mut Drawing, dict_name: &str, name: &str, source_handle: &str) -> Res<Id> {
        let dict = tdoc.required_dict_local(dict_name)?;
        let mut key = name.to_string();
        if let Some(existing) = dict_entry(tdoc, dict, name)? {
            match self.policy {
                ConflictPolicy::Keep => return Ok(existing),
                ConflictPolicy::XrefPrefix => key = unique_key(tdoc, dict, name, self.xref_prefix)?,
                ConflictPolicy::NumPrefix => key = unique_key(tdoc, dict, name, "")?,
            }
        }
        let loaded = self.copy_of(tdoc, source_handle).ok_or(PyErr::Unsupported)?;
        dict_add(&mut tdoc.tables.db, dict, &key, loaded)?;
        let owner = handle_of(tdoc, dict)?;
        tdoc.tables.db.set_ns(loaded, "owner", json!(owner))?;
        Ok(loaded)
    }

    /// `Image.map_resources` (after the graphic base mapping).
    pub(crate) fn map_image(&self, sdoc: &mut Drawing, tdoc: &mut Drawing, src: Id, clone: Id) -> Res<()> {
        let Some(def_handle) = opt_handle(sdoc, src, IMAGE_DEF_HANDLE)? else { return Ok(()) };
        let Some(_def) = alive_entity(sdoc, &def_handle).filter(|&d| sdoc.tables.db.records[d].entity.dxftype == "IMAGEDEF") else {
            return Ok(());
        };
        let image_dict = sdoc.required_dict_local(IMAGE_DICT)?;
        let name = dict_entries(&mut sdoc.tables.db, image_dict)?
            .iter()
            .find(|(_, h)| *h == def_handle)
            .map(|(k, _)| k.clone())
            .unwrap_or_default();
        let target = self.map_acad_dict_entry(tdoc, IMAGE_DICT, &name, &def_handle)?;
        let target_handle = handle_of(tdoc, target)?;
        tdoc.tables.db.set_ns(clone, IMAGE_DEF_HANDLE, json!(target_handle))?;
        if let Some(reactor) = opt_handle(tdoc, clone, IMAGE_REACTOR_HANDLE)? {
            add_reactor(tdoc, target, &reactor)?;
        }
        Ok(())
    }

    /// `Underlay.map_resources` (after the graphic base mapping).
    pub(crate) fn map_underlay(&self, sdoc: &mut Drawing, tdoc: &mut Drawing, src: Id, clone: Id) -> Res<()> {
        let def_handle = opt_handle(sdoc, src, UNDERLAY_DEF_HANDLE)?.ok_or(PyErr::AssertionError)?;
        let def = alive_entity(sdoc, &def_handle).ok_or(PyErr::AssertionError)?;
        let def_copy = self.copy_of(tdoc, &def_handle).ok_or(PyErr::AssertionError)?;
        let copy_handle = handle_of(tdoc, def_copy)?;
        let format = sdoc.tables.db.records[def].entity.dxftype.chars().take(3).collect::<String>();
        let dict = tdoc.required_dict_local(&format!("ACAD_{format}DEFINITIONS"))?;
        let found = dict_entries(&mut tdoc.tables.db, dict)?.iter().any(|(k, h)| !k.is_empty() && *h == copy_handle);
        if !found {
            let mut counter = next_underlay_key(tdoc)?;
            let key = loop {
                let key = format!("Underlay{counter:05}");
                counter += 1;
                if !has_key(tdoc, dict, &key)? {
                    break key;
                }
            };
            dict_add(&mut tdoc.tables.db, dict, &key, def_copy)?;
            let owner = handle_of(tdoc, dict)?;
            tdoc.tables.db.set_ns(def_copy, "owner", json!(owner))?;
        }
        tdoc.tables.db.set_ns(clone, UNDERLAY_DEF_HANDLE, json!(copy_handle))?;
        let clone_handle = handle_of(tdoc, clone)?;
        add_reactor(tdoc, def_copy, &clone_handle)
    }

    /// `MLine.map_resources` (after the graphic base mapping).
    pub(crate) fn map_mline(&self, sdoc: &Drawing, tdoc: &mut Drawing, src: Id, clone: Id) -> Res<()> {
        let source_style = opt_handle(sdoc, src, "style_handle")?.unwrap_or_default();
        let mut style = self.copy_of(tdoc, &source_style).filter(|&s| {
            let record = &tdoc.tables.db.records[s];
            record.entity.alive && record.entity.dxftype == "MLINESTYLE"
        });
        if style.is_none() {
            style = collection_get(tdoc, ACAD_MLINESTYLE, "Standard")?;
        }
        let (handle, name) = match style {
            Some(style) => {
                let name = tdoc.tables.db.alive(style)?.entity.ns.attr("name").map_err(ns_err)?;
                (handle_of(tdoc, style)?, name)
            }
            None => ("0".to_string(), json!("Standard")),
        };
        tdoc.tables.db.set_ns(clone, "style_handle", json!(handle))?;
        tdoc.tables.db.set_ns(clone, "style_name", name)
    }
}

/// `_Transfer.copy_settings`: raster and wipeout variables.
pub(crate) fn copy_settings(sdoc: &mut Drawing, tdoc: &mut Drawing) -> Res<()> {
    let (sroot, troot) = (sdoc.rootdict, tdoc.rootdict);
    if let Some(vars) = dict_entry(sdoc, sroot, IMAGE_VARS)? {
        if !has_key(tdoc, troot, IMAGE_VARS)? {
            let ns = &sdoc.tables.db.alive(vars)?.entity.ns;
            let frame = ns.attr("frame").map_err(ns_err)?;
            let quality = ns.attr("quality").map_err(ns_err)?;
            let units = ns.attr("units").map_err(ns_err)?.as_i64().unwrap_or(-1);
            let name = usize::try_from(units).ok().and_then(|i| REVERSE_RASTER_UNITS.get(i)).copied().unwrap_or("none");
            tdoc.set_raster_variables(frame, quality, name)?;
        }
    }
    if let Some(vars) = dict_entry(sdoc, sroot, WIPEOUT_VARS)? {
        if !has_key(tdoc, troot, WIPEOUT_VARS)? {
            let frame = sdoc.tables.db.alive(vars)?.entity.ns.attr("frame").map_err(ns_err)?;
            let owner = handle_of(tdoc, troot)?;
            let id = new_object(&mut tdoc.tables.db, &mut tdoc.objects, "WIPEOUTVARIABLES", &[("owner", json!(owner)), ("frame", frame)])?;
            add_reactor(tdoc, id, &owner)?;
            dict_add(&mut tdoc.tables.db, troot, WIPEOUT_VARS, id)?;
        }
    }
    Ok(())
}

/// Objects whose schemas live in `image_doc_defs.json` instead of `object_defs.json`.
pub(crate) fn is_local_object(dxftype: &str) -> bool {
    dxftype == "IMAGEDEF_REACTOR" || DEFINITIONS.contains(&dxftype)
}

/// `ImageDef`, `ImageDefReactor` and `UnderlayDefinition` `export_entity`.
pub(crate) fn export_local(db: &crate::entitydb::EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    const DXF2000: &str = "AC1015";
    if version < DXF2000 {
        return Ok(());
    }
    let dxftype = db.records[id].entity.dxftype.as_str();
    let (marker, names): (&str, &[&str]) = match dxftype {
        "IMAGEDEF" => ("AcDbRasterImageDef", &["class_version", "filename", "image_size", "pixel_size", "loaded", "resolution_units"]),
        "IMAGEDEF_REACTOR" => ("AcDbRasterImageDefReactor", &["class_version", "image_handle"]),
        _ => ("AcDbUnderlayDefinition", &["filename", "name"]),
    };
    crate::entities::write_base(db, id, version, out)?;
    // A kept definition copy never gets an owner; `export_base_class` then
    // writes the stored `None` instead of the "0" default.
    if db.records[id].entity.ns.get("owner", Value::Null).map_err(ns_err)?.is_null() {
        out.truncate(out.len() - "330\n0\n".len());
        crate::tables::line(out, 330, "None");
    }
    crate::tables::line(out, 100, marker);
    let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
    crate::tables::write_names(&db.records[id].entity.ns, &names, version, out)?;
    crate::entities::write_tail(db, id, version, out)
}

fn json_vec3(value: &Value) -> Option<dxf_math::Vec3> {
    let a = value.as_array()?;
    Some(dxf_math::Vec3::from_xyz(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(Value::as_f64).unwrap_or(0.0)))
}

fn vec3_json(v: dxf_math::Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn point_attr(db: &crate::entitydb::EntityDb, id: Id, key: &str) -> Res<Option<dxf_math::Vec3>> {
    let value = db.alive(id)?.entity.ns.get(key, Value::Null).map_err(ns_err)?;
    Ok(json_vec3(&value))
}

fn flat(v: dxf_math::Vec3, z: f64) -> dxf_math::Vec3 {
    dxf_math::Vec3::from_xyz(v.x, v.y, z)
}

/// `_has_own_ocs()`: entity extrusion is neither null nor the +Z axis.
fn has_own_ocs(extrusion: dxf_math::Vec3) -> bool {
    if extrusion.is_null() {
        return false;
    }
    let z_axis = dxf_math::Vec3::from_xyz(0.0, 0.0, 1.0);
    !extrusion.normalize(1.0).isclose(z_axis, 1e-9, 1e-12)
}

/// `Dimension.__virtual_entities__` `ocs_to_wcs()` on one copied block entity.
fn dim_ocs_to_wcs(
    db: &mut crate::entitydb::EntityDb,
    copy: Id,
    ocs: &dxf_math::Ocs,
    elevation: f64,
    children: &mut [VirtualCopy],
) -> Res<()> {
    let dxftype = db.alive(copy)?.entity.dxftype.clone();
    let required = |db: &crate::entitydb::EntityDb, key: &str| point_attr(db, copy, key)?.ok_or(PyErr::DxfValueError);
    let has = |db: &crate::entitydb::EntityDb, key: &str| db.alive(copy).map(|r| r.entity.ns.hasattr(key)).unwrap_or(false);
    match dxftype.as_str() {
        "LINE" => {
            for key in ["start", "end"] {
                let p = ocs.to_wcs(flat(required(db, key)?, elevation));
                db.set_ns(copy, key, vec3_json(p))?;
            }
        }
        "MTEXT" => {
            if db.alive(copy)?.entity.ns.hasattr("rotation") {
                if !db.alive(copy)?.entity.ns.hasattr("text_direction") {
                    let extrusion = point_attr(db, copy, "extrusion")?.unwrap_or(dxf_math::Vec3::from_xyz(0.0, 0.0, 1.0));
                    let rotation = db.alive(copy)?.entity.ns.get("rotation", Value::Null).map_err(ns_err)?.as_f64().unwrap_or(0.0);
                    let dir = dxf_math::Ocs::new(extrusion).to_wcs(dxf_math::Vec3::from_deg_angle(rotation, 1.0));
                    db.set_ns(copy, "text_direction", vec3_json(dir))?;
                }
                db.alive_mut(copy)?.entity.ns.discard("rotation");
            }
            db.set_ns(copy, "extrusion", vec3_json(ocs.uz()))?;
            let dir = db.alive(copy)?.entity.ns.attr("text_direction").map_err(ns_err)?;
            let dir = json_vec3(&dir).ok_or(PyErr::TypeError)?;
            db.set_ns(copy, "text_direction", vec3_json(ocs.to_wcs(dir)))?;
            let insert = ocs.to_wcs(flat(required(db, "insert")?, elevation));
            db.set_ns(copy, "insert", vec3_json(insert))?;
        }
        "POINT" => {
            let p = ocs.to_wcs(flat(required(db, "location")?, elevation));
            db.set_ns(copy, "location", vec3_json(p))?;
        }
        _ => {
            let extrusion = match point_attr(db, copy, "extrusion")? {
                Some(v) => v,
                None => dxf_math::Vec3::from_xyz(0.0, 0.0, 1.0),
            };
            if has_own_ocs(extrusion) {
                let location = if has(db, "insert") {
                    Some(required(db, "insert")?)
                } else if has(db, "center") {
                    Some(required(db, "center")?)
                } else if has(db, "vtx0") {
                    Some(required(db, "vtx0")?)
                } else {
                    None
                };
                let mut m = ocs.matrix;
                if let Some(location) = location {
                    let entity_ocs = dxf_math::Ocs::new(extrusion);
                    let z = entity_ocs.to_wcs(location).z;
                    m = dxf_math::Matrix44::translate(0.0, 0.0, elevation - z).mul(m);
                }
                transform_virtual_root_with_children(db, copy, children, &m)?;
            } else {
                db.set_ns(copy, "extrusion", vec3_json(ocs.uz()))?;
                if has(db, "insert") {
                    let p = required(db, "insert")?;
                    db.set_ns(copy, "insert", vec3_json(flat(p, elevation)))?;
                } else if has(db, "center") {
                    let p = required(db, "center")?;
                    db.set_ns(copy, "center", vec3_json(flat(p, elevation)))?;
                } else if dxftype == "SOLID" {
                    for key in ["vtx0", "vtx1", "vtx2", "vtx3"] {
                        let p = point_attr(db, copy, key)?.unwrap_or(dxf_math::Vec3::new());
                        db.set_ns(copy, key, vec3_json(flat(p, elevation)))?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// `entity.transform(m)` through the shared entity transformation code.
fn dim_translate(db: &mut crate::entitydb::EntityDb, copy: Id, m: &dxf_math::Matrix44) -> Res<()> {
    crate::entity_json::transform_entity(db, copy, m)
}

/// A copied entity of a DIMENSION geometry block with the virtual block
/// content of a nested DIMENSION (`Dimension.virtual_block_content`).
pub(crate) struct VirtualCopy {
    pub id: Id,
    pub children: Vec<VirtualCopy>,
}

fn is_dimension_type(dxftype: &str) -> bool {
    matches!(dxftype, "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION")
}

fn ignored_virtual_transform_error(e: &PyErr) -> bool {
    match e {
        PyErr::Named(name) => *name == "NotImplementedError" || *name == "NonUniformScalingError",
        _ => false,
    }
}

fn transform_virtual_copy_root(
    db: &mut crate::entitydb::EntityDb,
    copy: &mut VirtualCopy,
    m: &dxf_math::Matrix44,
) -> Res<()> {
    transform_virtual_root_with_children(db, copy.id, &mut copy.children, m)
}

fn transform_virtual_root_with_children(
    db: &mut crate::entitydb::EntityDb,
    id: Id,
    children: &mut [VirtualCopy],
    m: &dxf_math::Matrix44,
) -> Res<()> {
    let dxftype = db.alive(id)?.entity.dxftype.clone();
    if !is_dimension_type(&dxftype) {
        return dim_translate(db, id, m);
    }
    dim_translate(db, id, m)?;
    let mut stack: Vec<&mut VirtualCopy> = children.iter_mut().rev().collect();
    while let Some(copy) = stack.pop() {
        let dxftype = db.alive(copy.id)?.entity.dxftype.clone();
        match dim_translate(db, copy.id, m) {
            Ok(()) => {
                if is_dimension_type(&dxftype) {
                    stack.extend(copy.children.iter_mut().rev());
                }
            }
            Err(e) if ignored_virtual_transform_error(&e) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn block_record_by_name(db: &crate::entitydb::EntityDb, name: &str) -> Option<Id> {
    let lower = name.to_lowercase();
    db.records.iter().enumerate().find_map(|(idx, record)| {
        if !record.entity.alive || record.entity.dxftype != "BLOCK_RECORD" || !record.extra.has_layout {
            return None;
        }
        match record.entity.ns.attr("name") {
            Ok(Value::String(record_name)) if record_name.to_lowercase() == lower => Some(idx),
            _ => None,
        }
    })
}

/// `Dimension.get_geometry_block` content of a source dimension entity.
fn dimension_geometry_content(db: &crate::entitydb::EntityDb, dim: Id) -> Res<Vec<Id>> {
    let geometry = db.alive(dim)?.entity.ns.attr("geometry").map_err(ns_err)?;
    let name = match geometry {
        Value::String(name) if !name.is_empty() => name,
        _ => return Ok(Vec::new()),
    };
    let Some(record) = block_record_by_name(db, &name) else {
        return Ok(Vec::new());
    };
    Ok(crate::layout_core::entities(db, record))
}

/// `Dimension.virtual_entities()` of the source DIMENSION `dim`: copies of the
/// geometry block content (not yet bound) located at the DIMENSION location.
/// Nested DIMENSION copies follow `Dimension.copy()` and carry their own
/// virtual content. The source traversal uses an explicit work stack; a
/// DIMENSION already active on the current ancestor path is a geometry cycle
/// and raises `RecursionError` like the upstream interpreter guard, while
/// repeated siblings remain independent.
pub(crate) fn dimension_virtual_content(
    sdb: &crate::entitydb::EntityDb,
    tdb: &mut crate::entitydb::EntityDb,
    dim: Id,
    content: &[Id],
) -> Res<Vec<VirtualCopy>> {
    struct Frame {
        dim: Id,
        ocs: dxf_math::Ocs,
        elevation: f64,
        matrix: Option<dxf_math::Matrix44>,
        content: Vec<Id>,
        next: usize,
        out: Vec<VirtualCopy>,
        pending: Option<Id>,
    }
    fn frame_params(
        sdb: &crate::entitydb::EntityDb,
        dim: Id,
    ) -> Res<(dxf_math::Ocs, f64, Option<dxf_math::Matrix44>)> {
        let extrusion = sdb.alive(dim)?.entity.ns.attr("extrusion").map_err(ns_err)?;
        let ocs = dxf_math::Ocs::try_new(json_vec3(&extrusion).ok_or(PyErr::TypeError)?)
            .map_err(|e| crate::tables::py_err(e.name()))?;
        let midpoint = sdb.alive(dim)?.entity.ns.attr("text_midpoint").map_err(ns_err)?;
        if midpoint.is_null() {
            return Err(PyErr::DxfStructureError);
        }
        let elevation = json_vec3(&midpoint).ok_or(PyErr::TypeError)?.z;
        let matrix = match point_attr(sdb, dim, "insert")? {
            Some(p) if !p.is_null() => {
                let w = ocs.to_wcs(p);
                Some(dxf_math::Matrix44::translate(w.x, w.y, w.z))
            }
            _ => None,
        };
        Ok((ocs, elevation, matrix))
    }
    fn finalize(
        tdb: &mut crate::entitydb::EntityDb,
        frame: &mut Frame,
        copy: Id,
        children: Vec<VirtualCopy>,
        nested: bool,
    ) -> Res<()> {
        if nested {
            tdb.alive_mut(copy)?.entity.ns.discard("insert");
            tdb.alive_mut(copy)?.entity.ns.discard("geometry");
        }
        let mut virtual_copy = VirtualCopy { id: copy, children };
        if frame.ocs.transform {
            dim_ocs_to_wcs(
                tdb,
                virtual_copy.id,
                &frame.ocs,
                frame.elevation,
                &mut virtual_copy.children,
            )?;
        }
        if let Some(m) = &frame.matrix {
            transform_virtual_root_with_children(
                tdb,
                virtual_copy.id,
                &mut virtual_copy.children,
                m,
            )?;
        }
        frame.out.push(virtual_copy);
        Ok(())
    }
    let (ocs, elevation, matrix) = frame_params(sdb, dim)?;
    let mut active: HashSet<Id> = HashSet::new();
    active.insert(dim);
    let mut stack = vec![Frame {
        dim,
        ocs,
        elevation,
        matrix,
        content: content.to_vec(),
        next: 0,
        out: Vec::new(),
        pending: None,
    }];
    loop {
        let frame = stack.last_mut().ok_or(PyErr::AssertionError)?;
        if frame.next >= frame.content.len() {
            let done = stack.pop().ok_or(PyErr::AssertionError)?;
            active.remove(&done.dim);
            if stack.is_empty() {
                return Ok(done.out);
            }
            let parent = stack.last_mut().ok_or(PyErr::AssertionError)?;
            let copy = parent.pending.take().ok_or(PyErr::AssertionError)?;
            finalize(tdb, parent, copy, done.out, true)?;
            continue;
        }
        let entity = frame.content[frame.next];
        frame.next += 1;
        let dxftype = sdb.alive(entity)?.entity.dxftype.clone();
        let copy = crate::xref::copy_unbound(sdb, tdb, entity)?;
        if is_dimension_type(&dxftype) {
            let inner_content = dimension_geometry_content(sdb, entity)?;
            if active.contains(&entity) {
                return Err(PyErr::Named("RecursionError"));
            }
            let (ocs, elevation, matrix) = frame_params(sdb, entity)?;
            frame.pending = Some(copy);
            active.insert(entity);
            stack.push(Frame {
                dim: entity,
                ocs,
                elevation,
                matrix,
                content: inner_content,
                next: 0,
                out: Vec::new(),
                pending: None,
            });
        } else {
            finalize(tdb, frame, copy, Vec::new(), false)?;
        }
    }
}

/// `_wcs_to_ocs_matrix(self.ocs())` of a DIMENSION entity in the target db.
pub(crate) fn dimension_ocs_to_ocs_matrix(
    db: &crate::entitydb::EntityDb,
    id: Id,
) -> Res<Option<dxf_math::Matrix44>> {
    let extrusion = db.alive(id)?.entity.ns.attr("extrusion").map_err(ns_err)?;
    let ocs = dxf_math::Ocs::try_new(json_vec3(&extrusion).ok_or(PyErr::TypeError)?)
        .map_err(|e| crate::tables::py_err(e.name()))?;
    Ok(ocs.transform.then(|| ocs.matrix.transpose()))
}

/// `Dimension.post_bind_hook`: bind virtual copies into `parent_record`, creating
/// anonymous geometry blocks for nested DIMENSION copies with virtual content.
pub(crate) fn bind_virtual_copies(
    doc: &mut Drawing,
    parent_record: Id,
    copies: &mut [VirtualCopy],
    to_ocs: Option<&dxf_math::Matrix44>,
) -> Res<()> {
    for copy in copies.iter_mut() {
        if let Some(m) = to_ocs {
            match transform_virtual_copy_root(&mut doc.tables.db, copy, m) {
                Ok(()) => {}
                Err(e) if ignored_virtual_transform_error(&e) => {}
                Err(e) => return Err(e),
            }
        }
        bind_virtual_copy(doc, parent_record, copy)?;
    }
    Ok(())
}

fn bind_virtual_copy(doc: &mut Drawing, parent_record: Id, copy: &mut VirtualCopy) -> Res<()> {
    enum Task<'a> {
        Enter {
            parent_record: Id,
            copy: &'a mut VirtualCopy,
            to_ocs: Option<dxf_math::Matrix44>,
        },
        Finish {
            parent_record: Id,
            copy_id: Id,
            block_name: String,
        },
    }
    let mut stack = vec![Task::Enter { parent_record, copy, to_ocs: None }];
    while let Some(task) = stack.pop() {
        match task {
            Task::Enter { parent_record, copy, to_ocs } => {
                if let Some(m) = &to_ocs {
                    match transform_virtual_copy_root(&mut doc.tables.db, copy, m) {
                        Ok(()) => {}
                        Err(e) if ignored_virtual_transform_error(&e) => {}
                        Err(e) => return Err(e),
                    }
                }
                if doc.tables.db.handle_of(copy.id)?.is_none() {
                    crate::entities::bind(&mut doc.tables.db, copy.id)?;
                }
                if copy.children.is_empty() {
                    crate::layout_core::add_entity(&mut doc.tables.db, parent_record, copy.id)?;
                    continue;
                }
                let to_ocs = dimension_ocs_to_ocs_matrix(&doc.tables.db, copy.id)?;
                let base = PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)]);
                let record = doc.blocks.new_anonymous_block(&mut doc.tables, "D", &base)?;
                let block_name = match doc.tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)? {
                    Value::String(name) => name,
                    _ => return Err(PyErr::DxfStructureError),
                };
                stack.push(Task::Finish { parent_record, copy_id: copy.id, block_name });
                for child in copy.children.iter_mut().rev() {
                    stack.push(Task::Enter { parent_record: record, copy: child, to_ocs });
                }
            }
            Task::Finish { parent_record, copy_id, block_name } => {
                doc.tables.db.set_ns(copy_id, "geometry", Value::String(block_name))?;
                crate::layout_core::add_entity(&mut doc.tables.db, parent_record, copy_id)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod hatch_dim_block_tests {
    use super::*;
    use crate::entity_json;
    use serde_json::json;

    #[test]
    fn hatch_in_dimension_block_transforms() {
        let mut db = crate::entitydb::EntityDb::new("1").unwrap();
        let entity = json!({
            "type": "HATCH",
            "attribs": {"elevation": [0.0, 0.0, 2.5], "extrusion": [1.0, 2.0, 3.0], "pattern_scale": 2.0, "pattern_angle": 10.0, "solid_fill": 0, "pattern_name": "ANSI31"},
            "paths": [{"type": "polyline", "vertices": [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 3.0, 0.0], [0.0, 3.0, 0.0]], "closed": true}],
            "pattern": [[45, [0.5, 0.25], [-0.25, 0.1767766953], [0.5, -0.25, 0.0]]],
            "gradient": {"kind": 1, "number_of_colors": 2, "color1": [0, 0, 0], "aci1": 7, "color2": [255, 255, 255], "aci2": 1, "one_color": 0, "rotation": 15.0, "centered": 0.0, "tint": 0.0, "name": "LINEAR"},
            "seeds": [[0.5, 0.5], [1.5, 1.5]]
        });
        let id = crate::explode_doc::materialize_new_entity_from_json(&mut db, &entity).unwrap();
        let ocs = dxf_math::Ocs::try_new(dxf_math::Vec3::from_xyz(0.0, 1.0, 0.0)).unwrap();
        dim_ocs_to_wcs(&mut db, id, &ocs, 5.0, &mut []).unwrap();
        let out = entity_json::dump_entity(&db, id).unwrap();
        // exact transformed readback (verified against upstream Python)
        let paths = out["paths"].as_array().unwrap();
        let verts = paths[0]["vertices"].as_array().unwrap();
        let exp_verts: &[[f64; 3]] = &[
            [0.0, 0.0, 0.0],
            [-3.394112549695428, 2.1166010488516727, 0.0],
            [-4.981563336334182, -0.4289833634198986, 0.0],
            [-1.587450786638754, -2.5455844122715714, 0.0],
        ];
        for (i, v) in verts.iter().enumerate() {
            for (j, c) in v.as_array().unwrap().iter().enumerate() {
                let got = c.as_f64().unwrap();
                assert!((got - exp_verts[i][j]).abs() < 1e-9, "path vertex mismatch");
            }
        }
        let rot = out["gradient"].get("rotation").and_then(|v| v.as_f64()).unwrap();
        assert!((rot - 163.05194056866998).abs() < 1e-9, "gradient rotation mismatch");
        let seeds = out["seeds"].as_array().unwrap();
        let exp_seeds: &[[f64; 2]] = &[[-0.6888391998183875, -0.15968893760546934], [-2.0665175994551626, -0.4790668128164083]];
        for (i, s) in seeds.iter().enumerate() {
            for (j, c) in s.as_array().unwrap().iter().enumerate() {
                let got = c.as_f64().unwrap();
                assert!((got - exp_seeds[i][j]).abs() < 1e-9, "seed mismatch");
            }
        }
        // elevation/extrusion readback
        let elev = out["attribs"]["elevation"].as_array().unwrap();
        assert!((elev[2].as_f64().unwrap() - 2.5000000000000004).abs() < 1e-9);
        let extr = out["attribs"]["extrusion"].as_array().unwrap();
        let exp_extr = [-0.2672612419124244, 0.8017837257372733, 0.5345224838248488];
        for (j, c) in extr.iter().enumerate() {
            assert!((c.as_f64().unwrap() - exp_extr[j]).abs() < 1e-9);
        }
    }
}

#[cfg(test)]
mod dim_ocs_to_wcs_tests {
    use super::*;
    use crate::entity_json;
    use serde_json::{json, Value};

    fn dim_virtual_content(entity: Value) -> Value {
        let mut sdb = crate::entitydb::EntityDb::new("1").unwrap();
        let geom = crate::explode_doc::materialize_new_entity_from_json(&mut sdb, &entity).unwrap();
        let dim = crate::explode_doc::materialize_new_entity_from_json(
            &mut sdb,
            &json!({
                "type": "DIMENSION",
                "attribs": {
                    "layer": "0",
                    "version": 0,
                    "dimstyle": "EZDXF",
                    "geometry": "G",
                    "defpoint": [0.0, 2.0, 0.0],
                    "text_midpoint": [2.5, 2.225, 0.0],
                    "insert": [2.0, 3.0, 4.0],
                    "dimtype": 32,
                    "attachment_point": 5,
                    "text": "<>",
                    "extrusion": [1.0, 2.0, 3.0],
                    "defpoint2": [0.0, 0.0, 0.0],
                    "defpoint3": [5.0, 0.0, 0.0],
                    "angle": 0.0
                }
            }),
        )
        .unwrap();
        let mut tdb = crate::entitydb::EntityDb::new("1").unwrap();
        let copies = dimension_virtual_content(&sdb, &mut tdb, dim, &[geom]).unwrap();
        assert_eq!(copies.len(), 1);
        entity_json::dump_entity(&tdb, copies[0].id).unwrap()
    }

    #[test]
    fn own_ocs_geometry_block_entities_convert_to_wcs_exact() {
        let cases = [
            (
                "ARC",
                json!({
                    "type": "ARC",
                    "attribs": {
                        "layer": "0",
                        "center": [1.0, 2.0, 0.0],
                        "radius": 1.5,
                        "extrusion": [0.0, 1.0, 0.0],
                        "start_angle": 10.0,
                        "end_angle": 120.0
                    }
                }),
                json!({
                    "type": "ARC",
                    "attribs": {
                        "layer": "0",
                        "center": [-1.0000000000000002, 4.000000000000001, 2.9999999999999996],
                        "radius": 1.5,
                        "extrusion": [-0.35856858280031817, -0.7171371656006363, 0.5976143046671968],
                        "start_angle": 10.000000000000005,
                        "end_angle": 119.99999999999999
                    }
                }),
            ),
            (
                "CIRCLE",
                json!({
                    "type": "CIRCLE",
                    "attribs": {
                        "layer": "0",
                        "center": [1.0, 2.0, 0.0],
                        "radius": 1.5,
                        "extrusion": [0.0, 1.0, 0.0]
                    }
                }),
                json!({
                    "type": "CIRCLE",
                    "attribs": {
                        "layer": "0",
                        "center": [-1.0000000000000002, 4.000000000000001, 2.9999999999999996],
                        "radius": 1.5,
                        "extrusion": [-0.35856858280031817, -0.7171371656006363, 0.5976143046671968]
                    }
                }),
            ),
            (
                "TEXT",
                json!({
                    "type": "TEXT",
                    "attribs": {
                        "layer": "0",
                        "insert": [1.0, 2.0, 0.0],
                        "height": 0.5,
                        "text": "Hi",
                        "rotation": 15.0,
                        "extrusion": [0.0, 1.0, 0.0]
                    }
                }),
                json!({
                    "type": "TEXT",
                    "attribs": {
                        "layer": "0",
                        "insert": [-1.0000000000000002, 4.000000000000001, 2.9999999999999996],
                        "height": 0.5000000000000001,
                        "text": "Hi",
                        "rotation": 15.000000000000005,
                        "extrusion": [-0.35856858280031817, -0.7171371656006363, 0.5976143046671968],
                        "align_point": [-1.0000000000000002, 4.000000000000001, 2.9999999999999996],
                        "width": 0.9999999999999997
                    }
                }),
            ),
            (
                "SOLID",
                json!({
                    "type": "SOLID",
                    "attribs": {
                        "layer": "0",
                        "vtx0": [0.0, 0.0, 0.0],
                        "vtx1": [1.0, 0.0, 0.0],
                        "vtx2": [1.0, 1.0, 0.0],
                        "vtx3": [0.0, 1.0, 0.0],
                        "extrusion": [0.0, 1.0, 0.0]
                    }
                }),
                json!({
                    "type": "SOLID",
                    "attribs": {
                        "layer": "0",
                        "vtx0": [-2.0, 4.000000000000001, 2.9999999999999996],
                        "vtx1": [-1.0000000000000002, 4.000000000000001, 2.9999999999999996],
                        "vtx2": [-1.0000000000000002, 5.000000000000002, 2.9999999999999996],
                        "vtx3": [-2.0, 5.000000000000002, 2.9999999999999996],
                        "extrusion": [-0.35856858280031817, -0.7171371656006363, 0.5976143046671968]
                    }
                }),
            ),
            (
                "INSERT",
                json!({
                    "type": "INSERT",
                    "attribs": {
                        "layer": "0",
                        "name": "ARROW_G_insert_own_ext",
                        "insert": [1.0, 2.0, 0.0],
                        "xscale": 1.5,
                        "yscale": 0.5,
                        "rotation": 20.0,
                        "extrusion": [0.0, 1.0, 0.0]
                    },
                    "seqend": {"attribs": {"layer": "0", "paperspace": 0}}
                }),
                json!({
                    "type": "INSERT",
                    "attribs": {
                        "layer": "0",
                        "name": "ARROW_G_insert_own_ext",
                        "insert": [-1.0000000000000002, 4.000000000000001, 2.9999999999999996],
                        "xscale": 1.5,
                        "yscale": 0.5000000000000001,
                        "rotation": 20.000000000000014,
                        "extrusion": [-0.3585685828003181, -0.7171371656006362, 0.5976143046671968],
                        "zscale": 1.0
                    },
                    "seqend": {"attribs": {"layer": "0", "paperspace": 0}}
                }),
            ),
        ];
        for (name, source, expected) in cases {
            let got = dim_virtual_content(source);
            assert_eq!(got, expected, "{name} matched-prestate mismatch");
        }
    }

    #[test]
    fn hatch_z_extrusion_geometry_block_to_wcs_exact() {
        let source = json!({
            "type": "HATCH",
            "attribs": {
                "layer": "0",
                "color": 2,
                "elevation": [0.0, 0.0, 0.0],
                "extrusion": [0.0, 0.0, 1.0],
                "pattern_name": "SOLID",
                "solid_fill": 1,
                "associative": 0,
                "hatch_style": 0,
                "pattern_type": 1
            },
            "paths": [{
                "type": "polyline",
                "vertices": [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
                "is_closed": true
            }],
            "pattern": null,
            "gradient": null,
            "seeds": []
        });
        let expected = json!({
            "type": "HATCH",
            "attribs": {
                "layer": "0",
                "color": 2,
                "elevation": [0.0, 0.0, 4.000000000000001],
                "extrusion": [0.2672612419124244, 0.5345224838248488, 0.8017837257372733],
                "pattern_name": "SOLID",
                "solid_fill": 1,
                "associative": 0,
                "hatch_style": 0,
                "pattern_type": 1
            },
            "paths": [{
                "type": "polyline",
                "vertices": [
                    [2.0, 2.999999999999999, 0.0],
                    [4.0, 2.999999999999999, 0.0],
                    [4.0, 3.999999999999999, 0.0],
                    [2.0, 3.999999999999999, 0.0]
                ],
                "is_closed": true
            }],
            "pattern": null,
            "gradient": null,
            "seeds": []
        });
        assert_eq!(dim_virtual_content(source), expected);
    }
}
