//! `DXFGraphic` API of `src/ezdxf/entities/dxfgfx.py` and the class
//! predicates `is_graphic_entity` / `is_dxf_object`: `rgb`, `transparency`,
//! `graphic_properties`, `ocs`, the transformation interface matrices,
//! `unlink_from_layout` of an entity without a document and
//! `recover_graphic_attributes` (`dxfns.py`).
//!
//! Not ported here: `unlink_from_layout` of an entity inside a document
//! (needs the entity database; see `dxf-doc` `gfx_api_doc_runner`), and the
//! object identity assertions of `test_clone_graphical_entity`
//! (`clone.dxf is not entity.dxf`): Rust values cannot alias, the
//! independence is asserted by mutation instead.

use crate::entity::Entity;
use crate::ns::Namespace;
use dxf_codec::tag::TagValue;
use dxf_codec::text::CompiledItem;
use dxf_codec::validate::{is_transparency, TRANSPARENCY_BYBLOCK};
use dxf_codec::xtags::XTags;
use dxf_math::ucs::axis_rotate;
use dxf_math::{Matrix44, Ocs, Vec3};
use serde_json::{json, Value};

const TRANSPARENCY_FLAG: i64 = 0x02000000;
const ACDB_ENTITY: &str = "AcDbEntity";

/// `GRAPHIC_ATTRIBUTES_TO_RECOVER`.
const ATTRIBUTES_TO_RECOVER: [(i32, &str); 15] = [
    (8, "layer"),
    (6, "linetype"),
    (62, "color"),
    (67, "paperspace"),
    (370, "lineweight"),
    (48, "ltscale"),
    (60, "invisible"),
    (420, "true_color"),
    (430, "color_name"),
    (440, "transparency"),
    (284, "shadow_mode"),
    (347, "material_handle"),
    (348, "visualstyle_handle"),
    (380, "plotstyle_enum"),
    (390, "plotstyle_handle"),
];

/// `GRAPHIC_PROPERTIES` in the oracle's (set) iteration independent form:
/// the result is a dict, compared by content.
const GRAPHIC_PROPERTIES: [&str; 8] =
    ["layer", "linetype", "color", "lineweight", "ltscale", "true_color", "color_name", "transparency"];

fn alive(entity: &Entity) -> Result<(), String> {
    if entity.alive {
        Ok(())
    } else {
        Err("AttributeError".to_string())
    }
}

fn py_int(v: &Value) -> Result<i64, String> {
    match v {
        Value::Bool(b) => Ok(*b as i64),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                return Ok(i);
            }
            let f = n.as_f64().ok_or("TypeError")?;
            if f.is_nan() {
                return Err("ValueError".into());
            }
            if f.is_infinite() {
                return Err("OverflowError".into());
            }
            Ok(f as i64)
        }
        _ => Err("TypeError".into()),
    }
}

/// `colors.rgb2int`: `r, g, b = rgb` then the masked combination.
pub fn rgb2int(rgb: &Value) -> Result<i64, String> {
    let parts = rgb.as_array().ok_or("TypeError")?;
    if parts.len() != 3 {
        return Err("ValueError".into());
    }
    let r = py_int(&parts[0])? & 0xFF;
    let g = py_int(&parts[1])? & 0xFF;
    let b = py_int(&parts[2])? & 0xFF;
    Ok((r << 16) | (g << 8) | b)
}

/// `colors.int2rgb`.
pub fn int2rgb(value: i64) -> [i64; 3] {
    [(value >> 16) & 0xFF, (value >> 8) & 0xFF, value & 0xFF]
}

/// `colors.float2transparency`.
pub fn float2transparency(value: &Value) -> Result<i64, String> {
    let f = match value {
        Value::Bool(b) => *b as i64 as f64,
        Value::Number(n) => n.as_f64().ok_or("TypeError")?,
        _ => return Err("TypeError".into()),
    };
    let scaled = (1.0 - f) * 255.0;
    if scaled.is_nan() {
        return Err("ValueError".into());
    }
    if scaled.is_infinite() {
        return Err("OverflowError".into());
    }
    Ok((scaled as i64) | TRANSPARENCY_FLAG)
}

/// `colors.transparency2float`.
pub fn transparency2float(value: i64) -> f64 {
    1.0 - ((value & 0xFF) as f64) / 255.0
}

/// `DXFGraphic.rgb` getter.
pub fn rgb(entity: &Entity) -> Result<Option<[i64; 3]>, String> {
    alive(entity)?;
    if !entity.ns.hasattr("true_color") {
        return Ok(None);
    }
    let value = entity.ns.attr("true_color").map_err(|e| e.to_string())?;
    Ok(Some(int2rgb(py_int(&value)?)))
}

/// `DXFGraphic.rgb` setter.
pub fn set_rgb(entity: &mut Entity, value: &Value) -> Result<(), String> {
    alive(entity)?;
    let int = rgb2int(value)?;
    entity.ns.set("true_color", json!(int)).map_err(|e| e.to_string())
}

/// `DXFGraphic.rgb` deleter: silent when unset.
pub fn del_rgb(entity: &mut Entity) -> Result<(), String> {
    alive(entity)?;
    entity.ns.discard("true_color");
    Ok(())
}

/// `DXFGraphic.transparency` getter.
pub fn transparency(entity: &Entity) -> Result<f64, String> {
    alive(entity)?;
    if !entity.ns.hasattr("transparency") {
        return Ok(0.0);
    }
    let value = entity.ns.attr("transparency").map_err(|e| e.to_string())?;
    if !is_transparency(&value) {
        return Ok(0.0);
    }
    let int = py_int(&value)?;
    if int & TRANSPARENCY_BYBLOCK != 0 {
        return Ok(0.0);
    }
    Ok(transparency2float(int))
}

/// `DXFGraphic.transparency` setter.
pub fn set_transparency(entity: &mut Entity, value: &Value) -> Result<(), String> {
    alive(entity)?;
    let int = float2transparency(value)?;
    entity.ns.set("transparency", json!(int)).map_err(|e| e.to_string())
}

/// `DXFGraphic.is_transparency_by_layer`.
pub fn is_transparency_by_layer(entity: &Entity) -> Result<bool, String> {
    alive(entity)?;
    Ok(!entity.ns.hasattr("transparency"))
}

/// `DXFGraphic.is_transparency_by_block`.
pub fn is_transparency_by_block(entity: &Entity) -> Result<bool, String> {
    alive(entity)?;
    let value = entity.ns.get("transparency", json!(0)).map_err(|e| e.to_string())?;
    Ok(py_int(&value)? == TRANSPARENCY_BYBLOCK)
}

/// `DXFGraphic.graphic_properties`.
pub fn graphic_properties(entity: &Entity) -> Result<Value, String> {
    alive(entity)?;
    let mut out = serde_json::Map::new();
    for key in GRAPHIC_PROPERTIES {
        if entity.ns.hasattr(key) {
            out.insert(key.to_string(), entity.ns.attr(key).map_err(|e| e.to_string())?);
        }
    }
    Ok(Value::Object(out))
}

/// `DXFGraphic.ocs`: pass-through OCS for entities without `extrusion`.
pub fn ocs(entity: &Entity) -> Result<Ocs, String> {
    alive(entity)?;
    if !entity.ns.is_supported("extrusion") {
        return Ok(Ocs::new(Vec3::from_xyz(0.0, 0.0, 1.0)));
    }
    let value = entity.ns.get("extrusion", json!([0.0, 0.0, 1.0])).map_err(|e| e.to_string())?;
    let c: Vec<f64> = value
        .as_array()
        .ok_or("TypeError")?
        .iter()
        .map(|x| x.as_f64().ok_or_else(|| "TypeError".to_string()))
        .collect::<Result<_, _>>()?;
    if c.len() != 3 {
        return Err("TypeError".into());
    }
    Ok(Ocs::new(Vec3::from_xyz(c[0], c[1], c[2])))
}

/// `Matrix44.x_rotate`.
pub fn x_rotate(angle: f64) -> Matrix44 {
    let (s, c) = angle.sin_cos();
    Matrix44::from_rows([[1.0, 0.0, 0.0, 0.0], [0.0, c, s, 0.0], [0.0, -s, c, 0.0], [0.0, 0.0, 0.0, 1.0]])
}

/// `Matrix44.y_rotate`.
pub fn y_rotate(angle: f64) -> Matrix44 {
    let (s, c) = angle.sin_cos();
    Matrix44::from_rows([[c, 0.0, -s, 0.0], [0.0, 1.0, 0.0, 0.0], [s, 0.0, c, 0.0], [0.0, 0.0, 0.0, 1.0]])
}

/// The matrix the basic `translate` / `scale` / `rotate_*` implementations
/// of `DXFGraphic` hand to `transform()`.
pub fn transform_matrix(op: &str, args: &[f64]) -> Result<Matrix44, String> {
    let arg = |i: usize| args.get(i).copied().ok_or_else(|| "TypeError".to_string());
    match op {
        "translate" => Ok(Matrix44::translate(arg(0)?, arg(1)?, arg(2)?)),
        "scale" => Ok(Matrix44::scale(arg(0)?, Some(arg(1)?), Some(arg(2)?))),
        "scale_uniform" => Ok(Matrix44::scale(arg(0)?, None, None)),
        "rotate_axis" => {
            let axis = Vec3::from_xyz(arg(0)?, arg(1)?, arg(2)?);
            axis_rotate(axis, arg(3)?).map_err(|e| match e {
                dxf_math::constructions::GeoError::ZeroDivision => "ZeroDivisionError".to_string(),
                other => format!("{other:?}"),
            })
        }
        "rotate_x" => Ok(x_rotate(arg(0)?)),
        "rotate_y" => Ok(y_rotate(arg(0)?)),
        "rotate_z" => Ok(Matrix44::z_rotate(arg(0)?)),
        _ => Err("TypeError".into()),
    }
}

/// `DXFGraphic.unlink_from_layout` without a document: the owner is reset.
pub fn unlink_from_layout_without_doc(entity: &mut Entity) -> Result<(), String> {
    if !entity.alive {
        return Err("TypeError".to_string());
    }
    entity.ns.set("owner", Value::Null).map_err(|e| e.to_string())
}

fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

fn raw_value(item: &CompiledItem) -> Value {
    match item {
        CompiledItem::Tag(t) => t.value.to_json(),
        CompiledItem::Vertex(v) => json!(v.coords),
        CompiledItem::Binary(b) => json!(b.to_hex_string()),
    }
}

/// `recover_graphic_attributes`: misplaced graphic tags fill attributes that
/// do not exist yet, everything else is returned unprocessed.
pub fn recover_graphic_attributes(
    items: &[CompiledItem],
    ns: &mut Namespace,
) -> Result<Vec<CompiledItem>, String> {
    let mut unprocessed = Vec::new();
    for item in items {
        let code = code_of(item);
        let name = ATTRIBUTES_TO_RECOVER.iter().find(|(c, _)| *c == code).map(|(_, n)| *n);
        match name {
            Some(name) if !ns.hasattr(name) => {
                ns.set(name, raw_value(item)).map_err(|e| e.to_string())?;
            }
            _ => unprocessed.push(item.clone()),
        }
    }
    Ok(unprocessed)
}

/// `is_graphic_entity` / `is_dxf_object` dispatch classes.
pub enum EntityClass {
    /// `DXFGraphic` and subclasses.
    Graphic,
    /// `DXFObject` and subclasses.
    Object,
    /// `DXFTagStorage` wrapping the given tags.
    TagStorage(XTags),
}

fn has_acdb_entity(xtags: &XTags) -> bool {
    xtags.subclasses.iter().any(|sub| {
        matches!(sub.first(), Some(CompiledItem::Tag(t)) if matches!(&t.value, TagValue::Str(s) if s == ACDB_ENTITY))
    })
}

pub fn is_graphic_entity(class: &EntityClass) -> bool {
    match class {
        EntityClass::Graphic => true,
        EntityClass::Object => false,
        EntityClass::TagStorage(xtags) => has_acdb_entity(xtags),
    }
}

pub fn is_dxf_object(class: &EntityClass) -> bool {
    match class {
        EntityClass::Graphic => false,
        EntityClass::Object => true,
        EntityClass::TagStorage(xtags) => !has_acdb_entity(xtags),
    }
}
