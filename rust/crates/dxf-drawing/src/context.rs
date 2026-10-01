//! Port of `ezdxf.addons.drawing.properties` (`Properties`, `LayerProperties`,
//! `LayoutProperties`, `Filling`, `RenderContext`): resolves the DXF properties of
//! an entity (color, pen, linetype, lineweight, visibility, font, filling) from the
//! context it resides in. Parity: `tests/test_rust_backend/test_drawing_context_parity.py`
//! (upstream `test_810_drawing_properties.py`).
//!
//! The resolve functions are pure over `&EntityDb` (`resolve_all(db, entity)`),
//! the document is only needed to build a context and to switch layouts or
//! viewports.
//!
//! Deliberate deviations (no behavioural effect on the oracle outputs):
//! - `RenderContext::clone` is a deep copy; Python's `copy.copy` shares the layer
//!   properties of the original until they are replaced.
//! - `set_current_layout(ctb=<other type>)` raising `TypeError` is a type error in
//!   Rust (`Ctb` is `Path | Table`); the runner maps it.
//! - `document_dir` (parent directory of `doc.filename`) is not ported: a `Drawing`
//!   here carries no filename.
//! - Not ported: `update_configuration` (operates on the frontend `Configuration`
//!   object, which lives in the frontend module) and the font cache is the static
//!   oracle cache (`FONT_TABLE`), not a scan of the file system.

use dxf_addons2::acadctb::{self, Styles, Table};
use dxf_addons2::properties::{self as props, MODEL_SPACE_BG_COLOR, PAPER_SPACE_BG_COLOR};
use dxf_codec::tag::TagValue;
use dxf_codec::text::CompiledItem;
use dxf_doc::drawing::{Drawing, Layout};
use dxf_doc::entitydb::{ns_err, EntityDb, Id, Res};
use dxf_doc::layer_ovr::LayerOverrides;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{self, LAYER, LTYPE, STYLE};
use dxf_fonts::fonts::{self as shx, FontFace};
use dxf_tools::colors;
use dxf_tools::pattern::{scale_pattern, PatLine};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

pub const VIEWPORT_COLOR: &str = "#aaaaaa";
pub const OLE2FRAME_COLOR: &str = "#89adba";

const BYBLOCK: i64 = 0;
const BYLAYER: i64 = 256;
const BYOBJECT: i64 = 257;
const LINEWEIGHT_BYLAYER: i64 = -1;
const LINEWEIGHT_BYBLOCK: i64 = -2;
const LINEWEIGHT_DEFAULT: i64 = -3;
const TRANSPARENCY_BYBLOCK: i64 = 0x0100_0000;
const DEFAULT_LINEWEIGHT: f64 = 0.25;
const MIN_LINEWEIGHT: f64 = 0.01;
const LAYER_FROZEN: i64 = 1;
const ATTRIB_INVISIBLE: i64 = 1;
const DARK_LUMINANCE: f64 = 0.2;
const ACI_WHITE_BLACK: i64 = 7;
const ACCM_TRANSPARENCY: &str = "AcCmTransparency";
const REAL_TRANSPARENCY_FLAG: i64 = 0x0200_0000;
const TEXT_STYLE_ITALIC: i64 = 1 << 26;
const TEXT_STYLE_BOLD: i64 = 1 << 27;
const DEFAULT_SHX_RESOLVE_ORDER: &str = "tsl";
const FALLBACK_FONT: &str = "DejaVuSansCondensed.ttf";
const MAX_INSERT_UNITS: i64 = 24;
pub const UNITS_UNITLESS: i64 = 0;
pub const UNITS_INCHES: i64 = 1;
pub const UNITS_METERS: i64 = 6;
pub const MEASUREMENT_IMPERIAL: i64 = 0;
pub const MEASUREMENT_METRIC: i64 = 1;
const COLOR_ALPHA_START: usize = 7;

pub fn layer_key(name: &str) -> String {
    name.to_lowercase()
}

fn perr(name: &str) -> PyErr {
    tables::py_err(name)
}

fn tool_err(_: dxf_tools::ToolError) -> PyErr {
    PyErr::IndexError
}

/// `properties.rgb_to_hex` including its range assertion.
pub fn rgb_to_hex(rgb: [i64; 3]) -> Res<String> {
    if rgb.iter().all(|c| (0..=255).contains(c)) {
        Ok(colors::rgb_to_hex(rgb))
    } else {
        Err(PyErr::AssertionError)
    }
}

fn alpha_part(color: &str) -> &str {
    color.get(COLOR_ALPHA_START..).unwrap_or("")
}

fn color_rgb_part(color: &str) -> &str {
    color.get(..COLOR_ALPHA_START).unwrap_or(color)
}

// -- entity attribute access ------------------------------------------------------

fn attr(db: &EntityDb, id: Id, key: &str) -> Res<Value> {
    db.alive(id)?.entity.ns.attr(key).map_err(ns_err)
}

fn attr_i64(db: &EntityDb, id: Id, key: &str) -> Res<i64> {
    attr(db, id, key)?.as_i64().ok_or(PyErr::TypeError)
}

fn attr_f64(db: &EntityDb, id: Id, key: &str) -> Res<f64> {
    attr(db, id, key)?.as_f64().ok_or(PyErr::TypeError)
}

fn attr_str(db: &EntityDb, id: Id, key: &str) -> Res<String> {
    attr(db, id, key)?.as_str().map(str::to_string).ok_or(PyErr::TypeError)
}

fn has_attr(db: &EntityDb, id: Id, key: &str) -> Res<bool> {
    Ok(db.alive(id)?.entity.ns.hasattr(key))
}

fn dxftype(db: &EntityDb, id: Id) -> Res<String> {
    Ok(db.alive(id)?.entity.dxftype.clone())
}

/// `entity.rgb`: the true color as RGB or `None`.
fn entity_rgb(db: &EntityDb, id: Id) -> Res<Option<[i64; 3]>> {
    if !has_attr(db, id, "true_color")? {
        return Ok(None);
    }
    let value = attr_i64(db, id, "true_color")?;
    Ok(Some(colors::int2rgb(value as u32).map(i64::from)))
}

// -- properties -------------------------------------------------------------------

pub const FILLING_SOLID: i64 = 0;
pub const FILLING_PATTERN: i64 = 1;
pub const FILLING_GRADIENT: i64 = 2;

#[derive(Debug, Clone)]
pub struct Filling {
    pub kind: i64,
    pub name: String,
    pub angle: f64,
    pub gradient_color1: Option<String>,
    pub gradient_color2: Option<String>,
    pub gradient_centered: f64,
    pub pattern_scale: f64,
    /// `None` when neither cached nor defined by the entity (Python keeps `None`).
    pub pattern: Option<Vec<PatLine>>,
}

impl Default for Filling {
    fn default() -> Self {
        Self {
            kind: FILLING_SOLID,
            name: "SOLID".to_string(),
            angle: 0.0,
            gradient_color1: None,
            gradient_color2: None,
            gradient_centered: 0.0,
            pattern_scale: 1.0,
            pattern: Some(Vec::new()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Properties {
    pub color: String,
    pub pen: i64,
    pub linetype_name: String,
    pub linetype_pattern: Vec<f64>,
    pub linetype_scale: f64,
    pub lineweight: f64,
    pub is_visible: bool,
    pub layer: String,
    pub font: Option<FontFace>,
    pub filling: Option<Filling>,
    pub units: i64,
}

impl Default for Properties {
    fn default() -> Self {
        Self {
            color: "#ffffff".to_string(),
            pen: 7,
            linetype_name: "CONTINUOUS".to_string(),
            linetype_pattern: Vec::new(),
            linetype_scale: 1.0,
            lineweight: DEFAULT_LINEWEIGHT,
            is_visible: true,
            layer: "0".to_string(),
            font: None,
            filling: None,
            units: UNITS_UNITLESS,
        }
    }
}

impl Properties {
    /// `Properties.rgb`.
    pub fn rgb(&self) -> Res<[i64; 3]> {
        props::hex_to_rgb(&self.color).map_err(perr)
    }

    pub fn luminance(&self) -> Res<f64> {
        Ok(props::luminance(self.rgb()?))
    }
}

#[derive(Debug, Clone, Default)]
pub struct LayerProperties {
    pub base: Properties,
    pub has_aci_color_7: bool,
}

impl Deref for LayerProperties {
    type Target = Properties;
    fn deref(&self) -> &Properties {
        &self.base
    }
}

impl DerefMut for LayerProperties {
    fn deref_mut(&mut self) -> &mut Properties {
        &mut self.base
    }
}

impl LayerProperties {
    /// The layer color, or the layout foreground color `fg` for ACI color 7.
    pub fn get_entity_color_from_layer<'a>(&'a self, fg: &'a str) -> &'a str {
        if self.has_aci_color_7 {
            fg
        } else {
            &self.base.color
        }
    }
}

/// Insertion ordered `dict[str, LayerProperties]`.
#[derive(Debug, Clone, Default)]
pub struct LayerMap {
    items: Vec<(String, LayerProperties)>,
}

impl LayerMap {
    pub fn get(&self, key: &str) -> Option<&LayerProperties> {
        self.items.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn insert(&mut self, key: String, value: LayerProperties) {
        match self.items.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.items.push((key, value)),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &LayerProperties)> {
        self.items.iter().map(|(k, v)| (k, v))
    }

    pub fn values_mut(&mut self) -> Vec<&mut LayerProperties> {
        self.items.iter_mut().map(|(_, v)| v).collect()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct LayoutProperties {
    pub name: String,
    pub units: i64,
    background_color: String,
    default_color: String,
    has_dark_background: bool,
}

impl LayoutProperties {
    pub fn new(name: &str, background_color: &str, foreground_color: Option<&str>, units: i64, dark_background: Option<bool>) -> Res<Self> {
        let mut layout = Self {
            name: name.to_string(),
            units,
            background_color: String::new(),
            default_color: String::new(),
            has_dark_background: false,
        };
        layout.set_colors(background_color, foreground_color)?;
        if let Some(dark) = dark_background {
            layout.has_dark_background = dark;
        }
        Ok(layout)
    }

    pub fn background_color(&self) -> &str {
        &self.background_color
    }

    pub fn default_color(&self) -> &str {
        &self.default_color
    }

    pub fn has_dark_background(&self) -> bool {
        self.has_dark_background
    }

    pub fn modelspace(units: i64) -> Res<Self> {
        Self::new("Model", MODEL_SPACE_BG_COLOR, None, units, None)
    }

    /// `LayoutProperties.from_layout(layout)`: units from the layout block record.
    pub fn from_layout(doc: &Drawing, layout: &Layout) -> Res<Self> {
        let background = if layout.name == "Model" { MODEL_SPACE_BG_COLOR } else { PAPER_SPACE_BG_COLOR };
        let units = attr_i64(&doc.tables.db, layout.block_record, "units")?;
        Self::new(&layout.name, background, None, units, None)
    }

    pub fn set_colors(&mut self, bg: &str, fg: Option<&str>) -> Res<()> {
        if !is_valid_color(&json!(bg))? {
            return Err(PyErr::ValueError);
        }
        self.background_color = bg.to_string();
        let bg = if bg.chars().count() == 9 { color_rgb_part(bg) } else { bg };
        self.has_dark_background = props::is_dark_color(bg, DARK_LUMINANCE).map_err(perr)?;
        match fg {
            Some(fg) => {
                if !is_valid_color(&json!(fg))? {
                    return Err(PyErr::ValueError);
                }
                self.default_color = fg.to_string();
            }
            None => {
                self.default_color = if self.has_dark_background { "#ffffff" } else { "#000000" }.to_string();
            }
        }
        Ok(())
    }
}

/// `is_valid_color`: `TypeError` for a non-string argument.
pub fn is_valid_color(color: &Value) -> Res<bool> {
    props::is_valid_color(color).map_err(perr)
}

/// `set_layers_state(layers, layer_names, state)`.
pub fn set_layers_state(layers: &mut [&mut LayerProperties], layer_names: &[String], state: bool) {
    let names: Vec<String> = layer_names.iter().map(|n| layer_key(n)).collect();
    for layer in layers.iter_mut() {
        layer.is_visible = if names.contains(&layer_key(&layer.layer)) { state } else { !state };
    }
}

// -- linetype pattern -------------------------------------------------------------

fn sign(v: f64) -> i32 {
    if v < 0.0 {
        -1
    } else if v > 0.0 {
        1
    } else {
        0
    }
}

/// `_merge_dashes`: merges consecutive lines, gaps or points of the same sign.
pub fn merge_dashes(elements: &[f64]) -> Vec<f64> {
    let mut out = Vec::new();
    let mut buffer = elements[0];
    let mut prev_sign = sign(buffer);
    for &e in &elements[1..] {
        if sign(e) == prev_sign {
            buffer += e;
        } else {
            out.push(buffer);
            buffer = e;
            prev_sign = sign(e);
        }
    }
    out.push(buffer);
    out
}

/// CPython >= 3.12 `sum()` over floats (Neumaier compensated summation).
fn py_float_sum(values: impl Iterator<Item = f64>) -> f64 {
    let mut result = 0.0f64;
    let mut comp = 0.0f64;
    for x in values {
        let t = result + x;
        if t.is_finite() {
            if result.abs() >= x.abs() {
                comp += (result - t) + x;
            } else {
                comp += (x - t) + result;
            }
        }
        result = t;
    }
    if comp != 0.0 && comp.is_finite() && result.is_finite() {
        result += comp;
    }
    result
}

/// `compile_line_pattern(total_length, elements)`.
pub fn compile_line_pattern(total_length: f64, elements: &[f64]) -> Vec<f64> {
    let mut elements = merge_dashes(elements);
    if elements.len() < 2 || total_length <= 0.0 {
        return Vec::new();
    }
    let sum_elements = py_float_sum(elements.iter().map(|e| e.abs()));
    if total_length != 0.0 && total_length > sum_elements {
        elements.push(sum_elements - total_length);
    }
    if elements[0] < 0.0 {
        let first = elements.remove(0);
        let last = elements.len() - 1;
        if elements[last] < 0.0 {
            elements[last] += first;
        } else {
            elements.push(first);
        }
    }
    elements.iter().map(|e| e.abs()).collect()
}

fn tag_f64(value: &TagValue) -> f64 {
    match value {
        TagValue::Float(f) => *f,
        TagValue::Int(i) => *i as f64,
        TagValue::Str(_) => 0.0,
    }
}

/// `LinetypePattern.compile()` over the LTYPE tags.
pub fn compile_ltype_tags(items: &[CompiledItem]) -> Vec<f64> {
    let mut length = 0.0;
    let mut elements = Vec::new();
    for item in items {
        let CompiledItem::Tag(tag) = item else { continue };
        match tag.code {
            340 => return Vec::new(),
            40 => length = tag_f64(&tag.value),
            49 => elements.push(tag_f64(&tag.value)),
            _ => {}
        }
    }
    if elements.len() < 2 {
        return Vec::new();
    }
    compile_line_pattern(length, &elements)
}

/// `_load_line_pattern(doc.linetypes)`: upper case name to simplified pattern.
pub fn load_line_pattern(db: &EntityDb, ltypes: &[Id]) -> Res<HashMap<String, Vec<f64>>> {
    let mut pattern = HashMap::new();
    for &id in ltypes {
        let name = attr_str(db, id, "name")?.to_uppercase();
        let compiled = db.alive(id)?.pattern.as_deref().map(compile_ltype_tags).unwrap_or_default();
        pattern.insert(name, compiled);
    }
    Ok(pattern)
}

// -- fonts ------------------------------------------------------------------------

type FontRow = (&'static str, &'static str, &'static str, i64, i64);

/// The oracle font cache `(filename, family, style, weight, width)` in insertion order.
const FONT_TABLE: &[FontRow] = &[
    ("wqy-zenhei.ttc", "WenQuanYi Zen Hei", "Regular", 500, 5),
    ("fonts-japanese-gothic.ttf", "IPAGothic", "Regular", 400, 5),
    ("FreeMonoBold.ttf", "FreeMono", "Bold", 700, 5),
    ("FreeSansBoldOblique.ttf", "FreeSans", "Bold Oblique", 600, 5),
    ("FreeSerifItalic.ttf", "FreeSerif", "Italic", 400, 5),
    ("FreeSerif.ttf", "FreeSerif", "Regular", 400, 5),
    ("FreeSansBold.ttf", "FreeSans", "Bold", 600, 5),
    ("FreeSerifBoldItalic.ttf", "FreeSerif", "Bold Italic", 700, 5),
    ("FreeMono.ttf", "FreeMono", "Regular", 400, 5),
    ("FreeSerifBold.ttf", "FreeSerif", "Bold", 700, 5),
    ("FreeSans.ttf", "FreeSans", "Regular", 400, 5),
    ("FreeMonoOblique.ttf", "FreeMono", "Oblique", 400, 5),
    ("FreeSansOblique.ttf", "FreeSans", "Oblique", 400, 5),
    ("FreeMonoBoldOblique.ttf", "FreeMono", "Bold Oblique", 700, 5),
    ("NotoColorEmoji.ttf", "Noto Color Emoji", "Regular", 400, 5),
    ("DejaVuSansMono-Bold.ttf", "DejaVu Sans Mono", "Bold", 700, 5),
    ("DejaVuSerifCondensed-BoldItalic.ttf", "DejaVu Serif Condensed", "Bold Italic", 700, 4),
    ("DejaVuSans-Oblique.ttf", "DejaVu Sans", "Oblique", 400, 5),
    ("DejaVuSerif-Italic.ttf", "DejaVu Serif", "Italic", 400, 5),
    ("DejaVuSansMono.ttf", "DejaVu Sans Mono", "Regular", 400, 5),
    ("DejaVuSerif.ttf", "DejaVu Serif", "Regular", 400, 5),
    ("DejaVuSansCondensed.ttf", "DejaVu Sans Condensed", "Regular", 400, 4),
    ("DejaVuSerifCondensed-Italic.ttf", "DejaVu Serif Condensed", "Italic", 400, 4),
    ("DejaVuSerifCondensed.ttf", "DejaVu Serif Condensed", "Regular", 400, 4),
    ("DejaVuSans-BoldOblique.ttf", "DejaVu Sans", "Bold Oblique", 700, 5),
    ("DejaVuSansCondensed-BoldOblique.ttf", "DejaVu Sans Condensed", "Bold Oblique", 700, 4),
    ("DejaVuSans-ExtraLight.ttf", "DejaVu Sans Light", "ExtraLight", 200, 5),
    ("DejaVuMathTeXGyre.ttf", "DejaVu Math TeX Gyre", "Regular", 400, 5),
    ("DejaVuSans.ttf", "DejaVu Sans", "Regular", 400, 5),
    ("DejaVuSansMono-Oblique.ttf", "DejaVu Sans Mono", "Oblique", 400, 5),
    ("DejaVuSerifCondensed-Bold.ttf", "DejaVu Serif Condensed", "Bold", 700, 4),
    ("DejaVuSansMono-BoldOblique.ttf", "DejaVu Sans Mono", "Bold Oblique", 700, 5),
    ("DejaVuSerif-BoldItalic.ttf", "DejaVu Serif", "Bold Italic", 700, 5),
    ("DejaVuSansCondensed-Bold.ttf", "DejaVu Sans Condensed", "Bold", 700, 4),
    ("DejaVuSerif-Bold.ttf", "DejaVu Serif", "Bold", 700, 5),
    ("DejaVuSansCondensed-Oblique.ttf", "DejaVu Sans Condensed", "Oblique", 400, 4),
    ("DejaVuSans-Bold.ttf", "DejaVu Sans", "Bold", 700, 5),
    ("LiberationSans-Regular.ttf", "Liberation Sans", "Regular", 400, 5),
    ("LiberationSerif-Regular.ttf", "Liberation Serif", "Regular", 400, 5),
    ("LiberationSerif-Bold.ttf", "Liberation Serif", "Bold", 700, 5),
    ("LiberationMono-Italic.ttf", "Liberation Mono", "Italic", 400, 5),
    ("LiberationSans-BoldItalic.ttf", "Liberation Sans", "Bold Italic", 700, 5),
    ("LiberationMono-Bold.ttf", "Liberation Mono", "Bold", 700, 5),
    ("LiberationMono-Regular.ttf", "Liberation Mono", "Regular", 400, 5),
    ("LiberationMono-BoldItalic.ttf", "Liberation Mono", "Bold Italic", 700, 5),
    ("LiberationSans-Italic.ttf", "Liberation Sans", "Italic", 400, 5),
    ("LiberationSans-Bold.ttf", "Liberation Sans", "Bold", 700, 5),
    ("LiberationSerif-Italic.ttf", "Liberation Serif", "Italic", 400, 5),
    ("LiberationSerif-BoldItalic.ttf", "Liberation Serif", "Bold Italic", 700, 5),
    ("ipag.ttf", "IPAGothic", "Regular", 400, 5),
    ("ipagp.ttf", "IPAPGothic", "Regular", 400, 5),
    ("unifont_jp_sample.otf", "Unifont Sample", "Regular", 400, 5),
    ("unifont_upper_sample.otf", "Unifont Sample", "Regular", 400, 5),
    ("unifont_csur.otf", "Unifont CSUR", "Regular", 400, 5),
    ("unifont_sample.otf", "Unifont Sample", "Regular", 400, 5),
    ("unifont.otf", "Unifont", "Regular", 400, 5),
    ("unifont_jp.otf", "Unifont-JP", "Regular", 400, 5),
    ("unifont_upper.otf", "Unifont Upper", "Regular", 400, 5),
    ("Loma-BoldOblique.otf", "Loma", "BoldOblique", 700, 5),
    ("Loma-Oblique.otf", "Loma", "Oblique", 400, 5),
    ("Loma.otf", "Loma", "Regular", 400, 5),
    ("Loma-Bold.otf", "Loma", "Bold", 700, 5),
];

fn face_of(row: &FontRow) -> FontFace {
    FontFace { filename: row.0.to_string(), family: row.1.to_string(), style: row.2.to_string(), weight: row.3, width: row.4 }
}

fn font_row(name: &str) -> Option<&'static FontRow> {
    let key = name.to_lowercase();
    FONT_TABLE.iter().find(|r| r.0.to_lowercase() == key)
}

pub fn has_font(name: &str) -> bool {
    font_row(name).is_some()
}

/// `fonts.get_font_face` without SHX mapping: unknown names give the fallback font.
pub fn find_font_face(name: &str) -> FontFace {
    let row = font_row(name).or_else(|| font_row(FALLBACK_FONT));
    match row {
        Some(row) => face_of(row),
        None => FontFace { filename: FALLBACK_FONT.to_string(), family: "DejaVu Sans Condensed".to_string(), style: "Regular".to_string(), weight: 400, width: 4 },
    }
}

/// `fonts.resolve_font_face(name, order)`.
pub fn resolve_font_face(name: &str, order: &str) -> FontFace {
    let mut name = name.to_string();
    if shx::is_shx_font_name(&name) {
        name = shx::resolve_shx_font_name(&name, order, &|n| has_font(n));
    }
    find_font_face(&name)
}

fn generic_family(family: &str) -> &str {
    match family {
        "serif" => "DejaVu Serif",
        "sans-serif" => "DejaVu Sans",
        "monospace" => "DejaVu Sans Mono",
        other => other,
    }
}

/// `fonts.find_best_match(family, style, weight, width, italic)`.
pub fn find_best_match(family: &str, style: &str, weight: i64, width: i64, italic: Option<bool>) -> Option<FontFace> {
    let family = generic_family(family).to_lowercase();
    let mut entries: Vec<FontFace> = FONT_TABLE.iter().map(face_of).filter(|f| f.family.to_lowercase().starts_with(&family)).collect();
    if entries.is_empty() {
        return None;
    }
    if entries.len() == 1 {
        return entries.pop();
    }
    let style = style.to_lowercase();
    let mut by_style: Vec<FontFace> = entries.iter().filter(|f| f.style.to_lowercase().contains(&style)).cloned().collect();
    if by_style.len() == 1 {
        return by_style.pop();
    }
    if !by_style.is_empty() {
        entries = by_style;
    }
    entries.sort_by_key(|f| ((f.weight - weight).abs(), italic.map_or(true, |i| i != f.is_italic()), (f.width - width).abs()));
    entries.into_iter().next()
}

fn default_font_face() -> FontFace {
    FontFace { filename: String::new(), family: "sans-serif".to_string(), style: "Regular".to_string(), weight: 400, width: 5 }
}

/// `Textstyle.get_extended_font_data()`: `(family, italic, bold)`.
fn extended_font_data(db: &EntityDb, style: Id) -> Res<(String, bool, bool)> {
    let mut data = (String::new(), false, false);
    let Ok(xdata) = db.alive(style)?.entity.get_xdata("ACAD") else { return Ok(data) };
    if xdata.len() > 1 {
        if xdata[0][1].as_i64() == Some(1000) {
            data.0 = xdata[0][2].as_str().unwrap_or_default().to_string();
        }
        if xdata[1][1].as_i64() == Some(1071) {
            let flags = xdata[1][2].as_i64().ok_or(PyErr::TypeError)?;
            data.1 = flags & TEXT_STYLE_ITALIC != 0;
            data.2 = flags & TEXT_STYLE_BOLD != 0;
        }
    }
    Ok(data)
}

// -- plot styles ------------------------------------------------------------------

/// A plot style table: a file name (a missing file gives a new default table) or an
/// already loaded table.
#[derive(Clone, Debug)]
pub enum Ctb {
    Path(String),
    Table(Table),
}

impl Ctb {
    fn is_empty_path(&self) -> bool {
        matches!(self, Ctb::Path(p) if p.is_empty())
    }
}

/// `RenderContext._load_plot_style_table`.
pub fn load_plot_style_table(ctb: &Ctb) -> Res<Table> {
    let mut table = match ctb {
        Ctb::Path(name) => match std::fs::read(name) {
            Ok(bytes) => acadctb::load(&bytes, name).map_err(perr)?,
            Err(_) => Table::new(false, "", 1.0, false),
        },
        Ctb::Table(table) => table.clone(),
    };
    table.get_style(&json!(1)).map_err(perr)?;
    if let Styles::Ctb(styles) = &mut table.styles {
        for aci in 1..256usize {
            if styles[aci].has_object_color() {
                let [r, g, b] = colors::aci2rgb(aci as i64).map_err(tool_err)?;
                styles[aci].set_color(i64::from(r), i64::from(g), i64::from(b));
            }
        }
    }
    Ok(table)
}

// -- layer data -------------------------------------------------------------------

/// The layer attributes `resolve_layer_properties` reads; viewport overrides are
/// applied to a copy of it.
#[derive(Clone, Debug)]
struct LayerData {
    name: String,
    raw_color: i64,
    flags: i64,
    linetype: String,
    lineweight: i64,
    plot: i64,
    true_color: Option<i64>,
    transparency: f64,
}

impl LayerData {
    fn load(db: &EntityDb, id: Id) -> Res<Self> {
        let true_color = if has_attr(db, id, "true_color")? { Some(attr_i64(db, id, "true_color")?) } else { None };
        let transparency = match db.alive(id)?.entity.get_xdata(ACCM_TRANSPARENCY) {
            Err(_) => 0.0,
            Ok(xdata) => {
                let raw = xdata.first().and_then(|t| t[2].as_i64()).ok_or(PyErr::IndexError)?;
                if raw & REAL_TRANSPARENCY_FLAG != 0 {
                    colors::transparency2float(raw as i32)
                } else {
                    0.0
                }
            }
        };
        Ok(Self {
            name: attr_str(db, id, "name")?,
            raw_color: attr_i64(db, id, "color")?,
            flags: attr_i64(db, id, "flags")?,
            linetype: attr_str(db, id, "linetype")?,
            lineweight: attr_i64(db, id, "lineweight")?,
            plot: attr_i64(db, id, "plot")?,
            true_color,
            transparency,
        })
    }

    fn is_on(&self) -> bool {
        self.raw_color >= 0
    }

    fn color(&self) -> i64 {
        self.raw_color.abs()
    }

    fn set_color(&mut self, color: i64) {
        self.raw_color = if self.is_on() { color.abs() } else { -color.abs() };
    }

    fn rgb(&self) -> Option<[i64; 3]> {
        self.true_color.map(|v| colors::int2rgb(v as u32).map(i64::from))
    }

    /// `layer.transparency = value`: stored as xdata, so the value is quantized.
    fn set_transparency(&mut self, value: f64) -> Res<()> {
        if !(0.0..=1.0).contains(&value) {
            return Err(PyErr::ValueError);
        }
        self.transparency = colors::transparency2float(colors::float2transparency(value));
        Ok(())
    }
}

// -- render context ---------------------------------------------------------------

pub type LayerPropsOverride = Rc<dyn Fn(&mut [&mut LayerProperties])>;

#[derive(Clone)]
pub struct RenderContext {
    saved_states: Vec<Option<Properties>>,
    pub line_pattern: HashMap<String, Vec<f64>>,
    current_block_reference_properties: Option<Properties>,
    pub export_mode: bool,
    pub override_ctb: Ctb,
    pub layers: LayerMap,
    pub fonts: HashMap<String, FontFace>,
    pub units: i64,
    pub linetype_scale: f64,
    pub measurement: i64,
    pub pdsize: f64,
    pub pdmode: i64,
    hatch_pattern_cache: Rc<RefCell<HashMap<String, Vec<PatLine>>>>,
    pub current_layout_properties: LayoutProperties,
    pub plot_styles: Table,
    pub shx_resolve_order: String,
    layer_properties_override: Option<LayerPropsOverride>,
}

fn header_f64(doc: &Drawing, key: &str, default: f64) -> f64 {
    match doc.header.get(key, PyVal::Float(default)) {
        PyVal::Float(x) => x,
        PyVal::Int(i) => i as f64,
        PyVal::Bool(b) => f64::from(u8::from(b)),
        _ => default,
    }
}

fn header_i64(doc: &Drawing, key: &str, default: i64) -> Option<i64> {
    match doc.header.get(key, PyVal::Int(default)) {
        PyVal::Int(i) => Some(i),
        PyVal::Bool(b) => Some(i64::from(b)),
        PyVal::Float(x) if x.fract() == 0.0 => Some(x as i64),
        _ => None,
    }
}

impl RenderContext {
    /// `RenderContext(doc, ctb=, export_mode=)`.
    pub fn new(doc: Option<&Drawing>, ctb: Ctb, export_mode: bool) -> Res<Self> {
        let plot_styles = load_plot_style_table(&ctb)?;
        let mut ctx = Self {
            saved_states: Vec::new(),
            line_pattern: HashMap::new(),
            current_block_reference_properties: None,
            export_mode,
            override_ctb: ctb,
            layers: LayerMap::default(),
            fonts: HashMap::new(),
            units: UNITS_UNITLESS,
            linetype_scale: 1.0,
            measurement: MEASUREMENT_IMPERIAL,
            pdsize: 0.0,
            pdmode: 0,
            hatch_pattern_cache: Rc::default(),
            current_layout_properties: LayoutProperties::modelspace(UNITS_UNITLESS)?,
            plot_styles,
            shx_resolve_order: DEFAULT_SHX_RESOLVE_ORDER.to_string(),
            layer_properties_override: None,
        };
        if let Some(doc) = doc {
            ctx.line_pattern = load_line_pattern(&doc.tables.db, &doc.tables.iter_entries(LTYPE))?;
            let modelspace = doc.layouts_get("Model")?;
            ctx.set_current_layout(doc, &modelspace, &Ctb::Path(String::new()))?;
            ctx.linetype_scale = header_f64(doc, "$LTSCALE", 1.0);
            ctx.pdsize = header_f64(doc, "$PDSIZE", 1.0);
            ctx.pdmode = header_i64(doc, "$PDMODE", 0).unwrap_or(0);
            ctx.setup_text_styles(&doc.tables.db, &doc.tables.iter_entries(STYLE))?;
            ctx.units = header_i64(doc, "$INSUNITS", 0).filter(|u| (0..=MAX_INSERT_UNITS).contains(u)).unwrap_or(UNITS_UNITLESS);
            ctx.measurement = header_i64(doc, "$MEASUREMENT", 0).filter(|m| (0..=1).contains(m)).unwrap_or(MEASUREMENT_IMPERIAL);
            if ctx.units == UNITS_UNITLESS {
                ctx.units = if ctx.measurement == MEASUREMENT_METRIC { UNITS_METERS } else { UNITS_INCHES };
            }
        }
        ctx.current_layout_properties.units = ctx.units;
        Ok(ctx)
    }

    pub fn set_layer_properties_override(&mut self, func: Option<LayerPropsOverride>) {
        self.layer_properties_override = func;
    }

    fn override_layer_properties(&mut self) {
        if let Some(func) = self.layer_properties_override.clone() {
            func(&mut self.layers.values_mut());
        }
    }

    /// `set_current_layout(layout, ctb)`; pass `Ctb::Path("")` for the default.
    pub fn set_current_layout(&mut self, doc: &Drawing, layout: &Layout, ctb: &Ctb) -> Res<()> {
        let mut ctb = ctb.clone();
        if ctb.is_empty_path() {
            ctb = self.override_ctb.clone();
        }
        if ctb.is_empty_path() {
            ctb = Ctb::Path(attr_str(&doc.tables.db, layout.object, "current_style_sheet")?);
        }
        self.current_layout_properties = LayoutProperties::from_layout(doc, layout)?;
        self.plot_styles = load_plot_style_table(&ctb)?;
        self.layers = LayerMap::default();
        self.layers = self.setup_layers(&doc.tables.db, &doc.tables.iter_entries(LAYER))?;
        self.override_layer_properties();
        Ok(())
    }

    fn setup_layers(&self, db: &EntityDb, layers: &[Id]) -> Res<LayerMap> {
        let mut map = LayerMap::default();
        for &id in layers {
            let properties = self.resolve_layer_data(&LayerData::load(db, id)?)?;
            map.insert(layer_key(&properties.layer), properties);
        }
        Ok(map)
    }

    fn setup_text_styles(&mut self, db: &EntityDb, styles: &[Id]) -> Res<()> {
        for &style in styles {
            self.add_text_style(db, style)?;
        }
        Ok(())
    }

    /// `_setup_vp_layers(vp)`.
    fn setup_vp_layers(&self, doc: &Drawing, vp: Id) -> Res<LayerMap> {
        let db = &doc.tables.db;
        let frozen: Vec<String> = db.alive(vp)?.extra.frozen.iter().map(|n| layer_key(n)).collect();
        let handle = db.handle_of(vp)?.unwrap_or_default();
        let mut layers = LayerMap::default();
        for id in doc.tables.iter_entries(LAYER) {
            let mut data = LayerData::load(db, id)?;
            let overrides = LayerOverrides::load(doc, id)?;
            if overrides.has_overrides(Some(&handle)) {
                apply_layer_overrides(doc, &handle, &mut data, &overrides)?;
            }
            let mut properties = self.resolve_layer_data(&data)?;
            let key = layer_key(&properties.layer);
            if frozen.contains(&key) {
                properties.is_visible = false;
            }
            layers.insert(key, properties);
        }
        Ok(layers)
    }

    /// `from_viewport(vp)`: a copy of this context with the layer state of `vp`.
    pub fn from_viewport(&self, doc: &Drawing, vp: Id) -> Res<RenderContext> {
        let mut ctx = self.clone();
        let mut ctb = ctx.override_ctb.clone();
        if ctb.is_empty_path() {
            let name = doc.tables.db.alive(vp)?.entity.ns.get("plot_style_name", Value::Null).map_err(ns_err)?;
            ctb = Ctb::Path(name.as_str().unwrap_or_default().to_string());
        }
        if !ctb.is_empty_path() {
            ctx.plot_styles = load_plot_style_table(&ctb)?;
        }
        ctx.layers = ctx.setup_vp_layers(doc, vp)?;
        ctx.override_layer_properties();
        Ok(ctx)
    }

    /// `resolve_layer_properties(layer)` for the layer table entry `layer`.
    pub fn resolve_layer_properties(&self, db: &EntityDb, layer: Id) -> Res<LayerProperties> {
        self.resolve_layer_data(&LayerData::load(db, layer)?)
    }

    fn resolve_layer_data(&self, layer: &LayerData) -> Res<LayerProperties> {
        let mut properties = LayerProperties::default();
        properties.layer = layer.name.clone();
        properties.pen = layer.raw_color;
        properties.color = self.true_layer_color(layer)?;
        let alpha = props::transparency_to_alpha(layer.transparency);
        if alpha < 255 {
            properties.color = props::set_color_alpha(&properties.color, alpha).map_err(perr)?;
        }
        if layer.true_color.is_none() {
            properties.has_aci_color_7 = layer.raw_color == ACI_WHITE_BLACK;
        }
        properties.linetype_name = layer.linetype.to_uppercase();
        properties.linetype_pattern = self.line_pattern.get(&properties.linetype_name).cloned().unwrap_or_default();
        properties.lineweight = self.true_layer_lineweight(layer.lineweight);
        properties.is_visible = layer.is_on() && layer.flags & LAYER_FROZEN == 0;
        if self.export_mode {
            properties.is_visible &= layer.plot != 0;
        }
        Ok(properties)
    }

    /// `add_text_style(text_style)`.
    pub fn add_text_style(&mut self, db: &EntityDb, text_style: Id) -> Res<()> {
        let name = layer_key(&attr_str(db, text_style, "name")?);
        let font_file = attr_str(db, text_style, "font")?;
        let mut font_face = None;
        if font_file.is_empty() {
            let (family, italic, bold) = extended_font_data(db, text_style)?;
            if !family.is_empty() {
                font_face = find_best_match(&family, "Regular", if bold { 700 } else { 400 }, 5, Some(italic));
            }
        } else {
            font_face = Some(resolve_font_face(&font_file, &self.shx_resolve_order));
        }
        self.fonts.insert(name, font_face.unwrap_or_else(default_font_face));
        Ok(())
    }

    fn true_layer_color(&self, layer: &LayerData) -> Res<String> {
        if let Some(rgb) = layer.rgb() {
            return rgb_to_hex(rgb);
        }
        let mut aci = layer.color();
        if !(1..=255).contains(&aci) {
            aci = ACI_WHITE_BLACK;
        }
        self.aci_to_true_color(aci)
    }

    fn true_layer_lineweight(&self, lineweight: i64) -> f64 {
        if lineweight < 0 {
            self.default_lineweight()
        } else {
            lineweight as f64 / 100.0
        }
    }

    pub fn default_lineweight(&self) -> f64 {
        DEFAULT_LINEWEIGHT
    }

    pub fn inside_block_reference(&self) -> bool {
        self.current_block_reference_properties.is_some()
    }

    pub fn push_state(&mut self, block_reference: Properties) {
        self.saved_states.push(self.current_block_reference_properties.take());
        self.current_block_reference_properties = Some(block_reference);
    }

    /// `pop_state()`: `IndexError` (Python `pop from empty list`) without a saved state.
    pub fn pop_state(&mut self) -> Res<()> {
        self.current_block_reference_properties = self.saved_states.pop().ok_or(PyErr::IndexError)?;
        Ok(())
    }

    fn block_properties(&self) -> Res<&Properties> {
        self.current_block_reference_properties.as_ref().ok_or(PyErr::AttributeError)
    }

    /// `resolve_all(entity)`.
    pub fn resolve_all(&self, db: &EntityDb, entity: Id) -> Res<Properties> {
        let mut p = Properties::default();
        p.layer = self.resolve_layer(db, entity)?;
        let resolved_layer = layer_key(&p.layer);
        let resolved = Some(resolved_layer.as_str());
        p.units = self.resolve_units();
        p.color = self.resolve_color(db, entity, resolved)?;
        p.pen = self.resolve_pen(db, entity, resolved)?;
        let (name, pattern) = self.resolve_linetype(db, entity, resolved)?;
        p.linetype_name = name;
        p.linetype_pattern = pattern;
        p.lineweight = self.resolve_lineweight(db, entity, resolved)?;
        p.linetype_scale = self.resolve_linetype_scale(db, entity)?;
        p.is_visible = self.resolve_visible(db, entity, resolved)?;
        if db.alive(entity)?.entity.ns.is_supported("style") {
            p.font = self.resolve_font(db, entity)?;
        }
        p.filling = self.resolve_filling(db, entity)?;
        Ok(p)
    }

    pub fn resolve_units(&self) -> i64 {
        self.current_layout_properties.units
    }

    pub fn resolve_linetype_scale(&self, db: &EntityDb, entity: Id) -> Res<f64> {
        Ok(attr_f64(db, entity, "ltscale")? * self.linetype_scale)
    }

    fn entity_layer_key(&self, db: &EntityDb, entity: Id, resolved_layer: Option<&str>) -> Res<String> {
        match resolved_layer {
            Some(layer) if !layer.is_empty() => Ok(layer.to_string()),
            _ => Ok(layer_key(&self.resolve_layer(db, entity)?)),
        }
    }

    pub fn resolve_visible(&self, db: &EntityDb, entity: Id, resolved_layer: Option<&str>) -> Res<bool> {
        match dxftype(db, entity)?.as_str() {
            "INSERT" => return Ok(attr_i64(db, entity, "invisible")? == 0),
            "3DFACE" => {
                let invisible = attr_i64(db, entity, "invisible_edges")?;
                return Ok((0..4).any(|i| invisible & (1 << i) == 0));
            }
            "VIEWPORT" => {
                if has_attr(db, entity, "status")? {
                    return Ok(attr_i64(db, entity, "status")? > 0);
                }
                return Ok(attr_i64(db, entity, "id")? > 1);
            }
            _ => {}
        }
        let entity_layer = self.entity_layer_key(db, entity, resolved_layer)?;
        if self.layers.get(&entity_layer).is_some_and(|l| !l.is_visible) {
            return Ok(false);
        }
        let invisible = attr_i64(db, entity, "invisible")? != 0;
        if dxftype(db, entity)? == "ATTRIB" {
            return Ok(!invisible && attr_i64(db, entity, "flags")? & ATTRIB_INVISIBLE == 0);
        }
        Ok(!invisible)
    }

    pub fn resolve_layer(&self, db: &EntityDb, entity: Id) -> Res<String> {
        let layer = attr_str(db, entity, "layer")?;
        if layer == "0" && self.inside_block_reference() {
            return Ok(self.block_properties()?.layer.clone());
        }
        Ok(layer)
    }

    fn layer_or_default(&self, key: &str) -> LayerProperties {
        self.layers.get(key).cloned().unwrap_or_default()
    }

    pub fn resolve_color(&self, db: &EntityDb, entity: Id, resolved_layer: Option<&str>) -> Res<String> {
        let aci = if has_attr(db, entity, "true_color")? { ACI_WHITE_BLACK } else { attr_i64(db, entity, "color")? };
        let entity_layer = self.entity_layer_key(db, entity, resolved_layer)?;
        let layer = self.layer_or_default(&entity_layer);
        let color = match aci {
            BYLAYER => layer.get_entity_color_from_layer(self.current_layout_properties.default_color()).to_string(),
            BYBLOCK if !self.inside_block_reference() => self.current_layout_properties.default_color().to_string(),
            BYBLOCK => self.block_properties()?.color.clone(),
            _ => self.true_entity_color(entity_rgb(db, entity)?, aci)?,
        };
        let transparency = db.alive(entity)?.entity.ns.get("transparency", Value::Null).map_err(ns_err)?;
        let alpha = self.entity_alpha_str(transparency.as_i64(), &layer.color)?;
        Ok(format!("{}{}", color_rgb_part(&color), alpha))
    }

    pub fn resolve_pen(&self, db: &EntityDb, entity: Id, resolved_layer: Option<&str>) -> Res<i64> {
        let pen = attr_i64(db, entity, "color")?;
        let entity_layer = self.entity_layer_key(db, entity, resolved_layer)?;
        Ok(match pen {
            BYLAYER => self.layer_or_default(&entity_layer).pen,
            BYBLOCK if !self.inside_block_reference() => 7,
            BYBLOCK => self.block_properties()?.pen,
            BYOBJECT => 7,
            other => other,
        })
    }

    fn entity_alpha_str(&self, raw_transparency: Option<i64>, layer_color: &str) -> Res<String> {
        match raw_transparency {
            Some(TRANSPARENCY_BYBLOCK) => {
                if self.inside_block_reference() {
                    return Ok(alpha_part(&self.block_properties()?.color).to_string());
                }
                Ok(String::new())
            }
            None => Ok(alpha_part(layer_color).to_string()),
            Some(raw) => {
                let alpha = raw & 0xFF;
                Ok(if alpha < 255 { format!("{alpha:02x}") } else { String::new() })
            }
        }
    }

    /// `resolve_aci_color(aci, resolved_layer)`.
    pub fn resolve_aci_color(&self, aci: i64, resolved_layer: &str) -> Res<String> {
        match aci {
            BYLAYER => {
                let layer = self.layer_or_default(&layer_key(resolved_layer));
                Ok(layer.get_entity_color_from_layer(self.current_layout_properties.default_color()).to_string())
            }
            BYBLOCK if !self.inside_block_reference() => Ok(self.current_layout_properties.default_color().to_string()),
            BYBLOCK => Ok(self.block_properties()?.color.clone()),
            _ => self.true_entity_color(None, aci),
        }
    }

    fn true_entity_color(&self, true_color: Option<[i64; 3]>, aci: i64) -> Res<String> {
        if let Some(rgb) = true_color {
            return rgb_to_hex(rgb);
        }
        if 0 < aci && aci < 256 {
            return self.aci_to_true_color(aci);
        }
        Ok(self.current_layout_properties.default_color().to_string())
    }

    fn aci_to_true_color(&self, aci: i64) -> Res<String> {
        if aci == ACI_WHITE_BLACK {
            return Ok(self.current_layout_properties.default_color().to_string());
        }
        let rgb = self.plot_styles.get_style(&json!(aci)).and_then(|s| s.get_color()).map_err(perr)?;
        rgb_to_hex(rgb.ok_or(PyErr::TypeError)?)
    }

    /// `resolve_linetype(entity)`: upper case name and simplified pattern.
    pub fn resolve_linetype(&self, db: &EntityDb, entity: Id, resolved_layer: Option<&str>) -> Res<(String, Vec<f64>)> {
        let aci = attr_i64(db, entity, "color")?;
        if 0 < aci && aci < 256 {
            self.plot_styles.get_style(&json!(aci)).map_err(perr)?;
        }
        let name = attr_str(db, entity, "linetype")?.to_uppercase();
        Ok(match name.as_str() {
            "BYLAYER" => {
                let entity_layer = self.entity_layer_key(db, entity, resolved_layer)?;
                let layer = self.layer_or_default(&entity_layer);
                (layer.linetype_name.clone(), layer.linetype_pattern.clone())
            }
            "BYBLOCK" if self.inside_block_reference() => {
                let block = self.block_properties()?;
                (block.linetype_name.clone(), block.linetype_pattern.clone())
            }
            "BYBLOCK" => ("STANDARD".to_string(), Vec::new()),
            _ => {
                let pattern = self.line_pattern.get(&name).cloned().unwrap_or_default();
                (name, pattern)
            }
        })
    }

    /// `resolve_lineweight(entity)` in mm, at least 0.01.
    pub fn resolve_lineweight(&self, db: &EntityDb, entity: Id, resolved_layer: Option<&str>) -> Res<f64> {
        let aci = attr_i64(db, entity, "color")?;
        let lineweight = self.raw_lineweight(db, entity, resolved_layer, aci)?;
        Ok(if lineweight > MIN_LINEWEIGHT { lineweight } else { MIN_LINEWEIGHT })
    }

    fn raw_lineweight(&self, db: &EntityDb, entity: Id, resolved_layer: Option<&str>, aci: i64) -> Res<f64> {
        if 0 < aci && aci < 256 {
            let style = self.plot_styles.get_style(&json!(aci)).map_err(perr)?;
            if style.lineweight != acadctb::OBJECT_LINEWEIGHT {
                let lineweight = self.plot_styles.get_table_lineweight(style.lineweight).map_err(perr)?;
                // `ColorDependentPlotStyles.get_lineweight` returns None for 0.0 and
                // `max(0.01, None)` raises.
                return if lineweight == 0.0 { Err(PyErr::TypeError) } else { Ok(lineweight) };
            }
        }
        let lineweight = attr_i64(db, entity, "lineweight")?;
        Ok(match lineweight {
            LINEWEIGHT_BYLAYER => {
                let entity_layer = self.entity_layer_key(db, entity, resolved_layer)?;
                self.layer_or_default(&entity_layer).lineweight
            }
            LINEWEIGHT_BYBLOCK if self.inside_block_reference() => self.block_properties()?.lineweight,
            LINEWEIGHT_BYBLOCK | LINEWEIGHT_DEFAULT => self.default_lineweight(),
            other => other as f64 / 100.0,
        })
    }

    /// `resolve_font(entity)`: `None` for the default font.
    pub fn resolve_font(&self, db: &EntityDb, entity: Id) -> Res<Option<FontFace>> {
        let style = db.alive(entity)?.entity.ns.get("style", json!("Standard")).map_err(ns_err)?;
        let style = style.as_str().ok_or(PyErr::TypeError)?;
        Ok(self.fonts.get(&layer_key(style)).cloned())
    }

    /// `resolve_filling(entity)`: only HATCH and MPOLYGON have a filling.
    pub fn resolve_filling(&self, db: &EntityDb, entity: Id) -> Res<Option<Filling>> {
        let kind = dxftype(db, entity)?;
        if kind != "HATCH" && kind != "MPOLYGON" {
            return Ok(None);
        }
        let hatch = db.alive(entity)?.extra.hatch.as_ref();
        let mut filling = Filling::default();
        if attr_i64(db, entity, "solid_fill")? == 0 {
            self.setup_pattern(db, entity, hatch, &mut filling)?;
            return Ok(Some(filling));
        }
        let Some(gradient) = hatch.and_then(|h| h.gradient.as_ref()) else {
            filling.kind = FILLING_SOLID;
            return Ok(Some(filling));
        };
        if gradient.kind == 0 {
            filling.kind = FILLING_SOLID;
            filling.gradient_color1 = Some(rgb_to_hex(gradient.color1)?);
            return Ok(Some(filling));
        }
        filling.kind = FILLING_GRADIENT;
        filling.name = gradient.name.to_uppercase();
        filling.gradient_color1 = Some(rgb_to_hex(gradient.color1)?);
        filling.gradient_color2 = Some(if gradient.one_color != 0 {
            let c = (gradient.tint * 255.0).round_ties_even() as i64;
            rgb_to_hex([c, c, c])?
        } else {
            rgb_to_hex(gradient.color2)?
        });
        filling.angle = gradient.rotation;
        filling.gradient_centered = gradient.centered;
        Ok(Some(filling))
    }

    fn setup_pattern(&self, db: &EntityDb, entity: Id, hatch: Option<&dxf_doc::hatch::Hatch>, filling: &mut Filling) -> Res<()> {
        filling.kind = FILLING_PATTERN;
        filling.name = attr_str(db, entity, "pattern_name")?.to_uppercase();
        filling.pattern_scale = attr_f64(db, entity, "pattern_scale")?;
        filling.angle = attr_f64(db, entity, "pattern_angle")?;
        if attr_i64(db, entity, "pattern_double")? != 0 {
            filling.pattern_scale *= 2.0;
        }
        let cached = self.hatch_pattern_cache.borrow().get(&filling.name).cloned();
        filling.pattern = cached;
        if filling.pattern.as_ref().is_some_and(|p| !p.is_empty()) {
            return Ok(());
        }
        let Some(lines) = hatch.and_then(|h| h.pattern.as_ref()) else { return Ok(()) };
        if filling.pattern_scale == 0.0 {
            return Err(PyErr::Named("ZeroDivisionError"));
        }
        let lines: Vec<PatLine> = lines
            .iter()
            .map(|l| PatLine { angle: l.angle, base: (l.base_point[0], l.base_point[1]), offset: (l.offset[0], l.offset[1]), dashes: l.dashes.clone() })
            .collect();
        let scaled = scale_pattern(&lines, 1.0 / filling.pattern_scale, -filling.angle);
        self.hatch_pattern_cache.borrow_mut().insert(filling.name.clone(), scaled.clone());
        filling.pattern = Some(scaled);
        Ok(())
    }
}

/// `RenderContext._apply_layer_overrides`.
fn apply_layer_overrides(doc: &Drawing, vp_handle: &str, layer: &mut LayerData, overrides: &LayerOverrides) -> Res<()> {
    layer.set_color(overrides.get_color(doc, vp_handle)?);
    if let Some(rgb) = overrides.get_rgb(doc, vp_handle)? {
        layer.true_color = Some(i64::from(colors::rgb2int(rgb)));
    }
    layer.set_transparency(overrides.get_transparency(doc, vp_handle)?)?;
    layer.linetype = overrides.get_linetype(doc, vp_handle)?;
    layer.lineweight = overrides.get_lineweight(doc, vp_handle)?;
    Ok(())
}
