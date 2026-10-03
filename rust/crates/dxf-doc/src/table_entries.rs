//! Table entry extras: `Layer.description` / `Layer.transparency` (XDATA),
//! `Textstyle` extended font data (XDATA `ACAD`) and the LTYPE pattern
//! builders (`ezdxf.tools.complex_ltype`, `compile_line_pattern`,
//! `Linetype.simplified_line_pattern`).

use crate::entitydb::{ns_err, Id, Res};
use crate::pyval::{PyErr, PyVal};
use crate::tables::{py_err, TablesSection, APPID, STYLE};
use dxf_codec::pynum::{py_float_parse, py_int_parse, py_strip};
use dxf_codec::tag::{DxfTag, TagValue};
use dxf_codec::text::CompiledItem;
use dxf_fonts::fonts::{Font, FontFace, FontManager};
use serde_json::{json, Value};

const ACAEC_LAYER_STANDARD: &str = "AcAecLayerStandard";
const AC_CM_TRANSPARENCY: &str = "AcCmTransparency";
const ACAD: &str = "ACAD";
const TRANSPARENCY_FLAG: i64 = 0x2000000;
const DEFAULT_FLAGS: i64 = 34;
const ITALIC: i64 = 0b01000000000000000000000000;
const BOLD: i64 = 0b10000000000000000000000000;

fn tag(code: i32, value: TagValue) -> CompiledItem {
    CompiledItem::Tag(DxfTag::new(code, value))
}

fn xdata_tags(section: &TablesSection, id: Id, appid: &str) -> Res<Option<Vec<CompiledItem>>> {
    let entity = &section.db.alive(id)?.entity;
    match entity.get_xdata(appid) {
        Ok(values) => {
            let items = dxf_codec::text::items_from_json(&Value::Array(values)).map_err(|_| PyErr::Unsupported)?;
            Ok(Some(items))
        }
        Err(e) if e == "DXFValueError" => Ok(None),
        Err(e) => Err(py_err(&e)),
    }
}

fn set_xdata(section: &mut TablesSection, id: Id, appid: &str, items: Vec<CompiledItem>) -> Res<()> {
    let triples = Value::Array(items.iter().map(CompiledItem::to_json).collect());
    section.db.alive_mut(id)?.entity.set_xdata(appid, &triples).map_err(|e| py_err(&e))
}

fn discard_xdata(section: &mut TablesSection, id: Id, appid: &str) -> Res<()> {
    section.db.alive_mut(id)?.entity.discard_xdata(appid).map_err(|e| py_err(&e))
}

fn item_value(item: &CompiledItem) -> Res<(i32, Value)> {
    match item {
        CompiledItem::Tag(t) => Ok((t.code, t.value.to_json())),
        _ => Err(PyErr::Unsupported),
    }
}

fn ensure_appid(section: &mut TablesSection, name: &str) -> Res<()> {
    let key = PyVal::Str(name.to_string());
    if !section.has(APPID, &key)? {
        section.new_op(APPID, &key, Vec::new())?;
    }
    Ok(())
}

// -- Layer ----------------------------------------------------------------------

pub fn layer_description(section: &TablesSection, id: Id) -> Res<Value> {
    let Some(items) = xdata_tags(section, id, ACAEC_LAYER_STANDARD)? else {
        return Ok(json!(""));
    };
    match items.get(1) {
        Some(item) => Ok(item_value(item)?.1),
        None => Ok(json!("")),
    }
}

pub fn set_layer_description(section: &mut TablesSection, id: Id, value: &str) -> Res<()> {
    ensure_appid(section, ACAEC_LAYER_STANDARD)?;
    discard_xdata(section, id, ACAEC_LAYER_STANDARD)?;
    let items = vec![tag(1000, TagValue::Str(String::new())), tag(1000, TagValue::Str(value.to_string()))];
    set_xdata(section, id, ACAEC_LAYER_STANDARD, items)
}

pub fn layer_transparency(section: &TablesSection, id: Id) -> Res<f64> {
    let Some(items) = xdata_tags(section, id, AC_CM_TRANSPARENCY)? else {
        return Ok(0.0);
    };
    let (_, value) = item_value(items.first().ok_or(PyErr::IndexError)?)?;
    let Some(t) = value.as_i64() else {
        return Err(PyErr::TypeError);
    };
    if t & TRANSPARENCY_FLAG != 0 {
        return Ok(1.0 - (t & 0xFF) as f64 / 255.0);
    }
    Ok(0.0)
}

pub fn set_layer_transparency(section: &mut TablesSection, id: Id, value: f64) -> Res<()> {
    ensure_appid(section, AC_CM_TRANSPARENCY)?;
    if !(0.0..=1.0).contains(&value) {
        return Err(PyErr::ValueError);
    }
    discard_xdata(section, id, AC_CM_TRANSPARENCY)?;
    let raw = ((1.0 - value) * 255.0) as i64 | TRANSPARENCY_FLAG;
    set_xdata(section, id, AC_CM_TRANSPARENCY, vec![tag(1071, TagValue::Int(raw))])
}

// -- Textstyle extended font data -------------------------------------------------

pub fn has_extended_font_data(section: &TablesSection, id: Id) -> Res<bool> {
    section.db.alive(id)?.entity.has_xdata(ACAD).map_err(|e| py_err(&e))
}

pub fn get_extended_font_data(section: &TablesSection, id: Id) -> Res<(String, bool, bool)> {
    let (mut family, mut italic, mut bold) = (String::new(), false, false);
    let Some(items) = xdata_tags(section, id, ACAD)? else {
        return Ok((family, italic, bold));
    };
    if items.len() > 1 {
        let (code, value) = item_value(&items[0])?;
        if code == 1000 {
            family = value.as_str().ok_or(PyErr::Unsupported)?.to_string();
        }
        let (code, value) = item_value(&items[1])?;
        if code == 1071 {
            let flags = value.as_i64().ok_or(PyErr::TypeError)?;
            italic = flags & ITALIC != 0;
            bold = flags & BOLD != 0;
        }
    }
    Ok((family, italic, bold))
}

pub fn set_extended_font_data(section: &mut TablesSection, id: Id, family: &str, italic: bool, bold: bool) -> Res<()> {
    if has_extended_font_data(section, id)? {
        discard_xdata(section, id, ACAD)?;
    }
    let mut flags = DEFAULT_FLAGS;
    if italic {
        flags += ITALIC;
    }
    if bold {
        flags += BOLD;
    }
    set_xdata(section, id, ACAD, vec![tag(1000, TagValue::Str(family.to_string())), tag(1071, TagValue::Int(flags))])
}

pub fn discard_extended_font_data(section: &mut TablesSection, id: Id) -> Res<()> {
    discard_xdata(section, id, ACAD)
}

const DEFAULT_TTF: &str = "DejaVuSans.ttf";
const BOLD_WEIGHT: i64 = 700;
const REGULAR_WEIGHT: i64 = 400;

/// `Textstyle.make_font(cap_height, width_factor)`: extended font data (family, italic,
/// bold) resolves to a font file through the best match, else the `font` attribute;
/// `big_font` is ignored. `None`/0 heights fall back to the style height (auto height 1)
/// and width.
pub fn make_font(
    section: &TablesSection,
    fm: &mut FontManager,
    id: Id,
    cap_height: Option<f64>,
    width_factor: Option<f64>,
) -> Res<Font> {
    let mut ttf = String::new();
    if has_extended_font_data(section, id)? {
        let (family, italic, bold) = get_extended_font_data(section, id)?;
        if !family.is_empty() {
            let face = FontFace {
                filename: String::new(),
                family,
                style: if italic { "Italic" } else { "Regular" }.to_string(),
                weight: if bold { BOLD_WEIGHT } else { REGULAR_WEIGHT },
                width: 5,
            };
            ttf = fm.find_font_name(&face).map_err(PyErr::Named)?;
        }
    } else {
        let ns = &section.db.alive(id)?.entity.ns;
        let font = ns.get("font", json!(DEFAULT_TTF)).map_err(ns_err)?;
        ttf = font.as_str().ok_or(PyErr::TypeError)?.to_string();
    }
    if ttf.is_empty() {
        ttf = DEFAULT_TTF.to_string();
    }
    let ns = &section.db.alive(id)?.entity.ns;
    let num = |key: &str| ns.attr(key).map_err(ns_err).and_then(|v| v.as_f64().ok_or(PyErr::TypeError));
    let mut cap = cap_height.unwrap_or(0.0);
    if cap == 0.0 {
        cap = num("height")?;
    }
    if cap == 0.0 {
        cap = 1.0;
    }
    let mut width = width_factor.unwrap_or(0.0);
    if width == 0.0 {
        width = num("width")?;
    }
    fm.make_font(&ttf, cap, width).map_err(PyErr::Named)
}

/// `get_textstyle(entity)`: the style entry, or a detached default `Textstyle`
/// as `[name, width, oblique, height]`.
pub fn textstyle_summary(section: &TablesSection, entry: Option<Id>) -> Res<Vec<Value>> {
    let keys = ["name", "width", "oblique", "height"];
    match entry {
        Some(id) => {
            let ns = &section.db.alive(id)?.entity.ns;
            keys.iter().map(|k| ns.attr(k).map_err(ns_err)).collect()
        }
        None => {
            let ns = dxf_entity::ns::Namespace::new(crate::tabledefs::defs().tables[STYLE].schema.clone());
            keys.iter().map(|k| ns.attr(k).map_err(ns_err)).collect()
        }
    }
}

// -- LTYPE ----------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Sub {
    Str(String),
    Float(f64),
    Int(i64),
}

#[derive(Debug)]
enum Token {
    A,
    Float(f64),
    List(Vec<Sub>),
}

fn lin_tokenizer(definition: &str) -> Res<Vec<String>> {
    let mut out = Vec::new();
    let mut token = String::new();
    let mut escape = false;
    for c in definition.chars() {
        if c == ',' && !escape {
            out.push(py_strip(&token).to_string());
            token.clear();
            continue;
        }
        token.push(c);
        if c == '"' {
            escape = !escape;
        }
    }
    if escape {
        return Err(PyErr::DxfValueError);
    }
    if !token.is_empty() {
        out.push(py_strip(&token).to_string());
    }
    Ok(out)
}

fn char_slice(token: &str, start: usize, end_from_back: usize) -> String {
    let chars: Vec<char> = token.chars().collect();
    let end = chars.len().saturating_sub(end_from_back);
    if end <= start {
        return String::new();
    }
    chars[start..end].iter().collect()
}

fn lin_parser(definition: &str) -> Res<Vec<Token>> {
    let mut bag = Vec::new();
    let mut sublist: Option<Vec<Sub>> = None;
    let mut first = true;
    for token in lin_tokenizer(definition)? {
        if token == "A" && first {
            bag.push(Token::A);
            first = false;
            continue;
        }
        if let Some(value) = py_float_parse(&token) {
            bag.push(Token::Float(value));
            continue;
        }
        if token.starts_with('[') {
            if sublist.is_some() {
                return Err(PyErr::DxfValueError);
            }
            if token.starts_with("[\"") {
                sublist = Some(vec![Sub::Str("TEXT".into()), Sub::Str(char_slice(&token, 2, 1))]);
            } else {
                let index = py_int_parse(&char_slice(&token, 1, 0)).ok_or(PyErr::DxfValueError)?;
                sublist = Some(vec![Sub::Str("SHAPE".into()), Sub::Int(index)]);
            }
        } else {
            let trimmed = token.trim_end_matches(']');
            let parts: Vec<&str> = trimmed.split('=').collect();
            let list = sublist.as_mut().ok_or(PyErr::AttributeError)?;
            if parts.len() == 2 {
                list.push(Sub::Str(parts[0].to_lowercase()));
                list.push(Sub::Float(py_float_parse(parts[1]).ok_or(PyErr::ValueError)?));
            } else {
                list.push(Sub::Str(trimmed.to_string()));
            }
        }
        if token.ends_with(']') {
            bag.push(Token::List(sublist.take().ok_or(PyErr::DxfValueError)?));
        }
    }
    Ok(bag)
}

struct Part {
    text: bool,
    value: Sub,
    font: String,
    tags: Vec<CompiledItem>,
}

fn cmd_code(cmd: &Sub) -> i32 {
    match cmd {
        Sub::Str(s) => match s.as_str() {
            "s" => 46,
            "r" | "u" => 50,
            "x" => 44,
            "y" => 45,
            _ => 0,
        },
        _ => 0,
    }
}

fn sub_value(sub: &Sub) -> TagValue {
    match sub {
        Sub::Str(s) => TagValue::Str(s.clone()),
        Sub::Float(f) => TagValue::Float(*f),
        Sub::Int(i) => TagValue::Int(*i),
    }
}

fn compile_complex_definition(tokens: &[Sub]) -> Res<Part> {
    let kind = match tokens.first() {
        Some(Sub::Str(s)) => s.clone(),
        _ => return Err(PyErr::IndexError),
    };
    let value = tokens.get(1).cloned().ok_or(PyErr::IndexError)?;
    let font = match tokens.get(2) {
        Some(Sub::Str(s)) => s.clone(),
        Some(_) => return Err(PyErr::Unsupported),
        None => return Err(PyErr::IndexError),
    };
    let mut commands: Vec<&Sub> = tokens[3..].iter().rev().collect();
    let mut params: Vec<(i32, TagValue)> = Vec::new();
    while let Some(cmd) = commands.pop() {
        let value = commands.pop().ok_or(PyErr::IndexError)?;
        let code = cmd_code(cmd);
        params.retain(|(c, _)| *c != code);
        params.push((code, sub_value(value)));
    }
    let mut tags = Vec::new();
    for code in [46, 50, 44, 45] {
        let value = params.iter().find(|(c, _)| *c == code).map(|(_, v)| v.clone()).unwrap_or(TagValue::Float(0.0));
        tags.push(tag(code, value));
    }
    Ok(Part { text: kind == "TEXT", value, font, tags })
}

fn part_tags(section: Option<&mut TablesSection>, part: &Part) -> Res<Vec<CompiledItem>> {
    let handle = match section {
        Some(section) => {
            let id = if part.text {
                let name = PyVal::Str(part.font.clone());
                match section.get(STYLE, &name) {
                    Ok(ids) => ids[0],
                    Err(PyErr::Named("DXFTableEntryError")) => section.new_op(STYLE, &name, Vec::new())?,
                    Err(e) => return Err(e),
                }
            } else {
                section.get_shx(&PyVal::Str(part.font.clone()))?
            };
            section.db.handle_of(id)?.unwrap_or_default()
        }
        None => "0".to_string(),
    };
    let mut tags = Vec::new();
    if part.text {
        tags.push(tag(74, TagValue::Int(2)));
        tags.push(tag(75, TagValue::Int(0)));
    } else {
        tags.push(tag(74, TagValue::Int(4)));
        tags.push(tag(75, sub_value(&part.value)));
    }
    tags.push(tag(340, TagValue::Str(handle)));
    tags.extend(part.tags.iter().cloned());
    if part.text {
        tags.push(tag(9, sub_value(&part.value)));
    }
    Ok(tags)
}

/// `Linetype._setup_complex_pattern`.
pub fn complex_pattern(mut section: Option<&mut TablesSection>, definition: &str, length: f64) -> Res<Vec<CompiledItem>> {
    enum Compiled {
        Dash(f64),
        Part(Part),
    }
    let mut compiled = Vec::new();
    for token in lin_parser(definition)? {
        match token {
            Token::A => {}
            Token::Float(f) => compiled.push(Compiled::Dash(f)),
            Token::List(list) => compiled.push(Compiled::Part(compile_complex_definition(&list)?)),
        }
    }
    let mut tags2 = vec![tag(73, TagValue::Int(0)), tag(40, TagValue::Float(length))];
    let mut count = 0;
    for item in compiled {
        match item {
            Compiled::Dash(f) => {
                if matches!(tags2.last(), Some(CompiledItem::Tag(t)) if t.code == 49) {
                    tags2.push(tag(74, TagValue::Int(0)));
                }
                tags2.push(tag(49, TagValue::Float(f)));
                count += 1;
            }
            Compiled::Part(part) => tags2.extend(part_tags(section.as_deref_mut(), &part)?),
        }
    }
    tags2.push(tag(74, TagValue::Int(0)));
    tags2[0] = tag(73, TagValue::Int(count));
    let mut tags = vec![tag(72, TagValue::Int(65))];
    tags.extend(tags2);
    Ok(tags)
}

fn merge_dashes(elements: &[f64]) -> Res<Vec<f64>> {
    let sign = |v: f64| if v < 0.0 { -1 } else if v > 0.0 { 1 } else { 0 };
    let mut buffer = *elements.first().ok_or(PyErr::IndexError)?;
    let mut prev = sign(buffer);
    let mut out = Vec::new();
    for &e in &elements[1..] {
        if sign(e) == prev {
            buffer += e;
        } else {
            out.push(buffer);
            buffer = e;
            prev = sign(e);
        }
    }
    out.push(buffer);
    Ok(out)
}

/// `compile_line_pattern(total_length, elements)`.
pub fn compile_line_pattern(total_length: Option<f64>, elements: &[f64]) -> Res<Vec<f64>> {
    let mut elements = merge_dashes(elements)?;
    if let Some(total) = total_length {
        if elements.len() < 2 || total <= 0.0 {
            return Ok(Vec::new());
        }
    }
    let sum: f64 = elements.iter().map(|e| e.abs()).sum();
    if let Some(total) = total_length {
        if total != 0.0 && total > sum {
            elements.push(sum - total);
        }
    }
    if elements[0] < 0.0 {
        let e = elements.remove(0);
        let last = elements.last_mut().ok_or(PyErr::IndexError)?;
        if *last < 0.0 {
            *last += e;
        } else {
            elements.push(e);
        }
    }
    Ok(elements.into_iter().map(f64::abs).collect())
}

/// `LinetypePattern.compile` / `Linetype.simplified_line_pattern`.
pub fn simplified_line_pattern(pattern: &[CompiledItem]) -> Res<Vec<f64>> {
    if is_complex_pattern(pattern) {
        return Ok(Vec::new());
    }
    let as_f64 = |t: &DxfTag| match &t.value {
        TagValue::Float(f) => Ok(*f),
        TagValue::Int(i) => Ok(*i as f64),
        TagValue::Str(_) => Err(PyErr::TypeError),
    };
    let mut length = 0.0;
    let mut elements = Vec::new();
    for item in pattern {
        let CompiledItem::Tag(t) = item else { continue };
        match t.code {
            40 => length = as_f64(t)?,
            49 => elements.push(as_f64(t)?),
            _ => {}
        }
    }
    if elements.len() < 2 {
        return Ok(Vec::new());
    }
    compile_line_pattern(Some(length), &elements)
}

pub fn is_complex_pattern(pattern: &[CompiledItem]) -> bool {
    pattern.iter().any(|i| matches!(i, CompiledItem::Tag(t) if t.code == 340))
}

/// `LinetypePattern.get_style_handle`.
pub fn pattern_style_handle(pattern: &[CompiledItem]) -> String {
    for item in pattern {
        if let CompiledItem::Tag(t) = item {
            if t.code == 340 {
                return t.value.to_json().as_str().unwrap_or("0").to_string();
            }
        }
    }
    "0".to_string()
}
