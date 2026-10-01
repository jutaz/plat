//! `MultiLeaderMTextBuilder` / `MultiLeaderBlockBuilder` (content part) and
//! `RenderEngine.add_mtext_content` of `src/ezdxf/render/mleader.py`
//! (upstream test_713 / test_714).
//!
//! The connection box is only computed for the sides that need no font
//! metrics (left attachment, left aligned text); everything else returns
//! `Unsupported`.

use crate::{block_apply_conversion_factor, mtext_apply_conversion_factor, set_scale};
use dxf_doc::mleader::{BlockData, Context, MTextData};
use dxf_math::{Matrix44, Vec3};
use dxf_tools::texthelp::escape_dxf_line_endings;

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

#[derive(Clone, Debug)]
pub struct Builder {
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
                block_record_handle: s.block_record_handle.clone(),
                scale: [
                    s.block_scale_vector[0] * self.ctx.scale,
                    s.block_scale_vector[1] * self.ctx.scale,
                    s.block_scale_vector[2] * self.ctx.scale,
                ],
                rotation: Some(s.block_rotation),
                color: s.block_color,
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

    /// Left connection point in build UCS (`_build_connection_box().left`).
    fn left_connection(&self) -> Res<(f64, f64)> {
        let mtext = self.ctx.mtext.as_ref().ok_or("AssertionError")?;
        if mtext.alignment != 1 {
            return Err("Unsupported".into());
        }
        let ch = self.ctx.char_height;
        let underline = ch * UNDERLINE_DISTANCE_FACTOR;
        let y = match self.ctx.left_attachment {
            0 => 0.0,
            1 => -ch * 0.5,
            6 | 7 | 8 => -ch - underline,
            _ => return Err("Unsupported".into()),
        };
        Ok((-self.ctx.landing_gap_size, y))
    }

    pub fn build(&mut self, insert: (f64, f64), rotation_deg: f64) -> Res<()> {
        let rotation = rotation_deg.to_radians();
        let left = if self.mtext_content {
            self.left_connection()?
        } else {
            return Err("Unsupported".into());
        };
        let m = Matrix44::z_rotate(rotation);
        if let Some(mtext) = self.ctx.mtext.as_mut() {
            mtext.extrusion = [0.0, 0.0, 1.0];
            mtext.insert = [insert.0, insert.1, 0.0];
            let d = Vec3::from_angle(rotation, 1.0);
            mtext.text_direction = [d.x, d.y, d.z];
            mtext.rotation = rotation;
        }
        let p = m.transform(left.0, left.1, 0.0);
        self.ctx.base_point = [p[0] + insert.0, p[1] + insert.1, p[2]];
        self.ctx.leaders.clear();
        Ok(())
    }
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
