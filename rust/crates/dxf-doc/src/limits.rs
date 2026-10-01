//! Layout limits, extents and the main viewport of a paperspace
//! (`Layout.reset_extents`, `Layout.reset_limits`, `Paperspace.reset_paper_limits`,
//! `Paperspace.reset_main_viewport`, `Drawing.update_extents/update_limits`).

use crate::drawing::{Drawing, Layout};
use crate::entitydb::{ns_err, Id, Res};
use crate::factories::{self, Attribs};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use serde_json::{json, Value};

const MM_PER_INCH: f64 = 25.4;
const MAIN_VIEWPORT_FLAGS: i64 = 557088;
const VIEWPORT_MARGIN: f64 = 1.1;

fn float_tuple(values: &[f64]) -> PyVal {
    PyVal::Tuple(values.iter().map(|v| PyVal::Float(*v)).collect())
}

impl Drawing {
    /// `Layouts.get(name)`: `KeyError` for an unknown layout.
    pub fn layout_named(&self, name: &str) -> Res<Layout> {
        let key = name.to_uppercase();
        self.layouts.iter().find(|(k, _)| *k == key).map(|(_, l)| l.clone()).ok_or(PyErr::KeyError)
    }

    fn layout_f64(&mut self, object: Id, key: &str) -> Res<f64> {
        self.db().alive(object)?.entity.ns.attr(key).map_err(ns_err)?.as_f64().ok_or(PyErr::Unsupported)
    }

    /// `layout.dxf.get(key)`: `None` if the attribute is not set.
    pub fn layout_get(&mut self, name: &str, key: &str) -> Res<Value> {
        let layout = self.layout_named(name)?;
        self.db().alive(layout.object)?.entity.ns.get(key, Value::Null).map_err(ns_err)
    }

    pub fn layout_set(&mut self, name: &str, key: &str, value: Value) -> Res<()> {
        let layout = self.layout_named(name)?;
        self.db().alive_mut(layout.object)?.entity.ns.set(key, value).map_err(ns_err)
    }

    /// `Layout.reset_extents`.
    pub fn reset_extents(&mut self, name: &str, limits: Option<(Value, Value)>) -> Res<()> {
        let (min, max) = limits.unwrap_or_else(|| (json!([1e20, 1e20, 1e20]), json!([-1e20, -1e20, -1e20])));
        self.layout_set(name, "extmin", min)?;
        self.layout_set(name, "extmax", max)
    }

    /// `Layout.reset_limits`.
    pub fn reset_limits(&mut self, name: &str, min: Option<Value>, max: Option<Value>) -> Res<()> {
        let layout = self.layout_named(name)?;
        let min = min.unwrap_or_else(|| json!([0, 0]));
        let max = match max {
            Some(max) => max,
            None => json!([self.layout_f64(layout.object, "paper_width")?, self.layout_f64(layout.object, "paper_height")?]),
        };
        self.layout_set(name, "limmin", min)?;
        self.layout_set(name, "limmax", max)
    }

    fn unit_factor(&mut self, object: Id) -> Res<f64> {
        let units = self.db().alive(object)?.entity.ns.attr("plot_paper_units").map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
        Ok(if units == 0 { MM_PER_INCH } else { 1.0 })
    }

    /// `Paperspace.reset_paper_limits`.
    pub fn reset_paper_limits(&mut self, name: &str) -> Res<()> {
        let layout = self.layout_named(name)?;
        let object = layout.object;
        let uf = self.unit_factor(object)?;
        let paper_width = self.layout_f64(object, "paper_width")? / uf;
        let paper_height = self.layout_f64(object, "paper_height")? / uf;
        let left = self.layout_f64(object, "left_margin")? / uf;
        let bottom = self.layout_f64(object, "bottom_margin")? / uf;
        let x_offset = self.layout_f64(object, "plot_origin_x_offset")? / uf;
        let y_offset = self.layout_f64(object, "plot_origin_y_offset")? / uf;
        let shift_x = left + x_offset;
        let shift_y = bottom + y_offset;
        self.layout_set(name, "limmin", json!([-shift_x, -shift_y]))?;
        self.layout_set(name, "limmax", json!([paper_width - shift_x, paper_height - shift_y]))
    }

    /// `Drawing.update_extents`.
    pub fn update_extents(&mut self) -> Res<()> {
        let model = self.layout_object(|l| l.name.to_uppercase() == "MODEL").ok_or(PyErr::Unsupported)?;
        let active = self.active_layout_object()?;
        let (extmin, extmax) = (self.layout_point(model, "extmin")?, self.layout_point(model, "extmax")?);
        let is_set = |p: &PyVal| matches!(p, PyVal::Tuple(c) if c.iter().any(|v| *v != PyVal::Float(0.0)));
        if is_set(&extmin) && is_set(&extmax) {
            self.header.set_item("$EXTMIN", &extmin)?;
            self.header.set_item("$EXTMAX", &extmax)?;
        }
        for (var, key) in [("$PEXTMIN", "extmin"), ("$PEXTMAX", "extmax")] {
            let value = self.layout_point(active, key)?;
            self.header.set_item(var, &value)?;
        }
        Ok(())
    }

    /// `Drawing.update_limits`.
    pub fn update_limits(&mut self) -> Res<()> {
        let model = self.layout_object(|l| l.name.to_uppercase() == "MODEL").ok_or(PyErr::Unsupported)?;
        let active = self.active_layout_object()?;
        for (var, key, object) in [("$LIMMIN", "limmin", model), ("$LIMMAX", "limmax", model), ("$PLIMMIN", "limmin", active), ("$PLIMMAX", "limmax", active)] {
            let value = self.layout_point(object, key)?;
            self.header.set_item(var, &value)?;
        }
        Ok(())
    }

    /// `Paperspace.viewports`; the modelspace has no such method.
    pub fn layout_viewports(&mut self, name: &str) -> Res<Vec<Id>> {
        let layout = self.layout_named(name)?;
        if layout.name.to_uppercase() == "MODEL" {
            return Err(PyErr::AttributeError);
        }
        let db = self.db();
        Ok(layout_core::entities(db, layout.block_record).into_iter().filter(|&e| db.records[e].entity.dxftype == "VIEWPORT").collect())
    }

    /// `Paperspace.main_viewport`.
    pub fn main_viewport(&mut self, name: &str) -> Res<Option<Id>> {
        for vp in self.layout_viewports(name)? {
            let ns = &self.db().alive(vp)?.entity.ns;
            if ns.hasattr("status") && ns.attr("status").map_err(ns_err)?.as_i64() == Some(1) {
                return Ok(Some(vp));
            }
            if ns.attr("id").map_err(ns_err)?.as_i64() == Some(1) {
                return Ok(Some(vp));
            }
        }
        Ok(None)
    }

    /// `Paperspace.default_viewport_config`: (center, size).
    pub fn default_viewport_config(&mut self, name: &str) -> Res<([f64; 2], [f64; 2])> {
        let layout = self.layout_named(name)?;
        let o = layout.object;
        let uf = self.unit_factor(o)?;
        let numerator = self.layout_f64(o, "scale_numerator")?;
        let denominator = self.layout_f64(o, "scale_denominator")?;
        if numerator == 0.0 {
            return Err(PyErr::Named("ZeroDivisionError"));
        }
        let scale = denominator / numerator;
        let mut pu = |this: &mut Self, key: &str| -> Res<f64> { Ok(this.layout_f64(o, key)? / uf * scale) };
        let paper_width = pu(self, "paper_width")?;
        let paper_height = pu(self, "paper_height")?;
        let x_offset = pu(self, "plot_origin_x_offset")?;
        let y_offset = pu(self, "plot_origin_y_offset")?;
        let printable_width = paper_width - pu(self, "left_margin")? - pu(self, "right_margin")?;
        let printable_height = paper_height - pu(self, "bottom_margin")? - pu(self, "top_margin")?;
        Ok(([printable_width / 2.0 - x_offset, printable_height / 2.0 - y_offset], [paper_width * VIEWPORT_MARGIN, paper_height * VIEWPORT_MARGIN]))
    }

    /// `Paperspace.add_new_main_viewport`.
    pub fn add_new_main_viewport(&mut self, name: &str) -> Res<Id> {
        let layout = self.layout_named(name)?;
        let (center, size) = self.default_viewport_config(name)?;
        let existing = self.layout_viewports(name)?;
        let mut next_id = 2;
        if !existing.is_empty() {
            let mut ids = Vec::new();
            for &vp in &existing {
                ids.push(self.db().alive(vp)?.entity.ns.attr("id").map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?);
            }
            next_id = ids.into_iter().max().unwrap_or(1) + 1;
        }
        let attribs: Attribs = vec![
            ("center".into(), float_tuple(&center)),
            ("width".into(), PyVal::Float(size[0])),
            ("height".into(), PyVal::Float(size[1])),
            ("status".into(), PyVal::Int(1)),
            ("layer".into(), PyVal::Str("VIEWPORTS".into())),
            ("view_center_point".into(), float_tuple(&center)),
            ("view_height".into(), PyVal::Float(size[1])),
        ];
        let vp = factories::new_entity(self.db(), layout.block_record, "VIEWPORT", &attribs)?;
        self.db().alive_mut(vp)?.entity.ns.set("id", json!(next_id)).map_err(ns_err)?;
        let space = &mut self.db().records[layout.block_record].extra.space;
        if space.len() > 1 {
            let popped = space.pop();
            debug_assert_eq!(popped, Some(vp));
            space.insert(0, vp);
        }
        let handle = self.db().handle_of(vp)?.ok_or(PyErr::Unsupported)?;
        let ns = &mut self.db().alive_mut(vp)?.entity.ns;
        ns.set("id", json!(1)).map_err(ns_err)?;
        ns.set("flags", json!(MAIN_VIEWPORT_FLAGS)).map_err(ns_err)?;
        self.layout_set(name, "viewport_handle", json!(handle))?;
        Ok(vp)
    }

    /// `Paperspace.reset_main_viewport`: returns the viewport.
    pub fn reset_main_viewport(&mut self, name: &str, center: Option<Value>, size: Option<Value>) -> Res<Id> {
        self.layout_named(name)?;
        let vp = match self.main_viewport(name)? {
            Some(vp) => vp,
            None => self.add_new_main_viewport(name)?,
        };
        let (default_center, default_size) = self.default_viewport_config(name)?;
        let center = center.unwrap_or_else(|| json!(default_center));
        let size = size.unwrap_or_else(|| json!(default_size));
        let ns = &mut self.db().alive_mut(vp)?.entity.ns;
        ns.set("center", center).map_err(ns_err)?;
        let (width, height) = match &size {
            Value::Array(items) if items.len() == 2 => (items[0].clone(), items[1].clone()),
            _ => return Err(PyErr::ValueError),
        };
        ns.set("width", width).map_err(ns_err)?;
        ns.set("height", height).map_err(ns_err)?;
        Ok(vp)
    }
}
