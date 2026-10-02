//! Document bound behaviour of DIMSTYLE, SORTENTSTABLE and FIELDLIST entities
//! (upstream test_124, test_131, test_137): `DimStyle.set_arrows` /
//! `set_handles` / format setters, `SortEntsTable` editing and
//! `BaseLayout.entities_in_redraw_order`.

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, EntityDb, Id, Obj, Res};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use crate::tables::DIMSTYLE;
use dxf_tools::render_small::arrows;
use serde_json::{json, Value};

const ARROW_ATTRS: [&str; 4] = ["dimblk", "dimblk1", "dimblk2", "dimldrblk"];
const LINETYPE_ATTRS: [&str; 3] = ["dimltype", "dimltex1", "dimltex2"];
const TEXT_STYLE_ATTR: &str = "dimtxsty";
const DIMZIN_SUPPRESSES_LEADING_ZEROS: i64 = 4;
const DIMZIN_SUPPRESSES_TRAILING_ZEROS: i64 = 8;
/// AutoCAD draws sort handle "0" last.
const SORT_HANDLE_ZERO: i128 = 0xFFFF_FFFF_FFFF_FFFF;

fn text_attr(db: &EntityDb, id: Id, key: &str) -> Res<Option<String>> {
    match db.alive(id)?.entity.ns.get(key, Value::Null).map_err(ns_err)? {
        Value::String(s) if !s.is_empty() => Ok(Some(s)),
        _ => Ok(None),
    }
}

/// An argument that is present and not `None`.
fn arg<'a>(args: &'a Value, key: &str) -> Option<&'a Value> {
    args.get(key).filter(|v| !v.is_null())
}

fn dimtad(name: &str) -> Res<i64> {
    match name {
        "above" => Ok(1),
        "center" => Ok(0),
        "below" => Ok(4),
        _ => Err(PyErr::KeyError),
    }
}

fn dimjust(name: &str) -> Res<i64> {
    match name {
        "center" => Ok(0),
        "left" => Ok(1),
        "right" => Ok(2),
        "above1" => Ok(3),
        "above2" => Ok(4),
        _ => Err(PyErr::KeyError),
    }
}

impl Drawing {
    fn put_attr(&mut self, id: Id, key: &str, value: Value) -> Res<()> {
        self.tables.db.set_ns(id, key, value)
    }

    /// `DimStyle.set_arrows` of a style that belongs to a document.
    pub fn dimstyle_set_arrows(&mut self, id: Id, names: [&str; 4]) -> Res<()> {
        for (key, name) in ARROW_ATTRS.iter().zip(names) {
            self.put_attr(id, key, json!(name))?;
        }
        self.put_attr(id, "dimtsz", json!(0))?;
        for name in names {
            if arrows::is_acad_arrow(name) {
                self.arrow_create_block(name)?;
                continue;
            }
            if !name.is_empty() && !self.blocks.contains(&self.tables, &PyVal::Str(name.to_string()))? {
                return Err(PyErr::DxfValueError);
            }
        }
        Ok(())
    }

    /// `DimStyle.set_blk_handle`.
    fn dimstyle_set_blk_handle(&mut self, id: Id, attr: &str, arrow: &str) -> Res<()> {
        if arrow.is_empty() {
            self.tables.db.alive_mut(id)?.entity.ns.discard(attr);
            return Ok(());
        }
        let block_name = if arrows::is_acad_arrow(arrow) { self.arrow_create_block(arrow)? } else { arrow.to_string() };
        let Some(record) = self.blocks.get(&self.tables, &PyVal::Str(block_name))? else {
            return Err(PyErr::DxfValueError);
        };
        let handle = self.tables.db.handle_of(record)?.ok_or(PyErr::Unsupported)?;
        self.put_attr(id, attr, json!(handle))
    }

    /// `DimStyle.set_handles`: creates the acad arrow blocks it refers to.
    pub fn dimstyle_set_handles(&mut self, id: Id) -> Res<()> {
        if let Some(style) = text_attr(&self.tables.db, id, TEXT_STYLE_ATTR)? {
            let found = self.tables.get(crate::tables::STYLE, &PyVal::Str(style))?[0];
            let handle = self.tables.db.handle_of(found)?.ok_or(PyErr::Unsupported)?;
            self.put_attr(id, "dimtxsty_handle", json!(handle))?;
        }
        for key in ARROW_ATTRS {
            if let Some(name) = text_attr(&self.tables.db, id, key)? {
                self.dimstyle_set_blk_handle(id, &format!("{key}_handle"), &name)?;
            }
        }
        for key in LINETYPE_ATTRS {
            let Some(name) = text_attr(&self.tables.db, id, key)? else { continue };
            let found = self.tables.get(crate::tables::LTYPE, &PyVal::Str(name))?[0];
            let handle = self.tables.db.handle_of(found)?.ok_or(PyErr::Unsupported)?;
            self.put_attr(id, &format!("{key}_handle"), json!(handle))?;
        }
        Ok(())
    }

    /// `DimStyle.discard_handles`.
    pub fn dimstyle_discard_handles(&mut self, id: Id) -> Res<()> {
        let ns = &mut self.tables.db.alive_mut(id)?.entity.ns;
        for key in ARROW_ATTRS.iter().chain(LINETYPE_ATTRS.iter()).chain([TEXT_STYLE_ATTR].iter()) {
            ns.discard(&format!("{key}_handle"));
        }
        Ok(())
    }

    /// Export of the DIMSTYLE table: every entry sets its handles first
    /// (`DimStyle.export_entity`, DXF R2000+), which creates arrow blocks.
    pub fn export_dimstyle_table(&mut self, version: &str) -> Res<String> {
        if version <= "AC1009" {
            return self.tables.export_table(DIMSTYLE, version);
        }
        // The table export repeats the handle step with block record names only; the
        // handles are final here, so show it the block names and restore the arrows.
        let mut saved = Vec::new();
        for id in self.tables.iter_entries(DIMSTYLE) {
            self.dimstyle_set_handles(id)?;
            for key in ARROW_ATTRS {
                let Some(name) = text_attr(&self.tables.db, id, key)? else { continue };
                self.put_attr(id, key, json!(arrows::block_name(&name)))?;
                saved.push((id, key, name));
            }
        }
        let result = self.tables.export_table(DIMSTYLE, version);
        for (id, key, name) in saved {
            self.put_attr(id, key, json!(name))?;
        }
        result
    }

    /// The text, line and extension line setters of `DimStyle`; `args` holds
    /// the keyword arguments, absent or null means `None` / the default.
    pub fn dimstyle_format(&mut self, id: Id, op: &str, args: &Value) -> Res<()> {
        match op {
            "set_tick" => {
                let size = args.get("size").cloned().unwrap_or(json!(1));
                self.put_attr(id, "dimtsz", size)
            }
            "set_text_align" => {
                if let Some(valign) = arg(args, "valign").and_then(Value::as_str).filter(|v| !v.is_empty()) {
                    let valign = valign.to_lowercase();
                    self.put_attr(id, "dimtad", json!(dimtad(&valign)?))?;
                    if let (true, Some(shift)) = (valign == "center", arg(args, "vshift")) {
                        self.put_attr(id, "dimtvp", shift.clone())?;
                    }
                }
                if let Some(halign) = arg(args, "halign").and_then(Value::as_str).filter(|v| !v.is_empty()) {
                    self.put_attr(id, "dimjust", json!(dimjust(&halign.to_lowercase())?))?;
                }
                Ok(())
            }
            "set_text_format" => {
                let prefix = arg(args, "prefix").and_then(Value::as_str).unwrap_or("");
                let postfix = arg(args, "postfix").and_then(Value::as_str).unwrap_or("");
                if !prefix.is_empty() || !postfix.is_empty() {
                    self.put_attr(id, "dimpost", json!(format!("{prefix}<>{postfix}")))?;
                }
                if let Some(rnd) = arg(args, "rnd") {
                    self.put_attr(id, "dimrnd", rnd.clone())?;
                }
                let flag = |key: &str| args.get(key).cloned().unwrap_or(json!(true));
                let (lead, trail) = (flag("leading_zeros"), flag("trailing_zeros"));
                if !lead.is_null() || !trail.is_null() {
                    let mut dimzin = 0;
                    if lead == json!(false) {
                        dimzin = DIMZIN_SUPPRESSES_LEADING_ZEROS;
                    }
                    if trail == json!(false) {
                        dimzin += DIMZIN_SUPPRESSES_TRAILING_ZEROS;
                    }
                    self.put_attr(id, "dimzin", json!(dimzin))?;
                }
                if let Some(dec) = arg(args, "dec") {
                    self.put_attr(id, "dimdec", dec.clone())?;
                }
                if let Some(sep) = arg(args, "sep").and_then(Value::as_str) {
                    let mut chars = sep.chars();
                    let (Some(c), None) = (chars.next(), chars.next()) else { return Err(PyErr::TypeError) };
                    self.put_attr(id, "dimdsep", json!(c as u32))?;
                }
                Ok(())
            }
            "set_dimline_format" => {
                for (arg_name, attr) in [
                    ("color", "dimclrd"),
                    ("extension", "dimdle"),
                    ("lineweight", "dimlwd"),
                    ("disable1", "dimsd1"),
                    ("disable2", "dimsd2"),
                    ("linetype", "dimltype"),
                ] {
                    if let Some(value) = arg(args, arg_name) {
                        self.put_attr(id, attr, value.clone())?;
                    }
                }
                Ok(())
            }
            "set_extline_format" => {
                for (arg_name, attr) in [("color", "dimclre"), ("extension", "dimexe"), ("offset", "dimexo"), ("lineweight", "dimlwe")] {
                    if let Some(value) = arg(args, arg_name) {
                        self.put_attr(id, attr, value.clone())?;
                    }
                }
                if let Some(length) = arg(args, "fixed_length") {
                    self.put_attr(id, "dimfxlon", json!(1))?;
                    self.put_attr(id, "dimfxl", length.clone())?;
                }
                Ok(())
            }
            "set_extline1" | "set_extline2" => {
                let n = &op[op.len() - 1..];
                if args.get("disable").and_then(Value::as_bool).unwrap_or(false) {
                    self.put_attr(id, &format!("dimse{n}"), json!(1))?;
                }
                if let Some(linetype) = arg(args, "linetype") {
                    self.put_attr(id, &format!("dimltex{n}"), linetype.clone())?;
                }
                Ok(())
            }
            _ => Err(PyErr::Unsupported),
        }
    }

    fn sort_table(&mut self, id: Id) -> Res<&mut Vec<(String, String)>> {
        match &mut self.tables.db.alive_mut(id)?.extra.obj {
            Some(Obj::Sort(table)) => Ok(table),
            _ => Err(PyErr::AttributeError),
        }
    }

    /// `SortEntsTable.append`: an existing handle keeps its position.
    pub fn sort_append(&mut self, id: Id, handle: &str, sort_handle: &str) -> Res<()> {
        let table = self.sort_table(id)?;
        match table.iter_mut().find(|(h, _)| h == handle) {
            Some(slot) => slot.1 = sort_handle.to_string(),
            None => table.push((handle.to_string(), sort_handle.to_string())),
        }
        Ok(())
    }

    pub fn sort_clear(&mut self, id: Id) -> Res<()> {
        self.sort_table(id)?.clear();
        Ok(())
    }

    /// `SortEntsTable.set_handles` is `dict(handles)`.
    pub fn sort_set_handles(&mut self, id: Id, pairs: &[(String, String)]) -> Res<()> {
        self.sort_table(id)?.clear();
        for (handle, sort_handle) in pairs {
            self.sort_append(id, handle, sort_handle)?;
        }
        Ok(())
    }

    pub fn sort_remove_handle(&mut self, id: Id, handle: &str) -> Res<()> {
        self.sort_table(id)?.retain(|(h, _)| h != handle);
        Ok(())
    }

    pub fn sort_remove_invalid_handles(&mut self, id: Id) -> Res<()> {
        let mut table = std::mem::take(self.sort_table(id)?);
        table.retain(|(h, _)| self.tables.db.get(h).is_some());
        *self.sort_table(id)? = table;
        Ok(())
    }

    /// `doc.objects.new_entity("FIELDLIST", ...)`: the typed object starts with an empty handle list.
    pub fn new_fieldlist(&mut self, attribs: &[(String, Value)]) -> Res<Id> {
        let id = crate::layer_ovr::objects_new_entity(self, "FIELDLIST", attribs)?;
        self.tables.db.alive_mut(id)?.extra.obj = Some(Obj::Handles(Vec::new()));
        Ok(id)
    }

    /// `FieldList.handles = handles`.
    pub fn set_object_handles(&mut self, id: Id, handles: Vec<String>) -> Res<()> {
        match &mut self.tables.db.alive_mut(id)?.extra.obj {
            Some(Obj::Handles(list)) => {
                *list = handles;
                Ok(())
            }
            _ => Err(PyErr::AttributeError),
        }
    }

    /// `BaseLayout.entities_in_redraw_order`.
    pub fn entities_in_redraw_order(&self, record: Id, reverse: bool) -> Res<Vec<Id>> {
        let db = &self.tables.db;
        let mapping = layout_core::get_redraw_order(db, record)?;
        let order: i128 = if reverse { -1 } else { 1 };
        let mut keyed = Vec::new();
        for (index, entity) in layout_core::entities(db, record).into_iter().enumerate() {
            let handle = db.handle_of(entity)?.ok_or(PyErr::Unsupported)?;
            let sort = mapping.iter().find(|(h, _)| *h == handle).map_or(handle, |(_, s)| s.clone());
            let value = i128::from_str_radix(&sort, 16).map_err(|_| PyErr::ValueError)?;
            let value = if value == 0 { SORT_HANDLE_ZERO } else { value };
            keyed.push((value * order, index as i128 * order, entity));
        }
        keyed.sort_by_key(|k| (k.0, k.1));
        Ok(keyed.into_iter().map(|k| k.2).collect())
    }
}
