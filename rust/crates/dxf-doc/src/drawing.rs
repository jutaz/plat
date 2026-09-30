//! `ezdxf.document.Drawing` for loaded files: the sections share one entity
//! database (owned by the tables section), the loading stages run in the
//! order of `Drawing._load_section_dict`.
//!
//! Not modelled yet: `post_load_hook`s other than extension dictionaries, the
//! R13/R14 upgrade, ACDSDATA, header metadata (timestamps, GUIDs, extents).

use crate::blocks::BlocksSection;
use crate::classes::{ClassesSection, DocInfo, EntitySource};
use crate::entities::{bind, load_any};
use crate::entity_section::EntitySection;
use crate::entitydb::{ns_err, parse_hex_py, EntityDb, Id, Obj, Res};
use crate::header::HeaderSection;
use crate::objects::{bind_object, dict_add, dict_entries, load_object, new_object, ObjectsSection};
use crate::pyval::{PyErr, PyVal};
use crate::tabledefs::index_of;
use crate::tables::{load_record, TablesSection, BLOCK_RECORD, LAYER, LTYPE, STYLE, VPORT};
use dxf_codec::structure::read_structure;
use dxf_codec::text::CompiledItem;
use dxf_codec::xtags::XTags;
use serde_json::{json, Value};

const DXF12: &str = "AC1009";
const DXF13: &str = "AC1012";
const DXF14: &str = "AC1014";
const START_HANDLE: &str = "1";
const MODEL_SPACE_R2000: &str = "*Model_Space";
const PAPER_SPACE_R2000: &str = "*Paper_Space";

type Sections = Vec<(String, Vec<Vec<CompiledItem>>)>;

/// `Layout` of `ezdxf.layouts`: the LAYOUT object and its BLOCK_RECORD.
#[derive(Debug, Clone)]
pub struct Layout {
    pub name: String,
    pub object: Id,
    pub block_record: Id,
}

pub struct Drawing {
    pub version: String,
    pub header: HeaderSection,
    pub classes: ClassesSection,
    pub tables: TablesSection,
    pub blocks: BlocksSection,
    pub entities: EntitySection,
    pub objects: ObjectsSection,
    pub rootdict: Id,
    /// `Layouts._layouts` in insertion order, keyed by the upper-cased name.
    pub layouts: Vec<(String, Layout)>,
}

fn split_all(sources: Vec<Vec<CompiledItem>>) -> Res<Vec<XTags>> {
    sources.into_iter().map(|items| Ok(XTags::split(items)?)).collect()
}

pub fn section(sections: &Sections, name: &str) -> Option<Vec<Vec<CompiledItem>>> {
    sections.iter().find(|(n, _)| n == name).map(|(_, e)| e.clone())
}

pub fn bind_tables(version: &str, db: &mut EntityDb, raw: Vec<Vec<CompiledItem>>) -> Res<Vec<Id>> {
    let mut ids = Vec::new();
    for t in &split_all(raw)? {
        let id = db.push(load_record(version, t)?);
        db.add(id)?;
        ids.push(id);
    }
    Ok(ids)
}

pub fn bind_entities(version: &str, db: &mut EntityDb, raw: Vec<Vec<CompiledItem>>) -> Res<Vec<Id>> {
    let mut ids = Vec::new();
    for t in &split_all(raw)? {
        let id = db.push(load_any(version, t)?);
        bind(db, id)?;
        ids.push(id);
    }
    Ok(ids)
}

pub fn bind_objects(version: &str, db: &mut EntityDb, raw: Vec<Vec<CompiledItem>>) -> Res<Vec<Id>> {
    let mut ids = Vec::new();
    for t in &split_all(raw)? {
        let id = db.push(load_object(version, t)?);
        bind_object(db, id)?;
        ids.push(id);
    }
    Ok(ids)
}

/// `Drawing._create_required_block_records`.
pub fn create_required_block_records(tables: &mut TablesSection) -> Res<()> {
    for name in [MODEL_SPACE_R2000, PAPER_SPACE_R2000] {
        let key = PyVal::Str(name.to_string());
        if !tables.has(BLOCK_RECORD, &key)? {
            tables.new_op(BLOCK_RECORD, &key, Vec::new())?;
        }
    }
    Ok(())
}

fn validate_handle_seed(seed: &str) -> String {
    match parse_hex_py(seed) {
        Some(v) if v >= 1 => seed.to_string(),
        _ => START_HANDLE.to_string(),
    }
}

fn key(name: &str) -> String {
    name.to_uppercase()
}

fn string_of(value: Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s),
        _ => None,
    }
}

/// The handle stored for `name` in a DICTIONARY (case-sensitive `Dictionary.get`).
fn entry_of(db: &mut EntityDb, dict: Id, name: &str) -> Res<Option<String>> {
    Ok(dict_entries(db, dict)?.iter().find(|(k, _)| k == name).map(|(_, h)| h.clone()))
}

/// `ObjectCollection`: the DICTIONARY behind a management table.
fn required_dict(db: &mut EntityDb, rootdict: Id, name: &str) -> Res<Id> {
    let Some(handle) = entry_of(db, rootdict, name)? else {
        return Err(PyErr::Unsupported);
    };
    match db.get(&handle).filter(|&id| db.records[id].entity.alive) {
        Some(id) if matches!(db.records[id].extra.obj, Some(Obj::Dict { .. })) => Ok(id),
        _ => Err(PyErr::DxfStructureError),
    }
}

/// `ObjectCollection.get` for the handle of an entry (case-insensitive).
fn collection_handle(db: &mut EntityDb, dict: Id, name: &str) -> Res<Option<String>> {
    let lower = name.to_lowercase();
    Ok(dict_entries(db, dict)?.iter().find(|(k, _)| k.to_lowercase() == lower).map(|(_, h)| h.clone()))
}

/// `ObjectCollection.new` without the name validation of the fixed names.
fn collection_new(db: &mut EntityDb, objects: &mut ObjectsSection, dict: Id, dxftype: &str, name: &str) -> Res<Id> {
    if collection_handle(db, dict, name)?.is_some() {
        return Err(PyErr::DxfValueError);
    }
    let owner = db.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
    let id = new_object(db, objects, dxftype, &[("name", json!(name)), ("owner", json!(owner))])?;
    db.alive_mut(id)?.entity.reactors.insert(owner);
    dict_add(db, dict, name, id)?;
    Ok(id)
}

/// `Viewport.post_load_hook`: frozen layer handles become layer names.
fn viewport_post_load(db: &mut EntityDb) -> Res<()> {
    let viewports: Vec<Id> = db.items().map(|(_, id)| id).filter(|&id| db.records[id].entity.dxftype == "VIEWPORT").collect();
    for id in viewports {
        let mut names = Vec::new();
        for handle in db.records[id].extra.frozen.clone() {
            let Some(layer) = db.get(&handle) else { continue };
            let name = db.records[layer].entity.ns.attr("name").map_err(ns_err)?;
            names.push(string_of(name).ok_or(PyErr::Unsupported)?);
        }
        db.records[id].extra.frozen = names;
    }
    Ok(())
}

impl Drawing {
    /// `ezdxf.readfile` for the bytes of a DXF file.
    pub fn load(data: &[u8]) -> Res<Drawing> {
        let sections = read_structure(data)?;
        Self::load_sections(&sections)
    }

    pub fn load_sections(sections: &Sections) -> Res<Drawing> {
        let header_entities = section(sections, "HEADER").unwrap_or_default();
        let header = HeaderSection::load(header_entities.first().map(Vec::as_slice))?;
        let version = match header.get("$ACADVER", PyVal::Str(DXF12.into())) {
            PyVal::Str(s) => s,
            _ => return Err(PyErr::Unsupported),
        };
        let seed = match header.get("$HANDSEED", PyVal::Str(START_HANDLE.into())) {
            PyVal::Str(s) => validate_handle_seed(&s),
            _ => return Err(PyErr::Unsupported),
        };
        let mut db = EntityDb::new(&seed)?;

        let table_ids = section(sections, "TABLES").map(|raw| bind_tables(&version, &mut db, raw)).transpose()?;
        let entity_ids = section(sections, "ENTITIES").map(|raw| bind_entities(&version, &mut db, raw)).transpose()?;
        let block_ids = section(sections, "BLOCKS").map(|raw| bind_entities(&version, &mut db, raw)).transpose()?;
        let object_ids = section(sections, "OBJECTS").map(|raw| bind_objects(&version, &mut db, raw)).transpose()?;

        let entity_types = db.items().map(|(_, id)| db.records[id].entity.dxftype.clone()).collect();
        let doc = DocInfo { dxfversion: version.clone(), entity_types };
        let classes = match section(sections, "CLASSES") {
            Some(raw) => ClassesSection::load(Some(doc), raw.into_iter().map(EntitySource::Items))?,
            None => ClassesSection::new(Some(doc)),
        };

        let mut objects = ObjectsSection::new(&db, object_ids)?;
        db.resolve_xdicts();
        let mut tables = TablesSection::new(&version, db, table_ids)?;
        create_required_block_records(&mut tables)?;
        let blocks = BlocksSection::new(&mut tables, block_ids)?;
        let entities = EntitySection::new(&mut tables, entity_ids)?;

        let mut version = version;
        if version.as_str() < DXF12 {
            version = DXF12.to_string();
        }
        if version == DXF12 {
            tables.create_table_handles()?;
        }
        if version == DXF13 || version == DXF14 {
            return Err(PyErr::Unsupported);
        }

        tables.dimstyle_post_load()?;
        viewport_post_load(&mut tables.db)?;

        let rootdict = objects.rootdict(&mut tables.db)?;
        if tables.db.alive(rootdict)?.entity.dxftype != "DICTIONARY" {
            return Err(PyErr::DxfStructureError);
        }
        objects.setup_object_management_tables(&mut tables.db, rootdict)?;

        let mut drawing = Drawing { version, header, classes, tables, blocks, entities, objects, rootdict, layouts: Vec::new() };
        drawing.load_layouts()?;
        drawing.finalize_setup()?;
        drawing.groups_post_load()?;
        Ok(drawing)
    }

    fn db(&mut self) -> &mut EntityDb {
        &mut self.tables.db
    }

    /// `Layouts.load`.
    fn load_layouts(&mut self) -> Res<()> {
        let dict = required_dict(&mut self.tables.db, self.rootdict, "ACAD_LAYOUT")?;
        let entries = dict_entries(self.db(), dict)?.clone();
        for (name, handle) in entries {
            let Some(object) = self.db().get(&handle).filter(|&id| self.tables.db.records[id].entity.alive) else {
                continue;
            };
            let layout = self.layout_of(object)?;
            self.layouts.push((key(&name), Layout { name: name.clone(), ..layout }));
        }
        if self.layouts.len() < 2 {
            self.restore("Model", MODEL_SPACE_R2000, 0)?;
            self.restore("Layout1", PAPER_SPACE_R2000, 1)?;
        }
        Ok(())
    }

    /// `Layout.__init__`: finds and links the BLOCK_RECORD.
    fn layout_of(&mut self, object: Id) -> Res<Layout> {
        let layout_handle = self.db().handle_of(object)?.ok_or(PyErr::Unsupported)?;
        let name = string_of(self.db().alive(object)?.entity.ns.get("name", json!(null)).map_err(ns_err)?).unwrap_or_default();
        let handle = string_of(self.db().alive(object)?.entity.ns.get("block_record_handle", json!("0")).map_err(ns_err)?)
            .unwrap_or_else(|| "0".into());
        let block_record = match self.db().get(&handle) {
            Some(id) => id,
            None => self.find_layout_block_record(object, &name)?.ok_or(PyErr::DxfStructureError)?,
        };
        if self.db().alive(block_record)?.entity.dxftype != "BLOCK_RECORD" {
            return Err(PyErr::DxfStructureError);
        }
        self.db().set_ns(block_record, "layout", json!(layout_handle))?;
        Ok(Layout { name, object, block_record })
    }

    /// `_find_layout_block_record`.
    fn find_layout_block_record(&mut self, object: Id, name: &str) -> Res<Option<Id>> {
        let records = self.tables.iter_entries(BLOCK_RECORD);
        let mut named = Vec::new();
        for id in records {
            let record_name = string_of(self.db().alive(id)?.entity.ns.attr("name").map_err(ns_err)?).unwrap_or_default();
            named.push((id, record_name.to_lowercase()));
        }
        let found = if name == "Model" {
            named.iter().find(|(_, n)| n == "*model_space").map(|(id, _)| *id)
        } else {
            let paper: Vec<Id> = named.iter().filter(|(_, n)| n.starts_with("*paper_space")).map(|(id, _)| *id).collect();
            let mut found = None;
            for target in [Some(object), None] {
                for &id in &paper {
                    let layout = string_of(self.db().alive(id)?.entity.ns.get("layout", json!("0")).map_err(ns_err)?)
                        .unwrap_or_else(|| "0".into());
                    let owner = self.db().get(&layout);
                    if owner == target {
                        found = Some(id);
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            found
        };
        let Some(record) = found else { return Ok(None) };
        let record_handle = self.db().handle_of(record)?.ok_or(PyErr::Unsupported)?;
        let layout_handle = self.db().handle_of(object)?.ok_or(PyErr::Unsupported)?;
        self.db().set_ns(object, "block_record_handle", json!(record_handle))?;
        self.db().set_ns(record, "layout", json!(layout_handle))?;
        Ok(Some(record))
    }

    /// `Layouts.restore`.
    fn restore(&mut self, name: &str, block_record_name: &str, taborder: i64) -> Res<()> {
        if self.layouts.iter().any(|(k, _)| *k == key(name)) {
            return Ok(());
        }
        let dict = required_dict(&mut self.tables.db, self.rootdict, "ACAD_LAYOUT")?;
        let owner = self.db().handle_of(dict)?.ok_or(PyErr::Unsupported)?;
        let block_layout = self
            .blocks
            .get(&self.tables, &PyVal::Str(block_record_name.into()))?
            .ok_or(PyErr::AttributeError)?;
        let block_record_handle = self.db().handle_of(block_layout)?.ok_or(PyErr::Unsupported)?;
        let object = new_object(
            &mut self.tables.db,
            &mut self.objects,
            "LAYOUT",
            &[("owner", json!(owner)), ("name", json!(name)), ("block_record_handle", json!(block_record_handle)), ("taborder", json!(taborder))],
        )?;
        let layout = self.layout_of(object)?;
        self.repair_owner_tags(&layout)?;
        self.db().set_ns(object, "name", json!(name))?;
        self.db().set_ns(object, "owner", json!(owner))?;
        dict_add(&mut self.tables.db, dict, name, object)?;
        self.layouts.push((key(name), Layout { name: name.to_string(), ..layout }));
        Ok(())
    }

    /// `Layout._repair_owner_tags`.
    fn repair_owner_tags(&mut self, layout: &Layout) -> Res<()> {
        let layout_key = self.db().handle_of(layout.block_record)?.ok_or(PyErr::Unsupported)?;
        let name = string_of(self.db().alive(layout.block_record)?.entity.ns.attr("name").map_err(ns_err)?).unwrap_or_default();
        let paperspace = i64::from(name.to_lowercase() != "*model_space");
        for id in self.db().records[layout.block_record].extra.space.clone() {
            let ns = &self.db().alive(id)?.entity.ns;
            let owner = ns.get("owner", json!(null)).map_err(ns_err)?;
            let flag = ns.get("paperspace", json!(0)).map_err(ns_err)?;
            if owner != json!(layout_key) {
                self.db().set_ns(id, "owner", json!(layout_key))?;
            }
            if flag.as_i64() != Some(paperspace) {
                self.db().set_ns(id, "paperspace", json!(paperspace))?;
            }
        }
        Ok(())
    }

    /// `DXFGroup.post_load_hook` post init command: only entities of a single
    /// valid layout stay in a group.
    fn groups_post_load(&mut self) -> Res<()> {
        let mut layout_keys = Vec::new();
        for (_, layout) in &self.layouts {
            layout_keys.push(self.tables.db.handle_of(layout.block_record)?.ok_or(PyErr::Unsupported)?);
        }
        let groups: Vec<Id> = self
            .tables
            .db
            .items()
            .map(|(_, id)| id)
            .filter(|&id| matches!(self.tables.db.records[id].extra.obj, Some(Obj::Group(_))))
            .collect();
        for id in groups {
            let db = &mut self.tables.db;
            let Some(Obj::Group(handles)) = db.records[id].extra.obj.clone() else { continue };
            let mut owners: Vec<Option<String>> = Vec::new();
            let mut valid = Vec::new();
            for handle in handles {
                let Some(entity) = db.get(&handle).filter(|&e| db.records[e].entity.alive) else { continue };
                let owner = string_of(db.records[entity].entity.ns.get("owner", json!(null)).map_err(ns_err)?);
                let Some(owner_handle) = owner.filter(|o| layout_keys.contains(o)) else { continue };
                let Some(layout) = db.get(&owner_handle).filter(|&l| db.records[l].entity.alive) else { continue };
                if db.records[layout].entity.ns.get("layout", json!("0")).map_err(ns_err)? == json!("0") {
                    continue;
                }
                owners.push(Some(owner_handle));
                valid.push(handle);
            }
            owners.dedup();
            owners.sort();
            owners.dedup();
            if owners.len() > 1 {
                valid.clear();
            }
            db.records[id].extra.obj = Some(Obj::Group(valid));
        }
        self.tables.db.groups_resolved = true;
        self.tables.db.has_doc = true;
        Ok(())
    }

    /// `Drawing._finalize_setup`.
    fn finalize_setup(&mut self) -> Res<()> {
        let root = self.rootdict;
        required_dict(self.db(), root, "ACAD_GROUP")?;

        let materials = required_dict(self.db(), root, "ACAD_MATERIAL")?;
        for name in ["ByBlock", "ByLayer", "Global"] {
            if collection_handle(&mut self.tables.db, materials, name)?.is_none() {
                collection_new(&mut self.tables.db, &mut self.objects, materials, "MATERIAL", name)?;
            }
        }

        let mline_styles = required_dict(self.db(), root, "ACAD_MLINESTYLE")?;
        if collection_handle(&mut self.tables.db, mline_styles, "Standard")?.is_none() {
            let id = collection_new(&mut self.tables.db, &mut self.objects, mline_styles, "MLINESTYLE", "Standard")?;
            let elements = vec![
                [dxf_codec::tag::TagValue::Float(0.5), dxf_codec::tag::TagValue::Int(256), dxf_codec::tag::TagValue::Str("BYLAYER".into())],
                [dxf_codec::tag::TagValue::Float(-0.5), dxf_codec::tag::TagValue::Int(256), dxf_codec::tag::TagValue::Str("BYLAYER".into())],
            ];
            self.db().alive_mut(id)?.extra.obj = Some(Obj::MLine(elements));
        }

        self.set_layer_defaults(materials)?;
        self.create_required_table_entries()?;

        let mleader_styles = required_dict(self.db(), root, "ACAD_MLEADERSTYLE")?;
        if collection_handle(&mut self.tables.db, mleader_styles, "Standard")?.is_none() {
            let id = collection_new(&mut self.tables.db, &mut self.objects, mleader_styles, "MLEADERSTYLE", "Standard")?;
            let style = self.tables.get(STYLE, &PyVal::Str("Standard".into()))?[0];
            let handle = self.db().handle_of(style)?.ok_or(PyErr::Unsupported)?;
            self.db().set_ns(id, "text_style_handle", json!(handle))?;
        }

        for id in self.tables.iter_entries(LAYER) {
            self.tables.set_required_layer_attributes(id)?;
        }
        Ok(())
    }

    /// The handles `Layer.set_required_attributes` reads from the document.
    fn set_layer_defaults(&mut self, materials: Id) -> Res<()> {
        let material = collection_handle(&mut self.tables.db, materials, "Global")?.ok_or(PyErr::DxfKeyError)?;
        let plotstyles = required_dict(&mut self.tables.db, self.rootdict, "ACAD_PLOTSTYLENAME")?;
        let normal = match entry_of(self.db(), plotstyles, "Normal")? {
            Some(handle) => handle,
            None if self.db().records[plotstyles].entity.dxftype == "ACDBDICTIONARYWDFLT" => return Err(PyErr::Unsupported),
            None => return Err(PyErr::DxfKeyError),
        };
        self.tables.layer_defaults = Some((material, normal));
        Ok(())
    }

    /// `Drawing._create_required_table_entries`.
    fn create_required_table_entries(&mut self) -> Res<()> {
        let name = |s: &str| PyVal::Str(s.to_string());
        if !self.tables.has(VPORT, &name("*Active"))? {
            self.tables.new_op(VPORT, &name("*Active"), Vec::new())?;
        }
        for linetype in ["ByBlock", "ByLayer", "Continuous"] {
            if !self.tables.has(LTYPE, &name(linetype))? {
                self.tables.new_op(LTYPE, &name(linetype), Vec::new())?;
            }
        }
        if !self.tables.has(LAYER, &name("0"))? {
            self.tables.new_op(LAYER, &name("0"), Vec::new())?;
        }
        if !self.tables.has(LAYER, &name("Defpoints"))? {
            self.tables.new_op(LAYER, &name("Defpoints"), vec![("plot".into(), PyVal::Int(0))])?;
        } else {
            let id = self.tables.get(LAYER, &name("Defpoints"))?[0];
            self.db().set_ns(id, "plot", json!(0))?;
        }
        if !self.tables.has(STYLE, &name("Standard"))? {
            self.tables.new_op(STYLE, &name("Standard"), Vec::new())?;
        }
        let appid = index_of("APPID").ok_or(PyErr::Unsupported)?;
        if !self.tables.has(appid, &name("ACAD"))? {
            self.tables.new_op(appid, &name("ACAD"), Vec::new())?;
        }
        let dimstyle = index_of("DIMSTYLE").ok_or(PyErr::Unsupported)?;
        if !self.tables.has(dimstyle, &name("Standard"))? {
            self.tables.new_op(dimstyle, &name("Standard"), Vec::new())?;
        }
        Ok(())
    }

    pub fn export_tables(&mut self) -> Res<String> {
        let version = self.version.clone();
        self.tables.export(&version)
    }

    pub fn export_blocks(&mut self) -> Res<String> {
        let mut out = String::new();
        let version = self.version.clone();
        self.blocks.export_dxf(&mut self.tables, &version, &mut out)?;
        Ok(out)
    }

    pub fn export_entities(&mut self) -> Res<String> {
        let mut out = String::new();
        let version = self.version.clone();
        self.entities.export_dxf(&mut self.tables, &version, &mut out)?;
        Ok(out)
    }

    pub fn export_objects(&mut self) -> Res<String> {
        let mut out = String::new();
        let version = self.version.clone();
        self.objects.export_dxf(&mut self.tables.db, &version, &mut out)?;
        Ok(out)
    }
}
