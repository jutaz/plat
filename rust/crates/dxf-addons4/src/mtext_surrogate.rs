//! Port of `ezdxf.addons.mtextsurrogate.MTextSurrogate`.
//!
//! `render` yields the DXF attribute sets of the TEXT entities it would add to a
//! layout (entity creation itself belongs to the document layer).

use crate::pyutil::Err;
use dxf_math::Vec3;
use dxf_render::mesh::round_vec;

pub const BYLAYER: i64 = 256;
pub const MIRROR_Y: i64 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    TopLeft = 1,
    TopCenter,
    TopRight,
    MiddleLeft,
    MiddleCenter,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl Align {
    pub fn from_int(v: i64) -> Option<Align> {
        use Align::*;
        Some(match v {
            1 => TopLeft,
            2 => TopCenter,
            3 => TopRight,
            4 => MiddleLeft,
            5 => MiddleCenter,
            6 => MiddleRight,
            7 => BottomLeft,
            8 => BottomCenter,
            9 => BottomRight,
            _ => return None,
        })
    }

    fn is_top(self) -> bool {
        matches!(self, Align::TopLeft | Align::TopRight | Align::TopCenter)
    }

    fn is_middle(self) -> bool {
        matches!(self, Align::MiddleLeft | Align::MiddleCenter | Align::MiddleRight)
    }

    /// `MAP_MTEXT_ALIGN_TO_FLAGS`: (halign, valign)
    pub fn flags(self) -> (i64, i64) {
        let n = self as i64 - 1;
        let valign = [3, 2, 1][(n / 3) as usize];
        (n % 3, valign)
    }
}

#[derive(Clone, Debug)]
pub struct TextAttribs {
    pub text: String,
    pub insert: Vec3,
    pub align_point: Vec3,
    pub layer: String,
    pub color: i64,
    pub style: String,
    pub height: f64,
    pub width: f64,
    pub text_generation_flag: i64,
    pub rotation: f64,
    pub oblique: f64,
    pub halign: i64,
    pub valign: i64,
}

#[derive(Clone, Debug)]
pub struct MTextSurrogate {
    pub content: Vec<String>,
    pub insert: Vec3,
    pub line_spacing: f64,
    pub align: Align,
    pub char_height: f64,
    pub style: String,
    pub oblique: f64,
    pub rotation: f64,
    pub width_factor: f64,
    pub mirror: i64,
    pub layer: String,
    pub color: i64,
}

impl MTextSurrogate {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        text: &str,
        insert: Vec3,
        line_spacing: f64,
        align: Align,
        char_height: f64,
        style: &str,
        oblique: f64,
        rotation: f64,
        width_factor: f64,
        mirror: i64,
        layer: &str,
        color: i64,
    ) -> Self {
        Self {
            content: text.split('\n').map(String::from).collect(),
            insert,
            line_spacing,
            align,
            char_height,
            style: style.into(),
            oblique,
            rotation,
            width_factor,
            mirror,
            layer: layer.into(),
            color,
        }
    }

    pub fn line_height(&self) -> f64 {
        self.char_height * self.line_spacing
    }

    /// Mutates `content` like the oracle (reverses it for MIRROR_Y on every call).
    pub fn render(&mut self) -> Vec<TextAttribs> {
        let mut out = vec![];
        if self.content.len() > 1 {
            if self.mirror & MIRROR_Y != 0 {
                self.content.reverse();
            }
            for (n, text) in self.content.iter().enumerate() {
                let ap = self.get_align_point(n);
                out.push(self.attribs(text, ap, ap));
            }
        } else if self.content.len() == 1 {
            out.push(self.attribs(&self.content[0], self.insert, self.insert));
        }
        out
    }

    fn get_align_point(&self, line_number: usize) -> Vec3 {
        let x = self.insert.x;
        let mut y = self.insert.y;
        let z = self.insert.z;
        let ln = line_number as f64;
        if self.align.is_top() {
            y -= ln * self.line_height();
        } else if self.align.is_middle() {
            let y0 = ln * self.line_height();
            let full_height = (self.content.len() - 1) as f64 * self.line_height();
            y += (full_height / 2.0) - y0;
        } else {
            y += (self.content.len() - 1 - line_number) as f64 * self.line_height();
        }
        self.rotate(Vec3::from_xyz(x, y, z))
    }

    fn rotate(&self, p: Vec3) -> Vec3 {
        let dx = p.x - self.insert.x;
        let dy = p.y - self.insert.y;
        let beta = self.rotation.to_radians();
        let x = self.insert.x + dx * beta.cos() - dy * beta.sin();
        let y = self.insert.y + dy * beta.cos() + dx * beta.sin();
        let r = round_vec(Vec3::from_xyz(x, y, 0.0), 6);
        Vec3::from_xyz(r.x, r.y, p.z)
    }

    fn attribs(&self, text: &str, insert: Vec3, align_point: Vec3) -> TextAttribs {
        let (halign, valign) = self.align.flags();
        TextAttribs {
            text: text.into(),
            insert,
            align_point,
            layer: self.layer.clone(),
            color: self.color,
            style: self.style.clone(),
            height: self.char_height,
            width: self.width_factor,
            text_generation_flag: self.mirror,
            rotation: self.rotation,
            oblique: self.oblique,
            halign,
            valign,
        }
    }

    /// `mtext[name]`: only the plain data attributes (JSON representable).
    pub fn get_attr(&self, name: &str) -> Result<serde_json::Value, Err> {
        use serde_json::json;
        Ok(match name {
            "content" => json!(self.content),
            "insert" => json!([self.insert.x, self.insert.y, self.insert.z]),
            "line_spacing" => json!(self.line_spacing),
            "align" => json!(self.align as i64),
            "char_height" => json!(self.char_height),
            "style" => json!(self.style),
            "oblique" => json!(self.oblique),
            "rotation" => json!(self.rotation),
            "width_factor" => json!(self.width_factor),
            "mirror" => json!(self.mirror),
            "layer" => json!(self.layer),
            "color" => json!(self.color),
            "line_height" => json!(self.line_height()),
            _ => return Err("KeyError"),
        })
    }

    pub fn set_attr(&mut self, name: &str, v: &serde_json::Value) -> Result<(), Err> {
        match name {
            "line_spacing" => self.line_spacing = v.as_f64().unwrap(),
            "char_height" => self.char_height = v.as_f64().unwrap(),
            "style" => self.style = v.as_str().unwrap().into(),
            "oblique" => self.oblique = v.as_f64().unwrap(),
            "rotation" => self.rotation = v.as_f64().unwrap(),
            "width_factor" => self.width_factor = v.as_f64().unwrap(),
            "mirror" => self.mirror = v.as_i64().unwrap(),
            "layer" => self.layer = v.as_str().unwrap().into(),
            "color" => self.color = v.as_i64().unwrap(),
            "insert" => {
                let a = v.as_array().unwrap();
                self.insert = Vec3::from_xyz(a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap());
            }
            "content" => self.content = v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().into()).collect(),
            "align" => self.align = Align::from_int(v.as_i64().unwrap()).ok_or("ValueError")?,
            "line_height" => return Err("AttributeError"),
            _ => return Err("KeyError"),
        }
        Ok(())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.get_attr(name).is_ok()
    }
}
