//! `ezdxf.sections.acdsdata.AcDsDataSection` driven by op-scripts.
//!
//! `acds_script(text|null, ops)` runs the ops against one section and returns
//! one result per op, or `{"error": name}` for the first failing op.

use crate::util::*;
use dxf_codec::tag::{DxfBinaryTag, DxfTag, TagValue};
use dxf_codec::text::{compile_text_partial, CompiledItem};
use serde_json::{json, Value};

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    match name {
        "acds_script" => Some(script(&a[0], &a[1])),
        "group_tags" => Some(group_tags_case(&a[0], &a[1])),
        _ => None,
    }
}

/// `group_tags(internal_tag_compiler(text), splitcode)` as flat `(code, value)` lists.
fn group_tags_case(src: &Value, splitcode: &Value) -> R {
    let (items, err) = compile_text_partial(text(src)?);
    let groups = group_tags(&items, int(splitcode)? as i32);
    // A compiler error surfaces once the generator reaches the failing tag.
    if let Some(e) = err {
        return Err(e.to_string());
    }
    Ok(Value::Array(
        groups.iter().map(|g| Value::Array(g.iter().flat_map(item_json).collect())).collect(),
    ))
}

const DEFAULT_SETUP: &str = include_str!("acds_default.txt");
const ACDS_VERSION: &str = "AC1027";
const CHUNK_SIZE: usize = 127;

type Tags = Vec<CompiledItem>;

fn item_code(i: &CompiledItem) -> i32 {
    match i {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

/// The tag value when it is a string, else `None` (never equals a str).
fn item_str(i: &CompiledItem) -> Option<&str> {
    match i {
        CompiledItem::Tag(DxfTag { value: TagValue::Str(s), .. }) => Some(s),
        _ => None,
    }
}

fn item_json(i: &CompiledItem) -> Vec<Value> {
    match i {
        CompiledItem::Tag(t) => vec![json!([t.code, t.value.to_json()])],
        CompiledItem::Binary(b) => vec![json!([b.code, b.to_hex_string()])],
        CompiledItem::Vertex(v) => v.dxftags().iter().map(|t| json!([t.code, t.value.to_json()])).collect(),
    }
}

fn tag(code: i32, value: TagValue) -> CompiledItem {
    CompiledItem::Tag(DxfTag::new(code, value))
}

fn is_pair(i: &CompiledItem, code: i32, s: &str) -> bool {
    item_code(i) == code && item_str(i) == Some(s)
}

/// `group_tags(tags, splitcode)`: tags before the first split tag are skipped.
fn group_tags(tags: &[CompiledItem], splitcode: i32) -> Vec<Tags> {
    let mut groups: Vec<Tags> = Vec::new();
    for t in tags {
        if item_code(t) == splitcode {
            groups.push(vec![t.clone()]);
        } else if let Some(g) = groups.last_mut() {
            g.push(t.clone());
        }
    }
    groups
}

struct Record {
    dxftype: CompiledItem,
    flags: CompiledItem,
    sections: Vec<Tags>,
}

impl Record {
    fn new(tags: &[CompiledItem]) -> Result<Self, String> {
        if tags.len() < 2 {
            return fail("IndexError");
        }
        Ok(Record {
            dxftype: tags[0].clone(),
            flags: tags[1].clone(),
            sections: group_tags(&tags[2..], 2),
        })
    }

    fn index(&self, name: &str) -> Option<usize> {
        self.sections.iter().position(|s| item_str(&s[0]) == Some(name))
    }

    fn get_section(&self, name: &str) -> Result<&Tags, String> {
        self.index(name).map(|i| &self.sections[i]).ok_or_else(|| "DXFKeyError".to_string())
    }

    fn replace(&mut self, section: Tags) {
        let name = item_str(&section[0]).map(str::to_string);
        match name.and_then(|n| self.index(&n)) {
            Some(i) => self.sections[i] = section,
            None => self.sections.push(section),
        }
    }

    fn acis_chunks(&self) -> Vec<Vec<u8>> {
        match self.get_section("ASM_Data") {
            Ok(s) => s
                .iter()
                .filter_map(|t| match t {
                    CompiledItem::Binary(b) if b.code == 310 => Some(b.data.clone()),
                    _ => None,
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    fn handle(&self) -> String {
        let Ok(section) = self.get_section("AcDbDs::ID") else {
            return String::new();
        };
        section
            .iter()
            .find(|t| item_code(t) == 320)
            .and_then(|t| item_str(t).map(str::to_string))
            .unwrap_or_default()
    }

    fn set_acis_data(&mut self, data: &[u8]) {
        let mut tags = vec![
            tag(2, TagValue::Str("ASM_Data".into())),
            tag(280, TagValue::Int(15)),
            tag(94, TagValue::Int(data.len() as i64)),
        ];
        for chunk in data.chunks(CHUNK_SIZE) {
            tags.push(CompiledItem::Binary(DxfBinaryTag { code: 310, data: chunk.to_vec() }));
        }
        self.replace(tags);
    }

    fn export(&self, out: &mut Vec<Value>) {
        for t in [&self.dxftype, &self.flags] {
            out.extend(item_json(t));
        }
        for s in &self.sections {
            s.iter().for_each(|t| out.extend(item_json(t)));
        }
    }
}

enum Entity {
    Data(Tags),
    Record(Record),
}

#[derive(Default)]
struct Section {
    section_info: Tags,
    entities: Vec<Entity>,
}

impl Section {
    fn load(entities: Vec<Tags>, pending: Option<String>) -> Result<Self, String> {
        let mut section = Section::default();
        let mut it = entities.into_iter();
        let head = match it.next() {
            Some(h) => h,
            None => return Err(pending.unwrap_or_else(|| "StopIteration".to_string())),
        };
        if !is_pair(&head[0], 0, "SECTION") {
            return fail("DXFStructureError");
        }
        let second = head.get(1).ok_or_else(|| "IndexError".to_string())?;
        if !is_pair(second, 2, "ACDSDATA") {
            return fail("DXFStructureError");
        }
        section.section_info = head;
        for tags in it {
            let is_record = item_str(&tags[0]) == Some("ACDSRECORD");
            section.entities.push(if is_record { Entity::Record(Record::new(&tags)?) } else { Entity::Data(tags) });
        }
        match pending {
            Some(e) => Err(e),
            None => Ok(section),
        }
    }

    fn from_text(text: &str) -> Result<Self, String> {
        let (items, err) = compile_text_partial(text);
        let mut groups = group_tags(&items, 0);
        let pending = err.map(|e| e.to_string());
        // The group being built when the compiler raises is never yielded.
        if pending.is_some() {
            groups.pop();
        }
        Section::load(groups, pending)
    }

    fn is_valid(&self) -> bool {
        !self.section_info.is_empty()
    }

    fn records(&self) -> Vec<&Record> {
        self.entities
            .iter()
            .filter_map(|e| match e {
                Entity::Record(r) => Some(r),
                Entity::Data(_) => None,
            })
            .collect()
    }

    fn has_records(&self) -> bool {
        !self.records().is_empty()
    }

    fn find_acis_record(&self, handle: &str) -> Option<usize> {
        self.entities.iter().position(|e| match e {
            Entity::Record(r) => r.index("ASM_Data").is_some() && r.handle() == handle,
            Entity::Data(_) => false,
        })
    }

    fn get_acis_data(&self, handle: &str) -> Vec<u8> {
        match self.find_acis_record(handle) {
            Some(i) => match &self.entities[i] {
                Entity::Record(r) => r.acis_chunks().concat(),
                Entity::Data(_) => Vec::new(),
            },
            None => Vec::new(),
        }
    }

    fn new_acis_data(&mut self, handle: &str, data: &[u8]) -> Result<(), String> {
        let tags = vec![
            tag(0, TagValue::Str("ACDSRECORD".into())),
            tag(90, TagValue::Int(1)),
            tag(2, TagValue::Str("AcDbDs::ID".into())),
            tag(280, TagValue::Int(10)),
            tag(320, TagValue::Str(handle.to_string())),
        ];
        let mut record = Record::new(&tags)?;
        record.set_acis_data(data);
        self.entities.push(Entity::Record(record));
        Ok(())
    }

    fn set_acis_data(&mut self, handle: &str, data: &[u8]) -> Result<(), String> {
        match self.find_acis_record(handle) {
            Some(i) => {
                if let Entity::Record(r) = &mut self.entities[i] {
                    r.set_acis_data(data);
                }
                Ok(())
            }
            None => self.new_acis_data(handle, data),
        }
    }

    fn del_acis_data(&mut self, handle: &str) {
        if let Some(i) = self.find_acis_record(handle) {
            self.entities.remove(i);
        }
    }

    fn export(&self) -> Vec<Value> {
        let mut out = Vec::new();
        if !self.is_valid() || !self.has_records() {
            return out;
        }
        self.section_info.iter().for_each(|t| out.extend(item_json(t)));
        for e in &self.entities {
            match e {
                Entity::Data(tags) => tags.iter().for_each(|t| out.extend(item_json(t))),
                Entity::Record(r) => r.export(&mut out),
            }
        }
        out.push(json!([0, "ENDSEC"]));
        out
    }
}

fn hex_bytes(v: &Value) -> Result<Vec<u8>, String> {
    let s = text(v)?;
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "ValueError".to_string()))
        .collect()
}

fn hex_string(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

fn record_at<'a>(s: &'a Section, idx: &Value) -> Result<&'a Record, String> {
    let i = int(idx)?;
    let records = s.records();
    let n = records.len() as i64;
    let j = if i < 0 { i + n } else { i };
    if j < 0 || j >= n {
        return fail("IndexError");
    }
    Ok(records[j as usize])
}

fn run_op(s: &mut Section, op: &[Value]) -> R {
    let name = text(&op[0])?;
    Ok(match name {
        "default" => {
            let version = text(&op[1])?;
            *s = if version >= ACDS_VERSION { Section::from_text(DEFAULT_SETUP)? } else { Section::default() };
            Value::Null
        }
        "is_valid" => Value::from(s.is_valid()),
        "has_records" => Value::from(s.has_records()),
        "n_entities" => Value::from(s.entities.len()),
        "entity_types" => Value::Array(
            s.entities
                .iter()
                .map(|e| match e {
                    Entity::Record(_) => Value::from("ACDSRECORD"),
                    Entity::Data(t) => Value::from(item_str(&t[0]).unwrap_or("")),
                })
                .collect(),
        ),
        "export" => Value::Array(s.export()),
        "records" => Value::Array(
            s.records()
                .iter()
                .map(|r| {
                    let names: Vec<Value> = r.sections.iter().map(|t| Value::from(item_str(&t[0]).unwrap_or(""))).collect();
                    json!([item_json(&r.flags), names, r.sections.len()])
                })
                .collect(),
        ),
        "has_section" => Value::from(record_at(s, &op[1])?.index(text(&op[2])?).is_some()),
        "get_section" => {
            let sec = record_at(s, &op[1])?.get_section(text(&op[2])?)?;
            Value::Array(sec.iter().flat_map(item_json).collect())
        }
        "asm_check" => {
            let sec = record_at(s, &op[1])?.get_section("ASM_Data")?;
            let total: usize = sec
                .iter()
                .filter_map(|t| match t {
                    CompiledItem::Binary(b) if b.code == 310 => Some(b.data.len()),
                    _ => None,
                })
                .sum();
            let declared = sec.get(2).ok_or_else(|| "IndexError".to_string())?;
            match declared {
                CompiledItem::Tag(DxfTag { value: TagValue::Int(n), .. }) => Value::from(*n == total as i64),
                _ => Value::from(false),
            }
        }
        "get_acis" => Value::from(hex_string(&s.get_acis_data(text(&op[1])?))),
        "find" => match s.find_acis_record(text(&op[1])?) {
            Some(i) => Value::from(i),
            None => Value::Null,
        },
        "del" => {
            s.del_acis_data(text(&op[1])?);
            Value::Null
        }
        "set" => {
            s.set_acis_data(text(&op[1])?, &hex_bytes(&op[2])?)?;
            Value::Null
        }
        "new" => {
            s.new_acis_data(text(&op[1])?, &hex_bytes(&op[2])?)?;
            Value::Null
        }
        _ => return fail("ValueError"),
    })
}

fn script(init: &Value, ops: &Value) -> R {
    let mut section = match init {
        Value::Null => Section::default(),
        v => Section::from_text(text(v)?)?,
    };
    let mut out = Vec::new();
    for op in arr(ops)? {
        out.push(run_op(&mut section, arr(op)?)?);
    }
    Ok(Value::Array(out))
}
