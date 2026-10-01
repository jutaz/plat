//! `MultiLeaderMTextBuilder` / `MultiLeaderBlockBuilder` (content part) and
//! `RenderEngine.add_mtext_content` of `src/ezdxf/render/mleader.py`
//! (upstream test_713 / test_714).
//!
//! The connection box of MTEXT content uses `estimate_mtext_extents` for the
//! `*monospace` font (the only font ezdxf measures without font files); other
//! fonts and inline formatting codes (`mtext_size` layout engine) return
//! `Unsupported` when the metrics are needed. BLOCK content uses the extents
//! of the block definition (`ezdxf.bbox.extents`).

use crate::{block_apply_conversion_factor, mtext_apply_conversion_factor, set_scale};
use dxf_doc::mleader::{BlockData, Context, MTextData};
use dxf_fonts::fonts::{MonospaceFont, DESCENDER_FACTOR, X_HEIGHT_FACTOR};
use dxf_math::{Matrix44, Vec3};
use dxf_tools::texthelp::{escape_dxf_line_endings, fast_plain_mtext, has_inline_formatting_codes, leading};
use serde_json::{json, Value};

pub type Res<T> = Result<T, String>;

const BY_LAYER_RAW_VALUE: i64 = -1073741824;
const BY_BLOCK_RAW_VALUE: i64 = -1056964608;
const COLOR_TYPE_BY_LAYER: i64 = 0xC0;
const COLOR_TYPE_BY_BLOCK: i64 = 0xC1;
const COLOR_TYPE_RGB: i64 = 0xC2;
const COLOR_TYPE_ACI: i64 = 0xC3;
const COLOR_TYPE_WINDOW_BG: i64 = 0xC8;
const BYLAYER: i64 = 256;
const UNDERLINE_DISTANCE_FACTOR: f64 = 0.20;
const DEFAULT_TEXT_ATTACHMENT_POINT: i64 = 1;
const MONOSPACE: &str = "*monospace";
const DEFAULT_TTF: &str = "DejaVuSans.ttf";
const SAFETY_FACTOR: f64 = 1.01;
const BLOCK_ALIGN_CENTER_EXTENTS: i64 = 0;
const BLOCK_ALIGN_INSERTION_POINT: i64 = 1;

#[derive(Clone, Debug)]
pub enum Color {
    Aci(i64),
    Rgb(i64),
}

pub fn encode_raw_color(color: &Color) -> Res<i64> {
    match color {
        Color::Aci(0) => Ok(BY_BLOCK_RAW_VALUE),
        Color::Aci(BYLAYER) => Ok(BY_LAYER_RAW_VALUE),
        Color::Aci(v) if *v > 0 && *v < 256 => Ok((-((-(COLOR_TYPE_ACI << 24)) & 0xFFFF_FFFF)) | v),
        Color::Aci(_) => Err("ValueError".into()),
        Color::Rgb(rgb) => Ok(-((-((COLOR_TYPE_RGB << 24) + rgb)) & 0xFFFF_FFFF)),
    }
}

/// `decode_raw_color_int`: (type, value) or ValueError.
pub fn decode_raw_color_int(value: i64) -> Res<(i64, i64)> {
    let flags = (value >> 24) & 0xFF;
    match flags {
        COLOR_TYPE_BY_BLOCK => Ok((flags, 0)),
        COLOR_TYPE_BY_LAYER => Ok((flags, BYLAYER)),
        COLOR_TYPE_ACI => Ok((flags, value & 0xFF)),
        COLOR_TYPE_RGB => Ok((flags, value & 0xFF_FFFF)),
        COLOR_TYPE_WINDOW_BG => Ok((flags, 0)),
        _ => Err("ValueError".into()),
    }
}

fn is_aci_type(t: i64) -> bool {
    t == COLOR_TYPE_BY_BLOCK || t == COLOR_TYPE_BY_LAYER || t == COLOR_TYPE_ACI
}

pub fn decode_raw_color(value: i64) -> Res<(i64, Option<i64>)> {
    let (t, c) = decode_raw_color_int(value)?;
    if is_aci_type(t) {
        Ok((c, None))
    } else if t == COLOR_TYPE_RGB {
        Ok((0, Some(c)))
    } else {
        Ok((0, None))
    }
}

#[derive(Clone, Debug)]
pub struct Style {
    pub char_height: f64,
    pub landing_gap_size: f64,
    pub default_text_content: String,
    pub text_style_handle: String,
    pub text_color: i64,
    pub text_left_attachment_type: i64,
    pub text_right_attachment_type: i64,
    pub text_top_attachment_type: i64,
    pub text_bottom_attachment_type: i64,
    pub scale: f64,
    pub dogleg_length: f64,
    pub block_scale_vector: [f64; 3],
    pub block_rotation: f64,
    pub block_color: i64,
    pub block_connection_type: i64,
    pub block_record_handle: Option<String>,
}

/// Text style data needed by `Textstyle.make_font`.
#[derive(Clone, Debug)]
pub struct StyleFont {
    pub handle: String,
    pub name: String,
    pub font: String,
    pub height: f64,
    pub width: f64,
}

/// A block layout: its BLOCK_RECORD handle, base point and entity specs.
#[derive(Clone, Debug)]
pub struct BlockDef {
    pub name: String,
    pub handle: String,
    pub base_point: [f64; 3],
    pub entities: Vec<Value>,
}

/// `estimate_mtext_content_extents` for a font given by its measurements.
pub fn estimate_mtext_content_extents(
    content: &str,
    font: &MonospaceFont,
    column_width: f64,
    line_spacing_factor: f64,
) -> (f64, f64) {
    let mut max_width = 0.0_f64;
    let mut height = 0.0;
    let cap_height = font.measurements.cap_height;
    let has_column_width = column_width > 0.0;
    let lines = fast_plain_mtext(content, true);
    if lines.iter().any(|l| !l.is_empty()) {
        let mut line_count: i64 = 0;
        for line in &lines {
            let mut line_width = font.text_width(line);
            if line_width == 0.0 && !line.is_empty() {
                line_width = line.chars().count() as f64 * font.space_width();
            }
            if has_column_width {
                line_count += (line_width / column_width).ceil() as i64;
                line_width = line_width.min(column_width);
            } else {
                line_count += 1;
            }
            max_width = max_width.max(line_width);
        }
        let spacing = leading(cap_height, line_spacing_factor) - cap_height;
        height = cap_height * line_count as f64 + spacing * (line_count - 1) as f64;
    }
    (max_width * SAFETY_FACTOR, height)
}

fn rotate_z(v: [f64; 3], angle: f64) -> [f64; 3] {
    let r = Vec3::from_angle(v[1].atan2(v[0]) + angle, v[0].hypot(v[1]));
    [r.x, r.y, v[2]]
}

#[derive(Clone, Debug)]
pub struct Builder {
    pub style_fonts: Vec<StyleFont>,
    pub blocks: Vec<BlockDef>,
    pub block_record_handle: Option<String>,
    pub block_color: i64,
    pub block_scale_vector: [f64; 3],
    pub block_connection_type: i64,
    pub style: Style,
    pub text_color: i64,
    pub text_style_handle: String,
    pub text_attachment_point: i64,
    pub scale: f64,
    pub dogleg_length: f64,
    pub content_type: i64,
    pub layer: String,
    pub ctx: Context,
    pub mtext_content: bool,
}

impl Builder {
    pub fn new(style: Style, mtext_content: bool) -> Res<Self> {
        let mut ctx = Context::default();
        ctx.char_height = style.char_height;
        ctx.landing_gap_size = style.landing_gap_size;
        let mut b = Builder {
            style_fonts: Vec::new(),
            blocks: Vec::new(),
            block_record_handle: style.block_record_handle.clone(),
            block_color: style.block_color,
            block_scale_vector: style.block_scale_vector,
            block_connection_type: style.block_connection_type,
            text_color: style.text_color,
            text_style_handle: style.text_style_handle.clone(),
            text_attachment_point: DEFAULT_TEXT_ATTACHMENT_POINT,
            scale: style.scale,
            dogleg_length: style.dogleg_length,
            content_type: 0,
            layer: "0".into(),
            ctx,
            style,
            mtext_content,
        };
        set_scale(&mut b.ctx, b.scale).map_err(str::to_string)?;
        b.init_content();
        b.ctx.landing_gap_size = b.style.landing_gap_size;
        Ok(b)
    }

    fn init_content(&mut self) {
        if self.mtext_content {
            self.content_type = 2;
            self.ctx.block = None;
            self.ctx.mtext = Some(MTextData {
                default_content: self.style.default_text_content.clone(),
                style_handle: self.text_style_handle.clone(),
                color: self.text_color,
                alignment: self.text_attachment_point,
                ..MTextData::default()
            });
        } else {
            self.content_type = 1;
            self.ctx.mtext = None;
            let s = &self.style;
            self.ctx.block = Some(BlockData {
                block_record_handle: self.block_record_handle.clone(),
                scale: [
                    self.block_scale_vector[0] * self.ctx.scale,
                    self.block_scale_vector[1] * self.ctx.scale,
                    self.block_scale_vector[2] * self.ctx.scale,
                ],
                rotation: Some(s.block_rotation),
                color: self.block_color,
                ..BlockData::default()
            });
        }
    }

    pub fn set_content(
        &mut self,
        content: &str,
        color: Option<Color>,
        char_height: f64,
        alignment: i64,
        style_handle: Option<String>,
    ) -> Res<()> {
        if let Some(c) = color {
            self.text_color = encode_raw_color(&c)?;
        }
        self.text_attachment_point = alignment;
        self.init_content();
        self.ctx.mtext.as_mut().ok_or("AssertionError")?.default_content = escape_dxf_line_endings(content);
        if char_height != 0.0 {
            self.ctx.char_height = char_height * self.scale;
        }
        if let Some(handle) = style_handle {
            self.text_style_handle = handle.clone();
            self.ctx.mtext.as_mut().ok_or("AssertionError")?.style_handle = handle;
        }
        Ok(())
    }

    pub fn set_overall_scaling(&mut self, scale: f64) -> Res<()> {
        if scale <= 0.0 {
            return Err("ValueError".into());
        }
        let conversion = if self.scale == 0.0 { scale } else { scale / self.scale };
        self.scale = scale;
        self.dogleg_length *= conversion;
        set_scale(&mut self.ctx, scale).map_err(str::to_string)?;
        if let Some(mtext) = self.ctx.mtext.as_mut() {
            mtext_apply_conversion_factor(mtext, conversion);
        } else if let Some(block) = self.ctx.block.as_mut() {
            block_apply_conversion_factor(block, conversion);
        }
        Ok(())
    }

    pub fn set_block_content(&mut self, name: &str, color: Option<Color>, scale: f64, alignment: i64) -> Res<()> {
        if alignment != BLOCK_ALIGN_CENTER_EXTENTS && alignment != BLOCK_ALIGN_INSERTION_POINT {
            return Err("ValueError".into());
        }
        let def = self.blocks.iter().find(|d| d.name == name).ok_or("ValueError")?;
        let handle = def.handle.clone();
        self.block_record_handle = Some(handle);
        self.block_color = encode_raw_color(&color.unwrap_or(Color::Aci(0)))?;
        self.block_scale_vector = [scale, scale, scale];
        self.block_connection_type = alignment;
        self.init_content();
        Ok(())
    }

    fn mtext_extents(&self) -> Res<(f64, f64)> {
        let mtext = self.ctx.mtext.as_ref().ok_or("AssertionError")?;
        if has_inline_formatting_codes(&mtext.default_content) {
            return Err("Unsupported".into());
        }
        let sf = self
            .style_fonts
            .iter()
            .find(|s| s.handle == mtext.style_handle)
            .or_else(|| self.style_fonts.iter().find(|s| s.name == "Standard"))
            .ok_or("Unsupported")?;
        let font_name = if sf.font.is_empty() { DEFAULT_TTF } else { sf.font.as_str() };
        if font_name != MONOSPACE {
            return Err("Unsupported".into());
        }
        let mut cap_height = self.ctx.char_height;
        if cap_height == 0.0 {
            cap_height = sf.height;
        }
        if cap_height == 0.0 {
            cap_height = 1.0;
        }
        let font = MonospaceFont::new(cap_height, sf.width, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR);
        let width = mtext.width * self.ctx.scale;
        Ok(estimate_mtext_content_extents(&mtext.default_content, &font, width, mtext.line_spacing_factor))
    }

    /// Left connection point in build UCS (`_build_connection_box().left`).
    fn mtext_left_connection(&self) -> Res<(f64, f64)> {
        let mtext = self.ctx.mtext.as_ref().ok_or("AssertionError")?;
        let attachment = self.ctx.left_attachment;
        if !(-1..=8).contains(&attachment) {
            return Err("ValueError".into());
        }
        let ch = self.ctx.char_height;
        let gap = self.ctx.landing_gap_size;
        let underline = ch * UNDERLINE_DISTANCE_FACTOR;
        let need_width = mtext.alignment == 2 || mtext.alignment == 3;
        let need_height = matches!(attachment, 2..=5);
        let (width, height) = if need_width || need_height { self.mtext_extents()? } else { (0.0, 0.0) };
        let x = match mtext.alignment {
            2 => -width * 0.5 - gap,
            3 => -width - gap,
            _ => -gap,
        };
        let y = match attachment {
            1 => -ch * 0.5,
            2 => -height * 0.5,
            3 => -height + ch * 0.5,
            4 | 5 => -height - underline,
            6..=8 => -ch - underline,
            _ => 0.0,
        };
        Ok((x, y))
    }

    fn block_left_connection(&mut self) -> Res<(f64, f64)> {
        let block = self.ctx.block.as_ref().ok_or("AssertionError")?;
        let handle = block.block_record_handle.as_deref().ok_or("ValueError")?;
        let def = self.blocks.iter().find(|d| d.handle == handle).ok_or("ValueError")?;
        let (sx, sy) = (block.scale[0], block.scale[1]);
        let extents = block_extents(def, &self.blocks)?;
        let size = extents.size();
        let center = extents.center();
        let width2 = size[0] * 0.5 * sx;
        let base_x = def.base_point[0] * sx;
        let base_y = def.base_point[1] * sy;
        let mut center_x = center[0] * sx - base_x;
        let mut center_y = center[1] * sy - base_y;
        if self.block_connection_type == BLOCK_ALIGN_CENTER_EXTENTS {
            let block = self.ctx.block.as_mut().ok_or("AssertionError")?;
            block.insert = [-center_x, -center_y, 0.0];
            center_x = 0.0;
            center_y = 0.0;
        }
        Ok((center_x - width2, center_y))
    }

    pub fn build(&mut self, insert: (f64, f64), rotation_deg: f64) -> Res<()> {
        let rotation = rotation_deg.to_radians();
        let m = Matrix44::z_rotate(rotation);
        let left = if self.mtext_content { self.mtext_left_connection()? } else { self.block_left_connection()? };
        if let Some(mtext) = self.ctx.mtext.as_mut() {
            mtext.extrusion = [0.0, 0.0, 1.0];
            mtext.insert = [insert.0, insert.1, 0.0];
            let d = Vec3::from_angle(rotation, 1.0);
            mtext.text_direction = [d.x, d.y, d.z];
            mtext.rotation = rotation;
        }
        if let Some(block) = self.ctx.block.as_mut() {
            let r = rotate_z(block.insert, rotation);
            block.extrusion = [0.0, 0.0, 1.0];
            block.insert = [r[0] + insert.0, r[1] + insert.1, r[2] + 0.0];
            block.rotation = Some(rotation);
        }
        let p = m.transform(left.0, left.1, 0.0);
        self.ctx.base_point = [p[0] + insert.0, p[1] + insert.1, p[2]];
        self.ctx.leaders.clear();
        Ok(())
    }
}

/// `MultiLeaderBlockBuilder.extents`: ATTDEF entities are ignored, an empty
/// block has the extents of the origin.
fn block_extents(def: &BlockDef, all: &[BlockDef]) -> Res<dxf_math::bbox::BBox> {
    use dxf_math::bbox::BBox;
    let ents: Vec<&Value> = def.entities.iter().filter(|e| e["type"] != "ATTDEF").collect();
    let blocks: serde_json::Map<String, Value> = all
        .iter()
        .map(|d| (d.name.clone(), json!({"base_point": d.base_point, "entities": d.entities})))
        .collect();
    let case = json!({"ty": "extents", "entities": ents, "blocks": blocks});
    let out = dxf_entity::extents::run(&case);
    if let Some(e) = out["value"]["error"].as_str() {
        return Err(e.to_string());
    }
    let ok = &out["value"]["ok"];
    let pt = |v: &Value| -> [f64; 3] { [v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0), v[2].as_f64().unwrap_or(0.0)] };
    if ok.is_null() {
        return Ok(BBox::new(3, &[[0.0, 0.0, 0.0]]));
    }
    Ok(BBox::new(3, &[pt(&ok[0]), pt(&ok[1])]))
}

pub fn set_connection_types(b: &mut Builder, left: i64, right: i64, top: i64, bottom: i64) {
    let s = &b.style;
    b.ctx.left_attachment = if left == -1 { s.text_left_attachment_type } else { left };
    b.ctx.right_attachment = if right == -1 { s.text_right_attachment_type } else { right };
    b.ctx.top_attachment = if top == 0 { s.text_top_attachment_type } else { top };
    b.ctx.bottom_attachment = if bottom == 0 { s.text_bottom_attachment_type } else { bottom };
}

/// Attributes of the MTEXT entity made by `make_mtext`, as ordered pairs.
pub fn make_mtext(b: &Builder, styles: &[(String, String)]) -> Res<serde_json::Value> {
    use serde_json::json;
    let data = b.ctx.mtext.as_ref().ok_or("TypeError")?;
    let scale = b.ctx.scale;
    let (aci, true_color) = decode_raw_color(data.color)?;
    let name = styles
        .iter()
        .find(|(h, _)| *h == data.style_handle)
        .or_else(|| styles.iter().find(|(_, n)| n == "Standard"))
        .map(|(_, n)| n.clone())
        .ok_or("AssertionError")?;
    let z = Vec3::from_xyz(0.0, 0.0, 1.0);
    let e = Vec3::from_xyz(data.extrusion[0], data.extrusion[1], data.extrusion[2]);
    let close = e.isclose(z, 1e-9, 1e-12);
    let mut out = json!({
        "layer": b.layer, "char_height": b.ctx.char_height, "text": data.default_content,
        "color": aci, "insert": data.insert, "style": name,
        "text_direction": data.text_direction, "width": data.width * scale,
        "line_spacing_factor": data.line_spacing_factor,
        "line_spacing_style": data.line_spacing_style,
        "flow_direction": data.flow_direction, "attachment_point": data.alignment,
    });
    if let Some(tc) = true_color {
        out["true_color"] = json!(tc);
    }
    if !close {
        out["extrusion"] = json!(data.extrusion);
    }
    if data.has_bg_fill != 0 {
        let (t, c) = decode_raw_color_int(data.bg_color)?;
        out["box_fill_scale"] = json!(data.bg_scale_factor);
        out["bg_fill"] = json!(1);
        out["bg_fill_color"] = json!(0);
        out["bg_fill_transparency"] = json!(data.bg_transparency);
        if is_aci_type(t) {
            out["bg_fill_color"] = json!(c);
        } else if t == COLOR_TYPE_RGB {
            out["bg_fill_true_color"] = json!(c);
        }
        if data.use_window_bg_color != 0 || t == COLOR_TYPE_WINDOW_BG {
            out["bg_fill"] = json!(3);
        }
    }
    Ok(out)
}
