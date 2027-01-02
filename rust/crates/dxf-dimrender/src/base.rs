//! Port of `ezdxf.render.dim_base` (Tolerance, ExtensionLines, DimensionLine,
//! Arrows, Measurement, Geometry, BaseDimensionRenderer helpers).
//!
//! Vec2 math mirrors the Cython `Vec2` (libm `hypot`, `normalize` raises on a
//! zero vector, `lerp = a + (b-a)*f`).

use crate::R;
use dxf_math::constructions::{Arc, BBox, Line, V};
use dxf_math::construct2d::{decdeg2dms, xround};
use dxf_math::ucs::Ucs;
use dxf_math::Vec3;
use dxf_tools::render_small::arrows;
use serde_json::{json, Map, Value};

pub const DEG2RAD: f64 = std::f64::consts::PI / 180.0;
pub const RAD2DEG: f64 = 180.0 / std::f64::consts::PI;
const GRAD: f64 = 200.0 / std::f64::consts::PI;
const ANGLE_UNITS: [f64; 4] = [RAD2DEG, RAD2DEG, GRAD, 1.0];

/// Cython `isclose` of `ezdxf.acc.vector`.
pub fn isclose(a: f64, b: f64, rel_tol: f64, abs_tol: f64) -> bool {
    let diff = (b - a).abs();
    diff <= (rel_tol * b).abs() || diff <= (rel_tol * a).abs() || diff <= abs_tol
}

/// Python `a % b` for floats.
pub fn py_mod(a: f64, b: f64) -> f64 {
    let m = a % b;
    if m != 0.0 && (m < 0.0) != (b < 0.0) {
        m + b
    } else {
        m
    }
}

/// `dim_curved.to_radians`; Python's negative list indices wrap.
pub fn to_radians(value: f64, dimaunit: i64) -> f64 {
    let idx = if dimaunit < 0 { dimaunit + 4 } else { dimaunit };
    match usize::try_from(idx).ok().and_then(|i| ANGLE_UNITS.get(i)) {
        Some(u) => value / u,
        None => value / RAD2DEG,
    }
}

/// `dim_curved.format_angular_text`
pub fn format_angular_text(value: f64, angle_units: i64, dimrnd: Option<f64>, dimdec: i64, dimzin: i64, dimdsep: &str) -> R<String> {
    let decimal = |v: f64| format_text(v, dimrnd, Some(dimdec), dimzin, dimdsep);
    let dms = |v: f64| -> R<String> {
        let v = match dimrnd {
            Some(r) => xround(v, r),
            None => v,
        };
        let (d, m, s) = decdeg2dms(v);
        if dimdec > 4 {
            let places = (dimdec - 5) as usize;
            let s: f64 = format!("{:.*}", places, s).parse().map_err(|_| "ValueError")?;
            return Ok(format!("{:.0}°{:.0}'{}\"", d, m, decimal(s)?));
        }
        if dimdec > 2 {
            return Ok(format!("{:.0}°{:.0}'{:.0}\"", d, m, s));
        }
        if dimdec > 0 {
            return Ok(format!("{:.0}°{:.0}'", d, m));
        }
        Ok(format!("{:.0}°", d))
    };
    Ok(match angle_units {
        0 => decimal(value * RAD2DEG)? + "°",
        1 => dms(value * RAD2DEG)?,
        2 => decimal(value * GRAD)? + "g",
        3 => decimal(value)? + "r",
        _ => String::new(),
    })
}
pub const LINEWEIGHT_BYBLOCK: i64 = -2;
pub const DEFAULT_DIM_TEXT_STYLE: &str = "OpenSansCondensed-Light";
const PLUS_MINUS: &str = "±";
const DXF2000: &str = "AC1015";
const ZERO_DIV: &str = "ZeroDivisionError";
const ORIGIN_ZERO: [&str; 6] = ["ARCHTICK", "OBLIQUE", "DOTSMALL", "SMALL", "INTEGRAL", "NONE"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct V2 {
    pub x: f64,
    pub y: f64,
}

impl V2 {
    pub fn new(x: f64, y: f64) -> V2 {
        V2 { x, y }
    }

    pub fn t(self) -> V {
        (self.x, self.y)
    }

    pub fn add(self, o: V2) -> V2 {
        V2::new(self.x + o.x, self.y + o.y)
    }

    pub fn sub(self, o: V2) -> V2 {
        V2::new(self.x - o.x, self.y - o.y)
    }

    pub fn mul(self, f: f64) -> V2 {
        V2::new(self.x * f, self.y * f)
    }

    pub fn neg(self) -> V2 {
        V2::new(-self.x, -self.y)
    }

    pub fn mag(self) -> f64 {
        dxf_math::Vec2::from_xy(self.x, self.y).magnitude()
    }

    pub fn normalize(self, length: f64) -> R<V2> {
        let m = self.mag();
        if m == 0.0 {
            return Err(ZERO_DIV);
        }
        let f = length / m;
        Ok(V2::new(self.x * f, self.y * f))
    }

    pub fn lerp(self, o: V2, f: f64) -> V2 {
        V2::new(self.x + (o.x - self.x) * f, self.y + (o.y - self.y) * f)
    }

    pub fn orthogonal(self) -> V2 {
        V2::new(-self.y, self.x)
    }

    /// `orthogonal(ccw=False)`
    pub fn orthogonal_cw(self) -> V2 {
        V2::new(self.y, -self.x)
    }

    pub fn angle_deg(self) -> f64 {
        self.y.atan2(self.x) * RAD2DEG
    }

    /// `Vec2.isclose` with the default `rel_tol=1e-9, abs_tol=1e-12`.
    pub fn isclose(self, o: V2) -> bool {
        isclose(self.x, o.x, 1e-9, 1e-12) && isclose(self.y, o.y, 1e-9, 1e-12)
    }

    pub fn from_angle(angle: f64, length: f64) -> V2 {
        V2::new(angle.cos() * length, angle.sin() * length)
    }

    pub fn from_deg_angle(angle: f64, length: f64) -> V2 {
        V2::from_angle(angle * DEG2RAD, length)
    }

    pub fn dot(self, o: V2) -> f64 {
        self.x * o.x + self.y * o.y
    }

    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }

    pub fn distance(self, o: V2) -> f64 {
        dxf_math::Vec2::from_xy(self.x - o.x, self.y - o.y).magnitude()
    }

    pub fn rotate_deg(self, angle: f64) -> V2 {
        let a = self.y.atan2(self.x);
        V2::from_angle(a + angle * DEG2RAD, dxf_math::Vec2::from_xy(self.x, self.y).magnitude())
    }

    pub fn project(self, o: V2) -> R<V2> {
        let uv = self.normalize(1.0)?;
        Ok(uv.mul(uv.dot(o)))
    }

    pub fn json(self) -> Value {
        json!([self.x, self.y])
    }
}

pub fn v3j(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

pub fn v3(x: V2) -> Vec3 {
    Vec3::from_xyz(x.x, x.y, 0.0)
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        other => other.as_f64(),
    }
}

/// `DimStyleOverride.get/pop`: override dict first, then the DIMSTYLE.
#[derive(Clone, Debug, Default)]
pub struct Style {
    pub over: Map<String, Value>,
    pub base: Map<String, Value>,
}

impl Style {
    pub fn get(&self, k: &str) -> Option<&Value> {
        self.over.get(k).or_else(|| self.base.get(k))
    }

    pub fn f(&self, k: &str, d: f64) -> f64 {
        self.get(k).and_then(num).unwrap_or(d)
    }

    pub fn opt_f(&self, k: &str) -> Option<f64> {
        self.get(k).and_then(num)
    }

    pub fn i(&self, k: &str, d: i64) -> i64 {
        self.get(k).and_then(num).map(|f| f as i64).unwrap_or(d)
    }

    pub fn b(&self, k: &str, d: bool) -> bool {
        match self.get(k) {
            Some(v) => truthy(v),
            None => d,
        }
    }

    pub fn s(&self, k: &str, d: &str) -> String {
        match self.get(k) {
            Some(Value::String(s)) => s.clone(),
            _ => d.to_string(),
        }
    }

    pub fn pop(&mut self, k: &str) -> Option<Value> {
        let v = self.get(k).cloned();
        self.over.remove(k);
        v
    }

    pub fn decimal_separator(&self) -> String {
        let d = self.i("dimdsep", 0);
        if d == 0 {
            ",".to_string()
        } else {
            char::from_u32(d as u32).map(|c| c.to_string()).unwrap_or_default()
        }
    }

    pub fn arrow_names(&self) -> (String, String) {
        let dimtsz = self.f("dimtsz", 0.0);
        if dimtsz != 0.0 {
            return (String::new(), String::new());
        }
        if self.b("dimsah", false) {
            (self.s("dimblk1", ""), self.s("dimblk2", ""))
        } else {
            let blk = self.s("dimblk", "");
            (blk.clone(), blk)
        }
    }
}

pub fn format_text(value: f64, dimrnd: Option<f64>, dimdec: Option<i64>, dimzin: i64, dimdsep: &str) -> R<String> {
    let value = match dimrnd {
        Some(r) => xround(value, r),
        None => value,
    };
    let (text, dimzin) = match dimdec {
        None => (format!("{:.6}", value), dimzin | 8),
        Some(d) => (format!("{:.*}", d.max(0) as usize, value), dimzin),
    };
    let leading = dimzin & 4 != 0;
    let pending = dimzin & 8 != 0;
    let mut text = dxf_tools::strtools::suppress_zeros(&text, leading, pending).map_err(|_| "ValueError")?;
    if dimdsep != "." {
        text = text.replace('.', dimdsep);
    }
    Ok(text)
}

/// `dimpost.replace("<>", "{}", 1).format(text)` for the practical subset:
/// `{{`/`}}` escapes and plain `{}` fields; anything else is not ported.
pub fn apply_dimpost(text: &str, dimpost: &str) -> R<String> {
    if !dimpost.contains("<>") {
        return Err("DXFValueError");
    }
    let fmt = dimpost.replacen("<>", "{}", 1);
    let chars: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut auto = 0;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match (c, next) {
            ('{', Some('{')) => {
                out.push('{');
                i += 2;
            }
            ('}', Some('}')) => {
                out.push('}');
                i += 2;
            }
            ('{', Some('}')) => {
                if auto > 0 {
                    return Err("IndexError");
                }
                auto += 1;
                out.push_str(text);
                i += 2;
            }
            ('{', _) | ('}', _) => return Err("ValueError"),
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    Ok(out)
}

fn sign_char(v: f64) -> &'static str {
    if v < 0.0 {
        "-"
    } else if v > 0.0 {
        "+"
    } else {
        " "
    }
}

#[derive(Clone, Debug)]
pub struct Tolerance {
    pub text_width_factor: f64,
    pub dim_scale: f64,
    pub has_tolerance: bool,
    pub has_limits: bool,
    pub text_scale_factor: f64,
    pub text_decimal_separator: String,
    pub line_spacing: f64,
    pub minimum: f64,
    pub maximum: f64,
    pub decimal_places: i64,
    pub valign: i64,
    pub suppress_zeros: i64,
    pub text: String,
    pub text_height: f64,
    pub text_width: f64,
    pub text_upper: String,
    pub text_lower: String,
    pub char_height: f64,
    pub angular_units: Option<i64>,
}

impl Tolerance {
    pub fn new(st: &Style, cap_height: f64, width_factor: f64, dim_scale: f64) -> R<Tolerance> {
        Tolerance::with_angular(st, cap_height, width_factor, dim_scale, None)
    }

    /// `AngularTolerance` when `angular_units` is set: formatting and limits are
    /// done in angular units, like the oracle subclass.
    pub fn with_angular(st: &Style, cap_height: f64, width_factor: f64, dim_scale: f64, angular_units: Option<i64>) -> R<Tolerance> {
        let has_tolerance = st.b("dimtol", false);
        let has_limits = if has_tolerance { false } else { st.b("dimlim", false) };
        let text_scale_factor = st.f("dimtfac", 0.5);
        let mut t = Tolerance {
            text_width_factor: width_factor,
            dim_scale,
            has_tolerance,
            has_limits,
            text_scale_factor,
            text_decimal_separator: st.decimal_separator(),
            line_spacing: 1.35,
            minimum: st.f("dimtm", 0.0),
            maximum: st.f("dimtp", 0.0),
            decimal_places: st.i("dimtdec", 2),
            valign: st.i("dimtolj", 0),
            suppress_zeros: st.i("dimtzin", 0),
            text: String::new(),
            text_height: 0.0,
            text_width: 0.0,
            text_upper: String::new(),
            text_lower: String::new(),
            char_height: cap_height * text_scale_factor * dim_scale,
            angular_units,
        };
        if t.has_tolerance {
            t.init_tolerance()?;
        } else if t.has_limits {
            t.text_height = t.char_height + (t.text_height * t.line_spacing);
        }
        if let Some(units) = angular_units {
            t.update_tolerance_text(to_radians(t.maximum, units), to_radians(t.minimum, units))?;
        }
        Ok(t)
    }

    pub fn enabled(&self) -> bool {
        self.has_tolerance || self.has_limits
    }

    pub fn disable(&mut self) {
        self.has_tolerance = false;
        self.has_limits = false;
    }

    fn init_tolerance(&mut self) -> R<()> {
        if self.minimum == self.maximum {
            self.text_height = self.char_height;
            self.text_width = self.get_text_width(&self.text.clone(), &self.text.clone());
        } else {
            self.text_height = self.char_height + (self.text_height * self.line_spacing);
            self.text_width = self.get_text_width(&self.text_upper.clone(), &self.text_lower.clone());
        }
        self.update_tolerance_text(self.maximum, self.minimum)
    }

    pub fn update_tolerance_text(&mut self, upper: f64, lower: f64) -> R<()> {
        if upper == lower {
            self.text = format!("{}{}", PLUS_MINUS, self.format_text(upper.abs())?);
        } else {
            self.text_upper = format!("{}{}", sign_char(upper), self.format_text(upper.abs())?);
            self.text_lower = format!("{}{}", sign_char(lower * -1.0), self.format_text(lower.abs())?);
        }
        Ok(())
    }

    pub fn format_text(&self, value: f64) -> R<String> {
        if let Some(units) = self.angular_units {
            return format_angular_text(value, units, None, self.decimal_places, self.suppress_zeros, &self.text_decimal_separator);
        }
        format_text(value, None, Some(self.decimal_places), self.suppress_zeros, &self.text_decimal_separator)
    }

    pub fn get_text_width(&self, upr: &str, lwr: &str) -> f64 {
        let count = upr.chars().count().max(lwr.chars().count());
        self.text_height * self.text_width_factor * count as f64
    }

    pub fn compile_mtext(&self, text: &str) -> String {
        if self.has_tolerance {
            let align = self.valign.max(0).min(2);
            if self.text.is_empty() {
                format!(
                    "\\A{};{}{{\\H{:.2}x;\\S{}^ {};}}",
                    align, text, self.text_scale_factor, self.text_upper, self.text_lower
                )
            } else {
                format!("\\A{};{}{{\\H{:.2}x;{}}}", align, text, self.text_scale_factor, self.text)
            }
        } else if self.has_limits {
            format!("{{\\H{:.2}x;\\S{}^ {};}}", self.text_scale_factor, self.text_upper, self.text_lower)
        } else {
            text.to_string()
        }
    }

    pub fn update_limits(&mut self, measurement: f64) -> R<()> {
        let (upper, lower) = match self.angular_units {
            Some(u) => (measurement + to_radians(self.maximum, u), measurement - to_radians(self.minimum, u)),
            None => (measurement + self.maximum, measurement - self.minimum),
        };
        self.text_upper = self.format_text(upper)?;
        self.text_lower = self.format_text(lower)?;
        self.text_width = self.get_text_width(&self.text_upper, &self.text_lower);
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct ExtensionLines {
    pub color: i64,
    pub linetype1: String,
    pub linetype2: String,
    pub lineweight: i64,
    pub suppress1: bool,
    pub suppress2: bool,
    pub extension_above: f64,
    pub offset: f64,
    pub has_fixed_length: bool,
    pub length_below: f64,
}

impl ExtensionLines {
    pub fn new(st: &Style, default_color: i64, scale: f64) -> ExtensionLines {
        let extension_above = st.f("dimexe", 0.0) * scale;
        ExtensionLines {
            color: st.i("dimclre", default_color),
            linetype1: st.s("dimltex1", ""),
            linetype2: st.s("dimltex2", ""),
            lineweight: st.i("dimlwe", LINEWEIGHT_BYBLOCK),
            suppress1: st.b("dimse1", false),
            suppress2: st.b("dimse2", false),
            extension_above,
            offset: st.f("dimexo", 0.0) * scale,
            has_fixed_length: st.b("dimfxlon", false),
            length_below: st.f("dimfxl", extension_above) * scale,
        }
    }

    pub fn dxfattribs(&self, num: i64) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("color".into(), json!(self.color));
        let lt = if num == 1 { &self.linetype1 } else { &self.linetype2 };
        if !lt.is_empty() {
            m.insert("linetype".into(), json!(lt));
        }
        if self.lineweight != LINEWEIGHT_BYBLOCK {
            m.insert("lineweight".into(), json!(self.lineweight));
        }
        m
    }
}

#[derive(Clone, Debug)]
pub struct DimensionLine {
    pub color: i64,
    pub extension: f64,
    pub linetype: String,
    pub lineweight: i64,
    pub suppress1: bool,
    pub suppress2: bool,
    pub has_dim_line_if_text_outside: bool,
}

impl DimensionLine {
    pub fn new(st: &Style, default_color: i64, scale: f64) -> DimensionLine {
        DimensionLine {
            color: st.i("dimclrd", default_color),
            extension: st.f("dimdle", 0.0) * scale,
            linetype: st.s("dimltype", ""),
            lineweight: st.i("dimlwd", LINEWEIGHT_BYBLOCK),
            suppress1: st.b("dimsd1", false),
            suppress2: st.b("dimsd2", false),
            has_dim_line_if_text_outside: st.b("dimtofl", true),
        }
    }

    pub fn dxfattribs(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("color".into(), json!(self.color));
        if !self.linetype.is_empty() {
            m.insert("linetype".into(), json!(self.linetype));
        }
        if self.lineweight != LINEWEIGHT_BYBLOCK {
            m.insert("lineweight".into(), json!(self.lineweight));
        }
        m
    }
}

#[derive(Clone, Debug)]
pub struct Arrows {
    pub color: i64,
    pub tick_size: f64,
    pub arrow1_name: String,
    pub arrow2_name: String,
    pub arrow_size: f64,
    pub suppress1: bool,
    pub suppress2: bool,
}

impl Arrows {
    pub fn new(st: &Style, color: i64, scale: f64) -> Arrows {
        let tick_size = st.f("dimtsz", 0.0) * scale;
        let mut a = Arrows {
            color: st.i("dimclrd", color),
            tick_size,
            arrow1_name: String::new(),
            arrow2_name: String::new(),
            arrow_size: st.f("dimasz", 0.25) * scale,
            suppress1: false,
            suppress2: false,
        };
        if tick_size > 0.0 {
            a.arrow_size = tick_size * 2.0;
        } else {
            let (n1, n2) = st.arrow_names();
            a.arrow1_name = n1;
            a.arrow2_name = n2;
        }
        a
    }

    pub fn has_ticks(&self) -> bool {
        self.tick_size > 0.0
    }

    pub fn dxfattribs(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("color".into(), json!(self.color));
        m
    }
}

pub fn has_arrow_extension(name: &str) -> bool {
    arrows::contains(name) && !ORIGIN_ZERO.contains(&name)
}

#[derive(Clone, Debug)]
pub struct StyleInfo {
    pub name: String,
    pub height: Option<f64>,
    pub width: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct DocInfo {
    pub dxfversion: String,
    pub styles: Vec<StyleInfo>,
    pub blocks: Vec<String>,
}

impl DocInfo {
    pub fn style(&self, name: &str) -> Option<&StyleInfo> {
        self.styles.iter().find(|s| s.name.to_lowercase() == name.to_lowercase())
    }

    pub fn has_block(&self, name: &str) -> bool {
        self.blocks.iter().any(|b| b.to_lowercase() == name.to_lowercase())
    }
}

#[derive(Clone, Debug)]
pub struct Measurement {
    pub raw_value: f64,
    pub value: f64,
    pub text: String,
    pub user_location: Option<V2>,
    pub relative_user_location: bool,
    pub text_shift_h: f64,
    pub text_shift_v: f64,
    pub text_attachment_point: i64,
    pub measurement_factor: f64,
    pub text_style_name: String,
    pub text_height: f64,
    pub text_width_factor: f64,
    pub stored_dim_text: String,
    pub text_gap: f64,
    pub user_text_rotation: Option<f64>,
    pub text_rotation: Option<f64>,
    pub text_color: i64,
    pub text_round: Option<f64>,
    pub decimal_places: i64,
    pub angular_decimal_places: i64,
    pub suppress_zeros: i64,
    pub angular_suppress_zeros: i64,
    pub decimal_separator: String,
    pub text_post_process_format: String,
    pub text_fill: i64,
    pub text_fill_color: i64,
    pub text_box_fill_scale: f64,
    pub text_halign: i64,
    pub text_valign: i64,
    pub text_vertical_position: f64,
    pub text_movement_rule: i64,
    pub has_leader: bool,
    pub text_inside_horizontal: bool,
    pub text_outside_horizontal: bool,
    pub force_text_inside: bool,
    pub text_fitting_rule: i64,
    pub angle_units: i64,
    pub has_arc_length_prefix: bool,
    pub text_is_outside: bool,
    pub text_location: V2,
    pub is_wide_text: bool,
    pub has_upside_down_correction: bool,
    pub kind: MeasureKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MeasureKind {
    Length,
    Angle,
    ArcLength,
}

fn opt_v2(v: Option<Value>) -> Option<V2> {
    let v = v?;
    let a = v.as_array()?;
    Some(V2::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?))
}

impl Measurement {
    pub fn new(st: &mut Style, doc: &DocInfo, dim: &Dim, color: i64, scale: f64) -> Measurement {
        let user_location = opt_v2(st.pop("user_location"));
        let relative_user_location = st.pop("relative_user_location").map(|v| truthy(&v)).unwrap_or(false);
        let text_shift_h = st.pop("text_shift_h").and_then(|v| num(&v)).unwrap_or(0.0);
        let text_shift_v = st.pop("text_shift_v").and_then(|v| num(&v)).unwrap_or(0.0);

        let mut style_name = st.s("dimtxsty", DEFAULT_DIM_TEXT_STYLE);
        if doc.style(&style_name).is_none() {
            style_name = "Standard".to_string();
        }
        let ts = doc.style(&style_name);
        let mut height = ts.and_then(|s| s.height).unwrap_or(0.0);
        if height == 0.0 {
            height = st.f("dimtxt", 1.0);
        }
        let text_movement_rule = st.i("dimtmove", 2);
        Measurement {
            raw_value: 0.0,
            value: 0.0,
            text: String::new(),
            user_location,
            relative_user_location,
            text_shift_h,
            text_shift_v,
            text_attachment_point: 5,
            measurement_factor: st.f("dimlfac", 1.0),
            text_style_name: style_name,
            text_height: height * scale,
            text_width_factor: ts.and_then(|s| s.width).unwrap_or(1.0),
            stored_dim_text: dim.text.clone(),
            text_gap: st.f("dimgap", 0.625) * scale,
            user_text_rotation: dim.text_rotation,
            text_rotation: dim.text_rotation,
            text_color: st.i("dimclrt", color),
            text_round: st.opt_f("dimrnd"),
            decimal_places: st.i("dimdec", 2),
            angular_decimal_places: st.i("dimadec", 2),
            suppress_zeros: st.i("dimzin", 8),
            angular_suppress_zeros: st.i("dimazin", 2),
            decimal_separator: st.decimal_separator(),
            text_post_process_format: st.s("dimpost", ""),
            text_fill: st.i("dimtfill", 0),
            text_fill_color: st.i("dimtfillclr", 1),
            text_box_fill_scale: 1.1,
            text_halign: st.i("dimjust", 0),
            text_valign: st.i("dimtad", 0),
            text_vertical_position: st.f("dimtvp", 0.0),
            text_movement_rule,
            has_leader: user_location.is_some() && text_movement_rule == 1,
            text_inside_horizontal: st.b("dimtih", false),
            text_outside_horizontal: st.b("dimtoh", false),
            force_text_inside: st.b("dimtix", false),
            text_fitting_rule: st.i("dimatfit", 2),
            angle_units: st.i("dimaunit", 0),
            has_arc_length_prefix: st.i("dimarcsym", 2) == 0,
            text_is_outside: false,
            text_location: V2::new(0.0, 0.0),
            is_wide_text: false,
            has_upside_down_correction: false,
            kind: MeasureKind::Length,
        }
    }

    pub fn text_is_inside(&self) -> bool {
        !self.text_is_outside
    }

    pub fn has_relative_text_movement(&self) -> bool {
        self.text_shift_h != 0.0 || self.text_shift_v != 0.0
    }

    pub fn apply_text_shift(&self, location: V2, text_rotation: f64) -> V2 {
        location.add(V2::new(self.text_shift_h, self.text_shift_v).rotate_deg(text_rotation))
    }

    pub fn vertical_placement(&self) -> f64 {
        match self.text_valign {
            0 => 0.0,
            4 => -1.0,
            _ => 1.0,
        }
    }

    pub fn text_vertical_distance(&self) -> f64 {
        if self.text_valign == 0 {
            self.text_height * self.text_vertical_position
        } else {
            (self.text_height / 2.0 + self.text_gap) * self.vertical_placement()
        }
    }

    pub fn text_width(&self, text: &str) -> f64 {
        let char_width = self.text_height * self.text_width_factor;
        text.chars().count() as f64 * char_width
    }

    pub fn text_override(&self, measurement: f64) -> R<String> {
        let text = &self.stored_dim_text;
        if text == " " {
            return Ok(String::new());
        }
        let formatted = self.format_text(measurement)?;
        if !text.is_empty() {
            return Ok(text.replacen("<>", &formatted, 1));
        }
        Ok(formatted)
    }

    pub fn location_override(&mut self, location: V2, leader: bool, relative: bool) {
        self.user_location = Some(location);
        self.text_movement_rule = if leader { 1 } else { 2 };
        self.relative_user_location = relative;
        self.text_is_outside = true;
    }

    pub fn update(&mut self, raw: f64) -> R<()> {
        self.raw_value = raw;
        self.value = if self.kind == MeasureKind::Angle { raw } else { raw * self.measurement_factor };
        self.text = self.text_override(self.value)?;
        Ok(())
    }

    pub fn format_text(&self, value: f64) -> R<String> {
        let mut text = if self.kind == MeasureKind::Angle {
            format_angular_text(
                value,
                self.angle_units,
                None,
                self.angular_decimal_places,
                self.angular_suppress_zeros << 2,
                &self.decimal_separator,
            )?
        } else {
            format_text(value, self.text_round, Some(self.decimal_places), self.suppress_zeros, &self.decimal_separator)?
        };
        if self.kind == MeasureKind::ArcLength && self.has_arc_length_prefix {
            text = format!("( {}", text);
        }
        if !self.text_post_process_format.is_empty() {
            return apply_dimpost(&text, &self.text_post_process_format);
        }
        Ok(text)
    }
}

/// DIMENSION entity attributes the renderer reads and writes.
#[derive(Clone, Debug)]
pub struct Dim {
    pub layer: String,
    pub color: i64,
    pub text: String,
    pub defpoint: Vec3,
    pub defpoint2: Vec3,
    pub defpoint3: Vec3,
    pub angle: f64,
    pub oblique_angle: Option<f64>,
    pub text_rotation: Option<f64>,
    pub text_midpoint: Option<Vec3>,
    pub extrusion: Option<Vec3>,
    pub defpoint4: Option<Vec3>,
    pub defpoint5: Option<Vec3>,
    pub is_arc: bool,
    pub dimtype: i64,
}

fn pv3(v: &Value) -> Vec3 {
    let a = v.as_array().expect("point");
    let g = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    Vec3::from_xyz(g(0), g(1), g(2))
}

impl Dim {
    pub fn from_json(v: &Value) -> Dim {
        let opt = |k: &str| v.get(k).and_then(Value::as_f64);
        let pt = |k: &str| v.get(k).filter(|x| !x.is_null()).map(pv3).unwrap_or(Vec3::from_xyz(0.0, 0.0, 0.0));
        Dim {
            layer: v.get("layer").and_then(Value::as_str).unwrap_or("0").to_string(),
            color: v.get("color").and_then(Value::as_i64).unwrap_or(256),
            text: v.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            defpoint: pt("defpoint"),
            defpoint2: pt("defpoint2"),
            defpoint3: pt("defpoint3"),
            angle: opt("angle").unwrap_or(0.0),
            oblique_angle: opt("oblique_angle"),
            text_rotation: opt("text_rotation"),
            text_midpoint: None,
            extrusion: None,
            defpoint4: v.get("defpoint4").filter(|x| !x.is_null()).map(pv3),
            defpoint5: v.get("defpoint5").filter(|x| !x.is_null()).map(pv3),
            is_arc: v.get("is_arc").and_then(Value::as_bool).unwrap_or(false),
            dimtype: v.get("dimtype").and_then(Value::as_i64).unwrap_or(0),
        }
    }
}

pub fn parse_ucs(v: &Value) -> R<Option<Ucs>> {
    if v.is_null() {
        return Ok(None);
    }
    let opt = |k: &str| v.get(k).filter(|x| !x.is_null()).map(pv3);
    let origin = opt("origin").unwrap_or(Vec3::from_xyz(0.0, 0.0, 0.0));
    Ucs::new(origin, opt("ux"), opt("uy"), opt("uz")).map(Some).map_err(|e| e.name())
}

pub fn parse_doc(v: &Value) -> DocInfo {
    let styles = v["styles"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|s| StyleInfo {
                    name: s["name"].as_str().unwrap_or("").to_string(),
                    height: s.get("height").and_then(Value::as_f64),
                    width: s.get("width").and_then(Value::as_f64),
                })
                .collect()
        })
        .unwrap_or_default();
    let blocks = v["blocks"]
        .as_array()
        .map(|a| a.iter().filter_map(|b| b.as_str().map(String::from)).collect())
        .unwrap_or_default();
    DocInfo { dxfversion: v["version"].as_str().unwrap_or("AC1021").to_string(), styles, blocks }
}

pub fn parse_style(dimstyle: &Value, over: &Value) -> Style {
    let m = |v: &Value| v.as_object().cloned().unwrap_or_default();
    Style { over: m(over), base: m(dimstyle) }
}

pub struct Geometry {
    pub ucs: Option<Ucs>,
    pub extrusion: Vec3,
    pub requires_extrusion: bool,
    pub supports_r2000: bool,
    pub text_box: Option<BBox>,
    pub entities: Vec<Value>,
}

impl Geometry {
    pub fn new(doc: &DocInfo, ucs: Option<Ucs>) -> Geometry {
        let extrusion = ucs.as_ref().map(|u| u.uz()).unwrap_or(Vec3::from_xyz(0.0, 0.0, 1.0));
        let requires_extrusion = !extrusion.isclose(Vec3::from_xyz(0.0, 0.0, 1.0), 1e-9, 1e-12);
        Geometry {
            ucs,
            extrusion,
            requires_extrusion,
            supports_r2000: doc.dxfversion.as_str() >= DXF2000,
            text_box: None,
            entities: vec![],
        }
    }

    pub fn has_text_box(&self) -> bool {
        self.text_box.map(|b| b.width > 0.0 && b.height > 0.0).unwrap_or(false)
    }

    pub fn to_ocs(&self, p: Vec3) -> R<Vec3> {
        match &self.ucs {
            Some(u) => u.to_ocs(p).map_err(|e| e.name()),
            None => Ok(p),
        }
    }

    pub fn to_wcs(&self, p: Vec3) -> Vec3 {
        match &self.ucs {
            Some(u) => match u.to_wcs(p) { Ok(v) => v, Err(_) => p },
            None => p,
        }
    }

    pub fn to_ocs_angle_deg(&self, a: f64) -> R<f64> {
        match &self.ucs {
            Some(u) => u.to_ocs_angle_deg(a).map_err(|e| e.name()),
            None => Ok(a),
        }
    }

    fn ocs2(&self, p: V2) -> R<V2> {
        let o = self.to_ocs(v3(p))?;
        Ok(V2::new(o.x, o.y))
    }

    fn push(&mut self, kind: &str, attribs: Map<String, Value>) {
        self.entities.push(json!({"type": kind, "attribs": Value::Object(attribs)}));
    }

    pub fn add_arrow_blockref(&mut self, name: &str, insert: V2, size: f64, rotation: f64, mut attribs: Map<String, Value>) -> R<()> {
        let insert = self.ocs2(insert)?;
        let rotation = self.to_ocs_angle_deg(rotation)?;
        attribs.insert("rotation".into(), json!(rotation));
        attribs.insert("xscale".into(), json!(size));
        attribs.insert("yscale".into(), json!(size));
        attribs.insert("name".into(), json!(arrows::block_name(name)));
        attribs.insert("insert".into(), v3j(v3(insert)));
        self.push("INSERT", attribs);
        Ok(())
    }

    pub fn add_blockref(&mut self, name: &str, insert: V2, rotation: f64, mut attribs: Map<String, Value>) -> R<()> {
        let insert = self.ocs2(insert)?;
        attribs.insert("rotation".into(), json!(self.to_ocs_angle_deg(rotation)?));
        attribs.insert("name".into(), json!(name));
        attribs.insert("insert".into(), v3j(v3(insert)));
        self.push("INSERT", attribs);
        Ok(())
    }

    pub fn add_text(&mut self, text: &str, pos: V2, rotation: f64, mut attribs: Map<String, Value>) -> R<()> {
        attribs.insert("rotation".into(), json!(self.to_ocs_angle_deg(rotation)?));
        attribs.insert("text".into(), json!(text));
        let p = v3j(v3(self.ocs2(pos)?));
        attribs.insert("insert".into(), p.clone());
        attribs.insert("halign".into(), json!(1));
        attribs.insert("valign".into(), json!(2));
        attribs.insert("align_point".into(), p);
        self.push("TEXT", attribs);
        Ok(())
    }

    pub fn add_mtext(&mut self, text: &str, pos: V2, rotation: f64, mut attribs: Map<String, Value>) -> R<()> {
        attribs.insert("rotation".into(), json!(self.to_ocs_angle_deg(rotation)?));
        attribs.insert("insert".into(), v3j(v3(self.ocs2(pos)?)));
        attribs.insert("text".into(), json!(text));
        self.push("MTEXT", attribs);
        Ok(())
    }

    pub fn to_ocs_angle_rad(&self, a: f64) -> R<f64> {
        match &self.ucs {
            Some(u) => u.to_ocs_angle_rad(a).map_err(|e| e.name()),
            None => Ok(a),
        }
    }

    /// `Geometry.add_arc`; angles in radians (UCS), `attribs` already merged
    /// with the default layer/color by the caller.
    pub fn add_arc(
        &mut self,
        center: V2,
        radius: f64,
        start_angle: f64,
        end_angle: f64,
        attribs: &Map<String, Value>,
        remove_hidden: bool,
    ) -> R<()> {
        let ocs_center = self.ocs2(center)?;
        let spans = match self.text_box {
            Some(tb) if remove_hidden && self.has_text_box() => visible_arcs(center, radius, start_angle, end_angle, &tb)?,
            _ => vec![(start_angle, end_angle)],
        };
        for (s, e) in spans {
            let mut m = attribs.clone();
            m.insert("center".into(), v3j(v3(ocs_center)));
            m.insert("radius".into(), json!(radius));
            m.insert("start_angle".into(), json!(self.to_ocs_angle_rad(s)? * RAD2DEG));
            m.insert("end_angle".into(), json!(self.to_ocs_angle_rad(e)? * RAD2DEG));
            self.push("ARC", m);
        }
        Ok(())
    }

    pub fn add_defpoints(&mut self, points: &[V2]) -> R<()> {
        for p in points {
            let o = self.to_ocs(v3(*p))?;
            let mut m = Map::new();
            m.insert("layer".into(), json!("Defpoints"));
            m.insert("location".into(), v3j(Vec3::from_xyz(o.x, o.y, 0.0)));
            self.push("POINT", m);
        }
        Ok(())
    }

    fn line_to_block(&mut self, start: V2, end: V2, attribs: &Map<String, Value>) -> R<()> {
        let mut m = attribs.clone();
        m.entry("layer").or_insert(json!("0"));
        m.insert("start".into(), v3j(v3(self.ocs2(start)?)));
        m.insert("end".into(), v3j(v3(self.ocs2(end)?)));
        self.push("LINE", m);
        Ok(())
    }

    pub fn add_line(&mut self, start: V2, end: V2, attribs: &Map<String, Value>, remove_hidden: bool) -> R<()> {
        let order = |a: V2, b: V2| -> (V2, V2) {
            if start.sub(a).mag() < start.sub(b).mag() {
                (a, b)
            } else {
                (b, a)
            }
        };
        if remove_hidden && self.has_text_box() {
            let tb = self.text_box.unwrap();
            let start_inside = tb.is_inside(start.t()) as i32;
            let end_inside = tb.is_inside(end.t()) as i32;
            let inside = start_inside + end_inside;
            if inside == 2 {
                return Ok(());
            } else if inside == 1 {
                let pts = tb.intersect(&Line { start: start.t(), end: end.t() });
                let p1 = match pts.len() {
                    1 => V2::new(pts[0].0, pts[0].1),
                    2 => order(V2::new(pts[0].0, pts[0].1), V2::new(pts[1].0, pts[1].1)).0,
                    _ => return Err("TypeError"),
                };
                let p2 = if end_inside == 1 { start } else { end };
                return self.line_to_block(p1, p2, attribs);
            } else {
                let pts = tb.intersect(&Line { start: start.t(), end: end.t() });
                if pts.len() == 2 {
                    let (p1, p2) = order(V2::new(pts[0].0, pts[0].1), V2::new(pts[1].0, pts[1].1));
                    self.line_to_block(start, p1, attribs)?;
                    return self.line_to_block(p2, end, attribs);
                }
            }
        }
        self.line_to_block(start, end, attribs)
    }
}

/// `dim_base.visible_arcs`
pub fn visible_arcs(center: V2, radius: f64, start_angle: f64, end_angle: f64, bx: &BBox) -> R<Vec<(f64, f64)>> {
    let tau = std::f64::consts::TAU;
    let mut angles: Vec<f64> = vec![];
    let start_angle = py_mod(start_angle, tau);
    let end_angle = py_mod(end_angle, tau);
    let arc = Arc::new(center.t(), radius, start_angle * RAD2DEG, end_angle * RAD2DEG, true);
    for line in bx.border_lines() {
        for p in arc.intersect_line(&line, 1e-10).map_err(|e| e.name())? {
            let angle = py_mod(V2::new(p.0 - center.x, p.1 - center.y).angle(), tau);
            match angles.last() {
                None => angles.push(angle),
                Some(last) if !isclose(*last, angle, 1e-9, 0.0) => angles.push(angle),
                _ => {}
            }
        }
    }
    if angles.len() == 2 {
        if start_angle > end_angle {
            angles = angles.iter().map(|a| if *a >= start_angle { *a } else { *a + tau }).collect();
        }
        angles.sort_by(|a, b| a.partial_cmp(b).unwrap());
        return Ok(vec![(start_angle, angles[0]), (angles[1], end_angle)]);
    }
    Ok(vec![(start_angle, end_angle)])
}

pub fn text_box(center: V2, width: f64, height: f64, angle: f64, hgap: f64, vgap: f64) -> BBox {
    BBox::new(center.t(), width + 2.0 * hgap, height + 2.0 * vgap, angle)
}

/// State and behaviour shared by all DIMENSION renderers.
pub struct Base {
    pub doc: DocInfo,
    pub dim: Dim,
    pub style: Style,
    pub geometry: Geometry,
    pub default_color: i64,
    pub default_layer: String,
    pub dim_scale: f64,
    pub dim_center_marks: i64,
    pub measurement: Measurement,
    pub dimension_line: DimensionLine,
    pub arrows: Arrows,
    pub extension_lines: ExtensionLines,
    pub tol: Tolerance,
}

impl Base {
    pub fn new(doc: DocInfo, dim: Dim, ucs: Option<Ucs>, style: Style) -> R<Base> {
        Base::with_kind(doc, dim, ucs, style, MeasureKind::Length)
    }

    pub fn with_kind(doc: DocInfo, dim: Dim, ucs: Option<Ucs>, mut style: Style, kind: MeasureKind) -> R<Base> {
        let geometry = Geometry::new(&doc, ucs);
        let default_color = dim.color;
        let default_layer = dim.layer.clone();
        let mut dim_scale = style.f("dimscale", 1.0);
        if dim_scale.abs() < 1e-9 {
            dim_scale = 1.0;
        }
        let dim_center_marks = style.i("dimcen", 0);
        let mut measurement = Measurement::new(&mut style, &doc, &dim, default_color, dim_scale);
        measurement.kind = kind;
        let dimension_line = DimensionLine::new(&style, default_color, dim_scale);
        let mut arrows = Arrows::new(&style, default_color, dim_scale);
        arrows.suppress1 = style.pop("suppress_arrow1").map(|v| truthy(&v)).unwrap_or(false);
        arrows.suppress2 = style.pop("suppress_arrow2").map(|v| truthy(&v)).unwrap_or(false);
        let extension_lines = ExtensionLines::new(&style, default_color, dim_scale);
        let angular = if kind == MeasureKind::Angle { Some(measurement.angle_units) } else { None };
        let tol = Tolerance::with_angular(&style, measurement.text_height, measurement.text_width_factor, dim_scale, angular)?;
        measurement.text_height = measurement.text_height.max(tol.text_height);
        Ok(Base {
            doc,
            dim,
            style,
            geometry,
            default_color,
            default_layer,
            dim_scale,
            dim_center_marks,
            measurement,
            dimension_line,
            arrows,
            extension_lines,
            tol,
        })
    }

    pub fn init_text_box(&self) -> BBox {
        let m = &self.measurement;
        text_box(
            m.text_location,
            self.total_text_width(),
            m.text_height,
            m.text_rotation.unwrap_or(0.0),
            0.0,
            m.text_gap * 0.75,
        )
    }

    pub fn render_prepare(&mut self) {
        if !self.geometry.supports_r2000 {
            self.tol.disable();
        }
    }

    pub fn total_text_width(&self) -> f64 {
        let mut width = 0.0;
        let text = &self.measurement.text;
        if !text.is_empty() {
            if self.tol.has_limits {
                width = self.tol.text_width;
            } else {
                width = self.measurement.text_width(text);
                if self.tol.has_tolerance {
                    width += self.tol.text_width;
                }
            }
        }
        width
    }

    fn default_attributes(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("layer".into(), json!(self.default_layer));
        m.insert("color".into(), json!(self.default_color));
        m
    }

    /// Like the oracle, the LINE gets only `dxfattribs` (not the default
    /// layer/color merged into `attribs`, which the oracle computes but drops).
    pub fn add_line(&mut self, start: V2, end: V2, dxfattribs: &Map<String, Value>, remove_hidden: bool) -> R<()> {
        self.geometry.add_line(start, end, dxfattribs, remove_hidden)
    }

    pub fn add_blockref(&mut self, name: &str, insert: V2, rotation: f64, scale: f64, dxfattribs: &Map<String, Value>) -> R<()> {
        let mut attribs = self.default_attributes();
        for (k, v) in dxfattribs {
            attribs.insert(k.clone(), v.clone());
        }
        if arrows::contains(name) {
            self.geometry.add_arrow_blockref(name, insert, scale, rotation, attribs)
        } else {
            if !self.doc.has_block(name) {
                return Err("DXFUndefinedBlockError");
            }
            if scale != 1.0 {
                attribs.insert("xscale".into(), json!(scale));
                attribs.insert("yscale".into(), json!(scale));
            }
            self.geometry.add_blockref(name, insert, rotation, attribs)
        }
    }

    pub fn add_text(&mut self, text: &str, pos: V2, rotation: f64) -> R<()> {
        let m = &self.measurement;
        let mut attribs = self.default_attributes();
        attribs.insert("style".into(), json!(m.text_style_name));
        attribs.insert("color".into(), json!(m.text_color));
        if self.geometry.supports_r2000 {
            attribs.insert("char_height".into(), json!(m.text_height));
            attribs.insert("attachment_point".into(), json!(m.text_attachment_point));
            if m.text_fill != 0 {
                attribs.insert("box_fill_scale".into(), json!(m.text_box_fill_scale));
                attribs.insert("bg_fill_color".into(), json!(m.text_fill_color));
                attribs.insert("bg_fill".into(), json!(if m.text_fill == 1 { 3 } else { 1 }));
            }
            self.geometry.add_mtext(text, pos, rotation, attribs)
        } else {
            attribs.insert("height".into(), json!(m.text_height));
            self.geometry.add_text(text, pos, rotation, attribs)
        }
    }

    /// `BaseDimensionRenderer.add_arc`: unlike `add_line`, the default
    /// layer/color are merged into the ARC attribs.
    pub fn add_arc(&mut self, center: V2, radius: f64, start: f64, end: f64, dxfattribs: &Map<String, Value>, remove_hidden: bool) -> R<()> {
        let mut attribs = self.default_attributes();
        for (k, v) in dxfattribs {
            attribs.insert(k.clone(), v.clone());
        }
        self.geometry.add_arc(center, radius, start, end, &attribs, remove_hidden)
    }

    pub fn add_leader(&mut self, p1: V2, p2: V2, p3: V2) -> R<()> {
        let mut m = Map::new();
        m.insert("color".into(), json!(self.dimension_line.color));
        self.add_line(p1, p2, &m, false)?;
        self.add_line(p2, p3, &m, false)
    }

    /// Error part of `DimStyleOverride.commit()` (called by `render()` when the
    /// override dict is not empty): `dim_style_attr_names_to_handles` resolves
    /// block and text style names and raises for unknown ones (DXF > R12).
    pub fn commit_check(&self) -> R<()> {
        if self.style.over.is_empty() || self.doc.dxfversion.as_str() <= "AC1009" {
            return Ok(());
        }
        for k in ["dimblk", "dimblk1", "dimblk2", "dimldrblk"] {
            let Some(v) = self.style.over.get(k) else { continue };
            let name = v.as_str().ok_or("AttributeError")?;
            if !arrows::contains(name) && !self.doc.has_block(name) {
                return Err("DXFKeyError");
            }
        }
        if let Some(v) = self.style.over.get("dimtxsty") {
            let name = v.as_str().ok_or("AttributeError")?;
            if self.doc.style(name).is_none() {
                return Err("DXFTableEntryError");
            }
        }
        Ok(())
    }

    pub fn compile_mtext(&self) -> String {
        let text = self.measurement.text.clone();
        if self.tol.enabled() {
            self.tol.compile_mtext(&text)
        } else {
            text
        }
    }
}

pub fn order_leader_points(p1: V2, p2: V2, p3: V2) -> (V2, V2) {
    if p1.sub(p2).mag() > p1.sub(p3).mag() {
        (p3, p2)
    } else {
        (p2, p3)
    }
}
