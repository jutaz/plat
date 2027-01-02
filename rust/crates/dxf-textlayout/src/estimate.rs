//! `ezdxf.tools.text.estimate_mtext_content_extents` for `MonospaceFont` and for
//! measured fonts (`CachedFont`: TrueType, shape and LibreCAD fonts).

use dxf_fonts::fonts::{CachedFont, MonospaceFont};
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
    let cap_height = font.measurements.cap_height;
    let measure = |line: &str| Ok::<f64, &'static str>(font.text_width(line));
    estimate_impl(content, cap_height, font.space_width(), measure, column_width, line_spacing_factor, safety)
        .expect("monospace measurement is infallible")
}

/// `estimate_mtext_content_extents` for a measured font (TrueType etc.), default safety factor.
pub fn estimate_mtext_content_extents_cached(
    content: &str,
    font: &CachedFont,
    column_width: f64,
    line_spacing_factor: f64,
) -> Result<(f64, f64), &'static str> {
    estimate_cached_with_safety(content, font, column_width, line_spacing_factor, SAFETY_FACTOR)
}

pub fn estimate_cached_with_safety(
    content: &str,
    font: &CachedFont,
    column_width: f64,
    line_spacing_factor: f64,
    safety: f64,
) -> Result<(f64, f64), &'static str> {
    estimate_impl(
        content,
        font.measurements.cap_height,
        font.space_width(),
        |line| font.text_width(line),
        column_width,
        line_spacing_factor,
        safety,
    )
}

fn estimate_impl(
    content: &str,
    cap_height: f64,
    space_width: f64,
    measure: impl Fn(&str) -> Result<f64, &'static str>,
    column_width: f64,
    line_spacing_factor: f64,
    safety: f64,
) -> Result<(f64, f64), &'static str> {

    let mut max_width = 0.0_f64;
    let mut height = 0.0;
    let has_column_width = column_width > 0.0;
    let lines = fast_plain_mtext(content, true);
    if lines.iter().any(|l| !l.is_empty()) {
        let mut line_count: i64 = 0;
        for line in &lines {
            let mut line_width = measure(line)?;
            if line_width == 0.0 && !line.is_empty() {
                line_width = line.chars().count() as f64 * space_width;
            }
            if has_column_width {
                line_count += ((line_width / column_width).ceil() as i64).max(1);
                line_width = line_width.min(column_width);
            } else {
                line_count += 1;
            }
            max_width = max_width.max(line_width);
        }
        let spacing = leading(cap_height, line_spacing_factor) - cap_height;
        height = cap_height * line_count as f64 + spacing * (line_count - 1) as f64;
    }
    Ok((max_width * safety, height))
}

#[cfg(test)]
mod estimate_tests {
    use super::{estimate_mtext_content_extents, estimate_with_safety};
    use dxf_fonts::fonts::{MonospaceFont, DESCENDER_FACTOR, X_HEIGHT_FACTOR};

    #[test]
    fn estimate_empty_line_keeps_column_height() {
        let font = MonospaceFont::new(2.5, 1.0, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR);
        let expected = (5.05, 10.835);
        assert_eq!(
            estimate_with_safety("xy\\P\\Pzw", &font, 5.0, 1.0, 1.01),
            expected
        );
        assert_eq!(
            estimate_mtext_content_extents("xy\\P\\Pzw", &font, 5.0, 1.0),
            expected
        );
    }
}
