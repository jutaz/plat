//! OBJECTS section (`ezdxf.sections.objects.ObjectsSection`): typed DXF
//! objects generated from the Python classes (`tools/export_object_defs.py`)
//! and `DXFTagStorage` for all types Python does not register. Registered
//! types without a definition are reported as `Unsupported`.

use crate::entities::{events, find_subclass, mapping_of, slot, write_base, write_events, write_tail, Ev};
use crate::entitydb::{ns_err, EntityDb, Extra, Id, Kind, Obj, Record, Res};
use crate::pyval::PyErr;
use crate::tables::{extract_xdict, finish_appdata, first_tag_type, line, py_err, value_text};
use crate::tabledefs::defs as table_defs;
use dxf_codec::tag::TagValue;
use dxf_codec::text::{write_items, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_entity::attr::Schema;
use dxf_entity::entity::Entity;
use dxf_entity::pipeline::{fast_load, is_r12, MappingEntry};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const RAW: &str = include_str!("../data/object_defs.json");

const DXF2000: &str = "AC1015";
const DICT_KEY_CODE: i64 = 3;
const DICT_VALUE_CODE: i32 = 350;
const DICT_SEARCH_CODES: [i64; 2] = [350, 360];
const XRECORD_CLONING_CODE: i32 = 280;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObjKind {
    Flat,
    Dictionary,
    Xrecord,
}

#[derive(Debug)]
struct ObjDef {
    kind: ObjKind,
    schema: Schema,
    loads: Vec<(usize, HashMap<i32, MappingEntry>)>,
    min_version: String,
    export: [Option<Vec<Ev>>; 3],
}

struct Defs {
    registered: HashSet<String>,
    entries: HashMap<String, ObjDef>,
}

fn defs() -> &'static Defs {
    static DEFS: OnceLock<Defs> = OnceLock::new();
    DEFS.get_or_init(|| {
        let raw: Value = serde_json::from_str(RAW).expect("object_defs.json");
        let registered = raw["registered"]
            .as_array()
            .expect("registered")
            .iter()
            .map(|v| v.as_str().expect("name").to_string())
            .collect();
        let mut entries = HashMap::new();
        for (dxftype, e) in raw["entries"].as_object().expect("entries") {
            let kind = match e["kind"].as_str().expect("kind") {
                "flat" => ObjKind::Flat,
                "dictionary" => ObjKind::Dictionary,
                _ => ObjKind::Xrecord,
            };
            let loads = e["loads"]
                .as_array()
                .expect("loads")
                .iter()
                .map(|l| (l[0].as_u64().expect("selector") as usize, mapping_of(&l[1])))
                .collect();
            entries.insert(
                dxftype.clone(),
                ObjDef {
                    kind,
                    schema: Schema::from_json(&e["schema"]).expect("schema"),
                    loads,
                    min_version: e["min_version"].as_str().expect("min_version").to_string(),
                    export: [
                        events(&e["export"]["r12"]),
                        events(&e["export"]["r2000"]),
                        events(&e["export"]["r2007"]),
                    ],
                },
            );
        }
        Defs { registered, entries }
    })
}

fn is_str_item(item: &CompiledItem, code: i32) -> bool {
    matches!(item, CompiledItem::Tag(t) if t.code == code)
}

/// `Dictionary.load_dict`: entries stay unresolved handle strings.
fn load_dict(unprocessed: &[Value]) -> (Vec<(String, String)>, i32) {
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut handle: Option<String> = None;
    let mut key: Option<String> = None;
    let mut value_code = DICT_VALUE_CODE;
    for item in unprocessed {
        let code = item[1].as_i64().unwrap_or(-1);
        let value = item[2].as_str().map(str::to_string);
        if DICT_SEARCH_CODES.contains(&code) {
            value_code = code as i32;
            handle = value;
        } else if code == DICT_KEY_CODE {
            key = value;
        }
        if let (Some(k), Some(h)) = (&key, &handle) {
            if !k.is_empty() && !h.is_empty() {
                match entries.iter_mut().find(|(ek, _)| ek == k) {
                    Some(slot) => slot.1 = h.clone(),
                    None => entries.push((k.clone(), h.clone())),
                }
                handle = None;
                key = None;
            }
        }
    }
    (entries, value_code)
}

fn load_typed(def: &ObjDef, dxftype: &str, version: &str, tags: &XTags, xdict: Option<String>) -> Res<Record> {
    let mut entity = Entity::load(dxftype, def.schema.clone(), &HashMap::new(), tags);
    finish_appdata(&mut entity);
    let mut obj = None;
    if def.kind == ObjKind::Xrecord {
        let sub = tags.subclasses.get(1).ok_or(PyErr::DxfStructureError)?;
        let mut start = 1;
        if sub.len() > 1 && version >= DXF2000 && matches!(&sub[1], CompiledItem::Tag(t) if t.code == XRECORD_CLONING_CODE) {
            if let CompiledItem::Tag(t) = &sub[1] {
                entity.ns.set("cloning", t.value.to_json()).map_err(ns_err)?;
                start = 2;
            }
        }
        obj = Some(Obj::Xrecord(sub[start.min(sub.len())..].to_vec()));
    } else {
        let r12 = is_r12(tags.subclasses.len(), Some(version));
        for (index, (selector, mapping)) in def.loads.iter().enumerate() {
            let loaded = fast_load(mapping, &tags.subclasses, *selector, r12).map_err(|e| py_err(&e))?;
            for (key, value) in loaded.values {
                if key == "handle" || key == "owner" {
                    continue;
                }
                entity.ns.unprotected_set(&key, value);
            }
            if index == 0 && def.kind == ObjKind::Dictionary {
                let (entries, value_code) = load_dict(&loaded.unprocessed);
                obj = Some(Obj::Dict { entries, value_code });
            }
        }
        if def.kind == ObjKind::Dictionary && obj.is_none() {
            obj = Some(Obj::Dict { entries: Vec::new(), value_code: DICT_VALUE_CODE });
        }
    }
    let extra = Extra { obj, ..Extra::default() };
    Ok(Record { kind: Kind::Object, entity, pattern: None, xdict, base: Vec::new(), extra })
}

/// `DXFTagStorage.load`: the tags stay as they are.
fn load_storage(dxftype: &str, tags: &XTags, xdict: Option<String>) -> Res<Record> {
    let empty = HashMap::new();
    let mut entity = Entity::load(dxftype, table_defs().foreign_schema.clone(), &empty, tags);
    finish_appdata(&mut entity);
    let paperspace = match find_subclass(&tags.subclasses, "AcDbEntity") {
        Some(sub) => match sub.iter().find(|i| is_str_item(i, 67)) {
            Some(CompiledItem::Tag(t)) => t.value.to_json(),
            _ => json!(0),
        },
        None => json!(0),
    };
    entity.ns.unprotected_set("paperspace", paperspace);
    let subclasses = tags.subclasses.iter().skip(1).cloned().collect();
    let obj = Obj::Storage { subclasses, embedded: tags.embedded.clone() };
    let base = tags.subclasses[0].clone();
    Ok(Record {
        kind: Kind::Object,
        entity,
        pattern: None,
        xdict,
        base,
        extra: Extra { obj: Some(obj), ..Extra::default() },
    })
}

/// `factory.load` for an entity of the OBJECTS section.
pub fn load_object(version: &str, tags: &XTags) -> Res<Record> {
    let dxftype = first_tag_type(tags)?;
    let xdict = extract_xdict(tags)?;
    let d = defs();
    if let Some(def) = d.entries.get(&dxftype) {
        return load_typed(def, &dxftype, version, tags, xdict);
    }
    if d.registered.contains(&dxftype) {
        return Err(PyErr::Unsupported);
    }
    load_storage(&dxftype, tags, xdict)
}

/// `EntityDB.add` after loading (`factory.bind` while `doc.is_loading`).
pub fn bind_object(db: &mut EntityDb, id: Id) -> Res<()> {
    db.add(id)
}

fn export_typed(db: &EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    let record = &db.records[id];
    let def = defs().entries.get(&record.entity.dxftype).ok_or(PyErr::Unsupported)?;
    if version < def.min_version.as_str() {
        return Ok(());
    }
    write_base(db, id, version, out)?;
    let ns = &record.entity.ns;
    match (&record.extra.obj, def.kind) {
        (Some(Obj::Xrecord(payload)), _) => {
            line(out, 100, "AcDbXrecord");
            let cloning = value_text(&ns.attr("cloning").map_err(ns_err)?)?;
            line(out, XRECORD_CLONING_CODE, &cloning);
            out.push_str(&write_items(payload));
        }
        (Some(Obj::Dict { entries, value_code }), _) => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            let split = events.iter().position(|e| matches!(e, Ev::Names(_))).map_or(0, |p| p + 1);
            write_events(ns, &events[..split], version, out)?;
            for (key, handle) in entries {
                line(out, DICT_KEY_CODE as i32, key);
                line(out, *value_code, handle);
            }
            write_events(ns, &events[split..], version, out)?;
        }
        _ => {
            let events = def.export[slot(version)].as_deref().unwrap_or(&[]);
            write_events(ns, events, version, out)?;
        }
    }
    write_tail(db, id, version, out)
}

fn export_storage(db: &EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    write_base(db, id, version, out)?;
    if let Some(Obj::Storage { subclasses, embedded }) = &db.records[id].extra.obj {
        for sub in subclasses {
            out.push_str(&write_items(sub));
        }
        for tags in embedded.iter().flatten() {
            out.push_str(&write_items(tags));
        }
    }
    write_tail(db, id, version, out)
}

/// `DXFEntity.export_dxf` of an object.
pub fn export_object(db: &EntityDb, id: Id, version: &str, out: &mut String) -> Res<()> {
    match db.records[id].extra.obj {
        Some(Obj::Storage { .. }) => export_storage(db, id, version, out),
        _ => export_typed(db, id, version, out),
    }
}

/// Extra JSON view fields of an object record.
pub fn object_view(db: &EntityDb, id: Id) -> Value {
    let items = |tags: &[CompiledItem]| Value::Array(tags.iter().map(CompiledItem::to_json).collect());
    match &db.records[id].extra.obj {
        Some(Obj::Dict { entries, value_code }) => json!({"dict": entries, "value_code": value_code}),
        Some(Obj::Xrecord(tags)) => json!({"payload": items(tags)}),
        Some(Obj::Storage { subclasses, embedded }) => json!({
            "storage": subclasses.iter().map(|s| items(s)).collect::<Vec<_>>(),
            "embedded": embedded.as_ref().map(|e| e.iter().map(|s| items(s)).collect::<Vec<_>>()),
        }),
        None => Value::Null,
    }
}

#[derive(Debug, Clone, Default)]
pub struct ObjectsSection {
    ids: Vec<Id>,
}

impl ObjectsSection {
    /// `ObjectsSection(doc, entities)`: the first entity has to be the head.
    pub fn new(db: &EntityDb, ids: Option<Vec<Id>>) -> Res<Self> {
        let Some(ids) = ids else {
            return Ok(Self::default());
        };
        let first = *ids.first().ok_or(PyErr::Named("StopIteration"))?;
        let head = &db.records[first];
        let is_objects = head.entity.dxftype == "SECTION"
            && matches!(head.base.get(1), Some(CompiledItem::Tag(t)) if t.code == 2
                && matches!(&t.value, TagValue::Str(s) if s == "OBJECTS"));
        if !is_objects {
            return Err(PyErr::DxfStructureError);
        }
        Ok(Self { ids: ids[1..].to_vec() })
    }

    pub fn ids(&self) -> &[Id] {
        &self.ids
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn export_dxf(&self, db: &EntityDb, version: &str, out: &mut String) -> Res<()> {
        out.push_str("  0\nSECTION\n  2\nOBJECTS\n");
        for &id in &self.ids {
            if db.records[id].entity.alive {
                export_object(db, id, version, out)?;
            }
        }
        line(out, 0, "ENDSEC");
        Ok(())
    }
}
