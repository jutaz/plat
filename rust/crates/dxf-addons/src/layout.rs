//! Port of the pure number logic of `addons/drawing/layout.py`.

use dxf_math::Matrix44;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutError {
    Value,
}

impl LayoutError {
    pub fn name(self) -> &'static str {
        "ValueError"
    }
}

/// `Units` enum values: inch=1, px=2, pt=3, mm=4, cm=5.
pub fn to_mm_factor(units: i64) -> f64 {
    match units {
        1 => 25.4,
        2 => 25.4 / 96.0,
        3 => 25.4 / 72.0,
        5 => 10.0,
        _ => 1.0,
    }
}

pub const MM: i64 = 4;

pub const PAGE_SIZES: [(&str, f64, f64, i64); 16] = [
    ("ISO A0", 1189.0, 841.0, 4),
    ("ISO A1", 841.0, 594.0, 4),
    ("ISO A2", 594.0, 420.0, 4),
    ("ISO A3", 420.0, 297.0, 4),
    ("ISO A4", 297.0, 210.0, 4),
    ("ANSI A", 11.0, 8.5, 1),
    ("ANSI B", 17.0, 11.0, 1),
    ("ANSI C", 22.0, 17.0, 1),
    ("ANSI D", 34.0, 22.0, 1),
    ("ANSI E", 44.0, 34.0, 1),
    ("ARCH C", 24.0, 18.0, 1),
    ("ARCH D", 36.0, 24.0, 1),
    ("ARCH E", 48.0, 36.0, 1),
    ("ARCH E1", 42.0, 30.0, 1),
    ("Letter", 11.0, 8.5, 1),
    ("Legal", 14.0, 8.5, 1),
];

/// Python `round(x, 1)`: correctly rounded on the exact decimal value.
pub fn round1(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{:.1}", x).parse().unwrap_or(x)
}

/// top, right, bottom, left
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Margins {
    pub fn all2(top_bottom: f64, left_right: f64) -> Margins {
        Margins { top: top_bottom, right: left_right, bottom: top_bottom, left: left_right }
    }

    pub fn scale(&self, f: f64) -> Margins {
        Margins { top: self.top * f, right: self.right * f, bottom: self.bottom * f, left: self.left * f }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Page {
    pub width: f64,
    pub height: f64,
    pub units: i64,
    pub margins: Margins,
    pub max_width: f64,
    pub max_height: f64,
}

impl Page {
    pub fn to_mm_factor(&self) -> f64 {
        to_mm_factor(self.units)
    }
    pub fn width_in_mm(&self) -> f64 {
        round1(self.width * self.to_mm_factor())
    }
    pub fn max_width_in_mm(&self) -> f64 {
        round1(self.max_width * self.to_mm_factor())
    }
    pub fn height_in_mm(&self) -> f64 {
        round1(self.height * self.to_mm_factor())
    }
    pub fn max_height_in_mm(&self) -> f64 {
        round1(self.max_height * self.to_mm_factor())
    }
    pub fn margins_in_mm(&self) -> Margins {
        self.margins.scale(self.to_mm_factor())
    }
    pub fn is_landscape(&self) -> bool {
        self.width > self.height
    }
    pub fn is_portrait(&self) -> bool {
        self.width <= self.height
    }
    pub fn to_landscape(&mut self) {
        if self.is_portrait() {
            std::mem::swap(&mut self.width, &mut self.height);
        }
    }
    pub fn to_portrait(&mut self) {
        if self.is_landscape() {
            std::mem::swap(&mut self.width, &mut self.height);
        }
    }

    /// (bottom_left, top_right) in mm.
    pub fn get_margin_rect(&self, top_origin: bool) -> ((f64, f64), (f64, f64)) {
        let m = self.margins_in_mm();
        let right_margin = self.width_in_mm() - m.right;
        let page_height = self.height_in_mm();
        if top_origin {
            ((m.left, m.top), (right_margin, page_height - m.bottom))
        } else {
            ((m.left, m.bottom), (right_margin, page_height - m.top))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub content_rotation: i64,
    pub fit_page: bool,
    pub scale: f64,
    pub page_alignment: i64,
    pub output_coordinate_space: f64,
}

impl Settings {
    pub fn new(
        content_rotation: i64,
        fit_page: bool,
        scale: f64,
        page_alignment: i64,
        output_coordinate_space: f64,
    ) -> Result<Settings, LayoutError> {
        if ![0, 90, 180, 270].contains(&content_rotation) {
            return Err(LayoutError::Value);
        }
        Ok(Settings { content_rotation, fit_page, scale, page_alignment, output_coordinate_space })
    }

    pub fn page_output_scale_factor(&self, page: &Page) -> f64 {
        let d = page.width_in_mm().max(page.height_in_mm());
        if d == 0.0 {
            return 1.0;
        }
        self.output_coordinate_space / d
    }
}

pub fn limit_page_size(mut width: f64, mut height: f64, max_width: f64, max_height: f64) -> (f64, f64) {
    if height == 0.0 {
        return (width, height);
    }
    let ar = width / height;
    if max_height != 0.0 {
        height = max_height.min(height);
        width = height * ar;
    }
    if max_width != 0.0 && width > max_width {
        width = max_width.min(width);
        height = width / ar;
    }
    (width, height)
}

pub fn final_page_size(content: (f64, f64), page: &Page, settings: &Settings) -> Page {
    let scale = settings.scale;
    let mut width = page.width_in_mm();
    let mut height = page.height_in_mm();
    let m = page.margins_in_mm();
    if width == 0.0 {
        width = scale * content.0 + m.left + m.right;
    }
    if height == 0.0 {
        height = scale * content.1 + m.top + m.bottom;
    }
    let (w, h) = limit_page_size(width, height, page.max_width_in_mm(), page.max_height_in_mm());
    Page { width: round1(w), height: round1(h), units: MM, margins: m, max_width: 0.0, max_height: 0.0 }
}

pub fn fit_to_page(content_mm: (f64, f64), page: &Page) -> f64 {
    let m = page.margins_in_mm();
    if content_mm.0 == 0.0 || content_mm.1 == 0.0 {
        return 1.0;
    }
    let sx = (page.width_in_mm() - m.left - m.right) / content_mm.0;
    let sy = (page.height_in_mm() - m.top - m.bottom) / content_mm.1;
    // Python `min(sx, sy)`: returns sy only if sy < sx.
    if sy < sx {
        sy
    } else {
        sx
    }
}

fn in_set(a: i64, set: [i64; 3]) -> bool {
    set.contains(&a)
}

pub fn is_left_aligned(a: i64) -> bool {
    in_set(a, [1, 4, 7])
}
pub fn is_center_aligned(a: i64) -> bool {
    in_set(a, [2, 5, 8])
}
pub fn is_right_aligned(a: i64) -> bool {
    in_set(a, [3, 6, 9])
}
pub fn is_top_aligned(a: i64) -> bool {
    in_set(a, [1, 2, 3])
}
pub fn is_middle_aligned(a: i64) -> bool {
    in_set(a, [4, 5, 6])
}
pub fn is_bottom_aligned(a: i64) -> bool {
    in_set(a, [7, 8, 9])
}

/// `bbox` = (extmin, extmax) of a non-empty 2D box.
#[allow(clippy::too_many_arguments)]
pub fn placement_matrix(
    bbox: ((f64, f64), (f64, f64)),
    mut sx: f64,
    mut sy: f64,
    rotation: f64,
    page: &Page,
    output_coordinate_space: f64,
    page_alignment: i64,
    top_origin: bool,
) -> Matrix44 {
    let d = page.width_in_mm().max(page.height_in_mm());
    let scale_mm_to_vb = if d == 0.0 { 1.0 } else { output_coordinate_space / d };
    let margins = page.margins_in_mm();

    if sx.abs() < 1e-9 {
        sx = 1.0;
    }
    if sy.abs() < 1e-9 {
        sy = 1.0;
    }
    let mut m = Matrix44::scale(sx, Some(sy), Some(1.0));
    if rotation != 0.0 {
        m = m.mul(Matrix44::z_rotate(rotation * (std::f64::consts::PI / 180.0)));
    }

    let ((x0, y0), (x1, y1)) = bbox;
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    let t: Vec<[f64; 3]> = corners.iter().map(|c| m.transform(c.0, c.1, 0.0)).collect();
    let min_x = t.iter().fold(f64::INFINITY, |a, p| a.min(p[0]));
    let min_y = t.iter().fold(f64::INFINITY, |a, p| a.min(p[1]));
    let max_x = t.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p[0]));
    let max_y = t.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p[1]));
    let (tx, ty) = (min_x, min_y);

    let vcx = (page.width_in_mm() - margins.left - margins.right) * scale_mm_to_vb;
    let vcy = (page.height_in_mm() - margins.top - margins.bottom) * scale_mm_to_vb;
    let dx = vcx - (max_x - min_x);
    let dy = vcy - (max_y - min_y);
    let mut offset_x = margins.left * scale_mm_to_vb;
    let mut offset_y = if top_origin { margins.top * scale_mm_to_vb } else { margins.bottom * scale_mm_to_vb };

    if is_center_aligned(page_alignment) {
        offset_x += dx / 2.0;
    } else if is_right_aligned(page_alignment) {
        offset_x += dx;
    }
    if is_middle_aligned(page_alignment) {
        offset_y += dy / 2.0;
    } else if is_bottom_aligned(page_alignment) {
        if top_origin {
            offset_y += dy;
        }
    } else if !top_origin {
        offset_y += dy;
    }
    m.mul(Matrix44::translate(-tx + offset_x, -ty + offset_y, 0.0))
}

/// Mirrors `Layout`: `render_box` is a non-empty 2D box.
pub struct Layout {
    pub flip_y: f64,
    pub render_box: ((f64, f64), (f64, f64)),
}

impl Layout {
    pub fn new(render_box: ((f64, f64), (f64, f64)), flip_y: bool) -> Layout {
        Layout { flip_y: if flip_y { -1.0 } else { 1.0 }, render_box }
    }

    pub fn get_rotation(&self, settings: &Settings) -> Result<i64, LayoutError> {
        if ![0, 90, 180, 270].contains(&settings.content_rotation) {
            return Err(LayoutError::Value);
        }
        let mut r = settings.content_rotation;
        if self.flip_y == -1.0 {
            if r == 90 {
                r = 270;
            } else if r == 270 {
                r = 90;
            }
        }
        Ok(r)
    }

    pub fn get_content_size(&self, rotation: i64) -> (f64, f64) {
        let ((x0, y0), (x1, y1)) = self.render_box;
        let (w, h) = (x1 - x0, y1 - y0);
        if rotation == 90 || rotation == 270 {
            (h, w)
        } else {
            (w, h)
        }
    }

    pub fn get_final_page(&self, page: &Page, settings: &Settings) -> Result<Page, LayoutError> {
        let r = self.get_rotation(settings)?;
        Ok(final_page_size(self.get_content_size(r), page, settings))
    }

    pub fn get_placement_matrix(
        &self,
        page: &Page,
        settings: &Settings,
        top_origin: bool,
    ) -> Result<Matrix44, LayoutError> {
        let rotation = self.get_rotation(settings)?;
        let content = self.get_content_size(rotation);
        let mut mm = (content.0 * settings.scale, content.1 * settings.scale);
        if settings.fit_page {
            let f = fit_to_page(mm, page);
            mm = (mm.0 * f, mm.1 * f);
        }
        let scale_dxf_to_mm = if content.0 == 0.0 { 1.0 } else { mm.0 / content.0 };
        let scale = scale_dxf_to_mm * settings.page_output_scale_factor(page);
        Ok(placement_matrix(
            self.render_box,
            scale,
            scale * self.flip_y,
            rotation as f64,
            page,
            settings.output_coordinate_space,
            settings.page_alignment,
            top_origin,
        ))
    }
}
