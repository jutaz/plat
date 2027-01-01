//! Port of `ezdxf.addons.mtxpl.MTextExplode` together with the layout driver of
//! `ezdxf.render.abstract_mtext_renderer.AbstractMTextRenderer`.
//!
//! The target layout is a plain list of entity records (JSON objects holding
//! the DXF attributes the oracle entities carry after `transform(m)`).
//! Font measurement uses `MonospaceFont` (the `*monospace` font) unless the spec
//! carries a `"ttf"` object: `{"word": file name, "style": file name, "paths":
//! {file name: absolute path}}`. Then words/spaces are measured with the TrueType
//! font `word` (what `fonts.find_font_file_name(ctx.font_face)` resolved to) and
//! the width estimate with `style` (`Textstyle.make_font`). The font face of the
//! MTEXT style and these file names are inputs because resolving them needs the
//! system font scan (not part of this port).

use dxf_entity::graphic::{
    transform_line, transform_lwpolyline, transform_solid, transform_text, LineState, LwPoint, SolidState, TextState,
};
use dxf_fonts::fonts::{sideload_ttf, valid_text_height, CachedFont, MonospaceFont, DESCENDER_FACTOR, X_HEIGHT_FACTOR};
use dxf_math::ucs::Ucs;
use dxf_math::{Matrix44, Ocs, Vec3};
use dxf_textlayout::api::GlueKind;
use dxf_textlayout::estimate::{estimate_mtext_content_extents, estimate_mtext_content_extents_cached};
use dxf_textlayout::{
    ContentRenderer, Id, Renderer, Res, World, STACK_LINE, STACK_OVER, STACK_SLANTED, STROKE_CONTINUE,
    TAB_CENTER, TAB_LEFT, TAB_RIGHT,
};
use dxf_tools::colors::{int2rgb, rgb2int};
use dxf_tools::mtext::{
    FontFace, MTextContext, Num, Parser, TabStop, TokData, T_NBSP, T_NEW_COLUMN, T_NEW_PARAGRAPH, T_SPACE, T_STACK,
    T_TABULATOR, T_WORD,
};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const MTEXT_BG_COLOR: i64 = 1;
const MTEXT_BG_CANVAS: i64 = 3;
const MTEXT_TEXT_FRAME: i64 = 16;
const DEFAULT_BOX_FILL_SCALE: f64 = 1.5;
const BYLAYER: i64 = 256;
const DEFAULT_CHAR_HEIGHT: f64 = 2.5;

type Sink = Rc<RefCell<Vec<Value>>>;

#[derive(Clone)]
struct Attribs {
    layer: String,
    color: i64,
    true_color: Option<i64>,
}

impl Attribs {
    fn fill(&self, m: &mut Map<String, Value>) {
        m.insert("layer".into(), json!(self.layer));
        m.insert("color".into(), json!(self.color));
        if let Some(t) = self.true_color {
            m.insert("true_color".into(), json!(t));
        }
    }
}

fn v3(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn z_axis() -> Vec3 {
    Vec3::from_xyz(0.0, 0.0, 1.0)
}

fn push_entity(sink: &Sink, kind: &str, dxf: Map<String, Value>) {
    sink.borrow_mut().push(json!({"type": kind, "dxf": Value::Object(dxf)}));
}

struct FrameRenderer {
    attribs: Attribs,
    sink: Sink,
}

impl FrameRenderer {
    fn frame(&self, l: f64, b: f64, r: f64, t: f64, m: Option<&Matrix44>) -> Res<()> {
        let pts = [(l, t), (r, t), (r, b), (l, b)];
        let mut elevation = 0.0;
        let mut extrusion = z_axis();
        let mut points: Vec<LwPoint> =
            pts.iter().map(|p| LwPoint { x: p.0, y: p.1, start_width: 0.0, end_width: 0.0, bulge: 0.0 }).collect();
        if let Some(m) = m {
            let t = transform_lwpolyline(&points, elevation, extrusion, None, None, m)?;
            points = t.points;
            elevation = t.elevation;
            extrusion = t.extrusion;
        }
        let mut dxf = Map::new();
        self.attribs.fill(&mut dxf);
        dxf.insert("flags".into(), json!(1));
        if m.is_some() {
            dxf.insert("elevation".into(), json!(elevation));
            dxf.insert("extrusion".into(), v3(extrusion));
        }
        dxf.insert(
            "points".into(),
            Value::Array(points.iter().map(|p| json!([p.x, p.y, p.start_width, p.end_width, p.bulge])).collect()),
        );
        push_entity(&self.sink, "LWPOLYLINE", dxf);
        Ok(())
    }

    fn segment(&self, x1: f64, y1: f64, x2: f64, y2: f64, m: Option<&Matrix44>) {
        let mut state = LineState {
            start: Vec3::from_xyz(x1, y1, 0.0),
            end: Vec3::from_xyz(x2, y2, 0.0),
            thickness: None,
            extrusion: None,
        };
        if let Some(m) = m {
            state = transform_line(state, m);
        }
        let mut dxf = Map::new();
        self.attribs.fill(&mut dxf);
        dxf.insert("start".into(), v3(state.start));
        dxf.insert("end".into(), v3(state.end));
        if let Some(e) = state.extrusion {
            dxf.insert("extrusion".into(), v3(e));
        }
        push_entity(&self.sink, "LINE", dxf);
    }
}

impl ContentRenderer for FrameRenderer {
    fn render(&mut self, l: f64, b: f64, r: f64, t: f64, m: Option<&Matrix44>) -> Res<()> {
        self.frame(l, b, r, t, m)
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, m: Option<&Matrix44>) -> Res<()> {
        self.segment(x1, y1, x2, y2, m);
        Ok(())
    }
}

struct ColumnBackgroundRenderer {
    frame: FrameRenderer,
    solid: Option<Attribs>,
    offset: f64,
    has_text_frame: bool,
}

impl ContentRenderer for ColumnBackgroundRenderer {
    fn render(&mut self, left: f64, bottom: f64, right: f64, top: f64, m: Option<&Matrix44>) -> Res<()> {
        let (left, right, top, bottom) = (left - self.offset, right + self.offset, top + self.offset, bottom - self.offset);
        if let Some(attribs) = &self.solid {
            let pts = [(left, top), (right, top), (left, bottom), (right, bottom)];
            let mut state = SolidState {
                vtx: pts.map(|p| Vec3::from_xyz(p.0, p.1, 0.0)),
                present: [true; 4],
                thickness: None,
                extrusion: None,
            };
            if let Some(m) = m {
                state = transform_solid(state, m).unwrap();
            }
            let mut dxf = Map::new();
            attribs.fill(&mut dxf);
            for (i, v) in state.vtx.iter().enumerate() {
                dxf.insert(format!("vtx{i}"), v3(*v));
            }
            if let Some(e) = state.extrusion {
                dxf.insert("extrusion".into(), v3(e));
            }
            push_entity(&self.frame.sink, "SOLID", dxf);
        }
        if self.has_text_frame {
            self.frame.frame(left, bottom, right, top, m)?;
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
    text_attribs: Attribs,
    height: f64,
    style: String,
    width: Option<f64>,
    oblique: Option<f64>,
}

impl ContentRenderer for TextRenderer {
    fn render(&mut self, left: f64, bottom: f64, _right: f64, _top: f64, m: Option<&Matrix44>) -> Res<()> {
        let insert = Vec3::from_xyz(left, bottom, 0.0);
        let mut state = TextState {
            insert,
            align_point: Some(insert),
            rotation: 0.0,
            oblique: self.oblique.unwrap_or(0.0),
            width: self.width.unwrap_or(1.0),
            height: self.height,
            extrusion: z_axis(),
            thickness: None,
        };
        let mut transformed = false;
        if let Some(m) = m {
            state = transform_text(state, m).map_err(|e| e.name())?;
            transformed = true;
        }
        let mut dxf = Map::new();
        self.text_attribs.fill(&mut dxf);
        dxf.insert("height".into(), json!(state.height));
        dxf.insert("style".into(), json!(self.style));
        if self.width.is_some() || transformed {
            dxf.insert("width".into(), json!(state.width));
        }
        if self.oblique.is_some() || state.oblique != self.oblique.unwrap_or(0.0) {
            dxf.insert("oblique".into(), json!(state.oblique));
        }
        dxf.insert("text".into(), json!(self.text));
        dxf.insert("insert".into(), v3(state.insert));
        dxf.insert("halign".into(), json!(0));
        dxf.insert("valign".into(), json!(0));
        dxf.insert("align_point".into(), v3(state.align_point.unwrap_or(state.insert)));
        if transformed {
            dxf.insert("rotation".into(), json!(state.rotation));
            dxf.insert("extrusion".into(), v3(state.extrusion));
        }
        push_entity(&self.frame.sink, "TEXT", dxf);
        Ok(())
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, m: Option<&Matrix44>) -> Res<()> {
        self.frame.segment(x1, y1, x2, y2, m);
        Ok(())
    }
}

fn f64_or(v: &Value, key: &str, default: f64) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(default)
}

fn vec3_of(v: &Value, key: &str, default: Vec3) -> Vec3 {
    match v.get(key).and_then(Value::as_array) {
        Some(a) => Vec3::from_xyz(
            a[0].as_f64().unwrap_or(0.0),
            a[1].as_f64().unwrap_or(0.0),
            a.get(2).and_then(Value::as_f64).unwrap_or(0.0),
        ),
        None => default,
    }
}

fn num_f64(n: Num) -> f64 {
    match n {
        Num::Int(i) => i as f64,
        Num::Float(f) => f,
    }
}

fn is_close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
}

fn font_for(cap_height: f64, width_factor: f64) -> MonospaceFont {
    MonospaceFont::new(cap_height, width_factor, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR)
}

#[derive(Default)]
struct TtfSpec {
    word: String,
    style: String,
    paths: HashMap<String, String>,
}

struct Columns {
    count: i64,
    width: f64,
    gutter_width: f64,
    defined_height: f64,
    heights: Vec<f64>,
    linked: Vec<String>,
}

struct Spec {
    content: String,
    char_height: f64,
    line_spacing: f64,
    attachment_point: i64,
    width: Option<f64>,
    insert: Vec3,
    rotation: Option<f64>,
    text_direction: Option<Vec3>,
    extrusion: Vec3,
    base: Attribs,
    style_width: f64,
    style_oblique: f64,
    font_face: FontFace,
    columns: Option<Columns>,
    bg_fill: i64,
    bg_fill_color: Option<i64>,
    bg_fill_true_color: Option<i64>,
    box_fill_scale: Option<f64>,
    ttf: Option<TtfSpec>,
}

impl Spec {
    fn from_json(v: &Value) -> Spec {
        let opt_i = |k: &str| v.get(k).and_then(Value::as_i64);
        let face = &v["font_face"];
        let columns = v.get("columns").filter(|c| !c.is_null()).map(|c| Columns {
            count: c["count"].as_i64().unwrap_or(1),
            width: f64_or(c, "width", 0.0),
            gutter_width: f64_or(c, "gutter_width", 0.0),
            defined_height: f64_or(c, "defined_height", 0.0),
            heights: c["heights"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default(),
            linked: c["linked"]
                .as_array()
                .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
                .unwrap_or_default(),
        });
        Spec {
            content: v["content"].as_str().unwrap_or("").to_string(),
            char_height: f64_or(v, "char_height", 2.5),
            line_spacing: f64_or(v, "line_spacing_factor", 1.0),
            attachment_point: opt_i("attachment_point").unwrap_or(1),
            width: v.get("width").and_then(Value::as_f64),
            insert: vec3_of(v, "insert", Vec3::from_xyz(0.0, 0.0, 0.0)),
            rotation: v.get("rotation").and_then(Value::as_f64),
            text_direction: v.get("text_direction").filter(|t| !t.is_null()).map(|_| vec3_of(v, "text_direction", z_axis())),
            extrusion: vec3_of(v, "extrusion", z_axis()),
            base: Attribs {
                layer: v["layer"].as_str().unwrap_or("0").to_string(),
                color: opt_i("color").unwrap_or(BYLAYER),
                true_color: opt_i("true_color"),
            },
            style_width: f64_or(v, "style_width", 1.0),
            style_oblique: f64_or(v, "style_oblique", 0.0),
            font_face: FontFace {
                filename: String::new(),
                family: face["family"].as_str().unwrap_or("sans-serif").to_string(),
                style: face["style"].as_str().unwrap_or("Regular").to_string(),
                weight: face["weight"].as_i64().unwrap_or(400),
                width: 5,
            },
            columns,
            bg_fill: opt_i("bg_fill").unwrap_or(0),
            bg_fill_color: opt_i("bg_fill_color"),
            bg_fill_true_color: opt_i("bg_fill_true_color"),
            box_fill_scale: v.get("box_fill_scale").and_then(Value::as_f64),
            ttf: v.get("ttf").filter(|t| !t.is_null()).map(|t| TtfSpec {
                word: t["word"].as_str().unwrap_or("").to_string(),
                style: t["style"].as_str().unwrap_or("").to_string(),
                paths: t["paths"]
                    .as_object()
                    .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|p| (k.clone(), p.to_string()))).collect())
                    .unwrap_or_default(),
            }),
        }
    }
}

pub struct MTextExplode {
    sink: Sink,
    required_styles: Vec<(String, FontFace)>,
    base: Attribs,
    ttf: Option<TtfSpec>,
    fonts: HashMap<(String, u64, u64), Rc<CachedFont>>,
}

impl MTextExplode {
    fn new() -> Self {
        MTextExplode {
            ttf: None,
            fonts: HashMap::new(),
            sink: Rc::new(RefCell::new(Vec::new())),
            required_styles: Vec::new(),
            base: Attribs { layer: "0".into(), color: BYLAYER, true_color: None },
        }
    }

    /// `get_font()`: `None` selects the monospace font.
    fn ttf_font(&mut self, name: &str, cap_height: f64, width_factor: f64) -> Res<Option<Rc<CachedFont>>> {
        let Some(ttf) = &self.ttf else { return Ok(None) };
        let key = (name.to_string(), cap_height.to_bits(), width_factor.to_bits());
        if let Some(f) = self.fonts.get(&key) {
            return Ok(Some(f.clone()));
        }
        let path = ttf.paths.get(name).ok_or_else(|| "FontNotFoundError".to_string())?;
        let data = std::fs::read(path).map_err(|_| "FontNotFoundError".to_string())?;
        let font = Rc::new(sideload_ttf(data, cap_height, width_factor).map_err(String::from)?);
        self.fonts.insert(key, font.clone());
        Ok(Some(font))
    }

    fn word_font(&mut self, ctx: &MTextContext) -> Res<Option<Rc<CachedFont>>> {
        let name = self.ttf.as_ref().map(|t| t.word.clone()).unwrap_or_default();
        self.ttf_font(&name, ctx.cap_height, ctx.width_factor)
    }

    fn text_width(&mut self, text: &str, ctx: &MTextContext) -> Res<f64> {
        match self.word_font(ctx)? {
            Some(f) => f.text_width(text).map_err(String::from),
            None => Ok(font_for(ctx.cap_height, ctx.width_factor).text_width(text)),
        }
    }

    fn space_width(&mut self, ctx: &MTextContext) -> Res<f64> {
        match self.word_font(ctx)? {
            Some(f) => Ok(f.space_width()),
            None => Ok(font_for(ctx.cap_height, ctx.width_factor).space_width()),
        }
    }

    fn frame_renderer(&self) -> FrameRenderer {
        FrameRenderer { attribs: self.base.clone(), sink: self.sink.clone() }
    }

    fn exploded_style(&mut self, face: &FontFace) -> String {
        let mut style = 0;
        if face.weight > 400 {
            style += 1;
        }
        if face.style.to_lowercase().contains("italic") {
            style += 2;
        }
        let suffix = if style > 0 { style.to_string() } else { String::new() };
        let name = format!("MtXpl_{}{}", face.family, suffix);
        match self.required_styles.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = face.clone(),
            None => self.required_styles.push((name.clone(), face.clone())),
        }
        name
    }

    fn bg_renderer(&self, spec: &Spec) -> ColumnBackgroundRenderer {
        let mut bg_aci = None;
        let mut bg_true = None;
        let mut frame = false;
        let mut offset = 0.0;
        let bg_fill = spec.bg_fill;
        if bg_fill != 0 {
            offset = spec.char_height * (spec.box_fill_scale.unwrap_or(DEFAULT_BOX_FILL_SCALE) - 1.0);
            if bg_fill & MTEXT_BG_COLOR != 0 {
                if let Some(c) = spec.bg_fill_color {
                    bg_aci = Some(c);
                }
                if let Some(c) = spec.bg_fill_true_color {
                    bg_aci = None;
                    bg_true = Some(c);
                }
                if bg_fill & MTEXT_BG_CANVAS == MTEXT_BG_CANVAS {
                    bg_aci = None;
                    bg_true = None;
                }
            }
            if bg_fill & MTEXT_TEXT_FRAME != 0 {
                frame = true;
            }
        }
        let mut solid = None;
        if let Some(aci) = bg_aci {
            solid = Some(Attribs { color: aci, ..self.base.clone() });
        } else if let Some(t) = bg_true {
            solid = Some(Attribs { true_color: Some(t), ..self.base.clone() });
        }
        ColumnBackgroundRenderer { frame: self.frame_renderer(), solid, offset, has_text_frame: frame }
    }

    fn color_attribs(&self, ctx: &MTextContext) -> Attribs {
        Attribs {
            layer: self.base.layer.clone(),
            color: ctx.aci,
            true_color: ctx.rgb.map(|c| rgb2int(c) as i64),
        }
    }

    fn word(&mut self, w: &mut World, text: &str, ctx: &MTextContext) -> Res<Id> {
        let line_attribs = self.color_attribs(ctx);
        let style = self.exploded_style(&ctx.font_face);
        let width = (!is_close(ctx.width_factor, 1.0)).then_some(ctx.width_factor);
        let oblique = (ctx.oblique.abs() > 1e-6).then_some(ctx.oblique);
        let renderer = TextRenderer {
            frame: FrameRenderer { attribs: line_attribs.clone(), sink: self.sink.clone() },
            text: text.to_string(),
            text_attribs: line_attribs,
            height: ctx.cap_height,
            style,
            width,
            oblique,
        };
        let r: Renderer = Rc::new(RefCell::new(renderer));
        let width_of_text = self.text_width(text, ctx)?;
        Ok(w.new_text(width_of_text, ctx.cap_height, ctx.align, stroke_of(ctx), Some(r)))
    }

    fn fraction(&mut self, w: &mut World, data: &(String, String, String), ctx: &MTextContext) -> Res<Id> {
        let (upr, lwr, kind) = data;
        if kind.is_empty() {
            return self.word(w, upr, ctx);
        }
        let top = self.word(w, upr, ctx)?;
        let bottom = self.word(w, lwr, ctx)?;
        let stacking = match kind.as_str() {
            "^" => STACK_OVER,
            "#" => STACK_SLANTED,
            _ => STACK_LINE,
        };
        let r: Renderer = Rc::new(RefCell::new(self.frame_renderer()));
        w.new_fraction_cell(top, bottom, stacking, 0, Some(r))
    }

    fn is_autocad_stroke_boundary(tokens: &[(i64, MTextContext, Option<TokData>)], index: usize) -> bool {
        if index == 0 || index + 1 >= tokens.len() {
            return false;
        }
        let (_, ref prev, _) = tokens[index - 1];
        let (_, ref cur, _) = tokens[index];
        let (_, ref next, _) = tokens[index + 1];
        !cur.has_any_stroke() && prev.has_any_stroke() && next.has_any_stroke()
    }

    fn stack_bidi_placeholder(upr: &str, lwr: &str) -> char {
        let combined = format!("{}{}", upr, lwr);
        let mut has_al = false;
        let mut has_r = false;
        let mut has_an = false;
        let mut has_l = false;
        let mut has_en = false;
        for ch in combined.chars() {
            let cls = dxf_textlayout::bidi::bidi_class(ch);
            match cls {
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

    fn autocad_mtext_analysis_text(
        tokens: &[(i64, MTextContext, Option<TokData>)],
    ) -> (String, Vec<(usize, usize)>) {
        let mut pieces: Vec<String> = Vec::new();
        let mut spans: Vec<(usize, usize)> = Vec::new();
        let mut offset: usize = 0;
        for (i, (kind, _, data)) in tokens.iter().enumerate() {
            let piece = match *kind {
                T_SPACE => {
                    if Self::is_autocad_stroke_boundary(tokens, i) { "\u{200E}".to_string() } else { " ".to_string() }
                }
                T_NBSP => "\u{00A0}".to_string(),
                T_TABULATOR => "\t".to_string(),
                T_WORD => match data {
                    Some(TokData::Str(s)) => s.clone(),
                    _ => String::new(),
                },
                T_STACK => match data {
                    Some(TokData::Stack(upr, lwr, t)) => {
                        if t.is_empty() { upr.clone() } else { Self::stack_bidi_placeholder(upr, lwr).to_string() }
                    }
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
        // one-to-one substitution preserves offsets: ASCII digits -> 'A'
        let mapped: String = text
            .chars()
            .map(|ch| if ch.is_ascii_digit() { 'A' } else { ch })
            .collect();
        (mapped, spans)
    }

    fn build_paragraph(
        &mut self,
        w: &mut World,
        tokens: &[(i64, MTextContext, Option<TokData>)],
        ctx: &MTextContext,
        initial_cap_height: f64,
        line_spacing: f64,
        width: f64,
        default_stops: &[(f64, i64)],
    ) -> Res<Id> {
        if tokens.is_empty() {
            return Ok(w.new_empty_paragraph(ctx.cap_height, line_spacing));
        }

        // Scan for RTL (same gate as Python AbstractMTextRenderer._build_paragraph_cells).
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
                    T_SPACE => {
                        let sw = self.space_width(tctx)?;
                        cells.push(w.new_glue_cell(GlueKind::Space, sw, None, None));
                    }
                    T_NBSP => {
                        let sw = self.space_width(tctx)?;
                        cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, sw, None, None));
                    }
                    T_TABULATOR => {
                        let sw = self.space_width(tctx)?;
                        cells.push(w.new_glue_cell(GlueKind::Tabulator, sw, None, None));
                    }
                    T_WORD => {
                        if cells.last().is_some_and(|c| w.is_content_cell(*c)) {
                            cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0)));
                        }
                        if let Some(TokData::Str(s)) = data {
                            cells.push(self.word(w, s, tctx)?);
                        }
                    }
                    T_STACK => {
                        if cells.last().is_some_and(|c| w.is_content_cell(*c)) {
                            cells.push(w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0)));
                        }
                        if let Some(TokData::Stack(a, b, c)) = data {
                            let cell = self.fraction(w, &(a.clone(), b.clone(), c.clone()), tctx)?;
                            cells.push(cell);
                        }
                    }
                    _ => {}
                }
            }
            return self.new_paragraph(w, &cells, ctx, initial_cap_height, line_spacing, width, default_stops, 0);
        }

        let (analysis, spans) = Self::autocad_mtext_analysis_text(tokens);
        let (base_level, levels) = dxf_textlayout::bidi::resolve_levels(&analysis, Some(0));

        let mut cells: Vec<Id> = Vec::new();
        let mut cell_levels: Vec<i32> = Vec::new();

        for (tok_idx, (kind, tctx, data)) in tokens.iter().enumerate() {
            let (start, _end) = spans[tok_idx];
            match *kind {
                T_SPACE => {
                    let sw = self.space_width(tctx)?;
                    let id = w.new_glue_cell(GlueKind::Space, sw, None, None);
                    // Python: next_level from next content token, glue level = min(prev, next)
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
                        // no previous cell; keep default level
                        cell_levels.push(levels.get(start).copied().unwrap_or(base_level));
                    }
                    cells.push(id);
                }
                T_NBSP => {
                    let sw = self.space_width(tctx)?;
                    let id = w.new_glue_cell(GlueKind::NonBreakingSpace, sw, None, None);
                    let lvl = levels.get(start).copied().unwrap_or(base_level);
                    w.set_cell_bidi_level(id, lvl);
                    cells.push(id);
                    cell_levels.push(lvl);
                }
                T_TABULATOR => {
                    let sw = self.space_width(tctx)?;
                    let id = w.new_glue_cell(GlueKind::Tabulator, sw, None, None);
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
                                    let word_id = self.word(w, &sub, tctx)?;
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
                    if let Some(TokData::Stack(upr, lwr, kind)) = data {
                        if kind.is_empty() {
                            // degenerate stack -> word run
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
                                            let word_id = self.word(w, &sub, tctx)?;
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
                                kind.clone(),
                            );
                            let frac_id = self.fraction(w, &cleaned, tctx)?;
                            w.set_cell_bidi_level(frac_id, stack_level);
                            cells.push(frac_id);
                            cell_levels.push(stack_level);
                        }
                    }
                }
                _ => {}
            }
        }

        self.new_paragraph(w, &cells, ctx, initial_cap_height, line_spacing, width, default_stops, base_level)
    }

    fn layout_engine(&mut self, w: &mut World, spec: &Spec) -> Res<Id> {
        self.base = Attribs { true_color: None, ..spec.base.clone() };
        self.ttf = spec.ttf.as_ref().map(|t| TtfSpec { word: t.word.clone(), style: t.style.clone(), paths: t.paths.clone() });
        let initial_cap_height = valid_text_height(spec.char_height);
        let bg: Renderer = Rc::new(RefCell::new(self.bg_renderer(spec)));
        let width = self.defined_width(spec)?;
        let default_stops = make_default_tab_stops(initial_cap_height, width);
        let layout = w.new_layout(Some(width));
        match &spec.columns {
            Some(cols) => {
                for height in column_heights(cols) {
                    w.layout_append_column(layout, Some(cols.width), height, cols.gutter_width, Some(bg.clone()))?;
                }
            }
            None => {
                w.layout_append_column(layout, None, None, 0.0, Some(bg.clone()))?;
            }
        }

        let mut content = spec.content.clone();
        if let Some(cols) = &spec.columns {
            for c in &cols.linked {
                content.push_str(c);
            }
        }
        let mut ctx = self.make_context(spec);
        let (tokens, _) = Parser::with_context(&content, ctx.clone(), false).parse().map_err(|e| e.name().to_string())?;
        let mut para_tokens: Vec<(i64, MTextContext, Option<TokData>)> = Vec::new();
        for (kind, tctx, data) in tokens {
            ctx = tctx.clone();
            match kind {
                T_NEW_PARAGRAPH => {
                    let p = self.build_paragraph(w, &para_tokens, &ctx, initial_cap_height, spec.line_spacing, width, &default_stops)?;
                    w.layout_add_paragraphs(layout, &[p])?;
                    para_tokens.clear();
                }
                T_NEW_COLUMN => {
                    let p = self.build_paragraph(w, &para_tokens, &ctx, initial_cap_height, spec.line_spacing, width, &default_stops)?;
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
            let p = self.build_paragraph(w, &para_tokens, &ctx, initial_cap_height, spec.line_spacing, width, &default_stops)?;
            w.layout_add_paragraphs(layout, &[p])?;
        }
        Ok(layout)
    }

    fn make_context(&self, spec: &Spec) -> MTextContext {
        let mut ctx = MTextContext::new();
        ctx.paragraph.align = match spec.attachment_point {
            2 | 5 | 8 => 3,
            3 | 6 | 9 => 2,
            _ => 1,
        };
        ctx.font_face = spec.font_face.clone();
        ctx.cap_height = valid_text_height(spec.char_height);
        ctx.aci = spec.base.color;
        ctx.width_factor = spec.style_width;
        ctx.oblique = spec.style_oblique;
        ctx.rgb = spec.base.true_color.map(|t| {
            let c = int2rgb(t as u32);
            [c[0] as i64, c[1] as i64, c[2] as i64]
        });
        ctx
    }

    fn defined_width(&mut self, spec: &Spec) -> Res<f64> {
        let width = spec.width.unwrap_or(0.0);
        if width >= 1e-6 {
            return Ok(width);
        }
        // an invalid (0) char_height reads back as the DXF default 2.5
        let cap = if spec.char_height == 0.0 { DEFAULT_CHAR_HEIGHT } else { spec.char_height };
        let style_font = self.ttf.as_ref().map(|t| t.style.clone()).unwrap_or_default();
        if let Some(f) = self.ttf_font(&style_font, cap, spec.style_width)? {
            return Ok(estimate_mtext_content_extents_cached(&spec.content, &f, width, spec.line_spacing)
                .map_err(String::from)?
                .0);
        }
        let font = font_for(cap, spec.style_width);
        Ok(estimate_mtext_content_extents(&spec.content, &font, width, spec.line_spacing).0)
    }

    #[allow(clippy::too_many_arguments)]
    fn new_paragraph(
        &self,
        w: &mut World,
        cells: &[Id],
        ctx: &MTextContext,
        cap_height: f64,
        line_spacing: f64,
        width: f64,
        default_stops: &[(f64, i64)],
        base_bidi_level: i32,
    ) -> Res<Id> {
        let cap_height = valid_text_height(cap_height);
        if cells.is_empty() {
            let para = w.new_empty_paragraph(ctx.cap_height, line_spacing);
            w.set_paragraph_base_bidi_level(para, base_bidi_level);
            return Ok(para);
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
        w.set_paragraph_base_bidi_level(para, base_bidi_level);
        w.append_content(para, cells)?;
        Ok(para)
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

fn make_tab_stops(cap_height: f64, width: f64, tabs: &[TabStop], default_stops: &[(f64, i64)]) -> Res<Vec<(f64, i64)>> {
    let cap_height = valid_text_height(cap_height);
    let mut stops: Vec<(f64, i64)> = Vec::new();
    for stop in tabs {
        let (kind, value) = match stop {
            TabStop::Str(s) => {
                let kind = if s.starts_with('c') { TAB_CENTER } else { TAB_RIGHT };
                let rest: String = s.chars().skip(1).collect();
                (kind, crate::pyutil::float(&rest).ok_or_else(|| "ValueError".to_string())?)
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

fn column_heights(cols: &Columns) -> Vec<Option<f64>> {
    if !cols.heights.is_empty() {
        let mut h: Vec<Option<f64>> = cols.heights.iter().map(|v| Some(*v)).collect();
        if let Some(last) = h.last_mut() {
            *last = None;
        }
        return h;
    }
    let defined = cols.defined_height.abs();
    if defined < 1e-6 {
        return vec![None];
    }
    vec![Some(defined); cols.count.max(0) as usize]
}

/// `MTextExplode(layout).explode(mtext)`: the created entities in creation
/// order plus the required text styles `{name: [family, italic, bold]}`.
pub fn explode(spec: &Value) -> Res<Value> {
    let mut spec = Spec::from_json(spec);
    let mut ex = MTextExplode::new();
    let mut world = World::default();
    // the DXF validator replaces an invalid attachment point by the default
    if !(1..=9).contains(&spec.attachment_point) {
        spec.attachment_point = 1;
    }
    let layout = ex.layout_engine(&mut world, &spec)?;
    world.layout_place(layout, 0.0, 0.0, spec.attachment_point)?;
    let direction = match (spec.text_direction, spec.rotation) {
        (Some(d), _) => d,
        (None, Some(r)) => Ocs::new(spec.extrusion).to_wcs(Vec3::from_deg_angle(r, 1.0)),
        (None, None) => Vec3::from_xyz(1.0, 0.0, 0.0),
    };
    let ucs = Ucs::new(spec.insert, Some(direction), None, Some(spec.extrusion)).map_err(|e| e.name().to_string())?;
    world.render(layout, Some(&ucs.matrix))?;
    let styles: Map<String, Value> = ex
        .required_styles
        .iter()
        .map(|(n, f)| (n.clone(), json!([f.family, f.style.to_lowercase().contains("italic"), f.weight > 400])))
        .collect();
    let entities = ex.sink.borrow().clone();
    Ok(json!({"entities": entities, "styles": Value::Object(styles)}))
}
