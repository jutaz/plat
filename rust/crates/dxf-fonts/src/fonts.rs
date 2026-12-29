//! Pure parts of `ezdxf.fonts.fonts`, `font_face`, `font_measurements`, `font_synonyms`
//! and `MonospaceFont`.
//!
//! TrueType files are scanned by `crate::font_scan`. TrueType fonts are measured/rendered by `crate::ttf` from font *bytes*. There is no system
//! Fonts are supplied as bytes (`sideload_ttf`), registered in the manager
//! (`add_font_entry`, `loads`) or found by `scan_all`/`build`; resolve through `make_font`.

use crate::shapefile::to_glyph_path;
use dxf_math::Vec3;
use dxf_path::Path;
use dxf_shapes::npshapes::Path2d;

pub const SHX_FONTS: [(&str, &str); 28] = [
    ("AMGDT", "amgdt___.ttf"),
    ("AMGDT.SHX", "amgdt___.ttf"),
    ("COMPLEX", "complex_.ttf"),
    ("COMPLEX.SHX", "complex_.ttf"),
    ("ISOCP", "isocp.ttf"),
    ("ISOCP.SHX", "isocp.ttf"),
    ("ITALIC", "italicc_.ttf"),
    ("ITALIC.SHX", "italicc_.ttf"),
    ("GOTHICG", "gothicg_.ttf"),
    ("GOTHICG.SHX", "gothicg_.ttf"),
    ("GREEKC", "greekc.ttf"),
    ("GREEKC.SHX", "greekc.ttf"),
    ("ROMANS", "romans__.ttf"),
    ("ROMANS.SHX", "romans__.ttf"),
    ("SCRIPTS", "scripts_.ttf"),
    ("SCRIPTS.SHX", "scripts_.ttf"),
    ("SCRIPTC", "scriptc_.ttf"),
    ("SCRIPTC.SHX", "scriptc_.ttf"),
    ("SIMPLEX", "simplex_.ttf"),
    ("SIMPLEX.SHX", "simplex_.ttf"),
    ("SYMATH", "symath__.ttf"),
    ("SYMATH.SHX", "symath__.ttf"),
    ("SYMAP", "symap___.ttf"),
    ("SYMAP.SHX", "symap___.ttf"),
    ("SYMETEO", "symeteo_.ttf"),
    ("SYMETEO.SHX", "symeteo_.ttf"),
    ("TXT", "txt_____.ttf"),
    ("TXT.SHX", "txt_____.ttf"),
];

pub const LFF_FONTS: [(&str, &str); 2] = [("TXT", "standard.lff"), ("TXT.SHX", "standard.lff")];

pub const FONT_SYNONYMS: [(&str, &str); 5] = [
    ("ariblk.ttf", "Arial Black.ttf"),
    ("comic.ttf", "Comic Sans MS.ttf"),
    ("arialuni.ttf", "Arial Unicode.ttf"),
    ("times.ttf", "Times New Roman.ttf"),
    ("trebuc.ttf", "Trebuchet MS.ttf"),
];

pub const DESCENDER_FACTOR: f64 = 0.333;
pub const X_HEIGHT_FACTOR: f64 = 0.666;
pub const MIN_CAP_HEIGHT: f64 = 1e-9;

pub fn shx_fonts() -> Vec<(&'static str, &'static str)> {
    SHX_FONTS.to_vec()
}

pub fn ttf_to_shx_table() -> Vec<(&'static str, &'static str)> {
    shx_fonts().into_iter().filter(|(k, _)| k.ends_with("SHX")).map(|(k, v)| (v, k)).collect()
}

pub fn map_shx_to_ttf(font_name: &str) -> String {
    let upper = font_name.to_uppercase();
    shx_fonts().iter().find(|(k, _)| *k == upper).map_or_else(|| font_name.to_string(), |(_, v)| v.to_string())
}

pub fn map_shx_to_lff(font_name: &str, has_font: &dyn Fn(&str) -> bool) -> String {
    let upper = font_name.to_uppercase();
    let name = LFF_FONTS.iter().find(|(k, _)| *k == upper).map_or("", |(_, v)| v);
    if has_font(name) {
        return name.to_string();
    }
    let lff_name = if !upper.ends_with(".SHX") {
        format!("{font_name}.lff")
    } else {
        let n = font_name.chars().count();
        format!("{}.lff", font_name.chars().take(n.saturating_sub(4)).collect::<String>())
    };
    if has_font(&lff_name) {
        return lff_name;
    }
    font_name.to_string()
}

pub fn is_shx_font_name(font_name: &str) -> bool {
    let name = font_name.to_lowercase();
    name.ends_with(".shx") || !name.contains('.')
}

pub fn map_ttf_to_shx(ttf: &str) -> Option<&'static str> {
    let lower = ttf.to_lowercase();
    ttf_to_shx_table().iter().find(|(k, _)| *k == lower).map(|(_, v)| *v)
}

pub fn resolve_shx_font_name(font_name: &str, order: &str, has_font: &dyn Fn(&str) -> bool) -> String {
    let mut font_name = font_name.to_string();
    if order.is_empty() {
        return font_name;
    }
    for t in order.to_lowercase().chars() {
        match t {
            't' => {
                let name = map_shx_to_ttf(&font_name);
                if has_font(&name) {
                    return name;
                }
            }
            's' => {
                if !font_name.to_lowercase().ends_with(".shx") {
                    font_name.push_str(".shx");
                }
                if has_font(&font_name) {
                    return font_name;
                }
            }
            'l' => {
                let name = map_shx_to_lff(&font_name, has_font);
                if has_font(&name) {
                    return name;
                }
            }
            _ => {}
        }
    }
    font_name
}

#[derive(Debug, Clone)]
pub struct FontFace {
    pub filename: String,
    pub family: String,
    pub style: String,
    pub weight: i64,
    pub width: i64,
}

impl FontFace {
    pub fn is_italic(&self) -> bool {
        self.style.to_lowercase().contains("italic")
    }

    pub fn is_oblique(&self) -> bool {
        self.style.to_lowercase().contains("oblique")
    }

    pub fn is_bold(&self) -> bool {
        self.weight > 400
    }

    pub fn weight_str(&self) -> &'static str {
        get_weight_str(self.weight)
    }

    pub fn width_str(&self) -> &'static str {
        get_width_str(self.width)
    }

    pub fn distance(&self, o: &FontFace) -> (i64, i64) {
        (self.weight - o.weight, self.width - o.width)
    }
}

const WEIGHT_STR: [&str; 9] = ["Thin", "ExtraLight", "Light", "Normal", "Medium", "SemiBold", "Bold", "ExtraBold", "Black"];
const WIDTH_STR: [&str; 9] = [
    "UltraCondensed",
    "ExtraCondensed",
    "Condensed",
    "SemiCondensed",
    "Medium",
    "SemiExpanded",
    "Expanded",
    "ExtraExpanded",
    "UltraExpanded",
];

pub fn get_weight_str(weight: i64) -> &'static str {
    // Python round() is round-half-even
    let key = (((weight + 1) as f64 / 100.0).round_ties_even() * 100.0).min(900.0).max(100.0);
    WEIGHT_STR[(key / 100.0) as usize - 1]
}

pub fn get_width_str(width: i64) -> &'static str {
    WIDTH_STR[(width.min(9).max(1) - 1) as usize]
}

#[derive(Debug, Clone, Copy)]
pub struct Measurements {
    pub baseline: f64,
    pub cap_height: f64,
    pub x_height: f64,
    pub descender_height: f64,
}

impl Measurements {
    pub fn scale(&self, f: f64) -> Measurements {
        Measurements {
            baseline: self.baseline * f,
            cap_height: self.cap_height * f,
            x_height: self.x_height * f,
            descender_height: self.descender_height * f,
        }
    }

    pub fn shift(&self, d: f64) -> Measurements {
        Measurements { baseline: self.baseline + d, ..*self }
    }

    pub fn scale_from_baseline(&self, desired: f64) -> Result<Measurements, &'static str> {
        if self.cap_height == 0.0 {
            return Err("ZeroDivisionError");
        }
        let f = desired / self.cap_height;
        Ok(Measurements { baseline: self.baseline, cap_height: desired, x_height: self.x_height * f, descender_height: self.descender_height * f })
    }

    pub fn cap_top(&self) -> f64 {
        self.baseline + self.cap_height
    }

    pub fn x_top(&self) -> f64 {
        self.baseline + self.x_height
    }

    pub fn bottom(&self) -> f64 {
        self.baseline - self.descender_height
    }

    pub fn total_height(&self) -> f64 {
        self.cap_height + self.descender_height
    }
}

/// `get_font_measurements(name, map_shx=False)` for SHX names.
pub fn shx_default_measurements() -> Measurements {
    Measurements { baseline: 0.0, cap_height: 1.0, x_height: X_HEIGHT_FACTOR, descender_height: DESCENDER_FACTOR }
}

pub struct MonospaceFont {
    pub measurements: Measurements,
    width_factor: f64,
    space_width: f64,
}

impl MonospaceFont {
    pub fn new(cap_height: f64, width_factor: f64, baseline: f64, descender_factor: f64, x_height_factor: f64) -> MonospaceFont {
        let measurements = Measurements {
            baseline,
            cap_height,
            x_height: cap_height * x_height_factor,
            descender_height: cap_height * descender_factor,
        };
        let width_factor = width_factor.abs();
        MonospaceFont { measurements, width_factor, space_width: measurements.cap_height * width_factor }
    }

    pub fn space_width(&self) -> f64 {
        self.space_width
    }

    pub fn text_width(&self, text: &str) -> f64 {
        self.text_width_ex(text, self.measurements.cap_height, self.width_factor)
    }

    pub fn text_width_ex(&self, text: &str, cap_height: f64, width_factor: f64) -> f64 {
        text.chars().count() as f64 * cap_height * width_factor
    }

    pub fn text_path(&self, text: &str) -> Result<Path2d, E> {
        self.text_path_ex(text, self.measurements.cap_height, self.width_factor)
    }

    pub fn text_path_ex(&self, text: &str, cap_height: f64, width_factor: f64) -> Result<Path2d, E> {
        let w = self.text_width_ex(text, cap_height, width_factor);
        let mut p = Path::default();
        p.line_to(Vec3::from_xyz(w, 0.0, 0.0))?;
        p.line_to(Vec3::from_xyz(w, cap_height, 0.0))?;
        p.line_to(Vec3::from_xyz(0.0, cap_height, 0.0))?;
        p.close()?;
        to_glyph_path(&p).map_err(|_| "invalid glyph path")
    }

    pub fn text_glyph_paths(&self, text: &str, cap_height: f64, width_factor: f64) -> Result<Vec<Path2d>, E> {
        Ok(vec![self.text_path_ex(text, cap_height, width_factor)?])
    }
}

pub fn valid_text_height(h: f64) -> f64 {
    if h > MIN_CAP_HEIGHT {
        h
    } else {
        2.5
    }
}

pub fn caret_decode(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '^' && i + 1 < chars.len() && chars[i + 1] != '\n' {
            let c = chars[i + 1] as i64;
            out.push(char::from_u32((c - 64).rem_euclid(126) as u32).expect("below 126"));
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `ezdxf.tools.text.plain_text` for TEXT, ATTRIB and ATTDEF content.
pub fn plain_text(text: &str) -> String {
    let decoded = caret_decode(text).replace('\n', "").replace('\r', "");
    let chars: Vec<char> = decoded.trim_end_matches('^').chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '%' && chars.get(i + 1) == Some(&'%') {
            let code: String = chars.get(i + 2).map(|c| c.to_lowercase().collect()).unwrap_or_default();
            let letter = match code.as_str() {
                "c" => Some('\u{d8}'),
                "d" => Some('\u{b0}'),
                "p" => Some('\u{b1}'),
                "%" => Some('%'),
                _ => None,
            };
            if let Some(l) = letter {
                out.push(l);
                i += 3;
                continue;
            }
            if "kou".contains(code.as_str()) {
                i += 3;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// `text_size()` of a TEXT entity without a document (MonospaceFont).
pub fn text_size(height: f64, width: f64, text: &str) -> (f64, f64, f64) {
    let cap = valid_text_height(height);
    // DXF attribute validator `is_greater_zero` with fixer RETURN_DEFAULT (default 1)
    let width = if width > 0.0 { width } else { 1.0 };
    let font = MonospaceFont::new(cap, width, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR);
    let content = plain_text(text);
    let w = if content.is_empty() { 0.0 } else { font.text_width(&content) };
    (w, cap, font.measurements.total_height())
}

// ---------------------------------------------------------------------------
// `ezdxf.fonts.font_manager.FontManager` and the font factory `fonts.make_font()`.
// Face discovery of TrueType files (fontTools name/OS/2 tables) and TrueType glyph
// rendering are not portable, shape (.shx/.shp) and LibreCAD (.lff) fonts are.
// ---------------------------------------------------------------------------

use crate::lff;
use crate::shapefile::{self, OrderedMap, E};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub const FONT_NOT_FOUND: E = "FontNotFoundError";
pub const UNSUPPORTED_FONT: E = "UnsupportedFont";
pub const MONOSPACE: &str = "*monospace";
pub const CURRENT_CACHE_VERSION: i64 = 2;
pub const DEFAULT_FONTS: [&str; 7] = [
    "ArialUni.ttf",
    "Arial Unicode.ttf",
    "Arial.ttf",
    "DejaVuSansCondensed.ttf",
    "DejaVuSans.ttf",
    "LiberationSans-Regular.ttf",
    "OpenSans-Regular.ttf",
];
pub const FALLBACK_SHAPE_FILES: [&str; 4] = ["txt.shx", "txt.shp", "iso.shx", "iso.shp"];
pub const SUPPORTED_TTF_TYPES: [&str; 3] = [".ttf", ".ttc", ".otf"];
pub const SUPPORTED_SHAPE_FILES: [&str; 3] = [".shx", ".shp", ".lff"];

impl Default for FontFace {
    fn default() -> Self {
        FontFace { filename: String::new(), family: "sans-serif".into(), style: "Regular".into(), weight: 400, width: 5 }
    }
}

/// `pathlib.PurePosixPath(p).name`.
pub fn path_name(p: &str) -> &str {
    p.split('/').filter(|s| !s.is_empty() && *s != ".").last().unwrap_or("")
}

/// `pathlib.PurePosixPath(p).suffix` (Python 3.12).
pub fn path_suffix(p: &str) -> &str {
    let name = path_name(p);
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => &name[i..],
        _ => "",
    }
}

fn path_stem(p: &str) -> &str {
    let name = path_name(p);
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => &name[..i],
        _ => name,
    }
}

/// `str.strip()` emptiness test, Python whitespace includes U+001C..U+001F.
fn py_is_blank(s: &str) -> bool {
    s.chars().all(|c| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

#[derive(Debug, Clone)]
pub struct CacheEntry {
    pub file_path: String,
    pub font_face: FontFace,
}

#[derive(Default)]
pub struct FontCache {
    cache: OrderedMap<String, CacheEntry>,
}

fn generic_family(f: &str) -> &str {
    match f {
        "serif" => "DejaVu Serif",
        "sans-serif" => "DejaVu Sans",
        "monospace" => "DejaVu Sans Mono",
        other => other,
    }
}

impl FontCache {
    pub fn key(name: &str) -> String {
        name.to_lowercase()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.cache.contains_key(&Self::key(name))
    }

    pub fn len(&self) -> usize {
        self.cache.len()
    }

    pub fn set(&mut self, name: &str, entry: CacheEntry) {
        self.cache.insert(Self::key(name), entry);
    }

    pub fn add_entry(&mut self, path: &str, face: FontFace) {
        self.cache.insert(Self::key(path_name(path)), CacheEntry { file_path: path.to_string(), font_face: face });
    }

    pub fn get(&self, name: &str, fallback: &str) -> Result<&CacheEntry, E> {
        if let Some(e) = self.cache.get(&Self::key(name)) {
            return Ok(e);
        }
        self.cache.get(&Self::key(fallback)).ok_or(FONT_NOT_FOUND)
    }

    pub fn find_best_match(&self, face: &FontFace) -> Option<FontFace> {
        if let Some(e) = self.cache.get(&Self::key(&face.filename)) {
            return Some(e.font_face.clone());
        }
        self.find_best_match_ex(&face.family, &face.style, face.weight, face.width, Some(face.is_italic()))
    }

    pub fn find_best_match_ex(&self, family: &str, style: &str, weight: i64, width: i64, italic: Option<bool>) -> Option<FontFace> {
        let key = generic_family(family).to_lowercase();
        let mut entries: Vec<&CacheEntry> =
            self.cache.values().filter(|e| e.font_face.family.to_lowercase().starts_with(&key)).collect();
        if entries.is_empty() {
            return None;
        }
        if entries.len() == 1 {
            return Some(entries[0].font_face.clone());
        }
        let skey = style.to_lowercase();
        let by_style: Vec<&CacheEntry> = entries.iter().copied().filter(|e| e.font_face.style.to_lowercase().contains(&skey)).collect();
        if by_style.len() == 1 {
            return Some(by_style[0].font_face.clone());
        }
        if !by_style.is_empty() {
            entries = by_style;
        }
        // `is_italic is not italic`: with italic None the flag differs always.
        entries.sort_by_key(|e| {
            let differs = match italic {
                None => true,
                Some(b) => e.font_face.is_italic() != b,
            };
            ((e.font_face.weight - weight).abs(), differs, (e.font_face.width - width).abs())
        });
        Some(entries[0].font_face.clone())
    }

    /// `FontCache.loads()`: the cache is only replaced on success.
    pub fn loads(&mut self, s: &str) -> Result<(), E> {
        use serde_json::Value;
        const IO: E = "OSError";
        const TYPE: E = "TypeError";
        let content: Value = serde_json::from_str(s).map_err(|_| IO)?;
        let obj = match &content {
            Value::Object(o) => o,
            _ => return Err(TYPE),
        };
        let (version, faces) = match (obj.get("version"), obj.get("font-faces")) {
            (Some(v), Some(f)) => (v, f),
            _ => return Err(IO),
        };
        if version.as_f64() != Some(CURRENT_CACHE_VERSION as f64) {
            return Err(IO);
        }
        let list = match faces {
            Value::Array(a) => a,
            Value::String(s) if s.is_empty() => return self.replace(OrderedMap::default()),
            Value::Object(o) if o.is_empty() => return self.replace(OrderedMap::default()),
            Value::String(_) | Value::Object(_) => return Err(IO),
            _ => return Err(TYPE),
        };
        let mut cache: OrderedMap<String, CacheEntry> = OrderedMap::default();
        for entry in list {
            let a = match entry {
                Value::Array(a) => a,
                Value::String(_) | Value::Object(_) => return Err(IO),
                _ => return Err(TYPE),
            };
            if a.len() != 5 {
                return Err(IO);
            }
            let path = a[0].as_str().ok_or(TYPE)?;
            let (family, style) = (a[1].as_str().ok_or(TYPE)?, a[2].as_str().ok_or(TYPE)?);
            let (weight, width) = (a[3].as_i64().ok_or(TYPE)?, a[4].as_i64().ok_or(TYPE)?);
            let name = path_name(path);
            let face = FontFace { filename: name.to_string(), family: family.into(), style: style.into(), weight, width };
            cache.insert(Self::key(name), CacheEntry { file_path: path.to_string(), font_face: face });
        }
        self.replace(cache)
    }

    fn replace(&mut self, c: OrderedMap<String, CacheEntry>) -> Result<(), E> {
        self.cache = c;
        Ok(())
    }
}

pub fn get_shape_file_font_face(path: &str) -> FontFace {
    let ext = path_suffix(path).to_lowercase();
    let width = match ext.as_str() {
        ".shp" => 6,
        ".lff" => 7,
        _ => 5,
    };
    FontFace {
        filename: path_name(path).to_string(),
        family: path_stem(path).to_lowercase(),
        style: ext,
        weight: 400,
        width,
    }
}

pub trait Glyphs {
    fn raw_space_width(&self) -> f64;
    fn raw_measurements(&self) -> Measurements;
    fn scaling_factor(&self, cap_height: f64) -> f64;
    fn text_length(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<f64, E>;
    fn glyph_paths(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<Vec<Path2d>, E>;
    fn text_path(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<Path2d, E>;
}

fn conv(m: shapefile::FontMeasurements) -> Measurements {
    Measurements { baseline: m.baseline, cap_height: m.cap_height, x_height: m.x_height, descender_height: m.descender_height }
}

impl Glyphs for shapefile::GlyphCache {
    fn raw_space_width(&self) -> f64 {
        self.space_width
    }
    fn raw_measurements(&self) -> Measurements {
        conv(self.font_measurements.expect("initialised"))
    }
    fn scaling_factor(&self, c: f64) -> f64 {
        self.get_scaling_factor(c)
    }
    fn text_length(&mut self, t: &str, c: f64, w: f64) -> Result<f64, E> {
        self.get_text_length(t, c, w)
    }
    fn glyph_paths(&mut self, t: &str, c: f64, w: f64) -> Result<Vec<Path2d>, E> {
        self.get_text_glyph_paths(t, c, w)
    }
    fn text_path(&mut self, t: &str, c: f64, w: f64) -> Result<Path2d, E> {
        self.get_text_path(t, c, w)
    }
}

impl Glyphs for lff::GlyphCache {
    fn raw_space_width(&self) -> f64 {
        self.space_width
    }
    fn raw_measurements(&self) -> Measurements {
        conv(self.measurements())
    }
    fn scaling_factor(&self, c: f64) -> f64 {
        self.get_scaling_factor(c)
    }
    fn text_length(&mut self, t: &str, c: f64, w: f64) -> Result<f64, E> {
        self.get_text_length(t, c, w)
    }
    fn glyph_paths(&mut self, t: &str, c: f64, w: f64) -> Result<Vec<Path2d>, E> {
        self.get_text_glyph_paths(t, c, w)
    }
    fn text_path(&mut self, t: &str, c: f64, w: f64) -> Result<Path2d, E> {
        self.get_text_path(t, c, w)
    }
}

/// `_CachedFont` (ShapeFileFont, LibreCadFont).
pub struct CachedFont {
    pub class: &'static str,
    pub name: String,
    cache: Rc<RefCell<dyn Glyphs>>,
    cap_height: f64,
    width_factor: f64,
    pub measurements: Measurements,
    space_width: f64,
}

impl CachedFont {
    fn new(class: &'static str, name: &str, cache: Rc<RefCell<dyn Glyphs>>, cap_height: f64, width_factor: f64) -> CachedFont {
        let (scale, raw, raw_space) = {
            let c = cache.borrow();
            (c.scaling_factor(cap_height), c.raw_measurements(), c.raw_space_width())
        };
        CachedFont {
            class,
            name: name.to_string(),
            cache,
            cap_height,
            width_factor,
            measurements: raw.scale(scale),
            space_width: raw_space * scale * width_factor,
        }
    }

    pub fn space_width(&self) -> f64 {
        self.space_width
    }

    pub fn text_width(&self, text: &str) -> Result<f64, E> {
        self.text_width_ex(text, self.cap_height, self.width_factor)
    }

    pub fn text_width_ex(&self, text: &str, cap_height: f64, width_factor: f64) -> Result<f64, E> {
        if py_is_blank(text) {
            return Ok(0.0);
        }
        self.cache.borrow_mut().text_length(text, cap_height, width_factor)
    }

    pub fn text_path(&self, text: &str) -> Result<Path2d, E> {
        self.text_path_ex(text, self.cap_height, self.width_factor)
    }

    pub fn text_path_ex(&self, text: &str, cap_height: f64, width_factor: f64) -> Result<Path2d, E> {
        self.cache.borrow_mut().text_path(text, cap_height, width_factor)
    }

    pub fn text_glyph_paths(&self, text: &str, cap_height: f64, width_factor: f64) -> Result<Vec<Path2d>, E> {
        self.cache.borrow_mut().glyph_paths(text, cap_height, width_factor)
    }
}

/// `sideload_ttf()` from font bytes: `_UnmanagedTrueTypeFont`, no fallback font.
pub fn sideload_ttf(data: Vec<u8>, cap_height: f64, width_factor: f64) -> Result<CachedFont, E> {
    sideload_ttf_class("_UnmanagedTrueTypeFont", "", data, cap_height, width_factor)
}

fn sideload_ttf_class(class: &'static str, name: &str, data: Vec<u8>, cap_height: f64, width_factor: f64) -> Result<CachedFont, E> {
    let font = crate::ttf::TtfFont::from_bytes(data, false)?;
    font.scaling_factor(cap_height)?;
    let cache: Rc<RefCell<dyn Glyphs>> = Rc::new(RefCell::new(font));
    Ok(CachedFont::new(class, name, cache, cap_height, width_factor))
}

pub enum Font {
    Mono(MonospaceFont),
    Cached(CachedFont),
    /// `TrueTypeFont` (class `TrueTypeFont`, resolved through the font cache).
    TrueType(CachedFont),
}

impl Font {
    pub fn class_name(&self) -> &'static str {
        match self {
            Font::Mono(_) => "MonospaceFont",
            Font::Cached(c) => c.class,
            Font::TrueType(_) => "TrueTypeFont",
        }
    }

    pub fn name(&self) -> String {
        match self {
            Font::Mono(_) => MONOSPACE.to_string(),
            Font::Cached(c) => c.name.clone(),
            Font::TrueType(c) => c.name.clone(),
        }
    }
}

/// `FontManager` with the state quirks of the oracle (match cache and fallback
/// names survive `clear()`/`loads()`).
#[derive(Default)]
pub struct FontManager {
    font_cache: FontCache,
    match_cache: HashMap<(String, String, i64, i64, Option<bool>), Option<FontFace>>,
    shape_caches: HashMap<String, Rc<RefCell<shapefile::GlyphCache>>>,
    lff_caches: HashMap<String, Rc<RefCell<lff::GlyphCache>>>,
    fallback_font_name: String,
    fallback_shape_file: String,
    fallback_lff: String,
}

impl FontManager {
    pub fn new() -> FontManager {
        FontManager::default()
    }

    pub fn has_font(&self, name: &str) -> bool {
        self.font_cache.contains(name)
    }

    pub fn len(&self) -> usize {
        self.font_cache.len()
    }

    pub fn clear(&mut self) {
        self.font_cache = FontCache::default();
        self.fallback_font_name.clear();
    }

    pub fn loads(&mut self, s: &str) -> Result<(), E> {
        self.font_cache.loads(s)
    }

    pub fn fallback_font_name(&mut self) -> String {
        if !self.fallback_font_name.is_empty() {
            return self.fallback_font_name.clone();
        }
        let mut name = DEFAULT_FONTS[0].to_string();
        for n in DEFAULT_FONTS {
            if let Ok(e) = self.font_cache.get(n, &name) {
                name = path_name(&e.file_path).to_string();
                break;
            }
        }
        self.fallback_font_name = name.clone();
        name
    }

    pub fn fallback_shapefile(&mut self) -> String {
        if !self.fallback_shape_file.is_empty() {
            return self.fallback_shape_file.clone();
        }
        for n in FALLBACK_SHAPE_FILES {
            if self.font_cache.contains(n) {
                self.fallback_shape_file = n.to_string();
                return n.to_string();
            }
        }
        String::new()
    }

    /// The oracle iterates FALLBACK_SHAPE_FILES here and stores into the shape file slot.
    pub fn fallback_lff(&mut self) -> String {
        if !self.fallback_lff.is_empty() {
            return self.fallback_lff.clone();
        }
        for n in FALLBACK_SHAPE_FILES {
            if self.font_cache.contains(n) {
                self.fallback_shape_file = n.to_string();
                return n.to_string();
            }
        }
        String::new()
    }

    pub fn get_shapefile_glyph_cache(&mut self, name: &str) -> Result<Rc<RefCell<shapefile::GlyphCache>>, E> {
        if let Some(c) = self.shape_caches.get(name) {
            return Ok(c.clone());
        }
        let fallback = self.fallback_shapefile();
        let path = self.font_cache.get(name, &fallback)?.file_path.clone();
        let file = shapefile::readfile(&path).map_err(|e| match e {
            "FileNotFoundError" | "PermissionError" | "OSError" => FONT_NOT_FOUND,
            shapefile::UNSUPPORTED_SHAPE_FILE => UNSUPPORTED_FONT,
            other => other,
        })?;
        let cache = shapefile::GlyphCache::new(file).map_err(|_| UNSUPPORTED_FONT)?;
        let rc = Rc::new(RefCell::new(cache));
        self.shape_caches.insert(name.to_string(), rc.clone());
        Ok(rc)
    }

    pub fn get_lff_glyph_cache(&mut self, name: &str) -> Result<Rc<RefCell<lff::GlyphCache>>, E> {
        if let Some(c) = self.lff_caches.get(name) {
            return Ok(c.clone());
        }
        let fallback = self.fallback_lff();
        let path = self.font_cache.get(name, &fallback)?.file_path.clone();
        let bytes = std::fs::read(&path).map_err(|_| FONT_NOT_FOUND)?;
        let text = String::from_utf8(bytes).map_err(|_| "UnicodeDecodeError")?;
        // `Path.read_text()` uses universal newlines
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let font = lff::loads(&text)?;
        let cache = lff::GlyphCache::new(font).map_err(|_| UNSUPPORTED_FONT)?;
        let rc = Rc::new(RefCell::new(cache));
        self.lff_caches.insert(name.to_string(), rc.clone());
        Ok(rc)
    }

    pub fn get_font_face(&mut self, name: &str) -> Result<FontFace, E> {
        let fallback = self.fallback_font_name();
        Ok(self.font_cache.get(name, &fallback)?.font_face.clone())
    }

    pub fn find_best_match(&mut self, family: &str, style: &str, weight: i64, width: i64, italic: Option<bool>) -> Option<FontFace> {
        let key = (family.to_string(), style.to_string(), weight, width, italic);
        if let Some(r) = self.match_cache.get(&key) {
            return r.clone();
        }
        let r = self.font_cache.find_best_match_ex(family, style, weight, width, italic);
        self.match_cache.insert(key, r.clone());
        r
    }

    pub fn find_font_name(&mut self, face: &FontFace) -> Result<String, E> {
        match self.font_cache.find_best_match(face) {
            Some(f) => Ok(f.filename),
            None => {
                let fb = self.fallback_font_name();
                Ok(self.get_font_face(&fb)?.filename)
            }
        }
    }

    pub fn add_synonyms(&mut self, synonyms: &[(&str, &str)], reverse: bool) {
        for (name, syn) in synonyms {
            if !self.font_cache.contains(name) || self.font_cache.contains(syn) {
                continue;
            }
            let entry = self.font_cache.cache.get(&FontCache::key(name)).cloned().expect("contains");
            self.font_cache.set(syn, entry);
        }
        if reverse {
            let rev: Vec<(&str, &str)> = synonyms.iter().map(|(k, v)| (*v, *k)).collect();
            self.add_synonyms(&rev, false);
        }
    }

    pub fn scan_all(&mut self, folders: &[&str]) -> Result<(), E> {
        for f in folders {
            let f = f.trim_matches(|c| c == '\'' || c == '"');
            if f.is_empty() {
                continue;
            }
            let expanded = match (f.strip_prefix('~'), std::env::var("HOME")) {
                (Some(rest), Ok(home)) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
                _ => f.to_string(),
            };
            self.scan_folder(std::path::Path::new(&expanded))?;
        }
        Ok(())
    }

    /// `FontManager.build()`: the platform font directories (or `folders`) plus `support_dirs`.
    pub fn build(&mut self, folders: &[&str], support_dirs: &[&str]) -> Result<(), E> {
        let mut dirs: Vec<String> =
            if folders.is_empty() { crate::font_scan::platform_font_dirs() } else { folders.iter().map(|s| s.to_string()).collect() };
        dirs.extend(support_dirs.iter().map(|s| s.to_string()));
        self.scan_all(&dirs.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// TrueType files that cannot be read or parsed are skipped (the oracle logs a warning).
    pub fn scan_folder(&mut self, folder: &std::path::Path) -> Result<(), E> {
        if !folder.exists() {
            return Ok(());
        }
        let rd = match std::fs::read_dir(folder) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Ok(()),
            Err(_) => return Err("NotADirectoryError"),
        };
        for item in rd.flatten() {
            let p = item.path();
            if p.is_dir() {
                self.scan_folder(&p)?;
                continue;
            }
            let s = p.to_string_lossy().to_string();
            let ext = path_suffix(&s).to_lowercase();
            if SUPPORTED_TTF_TYPES.contains(&ext.as_str()) {
                let face = std::fs::read(&p).ok().and_then(|d| crate::font_scan::get_ttf_font_face(path_name(&s), &d));
                if let Some(face) = face {
                    self.font_cache.add_entry(&s, face);
                }
            } else if SUPPORTED_SHAPE_FILES.contains(&ext.as_str()) {
                self.font_cache.add_entry(&s, get_shape_file_font_face(&s));
            }
        }
        Ok(())
    }

    /// `fonts.get_font_face(name, map_shx)`.
    pub fn fonts_get_font_face(&mut self, name: &str, map_shx: bool) -> Result<FontFace, E> {
        let name = if map_shx { map_shx_to_ttf(name) } else { name.to_string() };
        self.get_font_face(&name)
    }

    /// `fonts.map_shx_to_lff` against this manager.
    pub fn map_shx_to_lff(&self, name: &str) -> String {
        map_shx_to_lff(name, &|n| self.has_font(n))
    }

    pub fn resolve_shx_font_name(&self, name: &str, order: &str) -> String {
        resolve_shx_font_name(name, order, &|n| self.has_font(n))
    }

    /// `fonts.resolve_font_face(name, order)`.
    pub fn resolve_font_face(&mut self, name: &str, order: &str) -> Result<FontFace, E> {
        let name = if is_shx_font_name(name) { self.resolve_shx_font_name(name, order) } else { name.to_string() };
        self.get_font_face(&name)
    }

    /// `TrueTypeFont(name, ..)` inside `make_font()`: `FontNotFoundError` ends in the last resort
    /// font, `UnsupportedFont` is replaced by the fallback font (`TrueTypeFont.create_cache`).
    fn true_type(&mut self, name: &str, cap_height: f64, width_factor: f64, last_resort: MonospaceFont) -> Result<Font, E> {
        match self.make_ttf_font(name, cap_height, width_factor) {
            Ok(f) => Ok(Font::TrueType(f)),
            Err(FONT_NOT_FOUND) => Ok(Font::Mono(last_resort)),
            Err(UNSUPPORTED_FONT) => {
                let fallback = self.fallback_font_name();
                match self.make_ttf_font(&fallback, cap_height, width_factor) {
                    Ok(mut f) => {
                        f.name = name.to_string();
                        Ok(Font::TrueType(f))
                    }
                    Err(FONT_NOT_FOUND) => Ok(Font::Mono(last_resort)),
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        }
    }

    /// Registers a font file (no scan): `path` is read by `make_ttf_font` on demand.
    pub fn add_font_entry(&mut self, path: &str, face: FontFace) {
        self.font_cache.add_entry(path, face);
    }

    /// `TrueTypeFont(name, ..)` through the font cache (file path lookup, fallback font on a
    /// missing key); sfnt parsing errors end in `FontNotFoundError` like `get_ttf_font`.
    pub fn make_ttf_font(&mut self, name: &str, cap_height: f64, width_factor: f64) -> Result<CachedFont, E> {
        let fallback = self.fallback_font_name();
        let path = self.font_cache.get(name, &fallback)?.file_path.clone();
        let data = std::fs::read(&path).map_err(|_| FONT_NOT_FOUND)?;
        match sideload_ttf_class("TrueTypeFont", name, data, cap_height, width_factor) {
            Err(crate::ttf::TTLIB_ERROR) => Err(FONT_NOT_FOUND),
            r => r,
        }
    }

    /// `fonts.make_font()`.
    pub fn make_font(&mut self, font_name: &str, cap_height: f64, width_factor: f64) -> Result<Font, E> {
        let mono = || MonospaceFont::new(cap_height, width_factor, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR);
        if font_name == MONOSPACE {
            return Ok(Font::Mono(mono()));
        }
        let ext = path_suffix(font_name).to_lowercase();
        let mut font_name = font_name.to_string();
        if SUPPORTED_TTF_TYPES.contains(&ext.as_str()) {
            return self.true_type(&font_name, cap_height, width_factor, mono());
        }
        match ext.as_str() {
            ".shx" | ".shp" => match self.get_shapefile_glyph_cache(&font_name) {
                Ok(c) => {
                    let c: Rc<RefCell<dyn Glyphs>> = c;
                    return Ok(Font::Cached(CachedFont::new("ShapeFileFont", &font_name, c, cap_height, width_factor)));
                }
                Err(FONT_NOT_FOUND) => {}
                Err(UNSUPPORTED_FONT) => font_name = self.fallback_font_name(),
                Err(e) => return Err(e),
            },
            ".lff" => match self.get_lff_glyph_cache(&font_name) {
                Ok(c) => {
                    let c: Rc<RefCell<dyn Glyphs>> = c;
                    return Ok(Font::Cached(CachedFont::new("LibreCadFont", &font_name, c, cap_height, width_factor)));
                }
                Err(FONT_NOT_FOUND) => {}
                Err(e) => return Err(e),
            },
            "" => {
                if let Some(face) = self.find_best_match(&font_name, ".shx", 400, 5, None) {
                    return self.make_font(&face.filename, cap_height, width_factor);
                }
            }
            _ => font_name = self.fallback_font_name(),
        }
        self.true_type(&font_name, cap_height, width_factor, mono())
    }
}

pub struct StyleData {
    pub name: String,
    pub family: String,
    pub italic: bool,
    pub bold: bool,
    pub font: String,
}

/// `fonts.get_entity_font_face()`: `styles` is the style table of the resolved document
/// (`None` without document), `style_name` the entity style ("" if unsupported).
pub fn get_entity_font_face(fm: &mut FontManager, styles: Option<&[StyleData]>, style_name: &str) -> Result<FontFace, E> {
    let styles = match styles {
        Some(s) => s,
        None => return Ok(FontFace::default()),
    };
    if style_name.is_empty() {
        return Ok(FontFace::default());
    }
    let key = style_name.to_lowercase();
    let style = styles.iter().find(|s| s.name.to_lowercase() == key).ok_or("DXFTableEntryError")?;
    if !style.family.is_empty() {
        return Ok(FontFace {
            filename: String::new(),
            family: style.family.clone(),
            style: if style.italic { "Italic" } else { "Regular" }.into(),
            weight: if style.bold { 700 } else { 400 },
            width: 5,
        });
    }
    if style.font.is_empty() {
        return Ok(FontFace::default());
    }
    fm.fonts_get_font_face(&style.font, true)
}
