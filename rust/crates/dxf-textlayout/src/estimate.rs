//! `ezdxf.tools.text.estimate_mtext_content_extents` for `MonospaceFont`.

use dxf_fonts::fonts::MonospaceFont;
use dxf_tools::texthelp::{fast_plain_mtext, leading};

pub const SAFETY_FACTOR: f64 = 1.01;

/// Estimate with the default safety factor (`_SAFETY_FACTOR = 1.01`).
pub fn estimate_mtext_content_extents(
    content: &str,
    font: &MonospaceFont,
    column_width: f64,
    line_spacing_factor: f64,
) -> (f64, f64) {
    estimate_with_safety(content, font, column_width, line_spacing_factor, SAFETY_FACTOR)
}

/// Same with an explicit safety factor (`set_estimation_safety_factor`).
pub fn estimate_with_safety(
    content: &str,
    font: &MonospaceFont,
    column_width: f64,
    line_spacing_factor: f64,
    safety: f64,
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
    (max_width * safety, height)
}
