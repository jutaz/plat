//! Port of `ezdxf.render.dim_ordinate.OrdinateDimension`.

use crate::base::*;
use crate::dim_radius::common_result;
use crate::R;
use dxf_math::constructions::BBox;
use dxf_math::ucs::Ucs;
use dxf_math::Vec3;
use serde_json::{Map, Value};

const MISSING_DEFPOINT: &str = "DXFMissingDefinitionPoint";
const DIM_ORDINATE_TYPE: i64 = 64;

pub struct OrdinateDimension {
    pub b: Base,
    pub origin_ocs: V2,
    pub feature_location_ocs: V2,
    pub end_of_leader_ocs: V2,
    pub horizontal_dir: f64,
    pub horizontal_dir_out: f64,
    pub local_x_axis: V2,
    pub local_y_axis: V2,
    pub x_type: bool,
    pub leader_vec_ocs: V2,
    pub measurement_direction: V2,
    pub measurement_orthogonal: V2,
    pub text_box: BBox,
}

fn required(dim: &Dim, name: &str, present: bool, p: Vec3) -> R<V2> {
    let _ = (dim, name);
    if present {
        Ok(V2::new(p.x, p.y))
    } else {
        Err(MISSING_DEFPOINT)
    }
}

impl OrdinateDimension {
    /// `present` tells which of defpoint/defpoint2/defpoint3 exist on the
    /// DIMENSION entity (the oracle ignores default values).
    pub fn new(doc: DocInfo, dim: Dim, ucs: Option<Ucs>, style: Style, present: [bool; 3], horizontal_direction: f64) -> R<OrdinateDimension> {
        let origin_ocs = required(&dim, "defpoint", present[0], dim.defpoint)?;
        let feature_location_ocs = required(&dim, "defpoint2", present[1], dim.defpoint2)?;
        let end_of_leader_ocs = required(&dim, "defpoint3", present[2], dim.defpoint3)?;
        let horizontal_dir = -horizontal_direction;
        let rotation = horizontal_dir * DEG2RAD_PY;
        let local_x_axis = V2::from_angle(rotation, 1.0);
        let local_y_axis = local_x_axis.orthogonal();
        let x_type = dim.dimtype & DIM_ORDINATE_TYPE != 0;
        let mut b = Base::new(doc, dim, ucs, style)?;

        let leader_vec_ocs = end_of_leader_ocs.sub(feature_location_ocs);
        let leader_x_vec = local_x_axis.project(leader_vec_ocs)?;
        let leader_y_vec = local_y_axis.project(leader_vec_ocs)?;
        let mut measurement_direction = leader_x_vec.normalize(1.0).unwrap_or(V2::new(1.0, 0.0));
        let mut measurement_orthogonal = leader_y_vec.normalize(1.0).unwrap_or(V2::new(0.0, 1.0));
        if !x_type {
            std::mem::swap(&mut measurement_direction, &mut measurement_orthogonal);
        }

        let feature_location_vec = feature_location_ocs.sub(origin_ocs);
        let raw = if x_type { local_x_axis.project(feature_location_vec)?.mag() } else { local_y_axis.project(feature_location_vec)?.mag() };
        b.measurement.update(raw)?;
        if b.tol.has_limits {
            let v = b.measurement.value;
            b.tol.update_limits(v)?;
        }

        let text_box = b.init_text_box();
        let mut d = OrdinateDimension {
            b,
            origin_ocs,
            feature_location_ocs,
            end_of_leader_ocs,
            horizontal_dir,
            horizontal_dir_out: horizontal_direction,
            local_x_axis,
            local_y_axis,
            x_type,
            leader_vec_ocs,
            measurement_direction,
            measurement_orthogonal,
            text_box,
        };
        d.b.measurement.text_location = d.default_text_location();
        d.b.measurement.text_rotation = Some(d.default_text_rotation());
        d.text_box.center = d.b.measurement.text_location.t();
        d.text_box.angle = d.b.measurement.text_rotation.unwrap_or(0.0);
        d.b.geometry.text_box = Some(d.text_box);
        d.b.dim.text_midpoint = Some(v3(d.b.measurement.text_location));
        Ok(d)
    }

    fn default_text_location(&self) -> V2 {
        let shifting = if self.x_type { self.local_x_axis.neg() } else { self.local_y_axis };
        self.end_of_leader_ocs
            .add(self.measurement_orthogonal.mul(self.text_box.width * 0.5))
            .add(shifting.mul(self.b.measurement.text_vertical_distance()))
    }

    fn default_text_rotation(&self) -> f64 {
        (if self.x_type { 90.0 } else { 0.0 }) + self.horizontal_dir
    }

    pub fn render(&mut self) -> R<()> {
        self.b.render_prepare();
        self.add_ordinate_leader()?;
        if !self.b.measurement.text.is_empty() {
            let text = if self.b.geometry.supports_r2000 { self.b.compile_mtext() } else { self.b.measurement.text.clone() };
            let (loc, rot) = (self.b.measurement.text_location, self.b.measurement.text_rotation.unwrap_or(0.0));
            self.b.add_text(&text, loc, rot)?;
        }
        self.b.geometry.add_defpoints(&[self.origin_ocs, self.feature_location_ocs, self.end_of_leader_ocs])
    }

    fn add_ordinate_leader(&mut self) -> R<()> {
        let attribs = self.b.extension_lines.dxfattribs(1);
        let direction = self.measurement_orthogonal;
        let leg_size = self.b.arrows.arrow_size * 2.0;
        let d0 = direction.project(self.leader_vec_ocs)?.mag() - 2.0 * leg_size;

        let start0 = self.feature_location_ocs.add(direction.mul(self.b.extension_lines.offset));
        let end0 = self.feature_location_ocs.add(direction.mul(py_max(leg_size, d0)));
        let start1 = self.end_of_leader_ocs.sub(direction.mul(leg_size));
        let mut end1 = self.end_of_leader_ocs;
        if self.b.measurement.vertical_placement() != 0.0 {
            end1 = end1.add(direction.mul(self.text_box.width));
        }
        self.b.add_line(start0, end0, &attribs, false)?;
        self.b.add_line(end0, start1, &attribs, false)?;
        self.b.add_line(start1, end1, &attribs, false)
    }

    /// `finalize()`: transform definition points into WCS/OCS.
    pub fn finalize(&mut self) -> R<()> {
        let g = &self.b.geometry;
        let d = &mut self.b.dim;
        d.defpoint = g.to_wcs(d.defpoint);
        d.defpoint2 = g.to_wcs(d.defpoint2);
        d.defpoint3 = g.to_wcs(d.defpoint3);
        if let Some(p) = d.text_midpoint {
            d.text_midpoint = Some(g.to_ocs(p)?);
        }
        self.horizontal_dir_out = -g.to_ocs_angle_deg(self.horizontal_dir)?;
        if g.requires_extrusion {
            d.extrusion = Some(g.extrusion);
        }
        Ok(())
    }

    pub fn result(&self) -> Value {
        let d = &self.b.dim;
        let mut dim = Map::new();
        dim.insert("defpoint".into(), v3j(d.defpoint));
        dim.insert("defpoint2".into(), v3j(d.defpoint2));
        dim.insert("defpoint3".into(), v3j(d.defpoint3));
        dim.insert("horizontal_direction".into(), serde_json::json!(self.horizontal_dir_out));
        common_result(&self.b, dim)
    }
}

const DEG2RAD_PY: f64 = DEG2RAD;

/// Python `max(a, b)`: returns `a` unless `b > a`.
fn py_max(a: f64, b: f64) -> f64 {
    if b > a {
        b
    } else {
        a
    }
}
