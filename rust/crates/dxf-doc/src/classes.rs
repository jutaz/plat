//! CLASSES section, mirroring `src/ezdxf/sections/classes.py` and
//! `src/ezdxf/entities/dxfclass.py`.
//!
//! The known-class tables are generated into `data/class_defs.json` by
//! `tools/export_class_defs.py`.

use crate::pyval::{py_int, PyErr, PyVal};
use dxf_codec::text::{compile_text, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_codec::TagValue;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

const TABLE_JSON: &str = include_str!("../data/class_defs.json");

const DXF12: &str = "AC1009";
const DXF2000: &str = "AC1015";
const DXF2004: &str = "AC1018";

struct AttrDef {
    name: &'static str,
    code: i32,
    is_int: bool,
    default: Option<i64>,
    dxfversion: &'static str,
}

/// `class_def` of `DXFClass`, in export order.
const ATTRS: [AttrDef; 7] = [
    AttrDef { name: "name", code: 1, is_int: false, default: None, dxfversion: DXF12 },
    AttrDef { name: "cpp_class_name", code: 2, is_int: false, default: None, dxfversion: DXF12 },
    AttrDef { name: "app_name", code: 3, is_int: false, default: None, dxfversion: DXF12 },
    AttrDef { name: "flags", code: 90, is_int: true, default: Some(0), dxfversion: DXF12 },
    AttrDef { name: "instance_count", code: 91, is_int: true, default: Some(0), dxfversion: DXF2004 },
    AttrDef { name: "was_a_proxy", code: 280, is_int: true, default: Some(0), dxfversion: DXF12 },
    AttrDef { name: "is_an_entity", code: 281, is_int: true, default: Some(0), dxfversion: DXF12 },
];

pub struct ClassDef {
    pub name: String,
    pub cpp_class_name: String,
    pub app_name: String,
    pub flags: i64,
    pub was_a_proxy: i64,
    pub is_an_entity: i64,
}

pub struct ClassTable {
    defs: Vec<ClassDef>,
    index: HashMap<String, usize>,
    required: HashMap<String, Vec<String>>,
    fallback: Vec<String>,
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .expect("name list")
        .iter()
        .map(|x| x.as_str().expect("class name").to_string())
        .collect()
}

pub fn table() -> &'static ClassTable {
    static TABLE: OnceLock<ClassTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        let root: Value = serde_json::from_str(TABLE_JSON).expect("class_defs.json");
        let text = |d: &Value, k: &str| d[k].as_str().expect("string field").to_string();
        let int = |d: &Value, k: &str| d[k].as_i64().expect("int field");
        let defs: Vec<ClassDef> = root["definitions"]
            .as_array()
            .expect("definitions")
            .iter()
            .map(|d| ClassDef {
                name: text(d, "name"),
                cpp_class_name: text(d, "cpp_class_name"),
                app_name: text(d, "app_name"),
                flags: int(d, "flags"),
                was_a_proxy: int(d, "was_a_proxy"),
                is_an_entity: int(d, "is_an_entity"),
            })
            .collect();
        let index = defs.iter().enumerate().map(|(i, d)| (d.name.clone(), i)).collect();
        let required = root["required"]
            .as_object()
            .expect("required")
            .iter()
            .map(|(k, v)| (k.clone(), strings(v)))
            .collect();
        ClassTable { defs, index, required, fallback: strings(&root["required_fallback"]) }
    })
}

impl ClassTable {
    pub fn get(&self, name: &str) -> Option<&ClassDef> {
        self.index.get(name).map(|&i| &self.defs[i])
    }

    fn required_names(&self, dxfversion: &str) -> &[String] {
        self.required.get(dxfversion).unwrap_or(&self.fallback)
    }
}

/// A `DXFClass` entity: seven optional attributes, `Some(PyVal::None)` is an
/// attribute explicitly set to `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DxfClass {
    values: [Option<PyVal>; 7],
}

/// `cast_value(code, value)` for the class attributes.
fn cast(attr: &AttrDef, value: &PyVal) -> Result<PyVal, PyErr> {
    if value.is_none() {
        return Ok(PyVal::None);
    }
    if attr.is_int {
        Ok(PyVal::Int(py_int(value)?))
    } else {
        Ok(PyVal::Str(value.py_str()))
    }
}

fn attr_index(name: &str) -> Option<usize> {
    ATTRS.iter().position(|a| a.name == name)
}

impl DxfClass {
    /// `DXFClass()` followed by `update_dxf_attribs(...)`.
    pub fn from_attribs(attribs: &[(String, PyVal)]) -> Result<DxfClass, PyErr> {
        let mut class = DxfClass::default();
        for (key, value) in attribs {
            class.set(key, value)?;
        }
        Ok(class)
    }

    /// `dxf.set(key, value)`.
    pub fn set(&mut self, key: &str, value: &PyVal) -> Result<(), PyErr> {
        let index = attr_index(key).ok_or(PyErr::DxfAttributeError)?;
        self.values[index] = Some(cast(&ATTRS[index], value)?);
        Ok(())
    }

    /// `dxf.hasattr(key)` and `dxf.get(key)`.
    pub fn get(&self, key: &str) -> Option<&PyVal> {
        attr_index(key).and_then(|i| self.values[i].as_ref())
    }

    /// Attributes that exist, in declaration order.
    pub fn existing(&self) -> impl Iterator<Item = (&'static str, &PyVal)> + '_ {
        ATTRS
            .iter()
            .zip(self.values.iter())
            .filter_map(|(a, v)| v.as_ref().map(|v| (a.name, v)))
    }

    fn text_of(&self, key: &str) -> Option<String> {
        match self.get(key) {
            Some(PyVal::Str(s)) => Some(s.clone()),
            _ => None,
        }
    }

    /// `DXFClass.key`: `(dxf.name, dxf.cpp_class_name)`, `None` when unset.
    pub fn key(&self) -> ClassKey {
        (self.text_of("name"), self.text_of("cpp_class_name"))
    }

    /// `DXFClass.load_tags`: the base class is loaded like a DXF R12 entity,
    /// unknown group codes are ignored and repeated codes overwrite.
    pub fn load(tags: &XTags) -> DxfClass {
        let mut class = DxfClass::default();
        let Some(base) = tags.subclasses.first() else {
            return class;
        };
        let start = match base.first() {
            Some(CompiledItem::Tag(t)) if t.code == 0 || t.code == 100 => 1,
            Some(CompiledItem::Vertex(v)) if v.code == 0 || v.code == 100 => 1,
            Some(CompiledItem::Binary(b)) if b.code == 0 || b.code == 100 => 1,
            _ => 0,
        };
        for item in base.iter().skip(start) {
            let CompiledItem::Tag(tag) = item else {
                continue;
            };
            let Some(index) = ATTRS.iter().position(|a| a.code == tag.code) else {
                continue;
            };
            let value = match &tag.value {
                TagValue::Str(s) if !ATTRS[index].is_int => PyVal::Str(s.clone()),
                TagValue::Int(i) if ATTRS[index].is_int => PyVal::Int(*i),
                other => match cast(&ATTRS[index], &PyVal::from_tag_value(other)) {
                    Ok(v) => v,
                    Err(_) => continue,
                },
            };
            class.values[index] = Some(value);
        }
        class
    }

    /// `DXFClass.export_dxf`.
    pub fn export_dxf(&self, dxfversion: &str, out: &mut String) -> Result<(), PyErr> {
        if dxfversion < DXF2000 {
            return Ok(());
        }
        out.push_str("  0\nCLASS\n");
        for (attr, stored) in ATTRS.iter().zip(self.values.iter()) {
            let value = match stored {
                Some(v) if !v.is_none() => v.clone(),
                _ => match attr.default {
                    Some(d) => PyVal::Int(d),
                    None => continue,
                },
            };
            if dxfversion < attr.dxfversion {
                continue;
            }
            if let PyVal::Str(s) = &value {
                if s.contains('\n') || s.contains('\r') {
                    return Err(PyErr::AssertionError);
                }
            }
            out.push_str(&format!("{:>3}\n{}\n", attr.code, value.py_str()));
        }
        Ok(())
    }
}

pub type ClassKey = (Option<String>, Option<String>);

/// The parts of a `Drawing` the section reads.
#[derive(Debug, Clone, Default)]
pub struct DocInfo {
    pub dxfversion: String,
    /// DXF type of every entity in the entity database.
    pub entity_types: Vec<String>,
}

impl DocInfo {
    /// `entitydb.dxf_types_in_use()`. Python returns a set whose iteration
    /// order depends on the hash seed, so the port iterates sorted.
    pub fn dxf_types_in_use(&self) -> Vec<String> {
        let mut types = self.entity_types.clone();
        types.sort();
        types.dedup();
        types
    }
}

/// One structure entity handed to `ClassesSection.load`: DXF text compiled
/// lazily (a compile error surfaces when the entity is reached) or tags that
/// are already compiled.
pub enum EntitySource {
    Text(String),
    Items(Vec<CompiledItem>),
}

impl EntitySource {
    /// `ExtendedTags(entity)`.
    fn into_xtags(self) -> Result<XTags, PyErr> {
        let items = match self {
            EntitySource::Text(text) => compile_text(&text)?,
            EntitySource::Items(items) => items,
        };
        Ok(XTags::split(items)?)
    }
}

fn first_value_is(tags: &XTags, expected: &str) -> Result<bool, PyErr> {
    let first = tags.subclasses.first().and_then(|s| s.first()).ok_or(PyErr::IndexError)?;
    Ok(matches!(first, CompiledItem::Tag(t) if matches!(&t.value, TagValue::Str(s) if s == expected)))
}

/// `section_head.base_class[1] == (2, "CLASSES")`.
fn is_classes_head(tags: &XTags) -> Result<bool, PyErr> {
    let second = tags.subclasses.first().and_then(|s| s.get(1)).ok_or(PyErr::IndexError)?;
    Ok(matches!(second, CompiledItem::Tag(t) if t.code == 2
        && matches!(&t.value, TagValue::Str(s) if s == "CLASSES")))
}

#[derive(Debug, Clone, Default)]
pub struct ClassesSection {
    pub classes: Vec<(ClassKey, DxfClass)>,
    pub doc: Option<DocInfo>,
}

impl ClassesSection {
    pub fn new(doc: Option<DocInfo>) -> ClassesSection {
        ClassesSection { classes: Vec::new(), doc }
    }

    /// `ClassesSection(doc, entities)`.
    pub fn load(
        doc: Option<DocInfo>,
        entities: impl IntoIterator<Item = EntitySource>,
    ) -> Result<ClassesSection, PyErr> {
        let mut section = ClassesSection::new(doc);
        let mut entities = entities.into_iter();

        let head = entities.next().ok_or(PyErr::StopIteration)?.into_xtags()?;
        if !first_value_is(&head, "SECTION")? || !is_classes_head(&head)? {
            return Err(PyErr::DxfStructureError);
        }

        for entity in entities {
            let tags = entity.into_xtags()?;
            // Entities of another type are loaded and then ignored with a
            // warning; only well-formed foreign entities are modelled.
            if first_value_is(&tags, "CLASS")? {
                section.register([DxfClass::load(&tags)]);
            }
        }
        Ok(section)
    }

    pub fn iter(&self) -> impl Iterator<Item = &DxfClass> {
        self.classes.iter().map(|(_, c)| c)
    }

    /// `register(classes)`: the first class stored for a key wins.
    pub fn register(&mut self, classes: impl IntoIterator<Item = DxfClass>) {
        for class in classes {
            let key = class.key();
            if !self.classes.iter().any(|(k, _)| *k == key) {
                self.classes.push((key, class));
            }
        }
    }

    /// `add_class(name)`: registers a known class, unknown names are ignored.
    pub fn add_class(&mut self, name: &str) {
        let Some(def) = table().get(name) else {
            return;
        };
        let mut class = DxfClass::default();
        let attribs = [
            ("name", PyVal::Str(name.to_string())),
            ("cpp_class_name", PyVal::Str(def.cpp_class_name.clone())),
            ("app_name", PyVal::Str(def.app_name.clone())),
            ("flags", PyVal::Int(def.flags)),
            ("was_a_proxy", PyVal::Int(def.was_a_proxy)),
            ("is_an_entity", PyVal::Int(def.is_an_entity)),
        ];
        for (key, value) in attribs {
            class.set(key, &value).expect("table attributes are valid");
        }
        self.register([class]);
    }

    /// `get(name)`: the first class whose `dxf.name` equals `name`.
    pub fn get(&self, name: &str) -> Result<&DxfClass, PyErr> {
        self.iter()
            .find(|c| matches!(c.get("name"), Some(PyVal::Str(n)) if n == name))
            .ok_or(PyErr::DxfKeyError)
    }

    /// `add_required_classes(dxfversion)`.
    pub fn add_required_classes(&mut self, dxfversion: &str) {
        for name in table().required_names(dxfversion) {
            self.add_class(name);
        }
        let Some(doc) = &self.doc else {
            return;
        };
        let in_use = doc.dxf_types_in_use();
        let has = |t: &str| in_use.iter().any(|x| x == t);
        let mut wanted: Vec<&str> = Vec::new();
        let groups: [(&str, &[&str]); 8] = [
            ("IMAGE", &["IMAGE", "IMAGEDEF", "IMAGEDEF_REACTOR"]),
            ("PDFUNDERLAY", &["PDFDEFINITION", "PDFUNDERLAY"]),
            ("DWFUNDERLAY", &["DWFDEFINITION", "DWFUNDERLAY"]),
            ("DGNUNDERLAY", &["DGNDEFINITION", "DGNUNDERLAY"]),
            ("EXTRUDEDSURFACE", &["EXTRUDEDSURFACE", "ACDBASSOCEXTRUDEDSURFACEACTIONBODY"]),
            ("LOFTEDSURFACE", &["LOFTEDSURFACE", "ACDBASSOCLOFTEDSURFACEACTIONBODY"]),
            ("REVOLVEDSURFACE", &["REVOLVEDSURFACE", "ACDBASSOCREVOLVEDSURFACEACTIONBODY"]),
            ("SWEPTSURFACE", &["SWEPTSURFACE", "ACDBASSOCSWEPTSURFACEACTIONBODY"]),
        ];
        for (trigger, names) in groups {
            if has(trigger) {
                wanted.extend_from_slice(names);
            }
        }
        wanted.extend(in_use.iter().map(String::as_str));
        let wanted: Vec<String> = wanted.into_iter().map(str::to_string).collect();
        for name in wanted {
            self.add_class(&name);
        }
    }

    /// `export_dxf(tagwriter)` for a writer of the given DXF version.
    pub fn export_dxf(&self, dxfversion: &str) -> Result<String, PyErr> {
        let mut out = String::from("  0\nSECTION\n  2\nCLASSES\n");
        for class in self.iter() {
            class.export_dxf(dxfversion, &mut out)?;
        }
        out.push_str("  0\nENDSEC\n");
        Ok(out)
    }

    /// `update_instance_counters()`.
    pub fn update_instance_counters(&mut self) -> Result<(), PyErr> {
        let doc = self.doc.as_ref().ok_or(PyErr::AssertionError)?;
        if doc.dxfversion.as_str() < DXF2004 {
            return Ok(());
        }
        let mut counter: HashMap<&str, i64> = HashMap::new();
        for t in &doc.entity_types {
            *counter.entry(t.as_str()).or_insert(0) += 1;
        }
        let counts: Vec<i64> = self
            .classes
            .iter()
            .map(|(key, _)| key.0.as_deref().and_then(|n| counter.get(n).copied()).unwrap_or(0))
            .collect();
        for ((_, class), count) in self.classes.iter_mut().zip(counts) {
            class.set("instance_count", &PyVal::Int(count))?;
        }
        Ok(())
    }
}
