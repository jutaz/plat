//! Port of the replay side of `ezdxf.addons.drawing.hpgl2`: `_RenderBackend`,
//! `PenTable`, the module level encoders and `PlotterBackend` (see `recorder`).
use std::collections::HashMap;

use dxf_shapes::npshapes::{Path2d, PathCmd, P2};
use dxf_addons::layout::Page;
use crate::recorder::{OutSettings, RecProps, Recorder};

use crate::pynum::{fmt_g, py_repr, py_round_n, PyErr};

pub const PRELUDE: &[u8] = b"\x1b%0B;IN;BP;";
pub const EPILOG: &[u8] = b"PU;PA0,0;";
pub const MM_TO_PLU: f64 = 40.0;
pub const DEFAULT_PEN: i64 = 0;
pub const MAX_FLATTEN: f64 = 10.0;

fn shape(e: dxf_shapes::npshapes::ShapeError) -> PyErr {
    e.name()
}

/// Python `round(float)` as an unbounded-enough int (banker's rounding).
pub fn round_int(x: f64) -> Result<i128, PyErr> {
    if x.is_nan() {
        return Err("ValueError");
    }
    if x.is_infinite() {
        return Err("OverflowError");
    }
    let r = if (x - x.trunc()).abs() == 0.5 { 2.0 * (x / 2.0).round() } else { x.round() };
    Ok(r as i128)
}

/// Result of `round(x, decimal_places)`: int when `decimal_places` is None.
#[derive(Debug, Clone, Copy)]
pub enum Num {
    Int(i128),
    Float(f64),
}

impl Num {
    /// `f"{n:g}"`
    pub fn g(self) -> String {
        match self {
            Num::Int(i) => fmt_g(i as f64),
            Num::Float(f) => fmt_g(f),
        }
    }

    /// `f"{n}"`
    pub fn plain(self) -> String {
        match self {
            Num::Int(i) => i.to_string(),
            Num::Float(f) => py_repr(f),
        }
    }
}

fn rnd(x: f64, places: Option<i64>) -> Result<Num, PyErr> {
    match places {
        None => Ok(Num::Int(round_int(x)?)),
        Some(n) => Ok(Num::Float(py_round_n(x, n))),
    }
}

/// `int(text, 16)`: surrounding whitespace, sign, `0x` prefix and single
/// underscores between digits are accepted like Python does.
pub fn int16(text: &str) -> Result<i64, PyErr> {
    let t = text.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).map_or(t, |r| {
        if r.starts_with('_') {
            &r[1..]
        } else {
            r
        }
    });
    if t.is_empty() || t.starts_with('_') || t.ends_with('_') || t.contains("__") {
        return Err("ValueError");
    }
    let mut v: i64 = 0;
    for c in t.chars().filter(|c| *c != '_') {
        let d = c.to_digit(16).ok_or("ValueError")? as i64;
        v = v.checked_mul(16).and_then(|x| x.checked_add(d)).ok_or("ValueError")?;
    }
    Ok(if neg { -v } else { v })
}

fn slice(chars: &[char], a: usize, b: usize) -> String {
    chars.iter().skip(a).take(b.saturating_sub(a)).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub i64, pub i64, pub i64);

const WHITE: Rgb = Rgb(255, 255, 255);
const BLACK: Rgb = Rgb(0, 0, 0);

/// `colors.RGB.from_hex`
pub fn rgb_from_hex(color: &str) -> Result<Rgb, PyErr> {
    let hex: Vec<char> = color.trim_start_matches('#').chars().collect();
    Ok(Rgb(int16(&slice(&hex, 0, 2))?, int16(&slice(&hex, 2, 4))?, int16(&slice(&hex, 4, 6))?))
}

/// `alpha_to_opacity`
pub fn alpha_to_opacity(alpha: &str) -> f64 {
    if !alpha.is_empty() {
        if let Ok(v) = int16(alpha) {
            return v as f64 / 255.0;
        }
    }
    1.0
}

pub fn resolve_pen_color(color: &str) -> Result<Rgb, PyErr> {
    let rgb = rgb_from_hex(color)?;
    Ok(if rgb == WHITE { BLACK } else { rgb })
}

pub fn make_pc(pen: i64, rgb: Rgb) -> Vec<u8> {
    format!("PC{pen},{},{},{};", rgb.0, rgb.1, rgb.2).into_bytes()
}

pub fn map_lineweight_to_stroke_width(
    lineweight: f64,
    min_stroke_width: f64,
    max_stroke_width: f64,
    min_lineweight: f64,
    max_lineweight: f64,
) -> Result<f64, PyErr> {
    let lw = if lineweight < max_lineweight { lineweight } else { max_lineweight };
    let lw = (if min_lineweight > lw { min_lineweight } else { lw }) - min_lineweight;
    let span = max_lineweight - min_lineweight;
    if span == 0.0 {
        return Err("ZeroDivisionError");
    }
    let factor = (max_stroke_width - min_stroke_width) / span;
    let inner = round_int(lw * factor)? as f64;
    Ok(py_round_n(min_stroke_width + inner, 2))
}

pub fn compile_hpgl2(header: &[Vec<u8>], commands: &[Vec<u8>]) -> Vec<u8> {
    let mut out = PRELUDE.to_vec();
    for h in header {
        out.extend_from_slice(h);
    }
    for c in commands {
        out.extend_from_slice(c);
    }
    out.extend_from_slice(EPILOG);
    out
}

pub fn pe_encode(value: f64, frac_bits: i64, base: i64) -> Result<Vec<u8>, PyErr> {
    let mut value = value;
    if frac_bits != 0 {
        if frac_bits < 0 {
            return Err("ValueError");
        }
        if frac_bits > 1023 {
            return Err("OverflowError");
        }
        value *= 2f64.powi(frac_bits as i32);
    }
    let mut x = round_int(value)?;
    x = if x >= 0 { x * 2 } else { x.abs() * 2 + 1 };
    let byte = |v: i128| -> Result<u8, PyErr> {
        if (0..256).contains(&v) {
            Ok(v as u8)
        } else {
            Err("ValueError")
        }
    };
    let mut chars: Vec<u8> = vec![];
    let b = base as i128;
    while x >= b {
        if b == 0 {
            return Err("ZeroDivisionError");
        }
        if b < 0 {
            return Err("ValueError");
        }
        chars.push(byte(63 + x % b)?);
        x /= b;
    }
    chars.push(byte(if base == 64 { 191 + x } else { 95 + x })?);
    Ok(chars)
}

pub fn polyline_encoder(vertices: &[P2], frac_bits: i64, base: i64) -> Result<Vec<u8>, PyErr> {
    let mut cmd: Vec<u8> = if base == 32 { b"PE7".to_vec() } else { b"PE".to_vec() };
    if frac_bits != 0 {
        cmd.push(b'>');
        cmd.extend(pe_encode(frac_bits as f64, 0, base)?);
    }
    cmd.extend_from_slice(b"<=");
    let mut data = cmd;
    let mut current = *vertices.first().ok_or("IndexError")?;
    data.extend(pe_encode(current.0, frac_bits, base)?);
    data.extend(pe_encode(current.1, frac_bits, base)?);
    for v in &vertices[1..] {
        data.extend(pe_encode(v.0 - current.0, frac_bits, base)?);
        data.extend(pe_encode(v.1 - current.1, frac_bits, base)?);
        current = *v;
    }
    data.push(b';');
    Ok(data)
}

fn sub(a: P2, b: P2) -> P2 {
    (a.0 - b.0, a.1 - b.1)
}

/// Vec2 `2.0 * v / 3.0`: multiply, then multiply by the reciprocal.
fn two_thirds(v: P2) -> P2 {
    let r = 1.0 / 3.0;
    ((2.0 * v.0) * r, (2.0 * v.1) * r)
}

#[derive(PartialEq, Clone, Copy)]
enum Prev {
    Move,
    Line,
    Curve,
}

pub fn path_encoder(path: &Path2d, decimal_places: Option<i64>) -> Result<Vec<u8>, PyErr> {
    let mut current = path.start().map_err(shape)?;
    let x = rnd(current.0, decimal_places)?;
    let y = rnd(current.1, decimal_places)?;
    let mut data = format!("PU;PA{},{};PD;", x.g(), y.g()).into_bytes();
    let mut prev = Prev::Move;
    if !path.is_empty() {
        let mut commands: Vec<Vec<u8>> = vec![];
        for cmd in path.commands() {
            let (end, kind) = match cmd {
                PathCmd::Line(e) => (e, 0),
                PathCmd::Curve3 { end, .. } => (end, 1),
                PathCmd::Curve4 { end, .. } => (end, 2),
                PathCmd::Move(e) => (e, 3),
            };
            let delta = sub(end, current);
            let xe = rnd(delta.0, decimal_places)?;
            let ye = rnd(delta.1, decimal_places)?;
            if kind == 0 {
                let coords = format!("{},{};", xe.g(), ye.g()).into_bytes();
                if prev == Prev::Line {
                    let last = commands.last_mut().unwrap();
                    last.pop();
                    last.push(b',');
                    last.extend(coords);
                } else {
                    let mut c = b"PR".to_vec();
                    c.extend(coords);
                    commands.push(c);
                }
                prev = Prev::Line;
            } else {
                let (c1, c2) = match cmd {
                    PathCmd::Curve3 { end, ctrl } => {
                        let control = sub(ctrl, current);
                        let end = sub(end, current);
                        let c1 = two_thirds(control);
                        let t = two_thirds(sub(control, end));
                        (c1, (end.0 + t.0, end.1 + t.1))
                    }
                    PathCmd::Curve4 { ctrl1, ctrl2, .. } => (sub(ctrl1, current), sub(ctrl2, current)),
                    _ => return Err("ValueError"),
                };
                let x1 = rnd(c1.0, decimal_places)?;
                let y1 = rnd(c1.1, decimal_places)?;
                let x2 = rnd(c2.0, decimal_places)?;
                let y2 = rnd(c2.1, decimal_places)?;
                let coords =
                    format!("{},{},{},{},{},{};", x1.g(), y1.g(), x2.g(), y2.g(), xe.g(), ye.g()).into_bytes();
                if prev == Prev::Curve {
                    let last = commands.last_mut().unwrap();
                    last.pop();
                    last.push(b',');
                    last.extend(coords);
                } else {
                    let mut c = b"BR".to_vec();
                    c.extend(coords);
                    commands.push(c);
                }
                prev = Prev::Curve;
            }
            current = end;
        }
        for c in commands {
            data.extend(c);
        }
    }
    data.extend_from_slice(b"PU;");
    Ok(data)
}

pub fn flatten_path(path: &Path2d) -> Result<Vec<P2>, PyErr> {
    path.flattening(MAX_FLATTEN, 4).map_err(shape)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Absolute,
    Relative,
    RelativeFixed,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub policy: Policy,
    pub min_lineweight: Option<f64>,
    pub lineweight_scaling: f64,
}

#[derive(Debug, Clone)]
pub struct Props {
    pub color: String,
    pub lineweight: f64,
    pub pen: i64,
}

#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub max_stroke_width: f64,
    pub min_stroke_width: f64,
    pub fixed_stroke_width: f64,
}

/// `layout.Page` size in mm: `round(size * to_mm_factor, 1)`.
pub fn page_in_mm(width: f64, height: f64, units: i64) -> Result<(f64, f64), PyErr> {
    let factor = match units {
        1 => 25.4,
        2 => 25.4 / 96.0,
        3 => 25.4 / 72.0,
        4 => 1.0,
        5 => 10.0,
        _ => return Err("ValueError"),
    };
    Ok((py_round_n(width * factor, 1), py_round_n(height * factor, 1)))
}

pub struct RenderBackend {
    curves: bool,
    factional_bits: i64,
    decimal_places: Option<i64>,
    base: i64,
    header: Vec<Vec<u8>>,
    data: Vec<Vec<u8>>,
    pens: Vec<(i64, Rgb)>,
    max_pens: i64,
    current_pen: i64,
    current_pen_width: f64,
    cache: HashMap<u64, f64>,
    min_lineweight: f64,
    lineweight_scaling: f64,
    policy: Policy,
    max_stroke_width: f64,
    min_stroke_width: f64,
    fixed_stroke_width: f64,
}

impl RenderBackend {
    pub fn new(
        page_mm: (f64, f64),
        settings: Settings,
        curves: bool,
        decimal_places: i64,
        base: i64,
    ) -> Result<Self, PyErr> {
        let max_size = if page_mm.1 > page_mm.0 { page_mm.1 } else { page_mm.0 };
        let max_sw = py_round_n(max_size * settings.max_stroke_width, 2);
        let header = vec![
            format!("PS{:.0},{:.0};", page_mm.0 * MM_TO_PLU, page_mm.1 * MM_TO_PLU).into_bytes(),
            b"FT1;PA;".to_vec(),
        ];
        Ok(RenderBackend {
            curves,
            factional_bits: round_int(decimal_places as f64 * 3.33)? as i64,
            decimal_places: if decimal_places != 0 { Some(decimal_places) } else { None },
            base,
            header,
            data: vec![],
            pens: vec![],
            max_pens: 256,
            current_pen: 0,
            current_pen_width: 0.0,
            cache: HashMap::new(),
            min_lineweight: 0.05,
            lineweight_scaling: 1.0,
            policy: Policy::Absolute,
            max_stroke_width: max_sw,
            min_stroke_width: py_round_n(max_sw * settings.min_stroke_width, 2),
            fixed_stroke_width: py_round_n(max_sw * settings.fixed_stroke_width, 2),
        })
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

    pub fn get_bytes(&self) -> Vec<u8> {
        let mut header = self.header.clone();
        let mut table = format!("NP{};", self.max_pens - 1).into_bytes();
        let mut pens = self.pens.clone();
        pens.sort_by_key(|p| p.0);
        for (index, rgb) in pens {
            table.extend(make_pc(index, rgb));
        }
        header.push(table);
        compile_hpgl2(&header, &self.data)
    }

    fn switch_current_pen(&mut self, pen_number: i64, rgb: Rgb) -> i64 {
        match self.pens.iter().find(|p| p.0 == pen_number).copied() {
            Some((_, pen_color)) => {
                if rgb != pen_color {
                    self.data.push(make_pc(DEFAULT_PEN, rgb));
                    return DEFAULT_PEN;
                }
                pen_number
            }
            None => {
                self.pens.push((pen_number, rgb));
                pen_number
            }
        }
    }

    fn set_pen(&mut self, pen_number: i64) {
        if self.current_pen == pen_number {
            return;
        }
        self.data.push(format!("SP{pen_number};").into_bytes());
        self.current_pen = pen_number;
    }

    fn set_pen_width(&mut self, width: f64) {
        if self.current_pen_width == width {
            return;
        }
        self.data.push(format!("PW{};", fmt_g(width)).into_bytes());
        self.current_pen_width = width;
    }

    fn enter_polygon_mode(&mut self, p: P2) -> Result<(), PyErr> {
        let x = rnd(p.0, self.decimal_places)?;
        let y = rnd(p.1, self.decimal_places)?;
        self.data.push(format!("PA;PU{},{};PM;", x.plain(), y.plain()).into_bytes());
        Ok(())
    }

    /// Mirrors the oracle: the cache key is the *processed* width in ABSOLUTE
    /// mode (`width` is rebound) and the cache is never cleared by `configure`.
    pub fn resolve_pen_width(&mut self, width: f64) -> Result<f64, PyErr> {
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
                stroke_width = py_round_n(width, 2);
            }
            Policy::Relative => {
                stroke_width = py_round_n(
                    map_lineweight_to_stroke_width(
                        width,
                        self.min_stroke_width,
                        self.max_stroke_width,
                        0.05,
                        2.11,
                    )?,
                    2,
                );
            }
            Policy::RelativeFixed => {}
        }
        self.cache.insert(key(width), stroke_width);
        Ok(stroke_width)
    }

    fn set_properties(&mut self, p: &Props) -> Result<(), PyErr> {
        let color = resolve_pen_color(&p.color)?;
        let width = self.resolve_pen_width(p.lineweight)?;
        let pen = self.switch_current_pen(p.pen, color);
        self.set_pen(pen);
        self.set_pen_width(width);
        Ok(())
    }

    fn add_polyline_encoded(&mut self, vertices: &[P2], p: &Props) -> Result<(), PyErr> {
        self.set_properties(p)?;
        let enc = polyline_encoder(vertices, self.factional_bits, self.base)?;
        self.data.push(enc);
        Ok(())
    }

    fn add_path(&mut self, path: &Path2d, p: &Props) -> Result<(), PyErr> {
        if self.curves && path.has_curves() {
            self.set_properties(p)?;
            let enc = path_encoder(path, self.decimal_places)?;
            self.data.push(enc);
            return Ok(());
        }
        let points = path.flattening(MAX_FLATTEN, 4).map_err(shape)?;
        self.add_polyline_encoded(&points, p)
    }

    pub fn draw_point(&mut self, pos: P2, p: &Props) -> Result<(), PyErr> {
        self.add_polyline_encoded(&[pos], p)
    }

    pub fn draw_line(&mut self, a: P2, b: P2, p: &Props) -> Result<(), PyErr> {
        self.add_polyline_encoded(&[a, b], p)
    }

    pub fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &Props) -> Result<(), PyErr> {
        for (a, b) in lines {
            self.add_polyline_encoded(&[*a, *b], p)?;
        }
        Ok(())
    }

    pub fn draw_path(&mut self, path: &Path2d, p: &Props) -> Result<(), PyErr> {
        for sub in path.sub_paths() {
            if sub.is_empty() {
                continue;
            }
            self.add_path(&sub, p)?;
        }
        Ok(())
    }

    pub fn draw_filled_paths(&mut self, paths: &[Path2d], p: &Props) -> Result<(), PyErr> {
        if paths.is_empty() {
            return Ok(());
        }
        self.enter_polygon_mode(paths[0].start().map_err(shape)?)?;
        for path in paths {
            for sub in path.sub_paths() {
                if sub.is_empty() {
                    continue;
                }
                self.add_path(&sub, p)?;
                self.data.push(b"PM1;".to_vec());
            }
        }
        self.data.push(b"PM2;FP;".to_vec());
        Ok(())
    }

    pub fn draw_filled_polygon(&mut self, points: &[P2], p: &Props) -> Result<(), PyErr> {
        if points.is_empty() {
            return Ok(());
        }
        self.enter_polygon_mode(points[0])?;
        self.add_polyline_encoded(points, p)?;
        self.data.push(b"PM2;FP;".to_vec());
        Ok(())
    }
}

impl crate::recorder::Sink for RenderBackend {
    fn set_background(&mut self, _color: &str) {}
    fn draw_point(&mut self, pos: P2, p: &RecProps) -> Result<(), PyErr> {
        RenderBackend::draw_point(self, pos, &rec_props(p))
    }
    fn draw_line(&mut self, a: P2, b: P2, p: &RecProps) -> Result<(), PyErr> {
        RenderBackend::draw_line(self, a, b, &rec_props(p))
    }
    fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &RecProps) -> Result<(), PyErr> {
        RenderBackend::draw_solid_lines(self, lines, &rec_props(p))
    }
    fn draw_path(&mut self, path: &Path2d, p: &RecProps) -> Result<(), PyErr> {
        RenderBackend::draw_path(self, path, &rec_props(p))
    }
    fn draw_filled_paths(&mut self, paths: &[Path2d], p: &RecProps) -> Result<(), PyErr> {
        RenderBackend::draw_filled_paths(self, paths, &rec_props(p))
    }
    fn draw_filled_polygon(&mut self, points: &[P2], p: &RecProps) -> Result<(), PyErr> {
        RenderBackend::draw_filled_polygon(self, points, &rec_props(p))
    }
    fn draw_image(&mut self, _p: &RecProps) {}
}

fn rec_props(p: &RecProps) -> Props {
    Props { color: p.color.clone(), lineweight: p.lineweight, pen: p.pen }
}

/// `PlotterBackend`: a `Recorder` that renders HPGL/2 through `RenderBackend`.
#[derive(Default)]
pub struct PlotterBackend {
    pub recorder: Recorder,
}

impl PlotterBackend {
    pub fn get_bytes(
        &mut self,
        page: &Page,
        settings: &OutSettings,
        render_box: Option<((f64, f64), (f64, f64))>,
        curves: bool,
        decimal_places: i64,
        base: i64,
    ) -> Result<Vec<u8>, PyErr> {
        let prep = match self.recorder.prepare(page, settings, render_box, false, false, true, 0.1 * MM_TO_PLU)? {
            Some(p) => p,
            None => return Ok(vec![]),
        };
        let s = &prep.settings;
        let mut backend = RenderBackend::new(
            (prep.page.width_in_mm(), prep.page.height_in_mm()),
            Settings {
                max_stroke_width: s.max_stroke_width,
                min_stroke_width: s.min_stroke_width,
                fixed_stroke_width: s.fixed_stroke_width,
            },
            curves,
            decimal_places,
            base,
        )?;
        self.recorder.replay_prepared(&prep, &mut backend)?;
        Ok(backend.get_bytes())
    }

    pub fn compatible(&mut self, page: &Page, settings: &OutSettings) -> Result<Vec<u8>, PyErr> {
        self.get_bytes(page, settings, None, false, 0, 32)
    }

    pub fn low_quality(&mut self, page: &Page, settings: &OutSettings) -> Result<Vec<u8>, PyErr> {
        self.get_bytes(page, settings, None, true, 0, 64)
    }

    pub fn normal_quality(&mut self, page: &Page, settings: &OutSettings) -> Result<Vec<u8>, PyErr> {
        self.get_bytes(page, settings, None, true, 1, 64)
    }

    pub fn high_quality(&mut self, page: &Page, settings: &OutSettings) -> Result<Vec<u8>, PyErr> {
        self.get_bytes(page, settings, None, true, 2, 64)
    }
}
