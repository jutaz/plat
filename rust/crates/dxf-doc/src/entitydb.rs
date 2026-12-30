//! Entity database mirroring `src/ezdxf/entitydb.py`, plus the record type
//! shared by the TABLES section: a generic [`Entity`] with its kind and the
//! few document-level extras (LTYPE pattern, unresolved extension dict).

use crate::pyval::PyErr;
use dxf_codec::pynum::py_strip;
use dxf_codec::text::CompiledItem;
use dxf_entity::entity::Entity;
use dxf_entity::ns::NsError;
use serde_json::Value;
use std::collections::HashMap;

pub type Id = usize;
pub type Res<T> = Result<T, PyErr>;

/// `DATABASE_EXCLUDE` of `entitydb.py`: never get a handle assigned.
const DATABASE_EXCLUDE: [&str; 8] = [
    "SECTION", "ENDSEC", "EOF", "TABLE", "ENDTAB", "CLASS", "ACDSRECORD", "ACDSSCHEMA",
];

fn hard_owned(entity: &Entity) -> bool {
    match entity.ns.attr("hard_owned") {
        Ok(Value::Bool(b)) => b,
        Ok(Value::Number(n)) => n.as_i64().is_some_and(|n| n != 0),
        _ => false,
    }
}

pub fn ns_err(e: NsError) -> PyErr {
    match e {
        NsError::Attribute => PyErr::DxfAttributeError,
        NsError::DxfValue => PyErr::DxfValueError,
        NsError::Value => PyErr::ValueError,
        NsError::Type => PyErr::TypeError,
    }
}

/// Python `int(text, 16)`, saturating instead of growing beyond `i128`.
pub fn parse_hex_py(text: &str) -> Option<i128> {
    let trimmed = py_strip(text);
    let (negative, rest) = match trimmed.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let (rest, prefixed) = match rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        Some(r) => (r, true),
        None => (rest, false),
    };
    let mut chars = rest.chars().peekable();
    if prefixed && chars.peek() == Some(&'_') {
        chars.next();
    }
    let mut acc: u128 = 0;
    let mut digits = 0;
    let mut after_underscore = false;
    for c in chars {
        if c == '_' {
            if digits == 0 || after_underscore {
                return None;
            }
            after_underscore = true;
            continue;
        }
        let d = c.to_digit(16)?;
        acc = acc.saturating_mul(16).saturating_add(d as u128);
        digits += 1;
        after_underscore = false;
    }
    if digits == 0 || after_underscore {
        return None;
    }
    let magnitude = acc.min(i128::MAX as u128) as i128;
    Some(if negative { -magnitude } else { magnitude })
}

/// `HandleGenerator`: uppercase hex counter, at least 1.
#[derive(Debug, Clone)]
pub struct HandleGenerator(u128);

impl HandleGenerator {
    pub fn from_seed(seed: &str) -> Res<Self> {
        let value = parse_hex_py(seed).ok_or(PyErr::ValueError)?;
        Ok(Self(value.max(1) as u128))
    }

    pub fn peek(&self) -> String {
        format!("{:X}", self.0)
    }

    pub fn next(&mut self) -> String {
        let handle = self.peek();
        self.0 = self.0.saturating_add(1);
        handle
    }
}

/// Insertion-ordered map with Python dict semantics: replacing keeps the
/// position, delete-then-insert appends.
#[derive(Debug, Clone)]
pub struct OrdMap<V> {
    slots: Vec<Option<(String, V)>>,
    index: HashMap<String, usize>,
}

impl<V> Default for OrdMap<V> {
    fn default() -> Self {
        Self { slots: Vec::new(), index: HashMap::new() }
    }
}

impl<V> OrdMap<V> {
    pub fn insert(&mut self, key: String, value: V) {
        match self.index.get(&key) {
            Some(&slot) => self.slots[slot] = Some((key, value)),
            None => {
                self.index.insert(key.clone(), self.slots.len());
                self.slots.push(Some((key, value)));
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&V> {
        let slot = *self.index.get(key)?;
        self.slots[slot].as_ref().map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        let slot = *self.index.get(key)?;
        self.slots[slot].as_mut().map(|(_, v)| v)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    pub fn remove(&mut self, key: &str) -> Option<V> {
        let slot = self.index.remove(key)?;
        self.slots[slot].take().map(|(_, v)| v)
    }

    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.index.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.slots.iter().flatten().map(|(k, v)| (k, v))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One of the nine table entry types.
    Entry,
    /// `TABLE` head.
    Head,
    /// Anything else loaded from the TABLES section (generic storage).
    Foreign,
    /// Graphic entity (or BLOCK/ENDBLK) loaded through `entities`.
    Gfx,
    /// DXF object of the OBJECTS section (typed or tag storage).
    Object,
}

/// `MLineVertex`: geometry and line/fill parametrization of one MLINE vertex.
#[derive(Debug, Clone)]
pub struct MlineVertex {
    pub location: [f64; 3],
    pub line_direction: [f64; 3],
    pub miter_direction: [f64; 3],
    pub line_params: Vec<Vec<f64>>,
    pub fill_params: Vec<Vec<f64>>,
}

impl Default for MlineVertex {
    fn default() -> Self {
        Self {
            location: [0.0; 3],
            line_direction: [1.0, 0.0, 0.0],
            miter_direction: [0.0, 1.0, 0.0],
            line_params: Vec::new(),
            fill_params: Vec::new(),
        }
    }
}

/// Links between records that Python keeps as object references.
#[derive(Debug, Clone, Default)]
pub struct Extra {
    /// BLOCK_RECORD: the BLOCK / ENDBLK entities.
    pub block: Option<Id>,
    pub endblk: Option<Id>,
    /// BLOCK_RECORD: the entity space.
    pub space: Vec<Id>,
    /// BLOCK_RECORD: a `BlockLayout` exists.
    pub has_layout: bool,
    /// Linked entities (INSERT/POLYLINE): attached ATTRIB/VERTEX entities.
    pub subs: Vec<Id>,
    pub seqend: Option<Id>,
    /// LWPOLYLINE: packed vertices `[x, y, start_width, end_width, bulge]`.
    pub lw: Vec<[f64; 5]>,
    /// IMAGE, WIPEOUT: the boundary path in pixel coordinates.
    pub boundary: Vec<[f64; 2]>,
    /// SPLINE: fit/control points, knots and weights.
    pub spline: Option<SplineData>,
    /// BODY, REGION, 3DSOLID, SURFACE: the decoded SAT lines.
    pub sat: Vec<String>,
    /// The document version is R2013+: the ACIS data lives in ACDSDATA.
    pub binary_doc: bool,
    /// BODY family: `preprocess_export` found no ACIS data, skip the export.
    pub acis_skip: bool,
    /// LEADER vertices as loaded (2 or 3 components).
    pub vertices: Vec<Vec<f64>>,
    /// OLE2FRAME, ACAD_PROXY_ENTITY: the tags of subclass 2 as they are.
    pub raw: Option<Vec<dxf_codec::text::CompiledItem>>,
    /// Transformation matrices of the SURFACE subclasses in load order.
    pub matrices: Vec<[f64; 16]>,
    /// MLINE vertices.
    pub mline: Vec<MlineVertex>,
    pub mleader: Option<Box<crate::mleader::MLeader>>,
    /// MESH data.
    pub mesh: Option<MeshData>,
    /// MTEXT: the content (`MText.text`), stored with escaped line endings.
    pub text: Option<String>,
    /// DXFGraphic: the proxy graphic data (group code 310), joined.
    pub proxy_graphic: Option<Vec<u8>>,
    /// MTEXT: the column definition of an embedded object.
    pub columns: Option<MColumns>,
    /// ATTRIB/ATTDEF: the `AcDbXrecord` subclass tags.
    pub xrecord: Option<Vec<CompiledItem>>,
    /// ATTRIB/ATTDEF: the embedded MTEXT object.
    pub embedded: Option<Embedded>,
    /// VIEWPORT: frozen layers (raw handles until resolved, names at R12).
    pub frozen: Vec<String>,
    /// HATCH: boundary paths, pattern, gradient and seeds.
    pub hatch: Option<crate::hatch::Hatch>,
    /// OBJECTS section: state of dictionaries, XRECORDs and tag storage.
    pub obj: Option<Obj>,
    /// Resolved extension dictionary (`ExtensionDict._xdict` as `Dictionary`).
    /// `Record.xdict` mirrors its handle, `None` while the dictionary is a
    /// virtual copy.
    pub xdict: Option<Id>,
    /// DICTIONARY copy: the not yet bound copies of the hard owned entries.
    pub children: Vec<(String, Id)>,
    /// ACDBDICTIONARYWDFLT: `DictionaryWithDefault._default`.
    pub dict_default: Option<Id>,
}

/// `Extra` allocated on first write: most records (LINE, table entries) carry
/// none of it, and `Extra` is over a kilobyte inline.
#[derive(Debug, Clone, Default)]
pub struct ExtraBox(Option<Box<Extra>>);

struct EmptyExtra(Extra);

// SAFETY: the shared instance is empty and only ever read.
unsafe impl Sync for EmptyExtra {}
unsafe impl Send for EmptyExtra {}

static EMPTY_EXTRA: std::sync::OnceLock<EmptyExtra> = std::sync::OnceLock::new();

impl ExtraBox {
    pub fn into_inner(self) -> Extra {
        self.0.map(|extra| *extra).unwrap_or_default()
    }
}

impl From<Extra> for ExtraBox {
    fn from(extra: Extra) -> Self {
        Self(Some(Box::new(extra)))
    }
}

impl std::ops::Deref for ExtraBox {
    type Target = Extra;

    fn deref(&self) -> &Extra {
        match &self.0 {
            Some(extra) => extra,
            None => &EMPTY_EXTRA.get_or_init(|| EmptyExtra(Extra::default())).0,
        }
    }
}

impl std::ops::DerefMut for ExtraBox {
    fn deref_mut(&mut self) -> &mut Extra {
        self.0.get_or_insert_with(Default::default)
    }
}

#[derive(Debug, Clone, Default)]
pub struct SplineData {
    pub fit_points: Vec<[f64; 3]>,
    pub control_points: Vec<[f64; 3]>,
    pub knots: Vec<f64>,
    pub weights: Vec<f64>,
}

/// MESH: vertices, faces, edge indices and (single precision) creases.
#[derive(Debug, Clone, Default)]
pub struct MeshData {
    pub vertices: Vec<[f64; 3]>,
    pub faces: Vec<Vec<i64>>,
    pub edges: Vec<i64>,
    pub creases: Vec<f32>,
}

/// State of an OBJECTS section entry beyond its namespace.
#[derive(Debug, Clone)]
pub enum Obj {
    /// `Dictionary`: entries as (key, unresolved handle), the loaded value code.
    Dict { entries: Vec<(String, String)>, value_code: i32 },
    /// `XRecord.tags` after the cloning tag.
    Xrecord(Vec<CompiledItem>),
    /// `DXFTagStorage`: subclasses after the base class, embedded objects.
    Storage { subclasses: Vec<Vec<CompiledItem>>, embedded: Option<Vec<Vec<CompiledItem>>> },
    /// `SortEntsTable.table`: entity handle -> sort handle.
    Sort(Vec<(String, String)>),
    /// `IDBuffer.handles` (FIELDLIST).
    Handles(Vec<String>),
    /// `MLineStyleElements`: (offset, color, linetype).
    MLine(Vec<[dxf_codec::tag::TagValue; 3]>),
    /// `Material` mapper matrices in `MATERIAL_MATRIX_CODES` order.
    Material(Vec<Option<Vec<f64>>>),
    /// `VisualStyle.acad_xdata`: the tags behind the 291 tag.
    VStyle(Vec<CompiledItem>),
    /// `DXFGroup._handles` in load order.
    Group(Vec<String>),
    /// `SpatialFilter` boundary and the first 12 values of both matrices.
    Spatial { vertices: Vec<[f64; 2]>, inverse: [f64; 12], transform: [f64; 12] },
    /// `VBAProject.data`.
    Bytes(Vec<u8>),
    /// `GeoData` definition string, mesh vertices and faces.
    Geo { csd: String, source: Vec<[f64; 2]>, target: Vec<[f64; 2]>, faces: Vec<Vec<i64>> },
}

/// `MTextColumns` of an MTEXT loaded from an embedded object (R2018).
#[derive(Debug, Clone, Default)]
pub struct MColumns {
    pub column_type: i64,
    pub count: i64,
    pub auto_height: bool,
    pub reversed_column_flow: bool,
    pub defined_height: f64,
    pub width: f64,
    pub gutter_width: f64,
    pub total_width: f64,
    pub total_height: f64,
    pub heights: Vec<f64>,
    /// Handles of the linked R2000 column MTEXTs until `link_columns` ran.
    pub linked_handles: Option<Vec<String>>,
    /// The linked R2000 column MTEXT entities (`MTextColumns.linked_columns`).
    pub linked: Vec<Id>,
}

/// `EmbeddedMText`: the AcDbMText attributes and the content.
#[derive(Debug, Clone)]
pub struct Embedded {
    pub ns: dxf_entity::ns::Namespace,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Record {
    pub kind: Kind,
    pub entity: Entity,
    /// LTYPE pattern tags.
    pub pattern: Option<Vec<CompiledItem>>,
    /// Unresolved extension dictionary handle.
    pub xdict: Option<String>,
    /// Base class tags, kept for `SECTION` heads.
    pub base: Vec<CompiledItem>,
    pub extra: ExtraBox,
}

#[derive(Debug, Clone)]
pub struct EntityDb {
    pub records: Vec<Record>,
    handles: HandleGenerator,
    map: OrdMap<Id>,
    /// Lower-cased layer name -> layer handle, filled by the exporter for the
    /// entities that resolve layer names (`doc.layers.get(name)`).
    pub layer_handles: HashMap<String, String>,
    /// `Drawing._2nd_loading_stage` ran: extension dicts are resolved.
    pub xdicts_resolved: bool,
    /// The GROUP entities are filtered against the layouts (post init commands).
    pub groups_resolved: bool,
    /// A real `Drawing` owns the database (`doc.acdsdata` exists).
    pub has_doc: bool,
    /// `TagWriter.write_handles`; only DXF R12 can switch handles off.
    pub write_handles: bool,
    /// Objects bound by `factory.bind` that `doc.objects.add_object` has to
    /// append to the OBJECTS section (drained by the owner of the section).
    pub pending_objects: Vec<Id>,
}

impl EntityDb {
    pub fn new(seed: &str) -> Res<Self> {
        Ok(Self { records: Vec::new(), handles: HandleGenerator::from_seed(seed)?, map: OrdMap::default(), layer_handles: HashMap::new(), xdicts_resolved: false, groups_resolved: false, has_doc: false, write_handles: true, pending_objects: Vec::new() })
    }

    pub fn push(&mut self, record: Record) -> Id {
        self.records.push(record);
        self.records.len() - 1
    }

    /// Attribute access on a destroyed entity raises `AttributeError`.
    pub fn alive(&self, id: Id) -> Res<&Record> {
        let record = &self.records[id];
        if record.entity.alive {
            Ok(record)
        } else {
            Err(PyErr::AttributeError)
        }
    }

    pub fn alive_mut(&mut self, id: Id) -> Res<&mut Record> {
        let record = &mut self.records[id];
        if record.entity.alive {
            Ok(record)
        } else {
            Err(PyErr::AttributeError)
        }
    }

    pub fn handle_of(&self, id: Id) -> Res<Option<String>> {
        match self.alive(id)?.entity.ns.attr("handle").map_err(ns_err)? {
            Value::Null => Ok(None),
            Value::String(s) => Ok(Some(s)),
            _ => Err(PyErr::Unsupported),
        }
    }

    pub fn set_ns(&mut self, id: Id, key: &str, value: Value) -> Res<()> {
        self.alive_mut(id)?.entity.ns.set(key, value).map_err(ns_err)
    }

    pub fn seed_str(&self) -> String {
        self.handles.peek()
    }

    pub fn next_handle(&mut self) -> String {
        loop {
            let handle = self.handles.next();
            if !self.map.contains(&handle) {
                return handle;
            }
        }
    }

    pub fn map_len(&self) -> usize {
        self.map.len()
    }

    /// `EntityDB.get(handle)`: no alive filter.
    pub fn get(&self, handle: &str) -> Option<Id> {
        self.map.get(handle).copied()
    }

    pub fn set_item(&mut self, handle: String, id: Id) -> Res<()> {
        if !self.records[id].entity.alive {
            return Err(PyErr::AssertionError);
        }
        if handle == "0" || parse_hex_py(&handle).is_none() {
            return Err(PyErr::ValueError);
        }
        self.map.insert(handle, id);
        Ok(())
    }

    /// `EntityDB.add`.
    pub fn add(&mut self, id: Id) -> Res<()> {
        if !self.records[id].entity.alive {
            return Err(PyErr::AssertionError);
        }
        let excluded = DATABASE_EXCLUDE.contains(&self.records[id].entity.dxftype.as_str());
        let handle = self.handle_of(id)?;
        if excluded {
            if let Some(handle) = handle {
                self.set_item(handle, id)?;
            }
            return Ok(());
        }
        let handle = match handle {
            Some(h) => h,
            None => {
                let h = self.next_handle();
                self.set_ns(id, "handle", Value::String(h.clone()))?;
                // update_handle touches the extension dict.
                if let Some(dict) = self.records[id].extra.xdict {
                    self.set_ns(dict, "owner", Value::String(h.clone()))?;
                } else if self.records[id].xdict.is_some() {
                    return Err(PyErr::AssertionError);
                }
                h
            }
        };
        self.set_item(handle, id)
    }

    /// `ExtensionDict.load_resources` for every entity: a handle without an
    /// entity in the database destroys the extension dict reference.
    pub fn resolve_xdicts(&mut self) {
        for id in 0..self.records.len() {
            let Some(handle) = self.records[id].xdict.clone() else { continue };
            match self.get(&handle) {
                Some(dict_id) if self.records[dict_id].entity.alive => {
                    self.records[id].extra.xdict = Some(dict_id);
                }
                _ => {
                    self.records[id].xdict = None;
                }
            }
        }
        self.xdicts_resolved = true;
    }

    /// `has_extension_dict` plus `ExtensionDict.export_dxf`. Before the second
    /// loading stage the handle is unresolved and the export asserts.
    pub fn write_xdict(&self, id: Id, out: &mut String) -> Res<()> {
        if let Some(dict) = self.records[id].extra.xdict {
            if !self.records[dict].entity.alive {
                return Ok(());
            }
            let handle = self.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
            out.push_str(&format!("102\n{{ACAD_XDICTIONARY\n360\n{handle}\n102\n}}\n"));
            return Ok(());
        }
        let Some(handle) = &self.records[id].xdict else { return Ok(()) };
        if !self.xdicts_resolved {
            return Err(PyErr::AssertionError);
        }
        let alive = self.get(handle).is_some_and(|d| self.records[d].entity.alive);
        if !alive {
            return Ok(());
        }
        out.push_str(&format!("102\n{{ACAD_XDICTIONARY\n360\n{handle}\n102\n}}\n"));
        Ok(())
    }

    /// `EntityDB.reset_handle`: false when the handle is taken.
    pub fn reset_handle(&mut self, id: Id, handle: &str) -> Res<bool> {
        if self.map.contains(handle) {
            return Ok(false);
        }
        if let Some(old) = self.handle_of(id)? {
            self.map.remove(&old);
        }
        self.set_ns(id, "handle", Value::String(handle.to_string()))?;
        self.add(id)?;
        Ok(true)
    }

    /// `EntityDB.delete_entity`.
    pub fn delete_entity(&mut self, id: Id) -> Res<()> {
        if !self.records[id].entity.alive {
            return Ok(());
        }
        let handle = self.handle_of(id)?.ok_or(PyErr::KeyError)?;
        self.map.remove(&handle).ok_or(PyErr::KeyError)?;
        self.destroy_tree(id);
        Ok(())
    }

    /// `DXFEntity.destroy` including the cascade of BLOCK_RECORD (block,
    /// endblk, entity space) and linked entities (subs, seqend).
    pub fn destroy_tree(&mut self, id: Id) {
        if !self.records[id].entity.alive {
            return;
        }
        let extra = std::mem::take(&mut self.records[id].extra);
        if let Some(dict) = extra.xdict {
            self.destroy_xdict(dict);
        }
        let record = &mut self.records[id];
        record.entity.destroy();
        record.pattern = None;
        record.xdict = None;
        let columns = extra.columns.iter().flat_map(|c| c.linked.iter().copied());
        let children = extra
            .subs
            .iter()
            .copied()
            .chain(columns)
            .chain(extra.seqend)
            .chain(extra.block)
            .chain(extra.endblk)
            .chain(extra.space.iter().copied());
        for child in children.collect::<Vec<_>>() {
            self.destroy_tree(child);
        }
    }

    /// `ExtensionDict.destroy`: a hard owner deletes its entries from the
    /// database, the dictionary itself stays in the database.
    pub(crate) fn destroy_xdict(&mut self, dict: Id) {
        if !self.records[dict].entity.alive {
            return;
        }
        if hard_owned(&self.records[dict].entity) {
            if let Some(Obj::Dict { entries, .. }) = self.records[dict].extra.obj.clone() {
                for (_, handle) in entries {
                    if let Some(entry) = self.get(&handle) {
                        self.map.remove(&handle);
                        self.destroy_tree(entry);
                    }
                }
            }
        }
        self.destroy_tree(dict);
    }

    /// `DXFGraphic.set_owner`: owner, paperspace when truthy, else discarded;
    /// linked entities pass it on to their sub-entities and SEQEND.
    pub fn set_owner(&mut self, id: Id, owner: Value, paperspace: i64) -> Res<()> {
        {
            let record = self.alive_mut(id)?;
            record.entity.ns.set("owner", owner).map_err(ns_err)?;
            if paperspace != 0 {
                record.entity.ns.set("paperspace", Value::from(paperspace)).map_err(ns_err)?;
            } else {
                record.entity.ns.discard("paperspace");
            }
        }
        self.take_ownership(id)
    }

    /// `LinkedEntities.take_ownership` (also a no-op for other entities).
    pub fn take_ownership(&mut self, id: Id) -> Res<()> {
        let record = self.alive(id)?;
        let targets: Vec<Id> = record.extra.subs.iter().copied().chain(record.extra.seqend).collect();
        if targets.is_empty() {
            return Ok(());
        }
        let handle = record.entity.ns.attr("handle").map_err(ns_err)?;
        let paperspace = record.entity.ns.attr("paperspace").map_err(ns_err)?;
        for sub in targets {
            let Ok(rec) = self.alive_mut(sub) else { continue };
            rec.entity.ns.set("owner", handle.clone()).map_err(ns_err)?;
            rec.entity.ns.set("paperspace", paperspace.clone()).map_err(ns_err)?;
        }
        Ok(())
    }

    /// `DXFEntity.copy`: no handle, owner or reactors, not stored.
    pub fn copy_record(&mut self, id: Id) -> Res<Record> {
        let record = self.alive(id)?;
        // an unresolved extension dictionary handle cannot be copied
        if record.xdict.is_some() {
            return Err(PyErr::AssertionError);
        }
        let xdict = record.extra.xdict.filter(|&d| self.records[d].entity.alive);
        let mut copy = self.clone_record(id)?;
        // `MTextColumns.deep_copy` copies the linked MTEXT entities, too
        if let Some(cols) = copy.extra.columns.as_mut() {
            let linked = std::mem::take(&mut cols.linked);
            let mut copies = Vec::new();
            for column in linked {
                let record = self.copy_record(column)?;
                copies.push(self.push(record));
            }
            cols.linked_handles = None;
            cols.linked = copies;
        }
        if let Some(dict) = xdict {
            let copied = self.copy_record(dict)?;
            copy.extra.xdict = Some(self.push(copied));
        }
        if self.is_hard_dict(&copy) {
            let entries = match &mut copy.extra.obj {
                Some(Obj::Dict { entries, .. }) => std::mem::take(entries),
                _ => Vec::new(),
            };
            for (key, handle) in entries {
                let Some(entry) = self.get(&handle).filter(|&e| self.records[e].entity.alive) else { continue };
                if matches!(self.records[entry].extra.obj, Some(Obj::Storage { .. })) {
                    continue; // CopyNotSupported is ignored
                }
                let record = self.copy_record(entry)?;
                copy.extra.children.push((key, self.push(record)));
            }
        }
        Ok(copy)
    }

    fn is_hard_dict(&self, record: &Record) -> bool {
        matches!(record.extra.obj, Some(Obj::Dict { .. })) && hard_owned(&record.entity)
    }

    fn clone_record(&self, id: Id) -> Res<Record> {
        let record = self.alive(id)?;
        let mut copy = record.clone();
        copy.xdict = None;
        copy.extra.xdict = None;
        copy.extra.children.clear();
        copy.entity.ns.unprotected_set("handle", Value::Null);
        copy.entity.ns.unprotected_set("owner", Value::Null);
        copy.entity.reactors.clear();
        Ok(copy)
    }

    /// `EntityDB.discard`: drops the entity and its sub-entities from the
    /// database without destroying them. The handle is reset only if the
    /// database held an entry for it.
    pub fn discard(&mut self, id: Id) {
        if !self.records[id].entity.alive {
            return;
        }
        let extra = &self.records[id].extra;
        let columns = extra.columns.iter().flat_map(|c| c.linked.iter().copied());
        let subs: Vec<Id> = extra.subs.iter().copied().chain(columns).chain(extra.seqend).collect();
        for sub in subs {
            self.discard(sub);
        }
        let Ok(Some(handle)) = self.handle_of(id) else { return };
        if self.map.remove(&handle).is_some() {
            self.records[id].entity.ns.unprotected_set("handle", Value::Null);
        }
    }

    /// `EntityDB.duplicate_entity`.
    pub fn duplicate(&mut self, id: Id) -> Res<Id> {
        let handle = self.next_handle();
        let mut copy = self.copy_record(id)?;
        copy.entity.ns.unprotected_set("handle", Value::String(handle));
        let new_id = self.push(copy);
        self.add(new_id)?;
        Ok(new_id)
    }

    /// `EntityDB.purge`: drops the destroyed entities from the database.
    pub fn purge(&mut self) {
        let dead: Vec<String> =
            self.map.iter().filter(|(_, &id)| !self.records[id].entity.alive).map(|(h, _)| h.clone()).collect();
        for handle in dead {
            self.map.remove(&handle);
        }
    }

    /// `del db[handle]` on the raw database mapping (no destroy).
    pub fn remove_key(&mut self, handle: &str) -> Option<Id> {
        self.map.remove(handle)
    }

    /// Alive entities in insertion order.
    pub fn items(&self) -> impl Iterator<Item = (&String, Id)> + '_ {
        self.map.iter().filter(|(_, &id)| self.records[id].entity.alive).map(|(h, &id)| (h, id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_follows_python_int() {
        assert_eq!(parse_hex_py("FF"), Some(255));
        assert_eq!(parse_hex_py(" 7 "), Some(7));
        assert_eq!(parse_hex_py("0x10"), Some(16));
        assert_eq!(parse_hex_py("1_0"), Some(16));
        assert_eq!(parse_hex_py("-5"), Some(-5));
        assert_eq!(parse_hex_py("0x_1"), Some(1));
        assert_eq!(parse_hex_py("1__0"), None);
        assert_eq!(parse_hex_py("_1"), None);
        assert_eq!(parse_hex_py("0x"), None);
        assert_eq!(parse_hex_py(""), None);
        assert_eq!(parse_hex_py("xyz"), None);
    }

    #[test]
    fn ord_map_keeps_dict_order() {
        let mut m = OrdMap::default();
        m.insert("a".to_string(), 1);
        m.insert("b".to_string(), 2);
        m.insert("a".to_string(), 3);
        assert_eq!(m.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        m.remove("a");
        m.insert("a".to_string(), 4);
        assert_eq!(m.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["b", "a"]);
    }
}
