//! `ezdxf.document.Drawing` object API (upstream test_422 / test_426): an
//! op-script interpreter over a document, `Drawing.from_tags`, the
//! `MetaData` dict interface (R12: XDATA of the modelspace BLOCK, R2000+:
//! `EZDXF_META` DICTIONARY), `encode_base64` / `decode_base64` and `units`.

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::factories::{self, Args, Attribs};
use crate::layout_core;
use crate::objects::{dict_add, dict_entries, new_object};
use crate::pyval::{PyErr, PyVal};
use crate::tables::{is_truthy, to_json, BLOCK_RECORD};
use dxf_codec::tag::{DxfTag, TagValue};
use dxf_codec::text::{compile_text, CompiledItem};
use serde_json::{json, Value};

const DXF12: &str = "AC1009";
const DXF2007: &str = "AC1021";
const MAX_STR_LEN: usize = 255;
const EZDXF_APPID: &str = "EZDXF";
const EZDXF_META: &str = "EZDXF_META";
const XDATA_STRING: i32 = 1000;
const UNITS_LIMIT: i64 = 25;
const MODEL_SPACE: &str = "*Model_Space";
const PAPER_SPACE: &str = "*Paper_Space";
const BASE64_LINE: usize = 57;
const BASE64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

const RELEASES: [(&str, &str); 11] = [
    ("AC1004", "R9"),
    ("AC1006", "R10"),
    ("AC1009", "R12"),
    ("AC1012", "R13"),
    ("AC1014", "R14"),
    ("AC1015", "R2000"),
    ("AC1018", "R2004"),
    ("AC1021", "R2007"),
    ("AC1024", "R2010"),
    ("AC1027", "R2013"),
    ("AC1032", "R2018"),
];

const TABLE_NAMES: [&str; 9] = ["layers", "linetypes", "appids", "dimstyles", "styles", "ucs", "views", "viewports", "block_records"];

pub fn acad_release(version: &str) -> &'static str {
    RELEASES.iter().find(|(v, _)| *v == version).map_or("unknown", |(_, r)| r)
}

/// `safe_string(s, MAX_STR_LEN)`.
fn safe_string(s: &str) -> String {
    s.replace('\r', "").replace("\n", "\\P").chars().take(MAX_STR_LEN).collect()
}

pub fn encode_base64_bytes(data: &[u8]) -> String {
    let mut out = String::new();
    for line in data.chunks(BASE64_LINE) {
        for group in line.chunks(3) {
            let n = group.iter().enumerate().fold(0u32, |acc, (i, &b)| acc | (b as u32) << (16 - 8 * i));
            for i in 0..4 {
                if i <= group.len() {
                    out.push(BASE64_ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out.push('\n');
    }
    out
}

/// `base64.b64decode`: characters outside the alphabet are discarded.
pub fn decode_base64_bytes(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        if c == b'=' {
            break;
        }
        let Some(v) = BASE64_ALPHABET.iter().position(|&a| a == c) else { continue };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 0xFF) as u8);
        }
    }
    out
}

fn text_item(value: &str) -> CompiledItem {
    CompiledItem::Tag(DxfTag::new(XDATA_STRING, TagValue::Str(value.to_string())))
}

impl Drawing {
    /// `Drawing.from_tags(compiled_tags)`.
    pub fn from_tags_text(text: &str) -> Res<Drawing> {
        let items = compile_text(text)?;
        let sections = dxf_codec::structure::load_dxf_structure(items.into_iter().map(Ok), false)?;
        Drawing::load_sections(&sections)
    }

    /// `Drawing.encode_base64`.
    pub fn encode_base64(&mut self) -> Res<String> {
        let text = self.write_string()?;
        Ok(encode_base64_bytes(text.replace('\n', "\r\n").as_bytes()))
    }

    /// `ezdxf.decode_base64`.
    pub fn decode_base64(data: &str) -> Res<Drawing> {
        let bytes = decode_base64_bytes(data);
        let text: Vec<u8> = String::from_utf8_lossy(&bytes).replace("\r\n", "\n").into_bytes();
        Drawing::load(&text)
    }

    pub fn acad_release(&self) -> &'static str {
        acad_release(&self.version)
    }

    /// `Drawing.encoding` as set by loading (`toencoding($DWGCODEPAGE)`).
    pub fn encoding(&self) -> &'static str {
        let codepage = match self.header.get("$DWGCODEPAGE", PyVal::Str("ANSI_1252".into())) {
            PyVal::Str(s) => s,
            _ => "ANSI_1252".into(),
        };
        dxf_codec::codepage::to_encoding(&codepage)
    }

    pub fn output_encoding(&self) -> &'static str {
        if self.version.as_str() >= DXF2007 {
            "utf-8"
        } else {
            self.encoding()
        }
    }

    /// `Drawing.units = n`.
    pub fn set_units_enum(&mut self, unit: i64) -> Res<()> {
        if !(0..UNITS_LIMIT).contains(&unit) {
            return Err(PyErr::ValueError);
        }
        self.header.set_item("$INSUNITS", &PyVal::Int(unit))
    }

    /// `[handle of e for e in doc.chain_layouts_and_blocks()]`.
    pub fn chain_layout_handles(&mut self) -> Res<Vec<String>> {
        let mut handles = Vec::new();
        for record in self.tables.iter_entries(BLOCK_RECORD) {
            for entity in layout_core::entities(&self.tables.db, record) {
                handles.push(self.tables.db.handle_of(entity)?.unwrap_or_default());
            }
        }
        Ok(handles)
    }

    fn is_r12(&self) -> bool {
        self.version.as_str() <= DXF12
    }

    fn model_block(&mut self) -> Res<Id> {
        let record = self.layouts.iter().map(|(_, l)| l).find(|l| l.name.to_uppercase() == "MODEL").ok_or(PyErr::Unsupported)?.block_record;
        self.db().alive(record)?.extra.block.ok_or(PyErr::Unsupported)
    }

    /// `R12MetaData._load`.
    fn r12_pairs(&mut self) -> Res<Vec<(String, String)>> {
        let block = self.model_block()?;
        let mut pairs = Vec::new();
        let Some((_, group)) = self.db().alive(block)?.entity.xdata.iter().find(|(appid, _)| appid == EZDXF_APPID) else {
            return Ok(pairs);
        };
        let values: Vec<&CompiledItem> = group.iter().skip(1).collect();
        let mut index = 0;
        while index + 1 < values.len() {
            let (CompiledItem::Tag(k), CompiledItem::Tag(v)) = (values[index], values[index + 1]) else { return Err(PyErr::Unsupported) };
            let (TagValue::Str(k), TagValue::Str(v)) = (&k.value, &v.value) else { return Err(PyErr::Unsupported) };
            match pairs.iter_mut().find(|(key, _): &&mut (String, String)| key == k) {
                Some(slot) => slot.1 = v.clone(),
                None => pairs.push((k.clone(), v.clone())),
            }
            index += 2;
        }
        Ok(pairs)
    }

    /// `R12MetaData._commit`.
    fn r12_commit(&mut self, pairs: &[(String, String)]) -> Res<()> {
        let block = self.model_block()?;
        let mut group = vec![CompiledItem::Tag(DxfTag::new(1001, TagValue::Str(EZDXF_APPID.into())))];
        for (k, v) in pairs {
            group.push(text_item(k));
            group.push(text_item(v));
        }
        let entity = &mut self.db().alive_mut(block)?.entity;
        match entity.xdata.iter_mut().find(|(appid, _)| appid == EZDXF_APPID) {
            Some(slot) => slot.1 = group,
            None => entity.xdata.push((EZDXF_APPID.into(), group)),
        }
        Ok(())
    }

    /// `doc.rootdict.get_required_dict(EZDXF_META, hard_owned=True)`.
    fn meta_dict(&mut self) -> Res<Id> {
        let root = self.rootdict;
        let existing = dict_entries(self.db(), root)?.iter().find(|(k, _)| k == EZDXF_META).map(|(_, h)| h.clone());
        if let Some(handle) = existing {
            let id = self.db().get(&handle).filter(|&id| self.tables.db.records[id].entity.alive).ok_or(PyErr::Unsupported)?;
            return match self.tables.db.records[id].extra.obj {
                Some(crate::entitydb::Obj::Dict { .. }) => Ok(id),
                _ => Err(PyErr::DxfStructureError),
            };
        }
        let owner = self.db().handle_of(root)?.ok_or(PyErr::Unsupported)?;
        let id = new_object(&mut self.tables.db, &mut self.objects, "DICTIONARY", &[("owner", json!(owner)), ("hard_owned", json!(true))])?;
        dict_add(&mut self.tables.db, root, EZDXF_META, id)?;
        Ok(id)
    }

    fn meta_entry(&mut self, key: &str) -> Res<Option<String>> {
        let dict = self.meta_dict()?;
        Ok(dict_entries(self.db(), dict)?.iter().find(|(k, _)| k == key).map(|(_, h)| h.clone()))
    }

    /// `MetaData.__contains__`.
    pub fn meta_contains(&mut self, key: &str) -> Res<bool> {
        let key = safe_string(key);
        if self.is_r12() {
            return Ok(self.r12_pairs()?.iter().any(|(k, _)| *k == key));
        }
        Ok(self.meta_entry(&key)?.is_some())
    }

    /// `MetaData.__getitem__`.
    pub fn meta_get(&mut self, key: &str) -> Res<String> {
        let key = safe_string(key);
        if self.is_r12() {
            return self.r12_pairs()?.into_iter().find(|(k, _)| *k == key).map(|(_, v)| v).ok_or(PyErr::KeyError);
        }
        let handle = self.meta_entry(&key)?.ok_or(PyErr::DxfKeyError)?;
        let id = self.db().get(&handle).ok_or(PyErr::Unsupported)?;
        match self.db().alive(id)?.entity.ns.get("value", json!("")).map_err(ns_err)? {
            Value::String(s) => Ok(s),
            _ => Err(PyErr::Unsupported),
        }
    }

    /// `MetaData.get(key, default)`.
    pub fn meta_get_default(&mut self, key: &str, default: &str) -> Res<String> {
        match self.meta_get(key) {
            Err(PyErr::KeyError | PyErr::DxfKeyError) => Ok(safe_string(default)),
            other => other,
        }
    }

    /// `MetaData.__setitem__`.
    pub fn meta_set(&mut self, key: &str, value: &str) -> Res<()> {
        let (key, value) = (safe_string(key), safe_string(value));
        if !self.is_r12() {
            return self.set_ezdxf_metadata(&key, &value);
        }
        let mut pairs = self.r12_pairs()?;
        match pairs.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => pairs.push((key, value)),
        }
        self.r12_commit(&pairs)
    }

    /// `MetaData.__delitem__`.
    pub fn meta_del(&mut self, key: &str) -> Res<()> {
        let key = safe_string(key);
        if self.is_r12() {
            let mut pairs = self.r12_pairs()?;
            let pos = pairs.iter().position(|(k, _)| *k == key).ok_or(PyErr::KeyError)?;
            pairs.remove(pos);
            return self.r12_commit(&pairs);
        }
        let dict = self.meta_dict()?;
        let handle = self.meta_entry(&key)?.ok_or(PyErr::DxfKeyError)?;
        let hard_owned = is_truthy(&self.db().alive(dict)?.entity.ns.attr("hard_owned").map_err(ns_err)?);
        if hard_owned {
            let id = self.db().get(&handle).ok_or(PyErr::Unsupported)?;
            self.objects.remove(id);
            self.tables.db.delete_entity(id)?;
        }
        dict_entries(self.db(), dict)?.retain(|(k, _)| *k != key);
        Ok(())
    }

    /// `MetaData.discard`.
    pub fn meta_discard(&mut self, key: &str) -> Res<()> {
        match self.meta_del(key) {
            Err(PyErr::KeyError | PyErr::DxfKeyError) => Ok(()),
            other => other,
        }
    }
}

fn str_of<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn table_of(step: &Value) -> usize {
    let name = str_of(step, "table");
    TABLE_NAMES.iter().position(|t| *t == name).unwrap_or_else(|| panic!("unknown table {name}"))
}

fn name_of(step: &Value) -> PyVal {
    PyVal::Str(str_of(step, "name").to_string())
}

fn header_json(value: PyVal) -> Res<Value> {
    to_json(&value)
}

fn attribs_of(step: &Value) -> Res<Attribs> {
    let Some(Value::Object(map)) = step.get("attribs") else { return Ok(Vec::new()) };
    map.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect()
}

fn layout_record(doc: &Drawing, name: &str) -> Res<Id> {
    Ok(doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
}

fn add_line(doc: &mut Drawing, step: &Value, record: Id) -> Res<Value> {
    let mut args = Args::default();
    for key in ["a", "b"] {
        args.positional.push(PyVal::from_json(&step[key])?);
    }
    let version = doc.version.clone();
    let id = factories::add(&mut doc.tables.db, &version, record, "add_line", &args, &Vec::new())?;
    Ok(json!(doc.tables.db.handle_of(id)?))
}

fn run_step(doc: &mut Drawing, step: &Value) -> Res<Value> {
    let op = str_of(step, "op");
    match op {
        "dxfversion" => Ok(json!(doc.version)),
        "acad_release" => Ok(json!(doc.acad_release())),
        "encoding" => Ok(json!(doc.encoding())),
        "output_encoding" => Ok(json!(doc.output_encoding())),
        "hasattr" => Ok(json!(["header", "layers", "styles", "linetypes", "blocks", "entities"].contains(&str_of(step, "name")))),
        "header_get" => header_json(doc.header.get_item(str_of(step, "key"))?),
        "units_set" => {
            doc.set_units_enum(step["value"].as_i64().expect("int"))?;
            Ok(Value::Null)
        }
        "table_len" => Ok(json!(doc.tables.len(table_of(step)))),
        "table_has" => Ok(json!(doc.tables.has(table_of(step), &name_of(step))?)),
        "table_get" => {
            let id = doc.tables.get(table_of(step), &name_of(step))?[0];
            Ok(doc.tables.db.alive(id)?.entity.ns.attr("name").map_err(ns_err)?)
        }
        "table_new" => {
            let attribs = attribs_of(step)?;
            let id = doc.tables.new_op(table_of(step), &name_of(step), attribs)?;
            Ok(doc.tables.db.alive(id)?.entity.ns.attr("name").map_err(ns_err)?)
        }
        "table_remove" => doc.tables.remove(table_of(step), &name_of(step)).map(|()| Value::Null),
        "entry_handle" => to_json(&doc.tables.handle_of(table_of(step), &name_of(step))?),
        "entry_attr" => {
            let id = doc.tables.get(table_of(step), &name_of(step))?[0];
            Ok(doc.tables.db.alive(id)?.entity.ns.attr(str_of(step, "attr")).map_err(ns_err)?)
        }
        "blocks_len" => Ok(json!(doc.blocks.len(&doc.tables))),
        "blocks_has" => Ok(json!(doc.blocks.contains(&doc.tables, &name_of(step))?)),
        "entities_len" => Ok(json!(doc.entities.len(&doc.tables))),
        "block_new" => {
            let base = PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]);
            doc.blocks.new_block(&mut doc.tables, &name_of(step), &base, Vec::new())?;
            Ok(Value::Null)
        }
        "msp_add_line" => {
            let record = layout_record(doc, MODEL_SPACE)?;
            add_line(doc, step, record)
        }
        "psp_add_line" => {
            let record = layout_record(doc, PAPER_SPACE)?;
            add_line(doc, step, record)
        }
        "block_add_line" => {
            let record = layout_record(doc, str_of(step, "name"))?;
            add_line(doc, step, record)
        }
        "chain_handles" => Ok(json!(doc.chain_layout_handles()?)),
        "encode_base64" => {
            let data = doc.encode_base64()?;
            Ok(json!(Drawing::decode_base64(&data)?.acad_release()))
        }
        "decode_base64" => Ok(json!(Drawing::decode_base64(str_of(step, "data"))?.acad_release())),
        "saveas" => doc.write_string().map(|_| Value::Null),
        "meta_contains" => Ok(json!(doc.meta_contains(str_of(step, "key"))?)),
        "meta_get" => Ok(json!(doc.meta_get(str_of(step, "key"))?)),
        "meta_get_default" => {
            let default = step.get("default").and_then(Value::as_str).unwrap_or("");
            Ok(json!(doc.meta_get_default(str_of(step, "key"), default)?))
        }
        "meta_marker" => Ok(json!(!doc.meta_get(str_of(step, "key"))?.is_empty())),
        "meta_set" => doc.meta_set(str_of(step, "key"), str_of(step, "value")).map(|()| Value::Null),
        "meta_del" => doc.meta_del(str_of(step, "key")).map(|()| Value::Null),
        "meta_discard" => doc.meta_discard(str_of(step, "key")).map(|()| Value::Null),
        "dimstyle_340" => crate::issues::dimstyle_style_handle(doc, str_of(step, "name")),
        _ => Err(PyErr::Unsupported),
    }
}

/// One case: `init` is `{"new": version}` or `{"tags": text}`, `steps` the
/// op-script; `reload` replaces the document by the re-read written file.
pub fn run_case(case: &Value) -> Res<Value> {
    let init = &case["init"];
    let mut doc = match (init.get("new").and_then(Value::as_str), init.get("tags").and_then(Value::as_str)) {
        (Some(version), _) => Drawing::new(version)?,
        (_, Some(text)) => Drawing::from_tags_text(text)?,
        _ => panic!("case needs init"),
    };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        let result = if str_of(step, "op") == "saveas_reload" {
            doc.write_string().and_then(|text| Drawing::load(text.as_bytes())).map(|loaded| {
                doc = loaded;
                Value::Null
            })
        } else {
            run_step(&mut doc, step)
        };
        out.push(match result {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}
