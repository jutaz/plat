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
    None, // 0 = Unitless - not supported
    Some(1.0 / 0.0254), // 1 = Inches = 0.0254 m
    Some(1.0 / 0.3048), // 2 = Feet = 0.3048 m
    Some(1.0 / 1609.344), // 3 = Miles = 1609.344 m
    Some(1000.0), // 4 = Millimeters
    Some(100.0), // 5 = Centimeters
    Some(1.0), // 6 = Meters
    Some(0.001), // 7 = Kilometers
    Some(1.0 / 0.0254e-6), // 8 = Microinches = 1e-6 in
    Some(1.0 / 0.0254e-3), // 9 = Mils = 0.001 in
    Some(1.0 / 0.9144), // 10 = Yards = 0.9144 m
    Some(10_000_000_000.0), // 11 = Angstroms = 1e-10m
    Some(1_000_000_000.0), // 12 = Nanometers = 1e-9m
    Some(1_000_000.0), // 13 = Microns = 1e-6m
    Some(10.0), // 14 = Decimeters = 0.1m
    Some(0.1), // 15 = Decameters = 10m
    Some(0.01), // 16 = Hectometers = 100m
    Some(0.000000001), // 17 = Gigameters = 1e+9 m
    Some(1.0 / 149_597_870_700.0), // 18 = Astronomical units = 149597870700m
    Some(1.0 / 9_460_730_472_580_800.0), // 19 = Light years = 9460730472580800 m (IAU)
    Some(std::f64::consts::PI / (648_000.0 * 149_597_870_700.0)), // 20 = Parsecs = 648000/pi au (IAU)
    Some(3937.0 / 1200.0), // 21 = US Survey Feet = 1200/3937 m
    Some(3937.0 / 100.0), // 22 = US Survey Inch = 1/12 US survey foot
    Some(3937.0 / 3600.0), // 23 = US Survey Yard = 3 US survey feet
    Some(3937.0 / 6_336_000.0), // 24 = US Survey Mile = 5280 US survey feet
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
    Some("Gm"),
    Some("au"),
    Some("ly"),
    Some("pc"),
    Some("us-ft"), // US survey units use the PROJ unit names
    Some("us-in"),
    Some("us-yd"),
    Some("us-mi"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meter_factor_matches_upstream_definitions() {
        let expected: [(usize, f64); 24] = [
            (1, 1.0 / 0.0254),
            (2, 1.0 / 0.3048),
            (3, 1.0 / 1609.344),
            (4, 1000.0),
            (5, 100.0),
            (6, 1.0),
            (7, 0.001),
            (8, 1.0 / 0.0254e-6),
            (9, 1.0 / 0.0254e-3),
            (10, 1.0 / 0.9144),
            (11, 10_000_000_000.0),
            (12, 1_000_000_000.0),
            (13, 1_000_000.0),
            (14, 10.0),
            (15, 0.1),
            (16, 0.01),
            (17, 0.000000001),
            (18, 1.0 / 149_597_870_700.0),
            (19, 1.0 / 9_460_730_472_580_800.0),
            (20, std::f64::consts::PI / (648_000.0 * 149_597_870_700.0)),
            (21, 3937.0 / 1200.0),
            (22, 3937.0 / 100.0),
            (23, 3937.0 / 3600.0),
            (24, 3937.0 / 6_336_000.0),
        ];
        assert_eq!(METER_FACTOR[0], None);
        for (idx, value) in expected {
            assert_eq!(METER_FACTOR[idx], Some(value));
        }
    }

    #[test]
    fn unit_spec_matches_upstream_names() {
        let expected = [
            (0, None),
            (1, Some("in")),
            (2, Some("ft")),
            (3, Some("mi")),
            (4, Some("mm")),
            (5, Some("cm")),
            (6, Some("m")),
            (7, Some("km")),
            (8, Some("µin")),
            (9, Some("mil")),
            (10, Some("yd")),
            (11, Some("Å")),
            (12, Some("nm")),
            (13, Some("µm")),
            (14, Some("dm")),
            (15, Some("dam")),
            (16, Some("hm")),
            (17, Some("Gm")),
            (18, Some("au")),
            (19, Some("ly")),
            (20, Some("pc")),
            (21, Some("us-ft")),
            (22, Some("us-in")),
            (23, Some("us-yd")),
            (24, Some("us-mi")),
        ];
        for (idx, name) in expected {
            assert_eq!(UNIT_SPEC[idx], name);
        }
    }

    #[test]
    fn conversion_factor_accepts_negative_index_and_us_survey_units() {
        assert_eq!(conversion_factor(1, 6).unwrap(), 0.0254);
        assert_eq!(conversion_factor(6, 1).unwrap(), 1.0 / 0.0254);
        assert_eq!(conversion_factor(8, 6).unwrap(), 1.0 / (1.0 / 0.0254e-6));
        assert_eq!(conversion_factor(21, 6).unwrap(), 1.0 / (3937.0 / 1200.0));
        assert_eq!(conversion_factor(-1, 6).unwrap(), 1.0 / (3937.0 / 6_336_000.0));
        assert_eq!(conversion_factor(6, 25), Err(ToolError::Value));
        assert_eq!(conversion_factor(-26, 6), Err(ToolError::Value));
        assert_eq!(conversion_factor(0, 6), Err(ToolError::Type));
    }

    #[test]
    fn decode_and_unit_name_match_python_negative_indexing() {
        assert_eq!(decode(-1).unwrap(), Some("us-mi".to_string()));
        assert_eq!(decode(24).unwrap(), Some("us-mi".to_string()));
        assert_eq!(decode(-25).unwrap(), None);
        assert_eq!(decode(25), Err(ToolError::Index));
        assert_eq!(decode(-26), Err(ToolError::Index));
        assert_eq!(unit_name(-1), "unitless");
        assert_eq!(unit_name(25), "unitless");
        assert_eq!(unit_name(24), "USSurveyMile");
        assert_eq!(unit_name(8), "Microinches");
    }
}
