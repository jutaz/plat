//! BLOCKS section (`ezdxf.sections.blocks.BlocksSection`) on top of the
//! BLOCK_RECORD table. The section owns no entities: the `TablesSection`
//! (which owns the entity database) is passed to every operation.

use crate::entities::{create_db_entry, export_entity, Linker, ATTRIB_CONST, BLK_NON_CONSTANT_ATTRIBUTES};
use crate::entitydb::{ns_err, EntityDb, Id, Obj, Res};
use crate::pyval::{PyErr, PyVal};
use crate::tables::{dxf_type_error, line, put, to_json, value_text, TablesSection, BLOCK_RECORD, LAYER};
use std::collections::HashMap;
use dxf_codec::tag::TagValue;
use dxf_codec::text::CompiledItem;
use serde_json::{json, Value};

const MODEL_SPACE: &str = "*model_space";
const PAPER_SPACE: &str = "*paper_space";
const BLK_ANONYMOUS: i64 = 1;

fn table_entry_error() -> PyErr {
    PyErr::Named("DXFTableEntryError")
}

fn name_of(db: &EntityDb, id: Id) -> Res<String> {
    match db.alive(id)?.entity.ns.attr("name").map_err(ns_err)? {
        Value::String(s) => Ok(s),
        _ => Err(PyErr::AttributeError),
    }
}

fn is_any_paperspace(db: &EntityDb, id: Id) -> Res<bool> {
    Ok(name_of(db, id)?.to_lowercase().starts_with(PAPER_SPACE))
}

fn pyval_of(value: Value) -> Res<PyVal> {
    Ok(match value {
        Value::Null => PyVal::None,
        Value::String(s) => PyVal::Str(s),
        _ => return Err(PyErr::Unsupported),
    })
}

fn vec3(value: &PyVal) -> Res<Value> {
    let items = match value {
        PyVal::List(items) | PyVal::Tuple(items) => items,
        PyVal::Str(_) | PyVal::Bytes(_) => return Err(PyErr::Unsupported),
        _ => return Err(PyErr::TypeError),
    };
    if items.len() != 2 && items.len() != 3 {
        return Err(PyErr::TypeError);
    }
    let mut xyz = Vec::new();
    for item in items {
        xyz.push(match item {
            PyVal::Int(i) => *i as f64,
            PyVal::Float(x) => *x,
            PyVal::Bool(b) => f64::from(u8::from(*b)),
            _ => return Err(PyErr::TypeError),
        });
    }
    while xyz.len() < 3 {
        xyz.push(0.0);
    }
    Ok(json!(xyz))
}

/// `BlockRecord.set_block`.
fn set_block(db: &mut EntityDb, record: Id, block: Id, endblk: Id) -> Res<()> {
    let handle = db.alive(record)?.entity.ns.attr("handle").map_err(ns_err)?;
    let extra = &mut db.records[record].extra;
    extra.block = Some(block);
    extra.endblk = Some(endblk);
    db.set_ns(block, "owner", handle.clone())?;
    db.set_ns(endblk, "owner", handle)
}

/// `BlockRecord.add_entity`.
pub(crate) fn add_entity(db: &mut EntityDb, record: Id, entity: Id) -> Res<()> {
    let handle = db.alive(record)?.entity.ns.attr("handle").map_err(ns_err)?;
    // DXFTagStorage has no `set_owner`: the AttributeError is swallowed
    let tag_storage = matches!(db.alive(entity)?.extra.obj, Some(Obj::Storage { .. }));
    match if tag_storage { Ok(false) } else { is_any_paperspace(db, record) } {
        Ok(_) if tag_storage => {}
        Ok(paperspace) => db.set_owner(entity, handle, i64::from(paperspace))?,
        Err(PyErr::AttributeError) => {}
        Err(e) => return Err(e),
    }
    db.alive(entity)?;
    db.records[record].extra.space.push(entity);
    Ok(())
}

/// `BlocksSection.add`: creates the layout of `record`.
fn add_layout(tables: &mut TablesSection, record: Id) -> Res<()> {
    tables.db.records[record].extra.has_layout = true;
    let name = pyval_of(tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)?)?;
    if !tables.has(BLOCK_RECORD, &name)? {
        return Err(PyErr::AssertionError);
    }
    Ok(())
}

fn recover_block_name(db: &EntityDb, block: Id) -> Res<String> {
    let ns = &db.alive(block)?.entity.ns;
    let owner = match ns.get("owner", json!("")).map_err(ns_err)? {
        Value::String(s) => s,
        _ => return Ok(String::new()),
    };
    if owner.is_empty() {
        return Ok(String::new());
    }
    let Some(id) = db.get(&owner) else { return Ok(String::new()) };
    let record = &db.records[id].entity;
    if record.dxftype != "BLOCK_RECORD" {
        return Ok(String::new());
    }
    match record.ns.get("name", json!("")).map_err(ns_err)? {
        Value::String(s) => Ok(s),
        _ => Ok(String::new()),
    }
}

fn load_block_record(tables: &mut TablesSection, block: Id, endblk: Id, content: &[Id], name: &str) -> Res<Id> {
    let key = PyVal::Str(name.to_string());
    let record = match tables.get(BLOCK_RECORD, &key) {
        Ok(ids) => ids[0],
        Err(e) if e == table_entry_error() => {
            tables.new_op(BLOCK_RECORD, &key, vec![("scale".to_string(), PyVal::Int(0))])?
        }
        Err(e) if e == dxf_type_error() => return Err(PyErr::DxfStructureError),
        Err(e) => return Err(e),
    };
    set_block(&mut tables.db, record, block, endblk)?;
    for &entity in content {
        add_entity(&mut tables.db, record, entity)?;
    }
    Ok(record)
}

#[derive(Debug, Clone, Default)]
pub struct BlocksSection {
    counter: u64,
}

/// Lower-cased layer name -> handle text of the LAYER table.
pub(crate) fn layer_handles(tables: &TablesSection) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for id in tables.iter_entries(LAYER) {
        let ns = &tables.db.records[id].entity.ns;
        let (Ok(Value::String(name)), Ok(handle)) = (ns.attr("name"), ns.attr("handle")) else { continue };
        if let Ok(text) = value_text(&handle) {
            map.entry(name.to_lowercase()).or_insert(text);
        }
    }
    map
}

impl BlocksSection {
    pub fn new(tables: &mut TablesSection, ids: Option<Vec<Id>>) -> Res<Self> {
        if let Some(ids) = ids {
            Self::load(tables, &ids)?;
        }
        Self::reconstruct_orphaned_block_records(tables)?;
        Ok(Self { counter: 0 })
    }

    fn load(tables: &mut TablesSection, ids: &[Id]) -> Res<()> {
        let first = *ids.first().ok_or(PyErr::IndexError)?;
        let head = &tables.db.records[first];
        if head.entity.dxftype != "SECTION" {
            return Err(PyErr::DxfStructureError);
        }
        let second = head.base.get(1).ok_or(PyErr::IndexError)?;
        let is_blocks = matches!(second, CompiledItem::Tag(t) if t.code == 2
            && matches!(&t.value, TagValue::Str(s) if s == "BLOCKS"));
        if !is_blocks {
            return Err(PyErr::DxfStructureError);
        }
        let mut linker = Linker::default();
        let mut content: Vec<Id> = Vec::new();
        let mut block: Option<Id> = None;
        for &id in &ids[1..] {
            if linker.link(&mut tables.db, id)? {
                continue;
            }
            match tables.db.records[id].entity.dxftype.as_str() {
                "BLOCK" => {
                    block = Some(id);
                    content.clear();
                }
                "ENDBLK" => {
                    if let Some(current) = block {
                        let name = tables.db.alive(current)?.entity.ns.get("name", json!("")).map_err(ns_err)?;
                        let mut name = match name {
                            Value::String(s) => s,
                            _ => String::new(),
                        };
                        if name.is_empty() {
                            name = recover_block_name(&tables.db, current)?;
                            if !name.is_empty() {
                                tables.db.set_ns(current, "name", json!(name))?;
                            }
                        }
                        if !name.is_empty() {
                            let record = load_block_record(tables, current, id, &content, &name)?;
                            add_layout(tables, record)?;
                        }
                        block = None;
                    }
                    content.clear();
                }
                _ => content.push(id),
            }
        }
        Ok(())
    }

    fn reconstruct_orphaned_block_records(tables: &mut TablesSection) -> Res<()> {
        for record in tables.iter_entries(BLOCK_RECORD) {
            if tables.db.records[record].extra.block.is_some() {
                continue;
            }
            let name = tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)?;
            let attribs = vec![("name".to_string(), name), ("base_point".to_string(), json!([0.0, 0.0, 0.0]))];
            let block = create_db_entry(&mut tables.db, "BLOCK", attribs)?;
            let endblk = create_db_entry(&mut tables.db, "ENDBLK", Vec::new())?;
            set_block(&mut tables.db, record, block, endblk)?;
            add_layout(tables, record)?;
        }
        Ok(())
    }

    pub fn counter(&self) -> u64 {
        self.counter
    }

    pub fn len(&self, tables: &TablesSection) -> usize {
        tables.len(BLOCK_RECORD)
    }

    pub fn is_empty(&self, tables: &TablesSection) -> bool {
        self.len(tables) == 0
    }

    pub fn block_names(&self, tables: &TablesSection) -> Vec<String> {
        tables.tables[BLOCK_RECORD].entries.iter().map(|(k, _)| k.clone()).collect()
    }

    pub fn contains(&self, tables: &TablesSection, name: &PyVal) -> Res<bool> {
        tables.has(BLOCK_RECORD, name)
    }

    /// `__getitem__`: the block record whose layout is returned; `None` when
    /// the record never got a layout.
    pub fn getitem(&self, tables: &TablesSection, name: &PyVal) -> Res<Option<Id>> {
        let record = match tables.get(BLOCK_RECORD, name) {
            Ok(ids) => ids[0],
            Err(e) if e == table_entry_error() => return Err(PyErr::DxfKeyError),
            Err(e) => return Err(e),
        };
        Ok(tables.db.records[record].extra.has_layout.then_some(record))
    }

    pub fn get(&self, tables: &TablesSection, name: &PyVal) -> Res<Option<Id>> {
        match self.getitem(tables, name) {
            Err(PyErr::DxfKeyError) => Ok(None),
            other => other,
        }
    }

    pub fn delitem(&self, tables: &mut TablesSection, name: &PyVal) -> Res<()> {
        if tables.has(BLOCK_RECORD, name)? {
            tables.remove(BLOCK_RECORD, name)
        } else {
            Err(PyErr::DxfKeyError)
        }
    }

    pub fn new_block(
        &mut self,
        tables: &mut TablesSection,
        name: &PyVal,
        base_point: &PyVal,
        attribs: Vec<(String, PyVal)>,
    ) -> Res<Id> {
        let record = tables.new_op(BLOCK_RECORD, name, Vec::new())?;
        let handle = tables.db.alive(record)?.entity.ns.attr("handle").map_err(ns_err)?;
        let mut attribs = attribs;
        put(&mut attribs, "owner", pyval_of(handle.clone())?);
        put(&mut attribs, "name", name.clone());
        let base = vec3(base_point)?;
        let mut json_attribs = Vec::new();
        for (key, value) in &attribs {
            json_attribs.push((key.clone(), if key == "base_point" { base.clone() } else { to_json(value)? }));
        }
        if !json_attribs.iter().any(|(k, _)| k == "base_point") {
            json_attribs.push(("base_point".to_string(), base));
        }
        let block = create_db_entry(&mut tables.db, "BLOCK", json_attribs)?;
        let endblk = create_db_entry(&mut tables.db, "ENDBLK", vec![("owner".to_string(), handle)])?;
        set_block(&mut tables.db, record, block, endblk)?;
        add_layout(tables, record)?;
        Ok(record)
    }

    pub fn anonymous_block_name(&mut self, tables: &TablesSection, type_char: &str) -> Res<String> {
        loop {
            self.counter += 1;
            let name = format!("*{type_char}{}", self.counter);
            if !tables.has(BLOCK_RECORD, &PyVal::Str(name.clone()))? {
                return Ok(name);
            }
        }
    }

    pub fn new_anonymous_block(&mut self, tables: &mut TablesSection, type_char: &str, base_point: &PyVal) -> Res<Id> {
        let name = self.anonymous_block_name(tables, type_char)?;
        let attribs = vec![("flags".to_string(), PyVal::Int(BLK_ANONYMOUS))];
        self.new_block(tables, &PyVal::Str(name), base_point, attribs)
    }

    pub fn rename_block(&mut self, tables: &mut TablesSection, old: &PyVal, new: &PyVal) -> Res<()> {
        let record = tables.get(BLOCK_RECORD, old)?[0];
        let block = tables.db.records[record].extra.block.ok_or(PyErr::AssertionError)?;
        tables.db.set_ns(record, "name", to_json(new)?)?;
        tables.db.set_ns(block, "name", to_json(new)?)?;
        tables.discard(BLOCK_RECORD, old)?;
        tables.append(BLOCK_RECORD, record)?;
        add_layout(tables, record)
    }

    fn export_block_definition(tables: &mut TablesSection, version: &str, record: Id, out: &mut String) -> Res<()> {
        let extra = &tables.db.records[record].extra;
        let block = extra.block.ok_or(PyErr::AssertionError)?;
        let endblk = extra.endblk.ok_or(PyErr::AssertionError)?;
        if extra.has_layout {
            let mut non_const = false;
            for &entity in &extra.space {
                let record = &tables.db.records[entity];
                if !record.entity.alive || record.entity.dxftype != "ATTDEF" {
                    continue;
                }
                let flags = record.entity.ns.attr("flags").map_err(ns_err)?;
                non_const |= flags.as_i64().ok_or(PyErr::Unsupported)? & ATTRIB_CONST == 0;
            }
            let flags = tables.db.alive(block)?.entity.ns.get("flags", json!(0)).map_err(ns_err)?;
            let flags = flags.as_i64().ok_or(PyErr::Unsupported)?;
            let flags = if non_const { flags | BLK_NON_CONSTANT_ATTRIBUTES } else { flags & !BLK_NON_CONSTANT_ATTRIBUTES };
            tables.db.set_ns(block, "flags", json!(flags))?;
        }
        export_entity(&mut tables.db, block, version, out)?;
        let lower = name_of(&tables.db, record)?.to_lowercase();
        if lower != MODEL_SPACE && lower != PAPER_SPACE {
            let space = tables.db.records[record].extra.space.clone();
            for entity in space {
                if tables.db.records[entity].entity.alive {
                    export_entity(&mut tables.db, entity, version, out)?;
                }
            }
        }
        export_entity(&mut tables.db, endblk, version, out)
    }

    pub fn export_dxf(&self, tables: &mut TablesSection, version: &str, out: &mut String) -> Res<()> {
        out.push_str("  0\nSECTION\n  2\nBLOCKS\n");
        tables.db.layer_handles = layer_handles(tables);
        for record in tables.iter_entries(BLOCK_RECORD) {
            Self::export_block_definition(tables, version, record, out)?;
        }
        line(out, 0, "ENDSEC");
        Ok(())
    }
}
