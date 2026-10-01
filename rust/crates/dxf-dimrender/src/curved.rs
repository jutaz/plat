//! Port of `ezdxf.render.dim_curved` (`AngularDimension`, `Angular3PDimension`,
//! `ArcLengthDimension`).

use crate::base::*;
use crate::R;
use dxf_math::constructions::BBox;
use dxf_math::construct::intersection_line_line_2d;
use dxf_math::ocs::arc_angle_span_rad;
use dxf_math::ucs::Ucs;
use dxf_math::Vec3;
use dxf_tools::render_small::arrows;
use dxf_tools::texthelp::is_upside_down_text_angle;
use serde_json::{json, Map, Value};

const MISSING_DEFPOINT: &str = "DXFMissingDefinitionPoint";
const ZERO_DIV: &str = "ZeroDivisionError";
const UPSIDE_DOWN_TOL: f64 = 3.0;
const INTERSECTION_TOL: f64 = 1e-10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Angular2L,
    Angular3P,
    ArcLength,
}

pub struct CurvedDimension {
    pub b: Base,
    pub kind: Kind,
    pub center: V2,
    pub radius: f64,
    pub ext1_dir: V2,
    pub ext2_dir: V2,
    pub start_angle_rad: f64,
    pub end_angle_rad: f64,
    pub span: f64,
    pub center_angle_rad: f64,
    pub ext1_start: V2,
    pub ext2_start: V2,
    pub leg1_start: V2,
    pub leg1_end: V2,
    pub leg2_start: V2,
    pub leg2_end: V2,
    pub dim_line_location: V2,
    pub arrows_outside: bool,
    pub remove_hidden: bool,
    pub text_box: BBox,
}

fn xy(v: Vec3) -> V2 {
    V2::new(v.x, v.y)
}

fn required(p: Option<Vec3>) -> R<V2> {
    p.map(xy).ok_or(MISSING_DEFPOINT)
}

fn fits_into_arc_span(length: f64, radius: f64, arc_span: f64) -> R<bool> {
    if radius == 0.0 {
        return Err(ZERO_DIV);
    }
    Ok(arc_span > length / radius)
}

pub fn detect_closer_defpoint(direction: V2, base: V2, p1: V2, p2: V2) -> V2 {
    let d0 = direction.dot(base);
    let d1 = direction.dot(p1);
    let d2 = direction.dot(p2);
    if (d1 - d0).abs() <= (d2 - d0).abs() {
        p1
    } else {
        p2
    }
}

fn arrow_offset_angles(name: &str, size: f64, radius: f64) -> R<(f64, f64)> {
    if radius == 0.0 {
        return Err(ZERO_DIV);
    }
    let mut start = 0.0;
    let mut end = size / radius;
    let length = arrows::arrow_length(name, size);
    if length > 0.0 {
        start = length / radius;
        end *= 2.0;
    }
    Ok((start, end))
}

fn center_leader_points(target: V2, tb: &BBox, leg_length: f64) -> R<(V2, V2)> {
    let c = tb.corners();
    let p = |i: usize| V2::new(c[i].0, c[i].1);
    let left = p(0).lerp(p(3), 0.5);
    let right = p(1).lerp(p(2), 0.5);
    let mut connection = left;
    let mut leg = p(0).sub(p(1)).normalize(leg_length)?;
    if target.distance(left) > target.distance(right) {
        connection = right;
        leg = leg.neg();
    }
    Ok((connection.add(leg), connection))
}

impl CurvedDimension {
    pub fn new(doc: DocInfo, dim: Dim, ucs: Option<Ucs>, style: Style) -> R<CurvedDimension> {
        let kind = if dim.is_arc {
            Kind::ArcLength
        } else {
            match dim.dimtype {
                2 => Kind::Angular2L,
                5 => Kind::Angular3P,
                _ => return Err("DXFValueError"),
            }
        };
        let (mut leg1_start, mut leg1_end, mut leg2_start, mut leg2_end) = (V2::new(0.0, 0.0), V2::new(0.0, 0.0), V2::new(0.0, 0.0), V2::new(0.0, 0.0));
        let mut dim_line_location = V2::new(0.0, 0.0);
        let mut fixed_center = V2::new(0.0, 0.0);
        let mut arc_radius = 0.0;
        match kind {
            Kind::Angular2L => {
                leg1_start = xy(dim.defpoint);
                leg1_end = required(dim.defpoint4)?;
                leg2_start = xy(dim.defpoint3);
                leg2_end = xy(dim.defpoint2);
                dim_line_location = required(dim.defpoint5)?;
            }
            Kind::Angular3P | Kind::ArcLength => {
                dim_line_location = xy(dim.defpoint);
                leg1_start = xy(dim.defpoint2);
                leg2_start = xy(dim.defpoint3);
                fixed_center = required(dim.defpoint4)?;
                if kind == Kind::ArcLength {
                    arc_radius = leg1_start.sub(fixed_center).mag();
                }
            }
        }

        let measure = if kind == Kind::ArcLength { MeasureKind::ArcLength } else { MeasureKind::Angle };
        let b = Base::with_kind(doc, dim, ucs, style, measure)?;

        let center = if kind == Kind::Angular2L {
            match intersection_line_line_2d([leg1_start.t(), leg1_end.t()], [leg2_start.t(), leg2_end.t()], true, INTERSECTION_TOL) {
                Some(p) => V2::new(p.0, p.1),
                None => leg1_end.lerp(leg2_end, 0.5),
            }
        } else {
            fixed_center
        };
        let radius = dim_line_location.sub(center).mag();
        let (ext1_dir, ext2_dir) = if kind == Kind::Angular2L {
            let s1 = if leg1_start.isclose(center) { leg1_end } else { leg1_start };
            let d1 = s1.sub(center).normalize(1.0)?;
            let s2 = if leg2_start.isclose(center) { leg2_end } else { leg2_start };
            (d1, s2.sub(center).normalize(1.0)?)
        } else {
            (leg1_start.sub(center).normalize(1.0)?, leg2_start.sub(center).normalize(1.0)?)
        };
        let start_angle_rad = ext1_dir.angle();
        let end_angle_rad = ext2_dir.angle();
        let span = arc_angle_span_rad(start_angle_rad, end_angle_rad);
        let center_angle_rad = start_angle_rad + span / 2.0;

        let mut d = CurvedDimension {
            b,
            kind,
            center,
            radius,
            ext1_dir,
            ext2_dir,
            start_angle_rad,
            end_angle_rad,
            span,
            center_angle_rad,
            ext1_start: V2::new(0.0, 0.0),
            ext2_start: V2::new(0.0, 0.0),
            leg1_start,
            leg1_end,
            leg2_start,
            leg2_end,
            dim_line_location,
            arrows_outside: false,
            remove_hidden: true,
            text_box: BBox::new((0.0, 0.0), 0.0, 0.0, 0.0),
        };

        let raw = if kind == Kind::ArcLength { arc_angle_span_rad(start_angle_rad, end_angle_rad) * arc_radius } else { span };
        d.b.measurement.update(raw)?;
        if d.b.tol.has_limits {
            let v = d.b.measurement.value;
            d.b.tol.update_limits(v)?;
        }
        d.text_box = d.b.init_text_box();
        d.setup_text_and_arrow_fitting()?;
        d.setup_text_location()?;
        d.text_box.center = d.b.measurement.text_location.t();
        d.text_box.angle = d.b.measurement.text_rotation.unwrap_or(0.0);
        d.b.geometry.text_box = Some(d.text_box);
        d.b.dim.text_midpoint = Some(v3(d.b.measurement.text_location));

        if kind == Kind::Angular2L {
            d.ext1_start = detect_closer_defpoint(d.ext1_dir, d.dim_line_location, d.leg1_start, d.leg1_end);
            d.ext2_start = detect_closer_defpoint(d.ext2_dir, d.dim_line_location, d.leg2_start, d.leg2_end);
        } else {
            d.ext1_start = d.leg1_start;
            d.ext2_start = d.leg2_start;
        }
        Ok(d)
    }

    fn dim_midpoint(&self) -> V2 {
        self.center.add(V2::from_angle(self.center_angle_rad, self.radius))
    }

    fn default_location(&self, shift: f64) -> V2 {
        let radius = self.radius + self.b.measurement.text_vertical_distance() + shift;
        self.center.add(V2::from_angle(self.center_angle_rad, 1.0).mul(radius))
    }

    fn setup_text_and_arrow_fitting(&mut self) -> R<()> {
        let width = self.text_box.width;
        self.b.measurement.is_wide_text = !fits_into_arc_span(width, self.radius, self.span)?;
        let space = width + 2.0 * self.b.arrows.arrow_size;
        self.arrows_outside = !fits_into_arc_span(space, self.radius, self.span)?;
        self.b.measurement.text_is_outside = !fits_into_arc_span(space * 1.1, self.radius, self.span)?;
        if self.b.measurement.text_is_outside && self.b.measurement.user_text_rotation.is_none() {
            self.remove_hidden = false;
        }
        Ok(())
    }

    fn setup_text_location(&mut self) -> R<()> {
        let at_default = self.b.measurement.user_location.is_none();
        let has_shift = self.b.measurement.text_shift_h != 0.0 || self.b.measurement.text_shift_v != 0.0;
        let radial_dir;
        if at_default {
            radial_dir = V2::from_angle(self.center_angle_rad, 1.0);
            let mut shift_up = 0.0;
            if self.b.measurement.text_is_outside {
                self.b.measurement.text_valign = 1;
                if self.b.measurement.is_wide_text {
                    shift_up = self.b.extension_lines.extension_above;
                }
            }
            self.b.measurement.text_location = self.default_location(shift_up);
            if self.b.measurement.text_valign > 0 && !has_shift {
                self.remove_hidden = false;
            }
        } else {
            let mut user = self.b.measurement.user_location.unwrap();
            if self.b.measurement.relative_user_location {
                user = user.add(self.dim_midpoint());
            }
            self.b.measurement.text_location = user;
            match self.b.measurement.text_movement_rule {
                0 => {
                    self.radius = self.center.sub(user).mag();
                    self.setup_text_and_arrow_fitting()?;
                }
                1 => {
                    if self.b.measurement.user_text_rotation.is_none() {
                        self.b.measurement.user_text_rotation = Some(0.0);
                    }
                    self.b.measurement.text_is_outside = true;
                }
                2 => self.b.measurement.text_is_outside = true,
                _ => {}
            }
            radial_dir = self.b.measurement.text_location.sub(self.center).normalize(1.0)?;
        }
        let tangential = radial_dir.orthogonal_cw();

        if at_default && has_shift {
            let (h, v) = (self.b.measurement.text_shift_h, self.b.measurement.text_shift_v);
            if h != 0.0 {
                self.b.measurement.text_location = self.b.measurement.text_location.add(tangential.mul(h));
            }
            if v != 0.0 {
                self.b.measurement.text_location = self.b.measurement.text_location.add(radial_dir.mul(v));
            }
        }

        let mut rotation = match self.b.measurement.user_text_rotation {
            Some(r) => r,
            None => tangential.angle_deg(),
        };
        if !self.b.geometry.requires_extrusion {
            let wcs_angle = self.b.geometry.to_ocs_angle_deg(rotation)?;
            if is_upside_down_text_angle(wcs_angle, UPSIDE_DOWN_TOL) {
                self.b.measurement.has_upside_down_correction = true;
                rotation += 180.0;
            }
        }
        self.b.measurement.text_rotation = Some(rotation);
        Ok(())
    }

    fn leader_points(&self) -> R<(V2, V2)> {
        if self.b.measurement.text_valign == 0 {
            return center_leader_points(self.dim_midpoint(), &self.text_box, self.b.arrows.arrow_size);
        }
        let c = self.text_box.corners();
        let p = |i: usize| V2::new(c[i].0, c[i].1);
        let (p1, p2) = if self.b.measurement.has_upside_down_correction { (p(2), p(3)) } else { (p(0), p(1)) };
        Ok(order_leader_points(self.dim_midpoint(), p1, p2))
    }

    fn defpoints(&self) -> Vec<V2> {
        match self.kind {
            Kind::Angular2L => vec![self.leg1_start, self.leg1_end, self.leg2_start, self.leg2_end, self.dim_line_location],
            _ => vec![self.dim_line_location, self.leg1_start, self.leg2_start, self.center],
        }
    }

    pub fn render(&mut self) -> R<()> {
        self.b.render_prepare();
        self.add_extension_lines()?;
        let (adjust_start, adjust_end) = self.add_arrows()?;
        if !self.b.measurement.text.is_empty() {
            let text = if self.b.geometry.supports_r2000 { self.b.compile_mtext() } else { self.b.measurement.text.clone() };
            let (loc, rot) = (self.b.measurement.text_location, self.b.measurement.text_rotation.unwrap_or(0.0));
            self.b.add_text(&text, loc, rot)?;
            if self.b.measurement.has_leader {
                let (p1, p2) = self.leader_points()?;
                let mid = self.dim_midpoint();
                self.b.add_leader(mid, p1, p2)?;
            }
        }
        self.add_dimension_line(adjust_start, adjust_end)?;
        let pts = self.defpoints();
        self.b.geometry.add_defpoints(&pts)
    }

    fn add_extension_lines(&mut self) -> R<()> {
        if !self.b.extension_lines.suppress1 {
            let a = self.b.extension_lines.dxfattribs(1);
            self.add_ext_line(self.ext1_start, self.ext1_dir, &a)?;
        }
        if !self.b.extension_lines.suppress2 {
            let a = self.b.extension_lines.dxfattribs(2);
            self.add_ext_line(self.ext2_start, self.ext2_dir, &a)?;
        }
        Ok(())
    }

    fn add_ext_line(&mut self, mut start: V2, direction: V2, attribs: &Map<String, Value>) -> R<()> {
        let el = &self.b.extension_lines;
        let (center, radius) = (self.center, self.radius);
        let mut ext_above = el.extension_above;
        let is_inside = start.sub(center).mag() > radius;
        if el.has_fixed_length {
            let mut ext_below = el.length_below;
            if is_inside {
                std::mem::swap(&mut ext_below, &mut ext_above);
            }
            start = center.add(direction.mul(radius - ext_below));
        } else {
            let mut offset = el.offset;
            if is_inside {
                ext_above = -ext_above;
                offset = -offset;
            }
            start = start.add(direction.mul(offset));
        }
        let end = center.add(direction.mul(radius + ext_above));
        self.b.add_line(start, end, attribs, false)
    }

    fn add_arrows(&mut self) -> R<(f64, f64)> {
        let attribs = self.b.arrows.dxfattribs();
        let radius = self.radius;
        if radius.abs() < 1e-12 {
            return Ok((0.0, 0.0));
        }
        let start = self.center.add(self.ext1_dir.mul(radius));
        let end = self.center.add(self.ext2_dir.mul(radius));
        let angle1 = self.ext1_dir.orthogonal().angle_deg();
        let angle2 = self.ext2_dir.orthogonal().angle_deg();
        let outside = self.arrows_outside;
        let (a1, a2) = (!self.b.arrows.suppress1, !self.b.arrows.suppress2);
        let (tick, size) = (self.b.arrows.tick_size, self.b.arrows.arrow_size);
        let (n1, n2) = (self.b.arrows.arrow1_name.clone(), self.b.arrows.arrow2_name.clone());
        let (mut start_offset, mut end_offset) = (0.0, 0.0);

        if tick > 0.0 {
            if a1 {
                self.b.add_blockref("OBLIQUE", start, angle1, tick * 2.0, &attribs)?;
            }
            if a2 {
                self.b.add_blockref("OBLIQUE", end, angle2, tick * 2.0, &attribs)?;
            }
        } else {
            let mut tilt = size / radius * 0.5 * RAD2DEG;
            let mut start_angle = angle1 + 180.0;
            let mut end_angle = angle2;
            if outside {
                start_angle += 180.0;
                end_angle += 180.0;
                tilt = -tilt;
            }
            if a1 {
                self.b.add_blockref(&n1, start, start_angle + tilt, size, &attribs)?;
            }
            if a2 {
                self.b.add_blockref(&n2, end, end_angle - tilt, size, &attribs)?;
            }
            if !outside {
                if a1 {
                    start_offset = arrows::arrow_length(&n1, size) / radius;
                }
                if a2 {
                    end_offset = arrows::arrow_length(&n2, size) / radius;
                }
            }
        }
        Ok((start_offset, end_offset))
    }

    fn add_dimension_line(&mut self, mut start_offset: f64, mut end_offset: f64) -> R<()> {
        let (start_angle, end_angle) = (self.start_angle_rad, self.end_angle_rad);
        let size = self.b.arrows.arrow_size;
        let radius = self.radius;
        let max_adjustment = self.span.abs() / 2.0;
        if start_offset > max_adjustment {
            start_offset = 0.0;
        }
        if end_offset > max_adjustment {
            end_offset = 0.0;
        }
        let attribs = self.b.dimension_line.dxfattribs();
        self.b.add_arc(self.center, radius, start_angle + start_offset, end_angle - end_offset, &attribs, self.remove_hidden)?;
        if self.arrows_outside && !self.b.arrows.has_ticks() {
            let name = self.b.arrows.arrow1_name.clone();
            let (s, e) = arrow_offset_angles(&name, size, radius)?;
            self.b.add_arc(self.center, radius, start_angle - e, start_angle - s, &attribs, false)?;
            let (s, e) = arrow_offset_angles(&name, size, radius)?;
            self.b.add_arc(self.center, radius, end_angle + s, end_angle + e, &attribs, false)?;
        }
        Ok(())
    }

    pub fn finalize(&mut self) -> R<()> {
        let g = &self.b.geometry;
        let d = &mut self.b.dim;
        d.defpoint = g.to_wcs(d.defpoint);
        d.defpoint2 = g.to_wcs(d.defpoint2);
        d.defpoint3 = g.to_wcs(d.defpoint3);
        d.defpoint4 = d.defpoint4.map(|p| g.to_wcs(p));
        d.defpoint5 = d.defpoint5.map(|p| g.to_wcs(p));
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
        let opt = |v: Option<Vec3>| v.map(v3j).unwrap_or(Value::Null);
        let dim = json!({
            "defpoint": v3j(d.defpoint),
            "defpoint2": v3j(d.defpoint2),
            "defpoint3": v3j(d.defpoint3),
            "defpoint4": opt(d.defpoint4),
            "defpoint5": opt(d.defpoint5),
            "text_midpoint": opt(d.text_midpoint),
            "extrusion": opt(d.extrusion),
        });
        let m = &self.b.measurement;
        json!({
            "entities": self.b.geometry.entities,
            "dimension": dim,
            "measurement": {
                "text": m.text,
                "value": m.value,
                "text_location": m.text_location.json(),
                "text_rotation": m.text_rotation,
                "is_wide_text": m.is_wide_text,
                "text_is_outside": m.text_is_outside,
                "tol_text": self.b.tol.text,
                "tol_upper": self.b.tol.text_upper,
                "tol_lower": self.b.tol.text_lower,
                "tol_valign": self.b.tol.valign,
                "tol_decimal_places": self.b.tol.decimal_places,
                "decimal_separator": m.decimal_separator,
                "mtext": self.b.compile_mtext(),
                "arrows_outside": self.arrows_outside,
            },
        })
    }
}
