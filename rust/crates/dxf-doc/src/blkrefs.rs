//! `ezdxf.blkrefs`: `BlockDefinitionIndex`, `BlockReferenceCounter`,
//! `count_references` and `find_unreferenced_blocks`.

use crate::drawing::Drawing;
use crate::entitydb::{EntityDb, Id, Obj};
use crate::pyval::PyVal;
use crate::tables::{TablesSection, BLOCK_RECORD};
use dxf_codec::tag::TagValue;
use dxf_codec::text::CompiledItem;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

const DIM_ARROWS: [&str; 4] = ["dimblk", "dimblk1", "dimblk2", "dimldrblk"];
const XDATA_HANDLE_CODE: i32 = 1005;

/// `POINTER_CODES`.
fn is_pointer_code(code: i32) -> bool {
    (320..370).contains(&code) || (390..400).contains(&code) || matches!(code, 480 | 481 | 1005)
}

fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

fn str_value(item: &CompiledItem) -> Option<String> {
    match item {
        CompiledItem::Tag(t) => match &t.value {
            TagValue::Str(s) => Some(s.clone()),
            TagValue::Int(i) => Some(i.to_string()),
            TagValue::Float(_) => None,
        },
        _ => None,
    }
}

fn pointer_handles(tags: &[CompiledItem]) -> Vec<String> {
    tags.iter().filter(|t| is_pointer_code(code_of(t))).filter_map(str_value).collect()
}

/// Block records representing BLOCK definitions (no layouts).
#[derive(Debug, Clone, Default)]
pub struct BlockDefinitionIndex {
    handles: HashMap<String, Id>,
    names: HashMap<String, Id>,
}

impl BlockDefinitionIndex {
    pub fn new(tables: &TablesSection) -> Self {
        let mut index = Self::default();
        index.rebuild(tables);
        index
    }

    pub fn rebuild(&mut self, tables: &TablesSection) {
        self.handles.clear();
        self.names.clear();
        for id in tables.iter_entries(BLOCK_RECORD) {
            let ns = &tables.db.records[id].entity.ns;
            let name = ns.attr("name").ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
            let lower = name.to_lowercase();
            if lower == "*model_space" || lower.starts_with("*paper_space") {
                continue;
            }
            if let Some(handle) = ns.attr("handle").ok().and_then(|v| v.as_str().map(str::to_string)) {
                self.handles.insert(handle, id);
            }
            self.names.insert(name, id);
        }
    }

    pub fn has_handle(&self, handle: &str) -> bool {
        self.handles.contains_key(handle)
    }

    pub fn has_name(&self, name: &str) -> bool {
        self.names.contains_key(name)
    }

    pub fn by_handle(&self, handle: &str) -> Option<Id> {
        self.handles.get(handle).copied()
    }

    pub fn by_name(&self, name: &str) -> Option<Id> {
        self.names.get(name).copied()
    }
}

/// Handle of the BLOCK_RECORD of the block layout `name` (`doc.blocks.get(name)`).
fn block_handle(tables: &TablesSection, name: &str) -> Option<String> {
    let ids = tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string())).ok()?;
    let record = &tables.db.records[*ids.first()?];
    if !record.extra.has_layout {
        return None;
    }
    record.entity.ns.attr("handle").ok()?.as_str().map(str::to_string)
}

fn text_attr(db: &EntityDb, id: Id, key: &str) -> Option<String> {
    match db.records[id].entity.ns.get(key, Value::Null) {
        Ok(Value::String(s)) => Some(s),
        _ => None,
    }
}

/// `generic_handles(entity)`: XDATA 1005 and all pointer handles of APP data.
fn generic_handles(db: &EntityDb, id: Id) -> Vec<String> {
    let entity = &db.records[id].entity;
    let mut out = Vec::new();
    for (_, group) in &entity.xdata {
        out.extend(group.iter().filter(|t| code_of(t) == XDATA_HANDLE_CODE).filter_map(str_value));
    }
    for (_, group) in &entity.appdata {
        out.extend(pointer_handles(group));
    }
    out
}

/// `referenced_blocks(entity)`: the "ReferencedBlocks" protocol.
fn referenced_blocks(tables: &TablesSection, id: Id) -> Vec<String> {
    let db = &tables.db;
    let record = &db.records[id];
    let mut out = Vec::new();
    match record.entity.dxftype.as_str() {
        "INSERT" => {
            out.extend(text_attr(db, id, "name").and_then(|n| block_handle(tables, &n)));
        }
        "DIMSTYLE" => {
            for key in DIM_ARROWS {
                if let Some(name) = text_attr(db, id, key).filter(|n| !n.is_empty()) {
                    out.extend(block_handle(tables, &name));
                }
            }
        }
        "DIMENSION" => {
            if let Some(name) = text_attr(db, id, "geometry").filter(|n| !n.is_empty()) {
                out.extend(block_handle(tables, &name));
            }
        }
        "MULTILEADER" | "MLEADER" => {
            for key in ["block_record_handle", "arrow_head_handle"] {
                out.extend(text_attr(db, id, key));
            }
            if let Some(mleader) = &record.extra.mleader {
                out.extend(mleader.arrow_heads.iter().map(|(_, h)| h.clone()));
                if let Some(handle) = mleader.context.block.as_ref().and_then(|b| b.block_record_handle.clone()) {
                    out.push(handle);
                }
            }
        }
        "MLEADERSTYLE" => {
            for key in ["block_record_handle", "arrow_head_handle"] {
                out.extend(text_attr(db, id, key));
            }
        }
        "ACAD_TABLE" => {
            out.extend(text_attr(db, id, "block_record_handle").filter(|h| !h.is_empty()));
        }
        _ => {}
    }
    out
}

/// `count_references(entities, index)` over all alive entities of the database.
pub fn count_references(tables: &TablesSection, index: &BlockDefinitionIndex) -> HashMap<String, usize> {
    let mut counter: HashMap<String, usize> = HashMap::new();
    let mut update = |handles: Vec<String>| {
        for handle in handles.into_iter().filter(|h| index.has_handle(h)) {
            *counter.entry(handle).or_insert(0) += 1;
        }
    };
    for (_, id) in tables.db.items() {
        update(generic_handles(&tables.db, id));
        update(referenced_blocks(tables, id));
        let record = &tables.db.records[id];
        match &record.extra.obj {
            Some(Obj::Xrecord(tags)) => update(pointer_handles(tags)),
            Some(Obj::Storage { subclasses, .. }) if record.entity.dxftype != "ACAD_TABLE" => {
                for tags in subclasses {
                    update(pointer_handles(tags));
                }
            }
            _ => {}
        }
    }
    counter
}

/// `header_section_handles(doc)`.
fn header_section_handles(doc: &Drawing) -> Vec<String> {
    let mut out = Vec::new();
    for var in ["$DIMBLK", "$DIMBLK1", "$DIMBLK2", "$DIMLDRBLK"] {
        if let PyVal::Str(name) = doc.header.get(var, PyVal::None) {
            out.extend(block_handle(&doc.tables, &name));
        }
    }
    out
}

/// `BlockReferenceCounter`.
pub struct BlockReferenceCounter {
    index: BlockDefinitionIndex,
    counter: HashMap<String, usize>,
}

impl BlockReferenceCounter {
    pub fn new(doc: &Drawing) -> Self {
        let index = BlockDefinitionIndex::new(&doc.tables);
        let mut counter = count_references(&doc.tables, &index);
        for handle in header_section_handles(doc) {
            *counter.entry(handle).or_insert(0) += 1;
        }
        Self { index, counter }
    }

    pub fn by_handle(&self, handle: &str) -> usize {
        self.counter.get(handle).copied().unwrap_or(0)
    }

    pub fn by_name(&self, tables: &TablesSection, name: &str) -> usize {
        let handle = self.index.by_name(name).and_then(|id| tables.db.handle_of(id).ok().flatten()).unwrap_or_default();
        self.by_handle(&handle)
    }
}

/// `find_unreferenced_blocks(doc)`: sorted names.
pub fn find_unreferenced_blocks(doc: &Drawing) -> Vec<String> {
    let counter = BlockReferenceCounter::new(doc);
    let mut names = BTreeSet::new();
    for id in doc.tables.iter_entries(BLOCK_RECORD) {
        let record = &doc.tables.db.records[id];
        if !record.extra.has_layout {
            continue;
        }
        let name = record.entity.ns.attr("name").ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        let lower = name.to_lowercase();
        if lower == "*model_space" || lower.starts_with("*paper_space") {
            continue;
        }
        if counter.by_name(&doc.tables, &name) == 0 {
            names.insert(name);
        }
    }
    names.into_iter().collect()
}
