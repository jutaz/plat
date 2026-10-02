//! Port of the document-free part of `ezdxf.gfxattribs.GfxAttribs`:
//! validated attributes, `__str__`/`__repr__`, `items()` and `from_dict()`.
//! `load_from_header`, `write_to_header` and `from_entity` need a document
//! or entity API and are not ported.

use crate::colors::{float2transparency, rgb2int};
use crate::texthelp::round_dec;
use dxf_codec::pynum::py_float_repr;
use dxf_codec::validate as v;
use serde_json::{json, Value};

pub const DEFAULT_LAYER: &str = "0";
pub const DEFAULT_ACI_COLOR: i64 = 256;
pub const DEFAULT_LINETYPE: &str = "ByLayer";
pub const DEFAULT_LINEWEIGHT: i64 = -1;
pub const DEFAULT_LTSCALE: f64 = 1.0;
pub const TRANSPARENCY_BYBLOCK: f64 = -1.0;
const RAW_TRANSPARENCY_BYBLOCK: i64 = 0x1000000;

pub const VALUE_ERROR: &str = "DXFValueError";

pub struct GfxAttribs {
    layer: String,
    color: i64,
    rgb: Option<[i64; 3]>,
    /// `from_dict(true_color=...)` stores a `colors.RGB` namedtuple, which prints differently.
    rgb_named: bool,
    linetype: String,
    lineweight: i64,
    transparency: Option<f64>,
    ltscale: f64,
}

impl Default for GfxAttribs {
    fn default() -> Self {
        Self {
            layer: DEFAULT_LAYER.into(),
            color: DEFAULT_ACI_COLOR,
            rgb: None,
            rgb_named: false,
            linetype: DEFAULT_LINETYPE.into(),
            lineweight: DEFAULT_LINEWEIGHT,
            transparency: None,
            ltscale: DEFAULT_LTSCALE,
        }
    }
}

type Res = Result<(), &'static str>;

impl GfxAttribs {
    pub fn set_layer(&mut self, value: &Value) -> Res {
        if v::is_valid_layer_name(value) == Ok(true) {
            self.layer = value.as_str().unwrap_or_default().to_string();
            return Ok(());
        }
        Err(VALUE_ERROR)
    }

    pub fn set_color(&mut self, value: &Value) -> Res {
        if v::is_valid_aci_color(value) == Ok(true) {
            self.color = value.as_i64().unwrap_or_default();
            return Ok(());
        }
        Err(VALUE_ERROR)
    }

    pub fn set_rgb(&mut self, value: &Value) -> Res {
        if value.is_null() {
            self.rgb = None;
            self.rgb_named = false;
            return Ok(());
        }
        let ok = value.as_array().filter(|a| a.len() == 3).and_then(|a| {
            let c: Vec<i64> = a.iter().filter_map(Value::as_i64).filter(|x| (0..=255).contains(x)).collect();
            (c.len() == 3).then(|| [c[0], c[1], c[2]])
        });
        self.rgb = Some(ok.ok_or(VALUE_ERROR)?);
        self.rgb_named = false;
        Ok(())
    }

    pub fn set_linetype(&mut self, value: &Value) -> Res {
        if v::is_valid_table_name(value) == Ok(true) {
            self.linetype = value.as_str().unwrap_or_default().to_string();
            return Ok(());
        }
        Err(VALUE_ERROR)
    }

    pub fn set_lineweight(&mut self, value: &Value) -> Res {
        if v::is_valid_lineweight(value) {
            self.lineweight = value.as_i64().unwrap_or_default();
            return Ok(());
        }
        Err(VALUE_ERROR)
    }

    pub fn set_transparency(&mut self, value: &Value) -> Res {
        if value.is_null() {
            self.transparency = None;
            return Ok(());
        }
        let Some(x) = value.as_f64() else { return Err(VALUE_ERROR) };
        if x == TRANSPARENCY_BYBLOCK {
            self.transparency = Some(TRANSPARENCY_BYBLOCK);
        } else if value.is_f64() && (0.0..=1.0).contains(&x) {
            self.transparency = Some(x);
        } else {
            return Err(VALUE_ERROR);
        }
        Ok(())
    }

    pub fn set_ltscale(&mut self, value: &Value) -> Res {
        match value.as_f64() {
            Some(x) if x > 1e-6 => {
                self.ltscale = x;
                Ok(())
            }
            _ => Err(VALUE_ERROR),
        }
    }

    pub fn set(&mut self, name: &str, value: &Value) -> Res {
        match name {
            "layer" => self.set_layer(value),
            "color" => self.set_color(value),
            "rgb" => self.set_rgb(value),
            "linetype" => self.set_linetype(value),
            "lineweight" => self.set_lineweight(value),
            "transparency" => self.set_transparency(value),
            "ltscale" => self.set_ltscale(value),
            _ => panic!("attrib {name}"),
        }
    }

    pub fn layer(&self) -> &str {
        &self.layer
    }

    pub fn color(&self) -> i64 {
        self.color
    }

    pub fn linetype(&self) -> &str {
        &self.linetype
    }

    pub fn lineweight(&self) -> i64 {
        self.lineweight
    }

    pub fn ltscale(&self) -> f64 {
        self.ltscale
    }

    /// Mirrors `GfxAttribs.from_dict()`.
    pub fn from_dict(d: &serde_json::Map<String, Value>) -> Result<Self, &'static str> {
        let mut a = Self::default();
        for name in ["layer", "color", "linetype", "lineweight", "ltscale", "rgb"] {
            if let Some(value) = d.get(name) {
                a.set(name, value)?;
            }
        }
        if let Some(tc) = d.get("true_color") {
            let n = tc.as_i64().expect("int true_color");
            a.rgb = Some([(n >> 16) & 0xFF, (n >> 8) & 0xFF, n & 0xFF]);
            a.rgb_named = true;
        }
        if let Some(t) = d.get("transparency") {
            if t.is_f64() {
                a.set_transparency(t)?;
            } else {
                let raw = t.as_i64().expect("int transparency");
                if raw == RAW_TRANSPARENCY_BYBLOCK {
                    a.transparency = Some(TRANSPARENCY_BYBLOCK);
                } else {
                    a.transparency = Some(1.0 - (raw & 0xFF) as f64 / 255.0);
                }
            }
        }
        Ok(a)
    }

    pub fn to_str(&self) -> String {
        let mut s = Vec::new();
        if self.layer != DEFAULT_LAYER {
            s.push(format!("layer='{}'", self.layer));
        }
        if self.color != DEFAULT_ACI_COLOR {
            s.push(format!("color={}", self.color));
        }
        if let Some(c) = self.rgb {
            if self.rgb_named {
                s.push(format!("rgb=RGB(r={}, g={}, b={})", c[0], c[1], c[2]));
            } else {
                s.push(format!("rgb=({}, {}, {})", c[0], c[1], c[2]));
            }
        }
        if self.linetype != DEFAULT_LINETYPE {
            s.push(format!("linetype='{}'", self.linetype));
        }
        if self.lineweight != DEFAULT_LINEWEIGHT {
            s.push(format!("lineweight={}", self.lineweight));
        }
        if let Some(t) = self.transparency {
            s.push(format!("transparency={}", py_float_repr(round_dec(t, 3))));
        }
        if self.ltscale != DEFAULT_LTSCALE {
            s.push(format!("ltscale={}", py_float_repr(round_dec(self.ltscale, 3))));
        }
        s.join(", ")
    }

    pub fn items(&self, default_values: bool) -> Vec<(&'static str, Value)> {
        let mut d: Vec<(&'static str, Value)> = Vec::new();
        if default_values || self.layer != DEFAULT_LAYER {
            d.push(("layer", json!(self.layer)));
        }
        if default_values || self.color != DEFAULT_ACI_COLOR {
            d.push(("color", json!(self.color)));
        }
        if let Some(c) = self.rgb {
            d.push(("true_color", json!(rgb2int(c))));
        }
        if default_values || self.linetype != DEFAULT_LINETYPE {
            d.push(("linetype", json!(self.linetype)));
        }
        if default_values || self.lineweight != DEFAULT_LINEWEIGHT {
            d.push(("lineweight", json!(self.lineweight)));
        }
        if let Some(t) = self.transparency {
            let raw = if t == TRANSPARENCY_BYBLOCK { RAW_TRANSPARENCY_BYBLOCK } else { float2transparency(t) as i64 };
            d.push(("transparency", json!(raw)));
        }
        if default_values || self.ltscale != DEFAULT_LTSCALE {
            d.push(("ltscale", json!(self.ltscale)));
        }
        d
    }

    pub fn snapshot(&self) -> Value {
        let items = |dv| Value::Array(self.items(dv).into_iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>());
        json!({
            "layer": self.layer,
            "color": self.color,
            "rgb": self.rgb,
            "linetype": self.linetype,
            "lineweight": self.lineweight,
            "transparency": self.transparency,
            "ltscale": self.ltscale,
            "str": self.to_str(),
            "repr": format!("GfxAttribs({})", self.to_str()),
            "items": items(false),
            "items_all": items(true),
        })
    }
}
