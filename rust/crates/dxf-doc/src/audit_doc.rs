//! Document level audits of `Auditor.run`: entity database repair, OBJECTS
//! section sanitizer (`ObjectsSection.audit` / `reorg`), groups and layouts.
//!
//! Not ported: `DictionaryWithDefault.audit` (missing default object is not
//! recreated) and the `create_required_entries` of the object collections
//! after the OBJECTS sanitizer.

use crate::audit::{alive, attr, entity_str, handle_of, show, text, Auditor};
use crate::drawing::Drawing;
use crate::entitydb::{ns_err, parse_hex_py, EntityDb, Id, Kind, Obj, Res};
use crate::pyval::PyVal;
use crate::tables::{TablesSection, BLOCK_RECORD};
use serde_json::{json, Value};
use std::collections::HashSet;

pub const REMOVE_EMPTY_GROUP: i64 = 105;
pub const GROUP_ENTITIES_IN_DIFFERENT_LAYOUTS: i64 = 106;
pub const ORPHANED_LAYOUT_ENTITY: i64 = 108;
pub const ORPHANED_PAPER_SPACE_BLOCK_RECORD_ENTITY: i64 = 109;
pub const INVALID_GROUP_ENTITIES: i64 = 114;
pub const MISSING_PERSISTENT_REACTOR: i64 = 118;
pub const INVALID_ENTITY_HANDLE: i64 = 201;
pub const INVALID_DICTIONARY_ENTRY: i64 = 213;
pub const INVALID_MLINESTYLE_ELEMENT_COUNT: i64 = 216;

const MAX_SANITIZER_LOOPS: usize = 100;
const MODEL_KEY: &str = "MODEL";
const PAPER_SPACE_PREFIX: &str = "*paper_space";
const DICTIONARY_TYPES: [&str; 2] = ["DICTIONARY", "ACDBDICTIONARYWDFLT"];
const GROUP_DICT: &str = "ACAD_GROUP";

const KNOWN_DICT_CONTENT: [(&str, &str); 18] = [
    ("ACAD_COLOR", "DBCOLOR"),
    ("ACAD_GROUP", "GROUP"),
    ("ACAD_IMAGE_DICT", "IMAGEDEF"),
    ("ACAD_DETAILVIEWSTYLE", "ACDBDETAILVIEWSTYLE"),
    ("ACAD_LAYOUT", "LAYOUT"),
    ("ACAD_MATERIAL", "MATERIAL"),
    ("ACAD_MLEADERSTYLE", "MLEADERSTYLE"),
    ("ACAD_MLINESTYLE", "MLINESTYLE"),
    ("ACAD_PLOTSETTINGS", "PLOTSETTINGS"),
    ("ACAD_RENDER_ACTIVE_SETTINGS", "MENTALRAYRENDERSETTINGS"),
    ("ACAD_SCALELIST", "SCALE"),
    ("ACAD_SECTIONVIEWSTYLE", "ACDBSECTIONVIEWSTYLE"),
    ("ACAD_TABLESTYLE", "TABLESTYLE"),
    ("ACAD_PDFDEFINITIONS", "PDFDEFINITION"),
    ("ACAD_DWFDEFINITIONS", "DWFDEFINITION"),
    ("ACAD_DGNDEFINITIONS", "DGNDEFINITION"),
    ("ACAD_VISUALSTYLE", "VISUALSTYLE"),
    ("AcDbVariableDictionary", "DICTIONARYVAR"),
];

fn is_handle(handle: &str) -> bool {
    parse_hex_py(handle).is_some()
}

fn is_dict(db: &EntityDb, id: Id) -> bool {
    db.records[id].entity.alive && matches!(db.records[id].extra.obj, Some(Obj::Dict { .. }))
}

fn dict_items(db: &EntityDb, id: Id) -> Vec<(String, String)> {
    match &db.records[id].extra.obj {
        Some(Obj::Dict { entries, .. }) => entries.clone(),
        _ => Vec::new(),
    }
}

fn discard_keys(db: &mut EntityDb, id: Id, keys: &[String]) {
    if let Some(Obj::Dict { entries, .. }) = &mut db.records[id].extra.obj {
        entries.retain(|(k, _)| !keys.contains(k));
    }
}

fn find_key(db: &EntityDb, dict: Id, entity: Id) -> bool {
    dict_items(db, dict).iter().any(|(_, h)| db.get(h) == Some(entity))
}

fn owner_of(db: &EntityDb, id: Id) -> Option<String> {
    text(&db.records[id].entity.ns.get("owner", Value::Null).unwrap_or(Value::Null))
}

fn layout_handles(d: &Drawing) -> Res<Vec<String>> {
    Ok(d.layouts.iter().filter_map(|(_, l)| crate::audit::handle_of(&d.tables, l.block_record)).collect())
}

impl Auditor {
    /// `EntityDB.audit`.
    pub(crate) fn audit_entitydb(&mut self, db: &mut EntityDb) -> Res<()> {
        let mut trash: Vec<String> = Vec::new();
        let mut nulled: HashSet<String> = HashSet::new();
        let mut add: Vec<Id> = Vec::new();
        let items: Vec<(String, Id)> = db.items().map(|(h, id)| (h.clone(), id)).collect();
        for (handle, id) in items {
            if !is_handle(&handle) {
                let message = format!("Removed entity {} with invalid handle \"{handle}\" from entity database.", db.records[id].entity.dxftype);
                self.fixed_error(INVALID_ENTITY_HANDLE, message, None);
                if !trash.contains(&handle) {
                    trash.push(handle.clone());
                }
            }
            let stored = text(&db.records[id].entity.ns.get("handle", Value::Null).unwrap_or(Value::Null));
            if stored.as_deref() != Some(handle.as_str()) {
                nulled.insert(handle.clone());
                if !trash.contains(&handle) {
                    trash.push(handle);
                }
                add.push(id);
            }
        }
        for handle in trash {
            if !nulled.contains(&handle) {
                if let Some(id) = db.get(&handle) {
                    db.destroy_tree(id);
                }
            }
            db.remove_key(&handle);
        }
        db.purge();
        for id in add {
            let kind = db.records[id].entity.dxftype.clone();
            let Some(handle) = text(&db.records[id].entity.ns.get("handle", Value::Null).unwrap_or(Value::Null)) else {
                self.fixed_error(INVALID_ENTITY_HANDLE, format!("Removed entity {kind} without handle from entity database."), None);
                continue;
            };
            if !is_handle(&handle) || handle == "0" {
                let message = format!("Removed entity {kind} with invalid handle \"{handle}\" from entity database.");
                self.fixed_error(INVALID_ENTITY_HANDLE, message, None);
                continue;
            }
            db.add(id)?;
        }
        Ok(())
    }

    /// `Dictionary.audit`.
    pub(crate) fn audit_dictionary(&mut self, t: &mut TablesSection, id: Id) {
        if !alive(t, id) {
            return;
        }
        let mut trash = Vec::new();
        for (key, handle) in dict_items(&t.db, id) {
            if !t.db.get(&handle).is_some_and(|e| alive(t, e)) {
                trash.push(key);
            }
        }
        for key in &trash {
            let message = format!("Removed entry \"{key}\" with invalid handle in {}", entity_str(t, id));
            self.fixed_error(INVALID_DICTIONARY_ENTRY, message, Some(id));
        }
        discard_keys(&mut t.db, id, &trash);
    }

    /// `MLineStyle.audit`.
    pub(crate) fn audit_mline_style(&mut self, t: &TablesSection, id: Id) {
        if matches!(&t.db.records[id].extra.obj, Some(Obj::MLine(e)) if e.is_empty()) {
            self.add_error(INVALID_MLINESTYLE_ELEMENT_COUNT, format!("No line elements defined in {}.", entity_str(t, id)), Some(id));
        }
    }

    /// `ObjectsSection.audit`.
    pub(crate) fn audit_objects(&mut self, d: &mut Drawing) -> Res<()> {
        for id in d.objects.ids().to_vec() {
            let t = &mut d.tables;
            if alive(t, id) && t.db.records[id].kind != Kind::Object {
                let message = format!("Removed invalid DXF entity {} from OBJECTS section.", entity_str(t, id));
                self.fixed_error(crate::audit::REMOVED_INVALID_DXF_OBJECT, message, None);
                self.trash(t, id);
            }
        }
        self.reorg(d)?;
        let mut purge = Vec::new();
        for id in d.objects.ids().to_vec() {
            let t = &d.tables;
            if !alive(t, id) {
                continue;
            }
            if handle_of(t, id).is_some_and(|h| t.db.get(&h) == Some(id)) {
                continue;
            }
            let message = format!("Removed entity {} with a conflicting handle and without a database entry.", entity_str(t, id));
            self.fixed_error(crate::audit::REMOVED_INVALID_DXF_OBJECT, message, None);
            purge.push(id);
        }
        for id in purge {
            d.objects.remove(id);
            d.tables.db.records[id].entity.destroy();
        }
        Ok(())
    }

    fn dictionaries(d: &Drawing) -> Vec<Id> {
        d.objects.ids().iter().copied().filter(|&id| alive(&d.tables, id) && DICTIONARY_TYPES.contains(&d.tables.db.records[id].entity.dxftype.as_str())).collect()
    }

    /// `ObjectsSection.reorg` (the `_Sanitizer`).
    fn reorg(&mut self, d: &mut Drawing) -> Res<()> {
        self.restore_owner_handles(d)?;
        self.validate_known_dictionaries(d);
        let mut removed = true;
        let mut loops = 0;
        while removed && loops < MAX_SANITIZER_LOOPS {
            loops += 1;
            self.remove_orphaned_dictionaries(d);
            removed = self.audit_objects_pass(d)?;
        }
        let root = d.rootdict;
        d.objects.setup_object_management_tables(&mut d.tables.db, root)
    }

    fn restore_owner_handles(&mut self, d: &mut Drawing) -> Res<()> {
        for dict in Self::dictionaries(d) {
            let t = &mut d.tables;
            let dict_handle = handle_of(t, dict);
            let mut purge = Vec::new();
            for (key, handle) in dict_items(&t.db, dict) {
                let invalid_key = |a: &mut Self, t: &TablesSection, purge: &mut Vec<String>| {
                    purge.push(key.clone());
                    a.fixed_error(crate::audit::INVALID_OWNER_HANDLE, format!("Removed invalid key {key} in {}.", entity_str(t, dict)), None);
                };
                let Some(entity) = t.db.get(&handle).filter(|&e| alive(t, e)) else {
                    invalid_key(self, t, &mut purge);
                    continue;
                };
                let owner = owner_of(&t.db, entity);
                if owner == dict_handle {
                    continue;
                }
                let parent = owner.as_deref().and_then(|o| t.db.get(o)).filter(|&p| is_dict(&t.db, p));
                if parent.is_some_and(|p| find_key(&t.db, p, entity)) {
                    invalid_key(self, t, &mut purge);
                    continue;
                }
                if let Some(h) = &dict_handle {
                    t.db.set_ns(entity, "owner", json!(h))?;
                }
                self.fixed_error(crate::audit::INVALID_OWNER_HANDLE, format!("Fixed invalid owner handle of {}.", entity_str(t, entity)), None);
            }
            discard_keys(&mut t.db, dict, &purge);
        }
        Ok(())
    }

    fn validate_known_dictionaries(&mut self, d: &mut Drawing) {
        let root = d.rootdict;
        for (dict_name, expected) in KNOWN_DICT_CONTENT {
            let t = &mut d.tables;
            let Some((_, handle)) = dict_items(&t.db, root).into_iter().find(|(k, _)| k == dict_name) else { continue };
            let Some(object_dict) = t.db.get(&handle).filter(|&id| is_dict(&t.db, id)) else { continue };
            let mut purge = Vec::new();
            for (key, entry_handle) in dict_items(&t.db, object_dict) {
                let Some(entry) = t.db.get(&entry_handle).filter(|&e| alive(t, e)) else { continue };
                if t.db.records[entry].entity.dxftype == expected {
                    continue;
                }
                let message = format!("Removed invalid type {} from {}<{dict_name}>, expected type {expected}", entity_str(t, entry), entity_str(t, object_dict));
                self.fixed_error(crate::audit::REMOVED_INVALID_DXF_OBJECT, message, None);
                purge.push(key);
                self.trash(t, entry);
            }
            discard_keys(&mut t.db, object_dict, &purge);
        }
    }

    fn remove_orphaned_dictionaries(&mut self, d: &mut Drawing) {
        let root = d.rootdict;
        for dict in Self::dictionaries(d) {
            let db = &mut d.tables.db;
            if dict == root || !db.records[dict].entity.alive {
                continue;
            }
            let owner = owner_of(db, dict).and_then(|o| db.get(&o));
            let orphan = match owner {
                None => true,
                Some(o) if is_dict(db, o) => !find_key(db, o, dict),
                Some(_) => false,
            };
            if orphan {
                db.discard(dict);
                db.records[dict].entity.destroy();
            }
        }
    }

    /// `_Sanitizer.audit_objects`: true if the database size changed.
    fn audit_objects_pass(&mut self, d: &mut Drawing) -> Res<bool> {
        self.empty_trashcan(&mut d.tables);
        d.tables.db.purge();
        let size = d.tables.db.map_len();
        for id in d.objects.ids().to_vec() {
            let t = &mut d.tables;
            if !alive(t, id) {
                continue;
            }
            if !crate::audit::has(t, id, "owner") {
                let message = format!("Deleted {} entity without owner handle.", entity_str(t, id));
                self.fixed_error(crate::audit::INVALID_OWNER_HANDLE, message, None);
                self.trash(t, id);
                continue;
            }
            self.check_owner_exist(t, id)?;
            self.audit_entity(t, id)?;
        }
        self.empty_trashcan(&mut d.tables);
        Ok(size != d.tables.db.map_len())
    }

    /// The ACAD_GROUP dictionary (`GroupCollection.object_dict`).
    pub(crate) fn group_dict(d: &Drawing) -> Option<Id> {
        let (_, handle) = dict_items(&d.tables.db, d.rootdict).into_iter().find(|(k, _)| k == GROUP_DICT)?;
        d.tables.db.get(&handle).filter(|&id| is_dict(&d.tables.db, id))
    }

    /// `GroupCollection.audit`.
    pub(crate) fn audit_groups(&mut self, d: &mut Drawing, group_dict: Option<Id>) -> Res<()> {
        let Some(group_dict) = group_dict else { return Ok(()) };
        let valid_layouts = layout_handles(d)?;
        let t = &mut d.tables;
        let mut empty = Vec::new();
        for (name, handle) in dict_items(&t.db, group_dict) {
            let Some(group) = t.db.get(&handle).filter(|&g| alive(t, g)) else { continue };
            let Some(Obj::Group(handles)) = t.db.records[group].extra.obj.clone() else { continue };
            let count = handles.len();
            let valid: Vec<String> = handles.into_iter().filter(|h| valid_group_entity(&t.db, h, &valid_layouts)).collect();
            let removed = count - valid.len();
            let mut data = valid;
            if removed > 0 {
                let message = format!("Removed {removed} invalid entities from {}", entity_str(t, group));
                self.fixed_error(INVALID_GROUP_ENTITIES, message, None);
            }
            let group_handle = handle_of(t, group);
            let mut owners: Vec<Option<String>> = data.iter().filter_map(|h| t.db.get(h)).map(|e| owner_of(&t.db, e)).collect();
            owners.sort();
            owners.dedup();
            if owners.len() > 1 {
                let message = format!("Cleared {}, not all entities are located in the same layout.", entity_str(t, group));
                self.fixed_error(GROUP_ENTITIES_IN_DIFFERENT_LAYOUTS, message, None);
                if let Some(gh) = &group_handle {
                    for h in &data {
                        if let Some(e) = t.db.get(h) {
                            t.db.records[e].entity.reactors.remove(gh);
                        }
                    }
                }
                data.clear();
            }
            if let Some(gh) = &group_handle {
                for h in &data {
                    let Some(e) = t.db.get(h) else { continue };
                    if t.db.records[e].entity.reactors.contains(gh) {
                        continue;
                    }
                    let message = format!("Entity {} in group #{gh} does not have group as persistent reactor", entity_str(t, e));
                    self.fixed_error(MISSING_PERSISTENT_REACTOR, message, None);
                    t.db.records[e].entity.reactors.insert(gh.clone());
                }
            }
            let is_empty = data.is_empty();
            t.db.records[group].extra.obj = Some(Obj::Group(data));
            if is_empty {
                empty.push((name, group));
            }
        }
        for (name, group) in empty {
            self.fixed_error(REMOVE_EMPTY_GROUP, format!("Removed empty group \"{name}\"."), None);
            discard_keys(&mut d.tables.db, group_dict, &[name]);
            d.objects.remove(group);
            d.tables.db.delete_entity(group)?;
        }
        Ok(())
    }

    /// `Layouts.audit`.
    pub(crate) fn audit_layouts(&mut self, d: &mut Drawing) -> Res<()> {
        for id in d.objects.ids().to_vec() {
            let t = &mut d.tables;
            if !alive(t, id) || t.db.records[id].entity.dxftype != "LAYOUT" {
                continue;
            }
            let name = text(&t.db.records[id].entity.ns.get("name", Value::Null).map_err(ns_err)?);
            let known = name.as_ref().is_some_and(|n| d.layouts.iter().any(|(k, _)| *k == n.to_uppercase()));
            if known {
                continue;
            }
            let message = format!("Removed orphaned {} \"{}\"", entity_str(t, id), show(name.as_deref()));
            self.fixed_error(ORPHANED_LAYOUT_ENTITY, message, None);
            d.objects.remove(id);
            t.db.delete_entity(id)?;
        }
        let t = &mut d.tables;
        let mut psp: Vec<String> = Vec::new();
        for record in t.iter_entries(BLOCK_RECORD) {
            if !alive(t, record) {
                continue;
            }
            let name = text(&attr(t, record, "name")?).unwrap_or_default();
            if name.to_lowercase().starts_with(PAPER_SPACE_PREFIX) {
                psp.extend(handle_of(t, record));
            }
        }
        let mut layout_brs: HashSet<String> = HashSet::new();
        for (key, layout) in &d.layouts {
            if key == MODEL_KEY {
                continue;
            }
            let stored = alive(t, layout.object).then(|| text(&t.db.records[layout.object].entity.ns.get("block_record_handle", Value::Null).unwrap_or(Value::Null))).flatten();
            layout_brs.extend(stored.or_else(|| handle_of(t, layout.block_record)));
        }
        let mut mismatch: Vec<String> = psp.into_iter().filter(|h| !layout_brs.contains(h)).collect();
        mismatch.sort();
        mismatch.dedup();
        for handle in mismatch {
            let Some(record) = t.db.get(&handle) else { continue };
            let name = text(&attr(t, record, "name")?);
            let message = format!("Removed orphaned layout {} \"{}\"", entity_str(t, record), show(name.as_deref()));
            self.fixed_error(ORPHANED_PAPER_SPACE_BLOCK_RECORD_ENTITY, message, None);
            t.remove(BLOCK_RECORD, &PyVal::Str(name.unwrap_or_default()))?;
        }
        Ok(())
    }
}

/// `filter_invalid_entities` for one handle.
fn valid_group_entity(db: &EntityDb, handle: &str, valid_layouts: &[String]) -> bool {
    let Some(entity) = db.get(handle).filter(|&e| db.records[e].entity.alive) else { return false };
    let Some(owner) = owner_of(db, entity) else { return false };
    if !valid_layouts.is_empty() && !valid_layouts.contains(&owner) {
        return false;
    }
    let Some(layout) = db.get(&owner).filter(|&l| db.records[l].entity.alive) else { return false };
    db.records[layout].entity.ns.get("layout", json!("0")).unwrap_or(json!("0")) != json!("0")
}
