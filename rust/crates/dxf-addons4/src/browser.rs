//! Port of the pure data model of `ezdxf.addons.browser` (tags compiler, entity
//! index, history, search index, bookmarks, document wrapper). The Qt models
//! and widgets need PySide6 and are not part of this port.
//!
//! Tags cross the bridge as `[code, value]` pairs; an entity is a list of tags and is
//! referred to by its flat position in the section dict.

use crate::pyutil::{float, int, is_py_ws, py_index, py_split, Err};
use serde_json::{json, Value};
use std::collections::HashMap;

pub use crate::reflinks::get_reference_link;

type Res<T> = Result<T, Err>;

pub type Tag = (i64, String);
pub type Entity = Vec<Tag>;

const POINT_CODES: [i64; 20] = [
    10, 11, 12, 13, 14, 15, 16, 17, 18, 110, 111, 112, 210, 211, 212, 213, 1010, 1011, 1012, 1013,
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Float,
    Int,
    Str,
}

/// `TYPE_TABLE.get(code, str)`
fn tag_kind(code: i64) -> Kind {
    let r = |a: i64, b: i64| (a..b).contains(&code);
    if r(10, 60) || r(110, 150) || r(210, 240) || r(460, 470) || r(1010, 1060) {
        return Kind::Float;
    }
    if r(290, 300)
        || r(60, 80)
        || r(170, 180)
        || r(270, 290)
        || r(370, 390)
        || r(400, 410)
        || r(1060, 1071)
        || r(90, 100)
        || r(420, 430)
        || r(440, 460)
        || code == 1071
        || r(160, 170)
    {
        return Kind::Int;
    }
    Kind::Str
}

#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Int(i64),
    Float(f64),
    Str(String),
    Point(Vec<f64>),
}

pub type Compiled = (i64, Val);

fn to_float(v: &str) -> f64 {
    float(v).unwrap_or(f64::NAN)
}

pub fn compile_tags(tags: &[Tag]) -> Vec<Compiled> {
    let mut out = vec![];
    let mut index = 0;
    while index < tags.len() {
        let (code, value) = &tags[index];
        let code = *code;
        if POINT_CODES.contains(&code) {
            let Some((y_code, y_value)) = tags.get(index + 1) else {
                out.push((code, Val::Float(to_float(value))));
                return out;
            };
            if *y_code != code + 10 {
                out.push((code, Val::Float(to_float(value))));
                index += 1;
                continue;
            }
            let z = tags.get(index + 2).filter(|(zc, _)| *zc == code + 20);
            let mut p = vec![to_float(value), to_float(y_value)];
            if let Some((_, zv)) = z {
                p.push(to_float(zv));
                index += 3;
            } else {
                index += 2;
            }
            out.push((code, Val::Point(p)));
            continue;
        }
        let v = if code == 0 { value.trim_matches(is_py_ws) } else { value.as_str() };
        let compiled = match tag_kind(code) {
            Kind::Float => float(v).map(Val::Float),
            Kind::Int => int(v).map(Val::Int),
            Kind::Str => Some(Val::Str(v.to_string())),
        };
        out.push((code, compiled.unwrap_or_else(|| Val::Str(v.to_string()))));
        index += 1;
    }
    out
}

fn jfloat(x: f64) -> Value {
    if x.is_nan() {
        json!("nan")
    } else if x.is_infinite() {
        json!(if x > 0.0 { "inf" } else { "-inf" })
    } else {
        json!(x)
    }
}

pub fn jcompiled(tags: &[Compiled]) -> Value {
    Value::Array(
        tags.iter()
            .map(|(c, v)| match v {
                Val::Int(i) => json!([c, "int", i]),
                Val::Float(x) => json!([c, "float", jfloat(*x)]),
                Val::Str(s) => json!([c, "str", s]),
                Val::Point(p) => json!([c, "pt", p.iter().map(|x| jfloat(*x)).collect::<Vec<_>>()]),
            })
            .collect(),
    )
}

fn tags_of(v: &Value) -> Entity {
    v.as_array()
        .expect("tags")
        .iter()
        .map(|t| (t[0].as_i64().expect("code"), t[1].as_str().expect("value").to_string()))
        .collect()
}

fn jtags(e: &[Tag]) -> Value {
    Value::Array(e.iter().map(|(c, v)| json!([c, v])).collect())
}

pub fn compile_case(v: &Value) -> Value {
    jcompiled(&compile_tags(&tags_of(v)))
}

// ---------------------------------------------------------------- structure

pub type Sections = Vec<(String, Vec<Entity>)>;

fn group_tags(tags: &[Tag]) -> Vec<Entity> {
    let mut out: Vec<Entity> = vec![];
    for t in tags {
        if t.0 == 0 {
            out.push(vec![t.clone()]);
        } else if let Some(g) = out.last_mut() {
            g.push(t.clone());
        }
    }
    out
}

/// `ezdxf.lldxf.loader.load_dxf_structure`
pub fn load_dxf_structure(tags: &[Tag], ignore_missing_eof: bool) -> Res<Sections> {
    let is = |t: &Tag, name: &str| t.0 == 0 && t.1 == name;
    let mut sections: Sections = vec![];
    let mut section: Vec<Entity> = vec![];
    let mut eof = false;
    let inside = |s: &Vec<Entity>| !s.is_empty() && is(&s[0][0], "SECTION");
    let outside = |s: &Vec<Entity>| s.is_empty() || !is(&s[0][0], "SECTION");
    for entity in group_tags(tags) {
        let tag = &entity[0];
        if is(tag, "SECTION") {
            if inside(&section) {
                return Err("DXFStructureError");
            }
            section = vec![entity];
        } else if is(tag, "ENDSEC") {
            if outside(&section) {
                return Err("DXFStructureError");
            }
            let header = &section[0];
            if header.len() < 2 || header[1].0 != 2 {
                return Err("DXFStructureError");
            }
            let name = header[1].1.clone();
            let done = std::mem::take(&mut section);
            match sections.iter_mut().find(|(n, _)| *n == name) {
                Some(slot) => slot.1 = done,
                None => sections.push((name, done)),
            }
        } else if is(tag, "EOF") {
            eof = true;
        } else {
            section.push(entity);
        }
    }
    if inside(&section) || (!eof && !ignore_missing_eof) {
        return Err("DXFStructureError");
    }
    Ok(sections)
}

pub fn jsections(s: &Sections) -> Value {
    Value::Array(s.iter().map(|(n, ents)| json!([n, ents.iter().map(|e| jtags(e)).collect::<Vec<_>>()])).collect())
}

pub fn structure_case(tags: &Value, ignore_eof: bool) -> Res<Value> {
    load_dxf_structure(&tags_of(tags), ignore_eof).map(|s| jsections(&s))
}

// -------------------------------------------------------------- entity index

struct Entry {
    tags: usize,
    start: i64,
    prev: Option<usize>,
    next: Option<usize>,
}

pub struct EntityIndex {
    pub entities: Vec<Entity>,
    entries: Vec<Entry>,
    order: Vec<String>,
    map: HashMap<String, usize>,
    dummy: HashMap<usize, String>,
    max_line: i64,
}

/// `Tags.get_handle()`
fn tags_handle(e: &[Tag]) -> Option<&str> {
    if e.len() < 2 {
        return None;
    }
    if e[1].0 == 5 || e[1].0 == 105 {
        return Some(&e[1].1);
    }
    e.iter().find(|t| t.0 == 5 || t.0 == 105).map(|t| t.1.as_str())
}

impl EntityIndex {
    pub fn new(sections: &Sections) -> Res<Self> {
        let mut ix = EntityIndex {
            entities: vec![],
            entries: vec![],
            order: vec![],
            map: HashMap::new(),
            dummy: HashMap::new(),
            max_line: 0,
        };
        let mut start = 1i64;
        let mut dummy_handle = 1;
        let mut prev: Option<usize> = None;
        for (_, section) in sections {
            for tags in section {
                if tags.is_empty() {
                    return Err("AssertionError");
                }
                let flat = ix.entities.len();
                ix.entities.push(tags.clone());
                let handle = match tags_handle(tags) {
                    Some(h) => h.to_uppercase(),
                    None => {
                        let h = format!("*{dummy_handle:X}");
                        ix.dummy.insert(flat, h.clone());
                        dummy_handle += 1;
                        h
                    }
                };
                let id = ix.entries.len();
                ix.entries.push(Entry { tags: flat, start, prev, next: None });
                if let Some(p) = prev {
                    ix.entries[p].next = Some(id);
                }
                if ix.map.insert(handle.clone(), id).is_none() {
                    ix.order.push(handle);
                }
                prev = Some(id);
                start += tags.len() as i64 * 2;
            }
            start += 2;
        }
        ix.max_line = start - 3;
        Ok(ix)
    }

    pub fn contains(&self, handle: &str) -> bool {
        self.map.contains_key(&handle.to_uppercase())
    }

    pub fn max_line_number(&self) -> i64 {
        self.max_line
    }

    pub fn get(&self, handle: &str) -> Option<usize> {
        self.map.get(&handle.to_uppercase()).map(|&i| self.entries[i].tags)
    }

    pub fn get_handle(&self, entity: usize) -> Option<String> {
        let e = &self.entities[entity];
        if e.is_empty() {
            return None;
        }
        match tags_handle(e) {
            Some(h) => Some(h.to_string()),
            None => self.dummy.get(&entity).cloned(),
        }
    }

    fn lookup(&self, entity: usize) -> Option<Option<usize>> {
        let h = self.get_handle(entity).filter(|h| !h.is_empty())?;
        Some(self.map.get(&h).copied())
    }

    pub fn next_entity(&self, entity: usize) -> Res<usize> {
        match self.lookup(entity) {
            None => Ok(entity),
            Some(None) => Err("AttributeError"),
            Some(Some(i)) => Ok(self.entries[i].next.map(|n| self.entries[n].tags).unwrap_or(entity)),
        }
    }

    pub fn previous_entity(&self, entity: usize) -> Res<usize> {
        match self.lookup(entity) {
            None => Ok(entity),
            Some(None) => Err("AttributeError"),
            Some(Some(i)) => Ok(self.entries[i].prev.map(|n| self.entries[n].tags).unwrap_or(entity)),
        }
    }

    pub fn get_start_line_for_entity(&self, entity: usize) -> i64 {
        match self.lookup(entity) {
            Some(Some(i)) => self.entries[i].start,
            _ => 0,
        }
    }

    pub fn get_entity_at_line(&self, number: i64) -> Option<usize> {
        let mut tags = None;
        for key in &self.order {
            let entry = &self.entries[self.map[key]];
            if entry.start > number {
                return tags;
            }
            tags = Some(entry.tags);
        }
        tags
    }
}

/// `get_row_from_line_number`; `arity` is the number of coordinates for vertex tags.
pub fn get_row_from_line_number(arity: &[Option<usize>], start_line: i64, select_line: i64) -> i64 {
    let count = select_line - start_line;
    let mut lines = 0i64;
    let mut row = 0i64;
    for a in arity {
        if lines >= count {
            return row;
        }
        lines += a.map(|n| n as i64 * 2).unwrap_or(2);
        row += 1;
    }
    row
}

pub fn row_case(entity: &Value, start: i64, select: i64) -> Value {
    let arity: Vec<Option<usize>> = entity
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t[1].as_u64().map(|n| n as usize))
        .collect();
    json!(get_row_from_line_number(&arity, start, select))
}

/// `dxfstr` for str and int tags (`"%3d\n%s\n"`).
pub fn dxfstr(tags: &[Tag]) -> String {
    tags.iter().map(|(c, v)| format!("{c:>3}\n{v}\n")).collect()
}

fn jopt(i: Option<usize>) -> Value {
    i.map(|i| json!(i)).unwrap_or(Value::Null)
}

/// args: source, with_doc, ops
pub fn index_case(src: &Value, with_doc: bool, ops: &Value) -> Res<Value> {
    let sections: Sections = if let Some(s) = src.get("sections") {
        s.as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_array().unwrap().iter().map(tags_of).collect()))
            .collect()
    } else {
        load_dxf_structure(&tags_of(&src["tags"]), true)?
    };
    let has_index = !(with_doc && sections.is_empty());
    let ix = EntityIndex::new(&sections)?;
    let mut out = vec![];
    for op in ops.as_array().unwrap() {
        let o = op.as_array().unwrap();
        let s = |i: usize| o[i].as_str().unwrap();
        let n = |i: usize| o[i].as_i64().unwrap();
        let u = |i: usize| o[i].as_u64().unwrap() as usize;
        let r: Res<Value> = match o[0].as_str().unwrap() {
            name if name.starts_with("doc_") && !with_doc => Err("AttributeError"),
            "contains" => Ok(json!(ix.contains(s(1)))),
            "get" => Ok(jopt(ix.get(s(1)))),
            "handle" => Ok(ix.get_handle(u(1)).map(|h| json!(h)).unwrap_or(Value::Null)),
            "next" => ix.next_entity(u(1)).map(|i| json!(i)),
            "prev" => ix.previous_entity(u(1)).map(|i| json!(i)),
            "max_line" => Ok(json!(ix.max_line_number())),
            "start" => Ok(json!(ix.get_start_line_for_entity(u(1)))),
            "at_line" => Ok(jopt(ix.get_entity_at_line(n(1)))),
            "doc_max" => Ok(json!(if has_index { ix.max_line_number() } else { 1 })),
            "doc_get" => Ok(if has_index { jopt(ix.get(s(1))) } else { Value::Null }),
            "doc_line" => Ok(json!(if has_index { ix.get_start_line_for_entity(u(1)) + n(2) * 2 } else { 0 })),
            "doc_at_line" => Ok(if has_index { jopt(ix.get_entity_at_line(n(1))) } else { Value::Null }),
            "doc_handle" if !has_index => Err("AttributeError"),
            "doc_handle" => Ok(ix.get_handle(u(1)).map(|h| json!(h)).unwrap_or(Value::Null)),
            other => panic!("unknown index op {other}"),
        };
        out.push(r.unwrap_or_else(|e| json!({"error": e})));
    }
    Ok(json!({"entities": ix.entities.iter().map(|e| jtags(e)).collect::<Vec<_>>(), "results": out}))
}

// ------------------------------------------------------------------ history

#[derive(Default)]
pub struct EntityHistory {
    history: Vec<usize>,
    index: usize,
    time_travel: Vec<usize>,
}

impl EntityHistory {
    pub fn append(&mut self, entity: usize) {
        if !self.time_travel.is_empty() {
            self.history.append(&mut self.time_travel);
        }
        let count = self.history.len();
        if count > 0 && *self.history.last().unwrap() == entity {
            return;
        }
        self.index = count;
        self.history.push(entity);
    }

    fn time_wrap(&mut self, index: usize) -> usize {
        self.index = index;
        let e = self.history[index];
        self.time_travel.push(e);
        e
    }

    pub fn back(&mut self) -> Option<usize> {
        if self.history.is_empty() {
            return None;
        }
        if self.index >= 1 {
            let i = self.index - 1;
            Some(self.time_wrap(i))
        } else {
            Some(self.history[0])
        }
    }

    pub fn forward(&mut self) -> Option<usize> {
        if self.history.is_empty() {
            return None;
        }
        let index = self.index + 1;
        if index < self.history.len() {
            Some(self.time_wrap(index))
        } else {
            self.history.last().copied()
        }
    }

    pub fn clear(&mut self) {
        self.history.clear();
        self.time_travel.clear();
        self.index = 0;
    }
}

pub fn history_case(ops: &Value) -> Value {
    let mut h = EntityHistory::default();
    let mut out = vec![];
    for op in ops.as_array().unwrap() {
        let o = op.as_array().unwrap();
        out.push(match o[0].as_str().unwrap() {
            "append" => {
                h.append(o[1].as_u64().unwrap() as usize);
                Value::Null
            }
            "back" => jopt(h.back()),
            "forward" => jopt(h.forward()),
            "clear" => {
                h.clear();
                Value::Null
            }
            "len" => json!(h.history.len()),
            "index" => json!(h.index),
            "content" => json!(h.history),
            other => panic!("unknown history op {other}"),
        });
    }
    Value::Array(out)
}

// ------------------------------------------------------------- search index

pub struct SearchIndex {
    entities: Vec<Entity>,
    cur_entity: usize,
    cur_tag: i64,
    term: Option<String>,
    term_lower: Option<String>,
    end: bool,
    case_insensitive: bool,
    whole_words: bool,
    numbers: bool,
}

type Found = (Option<usize>, i64);
const NOT_FOUND: Found = (None, -1);

impl SearchIndex {
    pub fn new(entities: Vec<Entity>) -> Self {
        let end = entities.is_empty();
        SearchIndex {
            entities,
            cur_entity: 0,
            cur_tag: 0,
            term: None,
            term_lower: None,
            end,
            case_insensitive: true,
            whole_words: false,
            numbers: false,
        }
    }

    pub fn reset_cursor(&mut self, backward: bool) {
        self.cur_entity = 0;
        self.cur_tag = 0;
        let count = self.entities.len();
        if count == 0 {
            self.end = true;
            return;
        }
        self.end = false;
        if backward {
            self.cur_entity = count - 1;
            self.cur_tag = self.entities[count - 1].len() as i64 - 1;
        }
    }

    fn entity_at(&self, i: usize) -> Res<&Entity> {
        self.entities.get(i).ok_or("IndexError")
    }

    pub fn move_cursor_forward(&mut self) -> Res<()> {
        if self.entities.is_empty() {
            return Ok(());
        }
        let len = self.entity_at(self.cur_entity)?.len() as i64;
        let tag_index = self.cur_tag + 1;
        if tag_index >= len {
            let ei = self.cur_entity + 1;
            if ei < self.entities.len() {
                self.cur_entity = ei;
                self.cur_tag = 0;
            } else {
                self.end = true;
            }
        } else {
            self.cur_tag = tag_index;
        }
        Ok(())
    }

    pub fn move_cursor_backward(&mut self) {
        if self.entities.is_empty() {
            return;
        }
        let tag_index = self.cur_tag - 1;
        if tag_index < 0 {
            if self.cur_entity >= 1 {
                self.cur_entity -= 1;
                self.cur_tag = self.entities[self.cur_entity].len() as i64 - 1;
            } else {
                self.end = true;
            }
        } else {
            self.cur_tag = tag_index;
        }
    }

    pub fn current_entity(&self) -> Res<Found> {
        if !self.entities.is_empty() && !self.end {
            self.entity_at(self.cur_entity)?;
            return Ok((Some(self.cur_entity), self.cur_tag));
        }
        Ok(NOT_FOUND)
    }

    pub fn set_current_entity(&mut self, entity: &Entity, tag_index: i64) {
        self.cur_tag = tag_index;
        match self.entities.iter().position(|e| e == entity) {
            Some(i) => self.cur_entity = i,
            None => self.reset_cursor(false),
        }
    }

    pub fn update_entities(&mut self, entities: Vec<Entity>) -> Res<()> {
        let (cur, index) = self.current_entity()?;
        let current = cur.map(|i| self.entities[i].clone());
        self.entities = entities;
        if let Some(c) = current {
            self.set_current_entity(&c, index);
        }
        Ok(())
    }

    pub fn find(&mut self, term: &str, backward: bool, reset_index: bool) -> Res<Found> {
        self.term = Some(term.to_string());
        self.term_lower = Some(term.to_lowercase());
        if reset_index {
            self.reset_cursor(backward);
        }
        if !self.entities.is_empty() && !self.end {
            if backward {
                self.find_backwards()
            } else {
                self.find_forward()
            }
        } else {
            Ok(NOT_FOUND)
        }
    }

    pub fn find_forward(&mut self) -> Res<Found> {
        self.search(true)
    }

    pub fn find_backwards(&mut self) -> Res<Found> {
        self.search(false)
    }

    fn search(&mut self, forward: bool) -> Res<Found> {
        let has_term = self.term.as_deref().map(|t| !t.is_empty()).unwrap_or(false);
        if self.entities.is_empty() || !has_term || self.end {
            return Ok(NOT_FOUND);
        }
        while !self.end {
            let (entity, tag_index) = self.current_entity()?;
            let entity = entity.expect("not at end");
            if forward {
                self.move_cursor_forward()?;
            } else {
                self.move_cursor_backward();
            }
            let tags = &self.entities[entity];
            let i = py_index(tags.len(), tag_index).ok_or("IndexError")?;
            if self.matches(tags[i].0, &tags[i].1) {
                return Ok((Some(entity), tag_index));
            }
        }
        Ok(NOT_FOUND)
    }

    fn matches(&self, code: i64, value: &str) -> bool {
        if tag_kind(code) != Kind::Str && !self.numbers {
            return false;
        }
        let (term, value) = if self.case_insensitive {
            (self.term_lower.as_deref().unwrap_or(""), value.to_lowercase())
        } else {
            (self.term.as_deref().unwrap_or(""), value.to_string())
        };
        if self.whole_words {
            py_split(&value).iter().any(|w| *w == term)
        } else {
            value.contains(term)
        }
    }
}

fn jfound(f: Found) -> Value {
    json!([jopt(f.0), f.1])
}

pub fn search_case(entities: &Value, ops: &Value) -> Value {
    let mut s = SearchIndex::new(entities.as_array().unwrap().iter().map(tags_of).collect());
    let mut out = vec![];
    for op in ops.as_array().unwrap() {
        let o = op.as_array().unwrap();
        let r: Res<Value> = match o[0].as_str().unwrap() {
            "find" => s.find(o[1].as_str().unwrap(), o[2].as_bool().unwrap(), o[3].as_bool().unwrap()).map(jfound),
            "find_forward" => s.find_forward().map(jfound),
            "find_backwards" => s.find_backwards().map(jfound),
            "reset" => {
                s.reset_cursor(o[1].as_bool().unwrap());
                Ok(Value::Null)
            }
            "forward" => (0..o[1].as_u64().unwrap()).try_for_each(|_| s.move_cursor_forward()).map(|_| Value::Null),
            "backward" => {
                (0..o[1].as_u64().unwrap()).for_each(|_| s.move_cursor_backward());
                Ok(Value::Null)
            }
            "cursor" => Ok(json!([s.cur_entity, s.cur_tag])),
            "end" => Ok(json!(s.end)),
            "current" => s.current_entity().map(jfound),
            "term" => Ok(s.term.as_ref().map(|t| json!(t)).unwrap_or(Value::Null)),
            "case_insensitive" => {
                s.case_insensitive = o[1].as_bool().unwrap();
                Ok(Value::Null)
            }
            "whole_words" => {
                s.whole_words = o[1].as_bool().unwrap();
                Ok(Value::Null)
            }
            "numbers" => {
                s.numbers = o[1].as_bool().unwrap();
                Ok(Value::Null)
            }
            "set_current" => {
                s.set_current_entity(&tags_of(&o[1]), o[2].as_i64().unwrap());
                Ok(Value::Null)
            }
            "update" => s
                .update_entities(o[1].as_array().unwrap().iter().map(tags_of).collect())
                .map(|_| Value::Null),
            other => panic!("unknown search op {other}"),
        };
        out.push(r.unwrap_or_else(|e| json!({"error": e})));
    }
    Value::Array(out)
}

// ---------------------------------------------------------------- bookmarks

#[derive(Default)]
pub struct Bookmarks {
    items: Vec<(String, String, i64)>,
}

impl Bookmarks {
    pub fn add(&mut self, name: &str, handle: &str, offset: i64) {
        let item = (name.to_string(), handle.to_string(), offset);
        match self.items.iter_mut().find(|b| b.0 == name) {
            Some(slot) => *slot = item,
            None => self.items.push(item),
        }
    }

    pub fn get(&self, name: &str) -> Option<&(String, String, i64)> {
        self.items.iter().find(|b| b.0 == name)
    }

    pub fn discard(&mut self, name: &str) {
        self.items.retain(|b| b.0 != name);
    }
}

pub fn bookmarks_case(ops: &Value) -> Value {
    let mut b = Bookmarks::default();
    let mut out = vec![];
    for op in ops.as_array().unwrap() {
        let o = op.as_array().unwrap();
        out.push(match o[0].as_str().unwrap() {
            "add" => {
                b.add(o[1].as_str().unwrap(), o[2].as_str().unwrap(), o[3].as_i64().unwrap());
                Value::Null
            }
            "get" => b.get(o[1].as_str().unwrap()).map(|(n, h, f)| json!([n, h, f])).unwrap_or(Value::Null),
            "names" => json!(b.items.iter().map(|i| i.0.clone()).collect::<Vec<_>>()),
            "discard" => {
                b.discard(o[1].as_str().unwrap());
                Value::Null
            }
            "clear" => {
                b.items.clear();
                Value::Null
            }
            other => panic!("unknown bookmarks op {other}"),
        });
    }
    Value::Array(out)
}
