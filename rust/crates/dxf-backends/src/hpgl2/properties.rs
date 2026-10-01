use crate::pynum::{py_int_f, PyErr};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb(pub i64, pub i64, pub i64);

pub const RGB_BLACK: Rgb = Rgb(0, 0, 0);
pub const RGB_WHITE: Rgb = Rgb(255, 255, 255);
pub const LIGHT_GREY: Rgb = Rgb(200, 200, 200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillType {
    None = 0,
    Solid = 1,
    Hatching = 2,
    CrossHatching = 3,
    Shading = 4,
}

/// `color: None` is the `RGB_NONE` sentinel (identity-compared upstream).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pen {
    pub index: i64,
    pub width: f64,
    pub color: Option<Rgb>,
}

pub const DEFAULT_PEN: Pen = Pen { index: 1, width: 0.35, color: None };

#[derive(Debug, Clone)]
pub struct Properties {
    pub pen_index: i64,
    pub pen_color: Option<Rgb>,
    pub pen_width: f64,
    pub fill_type: FillType,
    pub fill_method: i64,
    pub fill_hatch_line_angle: f64,
    pub fill_hatch_line_spacing: f64,
    pub fill_shading_density: f64,
    pub max_pen_count: i64,
    /// insertion-ordered dict
    pub pen_table: Vec<(i64, Pen)>,
}

impl Default for Properties {
    fn default() -> Self {
        Properties::new()
    }
}

impl Properties {
    pub fn new() -> Properties {
        let mut p = Properties {
            pen_index: 1,
            pen_color: None,
            pen_width: 0.35,
            fill_type: FillType::Solid,
            fill_method: 0,
            fill_hatch_line_angle: 0.0,
            fill_hatch_line_spacing: 40.0,
            fill_shading_density: 100.0,
            max_pen_count: 2,
            pen_table: vec![],
        };
        p.reset();
        p
    }

    fn setup_default_pen_table(&mut self) {
        if !self.pen_table.is_empty() {
            return;
        }
        let w = DEFAULT_PEN.width;
        let t = [
            (0, 0, Rgb(255, 255, 255)),
            (1, 1, Rgb(0, 0, 0)),
            (2, 2, Rgb(255, 0, 0)),
            (3, 3, Rgb(0, 255, 0)),
            (4, 4, Rgb(255, 255, 0)),
            (5, 5, Rgb(0, 0, 255)),
            (6, 6, Rgb(255, 0, 255)),
            (7, 6, Rgb(0, 255, 255)),
        ];
        for (k, i, c) in t {
            self.pen_table.push((k, Pen { index: i, width: w, color: Some(c) }));
        }
    }

    pub fn reset(&mut self) {
        self.max_pen_count = 2;
        self.pen_index = DEFAULT_PEN.index;
        self.pen_color = DEFAULT_PEN.color;
        self.pen_width = DEFAULT_PEN.width;
        self.pen_table = vec![];
        self.fill_type = FillType::Solid;
        self.fill_method = 0;
        self.fill_hatch_line_angle = 0.0;
        self.fill_hatch_line_spacing = 40.0;
        self.fill_shading_density = 1.0;
        self.setup_default_pen_table();
    }

    pub fn get_pen(&self, index: i64) -> Pen {
        self.pen_table.iter().find(|(k, _)| *k == index).map(|(_, p)| *p).unwrap_or(DEFAULT_PEN)
    }

    pub fn set_max_pen_count(&mut self, count: i64) {
        self.max_pen_count = count;
    }

    pub fn set_current_pen(&mut self, index: i64) {
        self.pen_index = index;
        let pen = self.get_pen(index);
        self.pen_width = pen.width;
        self.pen_color = pen.color;
    }

    fn pen_mut(&mut self, index: i64, default: Pen) -> &mut Pen {
        if let Some(pos) = self.pen_table.iter().position(|(k, _)| *k == index) {
            return &mut self.pen_table[pos].1;
        }
        self.pen_table.push((index, default));
        &mut self.pen_table.last_mut().unwrap().1
    }

    pub fn set_pen_width(&mut self, index: i64, width: f64) {
        if index == -1 {
            self.pen_width = width;
        } else {
            let d = Pen { index, width, color: DEFAULT_PEN.color };
            self.pen_mut(index, d).width = width;
        }
    }

    pub fn set_pen_color(&mut self, index: i64, rgb: Rgb) {
        if index == -1 {
            self.pen_color = Some(rgb);
        } else {
            let d = Pen { index, width: DEFAULT_PEN.width, color: Some(rgb) };
            self.pen_mut(index, d).color = Some(rgb);
        }
    }

    pub fn set_fill_type(&mut self, fill_type: i64, spacing: f64, angle: f64) {
        match fill_type {
            3 => {
                self.fill_type = FillType::Hatching;
                self.fill_hatch_line_spacing = spacing;
                self.fill_hatch_line_angle = angle;
            }
            4 => {
                self.fill_type = FillType::CrossHatching;
                self.fill_hatch_line_spacing = spacing;
                self.fill_hatch_line_angle = angle;
            }
            10 => {
                self.fill_type = FillType::Shading;
                self.fill_shading_density = spacing;
            }
            _ => self.fill_type = FillType::Solid,
        }
    }

    pub fn set_fill_method(&mut self, fill_method: i64) -> Result<(), PyErr> {
        if fill_method != 0 && fill_method != 1 {
            return Err("ValueError");
        }
        self.fill_method = fill_method;
        Ok(())
    }

    pub fn resolve_pen_color(&self) -> Rgb {
        let mut rgb = self.pen_color;
        if rgb.is_none() {
            let pen = self
                .pen_table
                .iter()
                .find(|(k, _)| *k == self.pen_index)
                .map(|(_, p)| *p)
                .unwrap_or(DEFAULT_PEN);
            rgb = pen.color;
        }
        rgb.unwrap_or(RGB_BLACK)
    }

    pub fn resolve_fill_color(&self) -> Result<Rgb, PyErr> {
        match self.fill_type {
            FillType::Solid => Ok(self.resolve_pen_color()),
            FillType::Shading => {
                let grey = py_int_f(2.55 * (100.0 - self.fill_shading_density))?.min(255);
                Ok(Rgb(grey, grey, grey))
            }
            FillType::Hatching | FillType::CrossHatching => Ok(LIGHT_GREY),
            FillType::None => Ok(RGB_WHITE),
        }
    }
}
