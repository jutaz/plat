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
    /// Raw entities of the ACDSDATA section (only R2013+ files carry one).
    pub acdsdata: Vec<Vec<CompiledItem>>,
    /// Unmanaged sections, stored as raw entities.
    pub stored_sections: Vec<Vec<Vec<CompiledItem>>>,
}

const MANAGED_SECTIONS: [&str; 7] = ["HEADER", "CLASSES", "TABLES", "BLOCKS", "ENTITIES", "OBJECTS", "ACDSDATA"];
const CODEPAGES: [&str; 14] = ["874", "932", "936", "949", "950", "1250", "1251", "1252", "1253", "1254", "1255", "1256", "1257", "1258"];
const FIXED_JULIAN_DATE: f64 = 2451545.0;
const CONST_GUID: &str = "{00000000-0000-0000-0000-000000000000}";
pub(crate) const CONST_MARKER_STRING: &str = "0.0 @ 2000-01-01T00:00:00.000000+00:00";
pub(crate) const EZDXF_META: &str = "EZDXF_META";
pub(crate) const WRITTEN_BY_EZDXF: &str = "WRITTEN_BY_EZDXF";

fn acad_maint_ver(version: &str) -> i64 {
    match version {
        "AC1015" => 6,
        "AC1018" => 0,
        "AC1021" => 25,
        "AC1024" => 6,
        "AC1027" => 105,
        "AC1032" => 4,
        _ => 0,
    }
}

/// `tocodepage(toencoding(codepage))`.
fn normalized_codepage(dxfcodepage: &str) -> String {
    let number = CODEPAGES.iter().find(|cp| dxfcodepage.ends_with(**cp)).copied().unwrap_or("1252");
    format!("ANSI_{number}")
}

fn split_all(sources: Vec<Vec<CompiledItem>>) -> Res<Vec<XTags>> {
    sources.into_iter().map(|items| Ok(XTags::split(items)?)).collect()
}

pub fn section(sections: &Sections, name: &str) -> Option<Vec<Vec<CompiledItem>>> {
    sections.iter().find(|(n, _)| n == name).map(|(_, e)| e.clone())
}

fn take_section(sections: &mut Sections, name: &str) -> Option<Vec<Vec<CompiledItem>>> {
    sections.iter_mut().find(|(n, _)| n == name).map(|(_, e)| std::mem::take(e))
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
    for items in raw {
        let t = &XTags::split(items)?;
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
pub(crate) fn required_dict(db: &mut EntityDb, rootdict: Id, name: &str) -> Res<Id> {
    let Some(handle) = entry_of(db, rootdict, name)? else {
        return Err(PyErr::Unsupported);
    };
    match db.get(&handle).filter(|&id| db.records[id].entity.alive) {
        Some(id) if matches!(db.records[id].extra.obj, Some(Obj::Dict { .. })) => Ok(id),
        _ => Err(PyErr::DxfStructureError),
    }
}

pub fn required_dict_pub(db: &mut EntityDb, rootdict: Id, name: &str) -> Res<Id> {
    required_dict(db, rootdict, name)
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
        Self::load_owned(sections)
    }

    pub fn load_sections(sections: &Sections) -> Res<Drawing> {
        Self::load_owned(sections.clone())
    }

    /// Consumes the raw sections as they are bound, so the raw tags and the
    /// records never coexist.
    fn load_owned(mut sections: Sections) -> Res<Drawing> {
        let sections = &mut sections;
        let header_entities = take_section(sections, "HEADER").unwrap_or_default();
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

        let table_ids = take_section(sections, "TABLES").map(|raw| bind_tables(&version, &mut db, raw)).transpose()?;
        let entity_ids = take_section(sections, "ENTITIES").map(|raw| bind_entities(&version, &mut db, raw)).transpose()?;
        let block_ids = take_section(sections, "BLOCKS").map(|raw| bind_entities(&version, &mut db, raw)).transpose()?;
        let object_ids = take_section(sections, "OBJECTS").map(|raw| bind_objects(&version, &mut db, raw)).transpose()?;

        let entity_types = db.items().map(|(_, id)| db.records[id].entity.dxftype.clone()).collect();
        let doc = DocInfo { dxfversion: version.clone(), entity_types };
        let classes = match take_section(sections, "CLASSES") {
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
        crate::entities::mtext_post_load(&mut tables.db, &version)?;

        let rootdict = objects.rootdict(&mut tables.db)?;
        if tables.db.alive(rootdict)?.entity.dxftype != "DICTIONARY" {
            return Err(PyErr::DxfStructureError);
        }
        objects.setup_object_management_tables(&mut tables.db, rootdict)?;

        let mut drawing = Drawing {
            version,
            header,
            classes,
            tables,
            blocks,
            entities,
            objects,
            rootdict,
            layouts: Vec::new(),
            acdsdata: take_section(sections, "ACDSDATA").unwrap_or_default().into_iter().collect(),
            stored_sections: sections.iter().filter(|(name, _)| !MANAGED_SECTIONS.contains(&name.as_str()) && name != "THUMBNAILIMAGE").map(|(_, e)| e.clone()).collect(),
        };
        drawing.load_layouts()?;
        drawing.finalize_setup()?;
        drawing.groups_post_load()?;
        Ok(drawing)
    }

    pub(crate) fn db(&mut self) -> &mut EntityDb {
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
    pub(crate) fn layout_of(&mut self, object: Id) -> Res<Layout> {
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
    pub(crate) fn restore(&mut self, name: &str, block_record_name: &str, taborder: i64) -> Res<()> {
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
    pub(crate) fn groups_post_load(&mut self) -> Res<()> {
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
    pub(crate) fn finalize_setup(&mut self) -> Res<()> {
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

    pub(crate) fn layout_object(&self, pick: impl Fn(&Layout) -> bool) -> Option<Id> {
        self.layouts.iter().map(|(_, l)| l).find(|l| pick(l)).map(|l| l.object)
    }

    pub(crate) fn layout_point(&mut self, object: Id, key: &str) -> Res<PyVal> {
        let Value::Array(coords) = self.db().alive(object)?.entity.ns.attr(key).map_err(ns_err)? else {
            return Err(PyErr::Unsupported);
        };
        let floats = coords.iter().map(|c| c.as_f64().map(PyVal::Float).ok_or(PyErr::Unsupported)).collect::<Res<Vec<_>>>()?;
        Ok(PyVal::Tuple(floats))
    }

    pub(crate) fn active_layout_object(&mut self) -> Res<Id> {
        for (_, layout) in self.layouts.clone() {
            let name = self.db().alive(layout.block_record)?.entity.ns.attr("name").map_err(ns_err)?;
            if name.as_str().is_some_and(|n| n.to_lowercase() == "*paper_space") {
                return Ok(layout.object);
            }
        }
        Err(PyErr::DxfStructureError)
    }

    /// `R12MetaData.__setitem__`: all pairs live as XDATA of the modelspace BLOCK.
    fn update_r12_metadata(&mut self, meta_key: &str, marker: &str) -> Res<()> {
        use dxf_codec::tag::{DxfTag, TagValue};
        let model = self.layout_object(|l| l.name.to_uppercase() == "MODEL").ok_or(PyErr::Unsupported)?;
        let record = self.layouts.iter().map(|(_, l)| l).find(|l| l.object == model).ok_or(PyErr::Unsupported)?.block_record;
        let block = self.db().alive(record)?.extra.block.ok_or(PyErr::Unsupported)?;
        let text = |value: &str| CompiledItem::Tag(DxfTag::new(1000, TagValue::Str(value.to_string())));
        let mut pairs: Vec<(String, String)> = Vec::new();
        if let Some((_, group)) = self.db().alive(block)?.entity.xdata.iter().find(|(appid, _)| appid == "EZDXF") {
            let values: Vec<&CompiledItem> = group.iter().skip(1).collect();
            let mut index = 0;
            while index + 1 < values.len() {
                let (CompiledItem::Tag(k), CompiledItem::Tag(v)) = (values[index], values[index + 1]) else { return Err(PyErr::Unsupported) };
                let (TagValue::Str(k), TagValue::Str(v)) = (&k.value, &v.value) else { return Err(PyErr::Unsupported) };
                pairs.push((k.clone(), v.clone()));
                index += 2;
            }
        }
        match pairs.iter_mut().find(|(k, _)| k == meta_key) {
            Some(slot) => slot.1 = marker.to_string(),
            None => pairs.push((meta_key.to_string(), marker.to_string())),
        }
        let mut group = vec![CompiledItem::Tag(DxfTag::new(1001, TagValue::Str("EZDXF".into())))];
        for (k, v) in &pairs {
            group.push(text(k));
            group.push(text(v));
        }
        let entity = &mut self.db().alive_mut(block)?.entity;
        match entity.xdata.iter_mut().find(|(appid, _)| appid == "EZDXF") {
            Some(slot) => slot.1 = group,
            None => entity.xdata.push(("EZDXF".into(), group)),
        }
        Ok(())
    }

    /// `R2000MetaData.__setitem__` for the WRITTEN_BY_EZDXF marker.
    pub(crate) fn set_ezdxf_metadata(&mut self, meta_key: &str, marker: &str) -> Res<()> {
        if self.version.as_str() <= DXF12 {
            return self.update_r12_metadata(meta_key, marker);
        }
        let root = self.rootdict;
        let existing = entry_of(self.db(), root, EZDXF_META)?.and_then(|h| self.tables.db.get(&h)).filter(|&id| self.tables.db.records[id].entity.alive);
        let meta = match existing {
            Some(id) if matches!(self.tables.db.records[id].extra.obj, Some(Obj::Dict { .. })) => id,
            Some(_) => return Err(PyErr::DxfStructureError),
            None => {
                let owner = self.db().handle_of(root)?.ok_or(PyErr::Unsupported)?;
                let id = new_object(&mut self.tables.db, &mut self.objects, "DICTIONARY", &[("owner", json!(owner)), ("hard_owned", json!(true))])?;
                dict_add(&mut self.tables.db, root, EZDXF_META, id)?;
                id
            }
        };
        let var = entry_of(self.db(), meta, meta_key)?;
        if let Some(var) = var {
            let id = self.db().get(&var).ok_or(PyErr::Unsupported)?;
            return self.db().set_ns(id, "value", json!(marker));
        }
        let owner = self.db().handle_of(meta)?.ok_or(PyErr::Unsupported)?;
        let id = new_object(&mut self.tables.db, &mut self.objects, "DICTIONARYVAR", &[("owner", json!(owner)), ("value", json!(marker))])?;
        dict_add(&mut self.tables.db, meta, meta_key, id)
    }

    /// `Drawing.update_all` with `options.write_fixed_meta_data_for_testing`.
    pub fn update_all_fixed(&mut self) -> Res<()> {
        let version = self.version.clone();
        let r12 = version.as_str() <= DXF12;
        if !r12 {
            self.refresh_class_doc();
            self.classes.add_required_classes(&version);
        }

        let appid = index_of("APPID").ok_or(PyErr::Unsupported)?;
        for name in ["HATCHBACKGROUNDCOLOR", "EZDXF"] {
            let name = PyVal::Str(name.to_string());
            if !self.tables.has(appid, &name)? {
                self.tables.new_op(appid, &name, vec![("flags".into(), PyVal::Int(0))])?;
            }
        }

        self.update_header_and_layout_vars(&version)?;
        Ok(())
    }

    fn update_header_and_layout_vars(&mut self, version: &str) -> Res<()> {
        let current = match self.header.get("$CMATERIAL", PyVal::None) {
            PyVal::Str(handle) => self.db().get(&handle).filter(|&id| self.tables.db.records[id].entity.alive),
            _ => None,
        };
        if current.is_none_or(|id| self.tables.db.records[id].entity.dxftype != "MATERIAL") {
            let root = self.rootdict;
            let materials = required_dict(self.db(), root, "ACAD_MATERIAL")?;
            let mut handle = "0".to_string();
            for name in ["ByLayer", "Global"] {
                if let Some(h) = collection_handle(self.db(), materials, name)? {
                    handle = h;
                    break;
                }
            }
            self.header.set_item("$CMATERIAL", &PyVal::Str(handle))?;
        }
        self.header.set_item("$ACADMAINTVER", &PyVal::Int(acad_maint_ver(version)))?;

        let model = self.layout_object(|l| l.name.to_uppercase() == "MODEL").ok_or(PyErr::Unsupported)?;
        let active = self.active_layout_object()?;
        let (extmin, extmax) = (self.layout_point(model, "extmin")?, self.layout_point(model, "extmax")?);
        let is_set = |p: &PyVal| matches!(p, PyVal::Tuple(c) if c.iter().any(|v| *v != PyVal::Float(0.0)));
        if is_set(&extmin) && is_set(&extmax) {
            self.header.set_item("$EXTMIN", &extmin)?;
            self.header.set_item("$EXTMAX", &extmax)?;
        }
        for (name, key, object) in [("$PEXTMIN", "extmin", active), ("$PEXTMAX", "extmax", active)] {
            let value = self.layout_point(object, key)?;
            self.header.set_item(name, &value)?;
        }
        for (name, key, object) in [("$LIMMIN", "limmin", model), ("$LIMMAX", "limmax", model), ("$PLIMMIN", "limmin", active), ("$PLIMMAX", "limmax", active)] {
            let value = self.layout_point(object, key)?;
            self.header.set_item(name, &value)?;
        }

        self.set_ezdxf_metadata(WRITTEN_BY_EZDXF, CONST_MARKER_STRING)?;
        self.update_header_metadata()
    }

    fn update_header_metadata(&mut self) -> Res<()> {
        for name in ["$TDCREATE", "$TDUCREATE", "$TDUPDATE", "$TDUUPDATE"] {
            self.header.set_item(name, &PyVal::Float(FIXED_JULIAN_DATE))?;
        }
        self.header.set_item("$VERSIONGUID", &PyVal::Str(CONST_GUID.into()))?;
        self.header.set_item("$FINGERPRINTGUID", &PyVal::Str(CONST_GUID.into()))?;
        let seed = self.db().seed_str();
        self.header.set_item("$HANDSEED", &PyVal::Str(seed))?;
        let codepage = match self.header.get("$DWGCODEPAGE", PyVal::Str("ANSI_1252".into())) {
            PyVal::Str(s) => s,
            _ => return Err(PyErr::Unsupported),
        };
        self.header.set_item("$DWGCODEPAGE", &PyVal::Str(normalized_codepage(&codepage)))?;
        Ok(())
    }

    fn refresh_class_doc(&mut self) {
        let entity_types = self.tables.db.items().filter(|&(_, id)| self.tables.db.records[id].entity.alive).map(|(_, id)| self.tables.db.records[id].entity.dxftype.clone()).collect();
        if let Some(doc) = self.classes.doc.as_mut() {
            doc.entity_types = entity_types;
        }
    }

    /// `Drawing.write` for ASCII DXF R2000+ with fixed metadata.
    pub fn write_string(&mut self) -> Res<String> {
        let version = self.version.clone();
        let handles = version.as_str() > DXF12 || matches!(self.header.get("$HANDLING", PyVal::Int(0)), PyVal::Int(n) if n != 0);
        self.tables.db.write_handles = handles;
        self.update_all_fixed()?;
        let mut out = self.header.export_dxf(&version, handles)?;
        if version.as_str() > DXF12 {
            out.push_str(&self.classes.export_dxf(&version)?);
        }
        out.push_str(&self.export_tables()?);
        out.push_str(&self.export_blocks()?);
        out.push_str(&self.export_entities()?);
        if version.as_str() > DXF12 {
            out.push_str(&self.export_objects()?);
        }
        let has_records = self.acdsdata.iter().any(|e| matches!(e.first(), Some(CompiledItem::Tag(t)) if matches!(&t.value, dxf_codec::tag::TagValue::Str(s) if s == "ACDSRECORD")));
        if !self.acdsdata.is_empty() && has_records {
            for entity in &self.acdsdata {
                out.push_str(&dxf_codec::text::write_items(entity));
            }
            out.push_str("  0\nENDSEC\n");
        }
        for section in &self.stored_sections {
            for entity in section {
                out.push_str(&dxf_codec::text::write_items(entity));
            }
            out.push_str("  0\nENDSEC\n");
        }
        out.push_str("  0\nEOF\n");
        Ok(out)
    }

    pub fn export_tables(&mut self) -> Res<String> {
        let version = self.version.clone();
        if version.as_str() <= DXF12 {
            return self.tables.export(&version);
        }
        let saved = self.dimstyle_arrows_to_blocks()?;
        let result = self.tables.export(&version);
        self.dimstyle_arrows_restore(saved)?;
        result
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
