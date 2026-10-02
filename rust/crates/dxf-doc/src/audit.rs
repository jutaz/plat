//! `ezdxf.audit.Auditor` (subset): the entity level checks of upstream
//! test_424_audit, the BLOCKS section audit, the layer linetype audit, the
//! block reference cycle detector and the modelspace / active paperspace
//! checks of `Auditor.run`.
//!
//! Not ported: root dict / OBJECTS / groups / layouts audit, table head and
//! handle repairs, entity database repair, and the type specific audits of
//! entities other than INSERT, TEXT, MTEXT, ATTRIB, ATTDEF (they only get
//! the common `DXFGraphic.audit`).

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Kind, Res};
use crate::layout_core;
use crate::objects::dict_entries;
use crate::pyval::PyVal;
use crate::tabledefs::ORDER;
use crate::tables::{TablesSection, BLOCK_RECORD, LAYER, LTYPE, STYLE};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const REMOVED_INVALID_GRAPHIC_ENTITY: i64 = 11;
pub const REMOVED_INVALID_DXF_OBJECT: i64 = 12;
pub const REMOVED_STANDALONE_ATTRIB_ENTITY: i64 = 13;
pub const REMOVED_ENTITY_WITH_INVALID_OWNER_HANDLE: i64 = 16;
pub const MODELSPACE_NOT_FOUND: i64 = 17;
pub const ACTIVE_PAPERSPACE_LAYOUT_NOT_FOUND: i64 = 18;
pub const UNDEFINED_LINETYPE: i64 = 100;
pub const UNDEFINED_TEXT_STYLE: i64 = 102;
pub const UNDEFINED_BLOCK: i64 = 103;
pub const INVALID_BLOCK_REFERENCE_CYCLE: i64 = 104;
pub const UNDEFINED_BLOCK_NAME: i64 = 115;
pub const BLOCK_NAME_MISMATCH: i64 = 119;
pub const INVALID_OWNER_HANDLE: i64 = 202;
pub const MISSING_REQUIRED_ROOT_DICT_ENTRY: i64 = 1;
pub const ROOT_DICT_NOT_FOUND: i64 = 15;
pub const INVALID_TABLE_HANDLE: i64 = 110;
pub const INVALID_VERTEX_COUNT: i64 = 212;
const REQUIRED_ROOT_DICT_ENTRIES: [&str; 2] = ["ACAD_GROUP", "ACAD_PLOTSTYLENAME"];
const DXF12: &str = "AC1009";
/// viewports, linetypes, layers, styles, views, ucs, appids, dimstyles, block_records
const TABLE_AUDIT_ORDER: [usize; 9] = [7, 1, 0, 4, 6, 5, 2, 3, 8];
pub const INVALID_LAYER_NAME: i64 = 203;
pub const INVALID_COLOR_INDEX: i64 = 204;
pub const INVALID_LINEWEIGHT: i64 = 205;
pub const INVALID_EXTRUSION_VECTOR: i64 = 210;
pub const INVALID_TRANSPARENCY: i64 = 223;
pub const TAG_ATTRIBUTE_MISSING: i64 = 227;
pub const INVALID_SPLINE_DEFINITION: i64 = 217;
pub const INVALID_SPLINE_CONTROL_POINT_COUNT: i64 = 218;
pub const INVALID_SPLINE_FIT_POINT_COUNT: i64 = 219;
pub const INVALID_SPLINE_KNOT_VALUE_COUNT: i64 = 220;
pub const INVALID_SPLINE_WEIGHT_COUNT: i64 = 221;

const INVALID_LAYER_NAME_CHARACTERS: &str = "<>/\\\":;?*=`";
const VALID_LINEWEIGHTS: [i64; 24] =
    [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];
const LINEWEIGHT_BYLAYER: i64 = -1;
const MAX_LINEWEIGHT: i64 = 211;
const TRANSPARENCY_BYBLOCK: i64 = 0x0100_0000;
const TRANSPARENCY_FLAG: i64 = 0x0200_0000;
const MAX_ACI: i64 = 257;
const VECTOR_ABS_TOL: f64 = 1e-12;

#[derive(Debug, Clone)]
pub struct ErrorEntry {
    pub code: i64,
    pub message: String,
    pub entity: Option<Id>,
}

pub struct Auditor {
    pub errors: Vec<ErrorEntry>,
    pub fixes: Vec<ErrorEntry>,
    rootdict_handle: Option<String>,
    trash: Vec<Id>,
}

fn is_valid_table_name(name: &str) -> bool {
    let name = if name.contains('\\') { name.replace("\\U+", "").replace("\\M+", "") } else { name.to_string() };
    !name.chars().any(|c| INVALID_LAYER_NAME_CHARACTERS.contains(c))
}

pub fn is_valid_layer_name(name: &str) -> bool {
    match name.strip_prefix('*') {
        Some(rest) if !rest.is_empty() => is_valid_table_name(rest),
        _ => is_valid_table_name(name),
    }
}

/// `validator.fix_lineweight`.
pub fn fix_lineweight(weight: i64) -> i64 {
    if VALID_LINEWEIGHTS.contains(&weight) || (-3..=-1).contains(&weight) {
        return weight;
    }
    if weight < -3 {
        return LINEWEIGHT_BYLAYER;
    }
    if weight > MAX_LINEWEIGHT {
        return MAX_LINEWEIGHT;
    }
    VALID_LINEWEIGHTS[VALID_LINEWEIGHTS.partition_point(|&w| w <= weight)]
}

fn is_transparency(value: &Value) -> bool {
    match value.as_i64() {
        Some(v) => v == TRANSPARENCY_BYBLOCK || v & TRANSPARENCY_FLAG != 0,
        None => false,
    }
}

pub(crate) fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

pub(crate) fn show(value: Option<&str>) -> String {
    value.unwrap_or("None").to_string()
}

pub(crate) fn entity_str(t: &TablesSection, id: Id) -> String {
    let record = &t.db.records[id];
    let handle = record.entity.ns.attr("handle").ok().and_then(|v| text(&v));
    format!("{}(#{})", record.entity.dxftype, show(handle.as_deref()))
}

pub(crate) fn attr(t: &TablesSection, id: Id, key: &str) -> Res<Value> {
    t.db.records[id].entity.ns.attr(key).map_err(ns_err)
}

pub(crate) fn has(t: &TablesSection, id: Id, key: &str) -> bool {
    t.db.records[id].entity.ns.hasattr(key)
}

pub(crate) fn handle_of(t: &TablesSection, id: Id) -> Option<String> {
    t.db.records[id].entity.ns.attr("handle").ok().and_then(|v| text(&v))
}

pub(crate) fn alive(t: &TablesSection, id: Id) -> bool {
    t.db.records[id].entity.alive
}

impl Auditor {
    pub fn new(drawing: &Drawing) -> Res<Self> {
        let rootdict_handle = drawing.tables.db.handle_of(drawing.rootdict)?;
        Ok(Self { errors: Vec::new(), fixes: Vec::new(), rootdict_handle, trash: Vec::new() })
    }

    pub fn reset(&mut self, t: &mut TablesSection) {
        self.errors.clear();
        self.fixes.clear();
        self.empty_trashcan(t);
    }

    pub(crate) fn add_error(&mut self, code: i64, message: String, entity: Option<Id>) {
        self.errors.push(ErrorEntry { code, message, entity });
    }

    pub(crate) fn fixed_error(&mut self, code: i64, message: String, entity: Option<Id>) {
        self.fixes.push(ErrorEntry { code, message, entity });
    }

    pub fn trash(&mut self, t: &mut TablesSection, id: Id) {
        if !alive(t, id) {
            return;
        }
        if handle_of(t, id).is_some() {
            self.trash.push(id);
        } else {
            t.db.destroy_tree(id);
        }
    }

    pub fn empty_trashcan(&mut self, t: &mut TablesSection) {
        for id in std::mem::take(&mut self.trash) {
            if !alive(t, id) {
                continue;
            }
            let registered = handle_of(t, id).is_some_and(|h| t.db.get(&h).is_some());
            if registered {
                let _ = t.db.delete_entity(id);
            } else {
                t.db.destroy_tree(id);
            }
        }
    }

    pub fn check_entity_linetype(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        if !has(t, id, "linetype") {
            return Ok(());
        }
        let linetype = text(&attr(t, id, "linetype")?).unwrap_or_default().to_lowercase();
        if linetype == "bylayer" || linetype == "byblock" {
            return Ok(());
        }
        if !t.has(LTYPE, &PyVal::Str(linetype.clone()))? {
            t.db.records[id].entity.ns.discard("linetype");
            let message = format!("Removed undefined linetype {linetype} in {}", entity_str(t, id));
            self.fixed_error(UNDEFINED_LINETYPE, message, Some(id));
        }
        Ok(())
    }

    pub fn check_text_style(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        if !has(t, id, "style") {
            return Ok(());
        }
        let style = text(&attr(t, id, "style")?).unwrap_or_default();
        if !t.has(STYLE, &PyVal::Str(style.clone()))? {
            t.db.records[id].entity.ns.discard("style");
            let message = format!("Removed undefined text style \"{style}\" from {}.", entity_str(t, id));
            self.fixed_error(UNDEFINED_TEXT_STYLE, message, Some(id));
        }
        Ok(())
    }

    pub fn check_for_valid_layer_name(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        let name = text(&attr(t, id, "layer")?).unwrap_or_default();
        if !is_valid_layer_name(&name) {
            let message = format!("Invalid layer name \"{name}\" in {}", entity_str(t, id));
            self.add_error(INVALID_LAYER_NAME, message, Some(id));
        }
        Ok(())
    }

    pub fn check_entity_color_index(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        let color = attr(t, id, "color")?.as_i64().unwrap_or(0);
        if !(0..=MAX_ACI).contains(&color) {
            t.db.records[id].entity.ns.discard("color");
            let message = format!("Removed invalid color index of {}.", entity_str(t, id));
            self.fixed_error(INVALID_COLOR_INDEX, message, Some(id));
        }
        Ok(())
    }

    pub fn check_entity_lineweight(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        let weight = attr(t, id, "lineweight")?.as_i64().unwrap_or(LINEWEIGHT_BYLAYER);
        if fix_lineweight(weight) != weight {
            t.db.set_ns(id, "lineweight", json!(fix_lineweight(weight)))?;
            let message = format!("Fixed invalid lineweight of {}.", entity_str(t, id));
            self.fixed_error(INVALID_LINEWEIGHT, message, Some(id));
        }
        Ok(())
    }

    pub fn check_owner_exist(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        if !has(t, id, "owner") {
            return Ok(());
        }
        let owner = text(&attr(t, id, "owner")?);
        let handle = handle_of(t, id);
        let dxftype = t.db.records[id].entity.dxftype.clone();
        let is_root = handle.is_some() && handle == self.rootdict_handle;
        if owner.as_deref() == Some("0") && (is_root || dxftype == "TABLE") {
            return Ok(());
        }
        if owner.as_deref().is_some_and(|o| t.db.get(o).is_some()) {
            return Ok(());
        }
        if is_root {
            t.db.set_ns(id, "owner", json!("0"))?;
            let message = format!("Fixed invalid owner handle in root {}.", entity_str(t, id));
            self.fixed_error(INVALID_OWNER_HANDLE, message, None);
        } else if dxftype == "TABLE" {
            let name = text(&t.db.records[id].entity.ns.get("name", json!("UNKNOWN")).map_err(ns_err)?).unwrap_or_default();
            t.db.set_ns(id, "owner", json!("0"))?;
            self.fixed_error(INVALID_OWNER_HANDLE, format!("Fixed invalid owner handle for {name} table."), None);
        } else {
            let message = format!("Deleted {} entity with invalid owner handle #{}.", entity_str(t, id), show(owner.as_deref()));
            self.fixed_error(INVALID_OWNER_HANDLE, message, None);
            if let Some(target) = handle.and_then(|h| t.db.get(&h)) {
                self.trash(t, target);
            }
        }
        Ok(())
    }

    pub fn check_extrusion_vector(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        let value = attr(t, id, "extrusion")?;
        let is_null = value.as_array().is_some_and(|v| v.iter().all(|c| c.as_f64().unwrap_or(1.0).abs() <= VECTOR_ABS_TOL));
        if is_null {
            t.db.records[id].entity.ns.discard("extrusion");
            let message = format!("Fixed extrusion vector for entity: {}.", entity_str(t, id));
            self.fixed_error(INVALID_EXTRUSION_VECTOR, message, Some(id));
        }
        Ok(())
    }

    pub fn check_transparency(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        let value = attr(t, id, "transparency")?;
        if value.is_null() || is_transparency(&value) {
            return Ok(());
        }
        t.db.records[id].entity.ns.discard("transparency");
        let message = format!("Fixed invalid transparency for entity: {}.", entity_str(t, id));
        self.fixed_error(INVALID_TRANSPARENCY, message, Some(id));
        Ok(())
    }

    /// `DXFGraphic.audit`.
    pub(crate) fn audit_graphic(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        if !alive(t, id) {
            return Ok(());
        }
        self.check_owner_exist(t, id)?;
        if has(t, id, "layer") {
            self.check_for_valid_layer_name(t, id)?;
        }
        if has(t, id, "linetype") {
            self.check_entity_linetype(t, id)?;
        }
        if has(t, id, "color") {
            self.check_entity_color_index(t, id)?;
        }
        if has(t, id, "lineweight") {
            self.check_entity_lineweight(t, id)?;
        }
        if has(t, id, "extrusion") {
            self.check_extrusion_vector(t, id)?;
        }
        if has(t, id, "transparency") {
            self.check_transparency(t, id)?;
        }
        Ok(())
    }

    /// `Spline.audit`.
    fn audit_spline(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        self.audit_graphic(t, id)?;
        let degree = attr(t, id, "degree")?.as_i64().unwrap_or(0);
        let name = entity_str(t, id);
        if degree < 1 {
            let message = format!("Removed {name} with invalid degree: {degree} < 1.");
            self.fixed_error(INVALID_SPLINE_DEFINITION, message, None);
            self.trash(t, id);
            return Ok(());
        }
        let data = t.db.records[id].extra.spline.clone().unwrap_or_default();
        let (n_control, n_fit) = (data.control_points.len() as i64, data.fit_points.len() as i64);
        if n_control == 0 && n_fit == 0 {
            let message = format!("Removed {name} without any points (no geometry).");
            self.fixed_error(INVALID_SPLINE_DEFINITION, message, None);
            self.trash(t, id);
            return Ok(());
        }
        let order = degree + 1;
        if n_control > 0 {
            let required = order.max(2);
            if n_control < required {
                let message = format!("Removed {name} with invalid control point count: {n_control} < {required}");
                self.fixed_error(INVALID_SPLINE_CONTROL_POINT_COUNT, message, None);
                self.trash(t, id);
                return Ok(());
            }
            let (n_weights, n_knots) = (data.weights.len() as i64, data.knots.len() as i64);
            let knots_required = n_control + order;
            if n_knots < knots_required {
                let message = format!("Removed {name} with invalid knot value count: {n_knots} < {knots_required}");
                self.fixed_error(INVALID_SPLINE_KNOT_VALUE_COUNT, message, None);
                self.trash(t, id);
                return Ok(());
            }
            if n_weights != 0 && n_weights != n_control {
                let message = format!("Removed {name} with invalid weight count: {n_weights} != {n_control}");
                self.fixed_error(INVALID_SPLINE_WEIGHT_COUNT, message, None);
                self.trash(t, id);
            }
            return Ok(());
        }
        let required = (order - 2).max(2);
        if n_fit < required {
            let message = format!("Removed {name} with invalid fit point count: {n_fit} < {required}");
            self.fixed_error(INVALID_SPLINE_FIT_POINT_COUNT, message, None);
            self.trash(t, id);
            return Ok(());
        }
        if !data.knots.is_empty() {
            let message = format!("Removed unused knot values for {name} defined by fit points.");
            self.fixed_error(INVALID_SPLINE_KNOT_VALUE_COUNT, message, None);
            if let Some(d) = t.db.records[id].extra.spline.as_mut() {
                d.knots.clear();
            }
        }
        if !data.weights.is_empty() {
            let message = format!("Removed unused weights for {name} defined by fit points.");
            self.fixed_error(INVALID_SPLINE_WEIGHT_COUNT, message, None);
            if let Some(d) = t.db.records[id].extra.spline.as_mut() {
                d.weights.clear();
            }
        }
        Ok(())
    }

    fn audit_insert(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        self.audit_graphic(t, id)?;
        let name = text(&attr(t, id, "name")?);
        match name {
            None => {
                let message = format!("Deleted entity {} without a BLOCK name", entity_str(t, id));
                self.fixed_error(UNDEFINED_BLOCK_NAME, message, None);
                self.trash(t, id);
            }
            Some(name) => {
                if !t.has(BLOCK_RECORD, &PyVal::Str(name))? {
                    let message = format!("Deleted entity {} without required BLOCK definition.", entity_str(t, id));
                    self.fixed_error(UNDEFINED_BLOCK, message, None);
                    self.trash(t, id);
                }
            }
        }
        Ok(())
    }

    fn audit_block(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        let Some(owner_handle) = text(&attr(t, id, "owner")?) else { return Ok(()) };
        let Some(owner) = t.db.get(&owner_handle) else { return Ok(()) };
        let owner_name = text(&t.db.records[owner].entity.ns.get("name", json!("")).map_err(ns_err)?).unwrap_or_default().to_uppercase();
        let block_name = text(&t.db.records[id].entity.ns.get("name", json!("")).map_err(ns_err)?).unwrap_or_default().to_uppercase();
        if owner_name != block_name {
            let message = format!(
                "{} name '{block_name}' and {} name '{owner_name}' mismatch",
                entity_str(t, id),
                entity_str(t, owner)
            );
            self.add_error(BLOCK_NAME_MISMATCH, message, None);
        }
        Ok(())
    }

    fn audit_layer(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        let linetype = text(&attr(t, id, "linetype")?).unwrap_or_default();
        if t.has(LTYPE, &PyVal::Str(linetype.clone()))? {
            return Ok(());
        }
        t.db.set_ns(id, "linetype", json!("Continuous"))?;
        let name = text(&attr(t, id, "name")?).unwrap_or_default();
        let message = format!("Replaced undefined linetype {linetype} in layer '{name}' by CONTINUOUS");
        self.fixed_error(UNDEFINED_LINETYPE, message, Some(id));
        Ok(())
    }

    /// `BlockRecord.audit` -> `EntitySpace.audit`: entities whose handle maps to
    /// another database entry are purged.
    fn audit_block_record(&mut self, t: &mut TablesSection, id: Id) {
        let space = t.db.records[id].extra.space.clone();
        for entity in space {
            if !alive(t, entity) {
                continue;
            }
            let registered = handle_of(t, entity).is_some_and(|h| t.db.get(&h) == Some(entity));
            if registered {
                continue;
            }
            let message = format!("Removed entity {} with a conflicting handle and without a database entry.", entity_str(t, entity));
            self.fixed_error(REMOVED_INVALID_DXF_OBJECT, message, None);
            t.db.records[id].extra.space.retain(|&e| e != entity);
            t.db.records[entity].entity.destroy();
        }
    }

    /// `entity.audit(auditor)` for the entity types ported here.
    pub fn audit_entity(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        if !alive(t, id) {
            return Ok(());
        }
        let record = &t.db.records[id];
        let (kind, dxftype) = (record.kind, record.entity.dxftype.clone());
        match dxftype.as_str() {
            "INSERT" => self.audit_insert(t, id),
            "TEXT" => {
                self.audit_graphic(t, id)?;
                self.check_text_style(t, id)
            }
            "MTEXT" => {
                if !attr(t, id, "owner")?.is_null() {
                    self.audit_graphic(t, id)?;
                }
                self.check_text_style(t, id)
            }
            "ATTRIB" | "ATTDEF" => {
                self.audit_graphic(t, id)?;
                self.check_text_style(t, id)?;
                if !has(t, id, "tag") {
                    let message = format!("Missing mandatory \"tag\" attribute, entity {} deleted.", entity_str(t, id));
                    self.fixed_error(TAG_ATTRIBUTE_MISSING, message, None);
                    self.trash(t, id);
                }
                Ok(())
            }
            "LEADER" => {
                self.audit_graphic(t, id)?;
                let count = t.db.records[id].extra.vertices.len();
                if count < 2 {
                    let message = format!("Deleted entity {} with invalid vertex count = {count}.", entity_str(t, id));
                    self.fixed_error(INVALID_VERTEX_COUNT, message, Some(id));
                    t.db.destroy_tree(id);
                }
                Ok(())
            }
            "SPLINE" | "HELIX" => self.audit_spline(t, id),
            "MESH" => self.audit_mesh(t, id),
            "DICTIONARY" | "ACDBDICTIONARYWDFLT" => {
                self.audit_dictionary(t, id);
                Ok(())
            }
            "MLINESTYLE" => {
                self.audit_mline_style(t, id);
                Ok(())
            }
            "BLOCK" => self.audit_block(t, id),
            "ENDBLK" => Ok(()),
            "LAYER" => self.audit_layer(t, id),
            "BLOCK_RECORD" => {
                self.audit_block_record(t, id);
                Ok(())
            }
            _ if kind == Kind::Gfx => self.audit_graphic(t, id),
            _ => Ok(()),
        }
    }

    /// `BlocksSection.audit`.
    fn audit_blocks(&mut self, t: &mut TablesSection) -> Res<()> {
        for record in t.iter_entries(BLOCK_RECORD) {
            let record_handle = handle_of(t, record);
            let record_name = text(&attr(t, record, "name")?).unwrap_or_default();
            let mut unlink = Vec::new();
            for entity in layout_core::entities(&t.db, record) {
                if !layout_core::is_graphic_entity(&t.db, entity) {
                    let message = format!("Removed invalid DXF entity {} from BLOCK '{record_name}'.", entity_str(t, entity));
                    self.fixed_error(REMOVED_INVALID_GRAPHIC_ENTITY, message, None);
                    self.trash(t, entity);
                } else if t.db.records[entity].entity.dxftype == "ATTRIB" {
                    let message = format!("Removed standalone {} entity from BLOCK '{record_name}'.", entity_str(t, entity));
                    self.fixed_error(REMOVED_STANDALONE_ATTRIB_ENTITY, message, None);
                    self.trash(t, entity);
                }
                if !alive(t, entity) {
                    continue;
                }
                let owner = text(&attr(t, entity, "owner")?);
                if owner != record_handle {
                    let message = format!(
                        "Removed DXF entity {} with invalid owner handle (#{} != #{}) from BLOCK '{record_name}'.",
                        entity_str(t, entity),
                        show(owner.as_deref()),
                        show(record_handle.as_deref())
                    );
                    self.fixed_error(REMOVED_ENTITY_WITH_INVALID_OWNER_HANDLE, message, None);
                    unlink.push(entity);
                }
            }
            for entity in unlink {
                if !alive(t, entity) {
                    continue;
                }
                let space = &mut t.db.records[record].extra.space;
                if let Some(pos) = space.iter().position(|&e| e == entity) {
                    space.remove(pos);
                }
            }
        }
        Ok(())
    }

    pub fn check_block_reference_cycles(&mut self, t: &mut TablesSection) -> Res<()> {
        let detector = BlockCycleDetector::new(t)?;
        for record in block_records(t) {
            let name = text(&attr(t, record, "name")?).unwrap_or_default();
            if detector.has_cycle(&name) {
                let message = format!("Invalid block reference cycle detected in block \"{name}\".");
                self.add_error(INVALID_BLOCK_REFERENCE_CYCLE, message, Some(record));
            }
        }
        Ok(())
    }

    fn check_modelspace_exist(&mut self, drawing: &Drawing) {
        let found = drawing.layouts.iter().any(|(key, l)| key == "MODEL" && drawing.tables.db.records[l.block_record].entity.alive);
        if !found {
            self.add_error(MODELSPACE_NOT_FOUND, "Required modelspace layout not found.".to_string(), None);
        }
    }

    fn check_active_layout_exist(&mut self, drawing: &Drawing) {
        let t = &drawing.tables;
        let found = drawing.layouts.iter().any(|(_, l)| {
            alive(t, l.block_record)
                && attr(t, l.block_record, "name").ok().and_then(|v| text(&v)).is_some_and(|n| n.to_lowercase() == "*paper_space")
        });
        if !found {
            self.add_error(ACTIVE_PAPERSPACE_LAYOUT_NOT_FOUND, "Required active paperspace layout not found.".to_string(), None);
        }
    }

    /// `Auditor.check_root_dict`: false aborts the audit.
    fn check_root_dict(&mut self, drawing: &mut Drawing) -> Res<bool> {
        let id = drawing.rootdict;
        let t = &mut drawing.tables;
        if t.db.records[id].entity.dxftype != "DICTIONARY" {
            let message = format!(
                "Critical error - first object in OBJECTS section is not the expected root dictionary, found {}.",
                entity_str(t, id)
            );
            self.add_error(ROOT_DICT_NOT_FOUND, message, None);
            return Ok(false);
        }
        let owner = text(&t.db.records[id].entity.ns.get("owner", Value::Null).map_err(ns_err)?);
        if owner.as_deref() != Some("0") {
            t.db.set_ns(id, "owner", json!("0"))?;
            let message = format!("Fixed invalid owner handle in root {}.", entity_str(t, id));
            self.fixed_error(INVALID_OWNER_HANDLE, message, None);
        }
        Ok(true)
    }

    fn check_root_dict_entries(&mut self, drawing: &mut Drawing) -> Res<()> {
        let root = drawing.rootdict;
        for name in REQUIRED_ROOT_DICT_ENTRIES {
            let found = dict_entries(&mut drawing.tables.db, root)?.iter().any(|(k, _)| k == name);
            if !found {
                self.add_error(MISSING_REQUIRED_ROOT_DICT_ENTRY, format!("Missing rootdict entry: {name}"), Some(root));
            }
        }
        Ok(())
    }

    /// `Auditor.check_tables` (head and entry handles only).
    fn check_tables(&mut self, t: &mut TablesSection, version: &str) -> Res<()> {
        for idx in TABLE_AUDIT_ORDER {
            let (head_fixed, entries) = t.audit_table(idx)?;
            if head_fixed && version > DXF12 {
                let message = format!("Fixed invalid table head handle in table {}", ORDER[idx]);
                self.fixed_error(INVALID_TABLE_HANDLE, message, None);
            }
            for entry in entries {
                let message = format!("Fixed invalid table entry handle in {}", entity_str(t, entry));
                self.fixed_error(INVALID_TABLE_HANDLE, message, None);
            }
        }
        Ok(())
    }

    /// `Auditor.run` for the ported checks.
    pub fn run(&mut self, drawing: &mut Drawing) -> Res<()> {
        if !self.check_root_dict(drawing)? {
            return Ok(());
        }
        let group_dict = Self::group_dict(drawing);
        self.audit_entitydb(&mut drawing.tables.db)?;
        self.check_root_dict_entries(drawing)?;
        self.check_modelspace_exist(drawing);
        self.check_active_layout_exist(drawing);
        let version = drawing.version.clone();
        self.check_tables(&mut drawing.tables, &version)?;
        self.audit_objects(drawing)?;
        self.audit_blocks(&mut drawing.tables)?;
        self.audit_groups(drawing, group_dict)?;
        self.audit_layouts(drawing)?;
        let t = &mut drawing.tables;
        let ids: Vec<Id> = t.db.items().map(|(_, id)| id).collect();
        for id in ids {
            self.audit_entity(t, id)?;
        }
        self.empty_trashcan(t);
        self.check_block_reference_cycles(t)?;
        self.empty_trashcan(t);
        drawing.objects.purge(&drawing.tables.db);
        Ok(())
    }
}

fn block_records(t: &TablesSection) -> Vec<Id> {
    t.iter_entries(BLOCK_RECORD).into_iter().filter(|&r| t.db.records[r].extra.has_layout).collect()
}

/// `BlockCycleDetector`: block name -> names of the referenced blocks.
pub struct BlockCycleDetector {
    pub blocks: HashMap<String, HashSet<String>>,
}

impl BlockCycleDetector {
    pub fn new(t: &TablesSection) -> Res<Self> {
        let mut blocks = HashMap::new();
        for record in block_records(t) {
            let name = text(&attr(t, record, "name")?).unwrap_or_default().to_lowercase();
            let mut inserts = HashSet::new();
            for entity in layout_core::entities(&t.db, record) {
                if t.db.records[entity].entity.dxftype == "INSERT" {
                    let target = t.db.records[entity].entity.ns.get("name", json!("")).map_err(ns_err)?;
                    inserts.insert(text(&target).unwrap_or_default().to_lowercase());
                }
            }
            blocks.insert(name, inserts);
        }
        Ok(Self { blocks })
    }

    pub fn has_cycle(&self, block_name: &str) -> bool {
        fn check(blocks: &HashMap<String, HashSet<String>>, name: &str, path: &mut Vec<String>) -> bool {
            let Some(inserts) = blocks.get(name) else { return false };
            path.push(name.to_string());
            for n in inserts {
                if path.contains(n) || check(blocks, n, path) {
                    return true;
                }
            }
            path.pop();
            false
        }
        check(&self.blocks, &block_name.to_lowercase(), &mut Vec::new())
    }
}
