//! `Page.from_dxf_layout()` of `layout.py`, driven by the LAYOUT plot settings
//! in mm (`paper_width`, `paper_height`, margins, `plot_rotation`).

use dxf_addons::layout::{round1, Margins, Page, MM};

#[derive(Debug, Clone, Copy)]
pub struct PlotSettings {
    pub paper_width: f64,
    pub paper_height: f64,
    pub top_margin: f64,
    pub right_margin: f64,
    pub bottom_margin: f64,
    pub left_margin: f64,
    pub plot_rotation: i64,
}

impl Default for PlotSettings {
    /// DXF defaults of the LAYOUT entity.
    fn default() -> Self {
        PlotSettings {
            paper_width: 420.0,
            paper_height: 297.0,
            top_margin: 20.0,
            right_margin: 7.5,
            bottom_margin: 20.0,
            left_margin: 7.5,
            plot_rotation: 0,
        }
    }
}

pub fn from_dxf_layout(s: &PlotSettings) -> Page {
    let width = round1(s.paper_width);
    let height = round1(s.paper_height);
    let top = round1(s.top_margin);
    let right = round1(s.right_margin);
    let bottom = round1(s.bottom_margin);
    let left = round1(s.left_margin);
    let page = |w: f64, h: f64, margins: Margins| Page {
        width: w,
        height: h,
        units: MM,
        margins,
        max_width: 0.0,
        max_height: 0.0,
    };
    match s.plot_rotation {
        1 => page(height, width, Margins { top: right, right: bottom, bottom: left, left: top }),
        2 => page(width, height, Margins { top: bottom, right: left, bottom: top, left: right }),
        3 => page(height, width, Margins { top: left, right: top, bottom: right, left: bottom }),
        _ => page(width, height, Margins { top, right, bottom, left }),
    }
}
