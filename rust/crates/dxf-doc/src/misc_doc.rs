//! Safe block deletion (`BlocksSection.delete_block`, `delete_all_blocks`) and
//! the document-level glue of the 04/05 leftovers lane.

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use crate::tables::BLOCK_RECORD;
use dxf_tools::render_small::arrows::{arrow_name, is_acad_arrow, is_ezdxf_arrow};
use serde_json::Value;
use std::collections::HashSet;

const ANONYMOUS_TYPES: &str = "UEXDAT";
const IN_USE_ERROR: &str = "DXFBlockInUseError";

/// `ezdxf.sections.blocks.is_anonymous_block`.
pub fn is_anonymous_block(name: &str) -> bool {
    let mut chars = name.chars();
    matches!((chars.next(), chars.next()), (Some('*'), Some(c)) if ANONYMOUS_TYPES.contains(c))
}

/// `ezdxf.sections.blocks.is_special_block`.
pub fn is_special_block(name: &str) -> bool {
    let name = name.to_uppercase();
    if is_anonymous_block(&name) || is_ezdxf_arrow(&name) {
        return true;
    }
    name.starts_with('_') && is_acad_arrow(&arrow_name(&name))
}

fn is_any_layout(doc: &Drawing, record: Id) -> Res<bool> {
    let name = doc.tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)?;
    let name = name.as_str().ok_or(PyErr::AttributeError)?.to_lowercase();
    Ok(name.starts_with("*model_space") || name.starts_with("*paper_space"))
}

/// Upper-cased `INSERT.dxf.name` of every INSERT in a layout or block.
fn referenced_names(doc: &Drawing) -> HashSet<String> {
    let db = &doc.tables.db;
    let mut out = HashSet::new();
    for record in doc.tables.iter_entries(BLOCK_RECORD) {
        for id in layout_core::entities(db, record) {
            let rec = &db.records[id];
            if !rec.entity.alive || rec.entity.dxftype != "INSERT" {
                continue;
            }
            if let Ok(Value::String(name)) = rec.entity.ns.attr("name") {
                out.insert(name.to_uppercase());
            }
        }
    }
    out
}

impl Drawing {
    /// `BlocksSection.delete_block(name, safe)`.
    pub fn blocks_delete_block(&mut self, name: &str, safe: bool) -> Res<()> {
        let key = PyVal::Str(name.to_string());
        if safe {
            let record = self.blocks.get(&self.tables, &key)?.ok_or(PyErr::DxfKeyError)?;
            if !self.tables.db.records[record].entity.alive {
                return Ok(());
            }
            if is_any_layout(self, record)? || is_special_block(name) {
                return Err(PyErr::Named(IN_USE_ERROR));
            }
            if referenced_names(self).contains(&name.to_uppercase()) {
                return Err(PyErr::Named(IN_USE_ERROR));
            }
        }
        self.blocks.delitem(&mut self.tables, &key)
    }

    /// `BlocksSection.delete_all_blocks`.
    pub fn blocks_delete_all_blocks(&mut self) -> Res<()> {
        let refs = referenced_names(self);
        let mut trash = Vec::new();
        for record in self.tables.iter_entries(BLOCK_RECORD) {
            if !self.tables.db.records[record].extra.has_layout || is_any_layout(self, record)? {
                continue;
            }
            let name = self.tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)?;
            let name = name.as_str().ok_or(PyErr::AttributeError)?.to_string();
            if is_special_block(&name) || refs.contains(&name.to_uppercase()) {
                continue;
            }
            trash.push(name);
        }
        for name in trash {
            self.blocks.delitem(&mut self.tables, &PyVal::Str(name))?;
        }
        Ok(())
    }
}

const REVCLOUD_PROPS: &str = "RevcloudProps";
const REVCLOUD_CALLIGRAPHY: f64 = 0.1;
const REVCLOUD_BULGE_TOLERANCE: f64 = 0.02;
const CLOSED_FLAG: i64 = 1;

/// `ezdxf.revcloud.add_entity` (layout given by its block record).
pub fn revcloud_add_entity(doc: &mut Drawing, layout: Id, vertices: &[(f64, f64)], segment_length: f64, calligraphy: bool) -> Res<Id> {
    let mut bulge = dxf_tools::revcloud::REQUIRED_BULGE;
    let mut closed = vertices.to_vec();
    if closed.len() < 3 {
        return Err(PyErr::ValueError);
    }
    if closed.first() != closed.last() {
        closed.push(closed[0]);
    }
    if dxf_math::construct::has_clockwise_orientation(&closed).map_err(|_| PyErr::ValueError)? {
        bulge = -bulge;
    }
    let end_width = if calligraphy { segment_length * REVCLOUD_CALLIGRAPHY } else { 0.0 };
    let points = dxf_tools::revcloud::points(vertices, segment_length, bulge, 0.0, end_width).map_err(|_| PyErr::ValueError)?;
    let id = crate::factories::new_entity(&mut doc.tables.db, layout, "LWPOLYLINE", &Vec::new())?;
    doc.tables.db.records[id].extra.lw = points.to_vec();
    doc.tables.db.set_ns(id, "flags", serde_json::json!(CLOSED_FLAG))?;
    crate::docops::set_xdata(doc, id, REVCLOUD_PROPS, &serde_json::json!([["tag", 1070, 0], ["tag", 1040, segment_length]]))?;
    let key = PyVal::Str(REVCLOUD_PROPS.to_string());
    if !doc.tables.has(crate::tables::APPID, &key)? {
        doc.tables.new_op(crate::tables::APPID, &key, Vec::new())?;
    }
    Ok(id)
}

/// `ezdxf.revcloud.is_revcloud`.
pub fn is_revcloud(doc: &Drawing, id: Id) -> bool {
    let record = &doc.tables.db.records[id];
    if !record.entity.alive || record.entity.dxftype != "LWPOLYLINE" {
        return false;
    }
    let closed = record.entity.ns.get("flags", Value::Null).ok().and_then(|v| v.as_i64()).unwrap_or(0) & CLOSED_FLAG != 0;
    if !closed || !record.entity.has_xdata(REVCLOUD_PROPS).unwrap_or(false) {
        return false;
    }
    record.extra.lw.iter().all(|p| (dxf_tools::revcloud::REQUIRED_BULGE - p[4].abs()).abs() < REVCLOUD_BULGE_TOLERANCE)
}

const ATTRIB_TYPE_MULTI_LINE: i64 = 2;
const MTEXT_LINE_BREAK: &str = "\\P";

fn json_xyz(v: &Value) -> Value {
    v.clone()
}

/// `attdef.embed_mtext(MText(insert, text))` for an MTEXT with otherwise default
/// geometry (left-top attachment, no rotation, WCS extrusion).
pub fn attdef_embed_mtext(doc: &mut Drawing, attdef: Id, insert: &Value, text: &str) -> Res<()> {
    let mtext = crate::factories::new_virtual(&mut doc.tables.db, "MTEXT", &Vec::new())?;
    doc.tables.db.set_ns(mtext, "insert", insert.clone())?;
    doc.tables.db.alive_mut(mtext)?.extra.text = Some(text.replace('\n', MTEXT_LINE_BREAK));
    crate::factories_more::embed_mtext(doc, attdef, mtext)?;
    set_embedded_insert(doc, attdef, insert)
}

fn set_embedded_insert(doc: &mut Drawing, id: Id, insert: &Value) -> Res<()> {
    let db = &mut doc.tables.db;
    db.set_ns(id, "insert", json_xyz(insert))?;
    db.set_ns(id, "align_point", json_xyz(insert))?;
    let embedded = db.alive_mut(id)?.extra.embedded.as_mut().ok_or(PyErr::TypeError)?;
    embedded.ns.set("insert", json_xyz(insert)).map_err(ns_err)
}

/// `Insert.add_auto_attribs` including ATTDEFs with an embedded MTEXT
/// (uniform transformations only: the MTEXT insert follows the ATTRIB insert).
pub fn add_auto_attribs_embedded(doc: &mut Drawing, insert: Id, values: &[(String, String)]) -> Res<()> {
    use crate::blockref::{attdef_attribs, attdefs, attach, block_name, insert_matrix, json_vec, pop, transform_attrib};
    crate::factories::require_insert(&doc.tables.db, insert)?;
    let name = block_name(&doc.tables.db, insert)?;
    let Some(record) = doc.blocks.get(&doc.tables, &name)? else { return Ok(()) };
    let block = doc.tables.db.records[record].extra.block.ok_or(PyErr::AssertionError)?;
    let base_point = json_vec(&doc.tables.db.alive(block)?.entity.ns.attr("base_point").map_err(ns_err)?)?;
    let m = insert_matrix(&doc.tables.db, insert, base_point)?;
    for attdef in attdefs(&doc.tables.db, record) {
        let db = &mut doc.tables.db;
        let mut attrib = attdef_attribs(db, attdef)?;
        if !attrib.iter().any(|(k, _)| k == "tag") || !attrib.iter().any(|(k, _)| k == "insert") {
            continue;
        }
        let tag = pop(&mut attrib, "tag").ok_or(PyErr::KeyError)?;
        let given = match &tag {
            Value::String(t) => values.iter().find(|(k, _)| k == t).map(|(_, v)| v.clone()),
            _ => None,
        };
        let text = given.unwrap_or_else(|| attrib.iter().find(|(k, _)| k == "text").and_then(|(_, v)| v.as_str().map(str::to_string)).unwrap_or_default());
        let location = pop(&mut attrib, "insert").ok_or(PyErr::KeyError)?;
        let added = attach(db, insert, attrib, tag, Value::String(text.clone()), location)?;
        let template = db.records[attdef].extra.embedded.clone();
        if let Some(mut embedded) = template {
            let stored = text.replace('\n', MTEXT_LINE_BREAK);
            let first = stored.split(MTEXT_LINE_BREAK).next().unwrap_or("").to_string();
            embedded.text = stored;
            db.records[added].extra.embedded = Some(embedded);
            db.set_ns(added, "text", Value::String(first))?;
            db.set_ns(added, "attribute_type", serde_json::json!(ATTRIB_TYPE_MULTI_LINE))?;
        }
        transform_attrib(db, added, &m)?;
        if db.records[added].extra.embedded.is_some() {
            let at = db.alive(added)?.entity.ns.attr("insert").map_err(ns_err)?;
            let embedded = db.records[added].extra.embedded.as_mut().ok_or(PyErr::TypeError)?;
            embedded.ns.set("insert", at).map_err(ns_err)?;
        }
    }
    Ok(())
}

/// Summary of an ATTRIB/ATTDEF: `has_embedded_mtext_entity`, `virtual_mtext_entity()`.
pub fn text_info(doc: &Drawing, id: Id) -> Res<Value> {
    let record = doc.tables.db.alive(id)?;
    let ns = &record.entity.ns;
    let mtext = record.extra.embedded.as_ref().map(|e| {
        serde_json::json!({
            "text": e.text.replace(MTEXT_LINE_BREAK, "\n"),
            "insert": e.ns.get("insert", Value::Null).unwrap_or(Value::Null),
        })
    });
    Ok(serde_json::json!({
        "insert": ns.attr("insert").map_err(ns_err)?,
        "text": ns.attr("text").map_err(ns_err)?,
        "attribute_type": ns.get("attribute_type", Value::Null).map_err(ns_err)?,
        "has_embedded": record.extra.embedded.is_some(),
        "mtext": mtext,
    }))
}

fn header_value(doc: &Drawing, var: &str) -> Option<Value> {
    crate::tables::to_json(&doc.header.get_item(var).ok()?).ok()
}

/// `GfxAttribs.load_from_header(doc)`.
pub fn gfx_load_from_header(doc: &Drawing) -> Result<dxf_tools::gfxattribs::GfxAttribs, &'static str> {
    use dxf_tools::gfxattribs as g;
    let mut attribs = g::GfxAttribs::default();
    let pairs = [
        ("layer", "$CLAYER", Value::String(g::DEFAULT_LAYER.into())),
        ("color", "$CECOLOR", serde_json::json!(g::DEFAULT_ACI_COLOR)),
        ("linetype", "$CELTYPE", Value::String(g::DEFAULT_LINETYPE.into())),
        ("lineweight", "$CELWEIGHT", serde_json::json!(g::DEFAULT_LINEWEIGHT)),
        ("ltscale", "$CELTSCALE", serde_json::json!(g::DEFAULT_LTSCALE)),
    ];
    for (name, var, default) in pairs {
        attribs.set(name, &header_value(doc, var).unwrap_or(default))?;
    }
    Ok(attribs)
}

/// `GfxAttribs.write_to_header(doc)`.
pub fn gfx_write_to_header(doc: &mut Drawing, attribs: &dxf_tools::gfxattribs::GfxAttribs) -> Res<()> {
    let layer = PyVal::Str(attribs.layer().to_string());
    if doc.tables.has(crate::tables::LAYER, &layer)? {
        doc.header.set_item("$CLAYER", &layer)?;
    }
    doc.header.set_item("$CECOLOR", &PyVal::Int(attribs.color()))?;
    let linetype = PyVal::Str(attribs.linetype().to_string());
    if doc.tables.has(crate::tables::LTYPE, &linetype)? {
        doc.header.set_item("$CELTYPE", &linetype)?;
    }
    doc.header.set_item("$CELWEIGHT", &PyVal::Int(attribs.lineweight()))?;
    doc.header.set_item("$CELTSCALE", &PyVal::Float(attribs.ltscale()))
}

/// `GfxAttribs.from_entity(entity)`.
pub fn gfx_from_entity(doc: &Drawing, id: Id) -> Result<dxf_tools::gfxattribs::GfxAttribs, &'static str> {
    let props = dxf_entity::gfx_api::graphic_properties(&doc.tables.db.records[id].entity).map_err(|_| "DXFValueError")?;
    match props {
        Value::Object(map) => dxf_tools::gfxattribs::GfxAttribs::from_dict(&map),
        _ => Ok(dxf_tools::gfxattribs::GfxAttribs::default()),
    }
}
