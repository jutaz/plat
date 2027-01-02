//! Port of `ezdxf.render.dim_linear.LinearDimension`.

use crate::base::*;
use crate::R;
use dxf_math::constructions::Ray;
use dxf_math::ucs::Ucs;
use dxf_math::Vec3;
use dxf_tools::render_small::arrows;
use serde_json::{json, Map, Value};

pub struct LinearDimension {
    pub b: Base,
    pub oblique_angle: f64,
    pub dim_line_angle: f64,
    pub dim_line_angle_rad: f64,
    pub ext_line_angle: f64,
    pub ext_line_angle_rad: f64,
    pub ext1_line_start: V2,
    pub ext2_line_start: V2,
    pub dim_line_start: V2,
    pub dim_line_end: V2,
    pub dim_line_center: V2,
    pub dim_line_vec: V2,
    pub multi_point_mode: bool,
    pub move_wide_text: Option<i64>,
    pub total_text_width: f64,
    pub required_arrows_space: f64,
    pub arrows_outside: bool,
    pub leader1: V2,
    pub leader2: V2,
}

fn ray(p: V2, angle: f64) -> R<Ray> {
    Ray::new(p.t(), None, Some(angle)).map_err(|e| e.name())
}

fn isect(a: &Ray, b: &Ray) -> R<V2> {
    a.intersect(b).map(|p| V2::new(p.0, p.1)).map_err(|e| e.name())
}

fn vec2(v: Vec3) -> V2 {
    V2::new(v.x, v.y)
}

/// Match `_resolve_oblique_angle`: absent, non-finite and parallel oblique
/// angles fall back to 90.0 degrees.
fn resolve_oblique_angle(
    dim_line_ray: &Ray,
    dim_line_angle: f64,
    oblique_angle: Option<f64>,
) -> R<f64> {
    let Some(oblique_angle) = oblique_angle else {
        return Ok(90.0);
    };
    if !oblique_angle.is_finite() {
        return Ok(90.0);
    }
    let ext_ray = ray(
        V2::new(0.0, 0.0),
        (dim_line_angle + oblique_angle) * DEG2RAD,
    )?;
    if dim_line_ray.is_parallel(&ext_ray) {
        return Ok(90.0);
    }
    Ok(oblique_angle)
}

impl LinearDimension {
    pub fn new(doc: DocInfo, dim: Dim, ucs: Option<Ucs>, style: Style) -> R<LinearDimension> {
        let mut b = Base::new(doc, dim, ucs, style)?;
        if b.measurement.text_movement_rule == 0 {
            b.measurement.text_movement_rule = 2;
        }
        let dim_line_angle = b.dim.angle;
        let dim_line_angle_rad = dim_line_angle * DEG2RAD;
        let dim_line_ray = ray(vec2(b.dim.defpoint), dim_line_angle_rad)?;
        let oblique_angle =
            resolve_oblique_angle(&dim_line_ray, dim_line_angle, b.dim.oblique_angle)?;
        let ext_line_angle = dim_line_angle + oblique_angle;
        let ext_line_angle_rad = ext_line_angle * DEG2RAD;

        b.measurement.text_rotation = Some(dim_line_angle);
        if b.measurement.text_halign == 3 || b.measurement.text_halign == 4 {
            b.measurement.text_rotation = Some(ext_line_angle);
        }

        let ext1_line_start = vec2(b.dim.defpoint2);
        let ext2_line_start = vec2(b.dim.defpoint3);
        let ext1_ray = ray(ext1_line_start, ext_line_angle_rad)?;
        let ext2_ray = ray(ext2_line_start, ext_line_angle_rad)?;

        let dim_line_start = isect(&dim_line_ray, &ext1_ray)?;
        let dim_line_end = isect(&dim_line_ray, &ext2_ray)?;
        let dim_line_center = dim_line_start.lerp(dim_line_end, 0.5);
        let dim_line_vec = if dim_line_start == dim_line_end {
            V2::from_angle(dim_line_angle_rad, 1.0)
        } else {
            dim_line_end.sub(dim_line_start).normalize(1.0)?
        };
        b.dim.defpoint = v3(dim_line_start);

        let raw_measurement = dim_line_end.sub(dim_line_start).mag();
        b.measurement.update(raw_measurement)?;

        let multi_point_mode = b.style.pop("multi_point_mode").map(|v| v.as_bool().unwrap_or(v.as_f64().map(|f| f != 0.0).unwrap_or(false))).unwrap_or(false);
        let move_wide_text = b.style.pop("move_wide_text").and_then(|v| v.as_f64()).map(|f| f as i64);

        let required_arrows_space = 2.0 * b.arrows.arrow_size + b.measurement.text_gap;
        let arrows_outside = required_arrows_space > raw_measurement;

        let mut d = LinearDimension {
            b,
            oblique_angle,
            dim_line_angle,
            dim_line_angle_rad,
            ext_line_angle,
            ext_line_angle_rad,
            ext1_line_start,
            ext2_line_start,
            dim_line_start,
            dim_line_end,
            dim_line_center,
            dim_line_vec,
            multi_point_mode,
            move_wide_text,
            total_text_width: 0.0,
            required_arrows_space,
            arrows_outside,
            leader1: V2::new(0.0, 0.0),
            leader2: V2::new(0.0, 0.0),
        };
        d.place_text(raw_measurement)?;
        Ok(d)
    }

    fn place_text(&mut self, raw_measurement: f64) -> R<()> {
        if self.b.measurement.text.is_empty() {
            return Ok(());
        }
        self.total_text_width = self.b.total_text_width();
        if self.b.tol.has_limits {
            let v = self.b.measurement.value;
            self.b.tol.update_limits(v)?;
        }
        if self.multi_point_mode {
            self.b.measurement.text_vertical_position = 0.0;
        }
        let required_space = if self.b.measurement.text_valign == 0 && self.b.measurement.text_vertical_position.abs() < 0.7 {
            self.total_text_width + 2.0 * self.b.arrows.arrow_size
        } else {
            self.total_text_width
        };
        self.b.measurement.is_wide_text = required_space > raw_measurement;

        if !self.b.measurement.force_text_inside {
            self.b.measurement.text_is_outside = self.b.measurement.is_wide_text;
        } else if self.b.measurement.is_wide_text && self.b.measurement.text_halign < 3 {
            self.b.measurement.text_halign = 0;
        }

        if self.multi_point_mode && self.b.measurement.is_wide_text && self.move_wide_text.map(|m| m != 0).unwrap_or(false) {
            let m = &mut self.b.measurement;
            let shift_value = m.text_height + m.text_gap;
            if self.move_wide_text == Some(1) {
                m.text_shift_v = shift_value;
                if m.vertical_placement() == -1.0 {
                    m.text_shift_v += shift_value;
                }
            } else if self.move_wide_text == Some(2) {
                m.text_shift_v = -shift_value;
                if m.vertical_placement() == 1.0 {
                    m.text_shift_v -= shift_value;
                }
            }
        }

        self.b.measurement.text_location = self.get_text_location()?;

        let m = &self.b.measurement;
        let mut rotation = m.text_rotation.unwrap_or(0.0);
        if let Some(r) = m.user_text_rotation {
            rotation = r;
        } else if m.text_is_outside && m.text_outside_horizontal {
            rotation = 0.0;
        } else if m.text_is_inside() && m.text_inside_horizontal {
            rotation = 0.0;
        }
        self.b.measurement.text_rotation = Some(rotation);

        let tb = self.b.init_text_box();
        self.b.geometry.text_box = Some(tb);
        if self.b.measurement.has_leader {
            let c = tb.corners();
            let (p1, p2) = (V2::new(c[0].0, c[0].1), V2::new(c[1].0, c[1].1));
            let (l1, l2) = order_leader_points(self.dim_line_center, p1, p2);
            self.leader1 = l1;
            self.leader2 = l2;
            self.b.dim.text_midpoint = Some(v3(l1));
        } else {
            self.b.dim.text_midpoint = Some(v3(self.b.measurement.text_location));
        }
        Ok(())
    }

    pub fn render(&mut self) -> R<()> {
        self.b.render_prepare();
        let (sup1, sup2) = (self.b.extension_lines.suppress1, self.b.extension_lines.suppress2);
        let halign = self.b.measurement.text_halign;
        if !sup1 {
            let (s, e) = self.extension_line_points(self.ext1_line_start, self.dim_line_start, halign == 3)?;
            let a = self.b.extension_lines.dxfattribs(1);
            self.b.add_line(s, e, &a, false)?;
        }
        if !sup2 {
            let (s, e) = self.extension_line_points(self.ext2_line_start, self.dim_line_end, halign == 4)?;
            let a = self.b.extension_lines.dxfattribs(2);
            self.b.add_line(s, e, &a, false)?;
        }
        let (start, end) = self.add_arrows()?;
        self.add_dimension_line(start, end)?;

        if !self.b.measurement.text.is_empty() {
            let text = if self.b.geometry.supports_r2000 { self.b.compile_mtext() } else { self.b.measurement.text.clone() };
            let (loc, rot) = (self.b.measurement.text_location, self.b.measurement.text_rotation.unwrap_or(0.0));
            self.b.add_text(&text, loc, rot)?;
            if self.b.measurement.has_leader {
                self.b.add_leader(self.dim_line_center, self.leader1, self.leader2)?;
            }
        }
        self.b.geometry.add_defpoints(&[self.dim_line_start, self.ext1_line_start, self.ext2_line_start])
    }

    fn get_text_location(&mut self) -> R<V2> {
        if self.b.measurement.has_relative_text_movement() {
            let loc = self.default_text_location()?;
            let rot = self.b.measurement.text_rotation.unwrap_or(0.0);
            let loc = self.b.measurement.apply_text_shift(loc, rot);
            self.b.measurement.location_override(loc, false, false);
        }
        if let Some(mut location) = self.b.measurement.user_location {
            if self.b.measurement.relative_user_location {
                location = self.dim_line_center.add(location);
            }
            self.b.measurement.text_is_outside = true;
            Ok(location)
        } else {
            self.default_text_location()
        }
    }

    fn default_text_location(&self) -> R<V2> {
        let (start, end) = (self.dim_line_start, self.dim_line_end);
        let m = &self.b.measurement;
        let mut halign = m.text_halign;
        let ext = &self.b.extension_lines;
        let mut location;
        if halign == 3 || halign == 4 {
            let hdist = m.text_gap + m.text_height / 2.0;
            let hvec = self.dim_line_vec.mul(hdist);
            location = (if halign == 3 { start } else { end }).sub(hvec);
            let vdist = ext.extension_above + self.total_text_width / 2.0;
            location = location.add(V2::from_deg_angle(self.ext_line_angle, 1.0).normalize(vdist)?);
        } else {
            if m.text_is_outside {
                halign = 0;
            }
            if halign == 0 {
                location = self.dim_line_center;
            } else {
                let hdist = self.total_text_width / 2.0 + self.b.arrows.arrow_size + m.text_gap;
                location = if halign == 1 {
                    start.add(self.dim_line_vec.mul(hdist))
                } else {
                    end.sub(self.dim_line_vec.mul(hdist))
                };
            }
            let vdist = if m.text_is_outside {
                ext.extension_above + m.text_gap + m.text_height / 2.0
            } else {
                m.text_vertical_distance()
            };
            location = location.add(self.dim_line_vec.orthogonal().normalize(vdist)?);
        }
        Ok(location)
    }

    fn add_arrows(&mut self) -> R<(V2, V2)> {
        let attribs = self.b.arrows.dxfattribs();
        let (mut start, mut end) = (self.dim_line_start, self.dim_line_end);
        let outside = self.arrows_outside;
        let arrow1 = !self.b.arrows.suppress1;
        let arrow2 = !self.b.arrows.suppress2;
        let a = &self.b.arrows;
        let (tick, size, n1, n2) = (a.tick_size, a.arrow_size, a.arrow1_name.clone(), a.arrow2_name.clone());

        if tick > 0.0 {
            if arrow1 {
                self.b.add_blockref("OBLIQUE", start, self.dim_line_angle, tick * 2.0, &attribs)?;
            }
            if arrow2 {
                self.b.add_blockref("OBLIQUE", end, self.dim_line_angle, tick * 2.0, &attribs)?;
            }
        } else {
            let mut start_angle = self.dim_line_angle + 180.0;
            let mut end_angle = self.dim_line_angle;
            if outside {
                std::mem::swap(&mut start_angle, &mut end_angle);
            }
            if arrow1 {
                self.b.add_blockref(&n1, start, start_angle, size, &attribs)?;
            }
            if arrow2 {
                self.b.add_blockref(&n2, end, end_angle, size, &attribs)?;
            }
            if !outside {
                if arrow1 {
                    let p = arrows::connection_point(&n1, (start.x, start.y), size, start_angle);
                    start = V2::new(p.0, p.1);
                }
                if arrow2 {
                    let p = arrows::connection_point(&n2, (end.x, end.y), size, end_angle);
                    end = V2::new(p.0, p.1);
                }
            } else {
                self.add_arrow_extension_lines()?;
            }
        }
        Ok((start, end))
    }

    fn add_arrow_extension_lines(&mut self) -> R<()> {
        let attribs = self.b.dimension_line.dxfattribs();
        let (start, end) = (self.dim_line_start, self.dim_line_end);
        let size = self.b.arrows.arrow_size;
        let v = self.dim_line_vec;
        if !self.b.arrows.suppress1 && has_arrow_extension(&self.b.arrows.arrow1_name) {
            self.b.add_line(start.sub(v.mul(size)), start.sub(v.mul(2.0 * size)), &attribs, false)?;
        }
        if !self.b.arrows.suppress2 && has_arrow_extension(&self.b.arrows.arrow2_name) {
            self.b.add_line(end.add(v.mul(size)), end.add(v.mul(2.0 * size)), &attribs, false)?;
        }
        Ok(())
    }

    fn add_dimension_line(&mut self, mut start: V2, mut end: V2) -> R<()> {
        let extension = self.dim_line_vec.mul(self.b.dimension_line.extension);
        let ticks = self.b.arrows.has_ticks();
        if ticks || arrows::has_extension_line(&self.b.arrows.arrow1_name) {
            start = start.sub(extension);
        }
        if ticks || arrows::has_extension_line(&self.b.arrows.arrow2_name) {
            end = end.add(extension);
        }
        let attribs = self.b.dimension_line.dxfattribs();
        let dl = &self.b.dimension_line;
        let (s1, s2) = (dl.suppress1, dl.suppress2);
        if s1 || s2 {
            let center = start.lerp(end, 0.5);
            if !s1 {
                self.b.add_line(start, center, &attribs, true)?;
            }
            if !s2 {
                self.b.add_line(center, end, &attribs, true)?;
            }
            Ok(())
        } else {
            self.b.add_line(start, end, &attribs, true)
        }
    }

    fn extension_line_points(&self, start: V2, end: V2, text_above_extline: bool) -> R<(V2, V2)> {
        let direction = if start == end {
            V2::from_deg_angle(self.ext_line_angle, 1.0)
        } else {
            end.sub(start).normalize(1.0)?
        };
        let el = &self.b.extension_lines;
        let start = if el.has_fixed_length {
            end.sub(direction.mul(el.length_below))
        } else {
            start.add(direction.mul(el.offset))
        };
        let mut extension = el.extension_above;
        if text_above_extline {
            extension += self.total_text_width;
        }
        Ok((start, end.add(direction.mul(extension))))
    }

    /// `finalize()`: transform definition points into WCS/OCS.
    pub fn finalize(&mut self) -> R<()> {
        let g = &self.b.geometry;
        let d = &mut self.b.dim;
        d.defpoint = g.to_wcs(d.defpoint);
        d.defpoint2 = g.to_wcs(d.defpoint2);
        d.defpoint3 = g.to_wcs(d.defpoint3);
        match d.text_midpoint {
            Some(p) => d.text_midpoint = Some(g.to_ocs(p)?),
            None if g.ucs.is_some() => return Err("TypeError"),
            None => {}
        }
        d.angle = g.to_ocs_angle_deg(d.angle)?;
        if g.requires_extrusion {
            d.extrusion = Some(g.extrusion);
        }
        Ok(())
    }

    pub fn result(&self) -> Value {
        let d = &self.b.dim;
        let opt = |v: Option<Vec3>| v.map(v3j).unwrap_or(Value::Null);
        let mut dim = Map::new();
        dim.insert("defpoint".into(), v3j(d.defpoint));
        dim.insert("defpoint2".into(), v3j(d.defpoint2));
        dim.insert("defpoint3".into(), v3j(d.defpoint3));
        dim.insert("angle".into(), json!(d.angle));
        dim.insert("text_midpoint".into(), opt(d.text_midpoint));
        dim.insert("extrusion".into(), opt(d.extrusion));
        let m = &self.b.measurement;
        json!({
            "entities": self.b.geometry.entities,
            "dimension": Value::Object(dim),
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
            },
        })
    }
}

#[cfg(test)]
mod oblique_angle_tests {
    use super::*;
    use crate::base::{Dim, DocInfo, Style, StyleInfo};

    fn doc_info() -> DocInfo {
        DocInfo {
            dxfversion: "AC1021".to_string(),
            styles: vec![StyleInfo {
                name: "OpenSansCondensed-Light".to_string(),
                height: Some(0.0),
                width: Some(1.0),
            }],
            blocks: vec!["_ARCHTICK".to_string()],
        }
    }

    fn style() -> Style {
        let base: Map<String, Value> = serde_json::from_value(json!({
            "dimtxt": 0.25,
            "dimasz": 0.175,
            "dimgap": 0.1,
            "dimlfac": 100.0,
            "dimtad": 1,
            "dimtih": 0,
            "dimtoh": 0,
            "dimtix": 0,
            "dimtsz": 0.0,
            "dimdle": 0.0,
            "dimdsep": 46,
            "dimzin": 12,
            "dimdec": 2,
            "dimadec": 2,
            "dimazin": 3,
            "dimtmove": 2,
            "dimsah": 0,
            "dimblk": "ARCHTICK",
            "dimtxsty": "OpenSansCondensed-Light"
        }))
        .unwrap();
        Style { over: Map::new(), base }
    }

    fn dim(angle: f64, oblique_angle: Option<f64>) -> Dim {
        let mut d = Dim::from_json(&json!({
            "layer": "0",
            "color": 256,
            "text": "<>",
            "defpoint": [0.0, 5.0, 0.0],
            "defpoint2": [0.0, 0.0, 0.0],
            "defpoint3": [10.0, 10.0, 0.0],
            "angle": angle,
            "oblique_angle": 0.0
        }));
        d.oblique_angle = oblique_angle;
        d
    }

    fn render(angle: f64, oblique: Option<f64>) -> R<LinearDimension> {
        LinearDimension::new(doc_info(), dim(angle, oblique), None, style())
    }

    #[test]
    fn linear_dimension_parallel_oblique_angle_falls_back_to_90() {
        // Upstream `_resolve_oblique_angle` falls back to 90.0 for None,
        // non-finite and any angle parallel to the dimension line.
        for (angle, oblique) in [
            (0.0, None),
            (0.0, Some(0.0)),
            (30.0, Some(180.0)),
            (30.0, Some(-180.0)),
            (30.0, Some(360.0)),
            (30.0, Some(1e-11)),
            (30.0, Some(f64::NAN)),
            (30.0, Some(f64::INFINITY)),
            (30.0, Some(f64::NEG_INFINITY)),
        ] {
            let d = match render(angle, oblique) {
                Ok(d) => d,
                Err(e) => panic!("angle {angle} oblique {oblique:?}: {e}"),
            };
            assert_eq!(d.oblique_angle, 90.0, "angle {angle} oblique {oblique:?}");
            assert_eq!(
                d.ext_line_angle,
                angle + 90.0,
                "angle {angle} oblique {oblique:?}"
            );
        }
    }

    #[test]
    fn linear_dimension_linear477_renders_with_orthogonal_extension_lines() {
        let mut d = render(0.0, Some(0.0)).expect("oblique_angle 0 must fall back to 90");
        assert_eq!(d.oblique_angle, 90.0);
        assert_eq!(d.ext_line_angle, 90.0);
        assert_eq!(d.dim_line_start, V2::new(0.0, 5.0));
        assert_eq!(d.dim_line_end, V2::new(10.0, 5.0));
        assert_eq!(d.b.measurement.text, "1000");
        d.render().unwrap();
        d.finalize().unwrap();
        let r = d.result();
        assert_eq!(r["measurement"]["value"], json!(1000.0));
        assert_eq!(r["measurement"]["text"], json!("1000"));
        assert_eq!(r["entities"].as_array().unwrap().len(), 9);
    }

    #[test]
    fn linear_dimension_preserves_valid_oblique_angle() {
        for (angle, oblique) in [
            (15.0, 1e-9),
            (15.0, 0.001),
            (15.0, 70.0),
            (15.0, 120.0),
            (15.0, -45.0),
        ] {
            let d = render(angle, Some(oblique)).unwrap();
            assert_eq!(d.oblique_angle, oblique, "angle {angle} oblique {oblique}");
            assert_eq!(d.ext_line_angle, angle + oblique);
        }
    }
}
