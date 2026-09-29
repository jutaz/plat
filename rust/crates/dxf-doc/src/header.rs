//! HEADER section, mirroring `src/ezdxf/sections/header.py`:
//! `HeaderSection`, `HeaderVar`, `CustomVars` and `header_validator`.

use crate::pyval::{array_double, py_float, py_int, PyErr, PyVal};
use crate::table::{table, version_specific_group_code, VarKind};
use dxf_codec::tag::{code_kind, CodeKind};
use dxf_codec::text::CompiledItem;

const HEADER_VAR_MARKER: i32 = 9;
const LATEST_DXF_VERSION: &str = "AC1032";
pub const DXF12: &str = "AC1009";
const CUSTOM_TAG: &str = "$CUSTOMPROPERTYTAG";
const CUSTOM_VALUE: &str = "$CUSTOMPROPERTY";

#[derive(Debug, Clone, PartialEq)]
pub struct HeaderVar {
    pub code: i32,
    pub value: PyVal,
}

impl HeaderVar {
    /// `HeaderVar.__str__`
    pub fn to_dxf_string(&self) -> Result<String, PyErr> {
        if self.code == 10 {
            let mut out = String::new();
            let mut code = self.code;
            for coord in self.value.iterate()? {
                out.push_str(&format!("{:>3}\n{}\n", code, coord.py_str()));
                code += 10;
            }
            return Ok(out);
        }
        Ok(format!("{:>3}\n{}\n", self.code, self.value.py_str()))
    }
}

#[derive(Debug, Clone, Default)]
pub struct CustomVars {
    pub properties: Vec<(PyVal, PyVal)>,
}

impl CustomVars {
    pub fn append(&mut self, tag: PyVal, value: &PyVal) {
        self.properties.push((tag, PyVal::Str(value.py_str())));
    }

    pub fn get(&self, tag: &PyVal) -> Option<PyVal> {
        self.properties.iter().find(|(key, _)| key.py_eq(tag)).map(|(_, v)| v.clone())
    }

    pub fn has_tag(&self, tag: &PyVal) -> bool {
        self.get(tag).is_some_and(|v| !v.is_none())
    }

    /// Mirrors the list mutation during iteration in `CustomVars.remove`:
    /// `list.remove(item)` drops the first equal item while the iterator
    /// keeps its index, so the element after a removed one is skipped.
    pub fn remove(&mut self, tag: &PyVal, all: bool) -> Result<(), PyErr> {
        let mut found = false;
        let mut index = 0;
        while index < self.properties.len() {
            let item = self.properties[index].clone();
            if item.0.py_eq(tag) {
                let first = self
                    .properties
                    .iter()
                    .position(|p| p.0.py_eq(&item.0) && p.1.py_eq(&item.1))
                    .expect("item is in the list");
                self.properties.remove(first);
                found = true;
                if !all {
                    return Ok(());
                }
            }
            index += 1;
        }
        if found {
            Ok(())
        } else {
            Err(PyErr::DxfValueError)
        }
    }

    pub fn replace(&mut self, tag: &PyVal, value: PyVal) -> Result<(), PyErr> {
        match self.properties.iter_mut().find(|(key, _)| key.py_eq(tag)) {
            Some(slot) => {
                slot.1 = value;
                Ok(())
            }
            None => Err(PyErr::DxfValueError),
        }
    }

    fn write(&self, out: &mut String) {
        for (tag, value) in &self.properties {
            out.push_str(&format!(
                "  9\n{CUSTOM_TAG}\n  1\n{}\n  9\n{CUSTOM_VALUE}\n  1\n{}\n",
                tag.py_str(),
                value.py_str()
            ));
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HeaderSection {
    vars: Vec<(String, HeaderVar)>,
    pub custom_vars: CustomVars,
}

/// Result of reading one tag through `header_validator`.
fn validated(
    items: &[CompiledItem],
    position: usize,
    expect_name: &mut bool,
) -> Result<(i32, PyVal), PyErr> {
    let (code, value) = PyVal::from_item(&items[position]);
    if *expect_name {
        if code != HEADER_VAR_MARKER {
            return Err(PyErr::DxfStructureError);
        }
        let name = match &value {
            PyVal::Str(s) => s,
            _ => return Err(PyErr::Unsupported),
        };
        if !name.starts_with('$') {
            return Err(PyErr::DxfValueError);
        }
        *expect_name = false;
    } else {
        *expect_name = true;
    }
    Ok((code, value))
}

/// `header_validator(tags)` consumed completely, like `list(...)`.
pub fn header_validator_count(items: &[CompiledItem]) -> Result<usize, PyErr> {
    let mut expect_name = true;
    for position in 0..items.len() {
        validated(items, position, &mut expect_name)?;
    }
    Ok(items.len())
}

impl HeaderSection {
    /// `HeaderSection.new(dxfversion)`
    pub fn new(dxfversion: &str) -> HeaderSection {
        let mut section = HeaderSection::default();
        for def in table().defs() {
            let value = def.default.clone();
            section.vars.push((def.name.clone(), HeaderVar { code: def.code, value }));
        }
        section
            .set_item("$ACADVER", &PyVal::Str(dxfversion.to_string()))
            .expect("$ACADVER is a string variable");
        section
    }

    pub fn new_latest() -> HeaderSection {
        Self::new(LATEST_DXF_VERSION)
    }

    /// `HeaderSection.load(tags)` for a tag sequence; `None` builds the
    /// default R12 header like a file without HEADER section.
    pub fn load(items: Option<&[CompiledItem]>) -> Result<HeaderSection, PyErr> {
        let Some(items) = items else {
            return Ok(Self::new(DXF12));
        };
        let mut section = HeaderSection::default();
        section.load_tags(items)?;
        Ok(section)
    }

    fn load_tags(&mut self, items: &[CompiledItem]) -> Result<(), PyErr> {
        let section_tag = items.first().ok_or(PyErr::StopIteration)?;
        let name_tag = items.get(1).ok_or(PyErr::StopIteration)?;
        if !is_str_tag(section_tag, 0, "SECTION") || !is_str_tag(name_tag, 2, "HEADER") {
            return Err(PyErr::DxfStructureError);
        }

        // `group_tags(header_validator(tags), splitcode=9)` is lazy: a group
        // is processed when the next split tag arrives, before the
        // validator looks at anything after that tag.
        let mut stack: Vec<PyVal> = Vec::new();
        let mut expect_name = true;
        let mut pending: Option<Vec<(i32, PyVal)>> = None;
        for position in 2..items.len() {
            let tag = validated(items, position, &mut expect_name)?;
            if tag.0 == HEADER_VAR_MARKER {
                if let Some(group) = pending.take() {
                    self.process_group(&group, &mut stack)?;
                }
                pending = Some(vec![tag]);
            } else if let Some(group) = pending.as_mut() {
                group.push(tag);
            }
        }
        if let Some(group) = pending.take() {
            self.process_group(&group, &mut stack)?;
        }

        // stack pops in file order: (tag, value) pairs; a dangling last
        // element is dropped.
        let mut pairs = stack.into_iter();
        while let (Some(tag), Some(value)) = (pairs.next(), pairs.next()) {
            self.custom_vars.append(tag, &value);
        }
        Ok(())
    }

    fn process_group(
        &mut self,
        group: &[(i32, PyVal)],
        stack: &mut Vec<PyVal>,
    ) -> Result<(), PyErr> {
        let name = match &group[0].1 {
            PyVal::Str(s) => s.clone(),
            _ => return Err(PyErr::Unsupported),
        };
        let value = group.get(1).ok_or(PyErr::IndexError)?;
        if name == CUSTOM_TAG || name == CUSTOM_VALUE {
            stack.push(value.1.clone());
        } else {
            self.put(&name, HeaderVar { code: value.0, value: value.1.clone() });
        }
        Ok(())
    }

    /// `OrderedDict` assignment: existing keys keep their position.
    fn put(&mut self, name: &str, var: HeaderVar) {
        match self.vars.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = var,
            None => self.vars.push((name.to_string(), var)),
        }
    }

    pub fn vars(&self) -> &[(String, HeaderVar)] {
        &self.vars
    }

    pub fn var(&self, name: &str) -> Option<&HeaderVar> {
        self.vars.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    pub fn len(&self) -> usize {
        self.vars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.vars.is_empty()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.var(name).is_some()
    }

    pub fn varnames(&self) -> Vec<String> {
        self.vars.iter().map(|(n, _)| n.clone()).collect()
    }

    /// `header[key]`
    pub fn get_item(&self, key: &str) -> Result<PyVal, PyErr> {
        self.var(key).map(|v| v.value.clone()).ok_or(PyErr::DxfKeyError)
    }

    /// `header.get(key, default)`
    pub fn get(&self, key: &str, default: PyVal) -> PyVal {
        self.var(key).map(|v| v.value.clone()).unwrap_or(default)
    }

    /// `header[key] = value`
    pub fn set_item(&mut self, key: &str, value: &PyVal) -> Result<(), PyErr> {
        let def = table().get(key).ok_or(PyErr::DxfKeyError)?;
        let var = match def.kind {
            VarKind::Single => {
                let cast = match code_kind(def.code) {
                    CodeKind::Double => py_float(value).map(PyVal::Float),
                    CodeKind::Str => Ok(PyVal::Str(value.py_str())),
                    _ => py_int(value).map(PyVal::Int),
                };
                let cast = cast.map_err(|e| match e {
                    PyErr::ValueError => PyErr::DxfValueError,
                    other => other,
                })?;
                HeaderVar { code: def.code, value: cast }
            }
            VarKind::Point2d | VarKind::Point3d => {
                let dims = if def.kind == VarKind::Point2d { 2 } else { 3 };
                let mut parts = Vec::with_capacity(dims);
                for i in 0..dims {
                    parts.push(value.index(i).map_err(|e| match e {
                        PyErr::IndexError => PyErr::DxfValueError,
                        other => other,
                    })?);
                }
                let coords = parts
                    .iter()
                    .map(|p| array_double(p).map(PyVal::Float))
                    .collect::<Result<Vec<_>, _>>()?;
                HeaderVar { code: 10, value: PyVal::Tuple(coords) }
            }
        };
        self.put(key, var);
        Ok(())
    }

    /// `del header[key]`
    pub fn del_item(&mut self, key: &str) -> Result<(), PyErr> {
        match self.vars.iter().position(|(n, _)| n == key) {
            Some(i) => {
                self.vars.remove(i);
                Ok(())
            }
            None => Err(PyErr::DxfKeyError),
        }
    }

    pub fn reset_wcs(&mut self) -> Result<(), PyErr> {
        let zero = PyVal::List(vec![PyVal::Int(0), PyVal::Int(0), PyVal::Int(0)]);
        let x = PyVal::List(vec![PyVal::Int(1), PyVal::Int(0), PyVal::Int(0)]);
        let y = PyVal::List(vec![PyVal::Int(0), PyVal::Int(1), PyVal::Int(0)]);
        let empty = PyVal::Str(String::new());
        self.set_item("$UCSBASE", &empty)?;
        self.set_item("$UCSNAME", &empty)?;
        self.set_item("$UCSORG", &zero)?;
        self.set_item("$UCSXDIR", &x)?;
        self.set_item("$UCSYDIR", &y)?;
        self.set_item("$UCSORTHOREF", &empty)?;
        self.set_item("$UCSORTHOVIEW", &PyVal::Int(0))?;
        for name in [
            "$UCSORGTOP",
            "$UCSORGBOTTOM",
            "$UCSORGLEFT",
            "$UCSORGRIGHT",
            "$UCSORGFRONT",
            "$UCSORGBACK",
        ] {
            self.set_item(name, &zero)?;
        }
        Ok(())
    }

    /// `header_vars_by_priority(hdrvars, dxfversion)`
    fn by_priority(&self, dxfversion: &str) -> Vec<(String, HeaderVar)> {
        let mut order: Vec<(i64, String, HeaderVar)> = Vec::new();
        for (name, var) in &self.vars {
            let Some(def) = table().get(name) else {
                continue;
            };
            if def.mindxf.as_str() <= dxfversion && dxfversion <= def.maxdxf.as_str() {
                order.push((def.priority, name.clone(), var.clone()));
            }
        }
        order.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        order.into_iter().map(|(_, n, v)| (n, v)).collect()
    }

    /// `HeaderSection.export_dxf(tagwriter)` for a text tag writer.
    pub fn export_dxf(&mut self, dxfversion: &str, write_handles: bool) -> Result<String, PyErr> {
        let mut out = String::from("  0\nSECTION\n  2\nHEADER\n");
        let save = self.get_item("$ACADVER")?;
        self.set_item("$ACADVER", &PyVal::Str(dxfversion.to_string()))?;
        for (name, var) in self.by_priority(dxfversion) {
            if !write_handles && name == "$HANDSEED" {
                continue;
            }
            if !var.value.is_none() {
                out.push_str(&format!("{:>3}\n{}\n", HEADER_VAR_MARKER, name));
                let code = version_specific_group_code(&name, dxfversion)?;
                let var = if code != var.code { HeaderVar { code, value: var.value } } else { var };
                out.push_str(&var.to_dxf_string()?);
            }
            if name == "$LASTSAVEDBY" {
                self.custom_vars.write(&mut out);
            }
        }
        self.set_item("$ACADVER", &save)?;
        out.push_str("  0\nENDSEC\n");
        Ok(out)
    }

    /// `str(header.hdrvars[name])`; a missing name is the plain `KeyError`.
    pub fn var_string(&self, name: &str) -> Result<String, PyErr> {
        self.var(name).ok_or(PyErr::KeyError)?.to_dxf_string()
    }
}

fn is_str_tag(item: &CompiledItem, code: i32, value: &str) -> bool {
    matches!(item, CompiledItem::Tag(t) if t.code == code
        && matches!(&t.value, dxf_codec::TagValue::Str(s) if s == value))
}
