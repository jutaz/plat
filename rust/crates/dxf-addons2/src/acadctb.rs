//! Port of `ezdxf.addons.acadctb` (CTB/STB plot style tables).

use crate::inflate::{adler32, zlib_compress_stored, zlib_decompress};
use crate::pyfmt::py_repr;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub type E = &'static str;

pub const END_STYLE_OBJECT: i64 = 4;
pub const JOIN_STYLE_OBJECT: i64 = 5;
pub const FILL_STYLE_OBJECT: i64 = 73;
pub const DITHERING_ON: i64 = 1;
pub const GRAYSCALE_ON: i64 = 2;
pub const NAMED_COLOR: i64 = 4;
pub const AUTOMATIC: i64 = 0;
pub const OBJECT_LINEWEIGHT: i64 = 0;
pub const OBJECT_LINETYPE: i64 = 31;
pub const OBJECT_COLOR: i64 = -1;
pub const OBJECT_COLOR2: i64 = -1006632961;
pub const STYLE_COUNT: usize = 255;
pub const COLOR_RGB: i64 = 0xC2;
pub const COLOR_ACI: i64 = 0xC3;

pub const DEFAULT_LINE_WEIGHTS: [f32; 27] = [
    0.00, 0.05, 0.09, 0.10, 0.13, 0.15, 0.18, 0.20, 0.25, 0.30, 0.35, 0.40, 0.45, 0.50, 0.53, 0.60, 0.65, 0.70, 0.80, 0.90, 1.00,
    1.06, 1.20, 1.40, 1.58, 2.00, 2.11,
];

pub fn color_name(index: i64) -> String {
    format!("Color_{}", index + 1)
}

pub fn py_strip(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c))
}

pub fn get_bool_str(v: &str) -> Result<bool, E> {
    match v.to_uppercase().as_str() {
        "TRUE" => Ok(true),
        "FALSE" => Ok(false),
        _ => Err("ValueError"),
    }
}

fn py_int_str(s: &str) -> Result<i64, E> {
    py_strip(s).replace('_', "").parse::<i64>().map_err(|_| "ValueError")
}

fn py_float_str(s: &str) -> Result<f64, E> {
    py_strip(s).replace('_', "").parse::<f64>().map_err(|_| "ValueError")
}

pub fn to_int(v: &Value) -> Result<i64, E> {
    match v {
        Value::Bool(b) => Ok(*b as i64),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                return Ok(i);
            }
            let f = n.as_f64().unwrap();
            if f.is_nan() {
                return Err("ValueError");
            }
            if f.is_infinite() {
                return Err("OverflowError");
            }
            Ok(f.trunc() as i64)
        }
        Value::String(s) => py_int_str(s),
        _ => Err("TypeError"),
    }
}

pub fn to_float(v: &Value) -> Result<f64, E> {
    match v {
        Value::Bool(b) => Ok(*b as i64 as f64),
        Value::Number(n) => Ok(n.as_f64().unwrap()),
        Value::String(s) => py_float_str(s),
        _ => Err("TypeError"),
    }
}

fn to_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).to_string(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => py_repr(n.as_f64().unwrap()),
        },
        Value::Null => "None".to_string(),
        other => other.to_string(),
    }
}

fn get_bool_val(v: &Value) -> Result<bool, E> {
    match v {
        Value::String(s) => get_bool_str(s),
        Value::Bool(b) => Ok(*b),
        Value::Number(n) => Ok(n.as_f64().unwrap() != 0.0),
        Value::Null => Ok(false),
        _ => Ok(true),
    }
}

pub fn int2color(color: i64) -> (i64, i64, i64, i64) {
    ((color & 0xFF0000) >> 16, (color & 0xFF00) >> 8, color & 0xFF, (color & 0xFF000000) >> 24)
}

pub fn color2int(r: i64, g: i64, b: i64, color_type: i64) -> i64 {
    (-((color_type << 24) + (r << 16) + (g << 8) + b)) & 0xFFFFFFFF
}

pub fn mode_color2int(r: i64, g: i64, b: i64, color_type: i64) -> i64 {
    -color2int(r, g, b, color_type)
}

/// Python list/array index resolution (negative indices allowed).
pub fn pyidx(len: usize, i: i64) -> Option<usize> {
    let j = if i < 0 { i + len as i64 } else { i };
    if j < 0 || j >= len as i64 {
        None
    } else {
        Some(j as usize)
    }
}

#[derive(Clone, Debug)]
pub struct PlotStyle {
    pub parent: bool,
    pub index: i64,
    pub name: String,
    pub localized_name: String,
    pub description: String,
    pub color: i64,
    pub color_type: i64,
    pub mode_color: Option<i64>,
    pub color_policy: i64,
    pub physical_pen_number: i64,
    pub virtual_pen_number: i64,
    pub screen: i64,
    pub linepattern_size: f64,
    pub linetype: i64,
    pub adaptive_linetype: bool,
    pub lineweight: i64,
    pub end_style: i64,
    pub join_style: i64,
    pub fill_style: i64,
}

pub type Data = Map<String, Value>;

impl PlotStyle {
    pub fn new(index: i64, data: &Data, parent: bool) -> Result<PlotStyle, E> {
        let geti = |k: &str, d: i64| data.get(k).map_or(Ok(d), to_int);
        let gets = |k: &str, d: String| data.get(k).map_or(d, to_str);
        let name = gets("name", color_name(index));
        let localized_name = gets("localized_name", color_name(index));
        let description = gets("description", String::new());
        let color = geti("color", OBJECT_COLOR)?;
        let mut mode_color = None;
        if color != OBJECT_COLOR {
            mode_color = Some(geti("mode_color", color)?);
        }
        Ok(PlotStyle {
            parent,
            index,
            name,
            localized_name,
            description,
            color,
            color_type: COLOR_RGB,
            mode_color,
            color_policy: geti("color_policy", DITHERING_ON)?,
            physical_pen_number: geti("physical_pen_number", AUTOMATIC)?,
            virtual_pen_number: geti("virtual_pen_number", AUTOMATIC)?,
            screen: geti("screen", 100)?,
            linepattern_size: data.get("linepattern_size").map_or(Ok(0.5), to_float)?,
            linetype: geti("linetype", OBJECT_LINETYPE)?,
            adaptive_linetype: data.get("adaptive_linetype").map_or(Ok(true), get_bool_val)?,
            lineweight: geti("lineweight", OBJECT_LINEWEIGHT)?,
            end_style: geti("end_style", END_STYLE_OBJECT)?,
            join_style: geti("join_style", JOIN_STYLE_OBJECT)?,
            fill_style: geti("fill_style", FILL_STYLE_OBJECT)?,
        })
    }

    pub fn has_object_color(&self) -> bool {
        self.color == OBJECT_COLOR || self.color == OBJECT_COLOR2
    }

    pub fn get_color(&self) -> Result<Option<[i64; 3]>, E> {
        if self.has_object_color() {
            return Ok(None);
        }
        let m = self.mode_color.ok_or("AttributeError")?;
        let (r, g, b, _) = int2color(m);
        Ok(Some([r, g, b]))
    }

    pub fn color_type_prop(&self) -> Option<i64> {
        if self.has_object_color() {
            None
        } else {
            Some(self.color_type)
        }
    }

    pub fn set_color(&mut self, r: i64, g: i64, b: i64) {
        let m = mode_color2int(r, g, b, self.color_type);
        self.mode_color = Some(m);
        self.color = m;
    }

    pub fn set_object_color(&mut self) {
        self.color = OBJECT_COLOR;
        self.mode_color = Some(OBJECT_COLOR);
    }

    fn flag(&mut self, bit: i64, on: bool) {
        if on {
            self.color_policy |= bit;
        } else {
            self.color_policy &= !bit;
        }
    }

    pub fn write(&self, out: &mut String) {
        out.push_str(&format!(" {}{{\n", self.index));
        out.push_str(&format!("  name=\"{}\n", self.name));
        out.push_str(&format!("  localized_name=\"{}\n", self.localized_name));
        out.push_str(&format!("  description=\"{}\n", self.description));
        out.push_str(&format!("  color={}\n", self.color));
        if self.color != OBJECT_COLOR {
            if let Some(m) = self.mode_color {
                out.push_str(&format!("  mode_color={}\n", m));
            }
        }
        out.push_str(&format!("  color_policy={}\n", self.color_policy));
        out.push_str(&format!("  physical_pen_number={}\n", self.physical_pen_number));
        out.push_str(&format!("  virtual_pen_number={}\n", self.virtual_pen_number));
        out.push_str(&format!("  screen={}\n", self.screen));
        out.push_str(&format!("  linepattern_size={}\n", py_repr(self.linepattern_size)));
        out.push_str(&format!("  linetype={}\n", self.linetype));
        out.push_str(&format!("  adaptive_linetype={}\n", if self.adaptive_linetype { "TRUE" } else { "FALSE" }));
        out.push_str(&format!("  lineweight={}\n", self.lineweight));
        out.push_str(&format!("  fill_style={}\n", self.fill_style));
        out.push_str(&format!("  end_style={}\n", self.end_style));
        out.push_str(&format!("  join_style={}\n", self.join_style));
        out.push_str(" }\n");
    }

    pub fn dump(&self) -> Value {
        json!({
            "parent": self.parent, "index": self.index, "name": self.name, "localized_name": self.localized_name,
            "description": self.description, "_color": self.color, "_mode_color": self.mode_color,
            "_color_type": self.color_type, "color": self.get_color().ok().flatten(),
            "color_type": self.color_type_prop(), "color_policy": self.color_policy,
            "dithering": self.color_policy & DITHERING_ON != 0, "grayscale": self.color_policy & GRAYSCALE_ON != 0,
            "named_color": self.color_policy & NAMED_COLOR != 0, "has_object_color": self.has_object_color(),
            "aci": self.index + 1, "physical_pen_number": self.physical_pen_number,
            "virtual_pen_number": self.virtual_pen_number, "screen": self.screen,
            "linepattern_size": self.linepattern_size, "linetype": self.linetype,
            "adaptive_linetype": self.adaptive_linetype, "lineweight": self.lineweight,
            "end_style": self.end_style, "join_style": self.join_style, "fill_style": self.fill_style,
        })
    }
}

#[derive(Clone, Debug)]
pub enum Styles {
    Ctb(Vec<PlotStyle>),
    Stb(BTreeMap<String, PlotStyle>),
}

#[derive(Clone, Debug)]
pub struct Table {
    pub description: String,
    pub scale_factor: f64,
    pub apply_factor: bool,
    pub units: i64,
    pub lineweights: Vec<f32>,
    pub styles: Styles,
}

impl Table {
    pub fn new(named: bool, description: &str, scale_factor: f64, apply_factor: bool) -> Table {
        let styles = if named {
            let mut d = Data::new();
            d.insert("name".into(), json!("Normal"));
            d.insert("localized_name".into(), json!("Normal"));
            let mut m = BTreeMap::new();
            m.insert("Normal".to_string(), PlotStyle::new(0, &d, false).unwrap());
            Styles::Stb(m)
        } else {
            let mut v = vec![PlotStyle::new(256, &Data::new(), false).unwrap()];
            for i in 0..STYLE_COUNT {
                v.push(PlotStyle::new(i as i64, &Data::new(), true).unwrap());
            }
            Styles::Ctb(v)
        };
        Table {
            description: description.to_string(),
            scale_factor,
            apply_factor,
            units: 0,
            lineweights: DEFAULT_LINE_WEIGHTS.to_vec(),
            styles,
        }
    }

    pub fn is_named(&self) -> bool {
        matches!(self.styles, Styles::Stb(_))
    }

    pub fn get_lineweight_index(&mut self, lw: f64) -> i64 {
        if let Some(i) = self.lineweights.iter().position(|x| *x as f64 == lw) {
            return i as i64;
        }
        self.lineweights.push(lw as f32);
        self.lineweights.len() as i64 - 1
    }

    pub fn set_table_lineweight(&mut self, index: i64, lw: f64) -> i64 {
        match pyidx(self.lineweights.len(), index) {
            Some(i) => {
                self.lineweights[i] = lw as f32;
                index
            }
            None => {
                self.lineweights.push(lw as f32);
                self.lineweights.len() as i64 - 1
            }
        }
    }

    pub fn get_table_lineweight(&self, index: i64) -> Result<f64, E> {
        pyidx(self.lineweights.len(), index).map(|i| self.lineweights[i] as f64).ok_or("IndexError")
    }

    pub fn style_lineweight(&self, lineweight_index: i64, has_parent: bool) -> Result<f64, E> {
        if !has_parent {
            return Err("AssertionError");
        }
        self.get_table_lineweight(lineweight_index)
    }

    pub fn style_set_lineweight(&mut self, s: &mut PlotStyle, lw: f64) -> Result<(), E> {
        if !s.parent {
            return Err("AssertionError");
        }
        s.lineweight = self.get_lineweight_index(lw);
        Ok(())
    }

    pub fn ctb_slot(&self, aci: i64) -> Result<usize, E> {
        if 0 < aci && aci < 256 {
            Ok(aci as usize)
        } else {
            Err("IndexError")
        }
    }

    pub fn get_style(&self, key: &Value) -> Result<&PlotStyle, E> {
        match &self.styles {
            Styles::Ctb(v) => {
                let aci = key.as_i64().ok_or("TypeError")?;
                Ok(&v[self.ctb_slot(aci)?])
            }
            Styles::Stb(m) => m.get(key.as_str().ok_or("KeyError")?).ok_or("KeyError"),
        }
    }

    pub fn put_style(&mut self, key: &Value, style: PlotStyle) -> Result<(), E> {
        let slot = match &self.styles {
            Styles::Ctb(_) => Some(self.ctb_slot(key.as_i64().ok_or("TypeError")?)?),
            _ => None,
        };
        match &mut self.styles {
            Styles::Ctb(v) => {
                let mut style = style;
                style.parent = true;
                v[slot.unwrap()] = style;
            }
            Styles::Stb(m) => {
                m.insert(key.as_str().ok_or("TypeError")?.to_string(), style);
            }
        }
        Ok(())
    }

    pub fn new_style(&mut self, key: &Value, data: &Data, localized: Option<&str>) -> Result<PlotStyle, E> {
        match &self.styles {
            Styles::Ctb(_) => {
                let aci = key.as_i64().ok_or("TypeError")?;
                let mut s = PlotStyle::new(aci - 1, data, false)?;
                s.color_type = COLOR_RGB;
                self.put_style(key, s.clone())?;
                s.parent = true;
                Ok(s)
            }
            Styles::Stb(m) => {
                let name = key.as_str().ok_or("AttributeError")?;
                let mut d = data.clone();
                d.insert("name".into(), json!(name));
                let loc = match localized {
                    Some(l) if !l.is_empty() => l,
                    _ => name,
                };
                d.insert("localized_name".into(), json!(loc));
                let mut s = PlotStyle::new(m.len() as i64, &d, true)?;
                s.color_type = COLOR_ACI;
                s.flag(NAMED_COLOR, true);
                self.put_style(key, s.clone())?;
                Ok(s)
            }
        }
    }

    pub fn style_names(&self) -> Vec<String> {
        match &self.styles {
            Styles::Stb(m) => {
                let mut v = vec!["Normal".to_string()];
                v.extend(m.keys().filter(|k| *k != "Normal").cloned());
                v
            }
            _ => Vec::new(),
        }
    }

    pub fn del_style(&mut self, name: &str) -> Result<(), E> {
        match &mut self.styles {
            Styles::Stb(m) => {
                if name == "Normal" {
                    return Err("ValueError");
                }
                m.remove(name).map(|_| ()).ok_or("KeyError")
            }
            _ => Err("TypeError"),
        }
    }

    pub fn write_header(&self, out: &mut String) {
        out.push_str(&format!("description=\"{}\n", self.description));
        out.push_str(&format!("aci_table_available={}\n", if self.is_named() { "FALSE" } else { "TRUE" }));
        out.push_str(&format!("scale_factor={:.1}\n", self.scale_factor));
        out.push_str(&format!("apply_factor={}\n", if self.apply_factor { "TRUE" } else { "FALSE" }));
        out.push_str(&format!("custom_lineweight_display_units={}\n", self.units));
    }

    pub fn write_aci_table(&self, out: &mut String) {
        out.push_str("aci_table{\n");
        if let Styles::Ctb(v) = &self.styles {
            for s in &v[1..] {
                out.push_str(&format!(" {}=\"{}\n", s.index, color_name(s.index)));
            }
        }
        out.push_str("}\n");
    }

    pub fn write_plot_styles(&mut self, out: &mut String) {
        out.push_str("plot_style{\n");
        match &mut self.styles {
            Styles::Ctb(v) => {
                for s in &v[1..] {
                    s.write(out);
                }
            }
            Styles::Stb(m) => {
                let names: Vec<String> = {
                    let mut v = vec!["Normal".to_string()];
                    v.extend(m.keys().filter(|k| *k != "Normal").cloned());
                    v
                };
                for (i, n) in names.iter().enumerate() {
                    let s = m.get_mut(n).unwrap();
                    s.index = i as i64;
                    s.write(out);
                }
            }
        }
        out.push_str("}\n");
    }

    pub fn write_lineweights(&self, out: &mut String) {
        out.push_str("custom_lineweight_table{\n");
        for (i, w) in self.lineweights.iter().enumerate() {
            out.push_str(&format!(" {}={:.2}\n", i, *w as f64));
        }
        out.push_str("}\n");
    }

    pub fn write_content(&mut self, out: &mut String) {
        self.write_header(out);
        if !self.is_named() {
            self.write_aci_table(out);
        }
        self.write_plot_styles(out);
        self.write_lineweights(out);
    }

    /// Compressed file bytes. Python writes `struct.pack("LLL")` (native, 3x8 bytes).
    /// The body is a stored-block zlib stream (valid, byte-different from CPython).
    pub fn write(&mut self) -> Vec<u8> {
        let mut body = String::new();
        self.write_content(&mut body);
        body.push('\0');
        let comp = zlib_compress_stored(body.as_bytes());
        let mut out = b"PIAFILEVERSION_2.0,CTBVER1,compress\r\npmzlibcodec".to_vec();
        out.extend_from_slice(&(adler32(&comp) as u64).to_le_bytes());
        out.extend_from_slice(&(body.chars().count() as u64).to_le_bytes());
        out.extend_from_slice(&(comp.len() as u64).to_le_bytes());
        out.extend_from_slice(&comp);
        out
    }

    pub fn parse(&mut self, text: &str) -> Result<(), E> {
        let parser = parse_file(text)?;
        let get = |k: &str| parser.iter().find(|(n, _)| n == k).map(|(_, v)| v);
        let s_of = |v: &PVal| match v {
            PVal::S(s) => Ok(s.clone()),
            PVal::M(_) => Err("TypeError"),
        };
        self.description = match get("description") {
            Some(v) => s_of(v)?,
            None => String::new(),
        };
        self.scale_factor = match get("scale_factor") {
            Some(v) => py_float_str(&s_of(v)?)?,
            None => 1.0,
        };
        self.apply_factor = match get("apply_factor") {
            Some(v) => get_bool_str(&s_of(v)?)?,
            None => true,
        };
        self.units = match get("custom_lineweight_display_units") {
            Some(v) => py_int_str(&s_of(v)?)?,
            None => 0,
        };
        if let Some(v) = get("custom_lineweight_table") {
            let PVal::M(items) = v else { return Err("AttributeError") };
            self.lineweights = vec![0.0f32; items.iter().map(|(k, _)| k.clone()).collect::<std::collections::BTreeSet<_>>().len()];
            for (k, v) in items_dedup(items) {
                let i = py_int_str(&k)?;
                let f = py_float_str(&s_of(&v)?)?;
                let j = pyidx(self.lineweights.len(), i).ok_or("IndexError")?;
                self.lineweights[j] = f as f32;
            }
        }
        let styles = match get("plot_style") {
            Some(PVal::M(m)) => items_dedup(m),
            Some(PVal::S(_)) => return Err("AttributeError"),
            None => Vec::new(),
        };
        for (index, style) in styles {
            let index = py_int_str(&index)?;
            let PVal::M(sm) = style else { return Err("AttributeError") };
            let mut d = Data::new();
            for (k, v) in items_dedup(&sm) {
                if let PVal::S(s) = v {
                    d.insert(k, json!(s));
                } else {
                    return Err("TypeError");
                }
            }
            let mut s = PlotStyle::new(index, &d, false)?;
            if self.is_named() {
                s.color_type = COLOR_ACI;
                if let Styles::Stb(m) = &mut self.styles {
                    m.insert(s.name.clone(), s);
                }
            } else {
                s.color_type = COLOR_RGB;
                self.put_style(&json!(index + 1), s)?;
            }
        }
        Ok(())
    }

    pub fn dump(&self) -> Value {
        let styles: Value = match &self.styles {
            Styles::Ctb(v) => Value::Array(v[1..].iter().map(|s| s.dump()).collect()),
            Styles::Stb(m) => {
                Value::Array(self.style_names().iter().map(|n| json!([n, m[n].dump()])).collect())
            }
        };
        json!({
            "description": self.description, "scale_factor": self.scale_factor, "apply_factor": self.apply_factor,
            "units": self.units, "lineweights": self.lineweights.iter().map(|x| *x as f64).collect::<Vec<_>>(),
            "styles": styles,
        })
    }
}

/// Python dict semantics for a sequence of (key, value): later wins, first position kept.
fn items_dedup(items: &[(String, PVal)]) -> Vec<(String, PVal)> {
    let mut out: Vec<(String, PVal)> = Vec::new();
    for (k, v) in items {
        match out.iter_mut().find(|(n, _)| n == k) {
            Some(slot) => slot.1 = v.clone(),
            None => out.push((k.clone(), v.clone())),
        }
    }
    out
}

#[derive(Clone, Debug)]
pub enum PVal {
    S(String),
    M(Vec<(String, PVal)>),
}

pub fn sanitized_value(value: &str) -> String {
    let v = py_strip(value);
    if let Some(r) = v.strip_prefix('"') {
        return r.to_string();
    }
    if v.ends_with(')') {
        return v.split(' ').next().unwrap().to_string();
    }
    v.to_string()
}

/// `PlotStyleFileParser.iteritems` collected into dict order.
pub fn parse_file(text: &str) -> Result<Vec<(String, PVal)>, E> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut idx = 0usize;
    fn line<'a>(lines: &[&'a str], i: usize) -> Result<&'a str, E> {
        lines.get(i).copied().ok_or("IndexError")
    }
    fn name(lines: &[&str], i: usize) -> Result<String, E> {
        let l = line(lines, i)?;
        let n = match l.strip_suffix('{') {
            Some(r) => r,
            None => l.split('=').next().unwrap(),
        };
        Ok(py_strip(n).to_string())
    }
    fn value(lines: &[&str], idx: &mut usize) -> Result<PVal, E> {
        let l = line(lines, *idx)?;
        if l.ends_with('{') {
            *idx += 1;
            return mapping(lines, idx);
        }
        let v = l.split_once('=').ok_or("IndexError")?.1;
        *idx += 1;
        Ok(PVal::S(sanitized_value(v)))
    }
    fn mapping(lines: &[&str], idx: &mut usize) -> Result<PVal, E> {
        let mut data: Vec<(String, PVal)> = Vec::new();
        while !line(lines, *idx)?.ends_with('}') {
            let n = name(lines, *idx)?;
            let v = value(lines, idx)?;
            data.push((n, v));
        }
        *idx += 1;
        Ok(PVal::M(data))
    }
    let mut out = Vec::new();
    while idx < lines.len() {
        let n = name(&lines, idx)?;
        let v = value(&lines, &mut idx)?;
        out.push((n, v));
        while idx < lines.len() && lines[idx].is_empty() {
            idx += 1;
        }
    }
    Ok(items_dedup(&out))
}

pub fn pval_json(v: &PVal) -> Value {
    match v {
        PVal::S(s) => json!(s),
        PVal::M(m) => {
            let mut o = Map::new();
            for (k, v) in items_dedup(m) {
                o.insert(k, pval_json(&v));
            }
            Value::Object(o)
        }
    }
}

/// `_decompress`: strip 60-byte header, zlib-inflate, drop the trailing byte.
pub fn decompress(content: &[u8]) -> Result<Vec<u8>, E> {
    let body = if content.len() > 60 { &content[60..] } else { &[][..] };
    let mut data = zlib_decompress(body).map_err(|_| "error")?;
    data.pop();
    Ok(data)
}

pub fn load(content: &[u8], filename: &str) -> Result<Table, E> {
    let lower = filename.to_lowercase();
    let named = if lower.ends_with(".ctb") {
        false
    } else if lower.ends_with(".stb") {
        true
    } else {
        return Err("ValueError");
    };
    let data = decompress(content)?;
    let text = String::from_utf8(data).map_err(|_| "UnicodeDecodeError")?;
    let mut t = Table::new(named, "", 1.0, false);
    t.parse(&text)?;
    Ok(t)
}
