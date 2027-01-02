//! Port of the entity based part of `ezdxf.addons.text2path`
//! (`check_entity_type`, `make_path(s)_from_entity`, `make_hatches_from_entity`,
//! `virtual_entities`, `explode`) for stroke fonts, TrueType files and `*monospace`.
//!
//! `dxf-addons5` cannot build live entities, so the TEXT/ATTRIB source is a
//! JSON spec of the DXF attributes the oracle reads and the created entities
//! are returned as dumps (see `dxf_path::entity_convert`). The font is given
//! as a file name instead of a text style lookup.

use crate::text2path::{make_path_from_str, E};
use dxf_math::geom_more::shear_xy;
use dxf_math::{Matrix44, Ocs, Vec3};
use dxf_path::entity_convert::{self, G1_TOL, MAX_DISTANCE, MIN_SEGMENTS};
use dxf_path::{vec_from_json, Path};
use dxf_tools::texthelp::plain_text;
use serde_json::{json, Map, Value};

const VALID_TYPES: [&str; 2] = ["TEXT", "ATTRIB"];

pub const KIND_HATCHES: i64 = 1;
pub const KIND_SPLINES: i64 = 2;
pub const KIND_LWPOLYLINES: i64 = 4;

/// `MAP_TEXT_ENUM_TO_ALIGN_FLAGS` in enum order.
const ALIGN_ENUM: [(&str, i64, i64); 15] = [
    ("LEFT", 0, 0),
    ("CENTER", 1, 0),
    ("RIGHT", 2, 0),
    ("ALIGNED", 3, 0),
    ("MIDDLE", 4, 0),
    ("FIT", 5, 0),
    ("BOTTOM_LEFT", 0, 1),
    ("BOTTOM_CENTER", 1, 1),
    ("BOTTOM_RIGHT", 2, 1),
    ("MIDDLE_LEFT", 0, 2),
    ("MIDDLE_CENTER", 1, 2),
    ("MIDDLE_RIGHT", 2, 2),
    ("TOP_LEFT", 0, 3),
    ("TOP_CENTER", 1, 3),
    ("TOP_RIGHT", 2, 3),
];

pub struct TextEntity {
    pub dxftype: Option<String>,
    pub text: String,
    pub font: String,
    pub height: f64,
    pub rotation: f64,
    pub width: f64,
    pub oblique: f64,
    pub halign: i64,
    pub valign: i64,
    pub insert: Vec3,
    pub align_point: Option<Vec3>,
    pub extrusion: Vec3,
    pub flags: i64,
    pub graphic: Map<String, Value>,
}

impl TextEntity {
    pub fn from_json(v: &Value) -> Result<TextEntity, &'static str> {
        let f = |k: &str, d: f64| v[k].as_f64().unwrap_or(d);
        let i = |k: &str, d: i64| v[k].as_i64().unwrap_or(d);
        let vec = |k: &str, d: Vec3| -> Result<Vec3, &'static str> {
            if v[k].is_null() { Ok(d) } else { vec_from_json(&v[k]) }
        };
        Ok(TextEntity {
            dxftype: v["type"].as_str().map(str::to_string),
            text: v["text"].as_str().unwrap_or("").to_string(),
            font: v["font"].as_str().unwrap_or("").to_string(),
            height: f("height", 2.5),
            rotation: f("rotation", 0.0),
            width: f("width", 1.0),
            oblique: f("oblique", 0.0),
            halign: i("halign", 0),
            valign: i("valign", 0),
            insert: vec("insert", Vec3::from_xyz(0.0, 0.0, 0.0))?,
            align_point: if v["align_point"].is_null() { None } else { Some(vec_from_json(&v["align_point"])?) },
            // the DXF extrusion validator replaces a null vector by the default
            extrusion: {
                let x = vec("extrusion", Vec3::from_xyz(0.0, 0.0, 1.0))?;
                if x.magnitude() == 0.0 { Vec3::from_xyz(0.0, 0.0, 1.0) } else { x }
            },
            flags: i("flags", 0),
            graphic: v["graphic"].as_object().cloned().unwrap_or_default(),
        })
    }

    /// `Text.get_align_enum`.
    fn align_name(&self) -> &'static str {
        let valign = if self.halign > 2 { 0 } else { self.valign };
        ALIGN_ENUM.iter().find(|a| a.1 == self.halign && a.2 == valign).map(|a| a.0).unwrap_or("LEFT")
    }

    /// `Text.get_placement`: (align, p1, p2).
    fn placement(&self) -> (&'static str, Vec3, Option<Vec3>) {
        let p1 = self.insert;
        let p2 = self.align_point.unwrap_or(p1);
        let align = self.align_name();
        match align {
            "LEFT" => (align, p1, None),
            "FIT" | "ALIGNED" => (align, p1, Some(p2)),
            _ => (align, p2, None),
        }
    }

    fn fit_length(&self) -> f64 {
        match self.placement() {
            ("FIT" | "ALIGNED", p1, Some(p2)) => p1.distance(p2),
            _ => 0.0,
        }
    }

    /// `text_transformation_matrix`.
    fn wcs_transformation_matrix(&self) -> Result<Matrix44, E> {
        let (align, p1, p2) = self.placement();
        let mut angle = self.rotation.to_radians();
        let mut width_factor = self.width;
        let mirror_x = if self.flags & 2 != 0 { -1.0 } else { 1.0 };
        let mirror_y = if self.flags & 4 != 0 { -1.0 } else { 1.0 };
        let oblique = self.oblique.to_radians();
        let mut location = p1;
        if let (true, Some(p2)) = (align == "ALIGNED" || align == "FIT", p2) {
            width_factor = 1.0;
            location = p1.lerp(p2, 0.5);
            angle = p2.sub(p1).angle();
        }
        let mut m = Matrix44::identity();
        if oblique != 0.0 {
            m = m.mul(shear_xy(oblique, 0.0));
        }
        let (sx, sy) = (width_factor * mirror_x, mirror_y);
        if sx != 1.0 || sy != 1.0 {
            m = m.mul(Matrix44::scale(sx, Some(sy), Some(1.0)));
        }
        if angle != 0.0 {
            m = m.mul(Matrix44::z_rotate(angle));
        }
        if !location.is_null() {
            m = m.mul(Matrix44::translate(location.x, location.y, location.z));
        }
        let ocs = Ocs::new(self.extrusion);
        if ocs.transform {
            m = m.mul(ocs.matrix);
        }
        Ok(m)
    }
}

pub fn check_entity_type(dxftype: Option<&str>) -> Result<(), E> {
    match dxftype {
        Some(t) if VALID_TYPES.contains(&t) => Ok(()),
        _ => Err("TypeError"),
    }
}

pub fn make_path_from_entity(e: &TextEntity) -> Result<Path, E> {
    check_entity_type(e.dxftype.as_deref())?;
    let text = plain_text(&e.text);
    let p = make_path_from_str(&text, &e.font, e.height, e.align_name(), e.fit_length(), None)?;
    p.transform(&e.wcs_transformation_matrix()?)
}

pub fn make_paths_from_entity(e: &TextEntity) -> Result<Vec<Path>, E> {
    Ok(make_path_from_entity(e)?.sub_paths())
}

/// Merges `graphic_properties()` into the dumps (user `dxfattribs` win over
/// converter defaults) and adds the default layer of `Entity.new()`.
fn finish(mut dumps: Vec<Value>, graphic: &Map<String, Value>) -> Vec<Value> {
    for d in dumps.iter_mut() {
        let attribs = d["attribs"].as_object_mut().expect("attribs");
        for (k, v) in graphic {
            attribs.insert(k.clone(), v.clone());
        }
        attribs.entry("layer").or_insert(json!("0"));
    }
    dumps
}

pub fn make_hatches_from_entity(e: &TextEntity) -> Result<Vec<Value>, E> {
    check_entity_type(e.dxftype.as_deref())?;
    let paths = make_paths_from_entity(e)?;
    let dumps = entity_convert::to_hatches(&paths, true, MAX_DISTANCE, MIN_SEGMENTS, G1_TOL, e.extrusion)?;
    Ok(finish(dumps, &e.graphic))
}

pub fn virtual_entities(e: &TextEntity, kind: i64) -> Result<Vec<Value>, E> {
    check_entity_type(e.dxftype.as_deref())?;
    let mut out = vec![];
    if kind & KIND_HATCHES != 0 {
        out.extend(make_hatches_from_entity(e)?);
    }
    if kind & (KIND_SPLINES + KIND_LWPOLYLINES) != 0 {
        let paths = make_paths_from_entity(e)?;
        if kind & KIND_SPLINES != 0 {
            out.extend(finish(entity_convert::to_splines_and_polylines(&paths, G1_TOL)?, &e.graphic));
        }
        if kind & KIND_LWPOLYLINES != 0 {
            out.extend(finish(entity_convert::to_lwpolylines(&paths, MAX_DISTANCE, MIN_SEGMENTS, e.extrusion)?, &e.graphic));
        }
    }
    Ok(out)
}
