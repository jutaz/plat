//! Attribute schema mirroring `DXFAttr` / `DXFAttributes` / `DefSubclass`
//! (`src/ezdxf/lldxf/attributes.py`).
//!
//! Schemas cross the bridge as JSON derived from the real definitions:
//! `{name: {code, default, optional, xtype, validator, fixer}}`.
//! Callback attributes (`XType.callback`) and setter events need a live
//! entity and are out of scope: schemas simply omit them.

use serde_json::Value;
use std::collections::HashMap;

const BG_FILL_MASK: i64 = 1 + 2 + 16;

/// Validator by the Python function name, implemented in `dxf-codec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidatorKind {
    LayerName,
    TableName,
    AciColor,
    IntegerBool,
    Lineweight,
    Positive,
    Transparency,
    NotNullVector,
    VportName,
    NotZero,
    BlockName,
    AttribType,
    AttachPoint,
    FlowDirection,
    LineSpaceStyle,
    LineSpaceFactor,
    LineSpaceStyle2,
    AttachPoint10,
    SmoothType,
    LightType,
    PctRange,
    ClipBoundary,
    NotNegative,
    ValidRatio,
    GreaterZero,
    /// is_one_of({0, 2, 5}) for IMAGEDEF resolution_units.
    ResUnits,
    Halignment,
    Valignment,
    TextGenFlag,
    OneLineText,
    ContrastRange,
    FadeRange,
    IntRange07,
    IntRange04,
    IntRange025,
    IntRange06,
    IntRange05,
    IntRange03,
    IntRange14,
    IntRange033,
    IntRangeDpi,
    IntRange09,
    IntRange028,
    IntRange01,
    LayerColor,
    LayerLineweight,
    /// is_valid_bitmask(1 + 2 + 16) for MTEXT bg_fill.
    BgFillMask,
}

impl ValidatorKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "is_valid_layer_name" => Some(Self::LayerName),
            "is_valid_table_name" => Some(Self::TableName),
            "is_valid_aci_color" => Some(Self::AciColor),
            "is_integer_bool" => Some(Self::IntegerBool),
            "is_valid_lineweight" => Some(Self::Lineweight),
            "is_positive" => Some(Self::Positive),
            "is_transparency" => Some(Self::Transparency),
            "is_not_null_vector" => Some(Self::NotNullVector),
            "is_not_zero" => Some(Self::NotZero),
            "is_valid_block_name" => Some(Self::BlockName),
            "is_valid_vport_name" => Some(Self::VportName),
            "attribtype:1,2,4" => Some(Self::AttribType),
            "valign:0:10" => Some(Self::AttachPoint10),
            "lighttype:1:4" => Some(Self::LightType),
            "pctrange:0:101" => Some(Self::PctRange),
            "clipb:1,2" => Some(Self::ClipBoundary),
            "linespace2:1:3" => Some(Self::LineSpaceStyle2),
            "smooth:0,5,6,8" => Some(Self::SmoothType),
            "attach:1:10" => Some(Self::AttachPoint),
            "flow:1,3,5" => Some(Self::FlowDirection),
            "linespace:1,2" => Some(Self::LineSpaceStyle),
            "floatrange:0.25:4.0" => Some(Self::LineSpaceFactor),
            "not_negative" => Some(Self::NotNegative),
            "is_not_negative" => Some(Self::NotNegative),
            "is_greater_or_equal_zero" => Some(Self::NotNegative),
            "resunits:0:2:5" => Some(Self::ResUnits),
            "is_valid_ratio" => Some(Self::ValidRatio),
            "is_greater_zero" => Some(Self::GreaterZero),
            "halign:0:6" => Some(Self::Halignment),
            "valign:0:4" => Some(Self::Valignment),
            "textgen:0,2,4,6" => Some(Self::TextGenFlag),
            "is_valid_one_line_text" => Some(Self::OneLineText),
            "intrange:20:101" => Some(Self::ContrastRange),
            "intrange:0:81" => Some(Self::FadeRange),
            "intrange:0:7" => Some(Self::IntRange07),
            "intrange:0:4" => Some(Self::IntRange04),
            "intrange:0:25" => Some(Self::IntRange025),
            "intrange:0:6" => Some(Self::IntRange06),
            "intrange:0:4" => Some(Self::IntRange04),
            "intrange:0:5" => Some(Self::IntRange05),
            "intrange:0:3" => Some(Self::IntRange03),
            "intrange:1:4" => Some(Self::IntRange14),
            "intrange:0:33" => Some(Self::IntRange033),
            "intrange:100:32768" => Some(Self::IntRangeDpi),
            "intrange:0:9" => Some(Self::IntRange09),
            "intrange:0:28" => Some(Self::IntRange028),
            "intrange:0:1" => Some(Self::IntRange01),
            "is_valid_layer_color_index" => Some(Self::LayerColor),
            "is_valid_layer_lineweight" => Some(Self::LayerLineweight),
            "bitmask:19" => Some(Self::BgFillMask),
            _ => None,
        }
    }

    /// Runs the predicate. `Err(())` is where Python raises TypeError.
    pub fn check(&self, value: &Value) -> Result<bool, ()> {
        use dxf_codec::validate as v;
        match self {
            Self::LayerName => v::is_valid_layer_name(value),
            Self::TableName => v::is_valid_table_name(value),
            Self::AciColor => v::is_valid_aci_color(value),
            Self::IntegerBool => Ok(v::is_integer_bool(value)),
            Self::Lineweight => Ok(v::is_valid_lineweight(value)),
            Self::Positive => v::is_positive(value),
            Self::Transparency => Ok(v::is_transparency(value)),
            Self::ValidRatio => value.as_f64().map(dxf_math::ellipse::is_valid_ratio).ok_or(()),
            Self::GreaterZero => v::is_greater_zero(value),
            // is_in_integer_range(0, 6) for halign.
            Self::Halignment => v::is_in_integer_range(value, 0, 6),
            // is_in_integer_range(0, 4) for valign.
            Self::Valignment => v::is_in_integer_range(value, 0, 4),
            // is_one_of({0, 2, 4, 6}) for text_generation_flag.
            Self::TextGenFlag => Ok(v::is_one_of(value, &[0, 2, 4, 6])),
            Self::OneLineText => v::is_valid_one_line_text(value),
            Self::NotZero => v::is_not_zero(value),
            Self::BlockName => v::is_valid_block_name(value),
            Self::VportName => v::is_valid_vport_name(value),
            // is_one_of({1, 2, 4}) for attribute_type.
            Self::AttribType => Ok(v::is_one_of(value, &[1, 2, 4])),
            // is_in_integer_range(1, 10) for attachment_point.
            Self::AttachPoint => v::is_in_integer_range(value, 1, 10),
            // is_one_of({1, 3, 5}) for flow_direction.
            Self::FlowDirection => Ok(v::is_one_of(value, &[1, 3, 5])),
            // is_one_of({1, 2}) for line_spacing_style.
            Self::LineSpaceStyle => Ok(v::is_one_of(value, &[1, 2])),
            // is_in_float_range(0.25, 4.0) for line_spacing_factor.
            Self::LineSpaceFactor => v::is_in_float_range(value, 0.25, 4.0),
            // is_in_integer_range(0, 10) for DIMENSION attachment_point.
            Self::AttachPoint10 => v::is_in_integer_range(value, 0, 10),
            // is_in_integer_range(1, 3) for DIMENSION line_spacing_style.
            Self::LineSpaceStyle2 => v::is_in_integer_range(value, 1, 3),
            // is_one_of({0, 5, 6, 8}) for POLYLINE smooth_type.
            Self::SmoothType => Ok(v::is_one_of(value, &[0, 5, 6, 8])),
            // is_in_integer_range(1, 4) for LIGHT type.
            Self::LightType => v::is_in_integer_range(value, 1, 4),
            // fit_into_integer_range(0, 101) for IMAGE brightness etc.
            Self::PctRange => v::is_in_integer_range(value, 0, 101),
            // is_one_of({1, 2}) for clipping_boundary_type.
            Self::ClipBoundary => Ok(v::is_one_of(value, &[1, 2])),
            // is_in_integer_range(20, 101) / fit range for UNDERLAY contrast.
            Self::ContrastRange => v::is_in_integer_range(value, 20, 101),
            // is_in_integer_range(0, 81) / fit range for UNDERLAY fade.
            Self::FadeRange => v::is_in_integer_range(value, 0, 81),
            // is_in_integer_range(0, 7) for VIEWPORT render_mode etc.
            Self::IntRange07 => v::is_in_integer_range(value, 0, 7),
            // is_in_integer_range(0, 4) for VIEWPORT shade_plot_mode.
            Self::IntRange04 => v::is_in_integer_range(value, 0, 4),
            // is_in_integer_range(0, 25) for BLOCK_RECORD units.
            Self::IntRange025 => v::is_in_integer_range(value, 0, 25),
            // is_in_integer_range(0, 6) for DICTIONARY cloning.
            Self::IntRange06 => v::is_in_integer_range(value, 0, 6),
            // is_in_integer_range(0, 5) for GEODATA scale_estimation_method.
            Self::IntRange05 => v::is_in_integer_range(value, 0, 5),
            // LAYOUT plot validators.
            Self::IntRange03 => v::is_in_integer_range(value, 0, 3),
            Self::IntRange14 => v::is_in_integer_range(value, 1, 4),
            Self::IntRange033 => v::is_in_integer_range(value, 0, 33),
            Self::IntRangeDpi => v::is_in_integer_range(value, 100, 32768),
            // is_in_integer_range(0, 9) for RASTERVARIABLES units.
            Self::IntRange09 => v::is_in_integer_range(value, 0, 9),
            // is_in_integer_range(0, 28) for VISUALSTYLE style_type.
            Self::IntRange028 => v::is_in_integer_range(value, 0, 28),
            // is_in_integer_range(0, 1) for VISUALSTYLE face_modifiers.
            Self::IntRange01 => v::is_in_integer_range(value, 0, 1),
            // is_not_negative / is_greater_or_equal_zero: v >= 0.
            // is_one_of({0, 2, 5}) for IMAGEDEF resolution_units.
            Self::ResUnits => Ok(v::is_one_of(value, &[0, 2, 5])),
            // is_not_negative / is_greater_or_equal_zero: v >= 0.
            Self::NotNegative => v::is_not_negative(value),
            Self::LayerColor => v::is_valid_layer_color_index(value),
            Self::LayerLineweight => v::is_valid_layer_lineweight(value),
            Self::BgFillMask => match value {
                Value::Number(n) if n.is_i64() => Ok(n.as_i64().unwrap_or(0) & !BG_FILL_MASK == 0),
                Value::Bool(b) => Ok((*b as i64) & !BG_FILL_MASK == 0),
                _ => Err(()),
            },
            Self::NotNullVector => match value {
                Value::Array(coords) if coords.len() == 3 => {
                    let mut xyz = [0.0; 3];
                    for (i, c) in coords.iter().enumerate() {
                        xyz[i] = c.as_f64().ok_or(())?;
                    }
                    Ok(v::is_not_null_vector(&xyz))
                }
                _ => Err(()),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FixerKind {
    ReturnDefault,
    FixLineweight,
    FixLayerColor,
    FixLayerLineweight,
    FixZero,
    ClampRatio,
    FixText,
    IntBool,
    FitIntRange(i64, i64),
    FitFloatRange(f64, f64),
    /// fix_bitmask(1 + 2 + 16) for MTEXT bg_fill.
    BgFillMask,
}

impl FixerKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "default" => Some(Self::ReturnDefault),
            "lineweight" => Some(Self::FixLineweight),
            "fix_layer_color" => Some(Self::FixLayerColor),
            "fix_layer_lineweight" => Some(Self::FixLayerLineweight),
            "zero" => Some(Self::FixZero),
            "clamp_ratio" => Some(Self::ClampRatio),
            "fix_text" => Some(Self::FixText),
            "int_bool" => Some(Self::IntBool),
            "pctrange:0:101" => Some(Self::FitIntRange(0, 101)),
            "fitint:20:101" => Some(Self::FitIntRange(20, 101)),
            "fitint:0:81" => Some(Self::FitIntRange(0, 81)),
            "fitint:100:32768" => Some(Self::FitIntRange(100, 32768)),
            "floatrange:0.25:4.0" => Some(Self::FitFloatRange(0.25, 4.0)),
            "bitmask:19" => Some(Self::BgFillMask),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DxfAttrDef {
    pub code: i32,
    pub default: Option<Value>,
    pub optional: bool,
    pub is_point: bool,
    /// True for 2D points (point2d): export writes 2 components.
    pub is_point2d: bool,
    pub validator: Option<ValidatorKind>,
    pub fixer: Option<FixerKind>,
    /// Minimal DXF version, defaults to R12 ("AC1009") like the oracle.
    pub dxfversion: String,
}

impl DxfAttrDef {
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let get = |key: &str| value.get(key).ok_or_else(|| format!("attr missing {key}"));
        let code = get("code")?.as_i64().ok_or("attr code not int")? as i32;
        let default = match get("default")? {
            Value::Null => None,
            v => Some(v.clone()),
        };
        let optional = get("optional")?.as_bool().ok_or("attr optional not bool")?;
        let is_point = matches!(get("xtype")?.as_str(), Some("point2d" | "point3d" | "any_point"));
        let is_point2d = matches!(get("xtype")?.as_str(), Some("point2d"));
        let validator = match value.get("validator") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) => Some(
                ValidatorKind::from_name(name).ok_or_else(|| format!("unknown validator {name}"))?,
            ),
            _ => return Err("attr validator not str|null".into()),
        };
        let fixer = match value.get("fixer") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) => Some(
                FixerKind::from_name(name).ok_or_else(|| format!("unknown fixer {name}"))?,
            ),
            _ => return Err("attr fixer not str|null".into()),
        };
        let dxfversion = match value.get("dxfversion") {
            None | Some(Value::Null) => crate::pipeline::DXF12.to_string(),
            Some(Value::String(v)) => v.clone(),
            _ => return Err("attr dxfversion not str".into()),
        };
        Ok(Self {
            code,
            default,
            optional,
            is_point,
            is_point2d,
            validator,
            fixer,
            dxfversion,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Schema {
    pub attrs: std::sync::Arc<HashMap<String, DxfAttrDef>>,
}

impl Schema {
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let map = value.as_object().ok_or("schema not an object")?;
        let mut attrs = HashMap::new();
        for (name, def) in map {
            attrs.insert(name.clone(), DxfAttrDef::from_json(def)?);
        }
        Ok(Self { attrs: std::sync::Arc::new(attrs) })
    }

    pub fn get(&self, name: &str) -> Option<&DxfAttrDef> {
        self.attrs.get(name)
    }

    pub fn is_supported(&self, name: &str) -> bool {
        self.attrs.contains_key(name)
    }
}
