//! Port of `ezdxf.units` (drawing/paper-space units, enum helpers).
//!
//! Float op order mirrors the oracle (`base * table / table`,
//! `(msp * scale)` grouped); Python list negative-index wrapping and
//! the TypeError/ValueError split of `conversion_factor` are
//! replicated; unknown `InsertUnits` names fall back to "unitless".

use crate::ToolError;

const MSP_FACTORS: [(&str, f64); 10] = [
    ("km", 0.001),
    ("m", 1.0),
    ("dm", 10.0),
    ("cm", 100.0),
    ("mm", 1000.0),
    ("µm", 1000000.0),
    ("yd", 1.093613298),
    ("ft", 3.280839895),
    ("in", 39.37007874),
    ("mi", 0.00062137119),
];

fn msp_lookup(unit: &str) -> Result<f64, ToolError> {
    let key = unit.to_lowercase();
    MSP_FACTORS
        .iter()
        .find(|(u, _)| *u == key)
        .map(|(_, f)| *f)
        .ok_or(ToolError::Key)
}

const METER_FACTOR: [Option<f64>; 25] = [
    None,
    Some(39.37007874),
    Some(3.280839895),
    Some(0.00062137119),
    Some(1000.0),
    Some(100.0),
    Some(1.0),
    Some(0.001),
    None,
    None,
    Some(1.093613298),
    Some(10000000000.0),
    Some(1000000000.0),
    Some(1000000.0),
    Some(10.0),
    Some(0.1),
    Some(0.01),
    Some(0.000000001),
    Some(1.0 / 149597870700.0),
    Some(1.0 / 9.46e15),
    Some(1.0 / 3.09e16),
    None,
    None,
    None,
    None,
];

fn meter_at(index: i64) -> Result<Option<f64>, ToolError> {
    // Python list indexing: -25..25 wraps, anything else is IndexError.
    if !(-25..25).contains(&index) {
        return Err(ToolError::Value);
    }
    let i = index.rem_euclid(25) as usize;
    Ok(METER_FACTOR[i])
}

const INSERT_NAMES: [&str; 25] = [
    "Unitless",
    "Inches",
    "Feet",
    "Miles",
    "Millimeters",
    "Centimeters",
    "Meters",
    "Kilometers",
    "Microinches",
    "Mils",
    "Yards",
    "Angstroms",
    "Nanometers",
    "Microns",
    "Decimeters",
    "Decameters",
    "Hectometers",
    "Gigameters",
    "AstronomicalUnits",
    "Lightyears",
    "Parsecs",
    "USSurveyFeet",
    "USSurveyInch",
    "USSurveyYard",
    "USSurveyMile",
];

const UNIT_SPEC: [Option<&str>; 25] = [
    None,
    Some("in"),
    Some("ft"),
    Some("mi"),
    Some("mm"),
    Some("cm"),
    Some("m"),
    Some("km"),
    Some("µin"),
    Some("mil"),
    Some("yd"),
    Some("Å"),
    Some("nm"),
    Some("µm"),
    Some("dm"),
    Some("dam"),
    Some("hm"),
    Some("gm"),
    Some("au"),
    Some("ly"),
    Some("pc"),
    None,
    None,
    None,
    None,
];

#[derive(Debug, Clone)]
pub struct DrawingUnits {
    msp_factor: f64,
}

impl DrawingUnits {
    pub fn new(base: f64, unit: &str) -> Result<DrawingUnits, ToolError> {
        Ok(DrawingUnits { msp_factor: base * msp_lookup(unit)? })
    }

    pub fn factor(&self, unit: &str) -> Result<f64, ToolError> {
        Ok(self.msp_factor / msp_lookup(unit)?)
    }
}

#[derive(Debug, Clone)]
pub struct PaperSpaceUnits {
    unit: String,
    scale: f64,
    msp: DrawingUnits,
    psp: DrawingUnits,
}

impl PaperSpaceUnits {
    pub fn new(msp: DrawingUnits, unit: &str, scale: f64) -> Result<PaperSpaceUnits, ToolError> {
        Ok(PaperSpaceUnits {
            unit: unit.to_lowercase(),
            scale,
            msp,
            psp: DrawingUnits::new(1.0, &unit.to_lowercase())?,
        })
    }

    pub fn from_msp(&self, value: f64, unit: &str) -> Result<f64, ToolError> {
        let drawing_units = value * self.msp.factor(&unit.to_lowercase())?;
        Ok(drawing_units / (self.msp.factor(&self.unit)? * self.scale))
    }

    pub fn to_msp(&self, value: f64, unit: &str) -> Result<f64, ToolError> {
        let paper_space_units = value * self.scale * self.psp.factor(unit)?;
        Ok(paper_space_units * self.msp.factor(&self.unit)?)
    }
}

pub fn conversion_factor(source: i64, target: i64) -> Result<f64, ToolError> {
    let s = meter_at(source)?;
    let t = meter_at(target)?;
    match (s, t) {
        (Some(s), Some(t)) => Ok(t / s),
        _ => Err(ToolError::Type),
    }
}

pub fn unit_name(index: i64) -> String {
    if (0..25).contains(&index) {
        INSERT_NAMES[index as usize].to_string()
    } else {
        "unitless".to_string()
    }
}

pub fn decode(index: i64) -> Result<Option<String>, ToolError> {
    if !(-25..25).contains(&index) {
        return Err(ToolError::Index);
    }
    Ok(UNIT_SPEC[index.rem_euclid(25) as usize].map(str::to_string))
}

pub fn angle_unit_name(index: i64) -> String {
    match index {
        0 => "Decimal Degrees".to_string(),
        1 => "Degrees/Minutes/Seconds".to_string(),
        2 => "Grad".to_string(),
        3 => "Radians".to_string(),
        e => format!("unknown unit <{e}>"),
    }
}
