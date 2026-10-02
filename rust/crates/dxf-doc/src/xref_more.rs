//! `ezdxf.xref` resources of IMAGE, UNDERLAY and MLINE entities and the
//! raster / wipeout settings copy.

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::image_doc;
use crate::objects::{dict_add, dict_entries, new_object};
use crate::pyval::PyErr;
use crate::xref::{collection_get, ConflictPolicy, ACAD_MLINESTYLE};
use serde_json::{json, Value};
use std::collections::HashMap;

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
