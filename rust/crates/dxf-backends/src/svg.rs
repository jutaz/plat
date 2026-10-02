//! Port of the replay side of `ezdxf.addons.drawing.svg`: `Styles`,
//! `SVGRenderBackend`, the path/polyline string builders and the module level
//! helpers, and `SvgBackend` (Recorder/Player, layout, cropping; see `recorder`).
use std::collections::HashMap;

use dxf_shapes::npshapes::{Path2d, PathCmd, ShapeError, P2};

use crate::plotter_backend::{alpha_to_opacity, page_in_mm, round_int, Config, Policy};
use crate::pynum::{fmt_g, py_int_f, py_repr, PyErr};
use crate::recorder::{OutSettings, RecProps, Recorder};
use dxf_addons::layout::Page;

fn shape(e: ShapeError) -> PyErr {
    e.name()
}

/// Minimal `xml.etree.ElementTree.Element`: ordered attributes, text, children.
#[derive(Debug, Clone)]
pub struct El {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub text: Option<String>,
    pub children: Vec<El>,
}

fn escape_cdata(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn escape_attrib(t: &str) -> String {
    escape_cdata(t)
        .replace('"', "&quot;")
        .replace('\r', "&#13;")
        .replace('\n', "&#10;")
        .replace('\t', "&#09;")
}

impl El {
    pub fn new(tag: &str) -> Self {
        El { tag: tag.to_string(), attrs: vec![], text: None, children: vec![] }
    }

    pub fn with(tag: &str, attrs: &[(&str, String)]) -> Self {
        let mut e = El::new(tag);
        for (k, v) in attrs {
            e.set(k, v.clone());
        }
        e
    }

    /// `Element.set`: replaces in place or appends.
    pub fn set(&mut self, key: &str, value: String) {
        match self.attrs.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => self.attrs.push((key.to_string(), value)),
        }
    }

    /// `ET.tostring(el, encoding="unicode")`.
    pub fn to_xml(&self) -> String {
        let mut out = format!("<{}", self.tag);
        for (k, v) in &self.attrs {
            out.push_str(&format!(" {k}=\"{}\"", escape_attrib(v)));
        }
        let text = self.text.as_deref().filter(|t| !t.is_empty());
        if text.is_some() || !self.children.is_empty() {
            out.push('>');
            if let Some(t) = text {
                out.push_str(&escape_cdata(t));
            }
            for c in &self.children {
                out.push_str(&c.to_xml());
            }
            out.push_str(&format!("</{}>", self.tag));
        } else {
            out.push_str(" />");
        }
        out
    }
}

#[derive(Debug, Clone)]
pub enum StrokeWidth {
    Int(i64),
    Str(String),
}

pub struct Styles {
    class_names: HashMap<String, String>,
    counter: u64,
}

impl Default for Styles {
    fn default() -> Self {
        Styles { class_names: HashMap::new(), counter: 1 }
    }
}

impl Styles {
    /// `Styles.get_class`; `defs` is the element the style elements go into.
    pub fn get_class(
        &mut self,
        defs: &mut El,
        stroke: &str,
        stroke_width: &StrokeWidth,
        stroke_opacity: f64,
        fill: &str,
        fill_opacity: f64,
    ) -> String {
        let sw = match stroke_width {
            StrokeWidth::Int(i) => i.to_string(),
            StrokeWidth::Str(s) => s.clone(),
        };
        let style = format!(
            "{{stroke: {stroke}; stroke-width: {sw}; stroke-opacity: {stroke_opacity:.3}; fill: {fill}; fill-opacity: {fill_opacity:.3};}}"
        );
        if let Some(name) = self.class_names.get(&style) {
            return name.clone();
        }
        let name = format!("C{:X}", self.counter);
        self.counter += 1;
        let mut el = El::new("style");
        el.text = Some(format!(".{name} {style}"));
        defs.children.push(el);
        self.class_names.insert(style, name.clone());
        name
    }
}

pub fn make_view_box(w: f64, h: f64, output_coordinate_space: f64) -> Result<(i128, i128), PyErr> {
    let size = round_int(output_coordinate_space)?;
    if w > h {
        if w == 0.0 {
            return Err("ZeroDivisionError");
        }
        return Ok((size, round_int(size as f64 * (h / w))?));
    }
    if h == 0.0 {
        return Err("ZeroDivisionError");
    }
    Ok((round_int(size as f64 * (w / h))?, size))
}

pub fn scale_page_to_view_box(w: f64, h: f64, ocs: f64) -> Result<f64, PyErr> {
    if w == 0.0 || h == 0.0 {
        return Err("ZeroDivisionError");
    }
    let (a, b) = (ocs / w, ocs / h);
    Ok(if b < a { b } else { a })
}

pub fn map_lineweight_to_stroke_width(
    lineweight: f64,
    min_stroke_width: i64,
    max_stroke_width: i64,
    min_lineweight: f64,
    max_lineweight: f64,
) -> Result<i128, PyErr> {
    let lw = if max_lineweight < lineweight { max_lineweight } else { lineweight };
    let lw = (if lw < min_lineweight { min_lineweight } else { lw }) - min_lineweight;
    let span = max_lineweight - min_lineweight;
    if span == 0.0 {
        return Err("ZeroDivisionError");
    }
    let factor = (max_stroke_width as i128 - min_stroke_width as i128) as f64 / span;
    Ok(min_stroke_width as i128 + round_int(lw * factor)?)
}

fn f0(x: f64) -> String {
    format!("{x:.0}")
}

fn m_abs(p: P2) -> String {
    format!("M {} {}", f0(p.0), f0(p.1))
}

fn rel(cmd: &str, p: P2) -> String {
    format!("{cmd} {} {}", f0(p.0), f0(p.1))
}

fn sub(a: P2, b: P2) -> P2 {
    (a.0 - b.0, a.1 - b.1)
}

pub fn make_polyline_str(points: &[P2], close: bool) -> String {
    if points.len() < 2 {
        return String::new();
    }
    let mut current = points[0];
    let mut d = vec![m_abs(current), "l".to_string()];
    for &p in &points[1..] {
        let r = sub(p, current);
        current = p;
        d.push(format!("{} {}", f0(r.0), f0(r.1)));
    }
    if close {
        d.push("Z".to_string());
    }
    d.join(" ")
}

pub fn make_multi_line_str(lines: &[(P2, P2)]) -> Result<String, PyErr> {
    if lines.is_empty() {
        return Err("AssertionError");
    }
    let (start, end) = lines[0];
    let mut d = vec![m_abs(start), rel("l", sub(end, start))];
    let mut current = end;
    for &(start, end) in &lines[1..] {
        d.push(rel("m", sub(start, current)));
        current = start;
        d.push(rel("l", sub(end, current)));
        current = end;
    }
    Ok(d.join(" "))
}

pub fn make_path_str(path: &Path2d, close: bool) -> Result<String, PyErr> {
    let start = path.start().map_err(shape)?;
    let mut d = vec![m_abs(start)];
    if path.is_empty() {
        return Ok(String::new());
    }
    let mut current = start;
    for cmd in path.commands() {
        let end = match cmd {
            PathCmd::Move(e) => {
                d.push(rel("m", sub(e, current)));
                e
            }
            PathCmd::Line(e) => {
                d.push(rel("l", sub(e, current)));
                e
            }
            PathCmd::Curve3 { end, ctrl } => {
                let (c, e) = (sub(ctrl, current), sub(end, current));
                d.push(format!("q {} {} {} {}", f0(c.0), f0(c.1), f0(e.0), f0(e.1)));
                end
            }
            PathCmd::Curve4 { end, ctrl1, ctrl2 } => {
                let (c1, c2, e) = (sub(ctrl1, current), sub(ctrl2, current), sub(end, current));
                d.push(format!(
                    "c {} {} {} {} {} {}",
                    f0(c1.0),
                    f0(c1.1),
                    f0(c2.0),
                    f0(c2.1),
                    f0(e.0),
                    f0(e.1)
                ));
                end
            }
        };
        current = end;
    }
    if close {
        d.push("Z".to_string());
    }
    Ok(d.join(" "))
}

fn char_slice(s: &str, a: usize, b: usize) -> String {
    s.chars().skip(a).take(b.saturating_sub(a)).collect()
}

#[derive(Debug, Clone)]
pub struct Props {
    pub color: String,
    pub lineweight: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub output_coordinate_space: f64,
    pub max_stroke_width: f64,
    pub min_stroke_width: f64,
    pub fixed_stroke_width: f64,
}

pub struct SvgRenderBackend {
    cache: HashMap<u64, i128>,
    stroke_width_scale: f64,
    min_lineweight: f64,
    lineweight_scaling: f64,
    policy: Policy,
    max_stroke_width: i128,
    min_stroke_width: i128,
    fixed_stroke_width: i128,
    root_attrs: Vec<(String, String)>,
    defs: El,
    background: El,
    entities: El,
    styles: Styles,
}

impl SvgRenderBackend {
    pub fn new(width: f64, height: f64, units: i64, s: Settings) -> Result<Self, PyErr> {
        let (w_mm, h_mm) = page_in_mm(width, height, units)?;
        let (vbw, vbh) = make_view_box(width, height, s.output_coordinate_space)?;
        if w_mm == 0.0 {
            return Err("ZeroDivisionError");
        }
        let scale = vbw as f64 / w_mm;
        let max_sw = py_int_f(s.output_coordinate_space * s.max_stroke_width)? as i128;
        let min_sw = py_int_f(max_sw as f64 * s.min_stroke_width)? as i128;
        let fixed_sw = py_int_f(max_sw as f64 * s.fixed_stroke_width)? as i128;
        let root_attrs = vec![
            ("xmlns".to_string(), "http://www.w3.org/2000/svg".to_string()),
            ("width".to_string(), format!("{}mm", fmt_g(w_mm))),
            ("height".to_string(), format!("{}mm", fmt_g(h_mm))),
            ("viewBox".to_string(), format!("0 0 {vbw} {vbh}")),
        ];
        let background = El::with(
            "rect",
            &[
                ("fill", "white".to_string()),
                ("x", "0".to_string()),
                ("y", "0".to_string()),
                ("width", vbw.to_string()),
                ("height", vbh.to_string()),
            ],
        );
        let entities = El::with(
            "g",
            &[
                ("stroke-linecap", "round".to_string()),
                ("stroke-linejoin", "round".to_string()),
                ("fill-rule", "evenodd".to_string()),
            ],
        );
        Ok(SvgRenderBackend {
            cache: HashMap::new(),
            stroke_width_scale: scale,
            min_lineweight: 0.05,
            lineweight_scaling: 1.0,
            policy: Policy::Absolute,
            max_stroke_width: max_sw,
            min_stroke_width: min_sw,
            fixed_stroke_width: fixed_sw,
            root_attrs,
            defs: El::new("defs"),
            background,
            entities,
            styles: Styles::default(),
        })
    }

    pub fn get_xml_root_element(&self) -> El {
        let mut root = El::new("svg");
        root.attrs = self.root_attrs.clone();
        root.children = vec![self.defs.clone(), self.background.clone(), self.entities.clone()];
        root
    }

    pub fn configure(&mut self, config: &Config) {
        self.policy = config.policy;
        if let Some(m) = config.min_lineweight {
            if m != 0.0 {
                let mm = m * 25.4 / 300.0;
                self.min_lineweight = if mm > 0.05 { mm } else { 0.05 };
            }
        }
        self.lineweight_scaling = config.lineweight_scaling;
    }

    /// Mirrors the oracle quirk: in ABSOLUTE mode `width` is rebound before
    /// the cache store, so the cache key is the processed width.
    pub fn resolve_stroke_width(&mut self, width: f64) -> Result<i128, PyErr> {
        let key = |w: f64| (w + 0.0).to_bits();
        if let Some(v) = self.cache.get(&key(width)) {
            return Ok(*v);
        }
        let mut width = width;
        let mut stroke_width = self.fixed_stroke_width;
        match self.policy {
            Policy::Absolute => {
                if self.lineweight_scaling != 0.0 {
                    let m = if width > self.min_lineweight { width } else { self.min_lineweight };
                    width = m * self.lineweight_scaling;
                } else {
                    width = self.min_lineweight;
                }
                stroke_width = round_int(width * self.stroke_width_scale)?;
            }
            Policy::Relative => {
                stroke_width = map_lineweight_to_stroke_width(
                    width,
                    self.min_stroke_width as i64,
                    self.max_stroke_width as i64,
                    0.05,
                    2.11,
                )?;
            }
            Policy::RelativeFixed => {}
        }
        self.cache.insert(key(width), stroke_width);
        Ok(stroke_width)
    }

    fn resolve_color(color: &str) -> (String, f64) {
        (char_slice(color, 0, 7), alpha_to_opacity(&char_slice(color, 7, 9)))
    }

    fn add_strokes(&mut self, d: String, p: &Props) -> Result<(), PyErr> {
        if d.is_empty() {
            return Ok(());
        }
        let mut element = El::with("path", &[("d", d)]);
        let sw = self.resolve_stroke_width(p.lineweight)?;
        let (color, opacity) = Self::resolve_color(&p.color);
        let cls = self.styles.get_class(
            &mut self.defs,
            &color,
            &StrokeWidth::Int(sw as i64),
            opacity,
            "none",
            1.0,
        );
        element.set("class", cls);
        self.entities.children.push(element);
        Ok(())
    }

    fn add_filling(&mut self, d: String, p: &Props) {
        if d.is_empty() {
            return;
        }
        let mut element = El::with("path", &[("d", d)]);
        let (color, opacity) = Self::resolve_color(&p.color);
        let cls = self.styles.get_class(
            &mut self.defs,
            "none",
            &StrokeWidth::Str("none".to_string()),
            1.0,
            &color,
            opacity,
        );
        element.set("class", cls);
        self.entities.children.push(element);
    }

    pub fn set_background(&mut self, color: &str) {
        self.background.set("fill", char_slice(color, 0, 7));
        self.background.set("fill-opacity", py_repr(alpha_to_opacity(&char_slice(color, 7, 9))));
    }

    pub fn draw_point(&mut self, pos: P2, p: &Props) -> Result<(), PyErr> {
        self.add_strokes(make_polyline_str(&[pos, pos], false), p)
    }

    pub fn draw_line(&mut self, a: P2, b: P2, p: &Props) -> Result<(), PyErr> {
        self.add_strokes(make_polyline_str(&[a, b], false), p)
    }

    pub fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &Props) -> Result<(), PyErr> {
        if lines.is_empty() {
            return Ok(());
        }
        self.add_strokes(make_multi_line_str(lines)?, p)
    }

    pub fn draw_path(&mut self, path: &Path2d, p: &Props) -> Result<(), PyErr> {
        self.add_strokes(make_path_str(path, false)?, p)
    }

    pub fn draw_filled_paths(&mut self, paths: &[Path2d], p: &Props) -> Result<(), PyErr> {
        let mut d = vec![];
        for path in paths {
            if !path.is_empty() {
                d.push(make_path_str(path, true)?);
            }
        }
        self.add_filling(d.join(" "), p);
        Ok(())
    }

    pub fn draw_filled_polygon(&mut self, points: &[P2], p: &Props) {
        self.add_filling(make_polyline_str(points, true), p);
    }
}

impl crate::recorder::Sink for SvgRenderBackend {
    fn set_background(&mut self, color: &str) {
        SvgRenderBackend::set_background(self, color);
    }
    fn draw_point(&mut self, pos: P2, p: &RecProps) -> Result<(), PyErr> {
        SvgRenderBackend::draw_point(self, pos, &rec_props(p))
    }
    fn draw_line(&mut self, a: P2, b: P2, p: &RecProps) -> Result<(), PyErr> {
        SvgRenderBackend::draw_line(self, a, b, &rec_props(p))
    }
    fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &RecProps) -> Result<(), PyErr> {
        SvgRenderBackend::draw_solid_lines(self, lines, &rec_props(p))
    }
    fn draw_path(&mut self, path: &Path2d, p: &RecProps) -> Result<(), PyErr> {
        SvgRenderBackend::draw_path(self, path, &rec_props(p))
    }
    fn draw_filled_paths(&mut self, paths: &[Path2d], p: &RecProps) -> Result<(), PyErr> {
        SvgRenderBackend::draw_filled_paths(self, paths, &rec_props(p))
    }
    fn draw_filled_polygon(&mut self, points: &[P2], p: &RecProps) -> Result<(), PyErr> {
        SvgRenderBackend::draw_filled_polygon(self, points, &rec_props(p));
        Ok(())
    }
    fn draw_image(&mut self, _p: &RecProps) {}
}

fn rec_props(p: &RecProps) -> Props {
    Props { color: p.color.clone(), lineweight: p.lineweight }
}

pub const XML_DECLARATION: &str = "<?xml version='1.0' encoding='utf-8'?>\n";

/// `SVGBackend`: a `Recorder` that renders through `SvgRenderBackend`.
pub struct SvgBackend {
    pub recorder: Recorder,
    init_flip_y: bool,
}

impl Default for SvgBackend {
    fn default() -> Self {
        SvgBackend { recorder: Recorder::default(), init_flip_y: true }
    }
}

impl SvgBackend {
    pub fn get_xml_root_element(
        &mut self,
        page: &Page,
        settings: &OutSettings,
        render_box: Option<((f64, f64), (f64, f64))>,
    ) -> Result<El, PyErr> {
        let prep = match self.recorder.prepare(page, settings, render_box, self.init_flip_y, true, false, 0.0)? {
            Some(p) => p,
            None => return Ok(El::new("svg")),
        };
        self.init_flip_y = false;
        let s = &prep.settings;
        let mut backend = SvgRenderBackend::new(
            prep.page.width,
            prep.page.height,
            4,
            Settings {
                output_coordinate_space: s.layout.output_coordinate_space,
                max_stroke_width: s.max_stroke_width,
                min_stroke_width: s.min_stroke_width,
                fixed_stroke_width: s.fixed_stroke_width,
            },
        )?;
        self.recorder.replay_prepared(&prep, &mut backend)?;
        Ok(backend.get_xml_root_element())
    }

    pub fn get_string(
        &mut self,
        page: &Page,
        settings: &OutSettings,
        render_box: Option<((f64, f64), (f64, f64))>,
        xml_declaration: bool,
    ) -> Result<String, PyErr> {
        let xml = self.get_xml_root_element(page, settings, render_box)?.to_xml();
        Ok(if xml_declaration { format!("{XML_DECLARATION}{xml}") } else { xml })
    }
}
