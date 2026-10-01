//! Port of `ezdxf.render.dim_diameter.DiameterDimension`: the overridden
//! rendering methods of the `RadiusDimension` subclass (the struct carries a
//! `diameter` flag, see `dim_radius.rs`).

use crate::base::*;
use crate::dim_radius::{add_center_mark, RadiusDimension};
use crate::R;

impl RadiusDimension {
    fn add_arrow_1(&mut self, rotate: bool) -> R<V2> {
        if !self.b.arrows.suppress1 {
            return self.add_arrow(self.point_on_circle, rotate);
        }
        Ok(self.point_on_circle)
    }

    fn add_arrow_2(&mut self, rotate: bool) -> R<V2> {
        if !self.b.arrows.suppress2 {
            return self.add_arrow(self.point_on_circle2, rotate);
        }
        Ok(self.point_on_circle2)
    }

    fn add_diameter_dim_line(&mut self, start: V2, end: V2) -> R<()> {
        let attribs = self.b.dimension_line.dxfattribs();
        self.b.add_line(start, end, &attribs, true)
    }

    pub(crate) fn diameter_render_default_location(&mut self) -> R<()> {
        if self.b.measurement.text_is_outside {
            let cp1 = self.add_arrow_1(true)?;
            if self.outside_text_force_dimline {
                let cp2 = self.add_arrow_2(true)?;
                self.add_diameter_dim_line(cp1, cp2)?;
            } else {
                add_center_mark(self)?;
            }
            if self.b.measurement.text_outside_horizontal {
                self.add_horiz_ext_line_default(cp1)?;
            } else {
                self.add_radial_ext_line_default(cp1)?;
            }
            return Ok(());
        }
        let cp1 = self.add_arrow_1(false)?;
        if self.b.measurement.text_movement_rule == 1 {
            let center = self.center;
            self.add_radial_dim_line_from_text(center, cp1)?;
            add_center_mark(self)?;
        } else {
            let cp2 = self.add_arrow_2(true)?;
            self.add_diameter_dim_line(cp1, cp2)?;
        }
        Ok(())
    }

    pub(crate) fn diameter_render_user_location(&mut self) -> R<()> {
        let preserve_outside = self.b.measurement.text_is_outside;
        let leader = self.b.measurement.text_movement_rule != 2;
        if !leader {
            self.b.measurement.text_is_outside = false;
        }
        let outside = self.b.measurement.text_is_outside;
        let cp1 = self.add_arrow_1(outside)?;
        if outside {
            if self.outside_text_force_dimline {
                let end = self.point_on_circle;
                self.add_radial_dim_line(end)?;
            } else {
                add_center_mark(self)?;
            }
            if self.b.measurement.text_outside_horizontal {
                self.add_horiz_ext_line_user(cp1)?;
            } else {
                self.add_radial_ext_line_user(cp1)?;
            }
        } else if self.b.measurement.text_inside_horizontal {
            self.add_horiz_ext_line_user(cp1)?;
        } else if self.b.measurement.text_movement_rule == 2 {
            let cp2 = self.add_arrow_2(true)?;
            let attribs = self.b.dimension_line.dxfattribs();
            self.b.add_line(cp1, cp2, &attribs, true)?;
        } else {
            let start = self.b.measurement.user_location.expect("user location");
            self.add_radial_dim_line_from_text(start, cp1)?;
            add_center_mark(self)?;
        }
        self.b.measurement.text_is_outside = preserve_outside;
        Ok(())
    }
}
