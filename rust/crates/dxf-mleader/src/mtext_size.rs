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

fn is_autocad_stroke_boundary(tokens: &[(i64, MTextContext, Option<TokData>)], index: usize) -> bool {
    if index == 0 || index + 1 >= tokens.len() {
        return false;
    }
    let (cur_kind, cur_ctx, _) = &tokens[index];
    let (_, prev_ctx, _) = &tokens[index - 1];
    let (_, next_ctx, _) = &tokens[index + 1];
    *cur_kind == T_SPACE && !cur_ctx.has_any_stroke() && prev_ctx.has_any_stroke() && next_ctx.has_any_stroke()
}

fn stack_bidi_placeholder(upr: &str, lwr: &str) -> char {
    let combined = format!("{}{}", upr, lwr);
    let mut has_al = false;
    let mut has_r = false;
    let mut has_an = false;
    let mut has_l = false;
    let mut has_en = false;
    for ch in combined.chars() {
        match dxf_textlayout::bidi::bidi_class(ch) {
            "AL" => has_al = true,
            "R" => has_r = true,
            "AN" => has_an = true,
            "L" => has_l = true,
            "EN" => has_en = true,
            _ => {}
        }
    }
    if has_al { '\u{0627}' }
    else if has_r { '\u{05D0}' }
    else if has_an { '\u{0660}' }
    else if has_l { 'A' }
    else if has_en { '0' }
    else { '\u{FFFC}' }
}

fn autocad_mtext_analysis_text(tokens: &[(i64, MTextContext, Option<TokData>)]) -> (String, Vec<(usize, usize)>) {
    let mut pieces: Vec<String> = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut offset: usize = 0;
    for (i, (kind, _, data)) in tokens.iter().enumerate() {
        let piece = match *kind {
            T_SPACE => if is_autocad_stroke_boundary(tokens, i) { "\u{200E}".to_string() } else { " ".to_string() },
            T_NBSP => "\u{00A0}".to_string(),
            T_TABULATOR => "\t".to_string(),
            T_WORD => match data {
                Some(TokData::Str(s)) => s.clone(),
                _ => String::new(),
            },
            T_STACK => match data {
                Some(TokData::Stack(upr, lwr, t)) => if t.is_empty() { upr.clone() } else { stack_bidi_placeholder(upr, lwr).to_string() },
                _ => String::new(),
            },
            _ => String::new(),
        };
        let len = piece.chars().count();
        spans.push((offset, offset + len));
        offset += len;
        pieces.push(piece);
    }
    let text = pieces.join("");
    let mapped: String = text.chars().map(|ch| if ch.is_ascii_digit() { 'A' } else { ch }).collect();
    (mapped, spans)
}

#[allow(clippy::too_many_arguments)]
fn build_paragraph(
    w: &mut World,
    src: &FontSource,
    tokens: &[(i64, MTextContext, Option<TokData>)],
    ctx: &MTextContext,
    cap_height: f64,
    line_spacing: f64,
    width: f64,
    default_stops: &[(f64, i64)],
) -> Res<Id> {
    if tokens.is_empty() {
        return make_paragraph(w, &[], ctx, cap_height, line_spacing, width, default_stops);
    }

    let mut has_rtl = false;
    for (kind, _, data) in tokens {
        match *kind {
            T_WORD => {
                if let Some(TokData::Str(s)) = data {
                    if dxf_textlayout::bidi::has_rtl(s) {
                        has_rtl = true;
                        break;
                    }
                }
            }
            T_STACK => {
                if let Some(TokData::Stack(upr, lwr, _)) = data {
                    if dxf_textlayout::bidi::has_rtl(upr) || dxf_textlayout::bidi::has_rtl(lwr) {
                        has_rtl = true;
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    if !has_rtl {
        let mut cells: Vec<Id> = Vec::new();
        for (kind, tctx, data) in tokens {
            let sw = || src.space_width(tctx.cap_height, tctx.width_factor);
            match *kind {
                T_SPACE => cells.push(w.new_glue_cell(GlueKind::Space, sw()?, None, None)),
                T_NBSP => cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, sw()?, None, None)),
                T_TABULATOR => cells.push(w.new_glue_cell(GlueKind::Tabulator, sw()?, None, None)),
                T_WORD => {
                    if cells.last().is_some_and(|c| w.is_content_cell(*c)) {
                        cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0)));
                    }
                    if let Some(TokData::Str(s)) = data {
                        dxf_textlayout::cjk::append_word_parts(w, &mut cells, s, None, |w, part| {
                            word(w, src, part, tctx)
                        })?;
                    }
                }
                T_STACK => {
                    if cells.last().is_some_and(|c| w.is_content_cell(*c)) {
                        cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0)));
                    }
                    if let Some(TokData::Stack(a, b, c)) = data {
                        let cell = fraction(w, src, &(a.clone(), b.clone(), c.clone()), tctx)?;
                        cells.push(cell);
                    }
                }
                _ => {}
            }
        }
        return make_paragraph(w, &cells, ctx, cap_height, line_spacing, width, default_stops);
    }

    let (analysis, spans) = autocad_mtext_analysis_text(tokens);
    let (base_level, levels) = dxf_textlayout::bidi::resolve_levels(&analysis, Some(0));
    let mut cells: Vec<Id> = Vec::new();
    let mut cell_levels: Vec<i32> = Vec::new();

    for (tok_idx, (kind, tctx, data)) in tokens.iter().enumerate() {
        let (start, end) = spans[tok_idx];
        match *kind {
            T_SPACE => {
                let id = w.new_glue_cell(GlueKind::Space, src.space_width(tctx.cap_height, tctx.width_factor)?, None, None);
                let lvl = levels.get(start).copied().unwrap_or(base_level);
                w.set_cell_bidi_level(id, lvl);
                cells.push(id);
                cell_levels.push(lvl);
            }
            T_NBSP => {
                let id = w.new_glue_cell(GlueKind::NonBreakingSpace, src.space_width(tctx.cap_height, tctx.width_factor)?, None, None);
                let lvl = levels.get(start).copied().unwrap_or(base_level);
                w.set_cell_bidi_level(id, lvl);
                cells.push(id);
                cell_levels.push(lvl);
            }
            T_TABULATOR => {
                let id = w.new_glue_cell(GlueKind::Tabulator, src.space_width(tctx.cap_height, tctx.width_factor)?, None, None);
                let lvl = levels.get(start).copied().unwrap_or(base_level);
                w.set_cell_bidi_level(id, lvl);
                cells.push(id);
                cell_levels.push(lvl);
            }
            T_WORD => {
                if let Some(TokData::Str(s)) = data {
                    dxf_textlayout::cjk::append_rtl_word_runs(
                        w,
                        &mut cells,
                        &mut cell_levels,
                        s,
                        start,
                        &levels,
                        base_level,
                        |w, part| word(w, src, part, tctx),
                    )?;
                }
            }
            T_STACK => {
                if let Some(TokData::Stack(upr, lwr, kind_s)) = data {
                    if kind_s.is_empty() {
                        dxf_textlayout::cjk::append_rtl_word_runs(
                            w,
                            &mut cells,
                            &mut cell_levels,
                            upr,
                            start,
                            &levels,
                            base_level,
                            |w, part| word(w, src, part, tctx),
                        )?;
                    } else {
                        let stack_level = if start < end { levels.get(start).copied().unwrap_or(base_level) } else { base_level };
                        if let Some(&last) = cells.last() {
                            if w.is_content_cell(last) {
                                let prev_level = cell_levels.last().copied().unwrap_or(0);
                                let glue = w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0));
                                let gl = prev_level.min(stack_level);
                                w.set_cell_bidi_level(glue, gl);
                                cells.push(glue);
                                cell_levels.push(gl);
                            }
                        }
                        let cleaned = (
                            dxf_textlayout::bidi::strip_bidi_controls(upr),
                            dxf_textlayout::bidi::strip_bidi_controls(lwr),
                            kind_s.clone(),
                        );
                        let frac_id = fraction(w, src, &cleaned, tctx)?;
                        w.set_cell_bidi_level(frac_id, stack_level);
                        cells.push(frac_id);
                        cell_levels.push(stack_level);
                    }
                }
            }
            _ => {}
        }
    }

    // A paragraph with only controls still needs the empty line height.
    if !cells.iter().any(|c| w.is_content_cell(*c)) {
        cells.clear();
    }
    make_paragraph(w, &cells, ctx, cap_height, line_spacing, width, default_stops)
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
        // Match Python AbstractMTextRenderer: bidi control handling runs only on
        // the RTL path (has_rtl gate). Non-RTL path keeps token text as-is.
        // Gate is per paragraph (paragraph token list), not whole content.
        let mut para_tokens: Vec<(i64, MTextContext, Option<TokData>)> = Vec::new();
        for (kind, tctx, data) in tokens {
            ctx = tctx.clone();
            match kind {
                T_NEW_PARAGRAPH => {
                    let p = build_paragraph(
                        &mut w,
                        src,
                        &para_tokens,
                        &ctx,
                        initial_cap_height,
                        spec.line_spacing,
                        width,
                        &default_stops,
                    )?;
                    w.layout_add_paragraphs(layout, &[p])?;
                    para_tokens.clear();
                }
                T_NEW_COLUMN => {
                    let p = build_paragraph(
                        &mut w,
                        src,
                        &para_tokens,
                        &ctx,
                        initial_cap_height,
                        spec.line_spacing,
                        width,
                        &default_stops,
                    )?;
                    w.layout_add_paragraphs(layout, &[p])?;
                    para_tokens.clear();
                    w.layout_next_column(layout)?;
                }
                T_SPACE | T_NBSP | T_TABULATOR | T_WORD | T_STACK => {
                    para_tokens.push((kind, tctx, data));
                }
                _ => {}
            }
        }
        if !para_tokens.is_empty() {
            let p = build_paragraph(
                &mut w,
                src,
                &para_tokens,
                &ctx,
                initial_cap_height,
                spec.line_spacing,
                width,
                &default_stops,
            )?;
            w.layout_add_paragraphs(layout, &[p])?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn mono() -> FontSource {
        FontSource::new(MONOSPACE, &[])
    }

    fn size(content: &str, width: f64) -> MTextSize {
        let spec = SizeSpec {
            content: content.to_string(),
            char_height: 1.0,
            style_width: 1.0,
            style_oblique: 0.0,
            attachment_point: 1,
            width,
            line_spacing: 1.0,
            style_height: 0.0,
        };
        mtext_size(&spec, &mono()).unwrap()
    }

    #[test]
    fn bidi_control_wrapping_matches_visible_counterpart() {
        // Item 205: explicit-width wrapping must ignore bidi control chars,
        // matching Python MTextSizeDetector (MonospaceFont, width=8).
        let cases = [
            ("visible_lri_pdi", "ABC שלום DEF", "ABC \u{2067}שלום\u{2069} DEF"),
            ("stray_pdf", "ABC שלום DEF", "ABC \u{202C}שלום DEF"),
        ];
        for (name, visible, controlled) in cases {
            let v = size(visible, 8.0);
            let c = size(controlled, 8.0);
            assert!((v.total_width - 8.0).abs() < 1e-6, "{name} visible width {}", v.total_width);
            assert!((v.total_height - 2.667).abs() < 1e-6, "{name} visible height {}", v.total_height);
            assert!((c.total_width - v.total_width).abs() < 1e-6, "{name} width {} vs visible {}", c.total_width, v.total_width);
            assert!((c.total_height - v.total_height).abs() < 1e-6, "{name} height {} vs visible {}", c.total_height, v.total_height);
        }

        // Non-RTL / no-control cases remain unchanged.
        let latin = size("ABC DEF GHI JKL", 6.0);
        assert!((latin.total_width - 6.0).abs() < 1e-6);
        assert!((latin.total_height - 6.001).abs() < 1e-6);

        // Adjacent Hebrew words wrap the same with and without controls around them.
        let hebrew_visible = size("שלום עולם שוב", 6.0);
        let hebrew_control = size("\u{2067}שלום עולם\u{2069} שוב", 6.0);
        assert!((hebrew_control.total_height - hebrew_visible.total_height).abs() < 1e-6);
        assert!((hebrew_control.total_width - hebrew_visible.total_width).abs() < 1e-6);

        // Leading spaces preserved (no control chars, RTL present in text).
        let leading = size("  שלום עולם", 6.0);
        assert!((leading.total_width - 6.0).abs() < 1e-6);
        assert!((leading.total_height - 2.667).abs() < 1e-6);

        // Mixed RTL/LTR wrapped.
        let mixed = size("ABC שלום עולם DEF GHI", 8.0);
        assert!((mixed.total_width - 8.0).abs() < 1e-6);
        assert!((mixed.total_height - 4.334).abs() < 1e-6);

        // Stray PDF in pure LTR (no RTL) keeps non-RTL path; width includes the char
        // as Python does in the no-RTL path (control not stripped).
        let pure_ltr_pdf = size("ABC \u{202C} DEF", 0.0);
        let pure_ltr_plain = size("ABC DEF", 0.0);
        assert!(pure_ltr_pdf.total_width >= pure_ltr_plain.total_width - 1e-6);
    }

    #[test]
    fn bidi_gate_is_per_paragraph_not_whole_content() {
        // Item 205: RTL in one paragraph must not activate bidi-control stripping in a
        // neighboring LTR-only paragraph. Python gates on paragraph tokens.
        let heb = "שלום";
        let ltr_pdf = "ABCD \u{202C}XYZ"; // standalone PDF control, no RTL chars
        let ltr_plain = "ABCD XYZ";

        // Both orders: Hebrew then LTR+PDF, and LTR+PDF then Hebrew.
        let a = size(&format!("{heb}\\P{ltr_pdf}"), 8.0);
        assert!((a.total_width - 8.0).abs() < 1e-6, "heb_then_ltr_pdf width {}", a.total_width);
        assert!((a.total_height - 4.334).abs() < 1e-6, "heb_then_ltr_pdf height {} (expected 4.334)", a.total_height);

        let b = size(&format!("{ltr_pdf}\\P{heb}"), 8.0);
        assert!((b.total_width - 8.0).abs() < 1e-6, "ltr_pdf_then_heb width {}", b.total_width);
        assert!((b.total_height - 4.334).abs() < 1e-6, "ltr_pdf_then_heb height {} (expected 4.334)", b.total_height);

        // Visible/control pairing: standalone PDF in LTR paragraph stays on non-RTL path.
        let ltr_pdf_alone = size(ltr_pdf, 8.0);
        let ltr_plain_alone = size(ltr_plain, 8.0);
        assert!((ltr_pdf_alone.total_height - 2.667).abs() < 1e-6, "ltr_pdf_alone height {}", ltr_pdf_alone.total_height);
        assert!((ltr_plain_alone.total_height - 1.0).abs() < 1e-6, "ltr_plain_alone height {}", ltr_plain_alone.total_height);

        // Combined with plain LTR (no controls) is unaffected by the gate.
        let heb_then_plain = size(&format!("{heb}\\P{ltr_plain}"), 8.0);
        let plain_then_heb = size(&format!("{ltr_plain}\\P{heb}"), 8.0);
        assert!((heb_then_plain.total_height - 2.667).abs() < 1e-6, "heb_then_plain height {}", heb_then_plain.total_height);
        assert!((plain_then_heb.total_height - 2.667).abs() < 1e-6, "plain_then_heb height {}", plain_then_heb.total_height);
    }

    #[test]
    fn trailing_control_only_paragraph_keeps_empty_line_height() {
        // Python layout_engine appends the final paragraph whenever para_tokens
        // is non-empty; an RTL control-only paragraph produces no visible cells
        // and becomes EmptyParagraph (height 2.667 for two paragraphs).
        let trailing = size("\\Lשלום\\l\\P\u{2067}\u{2069}", 100.0);
        assert_eq!(trailing.total_width.to_bits(), 0x4059_0000_0000_0000_u64);
        assert_eq!(trailing.total_height.to_bits(), 0x4005_5604_1893_74bc_u64);

        // A trailing NEW_PARAGRAPH without content tokens adds no paragraph.
        let trailing_new_para = size("\\Lשלום\\l\\P", 100.0);
        assert_eq!(trailing_new_para.total_width.to_bits(), 0x4059_0000_0000_0000_u64);
        assert_eq!(trailing_new_para.total_height.to_bits(), 0x3ff0_0000_0000_0000_u64);
    }

    #[test]
    fn cjk_split_break_glue_matches_python_oracle() {
        // Python AbstractMTextRenderer.split_cjk_word / break_glue exact geometry:
        // (name, content, width, total_width bits, total_height bits) with MonospaceFont.
        let cases = [
            ("cjk_inline_w2", "日本語\\Lx\\l", 2.0, 0x4000_0000_0000_0000_u64, 0x4005_5604_1893_74bc_u64),
            ("cjk_inline_w0", "日本語\\Lx\\l", 0.0, 0x4010_28f5_c28f_5c29_u64, 0x3ff0_0000_0000_0000_u64),
            ("cjk_punct_kuten_w2", "日本語、。", 2.0, 0x4000_0000_0000_0000_u64, 0x4005_5604_1893_74bc_u64),
            ("cjk_punct_kuten_w1", "日本語、。", 1.0, 0x3ff0_0000_0000_0000_u64, 0x4011_5604_1893_74bc_u64),
            ("cjk_punct_kakko_w2", "「日本語」", 2.0, 0x4000_0000_0000_0000_u64, 0x4011_5604_1893_74bc_u64),
            ("cjk_punct_kakko_w3", "「日本語」", 3.0, 0x4008_0000_0000_0000_u64, 0x4005_5604_1893_74bc_u64),
            ("cjk_punct_full_w2", "日本語（x）", 2.0, 0x4000_0000_0000_0000_u64, 0x4011_5604_1893_74bc_u64),
            ("cjk_ascii_mix_w3", "日a本b語", 3.0, 0x4008_0000_0000_0000_u64, 0x4005_5604_1893_74bc_u64),
            ("cjk_rtl_adjacent_w2", "שלום日本語", 2.0, 0x4000_0000_0000_0000_u64, 0x4005_5604_1893_74bc_u64),
            ("cjk_rtl_after_w2", "日本語שלום", 2.0, 0x4000_0000_0000_0000_u64, 0x4005_5604_1893_74bc_u64),
            ("cjk_rtl_space_w6", "שלום 日本語", 6.0, 0x4018_0000_0000_0000_u64, 0x4005_5604_1893_74bc_u64),
            ("cjk_rtl_inline_w3", "日本語\\Lשלום\\l", 3.0, 0x4008_0000_0000_0000_u64, 0x4005_5604_1893_74bc_u64),
            ("cjk_rtl_leading_w3", "\\Lשלום\\l日本語", 3.0, 0x4008_0000_0000_0000_u64, 0x4005_5604_1893_74bc_u64),
            ("cjk_abc_mix_w4", "ABC日本語DEF", 4.0, 0x4010_0000_0000_0000_u64, 0x4011_5604_1893_74bc_u64),
            ("cjk_rtl_punct_w3", "שלום、日本語", 3.0, 0x4008_0000_0000_0000_u64, 0x4005_5604_1893_74bc_u64),
            ("cjk_rtl_paren_w3", "שלום(日本語)", 3.0, 0x4008_0000_0000_0000_u64, 0x4011_5604_1893_74bc_u64),
            ("cjk_ctrl_w3", "日\u{200e}本\u{2067}語\u{2069}", 3.0, 0x4008_0000_0000_0000_u64, 0x3ff0_0000_0000_0000_u64),
            ("cjk_two_words_w2", "日本語 日本語", 2.0, 0x4000_0000_0000_0000_u64, 0x4018_0106_24dd_2f1b_u64),
            ("cjk_new_para_w2", "日本語\\P日本語", 2.0, 0x4000_0000_0000_0000_u64, 0x4018_0106_24dd_2f1a_u64),
        ];
        for (name, content, width, width_bits, height_bits) in cases {
            let s = size(content, width);
            assert_eq!(s.total_width.to_bits(), width_bits, "{name} width");
            assert_eq!(s.total_height.to_bits(), height_bits, "{name} height");
        }
    }
}
