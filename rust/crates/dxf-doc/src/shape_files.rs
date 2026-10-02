//! Shape file (SHX) entries of the STYLE table on a `Drawing` (test_404a
//! `TestTextStyleTable`): `add_shx` / `get_shx` / `find_shx` / `discard_shx`,
//! `Textstyle.is_shape_file`, entry identity and the exported font names.
//! Op-script sessions on `Drawing::new`.

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::pyval::{PyErr, PyVal};
use crate::tables::STYLE;
use serde_json::{json, Value};

const SHAPE_FILE_FLAG: i64 = 1;
const FONT_CODE: &str = "3";

struct Session {
    doc: Drawing,
    names: Vec<(String, Id)>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step.get(key).and_then(Value::as_str).unwrap_or_else(|| panic!("step needs {key}"))
}

impl Session {
    fn id(&self, name: &str) -> Res<Id> {
        self.names.iter().rev().find(|(n, _)| n == name).map(|(_, i)| *i).ok_or(PyErr::KeyError)
    }

    fn bind(&mut self, step: &Value, id: Id) {
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            self.names.push((name.to_string(), id));
        }
    }

    fn attr(&self, id: Id, key: &str) -> Res<Value> {
        self.doc.tables.db.alive(id)?.entity.ns.attr(key).map_err(ns_err)
    }

    fn step(&mut self, step: &Value) -> Res<Value> {
        let file = || PyVal::Str(s(step, "name").to_string());
        match s(step, "op") {
            "add_shx" => {
                let id = self.doc.tables.add_shx(&file(), Vec::new())?;
                self.bind(step, id);
            }
            "get_shx" => {
                let id = self.doc.tables.get_shx(&file())?;
                self.bind(step, id);
            }
            "find_shx" => {
                let found = self.doc.tables.find_shx(&file())?;
                if let Some(id) = found {
                    self.bind(step, id);
                }
                return Ok(json!(found.is_some()));
            }
            "discard_shx" => self.doc.tables.discard_shx(&file())?,
            "attr" => return self.attr(self.id(s(step, "ref"))?, s(step, "key")),
            "is_shape_file" => {
                let id = self.id(s(step, "ref"))?;
                let named = self.attr(id, "name")?.as_str().map_or(false, |n| !n.is_empty());
                let flags = self.attr(id, "flags")?.as_i64().unwrap_or(0);
                return Ok(json!(!named && flags & SHAPE_FILE_FLAG != 0));
            }
            "same" => return Ok(json!(self.id(s(step, "a"))? == self.id(s(step, "b"))?)),
            "style_fonts" => {
                let version = self.doc.version.clone();
                let text = self.doc.tables.export_table(STYLE, &version)?;
                let lines: Vec<&str> = text.lines().collect();
                let fonts: Vec<&str> = lines.chunks(2).filter(|c| c[0].trim() == FONT_CODE).map(|c| c[1]).collect();
                return Ok(json!(fonts));
            }
            _ => return Err(PyErr::Unsupported),
        }
        Ok(Value::Null)
    }
}

pub fn run_session(case: &Value) -> Value {
    let version = case.get("version").and_then(Value::as_str).unwrap_or("AC1027");
    let doc = match Drawing::new(version) {
        Ok(doc) => doc,
        Err(e) => return json!({"error": e.to_string()}),
    };
    let mut st = Session { doc, names: Vec::new() };
    let out: Vec<Value> = case["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .map(|step| match st.step(step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        })
        .collect();
    json!({"ok": out})
}
