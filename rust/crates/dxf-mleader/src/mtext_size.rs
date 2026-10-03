//! `ezdxf.tools.text_size.mtext_size` driven by the layout engine of
//! `AbstractMTextRenderer.layout_engine` (`MTextSizeDetector`), for MTEXT
//! made by `make_mtext` (single column definition, no linked columns).
//!
//! Font measurement uses the style font of the MTEXT for every word of the layout (inline
//! `\f` font changes are not resolved, matching an oracle where all names resolve to one
//! file): `*monospace` is `MonospaceFont`, any other name resolves through a `FontSource`
//! (`FontManager::make_font`) over the registered font files. Without registered font files
//! there is no system font scan to fall back on and measuring a non-monospace font is
//! `Unsupported`.

use crate::builder::Res;
use dxf_codec::pynum::py_float_parse;
use dxf_fonts::fonts::{
    valid_text_height, Font, FontFace, FontManager, MonospaceFont, DESCENDER_FACTOR, MONOSPACE, X_HEIGHT_FACTOR,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use dxf_textlayout::api::GlueKind;
use dxf_textlayout::estimate::{estimate_mtext_content_extents, estimate_mtext_content_extents_cached};
use dxf_textlayout::{
    Id, World, STACK_LINE, STACK_OVER, STACK_SLANTED, STROKE_CONTINUE, TAB_CENTER, TAB_LEFT, TAB_RIGHT,
};
use dxf_tools::mtext::{
    MTextContext, Num, Parser, TabStop, TokData, T_NBSP, T_NEW_COLUMN, T_NEW_PARAGRAPH, T_SPACE, T_STACK,
    T_TABULATOR, T_WORD,
};

pub struct SizeSpec {
    pub content: String,
    pub char_height: f64,
    pub style_width: f64,
    pub style_oblique: f64,
    pub attachment_point: i64,
    pub width: f64,
    pub line_spacing: f64,
    /// Cap height / width factor fallbacks of `Textstyle.make_font` for the width estimate.
    pub style_height: f64,
}

pub struct MTextSize {
    pub total_width: f64,
    pub total_height: f64,
}

/// `fonts.make_font(name, cap_height, width_factor)` over registered font files, cached per
/// `(cap_height, width_factor)` like `AbstractMTextRenderer._font_cache`.
pub struct FontSource {
    name: String,
    manager: RefCell<Option<FontManager>>,
    cache: RefCell<HashMap<(u64, u64), Rc<Font>>>,
}

impl FontSource {
    /// `name` is the style font file name, `files` are `(font file path)` entries registered
    /// by their file name.
    pub fn new(name: &str, files: &[String]) -> FontSource {
        let manager = if name == MONOSPACE || files.is_empty() {
            None
        } else {
            let mut fm = FontManager::new();
            for path in files {
                let face = FontFace { filename: dxf_fonts::fonts::path_name(path).to_string(), ..FontFace::default() };
                fm.add_font_entry(path, face);
            }
            Some(fm)
        };
        FontSource { name: name.to_string(), manager: RefCell::new(manager), cache: RefCell::new(HashMap::new()) }
    }

    pub fn get(&self, cap_height: f64, width_factor: f64) -> Res<Rc<Font>> {
        let key = (cap_height.to_bits(), width_factor.to_bits());
        if let Some(f) = self.cache.borrow().get(&key) {
            return Ok(f.clone());
        }
        let font = if self.name == MONOSPACE {
            Font::Mono(MonospaceFont::new(cap_height, width_factor, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR))
        } else {
            let mut guard = self.manager.borrow_mut();
            let fm = guard.as_mut().ok_or("Unsupported")?;
            fm.make_font(&self.name, cap_height, width_factor).map_err(str::to_string)?
        };
        let font = Rc::new(font);
        self.cache.borrow_mut().insert(key, font.clone());
        Ok(font)
    }

    pub fn text_width(&self, cap_height: f64, width_factor: f64, text: &str) -> Res<f64> {
        match &*self.get(cap_height, width_factor)? {
            Font::Mono(m) => Ok(m.text_width(text)),
            Font::Cached(c) | Font::TrueType(c) => c.text_width(text).map_err(str::to_string),
        }
    }

    pub fn space_width(&self, cap_height: f64, width_factor: f64) -> Res<f64> {
        match &*self.get(cap_height, width_factor)? {
            Font::Mono(m) => Ok(m.space_width()),
            Font::Cached(c) | Font::TrueType(c) => Ok(c.space_width()),
        }
    }

    /// `estimate_mtext_content_extents` with this style font.
    pub fn estimate(&self, content: &str, cap_height: f64, width_factor: f64, column_width: f64, spacing: f64) -> Res<(f64, f64)> {
        match &*self.get(cap_height, width_factor)? {
            Font::Mono(m) => Ok(estimate_mtext_content_extents(content, m, column_width, spacing)),
            Font::Cached(c) | Font::TrueType(c) => {
                estimate_mtext_content_extents_cached(content, c, column_width, spacing).map_err(str::to_string)
            }
        }
    }
}

fn num_f64(n: Num) -> f64 {
    match n {
        Num::Int(i) => i as f64,
        Num::Float(f) => f,
    }
}

fn stroke_of(ctx: &MTextContext) -> i64 {
    let mut stroke = 0;
    if ctx.underline() {
        stroke += 1;
    }
    if ctx.strike_through() {
        stroke += 2;
    }
    if ctx.overline() {
        stroke += 4;
    }
    if ctx.continue_stroke {
        stroke += STROKE_CONTINUE;
    }
    stroke
}

fn default_tab_stops(cap_height: f64, width: f64) -> Vec<(f64, i64)> {
    let mut stops = Vec::new();
    let step = 4.0 * valid_text_height(cap_height);
    let mut pos = step;
    while pos < width {
        stops.push((pos, TAB_LEFT));
        pos += step;
    }
    stops
}

fn make_tab_stops(cap_height: f64, width: f64, tabs: &[TabStop], default_stops: &[(f64, i64)]) -> Res<Vec<(f64, i64)>> {
    let cap_height = valid_text_height(cap_height);
    let mut stops: Vec<(f64, i64)> = Vec::new();
    for stop in tabs {
        let (kind, value) = match stop {
            TabStop::Str(s) => {
                let kind = if s.starts_with('c') { TAB_CENTER } else { TAB_RIGHT };
                let rest: String = s.chars().skip(1).collect();
                (kind, py_float_parse(&rest).ok_or_else(|| "ValueError".to_string())?)
            }
            TabStop::Int(i) => (TAB_LEFT, *i as f64),
            TabStop::Float(f) => (TAB_LEFT, *f),
        };
        let pos = value * cap_height;
        if pos < width {
            stops.push((pos, kind));
        }
    }
    let last = stops.last().map(|s| s.0).unwrap_or(0.0);
    stops.extend(default_stops.iter().filter(|s| s.0 > last).copied());
    Ok(stops)
}

fn make_paragraph(
    w: &mut World,
    cells: &[Id],
    ctx: &MTextContext,
    cap_height: f64,
    line_spacing: f64,
    width: f64,
    default_stops: &[(f64, i64)],
) -> Res<Id> {
    let cap_height = valid_text_height(cap_height);
    if cells.is_empty() {
        return Ok(w.new_empty_paragraph(ctx.cap_height, line_spacing));
    }
    let p = &ctx.paragraph;
    let align = match p.align {
        2 => 2,
        3 => 3,
        4 | 5 => 4,
        _ => 1,
    };
    let left = num_f64(p.left) * cap_height;
    let right = num_f64(p.right) * cap_height;
    let first = left + num_f64(p.indent) * cap_height;
    let tabs = if p.tabs.is_empty() {
        default_stops.to_vec()
    } else {
        make_tab_stops(cap_height, width, &p.tabs, default_stops)?
    };
    let para = w.new_paragraph_cell(align, [first, left, right], line_spacing, tabs);
    w.append_content(para, cells)?;
    Ok(para)
}

fn word(w: &mut World, src: &FontSource, text: &str, ctx: &MTextContext) -> Res<Id> {
    let width = src.text_width(ctx.cap_height, ctx.width_factor, text)?;
    Ok(w.new_text(width, ctx.cap_height, ctx.align, stroke_of(ctx), None))
}

fn fraction(w: &mut World, src: &FontSource, data: &(String, String, String), ctx: &MTextContext) -> Res<Id> {
    let (upr, lwr, kind) = data;
    if kind.is_empty() {
        return word(w, src, upr, ctx);
    }
    let top = word(w, src, upr, ctx)?;
    let bottom = word(w, src, lwr, ctx)?;
    let stacking = match kind.as_str() {
        "^" => STACK_OVER,
        "#" => STACK_SLANTED,
        _ => STACK_LINE,
    };
    w.new_fraction_cell(top, bottom, stacking, 0, None)
}

fn make_context(spec: &SizeSpec) -> MTextContext {
    let mut ctx = MTextContext::new();
    ctx.paragraph.align = match spec.attachment_point {
        2 | 5 | 8 => 3,
        3 | 6 | 9 => 2,
        _ => 1,
    };
    ctx.cap_height = valid_text_height(spec.char_height);
    ctx.width_factor = spec.style_width;
    ctx.oblique = spec.style_oblique;
    ctx
}

/// `defined_width(mtext)`: the DXF width or the estimated extents.
fn defined_width(spec: &SizeSpec, src: &FontSource) -> Res<f64> {
    if spec.width >= 1e-6 {
        return Ok(spec.width);
    }
    let mut cap = spec.char_height;
    if cap == 0.0 {
        cap = spec.style_height;
    }
    if cap == 0.0 {
        cap = 1.0;
    }
    Ok(src.estimate(&spec.content, cap, spec.style_width, spec.width, spec.line_spacing)?.0)
}

pub fn mtext_size(spec: &SizeSpec, src: &FontSource) -> Res<MTextSize> {
    let mut column_heights = vec![0.0];
    let (mut gutter_width, mut column_width) = (0.0, 0.0);
    if !spec.content.is_empty() {
        let mut w = World::default();
        let initial_cap_height = valid_text_height(spec.char_height);
        let width = defined_width(spec, src)?;
        let default_stops = default_tab_stops(initial_cap_height, width);
        let layout = w.new_layout(Some(width));
        w.layout_append_column(layout, None, None, 0.0, None)?;

        let mut ctx = make_context(spec);
        let (tokens, _) = Parser::with_context(&spec.content, ctx.clone(), false).parse().map_err(|e| e.name().to_string())?;
        let mut cells: Vec<Id> = Vec::new();
        let append = |w: &mut World, cells: &mut Vec<Id>, ctx: &MTextContext| -> Res<()> {
            let p = make_paragraph(w, cells, ctx, initial_cap_height, spec.line_spacing, width, &default_stops)?;
            w.layout_add_paragraphs(layout, &[p])?;
            cells.clear();
            Ok(())
        };
        for (kind, tctx, data) in tokens {
            ctx = tctx;
            let space_width = || src.space_width(ctx.cap_height, ctx.width_factor);
            match kind {
                T_NEW_PARAGRAPH => append(&mut w, &mut cells, &ctx)?,
                T_NEW_COLUMN => {
                    append(&mut w, &mut cells, &ctx)?;
                    w.layout_next_column(layout)?;
                }
                T_SPACE => cells.push(w.new_glue_cell(GlueKind::Space, space_width()?, None, None)),
                T_NBSP => cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, space_width()?, None, None)),
                T_TABULATOR => cells.push(w.new_glue_cell(GlueKind::Tabulator, space_width()?, None, None)),
                T_WORD => {
                    if cells.last().is_some_and(|c| w.is_content_cell(*c)) {
                        cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0)));
                    }
                    if let Some(TokData::Str(s)) = &data {
                        cells.push(word(&mut w, src, s, &ctx)?);
                    }
                }
                T_STACK => {
                    if cells.last().is_some_and(|c| w.is_content_cell(*c)) {
                        cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0)));
                    }
                    if let Some(TokData::Stack(a, b, c)) = &data {
                        let cell = fraction(&mut w, src, &(a.clone(), b.clone(), c.clone()), &ctx)?;
                        cells.push(cell);
                    }
                }
                _ => {}
            }
        }
        if !cells.is_empty() {
            append(&mut w, &mut cells, &ctx)?;
        }
        w.layout_place(layout, 0.0, 0.0, 1)?;

        let columns = w.layout_columns(layout)?;
        if let Some(first) = columns.first() {
            column_width = w.cell_total_width(*first)?;
            gutter_width = w.cell_gutter(*first);
            column_heights = columns.iter().map(|c| w.cell_total_height(*c)).collect::<Res<Vec<_>>>()?;
        }
    }
    let count = column_heights.len() as f64;
    let total_height = column_heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Ok(MTextSize { total_width: column_width * count + gutter_width * (count - 1.0), total_height })
}
