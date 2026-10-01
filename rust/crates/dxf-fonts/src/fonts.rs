//! Pure parts of `ezdxf.fonts.fonts`, `font_face`, `font_measurements`, `font_synonyms`
//! and `MonospaceFont`. TrueType measurement (fontTools) is not portable.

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

    pub fn text_path(&self, text: &str) -> Path2d {
        self.text_path_ex(text, self.measurements.cap_height, self.width_factor)
    }

    pub fn text_path_ex(&self, text: &str, cap_height: f64, width_factor: f64) -> Path2d {
        let w = self.text_width_ex(text, cap_height, width_factor);
        let mut p = Path::new(Vec3::from_xyz(0.0, 0.0, 0.0));
        p.line_to(Vec3::from_xyz(w, 0.0, 0.0));
        p.line_to(Vec3::from_xyz(w, cap_height, 0.0));
        p.line_to(Vec3::from_xyz(0.0, cap_height, 0.0));
        p.close();
        to_glyph_path(&p)
    }

    pub fn text_glyph_paths(&self, text: &str, cap_height: f64, width_factor: f64) -> Vec<Path2d> {
        vec![self.text_path_ex(text, cap_height, width_factor)]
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
