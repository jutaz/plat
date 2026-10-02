//! `ezdxf.tools.text_size.mtext_size` driven by the layout engine of
//! `AbstractMTextRenderer.layout_engine` (`MTextSizeDetector`), for MTEXT
//! made by `make_mtext` (single column definition, no linked columns).
//!
//! Font measurement uses `MonospaceFont` for every font of the layout.

use crate::builder::Res;
use dxf_codec::pynum::py_float_parse;
use dxf_fonts::fonts::{valid_text_height, MonospaceFont, DESCENDER_FACTOR, X_HEIGHT_FACTOR};
use dxf_textlayout::api::GlueKind;
use dxf_textlayout::estimate::estimate_mtext_content_extents;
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

fn font_for(cap_height: f64, width_factor: f64) -> MonospaceFont {
    MonospaceFont::new(cap_height, width_factor, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR)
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

fn word(w: &mut World, text: &str, ctx: &MTextContext) -> Id {
    let font = font_for(ctx.cap_height, ctx.width_factor);
    w.new_text(font.text_width(text), ctx.cap_height, ctx.align, stroke_of(ctx), None)
}

fn fraction(w: &mut World, data: &(String, String, String), ctx: &MTextContext) -> Res<Id> {
    let (upr, lwr, kind) = data;
    if kind.is_empty() {
        return Ok(word(w, upr, ctx));
    }
    let top = word(w, upr, ctx);
    let bottom = word(w, lwr, ctx);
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
fn defined_width(spec: &SizeSpec) -> f64 {
    if spec.width >= 1e-6 {
        return spec.width;
    }
    let mut cap = spec.char_height;
    if cap == 0.0 {
        cap = spec.style_height;
    }
    if cap == 0.0 {
        cap = 1.0;
    }
    let font = font_for(cap, spec.style_width);
    estimate_mtext_content_extents(&spec.content, &font, spec.width, spec.line_spacing).0
}

pub fn mtext_size(spec: &SizeSpec) -> Res<MTextSize> {
    let mut column_heights = vec![0.0];
    let (mut gutter_width, mut column_width) = (0.0, 0.0);
    if !spec.content.is_empty() {
        let mut w = World::default();
        let initial_cap_height = valid_text_height(spec.char_height);
        let width = defined_width(spec);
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
            let space_width = || font_for(ctx.cap_height, ctx.width_factor).space_width();
            match kind {
                T_NEW_PARAGRAPH => append(&mut w, &mut cells, &ctx)?,
                T_NEW_COLUMN => {
                    append(&mut w, &mut cells, &ctx)?;
                    w.layout_next_column(layout)?;
                }
                T_SPACE => cells.push(w.new_glue_cell(GlueKind::Space, space_width(), None, None)),
                T_NBSP => cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, space_width(), None, None)),
                T_TABULATOR => cells.push(w.new_glue_cell(GlueKind::Tabulator, space_width(), None, None)),
                T_WORD => {
                    if cells.last().is_some_and(|c| w.is_content_cell(*c)) {
                        cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0)));
                    }
                    if let Some(TokData::Str(s)) = &data {
                        cells.push(word(&mut w, s, &ctx));
                    }
                }
                T_STACK => {
                    if cells.last().is_some_and(|c| w.is_content_cell(*c)) {
                        cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0)));
                    }
                    if let Some(TokData::Stack(a, b, c)) = &data {
                        let cell = fraction(&mut w, &(a.clone(), b.clone(), c.clone()), &ctx)?;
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
