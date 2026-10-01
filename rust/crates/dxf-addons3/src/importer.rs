//! `ezdxf.addons.importer.Importer`: import entities, blocks and table entries
//! from one document into another.
//!
//! Not ported: DIMENSION (virtual block content), DIMSTYLE table entries
//! (arrow blocks) and the paperspace layout import. Those return `Unsupported`.

use dxf_codec::tag::TagValue;
use dxf_codec::text::CompiledItem;
use dxf_doc::drawing::Drawing;
use dxf_doc::entities;
use dxf_doc::entitydb::{ns_err, EntityDb, Id, Record, Res};
use dxf_doc::layout_core;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{BLOCK_RECORD, DIMSTYLE, LAYER, LTYPE, STYLE};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const IMPORT_TABLES: [&str; 4] = ["linetypes", "layers", "styles", "dimstyles"];
const IMPORT_ENTITIES: [&str; 24] = [
    "LINE", "POINT", "CIRCLE", "ARC", "TEXT", "SOLID", "TRACE", "3DFACE", "SHAPE", "POLYLINE", "ATTRIB", "INSERT",
    "ELLIPSE", "MTEXT", "LWPOLYLINE", "SPLINE", "HATCH", "MESH", "XLINE", "RAY", "ATTDEF", "DIMENSION", "LEADER",
    "VIEWPORT",
];
const INVALID_RESOURCES: [&str; 3] = ["plotstyle_handle", "material_handle", "visualstyle_handle"];
const VIEWPORT_DEPENDENCIES: [&str; 11] = [
    "sun_handle",
    "clipping_boundary_handle",
    "ucs_handle",
    "ucs_base_handle",
    "background_handle",
    "shade_plot_handle",
    "visual_style_handle",
    "ref_vp_object_1",
    "ref_vp_object_2",
    "ref_vp_object_3",
    "ref_vp_object_4",
];
const STYLE_HANDLE_CODE: i32 = 340;
const MODEL_SPACE: &str = "*Model_Space";

fn pystr(name: &str) -> PyVal {
    PyVal::Str(name.to_string())
}

fn table_entry_error() -> PyErr {
    PyErr::Named("DXFTableEntryError")
}

/// `entity.get_dxf_attrib(key, default)` for string attributes.
fn get_str(db: &EntityDb, id: Id, key: &str, default: &str) -> Res<String> {
    let value = db.alive(id)?.entity.ns.get(key, json!(default)).map_err(ns_err)?;
    Ok(match value {
        Value::String(s) => s,
        _ => default.to_string(),
    })
}

fn attr_str(db: &EntityDb, id: Id, key: &str) -> Res<String> {
    match db.alive(id)?.entity.ns.attr(key).map_err(ns_err)? {
        Value::String(s) => Ok(s),
        _ => Err(PyErr::Unsupported),
    }
}

/// `linetype.pattern_tags.get_style_handle()` if `is_complex_type()`.
pub fn style_handle(record: &Record) -> Option<String> {
    for item in record.pattern.iter().flatten() {
        if let CompiledItem::Tag(tag) = item {
            if let (STYLE_HANDLE_CODE, TagValue::Str(s)) = (tag.code, &tag.value) {
                return Some(s.clone());
            }
        }
    }
    None
}

fn set_style_handle(record: &mut Record, handle: &str) {
    for item in record.pattern.iter_mut().flatten() {
        if let CompiledItem::Tag(tag) = item {
            if tag.code == STYLE_HANDLE_CODE {
                tag.value = TagValue::Str(handle.to_string());
                return;
            }
        }
    }
}

/// `remove_dependencies` of the importer module on a record.
fn clean(record: &mut Record) {
    record.xdict = None;
    record.extra.xdict = None;
    record.extra.children.clear();
    record.extra.space.clear();
    record.entity.ns.unprotected_set("handle", Value::Null);
    record.entity.ns.unprotected_set("owner", Value::Null);
    record.entity.reactors.clear();
    record.entity.appdata.clear();
    record.entity.xdata.clear();
}

/// `new_clean_entity` across documents: sub-entities and SEQEND are copied.
fn copy_clean(sdb: &EntityDb, tdb: &mut EntityDb, id: Id) -> Res<Id> {
    let mut record = sdb.alive(id)?.clone();
    clean(&mut record);
    let subs = std::mem::take(&mut record.extra.subs);
    let seqend = record.extra.seqend.take();
    for sub in subs.into_iter().filter(|&s| sdb.records[s].entity.alive) {
        let new_sub = copy_clean(sdb, tdb, sub)?;
        record.extra.subs.push(new_sub);
    }
    if let Some(seqend) = seqend.filter(|&s| sdb.records[s].entity.alive) {
        record.extra.seqend = Some(copy_clean(sdb, tdb, seqend)?);
    }
    Ok(tdb.push(record))
}

pub struct Importer<'a> {
    pub source: &'a mut Drawing,
    pub target: &'a mut Drawing,
    pub used_layers: BTreeSet<String>,
    pub used_linetypes: BTreeSet<String>,
    pub used_styles: BTreeSet<String>,
    pub used_shape_files: BTreeSet<String>,
    pub used_dimstyles: BTreeSet<String>,
    pub handle_mapping: HashMap<String, String>,
    pub imported_blocks: BTreeMap<String, String>,
    imported_inserts: Vec<Id>,
}

impl<'a> Importer<'a> {
    pub fn new(source: &'a mut Drawing, target: &'a mut Drawing) -> Self {
        Self {
            source,
            target,
            used_layers: BTreeSet::new(),
            used_linetypes: BTreeSet::new(),
            used_styles: BTreeSet::new(),
            used_shape_files: BTreeSet::new(),
            used_dimstyles: BTreeSet::new(),
            handle_mapping: HashMap::new(),
            imported_blocks: BTreeMap::new(),
            imported_inserts: Vec::new(),
        }
    }

    fn add_used_resources(&mut self, entity: Id) -> Res<()> {
        let db = &self.source.tables.db;
        self.used_layers.insert(get_str(db, entity, "layer", "0")?);
        self.used_linetypes.insert(get_str(db, entity, "linetype", "BYLAYER")?);
        let ns = &db.alive(entity)?.entity.ns;
        if ns.is_supported("style") {
            self.used_styles.insert(get_str(db, entity, "style", "Standard")?);
        }
        if ns.is_supported("dimstyle") {
            self.used_dimstyles.insert(get_str(db, entity, "dimstyle", "Standard")?);
        }
        Ok(())
    }

    fn add_linetype_resources(&mut self, linetype: Id) -> Res<()> {
        let sdb = &self.source.tables.db;
        let Some(handle) = style_handle(sdb.alive(linetype)?) else { return Ok(()) };
        let Some(style) = sdb.get(&handle) else { return Ok(()) };
        let name = attr_str(sdb, style, "name")?;
        if name.is_empty() {
            // Shape file entries have no name!
            self.used_shape_files.insert(attr_str(sdb, style, "font")?);
        } else {
            self.used_styles.insert(name);
        }
        Ok(())
    }

    pub fn import_tables(&mut self, names: &[String], replace: bool) -> Res<()> {
        for name in names {
            self.import_table(name, None, replace)?;
        }
        Ok(())
    }

    /// `entries`: `None` imports all entries.
    pub fn import_table(&mut self, name: &str, entries: Option<&[String]>, replace: bool) -> Res<()> {
        let idx = match name {
            "linetypes" => LTYPE,
            "layers" => LAYER,
            "styles" => STYLE,
            "dimstyles" => DIMSTYLE,
            _ => return Err(PyErr::TypeError),
        };
        let names: Vec<String> = match entries {
            Some(names) => names.to_vec(),
            None => {
                let sdb = &self.source.tables.db;
                self.source.tables.iter_entries(idx).into_iter().map(|id| attr_str(sdb, id, "name")).collect::<Res<_>>()?
            }
        };
        for entry_name in names {
            let entry = match self.source.tables.get(idx, &pystr(&entry_name)) {
                Ok(ids) => ids[0],
                Err(e) if e == table_entry_error() => continue,
                Err(e) => return Err(e),
            };
            let entry_name = attr_str(&self.source.tables.db, entry, "name")?;
            if self.target.tables.has(idx, &pystr(&entry_name))? {
                if !replace {
                    continue;
                }
                self.target.tables.remove(idx, &pystr(&entry_name))?;
            }
            match idx {
                LAYER => {
                    let linetype = get_str(&self.source.tables.db, entry, "linetype", "Continuous")?;
                    self.used_linetypes.insert(linetype);
                }
                DIMSTYLE => return Err(PyErr::Unsupported),
                _ if idx == LTYPE => self.add_linetype_resources(entry)?,
                _ => {}
            }
            let new_entry = self.duplicate_table_entry(entry)?;
            let old = self.source.tables.db.handle_of(entry)?.ok_or(PyErr::AssertionError)?;
            let new = self.target.tables.db.handle_of(new_entry)?.ok_or(PyErr::AssertionError)?;
            self.handle_mapping.insert(old, new);
            self.add_table_entry(idx, new_entry)?;
        }
        Ok(())
    }

    /// `_duplicate_table_entry`: the copy is created first, then the *source*
    /// entry receives the default plot style and material handles of the
    /// target document, as the upstream code does.
    fn duplicate_table_entry(&mut self, entry: Id) -> Res<Id> {
        let mut record = self.source.tables.db.alive(entry)?.clone();
        clean(&mut record);
        let tdb = &mut self.target.tables.db;
        let new_entry = tdb.push(record);
        tdb.add(new_entry)?;
        let (material, plotstyle) = self.target.tables.layer_defaults.clone().unwrap_or_default();
        let sdb = &mut self.source.tables.db;
        if sdb.alive(entry)?.entity.ns.hasattr("plotstyle_handle") {
            sdb.set_ns(entry, "plotstyle_handle", json!(plotstyle))?;
        }
        if sdb.alive(entry)?.entity.ns.hasattr("material_handle") {
            sdb.set_ns(entry, "material_handle", json!(material))?;
        }
        Ok(new_entry)
    }

    /// `Table.add_entry`.
    fn add_table_entry(&mut self, idx: usize, entry: Id) -> Res<()> {
        let tables = &mut self.target.tables;
        let name = attr_str(&tables.db, entry, "name")?;
        if tables.has(idx, &pystr(&name))? {
            return Err(table_entry_error());
        }
        entities::bind(&mut tables.db, entry)?;
        let head = tables.tables[idx].head.ok_or(PyErr::Unsupported)?;
        let head_handle = tables.db.handle_of(head)?.ok_or(PyErr::AssertionError)?;
        tables.db.set_ns(entry, "owner", json!(head_handle))?;
        tables.append(idx, entry)
    }

    pub fn import_shape_files(&mut self, fonts: &BTreeSet<String>) -> Res<()> {
        for font in fonts {
            let found = self.source.tables.find_shx(&pystr(font))?;
            let new = self.target.tables.get_shx(&pystr(font))?;
            if let Some(found) = found {
                let old = self.source.tables.db.handle_of(found)?.ok_or(PyErr::AssertionError)?;
                let new = self.target.tables.db.handle_of(new)?.ok_or(PyErr::AssertionError)?;
                self.handle_mapping.insert(old, new);
            }
        }
        Ok(())
    }

    fn model_record(&self) -> Res<Id> {
        Ok(self.target.tables.get(BLOCK_RECORD, &pystr(MODEL_SPACE))?[0])
    }

    /// `target_layout`: block record id of the target document, `None` is the
    /// modelspace.
    pub fn import_entity(&mut self, entity: Id, target_layout: Option<Id>) -> Res<()> {
        let layout = match target_layout {
            Some(layout) => layout,
            None => self.model_record()?,
        };
        let dxftype = self.source.tables.db.alive(entity)?.entity.dxftype.clone();
        if !IMPORT_ENTITIES.contains(&dxftype.as_str()) {
            return Ok(());
        }
        if dxftype == "DIMENSION" {
            return Err(PyErr::Unsupported);
        }
        self.add_used_resources(entity)?;
        let new = copy_clean(&self.source.tables.db, &mut self.target.tables.db, entity)?;
        let tdb = &mut self.target.tables.db;
        for key in INVALID_RESOURCES {
            tdb.records[new].entity.ns.discard(key);
        }
        entities::bind(tdb, new)?;
        layout_core::add_entity(tdb, layout, new)?;
        let ns = &mut tdb.records[new].entity.ns;
        match dxftype.as_str() {
            "INSERT" => self.imported_inserts.push(new),
            "HATCH" => ns.discard("associative"),
            "VIEWPORT" => VIEWPORT_DEPENDENCIES.iter().for_each(|key| ns.discard(key)),
            _ => {}
        }
        Ok(())
    }

    pub fn import_entities(&mut self, entities: &[Id], target_layout: Option<Id>) -> Res<()> {
        for &entity in entities {
            self.import_entity(entity, target_layout)?;
        }
        Ok(())
    }

    pub fn import_modelspace(&mut self, target_layout: Option<Id>) -> Res<()> {
        let record = self.source.tables.get(BLOCK_RECORD, &pystr(MODEL_SPACE))?[0];
        let entities = layout_core::entities(&self.source.tables.db, record);
        self.import_entities(&entities, target_layout)
    }

    pub fn import_blocks(&mut self, names: &[String], rename: bool) -> Res<()> {
        for name in names {
            self.import_block(name, rename)?;
        }
        Ok(())
    }

    pub fn import_block(&mut self, block_name: &str, rename: bool) -> Res<String> {
        if let Some(name) = self.imported_blocks.get(block_name) {
            return Ok(name.clone());
        }
        let key = pystr(block_name);
        let source_block = match self.source.blocks.getitem(&self.source.tables, &key) {
            Ok(Some(record)) => record,
            Ok(None) => return Err(PyErr::Unsupported),
            Err(PyErr::DxfKeyError) => return Err(PyErr::ValueError),
            Err(e) => return Err(e),
        };
        if self.target.blocks.contains(&self.target.tables, &key)? && !rename {
            self.imported_blocks.insert(block_name.to_string(), block_name.to_string());
            return Ok(block_name.to_string());
        }
        let mut new_name = block_name.to_string();
        let mut num = 0;
        while self.target.blocks.contains(&self.target.tables, &pystr(&new_name))? {
            new_name = format!("{block_name}{num}");
            num += 1;
        }
        let sdb = &self.source.tables.db;
        let block = sdb.alive(source_block)?.extra.block.ok_or(PyErr::AssertionError)?;
        let value = |key: &str| -> Res<PyVal> { PyVal::from_json(&sdb.alive(block)?.entity.ns.attr(key).map_err(ns_err)?) };
        let base_point = value("base_point")?;
        let attribs = vec![
            ("description".to_string(), value("description")?),
            ("flags".to_string(), value("flags")?),
            ("xref_path".to_string(), value("xref_path")?),
        ];
        let target_block =
            self.target.blocks.new_block(&mut self.target.tables, &pystr(&new_name), &base_point, attribs)?;
        let entities = layout_core::entities(&self.source.tables.db, source_block);
        self.import_entities(&entities, Some(target_block))?;
        self.imported_blocks.insert(block_name.to_string(), new_name.clone());
        Ok(new_name)
    }

    fn resolve_inserts(&mut self) -> Res<()> {
        while !self.imported_inserts.is_empty() {
            let inserts = std::mem::take(&mut self.imported_inserts);
            for insert in inserts {
                let name = attr_str(&self.target.tables.db, insert, "name")?;
                let block_name = self.import_block(&name, true)?;
                self.target.tables.db.set_ns(insert, "name", json!(block_name))?;
            }
        }
        Ok(())
    }

    fn add_required_complex_linetype_resources(&mut self) -> Res<()> {
        let names: Vec<String> = self.used_linetypes.iter().cloned().collect();
        for name in names {
            match self.source.tables.get(LTYPE, &pystr(&name)) {
                Ok(ids) => self.add_linetype_resources(ids[0])?,
                Err(e) if e == table_entry_error() => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn import_required_table_entries(&mut self) -> Res<()> {
        let names = |set: &BTreeSet<String>| set.iter().cloned().collect::<Vec<_>>();
        if !self.used_dimstyles.is_empty() {
            self.import_table("dimstyles", Some(&names(&self.used_dimstyles)), false)?;
        }
        if !self.used_layers.is_empty() {
            self.import_table("layers", Some(&names(&self.used_layers)), false)?;
        }
        if !self.used_linetypes.is_empty() {
            self.import_table("linetypes", Some(&names(&self.used_linetypes)), false)?;
        }
        if !self.used_styles.is_empty() {
            self.import_table("styles", Some(&names(&self.used_styles)), false)?;
        }
        if !self.used_shape_files.is_empty() {
            let fonts = self.used_shape_files.clone();
            self.import_shape_files(&fonts)?;
        }
        self.update_complex_linetypes()
    }

    pub fn update_complex_linetypes(&mut self) -> Res<()> {
        let tables = &mut self.target.tables;
        let standard = tables.get(STYLE, &pystr("STANDARD"))?[0];
        let std_handle = tables.db.handle_of(standard)?.ok_or(PyErr::AssertionError)?;
        for id in tables.iter_entries(LTYPE) {
            let Some(old) = style_handle(&tables.db.records[id]) else { continue };
            let new = self.handle_mapping.get(&old).unwrap_or(&std_handle);
            set_style_handle(&mut tables.db.records[id], new);
        }
        Ok(())
    }

    pub fn finalize(&mut self) -> Res<()> {
        self.resolve_inserts()?;
        self.add_required_complex_linetype_resources()?;
        self.import_required_table_entries()
    }
}
