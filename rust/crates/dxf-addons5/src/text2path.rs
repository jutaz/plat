//! Port of the string based part of `ezdxf.addons.text2path`.
//!
//! Fonts are resolved by file name: `.lff`, `.shp`, `.shx`, TrueType
//! (`.ttf`, `.ttc`, `.otf`, loaded like `fonts.sideload_ttf()`, first face)
//! or the special name `*monospace`.

use dxf_fonts::fonts::{sideload_ttf, CachedFont, Measurements, MonospaceFont, DESCENDER_FACTOR, X_HEIGHT_FACTOR};
use dxf_fonts::lff;
use dxf_fonts::shapefile::{self, FontMeasurements};
use dxf_math::bbox::BBox;
use dxf_math::{Matrix44, Vec3};
use dxf_path::tools::bbox;
use dxf_path::Path;
use dxf_shapes::npshapes::Path2d;

thread_local! {
    static FONTS: std::cell::RefCell<std::collections::HashMap<String, Font>> = Default::default();
}

pub type E = &'static str;

pub const MONOSPACE: &str = "*monospace";

pub enum Font {
    Mono(MonospaceFont),
    Lff(lff::GlyphCache, Measurements),
    Shape(shapefile::GlyphCache, Measurements),
    Ttf(CachedFont),
}

fn convert(m: FontMeasurements) -> Measurements {
    Measurements { baseline: m.baseline, cap_height: m.cap_height, x_height: m.x_height, descender_height: m.descender_height }
}

/// `fonts.make_font(name, cap_height=1.0)`.
pub fn get_font(name: &str) -> Result<Font, E> {
    if name == MONOSPACE {
        return Ok(Font::Mono(MonospaceFont::new(1.0, 1.0, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR)));
    }
    let lower = name.to_lowercase();
    if lower.ends_with(".ttf") || lower.ends_with(".ttc") || lower.ends_with(".otf") {
        let data = std::fs::read(name).map_err(|_| "FileNotFoundError")?;
        return Ok(Font::Ttf(sideload_ttf(data, 1.0, 1.0)?));
    }
    if lower.ends_with(".lff") {
        let text = std::fs::read_to_string(name).map_err(|_| "FileNotFoundError")?;
        let cache = lff::GlyphCache::new(lff::loads(&text)?)?;
        let fm = convert(cache.measurements()).scale(cache.get_scaling_factor(1.0));
        return Ok(Font::Lff(cache, fm));
    }
    let cache = shapefile::GlyphCache::new(shapefile::readfile(name)?)?;
    let fm = convert(cache.font_measurements.expect("initialised")).scale(cache.get_scaling_factor(1.0));
    Ok(Font::Shape(cache, fm))
}

impl Font {
    fn measurements(&self) -> Measurements {
        match self {
            Font::Mono(f) => f.measurements,
            Font::Lff(_, m) | Font::Shape(_, m) => *m,
            Font::Ttf(f) => f.measurements,
        }
    }

    fn text_path_ex(&mut self, s: &str, cap_height: f64) -> Result<Path2d, E> {
        match self {
            Font::Mono(f) => Ok(f.text_path_ex(s, cap_height, 1.0)),
            Font::Lff(c, _) => c.get_text_path(s, cap_height, 1.0),
            Font::Shape(c, _) => c.get_text_path(s, cap_height, 1.0),
            Font::Ttf(f) => f.text_path_ex(s, cap_height, 1.0),
        }
    }
}

pub fn to_path(p: &Path2d) -> Path {
    let v: Vec<Vec3> = p.v.iter().map(|&(x, y)| Vec3::from_xyz(x, y, 0.0)).collect();
    let c: Vec<u8> = p.c.iter().map(|&c| c as u8).collect();
    Path::from_vertices_and_commands(v, c)
}

/// `(halign, valign)` of `MAP_TEXT_ENUM_TO_ALIGN_FLAGS` by enum member name.
pub fn align_flags(name: &str) -> Result<(i64, i64), E> {
    Ok(match name {
        "LEFT" => (0, 0),
        "CENTER" => (1, 0),
        "RIGHT" => (2, 0),
        "ALIGNED" => (3, 0),
        "MIDDLE" => (4, 0),
        "FIT" => (5, 0),
        "BOTTOM_LEFT" => (0, 1),
        "BOTTOM_CENTER" => (1, 1),
        "BOTTOM_RIGHT" => (2, 1),
        "MIDDLE_LEFT" => (0, 2),
        "MIDDLE_CENTER" => (1, 2),
        "MIDDLE_RIGHT" => (2, 2),
        "TOP_LEFT" => (0, 3),
        "TOP_CENTER" => (1, 3),
        "TOP_RIGHT" => (2, 3),
        _ => return Err("KeyError"),
    })
}

pub fn basic_alignment_transformation(fm: &Measurements, bb: &BBox, halign: i64, valign: i64) -> Result<Matrix44, E> {
    let shift_x = if halign == 0 {
        0.0
    } else if halign == 2 {
        -bb.max[0]
    } else if halign == 1 || halign > 2 {
        -bb.center()[0]
    } else {
        return Err("ValueError");
    };
    let cap_height = fm.cap_height;
    let mut shift_y = match valign {
        0 => 0.0,
        3 => -cap_height,
        2 => -cap_height / 2.0,
        1 => fm.descender_height,
        _ => return Err("ValueError"),
    };
    if halign == 4 {
        shift_y = -cap_height + fm.total_height() / 2.0;
    }
    Ok(Matrix44::translate(shift_x, shift_y, 0.0))
}

pub fn alignment_transformation(fm: &Measurements, bb: &BBox, align: &str, length: f64) -> Result<Matrix44, E> {
    let (halign, valign) = align_flags(align)?;
    let mut matrix = basic_alignment_transformation(fm, bb, halign, valign)?;
    let mut stretch_x = 1.0;
    let mut stretch_y = 1.0;
    if align == "ALIGNED" || align == "FIT" {
        let w = bb.size()[0];
        if w == 0.0 {
            return Err("ZeroDivisionError");
        }
        stretch_x = length / w;
        if align == "ALIGNED" {
            stretch_y = stretch_x;
        }
    }
    if stretch_x != 1.0 {
        matrix = matrix.mul(Matrix44::scale(stretch_x, Some(stretch_y), Some(1.0)));
    }
    Ok(matrix)
}

pub fn make_path_from_str(
    s: &str,
    font: &str,
    size: f64,
    align: &str,
    length: f64,
    m: Option<&Matrix44>,
) -> Result<Path, E> {
    if s.is_empty() {
        return Ok(Path::default());
    }
    let (p, fm) = FONTS.with(|cache| -> Result<(Path, Measurements), E> {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(font) {
            cache.insert(font.to_string(), get_font(font)?);
        }
        let f = cache.get_mut(font).expect("inserted");
        Ok((to_path(&f.text_path_ex(s, size)?), f.measurements()))
    })?;
    let bb = bbox(std::slice::from_ref(&p), true)?;
    let fm = fm.scale_from_baseline(size)?;
    let mut matrix = alignment_transformation(&fm, &bb, align, length)?;
    if let Some(m) = m {
        matrix = matrix.mul(*m);
    }
    p.transform(&matrix).map_err(|e| e.to_string())
}

pub fn make_paths_from_str(
    s: &str,
    font: &str,
    size: f64,
    align: &str,
    length: f64,
    m: Option<&Matrix44>,
) -> Result<Vec<Path>, E> {
    if s.is_empty() {
        return Ok(vec![]);
    }
    Ok(make_path_from_str(s, font, size, align, length, m)?.sub_paths())
}

/// `make_hatches_from_str` as HATCH dumps; `[]` for stroke fonts. A
/// transformation `m` is not supported (the oracle transforms the HATCH
/// entities as a unit, which has no dump counterpart here).
pub fn make_hatches_from_str(
    s: &str,
    font: &str,
    size: f64,
    align: &str,
    length: f64,
    m: Option<&Matrix44>,
) -> Result<Vec<serde_json::Value>, E> {
    let outline = FONTS.with(|cache| -> Result<bool, E> {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(font) {
            cache.insert(font.to_string(), get_font(font)?);
        }
        Ok(matches!(cache.get(font), Some(Font::Ttf(_))))
    })?;
    if !outline {
        return Ok(vec![]);
    }
    let paths = make_paths_from_str(s, font, size, align, length, None)?;
    if m.is_some() {
        return Err("NotImplementedError");
    }
    use dxf_path::entity_convert::{self, G1_TOL, MAX_DISTANCE, MIN_SEGMENTS};
    let mut dumps = entity_convert::to_hatches(&paths, true, MAX_DISTANCE, MIN_SEGMENTS, G1_TOL, Vec3::from_xyz(0.0, 0.0, 1.0))?;
    for d in dumps.iter_mut() {
        let attribs = d["attribs"].as_object_mut().expect("attribs");
        attribs.entry("layer").or_insert(serde_json::json!("0"));
    }
    Ok(dumps)
}
