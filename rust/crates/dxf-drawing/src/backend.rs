//! `BackendProperties`, `ImageData` and the `BackendInterface` subset used by
//! the recorder/player.

use dxf_math::Matrix44;
use dxf_shapes::clipping_portal::Pts;
use dxf_shapes::npshapes::{Path2d, Points2d, P2};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct BackendProps {
    pub color: String,
    pub lineweight: f64,
    pub layer: String,
    pub pen: i64,
    pub handle: String,
}

impl Default for BackendProps {
    fn default() -> Self {
        BackendProps {
            color: "#000000".into(),
            lineweight: 0.25,
            layer: "0".into(),
            pen: 1,
            handle: String::new(),
        }
    }
}

/// Image pixels are not modelled, only their size.
#[derive(Debug, Clone)]
pub struct ImageData {
    pub width: usize,
    pub height: usize,
    pub transform: Matrix44,
    pub pixel_boundary_path: Pts,
    pub use_clipping_boundary: bool,
    pub remove_outside: bool,
}

pub trait BackendInterface {
    fn configure(&mut self, config: &Value);
    fn set_background(&mut self, color: &str);
    fn draw_point(&mut self, pos: P2, p: &BackendProps);
    fn draw_line(&mut self, start: P2, end: P2, p: &BackendProps);
    fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &BackendProps);
    fn draw_path(&mut self, path: &Path2d, p: &BackendProps);
    fn draw_filled_paths(&mut self, paths: &[Path2d], p: &BackendProps);
    fn draw_filled_polygon(&mut self, points: &Points2d, p: &BackendProps);
    fn draw_image(&mut self, image: &ImageData, p: &BackendProps);
    fn finalize(&mut self);
}
