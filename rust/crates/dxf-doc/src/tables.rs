//! TABLES section mirroring `src/ezdxf/sections/tables.py` and `table.py`:
//! the nine tables, their heads and entries, stored in an [`EntityDb`].

use crate::entitydb::{ns_err, parse_hex_py, EntityDb, Extra, Id, Kind, OrdMap, Record, Res};
use crate::pyval::{py_float, py_int, PyErr, PyVal};
use crate::tabledefs::{defs, export_layout, index_of, ORDER};
use dxf_codec::pynum::py_float_repr;
use dxf_codec::tag::{DxfTag, TagValue};
use dxf_codec::text::{items_from_json, write_items, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_entity::entity::Entity;
use dxf_entity::ns::Namespace;
use dxf_entity::pipeline::{export_attribs, fast_load, is_r12};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const LAYER: usize = 0;
pub const LTYPE: usize = 1;
pub const DIMSTYLE: usize = 3;
pub const STYLE: usize = 4;
pub const APPID: usize = 2;
pub const VPORT: usize = 7;
pub const BLOCK_RECORD: usize = 8;

const DXF12: &str = "AC1009";
const DXF2000: &str = "AC1015";
const XDICT_MARKER: &str = "{ACAD_XDICTIONARY";
const DIMSTYLE_HANDLE_ATTRIBS: [&str; 8] =
    ["dimtxsty", "dimblk", "dimblk1", "dimblk2", "dimldrblk", "dimltype", "dimltex1", "dimltex2"];
/// Section export order of the tables (indices into `ORDER`).
const EXPORT_ORDER: [usize; 8] = [VPORT, LTYPE, LAYER, STYLE, 6, 5, 2, DIMSTYLE];

pub fn dxf_type_error() -> PyErr {
    PyErr::Named("DXFTypeError")
}

fn table_entry_error() -> PyErr {
    PyErr::Named("DXFTableEntryError")
}

/// Maps the error strings of `dxf-entity` to the Python exception names.
pub fn py_err(name: &str) -> PyErr {
    match name {
        "DXFValueError" => PyErr::DxfValueError,
        "DXFAttributeError" => PyErr::DxfAttributeError,
        "DXFKeyError" => PyErr::DxfKeyError,
        "DXFStructureError" => PyErr::DxfStructureError,
        "ValueError" => PyErr::ValueError,
        "TypeError" => PyErr::TypeError,
        "AttributeError" => PyErr::AttributeError,
        "KeyError" => PyErr::KeyError,
        "IndexError" => PyErr::IndexError,
        "AssertionError" => PyErr::AssertionError,
        "DXFTableEntryError" => table_entry_error(),
        "DXFTypeError" => dxf_type_error(),
        "DXFInternalEzdxfError" => PyErr::Named("DXFInternalEzdxfError"),
        "NotImplementedError" => PyErr::Named("NotImplementedError"),
        "ZeroDivisionError" => PyErr::Named("ZeroDivisionError"),
        "NonUniformScalingError" => PyErr::Named("NonUniformScalingError"),
        "InsertTransformationError" => PyErr::Named("InsertTransformationError"),
        "MissingMLeaderVirtualEntitiesHook" => PyErr::Named("MissingMLeaderVirtualEntitiesHook"),
        _ => PyErr::Unsupported,
    }
}

pub fn to_json(v: &PyVal) -> Res<Value> {
    Ok(match v {
        PyVal::None => Value::Null,
        PyVal::Bool(b) => Value::Bool(*b),
        PyVal::Int(i) => json!(i),
        PyVal::Float(x) => serde_json::Number::from_f64(*x).map(Value::Number).ok_or(PyErr::Unsupported)?,
        PyVal::Str(s) => Value::String(s.clone()),
        PyVal::List(items) | PyVal::Tuple(items) => {
            Value::Array(items.iter().map(to_json).collect::<Res<Vec<_>>>()?)
        }
        PyVal::Bytes(_) => return Err(PyErr::Unsupported),
    })
}

pub(crate) fn key_of_py(name: &PyVal) -> Res<String> {
    match name {
        PyVal::Str(s) => Ok(s.to_lowercase()),
        _ => Err(dxf_type_error()),
    }
}

fn key_of_value(v: &Value) -> Res<String> {
    match v {
        Value::String(s) => Ok(s.to_lowercase()),
        Value::Null => Err(dxf_type_error()),
        _ => Err(PyErr::Unsupported),
    }
}

pub fn put(attribs: &mut Vec<(String, PyVal)>, key: &str, value: PyVal) {
    match attribs.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => attribs.push((key.to_string(), value)),
    }
}

fn pop(attribs: &mut Vec<(String, PyVal)>, key: &str) -> Option<PyVal> {
    let pos = attribs.iter().position(|(k, _)| k == key)?;
    Some(attribs.remove(pos).1)
}

pub(crate) fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

pub(crate) fn item_text(item: &CompiledItem) -> Res<String> {
    match item {
        CompiledItem::Tag(t) => Ok(match &t.value {
            TagValue::Str(s) => s.clone(),
            TagValue::Int(i) => i.to_string(),
            TagValue::Float(x) => py_float_repr(*x),
        }),
        _ => Err(PyErr::Unsupported),
    }
}

pub(crate) fn first_tag_type(tags: &XTags) -> Res<String> {
    let item = tags.subclasses.first().and_then(|s| s.first()).ok_or(PyErr::IndexError)?;
    item_text(item)
}

/// `{ACAD_XDICTIONARY` group validation; the handle stays unresolved.
pub(crate) fn extract_xdict(tags: &XTags) -> Res<Option<String>> {
    let mut found = None;
    for group in &tags.appdata {
        let is_xdict = matches!(group.first(), Some(CompiledItem::Tag(t))
            if matches!(&t.value, TagValue::Str(s) if s == XDICT_MARKER));
        if !is_xdict {
            continue;
        }
        if group.len() != 3 || code_of(&group[1]) != 360 {
            return Err(PyErr::DxfStructureError);
        }
        found = Some(item_text(&group[1])?);
    }
    Ok(found)
}

pub(crate) fn finish_appdata(entity: &mut Entity) {
    let groups = std::mem::take(&mut entity.appdata);
    for (appid, group) in groups {
        if appid == XDICT_MARKER {
            continue;
        }
        match entity.appdata.iter_mut().find(|(k, _)| *k == appid) {
            Some(slot) => slot.1 = group,
            None => entity.appdata.push((appid, group)),
        }
    }
}

/// Exports the named attributes like `export_dxf_attribs`.
pub(crate) fn write_names(ns: &Namespace, names: &[String], version: &str, out: &mut String) -> Res<()> {
    let triples = export_attribs(&ns.schema_clone(), &ns.values_clone(), names, version, false)
        .map_err(|e| py_err(&e))?;
    for triple in triples {
        let code = triple[1].as_i64().ok_or(PyErr::Unsupported)? as i32;
        let text = match dxf_codec::tag::cast_tag_value(code, &triple[2]) {
            Ok(cast) => cast.as_dxf_string(),
            Err(_) => value_text(&triple[2])?,
        };
        if text.contains('\n') {
            return Err(PyErr::AssertionError);
        }
        line(out, code, &text);
    }
    Ok(())
}

/// Reactor handles sorted by their integer value (invalid hex raises).
pub fn sorted_reactors(entity: &Entity) -> Res<Vec<String>> {
    let mut keyed = Vec::new();
    for handle in &entity.reactors {
        keyed.push((parse_hex_py(handle).ok_or(PyErr::ValueError)?, handle.clone()));
    }
    keyed.sort();
    Ok(keyed.into_iter().map(|(_, h)| h).collect())
}

/// `factory.load` for TABLES section entities.
pub fn load_record(version: &str, tags: &XTags) -> Res<Record> {
    let dxftype = first_tag_type(tags)?;
    let xdict = extract_xdict(tags)?;
    let d = defs();
    let empty = HashMap::new();
    let mut pattern = None;
    let (kind, mut entity) = if dxftype == "TABLE" {
        let mut entity = Entity::load("TABLE", d.head_schema.clone(), &empty, tags);
        let name = tags
            .subclasses
            .first()
            .and_then(|base| {
                base.iter().find_map(|item| match item {
                    CompiledItem::Tag(t) if t.code == 2 => Some(t.value.to_json()),
                    _ => None,
                })
            })
            .ok_or(PyErr::DxfValueError)?;
        entity.ns.set("name", name).map_err(ns_err)?;
        entity.ns.unprotected_set("count", json!(0));
        (Kind::Head, entity)
    } else if let Some(idx) = index_of(&dxftype) {
        let def = &d.tables[idx];
        let entity = if def.fast {
            let mut entity = Entity::load(&dxftype, def.schema.clone(), &empty, tags);
            let r12 = is_r12(tags.subclasses.len(), Some(version));
            let loaded = fast_load(&def.mapping, &tags.subclasses, 2, r12).map_err(|e| py_err(&e))?;
            for key in &loaded.order {
                if key == "handle" || key == "owner" {
                    continue;
                }
                if let Some(value) = loaded.values.get(key) {
                    entity.ns.unprotected_set(key, value.clone());
                }
            }
            if idx == LTYPE {
                pattern = Some(items_from_json(&Value::Array(loaded.unprocessed))?);
            }
            entity
        } else {
            Entity::load(&dxftype, def.schema.clone(), &def.mapping, tags)
        };
        (Kind::Entry, entity)
    } else {
        (Kind::Foreign, Entity::load(&dxftype, d.foreign_schema.clone(), &empty, tags))
    };
    finish_appdata(&mut entity);
    let base = if kind == Kind::Foreign { tags.subclasses[0].clone() } else { Vec::new() };
    Ok(Record { kind, entity, pattern, xdict, base, extra: Default::default() })
}

#[derive(Debug, Clone)]
pub struct Table {
    pub def: usize,
    pub loaded: bool,
    pub head: Option<Id>,
    pub entries: OrdMap<Vec<Id>>,
    pub shx: OrdMap<Id>,
}

#[derive(Debug, Clone)]
pub struct TablesSection {
    pub version: String,
    pub db: EntityDb,
    pub tables: Vec<Table>,
    /// Material and plot style handles of `Layer.set_required_attributes`.
    pub layer_defaults: Option<(String, String)>,
}

pub(crate) fn line(out: &mut String, code: i32, value: &str) {
    out.push_str(&format!("{code:>3}\n{value}\n"));
}

pub(crate) fn value_text(v: &Value) -> Res<String> {
    Ok(match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".to_string(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).to_string(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => py_float_repr(n.as_f64().ok_or(PyErr::Unsupported)?),
        },
        _ => return Err(PyErr::Unsupported),
    })
}

pub(crate) fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

impl TablesSection {
    pub fn new(version: &str, db: EntityDb, ids: Option<Vec<Id>>) -> Res<Self> {
        let tables = (0..ORDER.len())
            .map(|def| Table { def, loaded: false, head: None, entries: OrdMap::default(), shx: OrdMap::default() })
            .collect();
        let mut section = Self { version: version.to_string(), db, tables, layer_defaults: None };
        if let Some(ids) = ids {
            section.load(&ids)?;
        }
        section.reset_not_loaded()?;
        Ok(section)
    }

    fn load(&mut self, ids: &[Id]) -> Res<()> {
        let first = *ids.first().ok_or(PyErr::IndexError)?;
        let head = &self.db.records[first];
        if head.entity.dxftype != "SECTION" {
            return Err(PyErr::DxfStructureError);
        }
        let second = head.base.get(1).ok_or(PyErr::IndexError)?;
        let is_tables = matches!(second, CompiledItem::Tag(t) if t.code == 2
            && matches!(&t.value, TagValue::Str(s) if s == "TABLES"));
        if !is_tables {
            return Err(PyErr::DxfStructureError);
        }
        let mut records: Vec<Id> = Vec::new();
        let mut table_name: Option<String> = None;
        for &id in &ids[1..] {
            match self.db.records[id].entity.dxftype.as_str() {
                "TABLE" => {
                    if !records.is_empty() {
                        self.load_table(table_name.as_deref(), &records)?;
                    }
                    table_name = match self.db.alive(id)?.entity.ns.attr("name").map_err(ns_err)? {
                        Value::String(s) => Some(s),
                        _ => None,
                    };
                    records = vec![id];
                }
                "ENDTAB" => {
                    self.load_table(table_name.as_deref(), &records)?;
                    records.clear();
                }
                _ => records.push(id),
            }
        }
        if !records.is_empty() {
            self.load_table(table_name.as_deref(), &records)?;
        }
        Ok(())
    }

    fn load_table(&mut self, name: Option<&str>, records: &[Id]) -> Res<()> {
        let idx = name.and_then(index_of).ok_or(PyErr::KeyError)?;
        self.tables[idx].loaded = true;
        let first = *records.first().ok_or(PyErr::StopIteration)?;
        if self.db.records[first].kind != Kind::Head {
            return Err(PyErr::DxfStructureError);
        }
        self.tables[idx].head = Some(first);
        for &id in &records[1..] {
            if self.db.records[id].entity.dxftype == defs().tables[idx].dxftype {
                self.append(idx, id)?;
            }
        }
        Ok(())
    }

    fn new_head(&mut self, name: &str, handle: String) -> Res<Id> {
        let mut ns = Namespace::new(defs().head_schema.clone());
        ns.set("handle", json!(handle)).map_err(ns_err)?;
        ns.set("owner", json!("0")).map_err(ns_err)?;
        ns.set("name", json!(name)).map_err(ns_err)?;
        let entity = Entity {
            dxftype: "TABLE".to_string(),
            ns,
            appdata: Vec::new(),
            xdata: Vec::new(),
            reactors: HashSet::new(),
            alive: true,
        };
        Ok(self.db.push(Record { kind: Kind::Head, entity, pattern: None, xdict: None, base: Vec::new(), extra: Default::default() }))
    }

    fn reset_not_loaded(&mut self) -> Res<()> {
        for idx in 0..self.tables.len() {
            if self.tables[idx].loaded {
                continue;
            }
            let handle = self.db.next_handle();
            let head = self.new_head(ORDER[idx], handle)?;
            let table = &mut self.tables[idx];
            table.loaded = true;
            table.head = Some(head);
            table.entries.clear();
            self.db.add(head)?;
        }
        Ok(())
    }

    fn head_id(&self, idx: usize) -> Id {
        self.tables[idx].head.expect("table head")
    }

    fn ns_value(&self, id: Id, key: &str) -> Res<Value> {
        self.db.alive(id)?.entity.ns.attr(key).map_err(ns_err)
    }

    fn head_handle(&self, idx: usize) -> Res<Value> {
        self.ns_value(self.head_id(idx), "handle")
    }

    pub fn append(&mut self, idx: usize, id: Id) -> Res<()> {
        if idx == STYLE && self.ns_value(id, "name")? == json!("") {
            let shape_file = match self.ns_value(id, "flags")? {
                Value::Null => return Err(PyErr::TypeError),
                Value::Number(n) => n.as_i64().is_some_and(|f| f & 1 != 0),
                Value::Bool(b) => b,
                _ => return Err(PyErr::Unsupported),
            };
            if shape_file {
                let key = key_of_value(&self.ns_value(id, "font")?)?;
                self.tables[idx].shx.insert(key, id);
                return Ok(());
            }
        }
        let key = key_of_value(&self.ns_value(id, "name")?)?;
        let table = &mut self.tables[idx];
        if idx == VPORT {
            match table.entries.get_mut(&key) {
                Some(group) => group.push(id),
                None => table.entries.insert(key, vec![id]),
            }
        } else {
            table.entries.insert(key, vec![id]);
        }
        Ok(())
    }

    pub fn len(&self, idx: usize) -> usize {
        let table = &self.tables[idx];
        if idx == VPORT {
            table.entries.iter().map(|(_, ids)| ids.len()).sum()
        } else {
            table.entries.len()
        }
    }

    /// `Table.__iter__`: alive entries (VPORT flattens without filtering).
    pub fn iter_entries(&self, idx: usize) -> Vec<Id> {
        let table = &self.tables[idx];
        table
            .entries
            .iter()
            .flat_map(|(_, ids)| ids.iter().copied())
            .filter(|&id| idx == VPORT || self.db.records[id].entity.alive)
            .collect()
    }

    pub fn has(&self, idx: usize, name: &PyVal) -> Res<bool> {
        Ok(self.tables[idx].entries.contains(&key_of_py(name)?))
    }

    pub fn get(&self, idx: usize, name: &PyVal) -> Res<Vec<Id>> {
        match self.tables[idx].entries.get(&key_of_py(name)?) {
            Some(ids) if !ids.is_empty() => Ok(ids.clone()),
            _ => Err(table_entry_error()),
        }
    }

    pub fn handle_of(&self, idx: usize, name: &PyVal) -> Res<PyVal> {
        let Some(ids) = self.tables[idx].entries.get(&key_of_py(name)?) else {
            return Ok(PyVal::Str(String::new()));
        };
        if idx == VPORT {
            return Err(PyErr::AttributeError);
        }
        Ok(match self.ns_value(ids[0], "handle")? {
            Value::String(s) => PyVal::Str(s),
            _ => PyVal::None,
        })
    }

    pub fn by_handle(&self, idx: usize, handle: &PyVal) -> Res<Option<Id>> {
        match handle {
            PyVal::Str(h) => Ok(self
                .db
                .get(h)
                .filter(|&id| self.db.records[id].entity.dxftype == defs().tables[idx].dxftype)),
            PyVal::List(_) => Err(PyErr::TypeError),
            _ => Ok(None),
        }
    }

    fn new_entry(&mut self, idx: usize, mut attribs: Vec<(String, PyVal)>) -> Res<Id> {
        let def = &defs().tables[idx];
        let mut pattern = None;
        let mut length = None;
        if idx == LTYPE {
            pattern = Some(pop(&mut attribs, "pattern").unwrap_or(PyVal::List(vec![PyVal::Float(0.0)])));
            length = pop(&mut attribs, "length");
        }
        let mut ns = Namespace::new(def.schema.clone());
        for (key, value) in &def.default_attribs {
            ns.set(key, value.clone()).map_err(ns_err)?;
        }
        for (key, value) in &attribs {
            let value = to_json(value)?;
            // Python validates None as well; `Namespace::set` skips Null.
            if value.is_null() {
                let validator = ns.schema_clone().get(key).and_then(|d| d.validator);
                match validator.map(|v| v.check(&value)) {
                    Some(Err(())) => return Err(PyErr::TypeError),
                    Some(Ok(false)) => return Err(PyErr::Unsupported),
                    _ => {}
                }
            }
            ns.set(key, value).map_err(ns_err)?;
        }
        let entity = Entity {
            dxftype: def.dxftype.clone(),
            ns,
            appdata: Vec::new(),
            xdata: Vec::new(),
            reactors: HashSet::new(),
            alive: true,
        };
        let record = Record {
            kind: Kind::Entry,
            entity,
            pattern: if idx == LTYPE { Some(Vec::new()) } else { None },
            xdict: None,
            base: Vec::new(),
            extra: Default::default(),
        };
        let id = self.db.push(record);
        self.db.add(id)?;
        self.append(idx, id)?;
        if idx == LAYER {
            self.set_required_layer_attributes(id)?;
        }
        if let Some(pattern) = pattern {
            self.setup_pattern(id, &pattern, length.as_ref())?;
        }
        Ok(id)
    }

    /// `DimStyle.post_load_hook`: handles of blocks, text style and linetypes
    /// become names.
    pub fn dimstyle_post_load(&mut self) -> Res<()> {
        const ARROWS: [&str; 4] = ["dimblk", "dimblk1", "dimblk2", "dimldrblk"];
        const LINETYPES: [&str; 3] = ["dimltype", "dimltex1", "dimltex2"];
        let handle_name = |db: &EntityDb, handle: Option<String>| -> Option<Res<String>> {
            let handle = handle.filter(|h| h != "0")?;
            let id = db.get(&handle)?;
            let ns = &db.records[id].entity.ns;
            Some(match ns.attr("name") {
                Ok(Value::String(s)) => Ok(s),
                _ => Err(PyErr::AttributeError),
            })
        };
        let handle_of = |db: &EntityDb, id: Id, key: &str| -> Option<String> {
            match db.records[id].entity.ns.get(key, Value::Null) {
                Ok(Value::String(s)) => Some(s),
                _ => None,
            }
        };
        for id in self.iter_entries(DIMSTYLE) {
            for key in ARROWS {
                if self.db.records[id].entity.ns.hasattr(key) {
                    continue;
                }
                let handle = handle_of(&self.db, id, &format!("{key}_handle"));
                let name = handle_name(&self.db, handle).unwrap_or(Ok(String::new())).unwrap_or_default();
                self.db.set_ns(id, key, json!(name))?;
            }
            let handle = handle_of(&self.db, id, "dimtxsty_handle");
            if let Some(Ok(name)) = handle_name(&self.db, handle) {
                self.db.set_ns(id, "dimtxsty", json!(name))?;
            }
            for key in LINETYPES {
                let handle = handle_of(&self.db, id, &format!("{key}_handle"));
                if let Some(Ok(name)) = handle_name(&self.db, handle) {
                    self.db.set_ns(id, key, json!(name))?;
                }
            }
            for key in DIMSTYLE_HANDLE_ATTRIBS {
                self.db.records[id].entity.ns.discard(&format!("{key}_handle"));
            }
        }
        Ok(())
    }

    /// `Layer.set_required_attributes`.
    pub fn set_required_layer_attributes(&mut self, id: Id) -> Res<()> {
        let (material, plotstyle) = self.layer_defaults.clone().unwrap_or(("AA".into(), "BB".into()));
        for (key, value) in [("material_handle", material), ("plotstyle_handle", plotstyle)] {
            if !self.db.alive(id)?.entity.ns.hasattr(key) {
                self.db.set_ns(id, key, json!(value))?;
            }
        }
        Ok(())
    }

    fn setup_pattern(&mut self, id: Id, pattern: &PyVal, length: Option<&PyVal>) -> Res<()> {
        let items = match pattern {
            PyVal::Str(definition) => {
                let length = match length {
                    Some(v) => py_float(v)?,
                    None => 0.0,
                };
                let tags = crate::table_entries::complex_pattern(Some(&mut *self), definition, length)?;
                self.db.alive_mut(id)?.pattern = Some(tags);
                return Ok(());
            }
            PyVal::Bytes(_) => return Err(PyErr::Unsupported),
            PyVal::List(items) | PyVal::Tuple(items) => items,
            _ => return Err(PyErr::TypeError),
        };
        let first = py_float(items.first().ok_or(PyErr::IndexError)?)?;
        let tag = |code: i32, value: TagValue| CompiledItem::Tag(DxfTag::new(code, value));
        let mut tags = vec![
            tag(72, TagValue::Int(65)),
            tag(73, TagValue::Int(items.len() as i64 - 1)),
            tag(40, TagValue::Float(first)),
        ];
        for element in &items[1..] {
            tags.push(tag(49, TagValue::Float(py_float(element)?)));
            tags.push(tag(74, TagValue::Int(0)));
        }
        self.db.alive_mut(id)?.pattern = Some(tags);
        Ok(())
    }

    /// `Table.new` (VPORT: no duplicate check and no owner).
    pub fn new_op(&mut self, idx: usize, name: &PyVal, mut attribs: Vec<(String, PyVal)>) -> Res<Id> {
        if idx == VPORT {
            put(&mut attribs, "name", name.clone());
            return self.new_entry(idx, attribs);
        }
        if self.has(idx, name)? {
            return Err(table_entry_error());
        }
        put(&mut attribs, "name", name.clone());
        let owner = match self.head_handle(idx)? {
            Value::String(s) => PyVal::Str(s),
            _ => PyVal::None,
        };
        put(&mut attribs, "owner", owner);
        self.new_entry(idx, attribs)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_layer(
        &mut self,
        name: &PyVal,
        color: Option<PyVal>,
        linetype: Option<PyVal>,
        lineweight: Option<PyVal>,
        plot: Option<PyVal>,
        true_color: Option<PyVal>,
        mut attribs: Vec<(String, PyVal)>,
    ) -> Res<Id> {
        let color = color.unwrap_or(PyVal::Int(256));
        let aci = match &color {
            PyVal::Int(i) => *i,
            PyVal::Bool(b) => *b as i64,
            PyVal::Float(_) => return Err(PyErr::Unsupported),
            _ => return Err(PyErr::TypeError),
        };
        if !(0..=257).contains(&aci) {
            return Err(PyErr::DxfValueError);
        }
        put(&mut attribs, "color", color);
        put(&mut attribs, "linetype", linetype.unwrap_or(PyVal::Str("Continuous".to_string())));
        let lineweight = lineweight.unwrap_or(PyVal::Int(-1));
        let PyVal::Int(weight) = &lineweight else {
            return Err(PyErr::Unsupported);
        };
        if !dxf_codec::validate::is_valid_lineweight(&json!(weight)) {
            return Err(PyErr::DxfValueError);
        }
        put(&mut attribs, "lineweight", lineweight);
        if let Some(true_color) = true_color.filter(|v| !v.is_none()) {
            put(&mut attribs, "true_color", PyVal::Int(py_int(&true_color)?));
        }
        let plot = plot.unwrap_or(PyVal::Bool(true));
        put(&mut attribs, "plot", PyVal::Int(py_int(&plot)?));
        self.new_op(LAYER, name, attribs)
    }

    pub fn add_ltype(
        &mut self,
        name: &PyVal,
        pattern: PyVal,
        description: Option<PyVal>,
        attribs: Vec<(String, PyVal)>,
    ) -> Res<Id> {
        self.add_ltype_len(name, pattern, description, 0.0, attribs)
    }

    pub fn add_ltype_len(
        &mut self,
        name: &PyVal,
        pattern: PyVal,
        description: Option<PyVal>,
        length: f64,
        mut attribs: Vec<(String, PyVal)>,
    ) -> Res<Id> {
        put(&mut attribs, "name", name.clone());
        put(&mut attribs, "description", PyVal::Str(description.unwrap_or(PyVal::Str(String::new())).py_str()));
        put(&mut attribs, "pattern", pattern);
        put(&mut attribs, "length", PyVal::Float(length));
        self.new_entry(LTYPE, attribs)
    }

    pub fn add_style(&mut self, name: &PyVal, font: &PyVal, mut attribs: Vec<(String, PyVal)>) -> Res<Id> {
        put(&mut attribs, "name", name.clone());
        put(&mut attribs, "font", PyVal::Str(font.py_str()));
        put(&mut attribs, "last_height", PyVal::Float(2.5));
        self.new_entry(STYLE, attribs)
    }

    pub fn add_generic(&mut self, idx: usize, name: &PyVal, mut attribs: Vec<(String, PyVal)>) -> Res<Id> {
        put(&mut attribs, "name", name.clone());
        self.new_entry(idx, attribs)
    }

    pub fn find_shx(&self, file: &PyVal) -> Res<Option<Id>> {
        Ok(self.tables[STYLE].shx.get(&key_of_py(file)?).copied())
    }

    pub fn add_shx(&mut self, file: &PyVal, mut attribs: Vec<(String, PyVal)>) -> Res<Id> {
        if self.find_shx(file)?.is_some() {
            return Err(table_entry_error());
        }
        put(&mut attribs, "name", PyVal::Str(String::new()));
        put(&mut attribs, "flags", PyVal::Int(1));
        put(&mut attribs, "font", file.clone());
        put(&mut attribs, "last_height", PyVal::Float(2.5));
        self.new_entry(STYLE, attribs)
    }

    pub fn get_shx(&mut self, file: &PyVal) -> Res<Id> {
        match self.find_shx(file)? {
            Some(id) => Ok(id),
            None => self.add_shx(file, Vec::new()),
        }
    }

    pub fn discard_shx(&mut self, file: &PyVal) -> Res<()> {
        let key = key_of_py(file)?;
        self.tables[STYLE].shx.remove(&key);
        Ok(())
    }

    pub fn remove(&mut self, idx: usize, name: &PyVal) -> Res<()> {
        let key = key_of_py(name)?;
        let ids = self.get(idx, name)?;
        if idx == VPORT {
            for id in ids {
                self.db.delete_entity(id)?;
            }
        } else {
            self.db.delete_entity(ids[0])?;
        }
        self.tables[idx].entries.remove(&key).ok_or(PyErr::KeyError)?;
        Ok(())
    }

    pub fn discard(&mut self, idx: usize, name: &PyVal) -> Res<()> {
        let key = key_of_py(name)?;
        self.tables[idx].entries.remove(&key).ok_or(PyErr::KeyError)?;
        Ok(())
    }

    /// `Layer.rename`: renames the layer and the layer references of all
    /// entities of the database (VIEWPORT frozen layer names included).
    pub fn rename_layer(&mut self, id: Id, name: &PyVal) -> Res<()> {
        let PyVal::Str(new_name) = name else { return Err(PyErr::TypeError) };
        if !dxf_codec::validate::is_valid_layer_name(&json!(new_name)).map_err(|_| PyErr::TypeError)? {
            return Err(PyErr::ValueError);
        }
        let old = match self.ns_value(id, "name")? {
            Value::String(s) => s,
            _ => return Err(PyErr::TypeError),
        };
        if matches!(old.to_lowercase().as_str(), "0" | "defpoints") {
            return Err(PyErr::ValueError);
        }
        if self.has(LAYER, name)? {
            return Err(PyErr::ValueError);
        }
        self.db.set_ns(id, "name", json!(new_name))?;
        self.discard(LAYER, &PyVal::Str(old.clone()))?;
        self.append(LAYER, id)?;
        let old_key = old.to_lowercase();
        for rid in 0..self.db.records.len() {
            let record = &mut self.db.records[rid];
            if !record.entity.alive {
                continue;
            }
            if record.entity.ns.hasattr("layer") {
                let layer = record.entity.ns.attr("layer").map_err(ns_err)?;
                if layer.as_str().is_some_and(|l| l.to_lowercase() == old_key) {
                    record.entity.ns.set("layer", json!(new_name)).map_err(ns_err)?;
                }
            }
            if record.entity.dxftype == "VIEWPORT" {
                for frozen in record.extra.frozen.iter_mut() {
                    if frozen.to_lowercase() == old_key {
                        *frozen = new_name.clone();
                    }
                }
            }
        }
        Ok(())
    }

    pub fn duplicate(&mut self, idx: usize, name: &PyVal, new_name: &PyVal) -> Res<Id> {
        if idx == VPORT {
            return Err(PyErr::Named("NotImplementedError"));
        }
        let entry = self.get(idx, name)?[0];
        let new_id = if self.db.map_len() == 0 {
            let copy = self.db.copy_record(entry)?;
            self.db.push(copy)
        } else {
            self.db.duplicate(entry)?
        };
        self.db.set_ns(new_id, "name", to_json(new_name)?)?;
        self.append(idx, new_id)?;
        Ok(new_id)
    }

    fn update_owner_handles(&mut self, idx: usize) -> Res<()> {
        let owner = self.head_handle(idx)?;
        let ids: Vec<Id> = self.tables[idx].entries.iter().flat_map(|(_, ids)| ids.iter().copied()).collect();
        for id in ids {
            if idx == VPORT || self.db.records[id].entity.alive {
                self.db.set_ns(id, "owner", owner.clone())?;
            }
        }
        if idx == STYLE {
            let shx: Vec<Id> = self.tables[idx].shx.iter().map(|(_, &id)| id).collect();
            for id in shx {
                self.db.set_ns(id, "owner", owner.clone())?;
            }
        }
        Ok(())
    }

    /// `Table._fix_table_head` + `_fix_entry_handles`: returns whether the head
    /// handle was replaced and the entries that got a new handle.
    pub fn audit_table(&mut self, idx: usize) -> Res<(bool, Vec<Id>)> {
        let head = self.head_id(idx);
        self.db.set_ns(head, "owner", json!("0"))?;
        let handle = self.db.handle_of(head)?;
        let head_fixed = match handle {
            None => true,
            Some(h) => h == "0" || self.db.get(&h) != Some(head),
        };
        if head_fixed {
            let new = self.db.next_handle();
            self.db.set_ns(head, "handle", json!(new))?;
            self.db.add(head)?;
        }
        self.update_owner_handles(idx)?;
        let mut fixed = Vec::new();
        for entry in self.iter_entries(idx) {
            let handle = self.db.handle_of(entry)?;
            if handle.as_deref().and_then(|h| self.db.get(h)) != Some(entry) {
                let new = self.db.next_handle();
                self.db.set_ns(entry, "handle", json!(new))?;
                self.db.add(entry)?;
                fixed.push(entry);
            }
        }
        Ok((head_fixed, fixed))
    }

    fn set_handle(&mut self, idx: usize, handle: String) -> Res<()> {
        if self.head_handle(idx)?.is_null() {
            self.db.set_ns(self.head_id(idx), "handle", json!(handle))?;
            self.update_owner_handles(idx)?;
        }
        Ok(())
    }

    pub fn create_table_handles(&mut self) -> Res<()> {
        for idx in 0..self.tables.len() {
            let handle = self.db.next_handle();
            self.set_handle(idx, handle)?;
        }
        Ok(())
    }

    fn export_head(&self, idx: usize, version: &str, out: &mut String) -> Res<()> {
        let id = self.head_id(idx);
        let record = self.db.alive(id)?;
        let ns = &record.entity.ns;
        let handle = ns.attr("handle").map_err(ns_err)?;
        if !is_truthy(&handle) {
            return Err(PyErr::AssertionError);
        }
        let name = ns.attr("name").map_err(ns_err)?;
        line(out, 0, "TABLE");
        line(out, 2, &value_text(&name)?);
        let count = value_text(&ns.attr("count").map_err(ns_err)?)?;
        if version >= DXF2000 {
            line(out, 5, &value_text(&handle)?);
            self.db.write_xdict(id, out)?;
            line(out, 330, &value_text(&ns.attr("owner").map_err(ns_err)?)?);
            line(out, 100, "AcDbSymbolTable");
            line(out, 70, &count);
            if name == json!("DIMSTYLE") {
                line(out, 100, "AcDbDimStyleTable");
            }
        } else {
            line(out, 70, &count);
        }
        Ok(())
    }

    fn export_entry(&self, idx: usize, id: Id, version: &str, out: &mut String) -> Res<()> {
        let record = &self.db.records[id];
        let def = &defs().tables[idx];
        if !record.entity.alive {
            return Err(PyErr::AttributeError);
        }
        if idx == LTYPE {
            let pattern = record.pattern.as_deref().unwrap_or(&[]);
            if pattern.is_empty() || (version == DXF12 && pattern.iter().any(|t| code_of(t) == 340)) {
                return Ok(());
            }
        }
        let layout = export_layout(def, version).ok_or(PyErr::Named("DXFInternalEzdxfError"))?;
        let entity = &record.entity;
        let ns = &entity.ns;
        line(out, 0, &def.dxftype);
        let handle = ns.get("handle", Value::Null).map_err(ns_err)?;
        if self.db.write_handles || version >= DXF2000 {
            line(out, def.handle_code, &value_text(&handle)?);
        }
        if version >= DXF2000 {
            for (_, group) in &entity.appdata {
                out.push_str(&write_items(group));
            }
            self.db.write_xdict(id, out)?;
            if !entity.reactors.is_empty() {
                let handles = sorted_reactors(entity)?;
                line(out, 102, "{ACAD_REACTORS");
                for handle in handles {
                    line(out, 330, &handle);
                }
                line(out, 102, "}");
            }
            line(out, 330, &value_text(&ns.get("owner", json!("0")).map_err(ns_err)?)?);
        }
        for marker in &layout.markers {
            line(out, 100, marker);
        }
        write_names(ns, &layout.names, version, out)?;
        if idx == LTYPE {
            let pattern = record.pattern.as_deref().unwrap_or(&[]);
            if version == DXF12 {
                let tags49: Vec<CompiledItem> = pattern.iter().filter(|t| code_of(t) == 49).cloned().collect();
                line(out, 72, "65");
                line(out, 73, &tags49.len().to_string());
                let first = pattern.iter().find(|t| code_of(t) == 40).ok_or(PyErr::DxfValueError)?;
                out.push_str(&first.dxfstr());
                out.push_str(&write_items(&tags49));
            } else {
                out.push_str(&write_items(pattern));
            }
        }
        for (_, group) in &entity.xdata {
            out.push_str(&write_items(group));
        }
        Ok(())
    }

    /// `DimStyle.set_handles`; acad arrow blocks are not created.
    fn dimstyle_set_handles(&mut self, id: Id) -> Res<()> {
        let name_of = |db: &EntityDb, key: &str| -> Option<String> {
            match db.records[id].entity.ns.get(key, Value::Null) {
                Ok(Value::String(s)) if !s.is_empty() => Some(s),
                _ => None,
            }
        };
        if let Some(style) = name_of(&self.db, "dimtxsty") {
            let found = self.get(STYLE, &PyVal::Str(style)).map_err(|_| PyErr::AttributeError)?[0];
            let handle = self.ns_value(found, "handle")?;
            self.db.set_ns(id, "dimtxsty_handle", handle)?;
        }
        for (key, table) in [
            ("dimblk", BLOCK_RECORD),
            ("dimblk1", BLOCK_RECORD),
            ("dimblk2", BLOCK_RECORD),
            ("dimldrblk", BLOCK_RECORD),
            ("dimltype", LTYPE),
            ("dimltex1", LTYPE),
            ("dimltex2", LTYPE),
        ] {
            let Some(name) = name_of(&self.db, key) else { continue };
            let found = match self.get(table, &PyVal::Str(name)) {
                Ok(ids) => ids[0],
                Err(_) if table == BLOCK_RECORD => return Err(PyErr::Unsupported),
                Err(_) => return Err(PyErr::AttributeError),
            };
            let handle = self.ns_value(found, "handle")?;
            self.db.set_ns(id, &format!("{key}_handle"), handle)?;
        }
        Ok(())
    }

    pub fn export_table(&mut self, idx: usize, version: &str) -> Res<String> {
        if idx == DIMSTYLE && version > DXF12 {
            for id in self.iter_entries(DIMSTYLE) {
                self.dimstyle_set_handles(id)?;
            }
        }
        self.update_owner_handles(idx)?;
        let head = self.head_id(idx);
        self.db.set_ns(head, "owner", json!("0"))?;
        let count = self.len(idx) as i64;
        self.db.set_ns(head, "count", json!(count))?;
        let mut out = String::new();
        self.export_head(idx, version, &mut out)?;
        let ids: Vec<Id> = self.tables[idx].entries.iter().flat_map(|(_, ids)| ids.iter().copied()).collect();
        for id in ids {
            self.export_entry(idx, id, version, &mut out)?;
        }
        if idx == STYLE {
            let shx: Vec<Id> = self.tables[idx].shx.iter().map(|(_, &id)| id).collect();
            for id in shx {
                self.export_entry(idx, id, version, &mut out)?;
            }
        }
        line(&mut out, 0, "ENDTAB");
        Ok(out)
    }

    pub fn export(&mut self, version: &str) -> Res<String> {
        let mut out = String::from("  0\nSECTION\n  2\nTABLES\n");
        for idx in EXPORT_ORDER {
            out.push_str(&self.export_table(idx, version)?);
        }
        if version > DXF12 {
            out.push_str(&self.export_table(BLOCK_RECORD, version)?);
        }
        line(&mut out, 0, "ENDSEC");
        Ok(out)
    }
}
