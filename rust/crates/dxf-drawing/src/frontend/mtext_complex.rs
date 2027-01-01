//! Port of `drawing/mtext_complex.py` (`ComplexMTextRenderer`) on top of the
//! layout driver `render/abstract_mtext_renderer.py`.
//!
//! The content renderers only record draw operations in layout order; the
//! frontend replays them through its own pipeline (`p_line`, `p_polygon`,
//! `pipeline_draw_text`) once the layout was rendered.

use super::*;
use dxf_fonts::fonts::FontFace;
use dxf_math::ucs::Ucs;
use dxf_textlayout::api::GlueKind;
use dxf_textlayout::estimate::SAFETY_FACTOR;
use dxf_textlayout::{
    ContentRenderer, Id, Renderer, Res, World, STACK_LINE, STACK_OVER, STACK_SLANTED, STROKE_CONTINUE, TAB_CENTER,
    TAB_LEFT, TAB_RIGHT,
};
use dxf_tools::colors::int2rgb;
use dxf_tools::mtext::{
    FontFace as CtxFace, MTextContext, Num, Parser, TabStop, TokData, T_NBSP, T_NEW_COLUMN, T_NEW_PARAGRAPH, T_SPACE,
    T_STACK, T_TABULATOR, T_WORD,
};
use std::cell::RefCell;
use std::rc::Rc;

const MTEXT_BG_COLOR: i64 = 1;
const MTEXT_BG_CANVAS: i64 = 3;
const MTEXT_TEXT_FRAME: i64 = 16;
const DEFAULT_BOX_FILL_SCALE: f64 = 1.5;
const DEFAULT_CHAR_HEIGHT: f64 = 2.5;
const OBLIQUE_EPSILON: f64 = 1e-3;
const WIDTH_FACTOR_REL_TOL: f64 = 1e-6;
const MIN_DEFINED_WIDTH: f64 = 1e-6;
const DEFAULT_ATTACHMENT_POINT: i64 = 1;

enum Op {
    Line(P2, P2, Props),
    Polygon(Vec<P2>, Props),
    Text { text: String, m: Matrix44, props: Props, cap: f64, face: CtxFace },
}

type Ops = Rc<RefCell<Vec<Op>>>;

struct Cx {
    props: Props,
    ops: Ops,
}

fn corner_vertices(left: f64, bottom: f64, right: f64, top: f64, m: Option<&Matrix44>) -> Vec<P2> {
    [(left, top), (right, top), (right, bottom), (left, bottom), (left, top)]
        .iter()
        .map(|&(x, y)| transform_xy(x, y, m))
        .collect()
}

fn transform_xy(x: f64, y: f64, m: Option<&Matrix44>) -> P2 {
    match m {
        Some(m) => {
            let t = m.transform(x, y, 0.0);
            (t[0], t[1])
        }
        None => (x, y),
    }
}

struct FrameRenderer {
    props: Props,
    ops: Ops,
}

impl FrameRenderer {
    fn outline(&self, vertices: &[P2]) {
        let mut ops = self.ops.borrow_mut();
        for w in vertices.windows(2) {
            ops.push(Op::Line(w[0], w[1], self.props.clone()));
        }
    }

    fn segment(&self, x1: f64, y1: f64, x2: f64, y2: f64, m: Option<&Matrix44>) {
        let (a, b) = (transform_xy(x1, y1, m), transform_xy(x2, y2, m));
        self.ops.borrow_mut().push(Op::Line(a, b, self.props.clone()));
    }
}

impl ContentRenderer for FrameRenderer {
    fn render(&mut self, left: f64, bottom: f64, right: f64, top: f64, m: Option<&Matrix44>) -> Res<()> {
        self.outline(&corner_vertices(left, bottom, right, top, m));
        Ok(())
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, m: Option<&Matrix44>) -> Res<()> {
        self.segment(x1, y1, x2, y2, m);
        Ok(())
    }
}

struct ColumnBackgroundRenderer {
    frame: FrameRenderer,
    bg_props: Option<Props>,
    offset: f64,
    has_text_frame: bool,
}

impl ContentRenderer for ColumnBackgroundRenderer {
    fn render(&mut self, left: f64, bottom: f64, right: f64, top: f64, m: Option<&Matrix44>) -> Res<()> {
        let o = self.offset;
        let vertices = corner_vertices(left - o, bottom - o, right + o, top + o, m);
        if let Some(p) = &self.bg_props {
            self.frame.ops.borrow_mut().push(Op::Polygon(vertices.clone(), p.clone()));
        }
        if self.has_text_frame {
            self.frame.outline(&vertices);
        }
        Ok(())
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, m: Option<&Matrix44>) -> Res<()> {
        self.frame.segment(x1, y1, x2, y2, m);
        Ok(())
    }
}

struct TextRenderer {
    frame: FrameRenderer,
    text: String,
    cap_height: f64,
    width_factor: f64,
    oblique: f64,
    face: CtxFace,
}

impl ContentRenderer for TextRenderer {
    fn render(&mut self, left: f64, bottom: f64, _right: f64, _top: f64, m: Option<&Matrix44>) -> Res<()> {
        let mut sx = 1.0;
        let mut tx = 0.0;
        if (self.width_factor - 1.0).abs() > WIDTH_FACTOR_REL_TOL * self.width_factor.abs().max(1.0) {
            sx = self.width_factor;
        }
        if self.oblique.abs() > OBLIQUE_EPSILON {
            tx = self.oblique.to_radians().tan();
        }
        let mut t = Matrix44::from_rows([[sx, 0.0, 0.0, 0.0], [tx, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [left, bottom, 0.0, 1.0]]);
        if let Some(m) = m {
            t = t.mul(*m);
        }
        self.frame.ops.borrow_mut().push(Op::Text {
            text: self.text.clone(),
            m: t,
            props: self.frame.props.clone(),
            cap: self.cap_height,
            face: self.face.clone(),
        });
        Ok(())
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, m: Option<&Matrix44>) -> Res<()> {
        self.frame.segment(x1, y1, x2, y2, m);
        Ok(())
    }
}

struct Columns {
    count: i64,
    width: f64,
    gutter_width: f64,
    defined_height: f64,
    heights: Vec<f64>,
    linked: Vec<String>,
}

impl Columns {
    fn from_spec(c: &Value) -> Columns {
        Columns {
            count: int(c, "count", 1),
            width: num(c, "width", 0.0),
            gutter_width: num(c, "gutter_width", 0.0),
            defined_height: num(c, "defined_height", 0.0),
            heights: floats(&c["heights"]),
            linked: c["linked"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect(),
        }
    }

    /// `column_heights`: the last (auto) column has no height.
    fn heights(&self) -> Vec<Option<f64>> {
        if !self.heights.is_empty() {
            let mut h: Vec<Option<f64>> = self.heights.iter().map(|v| Some(*v)).collect();
            if let Some(last) = h.last_mut() {
                *last = None;
            }
            return h;
        }
        let defined = self.defined_height.abs();
        if defined < MIN_DEFINED_WIDTH {
            return vec![None];
        }
        vec![Some(defined); self.count.max(0) as usize]
    }
}

fn to_ctx_face(f: &FontFace) -> CtxFace {
    CtxFace { filename: f.filename.clone(), family: f.family.clone(), style: f.style.clone(), weight: f.weight, width: f.width }
}

fn from_ctx_face(f: &CtxFace) -> FontFace {
    FontFace { filename: f.filename.clone(), family: f.family.clone(), style: f.style.clone(), weight: f.weight, width: f.width }
}

fn font_text_width(font: &Font, s: &str) -> R<f64> {
    match font {
        Font::Mono(m) => Ok(m.text_width(s)),
        Font::Cached(c) | Font::TrueType(c) => c.text_width(s).map_err(String::from),
    }
}

fn font_space_width(font: &Font) -> R<f64> {
    match font {
        Font::Mono(m) => Ok(m.space_width()),
        Font::Cached(c) | Font::TrueType(c) => Ok(c.space_width()),
    }
}

/// Width part of `estimate_mtext_content_extents`.
fn estimate_content_width(font: &Font, content: &str, column_width: f64) -> R<f64> {
    let mut max_width = 0.0_f64;
    let lines = fast_plain_mtext(content, true);
    if lines.iter().any(|l| !l.is_empty()) {
        for line in &lines {
            let mut line_width = font_text_width(font, line)?;
            if line_width == 0.0 && !line.is_empty() {
                line_width = line.chars().count() as f64 * font_space_width(font)?;
            }
            if column_width > 0.0 {
                line_width = line_width.min(column_width);
            }
            max_width = max_width.max(line_width);
        }
    }
    Ok(max_width * SAFETY_FACTOR)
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

fn num_f64(n: Num) -> f64 {
    match n {
        Num::Int(i) => i as f64,
        Num::Float(f) => f,
    }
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
            T_WORD => match data { Some(TokData::Str(s)) => s.clone(), _ => String::new() },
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

fn make_default_tab_stops(cap_height: f64, width: f64) -> Vec<(f64, i64)> {
    let mut stops = Vec::new();
    let step = 4.0 * valid_text_height(cap_height);
    let mut pos = step;
    while pos < width {
        stops.push((pos, TAB_LEFT));
        pos += step;
    }
    stops
}

fn make_tab_stops(cap_height: f64, width: f64, tabs: &[TabStop], default_stops: &[(f64, i64)]) -> R<Vec<(f64, i64)>> {
    let cap_height = valid_text_height(cap_height);
    let mut stops: Vec<(f64, i64)> = Vec::new();
    for stop in tabs {
        let (kind, value) = match stop {
            TabStop::Str(s) => {
                let kind = if s.starts_with('c') { TAB_CENTER } else { TAB_RIGHT };
                let rest: String = s.chars().skip(1).collect();
                (kind, rest.trim().parse::<f64>().map_err(|_| "ValueError".to_string())?)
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

fn new_paragraph(
    w: &mut World,
    cells: &[Id],
    ctx: &MTextContext,
    cap_height: f64,
    line_spacing: f64,
    width: f64,
    default_stops: &[(f64, i64)],
    base_bidi_level: i32,
) -> R<Id> {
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
    if base_bidi_level != 0 {
        w.set_paragraph_base_bidi_level(para, base_bidi_level);
    }
    w.append_content(para, cells)?;
    Ok(para)
}

impl<'a> Frontend<'a> {
    /// `draw_complex_mtext`; a `LayoutError` skips the entity like the oracle.
    pub(super) fn draw_complex_mtext(&mut self, spec: &Value, p: &Props) -> R<()> {
        let ops: Ops = Rc::default();
        let cx = Cx { props: p.clone(), ops: ops.clone() };
        let result = self.cm_layout_and_render(spec, &cx);
        let queued: Vec<Op> = ops.borrow_mut().drain(..).collect();
        for op in queued {
            self.cm_replay(op)?;
        }
        match result {
            Err(e) if e == "LayoutError" => Ok(()),
            r => r,
        }
    }

    fn cm_replay(&mut self, op: Op) -> R<()> {
        match op {
            Op::Line(s, e, p) => self.p_line(s, e, &p),
            Op::Polygon(points, p) => self.p_polygon(points, &p),
            Op::Text { text, m, props, cap, face } => {
                let font = self.cm_drawing_font(&face)?;
                self.pipeline_draw_text(&text, &m, &props, cap, &font, false)
            }
        }
    }

    /// `UnifiedTextRenderer.get_font`: a face without file name is looked up by family.
    fn cm_drawing_font(&mut self, face: &CtxFace) -> R<Font> {
        let mut face = from_ctx_face(face);
        if face.filename.is_empty() && !face.family.is_empty() {
            let weight = if face.is_bold() { 700 } else { 400 };
            if let Some(found) = self.font_manager.find_best_match(&face.family, "Regular", weight, 5, Some(face.is_italic())) {
                face = found;
            }
        }
        self.font_manager.make_font(&face.filename, 1.0, 1.0).map_err(String::from)
    }

    /// `AbstractMTextRenderer.get_font`.
    fn cm_font(&mut self, ctx: &MTextContext) -> R<Font> {
        let ttf = self.font_manager.find_font_name(&from_ctx_face(&ctx.font_face)).map_err(String::from)?;
        self.font_manager.make_font(&ttf, ctx.cap_height, ctx.width_factor).map_err(String::from)
    }

    fn cm_resolve_aci_color(&self, aci: i64, layer: &str) -> String {
        match aci {
            BYLAYER => {
                let lp = self.layer_of(&layer.to_lowercase());
                if lp.aci7 {
                    self.fg.clone()
                } else {
                    lp.color.clone()
                }
            }
            BYBLOCK => self.block_props().map(|b| b.color.clone()).unwrap_or_else(|| self.fg.clone()),
            _ if 0 < aci && aci < 256 => {
                if aci == 7 {
                    return self.fg.clone();
                }
                let c = aci2rgb(aci).unwrap_or([0, 0, 0]);
                rgb_to_hex([c[0] as i64, c[1] as i64, c[2] as i64])
            }
            _ => self.fg.clone(),
        }
    }

    fn cm_text_props(&self, base: &Props, ctx: &MTextContext) -> Props {
        let color = match ctx.rgb {
            None => self.cm_resolve_aci_color(ctx.aci, &base.layer),
            Some(c) => rgb_to_hex(c),
        };
        Props { color, ..base.clone() }
    }

    fn cm_bg_renderer(&self, a: &Value, cx: &Cx) -> ColumnBackgroundRenderer {
        let bg_fill = int(a, "bg_fill", 0);
        let mut bg_aci = None;
        let mut bg_true = None;
        let mut bg_props = None;
        let mut has_text_frame = false;
        let mut offset = 0.0;
        if bg_fill != 0 {
            offset = num(a, "char_height", DEFAULT_CHAR_HEIGHT) * (num(a, "box_fill_scale", DEFAULT_BOX_FILL_SCALE) - 1.0);
            if bg_fill & MTEXT_BG_COLOR != 0 {
                if let Some(c) = a.get("bg_fill_color").and_then(Value::as_i64) {
                    bg_aci = Some(c);
                }
                if let Some(c) = a.get("bg_fill_true_color").and_then(Value::as_i64) {
                    bg_aci = None;
                    bg_true = Some(c);
                }
                if bg_fill & MTEXT_BG_CANVAS == MTEXT_BG_CANVAS {
                    bg_aci = None;
                    bg_true = None;
                }
            }
            if bg_fill & MTEXT_TEXT_FRAME != 0 {
                has_text_frame = true;
            }
            let color = match (bg_true, bg_aci) {
                (Some(t), _) => {
                    let c = int2rgb(t as u32);
                    rgb_to_hex([c[0] as i64, c[1] as i64, c[2] as i64])
                }
                (None, Some(aci)) => self.cm_resolve_aci_color(aci, &cx.props.layer),
                (None, None) => self.bg.clone(),
            };
            bg_props = Some(Props { color, ..cx.props.clone() });
        }
        ColumnBackgroundRenderer {
            frame: FrameRenderer { props: cx.props.clone(), ops: cx.ops.clone() },
            bg_props,
            offset,
            has_text_frame,
        }
    }

    fn cm_word(&mut self, w: &mut World, text: &str, ctx: &MTextContext, cx: &Cx) -> R<Id> {
        let width = font_text_width(&self.cm_font(ctx)?, text)?;
        let props = self.cm_text_props(&cx.props, ctx);
        let renderer = TextRenderer {
            frame: FrameRenderer { props, ops: cx.ops.clone() },
            text: text.to_string(),
            cap_height: ctx.cap_height,
            width_factor: ctx.width_factor,
            oblique: ctx.oblique,
            face: ctx.font_face.clone(),
        };
        let r: Renderer = Rc::new(RefCell::new(renderer));
        Ok(w.new_text(width, ctx.cap_height, ctx.align, stroke_of(ctx), Some(r)))
    }

    fn cm_fraction(&mut self, w: &mut World, data: &(String, String, String), ctx: &MTextContext, cx: &Cx) -> R<Id> {
        let (upr, lwr, kind) = data;
        if kind.is_empty() {
            return self.cm_word(w, upr, ctx, cx);
        }
        let top = self.cm_word(w, upr, ctx, cx)?;
        let bottom = self.cm_word(w, lwr, ctx, cx)?;
        let stacking = match kind.as_str() {
            "^" => STACK_OVER,
            "#" => STACK_SLANTED,
            _ => STACK_LINE,
        };
        let r: Renderer = Rc::new(RefCell::new(FrameRenderer { props: cx.props.clone(), ops: cx.ops.clone() }));
        w.new_fraction_cell(top, bottom, stacking, 0, Some(r))
    }

    fn cm_glue(&mut self, w: &mut World, kind: GlueKind, ctx: &MTextContext) -> R<Id> {
        let sw = font_space_width(&self.cm_font(ctx)?)?;
        Ok(w.new_glue_cell(kind, sw, None, None))
    }

    fn cm_style(&self, a: &Value) -> Value {
        let key = text(a, "style", "Standard").to_lowercase();
        self.styles.get(&key).cloned().unwrap_or(Value::Null)
    }

    fn cm_layout_and_render(&mut self, spec: &Value, cx: &Cx) -> R<()> {
        let a = &spec["attribs"];
        let mut w = World::default();
        let layout = self.cm_layout_engine(&mut w, spec, cx)?;
        let mut attachment = int(a, "attachment_point", DEFAULT_ATTACHMENT_POINT);
        if !(1..=9).contains(&attachment) {
            attachment = DEFAULT_ATTACHMENT_POINT;
        }
        w.layout_place(layout, 0.0, 0.0, attachment)?;
        let extrusion = vattr(a, "extrusion", z_axis());
        let direction = match (a.get("text_direction").and_then(v3), a.get("rotation").and_then(Value::as_f64)) {
            (Some(d), _) => d,
            (None, Some(r)) => Ocs::new(extrusion).to_wcs(Vec3::from_deg_angle(r, 1.0)),
            (None, None) => Vec3::from_xyz(1.0, 0.0, 0.0),
        };
        let ucs = Ucs::new(vattr(a, "insert", Vec3::new()), Some(direction), None, Some(extrusion))
            .map_err(|e| e.name().to_string())?;
        w.render(layout, Some(&ucs.matrix))
    }

    fn cm_build_paragraph(
        &mut self,
        w: &mut World,
        tokens: &[(i64, MTextContext, Option<TokData>)],
        ctx: &MTextContext,
        initial_cap_height: f64,
        line_spacing: f64,
        width: f64,
        default_stops: &[(f64, i64)],
        cx: &Cx,
    ) -> R<Id> {
        if tokens.is_empty() {
            return Ok(w.new_empty_paragraph(ctx.cap_height, line_spacing));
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
                match *kind {
                    T_SPACE => cells.push(self.cm_glue(w, GlueKind::Space, tctx)?),
                    T_NBSP => cells.push(self.cm_glue(w, GlueKind::NonBreakingSpace, tctx)?),
                    T_TABULATOR => cells.push(self.cm_glue(w, GlueKind::Tabulator, tctx)?),
                    T_WORD => {
                        if cells.last().is_some_and(|c| w.is_content_cell(*c)) {
                            cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0)));
                        }
                        if let Some(TokData::Str(s)) = data {
                            cells.push(self.cm_word(w, s, tctx, cx)?);
                        }
                    }
                    T_STACK => {
                        if cells.last().is_some_and(|c| w.is_content_cell(*c)) {
                            cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0)));
                        }
                        if let Some(TokData::Stack(a, b, ckind)) = data {
                            let cell = self.cm_fraction(w, &(a.clone(), b.clone(), ckind.clone()), tctx, cx)?;
                            cells.push(cell);
                        }
                    }
                    _ => {}
                }
            }
            return new_paragraph(w, &cells, ctx, initial_cap_height, line_spacing, width, default_stops, 0);
        }

        let (analysis, spans) = autocad_mtext_analysis_text(tokens);
        let (base_level, levels) = dxf_textlayout::bidi::resolve_levels(&analysis, Some(0));

        let mut cells: Vec<Id> = Vec::new();
        let mut cell_levels: Vec<i32> = Vec::new();

        for (tok_idx, (kind, tctx, data)) in tokens.iter().enumerate() {
            let (start, _end) = spans[tok_idx];
            match *kind {
                T_SPACE => {
                    let id = self.cm_glue(w, GlueKind::Space, tctx)?;
                    let mut next_level = base_level;
                    for j in (tok_idx + 1)..tokens.len() {
                        let (nk, _, _) = &tokens[j];
                        if matches!(*nk, T_SPACE | T_NBSP | T_TABULATOR | T_WORD | T_STACK) {
                            next_level = levels.get(spans[j].0).copied().unwrap_or(base_level);
                            break;
                        }
                    }
                    if !cells.is_empty() {
                        let prev = *cell_levels.last().unwrap_or(&base_level);
                        let lvl = prev.min(next_level);
                        w.set_cell_bidi_level(id, lvl);
                        cell_levels.push(lvl);
                    } else {
                        cell_levels.push(levels.get(start).copied().unwrap_or(base_level));
                    }
                    cells.push(id);
                }
                T_NBSP => {
                    let id = self.cm_glue(w, GlueKind::NonBreakingSpace, tctx)?;
                    let lvl = levels.get(start).copied().unwrap_or(base_level);
                    w.set_cell_bidi_level(id, lvl);
                    cells.push(id);
                    cell_levels.push(lvl);
                }
                T_TABULATOR => {
                    let id = self.cm_glue(w, GlueKind::Tabulator, tctx)?;
                    let lvl = levels.get(start).copied().unwrap_or(base_level);
                    w.set_cell_bidi_level(id, lvl);
                    cells.push(id);
                    cell_levels.push(lvl);
                }
                T_WORD => {
                    if let Some(TokData::Str(s)) = data {
                        let chars: Vec<char> = s.chars().collect();
                        if chars.is_empty() {
                            continue;
                        }
                        let mut run_start = 0usize;
                        let mut run_level = levels.get(start).copied().unwrap_or(base_level);
                        let mut idx = 1usize;
                        while idx <= chars.len() {
                            let at_end = idx == chars.len();
                            let next_level = if at_end { run_level } else { levels.get(start + idx).copied().unwrap_or(base_level) };
                            if at_end || next_level != run_level {
                                let run: String = chars[run_start..idx].iter().collect();
                                let sub = dxf_textlayout::bidi::strip_bidi_controls(&run);
                                if !sub.is_empty() {
                                    let sub = if run_level % 2 == 1 && !dxf_textlayout::bidi::has_strong_rtl(&sub) {
                                        dxf_textlayout::bidi::mirror_neutral_rtl(&sub)
                                    } else {
                                        sub
                                    };
                                    if let Some(&last) = cells.last() {
                                        if w.is_content_cell(last) {
                                            let prev_level = *cell_levels.last().unwrap_or(&0);
                                            let glue = w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0));
                                            let gl = prev_level.min(run_level);
                                            w.set_cell_bidi_level(glue, gl);
                                            cells.push(glue);
                                            cell_levels.push(gl);
                                        }
                                    }
                                    let word_id = self.cm_word(w, &sub, tctx, cx)?;
                                    w.set_cell_bidi_level(word_id, run_level);
                                    cells.push(word_id);
                                    cell_levels.push(run_level);
                                }
                                if !at_end {
                                    run_start = idx;
                                    run_level = next_level;
                                }
                            }
                            idx += 1;
                        }
                    }
                }
                T_STACK => {
                    if let Some(TokData::Stack(upr, lwr, kind_s)) = data {
                        if kind_s.is_empty() {
                            let chars: Vec<char> = upr.chars().collect();
                            if !chars.is_empty() {
                                let mut run_start = 0usize;
                                let mut run_level = levels.get(start).copied().unwrap_or(base_level);
                                let mut idx = 1usize;
                                while idx <= chars.len() {
                                    let at_end = idx == chars.len();
                                    let next_level = if at_end { run_level } else { levels.get(start + idx).copied().unwrap_or(base_level) };
                                    if at_end || next_level != run_level {
                                        let run: String = chars[run_start..idx].iter().collect();
                                        let sub = dxf_textlayout::bidi::strip_bidi_controls(&run);
                                        if !sub.is_empty() {
                                            let sub = if run_level % 2 == 1 && !dxf_textlayout::bidi::has_strong_rtl(&sub) {
                                                dxf_textlayout::bidi::mirror_neutral_rtl(&sub)
                                            } else {
                                                sub
                                            };
                                            if let Some(&last) = cells.last() {
                                                if w.is_content_cell(last) {
                                                    let prev_level = *cell_levels.last().unwrap_or(&0);
                                                    let glue = w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0));
                                                    let gl = prev_level.min(run_level);
                                                    w.set_cell_bidi_level(glue, gl);
                                                    cells.push(glue);
                                                    cell_levels.push(gl);
                                                }
                                            }
                                            let word_id = self.cm_word(w, &sub, tctx, cx)?;
                                            w.set_cell_bidi_level(word_id, run_level);
                                            cells.push(word_id);
                                            cell_levels.push(run_level);
                                        }
                                        if !at_end {
                                            run_start = idx;
                                            run_level = next_level;
                                        }
                                    }
                                    idx += 1;
                                }
                            }
                        } else {
                            let stack_level = levels.get(start).copied().unwrap_or(base_level);
                            if let Some(&last) = cells.last() {
                                if w.is_content_cell(last) {
                                    let prev_level = *cell_levels.last().unwrap_or(&0);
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
                            let frac_id = self.cm_fraction(w, &cleaned, tctx, cx)?;
                            w.set_cell_bidi_level(frac_id, stack_level);
                            cells.push(frac_id);
                            cell_levels.push(stack_level);
                        }
                    }
                }
                _ => {}
            }
        }

        new_paragraph(w, &cells, ctx, initial_cap_height, line_spacing, width, default_stops, base_level)
    }

    fn cm_layout_engine(&mut self, w: &mut World, spec: &Value, cx: &Cx) -> R<Id> {
        let a = &spec["attribs"];
        let style = self.cm_style(a);
        let initial_cap_height = valid_text_height(num(a, "char_height", DEFAULT_CHAR_HEIGHT));
        let line_spacing = num(a, "line_spacing_factor", 1.0);
        let columns = spec.get("columns").filter(|c| !c.is_null()).map(Columns::from_spec);

        let bg: Renderer = Rc::new(RefCell::new(self.cm_bg_renderer(a, cx)));
        let own_text = text(spec, "text", "");
        let width = self.cm_defined_width(a, &style, own_text)?;
        let default_stops = make_default_tab_stops(initial_cap_height, width);
        let layout = w.new_layout(Some(width));
        match &columns {
            Some(cols) => {
                for height in cols.heights() {
                    w.layout_append_column(layout, Some(cols.width), height, cols.gutter_width, Some(bg.clone()))?;
                }
            }
            None => {
                w.layout_append_column(layout, None, None, 0.0, Some(bg.clone()))?;
            }
        }

        let mut content = own_text.to_string();
        if let Some(cols) = &columns {
            for c in &cols.linked {
                content.push_str(c);
            }
        }
        let mut ctx = self.cm_make_context(a, &style)?;
        let (tokens, _) = Parser::with_context(&content, ctx.clone(), false).parse().map_err(|e| e.name().to_string())?;
        let mut para_tokens: Vec<(i64, MTextContext, Option<TokData>)> = Vec::new();
        for (kind, tctx, data) in tokens {
            ctx = tctx.clone();
            match kind {
                T_NEW_PARAGRAPH | T_NEW_COLUMN => {
                    let p = self.cm_build_paragraph(w, &para_tokens, &ctx, initial_cap_height, line_spacing, width, &default_stops, cx)?;
                    w.layout_add_paragraphs(layout, &[p])?;
                    para_tokens.clear();
                    if kind == T_NEW_COLUMN {
                        w.layout_next_column(layout)?;
                    }
                }
                T_SPACE | T_NBSP | T_TABULATOR | T_WORD | T_STACK => {
                    para_tokens.push((kind, tctx, data));
                }
                _ => {}
            }
        }
        if !para_tokens.is_empty() {
            let p = self.cm_build_paragraph(w, &para_tokens, &ctx, initial_cap_height, line_spacing, width, &default_stops, cx)?;
            w.layout_add_paragraphs(layout, &[p])?;
        }
        Ok(layout)
    }

    fn cm_make_context(&mut self, a: &Value, style: &Value) -> R<MTextContext> {
        let mut ctx = MTextContext::new();
        ctx.paragraph.align = match int(a, "attachment_point", DEFAULT_ATTACHMENT_POINT) {
            2 | 5 | 8 => 3,
            3 | 6 | 9 => 2,
            _ => 1,
        };
        let file = text(style, "font", "");
        if file.is_empty() {
            return Err(NOT_PORTED.to_string());
        }
        let face = self.font_manager.resolve_font_face(file, "tsl").map_err(|_| NOT_PORTED.to_string())?;
        ctx.font_face = to_ctx_face(&face);
        ctx.cap_height = valid_text_height(num(a, "char_height", DEFAULT_CHAR_HEIGHT));
        ctx.aci = int(a, "color", BYLAYER);
        ctx.width_factor = num(style, "width", 1.0);
        ctx.oblique = num(style, "oblique", 0.0);
        ctx.rgb = a.get("true_color").and_then(Value::as_i64).map(|t| {
            let c = int2rgb(t as u32);
            [c[0] as i64, c[1] as i64, c[2] as i64]
        });
        Ok(ctx)
    }

    /// `defined_width`: the estimate uses the font of the text style.
    fn cm_defined_width(&mut self, a: &Value, style: &Value, content: &str) -> R<f64> {
        let width = num(a, "width", 0.0);
        if width >= MIN_DEFINED_WIDTH {
            return Ok(width);
        }
        let file = text(style, "font", "");
        if file.is_empty() {
            return Err(NOT_PORTED.to_string());
        }
        let cap = num(a, "char_height", DEFAULT_CHAR_HEIGHT);
        let font = self.font_manager.make_font(file, cap, num(style, "width", 1.0)).map_err(String::from)?;
        estimate_content_width(&font, content, width)
    }
}
