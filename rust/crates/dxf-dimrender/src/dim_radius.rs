//! Port of `ezdxf.render.dim_radius` (`RadiusDimension`, `add_center_mark`).
//!
//! `DiameterDimension` subclasses `RadiusDimension` in the oracle; here one
//! struct carries a `diameter` flag and the overridden methods live in
//! `dim_diameter.rs`.

use crate::base::*;
use crate::R;
use dxf_math::Vec3;
use dxf_tools::render_small::arrows;
use serde_json::{json, Map, Value};

pub const RADIUS_PREFIX: char = 'R';
pub const DIAMETER_PREFIX: char = 'Ø';
const DIM_DIAMETER: i64 = 3;
const DIM_RADIUS: i64 = 4;

pub struct RadiusDimension {
    pub b: Base,
    pub diameter: bool,
    pub center: V2,
    pub point_on_circle: V2,
    pub point_on_circle2: V2,
    pub dim_line_vec: V2,
    pub dim_line_angle: f64,
    pub radius: f64,
    pub outside_default_defpoint: V2,
    pub outside_text_force_dimline: bool,
    pub total_text_width: f64,
}

/// `ezdxf.tools.normalize_text_angle(angle, fix_upside_down=True)`
pub fn normalize_text_angle(angle: f64) -> f64 {
    let mut angle = py_mod(angle, 360.0);
    if 90.0 < angle && angle <= 270.0 {
        angle -= 180.0;
        angle = py_mod(angle, 360.0);
    }
    angle
}

/// Python truthiness of a `Vec2`.
fn truthy(v: V2) -> bool {
    v.x != 0.0 || v.y != 0.0
}

fn v3_to_v2(v: Vec3) -> V2 {
    V2::new(v.x, v.y)
}

/// `RadiusMeasurement.update` (`LengthMeasurement.update` with prefixed text).
pub fn update_prefixed(m: &mut Measurement, raw: f64, prefix: char) -> R<()> {
    m.raw_value = raw;
    m.value = raw * m.measurement_factor;
    let stored = m.stored_dim_text.clone();
    if stored == " " {
        m.text = String::new();
        return Ok(());
    }
    let mut formatted = m.format_text(m.value)?;
    if !formatted.is_empty() && !formatted.starts_with(prefix) {
        formatted.insert(0, prefix);
    }
    m.text = if stored.is_empty() { formatted } else { stored.replacen("<>", &formatted, 1) };
    Ok(())
}

impl RadiusDimension {
    pub fn new(doc: DocInfo, dim: Dim, ucs: Option<dxf_math::ucs::Ucs>, style: Style, diameter: bool) -> R<RadiusDimension> {
        let mut b = Base::new(doc, dim, ucs, style)?;
        let defpoint = v3_to_v2(b.dim.defpoint);
        let defpoint4_3 = b.dim.defpoint4.unwrap_or(Vec3::from_xyz(0.0, 0.0, 0.0));
        let defpoint4 = v3_to_v2(defpoint4_3);
        let center = if diameter { defpoint.lerp(defpoint4, 0.5) } else { defpoint };
        let point_on_circle = defpoint4;

        if b.measurement.user_location.is_none()
            && b.measurement.text_is_inside()
            && b.measurement.text_inside_horizontal
            && b.measurement.text_movement_rule == 1
        {
            b.measurement.user_location = Some(center.lerp(point_on_circle, 0.5));
            b.measurement.text_valign = 0;
        }

        let direction = point_on_circle.sub(center);
        let dim_line_vec = direction.normalize(1.0)?;
        let dim_line_angle = dim_line_vec.angle_deg();
        let radius = direction.mag();
        let measured = defpoint4_3.sub(b.dim.defpoint).magnitude();
        update_prefixed(&mut b.measurement, measured, if diameter { DIAMETER_PREFIX } else { RADIUS_PREFIX })?;
        let outside_default_distance = radius + 2.0 * b.arrows.arrow_size;
        let outside_default_defpoint = center.add(dim_line_vec.mul(outside_default_distance));
        let outside_text_force_dimline = b.style.b("dimtofl", true);

        b.measurement.text_is_outside = !b.measurement.force_text_inside;
        if let Some(loc) = b.measurement.user_location {
            b.measurement.text_is_outside = loc.sub(center).mag() > radius;
        }

        let mut d = RadiusDimension {
            b,
            diameter,
            center,
            point_on_circle,
            point_on_circle2: defpoint,
            dim_line_vec,
            dim_line_angle,
            radius,
            outside_default_defpoint,
            outside_text_force_dimline,
            total_text_width: 0.0,
        };

        if !d.b.measurement.text.is_empty() {
            d.total_text_width = d.b.total_text_width();
            if d.b.tol.has_limits {
                let v = d.b.measurement.value;
                d.b.tol.update_limits(v)?;
            }
        }

        let m = &d.b.measurement;
        let mut rotation = d.dim_line_angle;
        if m.text_is_outside && m.text_outside_horizontal {
            rotation = 0.0;
        } else if m.text_is_inside() && m.text_inside_horizontal {
            rotation = 0.0;
        }
        d.b.measurement.text_rotation = Some(normalize_text_angle(rotation));

        d.b.measurement.text_location = d.get_text_location();
        let tb = d.b.init_text_box();
        d.b.geometry.text_box = Some(tb);

        let m = &d.b.measurement;
        let midpoint = match m.user_location {
            Some(u) if truthy(u) => u,
            _ if m.text_is_outside && m.text_outside_horizontal => d.outside_default_defpoint,
            _ => m.text_location,
        };
        d.b.dim.text_midpoint = Some(v3(midpoint));
        Ok(d)
    }

    fn get_text_location(&self) -> V2 {
        if self.b.measurement.user_location.is_some() {
            self.get_user_defined_text_location()
        } else {
            self.get_default_text_location()
        }
    }

    pub(crate) fn text_rotation(&self) -> f64 {
        self.b.measurement.text_rotation.unwrap_or(0.0)
    }

    pub fn get_default_text_location(&self) -> V2 {
        let m = &self.b.measurement;
        if m.text_is_outside && m.text_outside_horizontal {
            let mut hdist = self.total_text_width / 2.0;
            if m.vertical_placement() == 0.0 {
                hdist += self.b.arrows.arrow_size;
            }
            let angle = py_mod(self.dim_line_angle, 360.0);
            if 90.0 < angle && angle <= 270.0 {
                hdist = -hdist;
            }
            return self.outside_default_defpoint.add(V2::new(hdist, m.text_vertical_distance()));
        }
        let vertical_direction = V2::from_deg_angle(self.text_rotation(), 1.0).orthogonal();
        let vertical_distance = m.text_vertical_distance();
        let midpoint = if m.text_is_inside() {
            if self.diameter {
                self.center
            } else {
                let hdist = (self.radius - self.b.arrows.arrow_size) / 2.0;
                self.center.add(self.dim_line_vec.mul(hdist))
            }
        } else {
            let hdist = self.total_text_width / 2.0 + self.b.arrows.arrow_size + m.text_gap;
            self.point_on_circle.add(self.dim_line_vec.mul(hdist))
        };
        midpoint.add(vertical_direction.mul(vertical_distance))
    }

    fn get_user_defined_text_location(&self) -> V2 {
        let m = &self.b.measurement;
        let user = m.user_location.expect("user location");
        let outside_horiz = m.text_is_outside && m.text_outside_horizontal;
        let inside_horiz = m.text_is_inside() && m.text_inside_horizontal;
        if outside_horiz || inside_horiz {
            let mut hdist = self.total_text_width / 2.0;
            if m.vertical_placement() == 0.0 {
                hdist += self.b.arrows.arrow_size;
            }
            if user.x <= self.point_on_circle.x {
                hdist = -hdist;
            }
            return user.add(V2::new(hdist, m.text_vertical_distance()));
        }
        let normal = V2::from_deg_angle(self.text_rotation(), 1.0).orthogonal();
        user.add(normal.mul(m.text_vertical_distance()))
    }

    pub fn render(&mut self) -> R<()> {
        self.b.render_prepare();
        if !self.b.dimension_line.suppress1 {
            if self.b.measurement.user_location.is_some() {
                if self.diameter {
                    self.diameter_render_user_location()?;
                } else {
                    self.render_user_location()?;
                }
            } else if self.diameter {
                self.diameter_render_default_location()?;
            } else {
                self.render_default_location()?;
            }
        }

        if !self.b.measurement.text.is_empty() {
            let text = if self.b.geometry.supports_r2000 { self.b.compile_mtext() } else { self.b.measurement.text.clone() };
            let (loc, rot) = (self.b.measurement.text_location, self.text_rotation());
            self.add_measurement_text(&text, loc, rot)?;
        }
        self.b.geometry.add_defpoints(&[self.center, self.point_on_circle])
    }

    fn add_measurement_text(&mut self, text: &str, pos: V2, rotation: f64) -> R<()> {
        if self.diameter {
            let escaped = text.replace(DIAMETER_PREFIX, "%%c");
            return self.b.add_text(&escaped, pos, rotation);
        }
        self.b.add_text(text, pos, rotation)
    }

    fn render_default_location(&mut self) -> R<()> {
        let outside = self.b.measurement.text_is_outside;
        let acp = if !self.b.arrows.suppress1 { self.add_arrow(self.point_on_circle, outside)? } else { self.point_on_circle };
        if outside {
            if self.outside_text_force_dimline {
                self.add_radial_dim_line(self.point_on_circle)?;
            } else {
                add_center_mark(self)?;
            }
            if self.b.measurement.text_outside_horizontal {
                self.add_horiz_ext_line_default(acp)?;
            } else {
                self.add_radial_ext_line_default(acp)?;
            }
        } else if self.b.measurement.text_movement_rule == 1 {
            let start = self.center.lerp(self.point_on_circle, 0.5);
            self.add_radial_dim_line_from_text(start, acp)?;
            add_center_mark(self)?;
        } else {
            self.add_radial_dim_line(acp)?;
        }
        Ok(())
    }

    fn render_user_location(&mut self) -> R<()> {
        let preserve_outside = self.b.measurement.text_is_outside;
        let leader = self.b.measurement.text_movement_rule != 2;
        if !leader {
            self.b.measurement.text_is_outside = false;
        }
        let outside = self.b.measurement.text_is_outside;
        let acp = if !self.b.arrows.suppress1 { self.add_arrow(self.point_on_circle, outside)? } else { self.point_on_circle };
        if outside {
            if self.outside_text_force_dimline {
                self.add_radial_dim_line(self.point_on_circle)?;
            } else {
                add_center_mark(self)?;
            }
            if self.b.measurement.text_outside_horizontal {
                self.add_horiz_ext_line_user(acp)?;
            } else {
                self.add_radial_ext_line_user(acp)?;
            }
        } else if self.b.measurement.text_inside_horizontal {
            self.add_horiz_ext_line_user(acp)?;
        } else if self.b.measurement.text_movement_rule == 2 {
            self.add_radial_dim_line(acp)?;
        } else {
            let start = self.b.measurement.user_location.expect("user location");
            self.add_radial_dim_line_from_text(start, acp)?;
            add_center_mark(self)?;
        }
        self.b.measurement.text_is_outside = preserve_outside;
        Ok(())
    }

    /// Adds arrow or tick, returns the dimension line connection point.
    pub fn add_arrow(&mut self, location: V2, rotate: bool) -> R<V2> {
        let attribs = self.b.arrows.dxfattribs();
        let tick = self.b.arrows.tick_size;
        if tick > 0.0 {
            self.b.add_blockref("OBLIQUE", location, self.dim_line_angle, tick * 2.0, &attribs)?;
            return Ok(location);
        }
        let name = self.b.arrows.arrow1_name.clone();
        let scale = self.b.arrows.arrow_size;
        let mut angle = self.dim_line_angle;
        if rotate {
            angle += 180.0;
        }
        self.b.add_blockref(&name, location, angle, scale, &attribs)?;
        let p = arrows::connection_point(&name, (location.x, location.y), scale, angle);
        Ok(V2::new(p.0, p.1))
    }

    pub fn add_radial_dim_line(&mut self, end: V2) -> R<()> {
        let attribs = self.b.dimension_line.dxfattribs();
        self.b.add_line(self.center, end, &attribs, true)
    }

    pub fn add_radial_dim_line_from_text(&mut self, start: V2, end: V2) -> R<()> {
        let attribs = self.b.dimension_line.dxfattribs();
        let mut hshift = self.total_text_width / 2.0;
        if self.b.measurement.vertical_placement() != 0.0 {
            hshift = -hshift;
        }
        self.b.add_line(start.add(self.dim_line_vec.mul(hshift)), end, &attribs, false)
    }

    pub(crate) fn add_horiz_ext_line_default(&mut self, start: V2) -> R<()> {
        let attribs = self.b.dimension_line.dxfattribs();
        let defpoint = self.outside_default_defpoint;
        self.b.add_line(start, defpoint, &attribs, false)?;
        let mut hdist = if self.b.measurement.vertical_placement() == 0.0 { self.b.arrows.arrow_size } else { self.total_text_width };
        let angle = py_mod(self.dim_line_angle, 360.0);
        if 90.0 < angle && angle <= 270.0 {
            hdist = -hdist;
        }
        self.b.add_line(defpoint, defpoint.add(V2::new(hdist, 0.0)), &attribs, false)
    }

    pub(crate) fn add_horiz_ext_line_user(&mut self, start: V2) -> R<()> {
        let user = self.b.measurement.user_location.expect("user location");
        let attribs = self.b.dimension_line.dxfattribs();
        self.b.add_line(start, user, &attribs, false)?;
        let mut hdist = if self.b.measurement.vertical_placement() == 0.0 { self.b.arrows.arrow_size } else { self.total_text_width };
        if user.x <= self.point_on_circle.x {
            hdist = -hdist;
        }
        self.b.add_line(user, user.add(V2::new(hdist, 0.0)), &attribs, false)
    }

    pub(crate) fn add_radial_ext_line_default(&mut self, start: V2) -> R<()> {
        let attribs = self.b.dimension_line.dxfattribs();
        let length = self.b.measurement.text_gap + self.total_text_width;
        let end = start.add(self.dim_line_vec.mul(length));
        self.b.add_line(start, end, &attribs, true)
    }

    pub(crate) fn add_radial_ext_line_user(&mut self, start: V2) -> R<()> {
        let attribs = self.b.dimension_line.dxfattribs();
        let mut length = self.total_text_width / 2.0;
        if self.b.measurement.vertical_placement() == 0.0 {
            length = -length;
        }
        let user = self.b.measurement.user_location.expect("user location");
        let end = user.add(self.dim_line_vec.mul(length));
        self.b.add_line(start, end, &attribs, false)
    }

    /// `finalize()`: transform definition points into WCS/OCS.
    pub fn finalize(&mut self) -> R<()> {
        let g = &self.b.geometry;
        let d = &mut self.b.dim;
        d.defpoint = g.to_wcs(d.defpoint);
        d.defpoint4 = Some(g.to_wcs(d.defpoint4.unwrap_or(Vec3::from_xyz(0.0, 0.0, 0.0))));
        if let Some(p) = d.text_midpoint {
            d.text_midpoint = Some(g.to_ocs(p)?);
        }
        if g.requires_extrusion {
            d.extrusion = Some(g.extrusion);
        }
        Ok(())
    }

    pub fn result(&self) -> Value {
        let d = &self.b.dim;
        let mut dim = Map::new();
        dim.insert("defpoint".into(), v3j(d.defpoint));
        dim.insert("defpoint4".into(), d.defpoint4.map(v3j).unwrap_or(Value::Null));
        common_result(&self.b, dim)
    }
}

/// Shared JSON result layout: geometry entities, written-back DIMENSION
/// attributes (`dim` plus `text_midpoint`/`extrusion`) and measurement state.
pub fn common_result(b: &Base, mut dim: Map<String, Value>) -> Value {
    let d = &b.dim;
    let opt = |v: Option<Vec3>| v.map(v3j).unwrap_or(Value::Null);
    dim.insert("text_midpoint".into(), opt(d.text_midpoint));
    dim.insert("extrusion".into(), opt(d.extrusion));
    let m = &b.measurement;
    json!({
        "entities": b.geometry.entities,
        "dimension": Value::Object(dim),
        "measurement": {
            "text": m.text,
            "value": m.value,
            "text_location": m.text_location.json(),
            "text_rotation": m.text_rotation,
            "is_wide_text": m.is_wide_text,
            "text_is_outside": m.text_is_outside,
            "tol_text": b.tol.text,
            "tol_upper": b.tol.text_upper,
            "tol_lower": b.tol.text_lower,
            "tol_valign": b.tol.valign,
            "tol_decimal_places": b.tol.decimal_places,
            "decimal_separator": m.decimal_separator,
            "mtext": b.compile_mtext(),
        },
    })
}

/// `add_center_mark(dim)`: center mark/lines for radius and diameter dimensions.
pub fn add_center_mark(dim: &mut RadiusDimension) -> R<()> {
    let radius = match dim.b.dim.dimtype {
        DIM_RADIUS => dim.b.measurement.raw_value,
        DIM_DIAMETER => dim.b.measurement.raw_value / 2.0,
        _ => return Err("TypeError"),
    };
    let mut mark_size = dim.b.style.f("dimcen", 0.0);
    if mark_size == 0.0 {
        return Ok(());
    }
    let mut center_lines = false;
    if mark_size < 0.0 {
        mark_size = mark_size.abs();
        center_lines = true;
    }
    let center = dim.center;
    let mark_x = V2::new(mark_size, 0.0);
    let mark_y = V2::new(0.0, mark_size);
    let mut attribs = Map::new();
    attribs.insert("color".into(), json!(dim.b.dimension_line.color));
    dim.b.add_line(center.sub(mark_x), center.add(mark_x), &attribs, false)?;
    dim.b.add_line(center.sub(mark_y), center.add(mark_y), &attribs, false)?;

    if center_lines {
        let size = mark_size + radius;
        if size < 2.0 * mark_size {
            return Ok(());
        }
        let start_x = mark_x.mul(2.0);
        let start_y = mark_y.mul(2.0);
        let end_x = V2::new(size, 0.0);
        let end_y = V2::new(0.0, size);
        dim.b.add_line(center.add(start_x), center.add(end_x), &attribs, false)?;
        dim.b.add_line(center.sub(start_x), center.sub(end_x), &attribs, false)?;
        dim.b.add_line(center.add(start_y), center.add(end_y), &attribs, false)?;
        dim.b.add_line(center.sub(start_y), center.sub(end_y), &attribs, false)?;
    }
    Ok(())
}
