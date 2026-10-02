//! `GeoData.get_crs`, `get_crs_transformation` and `decoded_units`
//! (`src/ezdxf/entities/geodata.py`): the definition string is parsed like
//! `xml.etree.ElementTree.fromstring` after `_remove_xml_namespaces`.
//!
//! Only the element tree surface the oracle reads is modelled: tag, attributes,
//! the text before the first child and the children. Malformed input maps to
//! `InvalidGeoDataException`, like the `ElementTree.ParseError` handler.

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Obj, Res};
use crate::layer_ovr::objects_new_entity;
use crate::pyval::PyErr;
use dxf_math::Matrix44;
use serde_json::{json, Value};

const INVALID_GEODATA: PyErr = PyErr::Named("InvalidGeoDataException");
const LOCAL_GRID: i64 = 1;
const SCALE_NONE: i64 = 1;
const ISCLOSE_REL: f64 = 1e-9;
const ISCLOSE_ABS: f64 = 1e-12;

#[derive(Debug, Default)]
struct Element {
    tag: String,
    attribs: Vec<(String, String)>,
    text: Option<String>,
    children: Vec<Element>,
}

impl Element {
    fn get(&self, name: &str) -> Option<&str> {
        self.attribs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    fn find(&self, tag: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.tag == tag)
    }

    fn descendants<'a>(&'a self, tag: &str, out: &mut Vec<&'a Element>) {
        for child in &self.children {
            if child.tag == tag {
                out.push(child);
            }
            child.descendants(tag, out);
        }
    }
}

/// `re.sub('xmlns="[^"]*"', "", s)`.
fn remove_xml_namespaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("xmlns=\"") {
        let after = &rest[start + 7..];
        match after.find('"') {
            Some(end) => {
                out.push_str(&rest[..start]);
                rest = &after[end + 1..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
}

type Parsed<T> = Result<T, ()>;

fn is_name_start(c: char) -> bool {
    c == '_' || c == ':' || c.is_alphabetic()
}

fn is_name_char(c: char) -> bool {
    is_name_start(c) || c.is_numeric() || c == '-' || c == '.'
}

fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r') || ('\u{20}'..='\u{D7FF}').contains(&c) || ('\u{E000}'..='\u{FFFD}').contains(&c) || c >= '\u{10000}'
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn starts(&self, s: &str) -> bool {
        self.rest().starts_with(s)
    }

    fn skip_ws(&mut self) {
        let trimmed = self.rest().trim_start_matches([' ', '\t', '\r', '\n']);
        self.pos = self.src.len() - trimmed.len();
    }

    fn skip_until(&mut self, end: &str) -> Parsed<&'a str> {
        let rest = self.rest();
        let at = rest.find(end).ok_or(())?;
        self.pos += at + end.len();
        Ok(&rest[..at])
    }

    fn name(&mut self) -> Parsed<String> {
        let rest = self.rest();
        let mut chars = rest.char_indices();
        match chars.next() {
            Some((_, c)) if is_name_start(c) => {}
            _ => return Err(()),
        }
        let end = chars.find(|&(_, c)| !is_name_char(c)).map_or(rest.len(), |(i, _)| i);
        self.pos += end;
        Ok(rest[..end].to_string())
    }

    /// Comments and processing instructions; `true` if one was consumed.
    fn misc(&mut self) -> Parsed<bool> {
        if self.starts("<!--") {
            self.pos += 4;
            let body = self.skip_until("-->")?;
            if body.contains("--") || body.ends_with('-') {
                return Err(());
            }
            return Ok(true);
        }
        if self.starts("<?") {
            self.pos += 2;
            self.skip_until("?>")?;
            return Ok(true);
        }
        Ok(false)
    }

    fn reference(&mut self) -> Parsed<char> {
        // positioned after '&'
        let body = self.skip_until(";")?;
        match body {
            "lt" => Ok('<'),
            "gt" => Ok('>'),
            "amp" => Ok('&'),
            "quot" => Ok('"'),
            "apos" => Ok('\''),
            _ => {
                let digits = body.strip_prefix('#').ok_or(())?;
                let code = match digits.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => digits.parse::<u32>(),
                }
                .map_err(|_| ())?;
                char::from_u32(code).filter(|c| is_xml_char(*c)).ok_or(())
            }
        }
    }

    fn attribute_value(&mut self) -> Parsed<String> {
        let quote = self.rest().chars().next().filter(|c| *c == '"' || *c == '\'').ok_or(())?;
        self.pos += 1;
        let mut out = String::new();
        loop {
            let c = self.rest().chars().next().ok_or(())?;
            self.pos += c.len_utf8();
            match c {
                c if c == quote => return Ok(out),
                '<' => return Err(()),
                '&' => out.push(self.reference()?),
                '\t' | '\n' | '\r' => out.push(' '),
                c if is_xml_char(c) => out.push(c),
                _ => return Err(()),
            }
        }
    }

    fn element(&mut self, scopes: &mut Vec<Vec<String>>) -> Parsed<Element> {
        self.pos += 1; // '<'
        let tag = self.name()?;
        let mut attribs: Vec<(String, String)> = Vec::new();
        loop {
            let before = self.pos;
            self.skip_ws();
            if self.starts("/>") || self.starts(">") {
                break;
            }
            if self.pos == before {
                return Err(());
            }
            let key = self.name()?;
            self.skip_ws();
            if !self.starts("=") {
                return Err(());
            }
            self.pos += 1;
            self.skip_ws();
            let value = self.attribute_value()?;
            if attribs.iter().any(|(k, _)| *k == key) {
                return Err(());
            }
            attribs.push((key, value));
        }
        let declared: Vec<String> = attribs.iter().filter_map(|(k, _)| k.strip_prefix("xmlns:").map(str::to_string)).collect();
        scopes.push(declared);
        let bound = |name: &str, scopes: &Vec<Vec<String>>| -> bool {
            match name.split_once(':') {
                None => true,
                Some(("xml", _)) | Some(("xmlns", _)) => true,
                Some((prefix, local)) => !prefix.is_empty() && !local.is_empty() && scopes.iter().any(|s| s.iter().any(|p| p == prefix)),
            }
        };
        if !bound(&tag, scopes) || attribs.iter().any(|(k, _)| !bound(k, scopes)) {
            return Err(());
        }
        let mut element = Element { tag: tag.clone(), attribs: Vec::new(), text: None, children: Vec::new() };
        element.attribs = attribs;
        if self.starts("/>") {
            self.pos += 2;
            scopes.pop();
            return Ok(element);
        }
        self.pos += 1; // '>'
        let mut text = String::new();
        loop {
            if self.starts("</") {
                self.pos += 2;
                let close = self.name()?;
                self.skip_ws();
                if close != tag || !self.starts(">") {
                    return Err(());
                }
                self.pos += 1;
                break;
            }
            if self.starts("<![CDATA[") {
                self.pos += 9;
                let body = self.skip_until("]]>")?;
                if !body.chars().all(is_xml_char) {
                    return Err(());
                }
                text.push_str(body);
                continue;
            }
            if self.starts("<!") {
                if self.starts("<!--") {
                    self.misc()?;
                    continue;
                }
                return Err(());
            }
            if self.starts("<?") {
                self.misc()?;
                continue;
            }
            if self.starts("<") {
                if element.children.is_empty() && !text.is_empty() {
                    element.text = Some(std::mem::take(&mut text));
                } else if element.children.is_empty() {
                    element.text = None;
                }
                let child = self.element(scopes)?;
                element.children.push(child);
                continue;
            }
            let c = self.rest().chars().next().ok_or(())?;
            self.pos += c.len_utf8();
            let target = if element.children.is_empty() { &mut text } else { &mut String::new() };
            match c {
                '&' => target.push(self.reference()?),
                '\r' => {
                    if self.starts("\n") {
                        self.pos += 1;
                    }
                    target.push('\n');
                }
                ']' if self.starts("]>") => return Err(()),
                c if is_xml_char(c) => target.push(c),
                _ => return Err(()),
            }
        }
        if element.children.is_empty() && !text.is_empty() {
            element.text = Some(text);
        }
        scopes.pop();
        Ok(element)
    }

    fn document(&mut self) -> Parsed<Element> {
        if self.starts("<?xml") {
            self.skip_until("?>")?;
        }
        loop {
            self.skip_ws();
            if self.starts("<!DOCTYPE") {
                let rest = self.rest();
                let end = rest.find('>').ok_or(())?;
                if rest[..end].contains('[') {
                    return Err(());
                }
                self.pos += end + 1;
                continue;
            }
            if !self.misc()? {
                break;
            }
        }
        if !self.starts("<") {
            return Err(());
        }
        let root = self.element(&mut Vec::new())?;
        loop {
            self.skip_ws();
            if self.rest().is_empty() {
                return Ok(root);
            }
            if !self.misc()? {
                return Err(());
            }
        }
    }
}

fn parse(text: &str) -> Parsed<Element> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    Parser { src: text, pos: 0 }.document()
}

/// Python `int(text)` for an attribute value.
fn py_int(text: &str) -> Option<i64> {
    let trimmed = text.trim_matches(|c: char| c.is_whitespace());
    let (negative, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let valid = !digits.is_empty()
        && !digits.starts_with('_')
        && !digits.ends_with('_')
        && !digits.contains("__")
        && digits.chars().all(|c| c.is_ascii_digit() || c == '_');
    if !valid {
        return None;
    }
    let value: i64 = digits.replace('_', "").parse().ok()?;
    Some(if negative { -value } else { value })
}

/// `GeoData.get_crs` on a definition string.
pub fn get_crs(definition: &str) -> Res<(i64, bool)> {
    let root = parse(&remove_xml_namespaces(definition)).map_err(|_| INVALID_GEODATA)?;
    let mut crs = None;
    for alias in root.children.iter().filter(|c| c.tag == "Alias") {
        let namespace = alias.find("Namespace").and_then(|n| n.text.as_deref());
        if alias.get("type") == Some("CoordinateSystem") && namespace == Some("EPSG Code") {
            let id = alias.get("id").ok_or(PyErr::TypeError)?;
            crs = Some(py_int(id).ok_or(INVALID_GEODATA)?);
            break;
        }
    }
    let mut axes = Vec::new();
    root.descendants("CoordinateSystemAxis", &mut axes);
    let mut xy_ordering = None;
    for axis in axes {
        let order = axis.find("AxisOrder").and_then(|n| n.text.as_deref());
        if order != Some("1") {
            continue;
        }
        let first = axis.find("AxisAbbreviation").ok_or(INVALID_GEODATA)?.text.as_deref();
        xy_ordering = match first {
            Some("E") | Some("W") => Some(true),
            Some("N") | Some("S") => Some(false),
            _ => return Err(INVALID_GEODATA),
        };
        break;
    }
    match (crs, xy_ordering) {
        (Some(crs), Some(ordering)) => Ok((crs, ordering)),
        _ => Err(INVALID_GEODATA),
    }
}

fn isclose(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= (ISCLOSE_REL * a.abs().max(b.abs())).max(ISCLOSE_ABS)
}

fn num(value: &Value) -> f64 {
    value.as_f64().unwrap_or(0.0)
}

impl Drawing {
    fn geodata_attr(&self, id: Id, key: &str) -> Res<Value> {
        self.tables.db.alive(id)?.entity.ns.attr(key).map_err(ns_err)
    }

    fn geodata_obj(&self, id: Id) -> Res<(&str, bool)> {
        match &self.tables.db.alive(id)?.extra.obj {
            Some(Obj::Geo { csd, faces, .. }) => Ok((csd.as_str(), !faces.is_empty())),
            _ => Err(PyErr::AttributeError),
        }
    }

    /// `GeoData.decoded_units`.
    pub fn geodata_decoded_units(&self, id: Id) -> Res<(Option<String>, Option<String>)> {
        let decode = |key: &str| -> Res<Option<String>> {
            let index = self.geodata_attr(id, key)?.as_i64().ok_or(PyErr::TypeError)?;
            dxf_tools::units::decode(index).map_err(|_| PyErr::IndexError)
        };
        Ok((decode("horizontal_units")?, decode("vertical_units")?))
    }

    /// `GeoData.get_crs`.
    pub fn geodata_get_crs(&self, id: Id) -> Res<(i64, bool)> {
        get_crs(self.geodata_obj(id)?.0)
    }

    /// `GeoData.get_crs_transformation(no_checks=...)`: the row-major matrix and the EPSG index.
    pub fn geodata_get_crs_transformation(&self, id: Id, no_checks: bool) -> Res<([f64; 16], i64)> {
        let (epsg, xy_ordering) = self.geodata_get_crs(id)?;
        let attr = |key: &str| self.geodata_attr(id, key);
        let point = |key: &str| -> Res<Vec<f64>> { Ok(attr(key)?.as_array().map(|a| a.iter().map(num).collect()).unwrap_or_default()) };
        if !no_checks {
            let up = point("up_direction")?;
            let up_is_z = [(0, 0.0), (1, 0.0), (2, 1.0)].iter().all(|&(i, want)| isclose(up.get(i).copied().unwrap_or(0.0), want));
            let tag = |key: &str| -> Res<bool> { Ok(attr(key)?.as_str() != Some("")) };
            let untested = attr("coordinate_type")?.as_i64() != Some(LOCAL_GRID)
                || attr("scale_estimation_method")?.as_i64() != Some(SCALE_NONE)
                || !isclose(num(&attr("user_scale_factor")?), 1.0)
                || num(&attr("sea_level_correction")?) != 0.0
                || !isclose(num(&attr("sea_level_elevation")?), 0.0)
                || self.geodata_obj(id)?.1
                || !up_is_z
                || tag("observation_coverage_tag")?
                || tag("observation_from_tag")?
                || tag("observation_to_tag")?
                || !xy_ordering;
            if untested {
                return Err(INVALID_GEODATA);
            }
        }
        let (source, target, north) = (point("design_point")?, point("reference_point")?, point("north_direction")?);
        let at = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(0.0);
        let theta = -(at(&north, 1).atan2(at(&north, 0)) - std::f64::consts::FRAC_PI_2);
        let matrix = Matrix44::translate(-at(&source, 0), -at(&source, 1), 0.0)
            * Matrix44::scale(num(&attr("horizontal_unit_scale")?), Some(num(&attr("vertical_unit_scale")?)), Some(1.0))
            * Matrix44::z_rotate(theta)
            * Matrix44::translate(at(&target, 0), at(&target, 1), 0.0);
        Ok((matrix.as_array(), epsg))
    }
}

fn run_call(case: &Value) -> Res<Value> {
    let mut doc = Drawing::new(case["version"].as_str().unwrap_or("R2010"))?;
    if let Some(units) = case.get("units").and_then(Value::as_i64) {
        doc.set_units_enum(units)?;
    }
    let attribs: Vec<(String, Value)> = match case.get("attribs") {
        Some(Value::Object(map)) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => Vec::new(),
    };
    let mut attribs = attribs;
    attribs.push(("owner".to_string(), json!("0")));
    let id = objects_new_entity(&mut doc, "GEODATA", &attribs)?;
    if let Some(grid) = case.get("grid") {
        let crs = grid.get("crs").and_then(Value::as_str);
        doc.geodata_setup_local_grid(id, &grid["design"], &grid["reference"], grid.get("north").unwrap_or(&json!([0.0, 1.0])), crs)?;
    }
    if let Some(csd) = case.get("csd") {
        doc.object_assign(id, "csd", csd)?;
    }
    if let Some(faces) = case.get("faces") {
        doc.object_assign(id, "faces", faces)?;
    }
    match case["call"].as_str().unwrap_or("") {
        "get_crs" => {
            let (epsg, ordering) = doc.geodata_get_crs(id)?;
            Ok(json!([epsg, ordering]))
        }
        call @ ("get_crs_transformation" | "get_crs_transformation_nc") => {
            let (matrix, epsg) = doc.geodata_get_crs_transformation(id, call.ends_with("_nc"))?;
            Ok(json!([matrix, epsg]))
        }
        "decoded_units" => {
            let (h, v) = doc.geodata_decoded_units(id)?;
            Ok(json!([h, v]))
        }
        _ => Err(PyErr::Unsupported),
    }
}

/// One fixture case: a GEODATA object plus one helper call.
pub fn run_case(case: &Value) -> Value {
    match run_call(case) {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e.to_string()}),
    }
}
