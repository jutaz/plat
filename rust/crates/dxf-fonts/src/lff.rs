//! Port of `ezdxf.fonts.lff` (LibreCAD font format parser and GlyphCache).

use crate::shapefile::{
    bbox2, ellipse_curves, empty_box_path, geo, py_int, py_mod, py_sum, to_glyph_path, FontMeasurements, OrderedMap, E,
};
use dxf_math::bulge::bulge_to_arc;
use dxf_math::ellipse::EllipseGeom;
use dxf_math::{Matrix44, Vec3};
use dxf_path::tools::{add_bezier4p, reverse_bezier_curves};
use dxf_path::Path;
use dxf_shapes::npshapes::Path2d;
use std::collections::HashMap;
use std::f64::consts::TAU;

const INDEX: E = "IndexError";
const VALUE: E = "ValueError";
const ATTRIBUTE: E = "AttributeError";
const BULGE_TOL: f64 = 1e-6;
const IS_CLOSE_TOL: f64 = 1e-10;

pub type Polyline = Vec<Vec<f64>>;

#[derive(Debug, Clone)]
pub struct Glyph {
    pub code: i64,
    pub polylines: Vec<Polyline>,
}

impl Glyph {
    pub fn extend(&self, glyph: &Glyph) -> Glyph {
        let mut polylines = self.polylines.clone();
        polylines.extend(glyph.polylines.iter().cloned());
        Glyph { code: glyph.code, polylines }
    }

    pub fn to_path(&self) -> Result<Path2d, E> {
        let mut final_path = Path::default();
        for polyline in &self.polylines {
            let mut p = Path::default();
            add_2d_polyline(&mut p, &convert_bulge_values(polyline))?;
            final_path.extend_multi_path(&p);
        }
        Ok(to_glyph_path(&final_path))
    }
}

fn convert_bulge_values(polyline: &Polyline) -> Vec<(f64, f64, f64)> {
    let last = polyline.len().wrapping_sub(1);
    polyline
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let bulge = if i < last { polyline[i + 1].get(2).copied().unwrap_or(0.0) } else { 0.0 };
            (v[0], v[1], bulge)
        })
        .collect()
}

fn bulge_to(path: &mut Path, p1: Vec3, p2: Vec3, bulge: f64) -> Result<(), E> {
    if p1.isclose(p2, IS_CLOSE_TOL, 0.0) {
        return Ok(());
    }
    let (center, sa, ea, radius) = bulge_to_arc((p1.x, p1.y), (p2.x, p2.y), bulge).map_err(|_| "ZeroDivisionError")?;
    let start = py_mod(sa, TAU);
    let mut end = py_mod(ea, TAU);
    if start > end {
        end += TAU;
    }
    // np.linspace(start, end, 2) == [start, end]; the degree round trip is part of the oracle
    let arc = EllipseGeom::from_arc(
        Vec3::from_xyz(center.0, center.1, 0.0),
        radius,
        Vec3::from_xyz(0.0, 0.0, 1.0),
        start.to_degrees(),
        end.to_degrees(),
        true,
    )
    .map_err(geo)?;
    let mut curves = ellipse_curves(&arc)?;
    let cp0 = *curves.first().ok_or(INDEX)?.first().ok_or(INDEX)?;
    if cp0.isclose(p2, IS_CLOSE_TOL, 0.0) {
        curves = reverse_bezier_curves(&curves);
    }
    add_bezier4p(path, &curves);
    Ok(())
}

/// `path.add_2d_polyline(p, points, close=False, elevation=0, ocs=OCS())` on an empty path.
fn add_2d_polyline(path: &mut Path, points: &[(f64, f64, f64)]) -> Result<(), E> {
    let mut prev: Option<Vec3> = None;
    let mut prev_bulge = 0.0;
    for &(x, y, b) in points {
        let bulge = if b.abs() < BULGE_TOL { 0.0 } else { b };
        let point = Vec3::from_xyz(x, y, 0.0);
        let Some(p) = prev else {
            path.set_start(point)?;
            prev = Some(point);
            prev_bulge = bulge;
            continue;
        };
        if prev_bulge != 0.0 {
            bulge_to(path, p, point, prev_bulge)?;
        } else {
            path.line_to(point);
        }
        prev = Some(point);
        prev_bulge = bulge;
    }
    Ok(())
}

pub struct LcFont {
    pub name: String,
    pub letter_spacing: f64,
    pub word_spacing: f64,
    pub glyphs: OrderedMap<i64, Glyph>,
}

impl LcFont {
    pub fn add(&mut self, glyph: Glyph, parent_code: i64) {
        let glyph = if parent_code != 0 {
            let Some(parent) = self.glyphs.get(&parent_code) else {
                return;
            };
            parent.extend(&glyph)
        } else {
            glyph
        };
        self.glyphs.insert(glyph.code, glyph);
    }

    pub fn get(&self, code: i64) -> Option<&Glyph> {
        self.glyphs.get(&code)
    }
}

/// Zero code points of the Unicode 15.0 decimal digit blocks (Python 3.12 `int()`/`float()` accept them).
const DIGIT_ZEROS: [u32; 68] = [0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66, 0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90, 0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0, 0xff10, 0x104a0, 0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0, 0x11650, 0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50, 0x11da0, 0x11f50, 0x16a60, 0x16ac0, 0x16b50, 0x1d7ce, 0x1d7d8, 0x1d7e2, 0x1d7ec, 0x1d7f6, 0x1e140, 0x1e2f0, 0x1e4f0, 0x1e950, 0x1fbf0];

/// Python's `_PyUnicode_TransformDecimalAndSpaceToASCII`.
fn to_ascii_numeric(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii() {
                return if is_py_space(c) { ' ' } else { c };
            }
            if is_py_space(c) {
                return ' ';
            }
            let cp = c as u32;
            DIGIT_ZEROS
                .iter()
                .find(|&&z| cp >= z && cp < z + 10)
                .map_or(c, |&z| char::from(b'0' + (cp - z) as u8))
        })
        .collect()
}

/// Python `int(str, base)`.
pub fn py_int_str(s: &str, base: u32) -> Result<i64, E> {
    py_int(to_ascii_numeric(s).as_bytes(), base)
}

fn is_py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn py_strip(s: &str) -> &str {
    s.trim_matches(is_py_space)
}

/// Python `float(str)`; `None` for ValueError.
pub fn py_float(s: &str) -> Option<f64> {
    let norm = to_ascii_numeric(s);
    let t = py_strip(&norm);
    if t.is_empty() {
        return None;
    }
    let chars: Vec<char> = t.chars().collect();
    let mut clean = String::with_capacity(t.len());
    for (i, &c) in chars.iter().enumerate() {
        if c != '_' {
            clean.push(c);
            continue;
        }
        let digit = |j: Option<usize>| j.and_then(|j| chars.get(j)).map_or(false, |c| c.is_ascii_digit());
        if !(digit(i.checked_sub(1)) && digit(Some(i + 1))) {
            return None;
        }
    }
    clean.parse::<f64>().ok()
}

/// JSON bridge: non-finite floats cannot be encoded, they cross as strings.
pub fn fl(x: f64) -> serde_json::Value {
    if x.is_nan() {
        serde_json::json!("nan")
    } else if x.is_infinite() {
        serde_json::json!(if x > 0.0 { "inf" } else { "-inf" })
    } else {
        serde_json::json!(x)
    }
}

pub fn parse_properties(lines: &[&str]) -> (String, f64, f64) {
    let (mut name_out, mut letter, mut word) = (String::new(), 0.0, 0.0);
    for line in lines {
        let line = py_strip(line);
        if !line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() != 2 {
            continue;
        }
        let name: String = parts[0].chars().skip(1).collect();
        let value = parts[1];
        match py_strip(&name) {
            "Name" => name_out = py_strip(value).to_string(),
            "LetterSpacing" => {
                if let Some(v) = py_float(value) {
                    letter = v;
                }
            }
            "WordSpacing" => {
                if let Some(v) = py_float(value) {
                    word = v;
                }
            }
            _ => {}
        }
    }
    (name_out, letter, word)
}

pub fn scan_int_ex(s: &str) -> i64 {
    if s.is_empty() {
        return 0;
    }
    let chars: Vec<char> = s.chars().collect();
    let end = chars.iter().position(|&c| c == ']').unwrap_or(chars.len());
    let digits: String = chars[1.min(end)..end].iter().flat_map(|c| c.to_lowercase()).filter(|c| c.is_ascii_hexdigit()).collect();
    py_int(digits.as_bytes(), 16).unwrap_or(0)
}

fn to_floats(values: &[&str]) -> Vec<f64> {
    values
        .iter()
        .map(|v| {
            let v = v.strip_prefix('A').unwrap_or(v);
            py_float(v).unwrap_or(0.0)
        })
        .collect()
}

fn parse_polylines(lines: &[String]) -> Vec<Polyline> {
    lines
        .iter()
        .map(|line| {
            let mut polyline: Polyline = vec![];
            for vertex in line.split(';') {
                let mut values = to_floats(&vertex.split(',').collect::<Vec<_>>());
                if values.len() > 1 {
                    values.truncate(3);
                    polyline.push(values);
                }
            }
            polyline
        })
        .collect()
}

fn scan_glyphs(lines: &[String]) -> Vec<Vec<String>> {
    let mut out = vec![];
    let mut glyph: Vec<String> = vec![];
    for line in lines {
        if line.starts_with('[') {
            if !glyph.is_empty() {
                out.push(std::mem::take(&mut glyph));
            }
            glyph.clear();
        }
        if !line.is_empty() {
            glyph.push(line.clone());
        }
    }
    if !glyph.is_empty() {
        out.push(glyph);
    }
    out
}

fn parse_hex(s: &str) -> Option<i64> {
    py_int_str(s, 16).ok()
}

fn parse_glyphs(lines: &[&str]) -> Result<Vec<(Glyph, i64)>, E> {
    let clean: Vec<String> =
        lines.iter().map(|l| py_strip(l)).filter(|l| !l.starts_with('#')).map(str::to_string).collect();
    let mut out = vec![];
    for mut glyph in scan_glyphs(&clean) {
        let line = glyph.remove(0);
        if !line.starts_with('[') {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let code = match chars.iter().position(|&c| c == ']') {
            Some(end) => parse_hex(&chars[1..end].iter().collect::<String>()),
            None => None,
        }
        .unwrap_or_else(|| scan_int_ex(&line));
        if code == 0 {
            continue;
        }
        let first = glyph.first().ok_or(INDEX)?.clone();
        let mut parent_code = 0;
        if first.starts_with('C') {
            glyph.remove(0);
            match parse_hex(&first[1..]) {
                Some(p) => parent_code = p,
                None => continue,
            }
        }
        out.push((Glyph { code, polylines: parse_polylines(&glyph) }, parent_code));
    }
    Ok(out)
}

pub fn loads(s: &str) -> Result<LcFont, E> {
    let lines: Vec<&str> = s.split('\n').collect();
    let (name, letter_spacing, word_spacing) = parse_properties(&lines);
    let mut font = LcFont { name, letter_spacing, word_spacing, glyphs: OrderedMap::default() };
    for (glyph, parent) in parse_glyphs(&lines)? {
        font.add(glyph, parent);
    }
    Ok(font)
}

pub struct GlyphCache {
    pub font: LcFont,
    glyph_cache: HashMap<i64, Path2d>,
    advance_width_cache: HashMap<i64, f64>,
    pub space_width: f64,
    pub empty_box: Option<Path2d>,
    pub font_measurements: Option<FontMeasurements>,
}

impl GlyphCache {
    pub fn new(font: LcFont) -> Result<GlyphCache, E> {
        let space_width = font.word_spacing;
        let mut c = GlyphCache {
            font,
            glyph_cache: HashMap::new(),
            advance_width_cache: HashMap::new(),
            space_width,
            empty_box: None,
            font_measurements: None,
        };
        c.empty_box = Some(c.get_empty_box()?);
        c.font_measurements = Some(c.get_font_measurements()?);
        Ok(c)
    }

    pub fn measurements(&self) -> FontMeasurements {
        self.font_measurements.expect("initialised")
    }

    pub fn get_scaling_factor(&self, cap_height: f64) -> f64 {
        let h = self.measurements().cap_height;
        if h == 0.0 {
            return 1.0;
        }
        cap_height / h
    }

    fn get_empty_box(&mut self) -> Result<Path2d, E> {
        let a = self.get_shape(65)?;
        let (lo, hi) = bbox2(&a.v);
        let start = a.start().map_err(|e| e.name())?;
        let end = a.end().map_err(|e| e.name())?;
        Ok(empty_box_path(start, end, hi.0 - lo.0, hi.1 - lo.1))
    }

    fn render_shape(&self, n: i64) -> Result<Path2d, E> {
        match self.font.get(n) {
            Some(g) => g.to_path(),
            // the oracle reads `self.empty_box` before it exists while the box itself is built
            None if n > 32 => self.empty_box.clone().ok_or(ATTRIBUTE),
            None => Err(VALUE),
        }
    }

    pub fn get_shape(&mut self, n: i64) -> Result<Path2d, E> {
        if n <= 32 {
            return Err(VALUE);
        }
        if let Some(g) = self.glyph_cache.get(&n) {
            return Ok(g.clone());
        }
        let glyph = self.render_shape(n)?;
        self.glyph_cache.insert(n, glyph.clone());
        let mut advance = 0.0;
        if glyph.len() > 0 {
            let (_, hi) = glyph.extents().map_err(|e| e.name())?;
            advance = hi.0 + self.font.letter_spacing;
        }
        self.advance_width_cache.insert(n, advance);
        Ok(glyph)
    }

    pub fn get_advance_width(&mut self, n: i64) -> Result<f64, E> {
        if n < 32 {
            return Ok(0.0);
        }
        if n == 32 {
            return Ok(self.space_width);
        }
        if let Some(&w) = self.advance_width_cache.get(&n) {
            return Ok(w);
        }
        self.get_shape(n)?;
        Ok(self.advance_width_cache[&n])
    }

    fn get_font_measurements(&mut self) -> Result<FontMeasurements, E> {
        let (lo, hi) = bbox2(&self.get_shape('x' as i64)?.v);
        let baseline = lo.1;
        let x_height = hi.1 - baseline;
        let (_, hi) = bbox2(&self.get_shape('A' as i64)?.v);
        let cap_height = hi.1 - baseline;
        let (lo, _) = bbox2(&self.get_shape('p' as i64)?.v);
        Ok(FontMeasurements { baseline, cap_height, x_height, descender_height: baseline - lo.1 })
    }

    pub fn get_text_length(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<f64, E> {
        let scaling = self.get_scaling_factor(cap_height) * width_factor;
        let mut advances = vec![];
        for c in text.chars() {
            advances.push(self.get_advance_width(c as i64)?);
        }
        Ok(py_sum(&advances) * scaling)
    }

    pub fn get_text_glyph_paths(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<Vec<Path2d>, E> {
        let sy = self.get_scaling_factor(cap_height);
        let sx = sy * width_factor;
        let mut m = Matrix44::scale(sx, Some(sy), Some(1.0)).as_array();
        let mut current_location = 0.0;
        let mut out = vec![];
        for c in text.chars() {
            let n = c as i64;
            if n > 32 {
                let mut glyph = self.get_shape(n)?;
                m[12] = current_location;
                glyph.transform_inplace(&m).map_err(|e| e.name())?;
                out.push(glyph);
            }
            current_location += self.get_advance_width(n)? * sx;
        }
        Ok(out)
    }

    pub fn get_text_path(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<Path2d, E> {
        let paths = self.get_text_glyph_paths(text, cap_height, width_factor)?;
        if paths.is_empty() {
            return Ok(Path2d::empty());
        }
        Path2d::concatenate(&paths).map_err(|e| e.name())
    }
}
