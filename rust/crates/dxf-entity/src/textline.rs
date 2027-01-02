//! `ezdxf.tools.text`: `TextLine` (MonospaceFont), `text_wrap`,
//! `unified_alignment`, `is_text_vertical_stacked` and a JSON dispatcher for
//! the `text_bbox_runner` bin. Errors are Python exception names.

use dxf_fonts::fonts::{Measurements, MonospaceFont, DESCENDER_FACTOR, X_HEIGHT_FACTOR};
use dxf_math::{Vec2, Vec3};
use dxf_textlayout::estimate::estimate_with_safety;
use serde_json::{json, Value};

pub const LEFT: i64 = 0;
pub const CENTER: i64 = 1;
pub const RIGHT: i64 = 2;
pub const BASELINE: i64 = 0;
pub const BOTTOM: i64 = 1;
pub const MIDDLE: i64 = 2;
pub const TOP: i64 = 3;
pub const X_MIDDLE: i64 = 4;

const HALIGN_ALIGNED: i64 = 3;
const HALIGN_MIDDLE: i64 = 4;
const HALIGN_FIT: i64 = 5;
const MIN_TEXT_WIDTH: f64 = 1e-9;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stretch {
    None,
    Fit,
    Aligned,
}

pub struct TextLine {
    font: MonospaceFont,
    text_width: f64,
    stretch_x: f64,
    stretch_y: f64,
}

impl TextLine {
    pub fn new(text: &str, font: MonospaceFont) -> TextLine {
        let text_width = font.text_width(text);
        TextLine { font, text_width, stretch_x: 1.0, stretch_y: 1.0 }
    }

    pub fn stretch(&mut self, mode: Stretch, p1: Vec3, p2: Vec3) {
        let mut sx = 1.0;
        let mut sy = 1.0;
        if mode != Stretch::None {
            let defined = p2.sub(p1).magnitude();
            if self.text_width > MIN_TEXT_WIDTH {
                sx = defined / self.text_width;
                if mode == Stretch::Aligned {
                    sy = sx;
                }
            }
        }
        self.stretch_x = sx;
        self.stretch_y = sy;
    }

    pub fn width(&self) -> f64 {
        self.text_width * self.stretch_x
    }

    pub fn height(&self) -> f64 {
        self.font.measurements.total_height() * self.stretch_y
    }

    pub fn font_measurements(&self) -> Measurements {
        self.font.measurements.scale(self.stretch_y)
    }

    pub fn baseline_vertices(&self, insert: Vec3, halign: i64, valign: i64, angle: f64, scale: (f64, f64)) -> Vec<Vec3> {
        let fm = self.font_measurements();
        let vertices = [(0.0, fm.baseline), (self.width(), fm.baseline)];
        let shift = self.shift_vector(halign, valign, &fm);
        transform_2d(&vertices, insert, shift, angle, scale, 0.0)
    }

    pub fn corner_vertices(&self, insert: Vec3, halign: i64, valign: i64, angle: f64, scale: (f64, f64), oblique: f64) -> Vec<Vec3> {
        let fm = self.font_measurements();
        let w = self.width();
        let vertices = [(0.0, fm.bottom()), (w, fm.bottom()), (w, fm.cap_top()), (0.0, fm.cap_top())];
        let shift = self.shift_vector(halign, valign, &fm);
        transform_2d(&vertices, insert, shift, angle, scale, oblique)
    }

    fn shift_vector(&self, halign: i64, valign: i64, fm: &Measurements) -> (f64, f64) {
        (shift_x(self.width(), halign), shift_y(fm, valign))
    }
}

pub fn transform_2d(vertices: &[(f64, f64)], insert: Vec3, shift: (f64, f64), rotation: f64, scale: (f64, f64), oblique: f64) -> Vec<Vec3> {
    let mut vs: Vec<(f64, f64)> = vertices.to_vec();
    if oblique != 0.0 {
        let slant = oblique.tan();
        vs = vs.into_iter().map(|(x, y)| (x + y * slant, y)).collect();
    }
    if shift.0 != 0.0 || shift.1 != 0.0 {
        vs = vs.into_iter().map(|(x, y)| (x + shift.0, y + shift.1)).collect();
    }
    if scale.0 != 1.0 || scale.1 != 1.0 {
        vs = vs.into_iter().map(|(x, y)| (x * scale.0, y * scale.1)).collect();
    }
    if rotation != 0.0 {
        vs = vs
            .into_iter()
            .map(|(x, y)| {
                let a = y.atan2(x) + rotation;
                let m = Vec2::from_xy(x, y).magnitude();
                (a.cos() * m, a.sin() * m)
            })
            .collect();
    }
    vs.into_iter().map(|(x, y)| Vec3::from_xyz(insert.x + x, insert.y + y, insert.z + 0.0)).collect()
}

fn shift_x(total_width: f64, halign: i64) -> f64 {
    match halign {
        CENTER => -total_width / 2.0,
        RIGHT => -total_width,
        _ => 0.0,
    }
}

fn shift_y(fm: &Measurements, valign: i64) -> f64 {
    match valign {
        BASELINE => fm.baseline,
        MIDDLE => -fm.cap_top() + fm.cap_height / 2.0,
        X_MIDDLE => -fm.cap_top() + fm.total_height() / 2.0,
        TOP => -fm.cap_top(),
        _ => -fm.bottom(),
    }
}

/// `str.isspace()` / `\s` character set of Python.
fn is_py_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

fn py_isspace(s: &str) -> bool {
    !s.is_empty() && s.chars().all(is_py_space)
}

fn py_rstrip(s: &str) -> &str {
    s.trim_end_matches(is_py_space)
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = vec![];
    for (i, piece) in text.split('\n').enumerate() {
        if i > 0 {
            tokens.push("\n".to_string());
        }
        let mut cur = String::new();
        let mut cur_space: Option<bool> = None;
        for c in piece.chars() {
            let sp = is_py_space(c);
            if cur_space.is_some() && cur_space != Some(sp) {
                tokens.push(std::mem::take(&mut cur));
            }
            cur_space = Some(sp);
            cur.push(c);
        }
        if !cur.is_empty() {
            tokens.push(cur);
        }
    }
    tokens
}

pub fn text_wrap(text: &str, box_width: Option<f64>, get_text_width: &dyn Fn(&str) -> f64) -> Vec<String> {
    if text.is_empty() || py_isspace(text) {
        return vec![];
    }
    let mut lines: Vec<String> = vec![];
    let mut current = String::new();
    let mut just_wrapped = false;
    for t in tokenize(text) {
        let on_first_line = lines.is_empty();
        if t == "\n" && just_wrapped {
            continue;
        }
        just_wrapped = false;
        if t == "\n" {
            lines.push(py_rstrip(&current).to_string());
            current.clear();
        } else if py_isspace(&t) {
            if !current.is_empty() || on_first_line {
                current.push_str(&t);
            }
        } else {
            let exceeds = match box_width {
                Some(bw) => get_text_width(&format!("{}{}", current, t)) > bw,
                None => false,
            };
            if exceeds {
                if current.is_empty() {
                    current.push_str(&t);
                } else {
                    lines.push(py_rstrip(&current).to_string());
                    current = t;
                    just_wrapped = true;
                }
            } else {
                current.push_str(&t);
            }
        }
    }
    if !current.is_empty() && !py_isspace(&current) {
        lines.push(py_rstrip(&current).to_string());
    }
    lines
}

const MTEXT_ALIGN: [(i64, i64); 9] = [
    (LEFT, TOP),
    (CENTER, TOP),
    (RIGHT, TOP),
    (LEFT, MIDDLE),
    (CENTER, MIDDLE),
    (RIGHT, MIDDLE),
    (LEFT, BOTTOM),
    (CENTER, BOTTOM),
    (RIGHT, BOTTOM),
];

pub fn unified_alignment(dxftype: &str, halign: i64, valign: i64, attachment_point: i64) -> Result<(i64, i64), &'static str> {
    match dxftype {
        "TEXT" | "ATTRIB" | "ATTDEF" => Ok(match halign {
            HALIGN_ALIGNED | HALIGN_FIT => (CENTER, BASELINE),
            HALIGN_MIDDLE => (CENTER, X_MIDDLE),
            _ => (halign, valign),
        }),
        "MTEXT" => Ok((1..=9)
            .contains(&attachment_point)
            .then(|| MTEXT_ALIGN[(attachment_point - 1) as usize])
            .unwrap_or((LEFT, TOP))),
        _ => Err("TypeError"),
    }
}

pub fn is_text_vertical_stacked(dxftype: &str, has_doc: bool, style_known: bool, stacked: bool) -> Result<bool, &'static str> {
    match dxftype {
        "TEXT" | "MTEXT" | "ATTRIB" | "ATTDEF" if has_doc && !style_known => Err("DXFTableEntryError"),
        "TEXT" | "MTEXT" | "ATTRIB" | "ATTDEF" => Ok(has_doc && stacked),
        _ => Err("TypeError"),
    }
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn i(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

fn vec3_of(v: Option<&Value>) -> Vec3 {
    let a: Vec<f64> = v.and_then(Value::as_array).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default();
    let g = |n: usize| a.get(n).copied().unwrap_or(0.0);
    Vec3::from_xyz(g(0), g(1), g(2))
}

fn pair(v: Option<&Value>) -> (f64, f64) {
    let a = vec3_of(v);
    (a.x, a.y)
}

fn out(v: &Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn font_of(c: &Value) -> MonospaceFont {
    MonospaceFont::new(f(c, "cap"), f(c, "wf"), 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR)
}

fn line_of(c: &Value) -> TextLine {
    let mut tl = TextLine::new(c.get("text").and_then(Value::as_str).unwrap_or(""), font_of(c));
    let mode = match c.get("align").and_then(Value::as_str) {
        Some("FIT") => Stretch::Fit,
        Some("ALIGNED") => Stretch::Aligned,
        _ => Stretch::None,
    };
    if c.get("align").is_some() {
        tl.stretch(mode, vec3_of(c.get("p1")), vec3_of(c.get("p2")));
    }
    tl
}

fn run_inner(c: &Value) -> Result<Value, String> {
    let name = c.get("fn").and_then(Value::as_str).unwrap_or("");
    match name {
        "tl_dims" => {
            let tl = line_of(c);
            Ok(json!([tl.width(), tl.height()]))
        }
        "tl_baseline" => {
            let tl = line_of(c);
            let vs = tl.baseline_vertices(vec3_of(c.get("insert")), i(c, "halign"), i(c, "valign"), f(c, "angle"), pair(c.get("scale")));
            Ok(Value::Array(vs.iter().map(out).collect()))
        }
        "tl_corner" => {
            let tl = line_of(c);
            let vs = tl.corner_vertices(vec3_of(c.get("insert")), i(c, "halign"), i(c, "valign"), f(c, "angle"), pair(c.get("scale")), f(c, "oblique"));
            Ok(Value::Array(vs.iter().map(out).collect()))
        }
        "tl_transform" => {
            let vs: Vec<(f64, f64)> = c
                .get("vertices")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(|v| pair(Some(v))).collect())
                .unwrap_or_default();
            let r = transform_2d(&vs, vec3_of(c.get("insert")), pair(c.get("shift")), f(c, "rotation"), pair(c.get("scale")), f(c, "oblique"));
            Ok(Value::Array(r.iter().map(out).collect()))
        }
        "text_wrap" => {
            let font = font_of(c);
            let bw = c.get("box_width").and_then(Value::as_f64);
            let lines = text_wrap(c.get("text").and_then(Value::as_str).unwrap_or(""), bw, &|s| font.text_width(s));
            Ok(json!(lines))
        }
        "unified" => {
            let t = c.get("dxftype").and_then(Value::as_str).unwrap_or("");
            let (h, v) = unified_alignment(t, i(c, "halign"), i(c, "valign"), i(c, "attachment_point")).map_err(str::to_string)?;
            Ok(json!([h, v]))
        }
        "vstack" => {
            let t = c.get("dxftype").and_then(Value::as_str).unwrap_or("");
            let style_known = c.get("style").and_then(Value::as_str) == Some("Standard");
            let has_doc = c.get("doc").and_then(Value::as_bool).unwrap_or(false);
            let stacked = c.get("stacked").and_then(Value::as_bool).unwrap_or(false);
            is_text_vertical_stacked(t, has_doc, style_known, stacked).map(Value::Bool).map_err(str::to_string)
        }
        "estimate" => {
            let (w, h) = estimate_with_safety(
                c.get("content").and_then(Value::as_str).unwrap_or(""),
                &font_of(c),
                f(c, "column_width"),
                f(c, "line_spacing"),
                f(c, "safety"),
            );
            Ok(json!([w, h]))
        }
        _ => Err(format!("unknown fn {}", name)),
    }
}

/// Plain-value result or `{"error": name}`.
pub fn run(c: &Value) -> Value {
    let id = c.get("id").cloned().unwrap_or(Value::Null);
    let value = run_inner(c).unwrap_or_else(|e| json!({"error": e}));
    json!({"id": id, "value": value})
}

#[cfg(test)]
mod textline_tests {
    use super::{transform_2d, TextLine};
    use dxf_fonts::fonts::{MonospaceFont, DESCENDER_FACTOR, X_HEIGHT_FACTOR};
    use dxf_math::Vec3;

    #[test]
    fn transform_2d_rotation_uses_scaled_hypot() {
        let vs = transform_2d(
            &[(11.25, -1.665)],
            Vec3::from_xyz(3.0, 4.0, 1.0),
            (0.0, 0.0),
            0.7,
            (1.0, 1.0),
            0.0,
        );
        assert_eq!(vs, vec![Vec3::from_xyz(12.67709705620125, 9.97398673959535, 1.0)]);

        let tl = TextLine::new(
            "abc",
            MonospaceFont::new(2.5, 1.0, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR),
        );
        let base = tl.baseline_vertices(
            Vec3::from_xyz(3.0, 4.0, 1.0),
            0,
            1,
            0.7,
            (1.5, -2.0),
        );
        assert_eq!(base[1], Vec3::from_xyz(12.67709705620125, 9.97398673959535, 1.0));
    }
}
