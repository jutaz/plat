//! `Drawing.layout()` / `Drawing.paperspace()` / `Layouts.active_layout()`,
//! `Paperspace.page_setup()` and `ARROWS.create_block()` / `arrow_handle()`.

use crate::drawing::{Drawing, Layout};
use crate::entitydb::{ns_err, Id, Res};
use crate::factories::{self, Args, Attribs};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use crate::tables::BLOCK_RECORD;
use dxf_tools::render_small::arrows::{self, ArrowEntity};
use serde_json::{json, Value};

const MODEL_SPACE_RECORD: &str = "*model_space";
const PAPER_SPACE_RECORD: &str = "*paper_space";
const MM_PER_INCH: f64 = 25.4;
const DEFAULT_STANDARD_SCALE: i64 = 16;
const USE_STANDARD_SCALE: i64 = 16;
const DXF12: &str = "AC1009";

/// `const.STD_SCALES`.
const STD_SCALES: [(f64, f64); 32] = [
    (1.0 / 128.0, 12.0),
    (1.0 / 64.0, 12.0),
    (1.0 / 32.0, 12.0),
    (1.0 / 16.0, 12.0),
    (3.0 / 32.0, 12.0),
    (1.0 / 8.0, 12.0),
    (3.0 / 16.0, 12.0),
    (1.0 / 4.0, 12.0),
    (3.0 / 8.0, 12.0),
    (1.0 / 2.0, 12.0),
    (3.0 / 4.0, 12.0),
    (1.0, 12.0),
    (3.0, 12.0),
    (6.0, 12.0),
    (12.0, 12.0),
    (1.0, 1.0),
    (1.0, 2.0),
    (1.0, 4.0),
    (1.0, 8.0),
    (1.0, 10.0),
    (1.0, 16.0),
    (1.0, 20.0),
    (1.0, 30.0),
    (1.0, 40.0),
    (1.0, 50.0),
    (1.0, 100.0),
    (2.0, 1.0),
    (4.0, 1.0),
    (8.0, 1.0),
    (10.0, 1.0),
    (100.0, 1.0),
    (1000.0, 1.0),
];

/// Python type of the `scale` argument of `page_setup`.
pub enum PageScale {
    Standard(i64),
    Ratio(f64, f64),
    /// neither `int` nor `tuple`
    Other,
}

pub struct PageSetup {
    pub size: (f64, f64),
    /// (top, right, bottom, left)
    pub margins: [f64; 4],
    pub units: String,
    pub offset: (f64, f64),
    pub rotation: f64,
    pub rotation_value: Value,
    pub scale: PageScale,
    pub name: String,
    pub device: String,
}

fn is_paperspace(drawing: &mut Drawing, layout: &Layout) -> Res<bool> {
    Ok(!record_name(drawing, layout)?.eq_ignore_ascii_case(MODEL_SPACE_RECORD))
}

fn record_name(drawing: &mut Drawing, layout: &Layout) -> Res<String> {
    let name = drawing.db().alive(layout.block_record)?.entity.ns.attr("name").map_err(ns_err)?;
    Ok(name.as_str().unwrap_or_default().to_lowercase())
}

fn floats(values: &[f64]) -> PyVal {
    PyVal::List(values.iter().map(|v| PyVal::Float(*v)).collect())
}

fn point(x: f64, y: f64) -> PyVal {
    floats(&[x, y])
}

impl Drawing {
    /// `Drawing.layout(name)` = `Layouts.get(name)`; empty name: the first
    /// paperspace in tab order.
    pub fn layout_api_get(&mut self, name: &str) -> Res<Layout> {
        if name.is_empty() {
            let names = self.names_in_taborder()?;
            let first = names.get(1).ok_or(PyErr::IndexError)?.clone();
            return self.layouts_get(&first);
        }
        self.layouts_get(name)
    }

    /// `Layouts.active_layout`.
    pub fn layout_api_active(&mut self) -> Res<Layout> {
        for (_, layout) in self.layouts.clone() {
            if record_name(self, &layout)? == PAPER_SPACE_RECORD {
                return Ok(layout);
            }
        }
        Err(PyErr::DxfStructureError)
    }

    /// `Drawing.paperspace(name)`.
    pub fn layout_api_paperspace(&mut self, name: &str) -> Res<Layout> {
        if name.is_empty() {
            return self.layout_api_active();
        }
        let layout = self.layouts_get(name)?;
        if is_paperspace(self, &layout)? {
            Ok(layout)
        } else {
            Err(PyErr::KeyError)
        }
    }

    /// `Layout.set_plot_flags`.
    fn set_plot_flag(&mut self, object: Id, flag: i64, state: bool) -> Res<()> {
        let flags = self.db().alive(object)?.entity.ns.get("plot_layout_flags", json!(0)).map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
        let flags = if state { flags | flag } else { flags & !flag };
        self.db().set_ns(object, "plot_layout_flags", json!(flags))
    }

    /// `Paperspace.reset_viewports`.
    fn reset_viewports(&mut self, name: &str) -> Res<()> {
        let layout = self.layouts_get(name)?;
        for vp in self.layout_viewports(name)? {
            layout_core::delete_entity(self.db(), layout.block_record, vp)?;
        }
        self.add_new_main_viewport(name)?;
        Ok(())
    }

    /// `Paperspace.page_setup`.
    pub fn page_setup(&mut self, name: &str, setup: &PageSetup) -> Res<()> {
        let layout = self.layouts_get(name)?;
        if !is_paperspace(self, &layout)? {
            return Err(PyErr::AttributeError);
        }
        if !(0..=3).contains(&(setup.rotation.trunc() as i64)) {
            return Err(PyErr::DxfValueError);
        }
        let (standard_scale, scale_num, scale_denom) = match setup.scale {
            PageScale::Ratio(num, denom) => (DEFAULT_STANDARD_SCALE, num, denom),
            PageScale::Standard(index) => {
                let (num, denom) = usize::try_from(index).ok().filter(|i| (1..=32).contains(i)).map_or((1.0, 1.0), |i| STD_SCALES[i - 1]);
                (index, num, denom)
            }
            PageScale::Other => return Err(PyErr::Named("DXFTypeError")),
        };
        if scale_num == 0.0 {
            return Err(PyErr::DxfValueError);
        }
        if scale_denom == 0.0 {
            return Err(PyErr::DxfValueError);
        }
        let (paper_width, paper_height) = setup.size;
        let [margin_top, margin_right, margin_bottom, margin_left] = setup.margins;
        let units = setup.units.to_lowercase();
        let (units, plot_paper_units, unit_factor) = if units.starts_with("inch") {
            ("Inches", 0, MM_PER_INCH)
        } else if units == "mm" {
            ("MM", 1, 1.0)
        } else {
            return Err(PyErr::DxfValueError);
        };

        let object = layout.object;
        if !self.db().alive(object)?.entity.ns.hasattr("plot_layout_flags") {
            let default = self.db().alive(object)?.entity.ns.get_default("plot_layout_flags").map_err(ns_err)?;
            self.db().set_ns(object, "plot_layout_flags", default)?;
        }
        self.set_plot_flag(object, USE_STANDARD_SCALE, false)?;
        let paper_size = format!("{}_({:.2}_x_{:.2}_{})", setup.name, paper_width, paper_height, units);
        let db = self.db();
        db.set_ns(object, "page_setup_name", json!(""))?;
        db.set_ns(object, "plot_configuration_file", json!(setup.device))?;
        db.set_ns(object, "paper_size", json!(paper_size))?;
        db.set_ns(object, "left_margin", json!(margin_left * unit_factor))?;
        db.set_ns(object, "bottom_margin", json!(margin_bottom * unit_factor))?;
        db.set_ns(object, "right_margin", json!(margin_right * unit_factor))?;
        db.set_ns(object, "top_margin", json!(margin_top * unit_factor))?;
        db.set_ns(object, "paper_width", json!(paper_width * unit_factor))?;
        db.set_ns(object, "paper_height", json!(paper_height * unit_factor))?;
        db.set_ns(object, "scale_numerator", json!(scale_num))?;
        db.set_ns(object, "scale_denominator", json!(scale_denom))?;
        db.set_ns(object, "plot_paper_units", json!(plot_paper_units))?;
        db.set_ns(object, "plot_rotation", setup.rotation_value.clone())?;
        db.set_ns(object, "plot_origin_x_offset", json!(setup.offset.0 * unit_factor))?;
        db.set_ns(object, "plot_origin_y_offset", json!(setup.offset.1 * unit_factor))?;
        db.set_ns(object, "standard_scale_type", json!(standard_scale))?;
        db.set_ns(object, "unit_factor", json!(1.0 / unit_factor))?;

        let name = layout.name.clone();
        self.reset_paper_limits(&name)?;
        self.reset_extents(&name, None)?;
        self.reset_viewports(&name)
    }

    /// `ARROWS.create_block(blocks, name)`: returns the block name.
    pub fn arrow_create_block(&mut self, name: &str) -> Res<String> {
        let block_name = arrows::block_name(name);
        let key = PyVal::Str(block_name.clone());
        if self.blocks.contains(&self.tables, &key)? {
            return Ok(block_name);
        }
        let origin = PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]);
        let record = self.blocks.new_block(&mut self.tables, &key, &origin, Vec::new())?;
        if !arrows::contains(name) {
            return Err(PyErr::KeyError);
        }
        let r12 = self.version.as_str() <= DXF12;
        let attribs: Attribs = vec![("color".into(), PyVal::Int(0)), ("linetype".into(), PyVal::Str("BYBLOCK".into()))];
        for entity in arrows::virtual_entities(name, (0.0, 0.0), 1.0, 0.0) {
            self.render_arrow_entity(record, r12, &attribs, &entity)?;
        }
        Ok(block_name)
    }

    /// `ARROWS.arrow_handle(blocks, name)`: BLOCK_RECORD handle.
    pub fn arrow_handle(&mut self, name: &str) -> Res<String> {
        let block_name = self.arrow_create_block(&arrows::arrow_name(name))?;
        let record = self.tables.get(BLOCK_RECORD, &PyVal::Str(block_name))?[0];
        self.db().handle_of(record)?.ok_or(PyErr::Unsupported)
    }

    fn render_arrow_entity(&mut self, record: Id, r12: bool, base: &Attribs, entity: &ArrowEntity) -> Res<()> {
        let version = self.version.clone();
        let attribs = base.clone();
        let mut args = Args::default();
        let op = match entity {
            ArrowEntity::Line { start, end } => {
                args.positional = vec![point(start.0, start.1), point(end.0, end.1)];
                "add_line"
            }
            ArrowEntity::Solid { vtx } => {
                args.positional = vec![PyVal::List(vtx.iter().map(|p| point(p.0, p.1)).collect())];
                "add_solid"
            }
            ArrowEntity::Circle { center, radius } => {
                args.positional = vec![point(center.0, center.1), PyVal::Float(*radius)];
                "add_circle"
            }
            ArrowEntity::Arc { center, radius, start_angle, end_angle } => {
                args.positional = vec![point(center.0, center.1), PyVal::Float(*radius), PyVal::Float(*start_angle), PyVal::Float(*end_angle)];
                "add_arc"
            }
            ArrowEntity::LwPolyline { points, closed, const_width } => {
                return self.render_arrow_polyline(record, r12, base, points, *closed, *const_width);
            }
        };
        factories::add(self.db(), &version, record, op, &args, &attribs)?;
        Ok(())
    }

    fn render_arrow_polyline(&mut self, record: Id, r12: bool, base: &Attribs, points: &[(f64, f64, f64)], closed: bool, const_width: Option<f64>) -> Res<()> {
        let version = self.version.clone();
        let mut attribs = base.clone();
        if !r12 {
            if let Some(width) = const_width {
                attribs.push(("const_width".into(), PyVal::Float(width)));
            }
            let poly = factories::new_entity(self.db(), record, "LWPOLYLINE", &attribs)?;
            let flags = i64::from(closed);
            let db = self.db();
            db.records[poly].extra.lw = points.iter().map(|p| [p.0, p.1, 0.0, 0.0, p.2]).collect();
            return db.set_ns(poly, "flags", json!(flags));
        }
        if let Some(width) = const_width {
            attribs.push(("default_start_width".into(), PyVal::Float(width)));
            attribs.push(("default_end_width".into(), PyVal::Float(width)));
        }
        let mut args = Args::default();
        args.positional = vec![PyVal::List(points.iter().map(|p| point(p.0, p.1)).collect())];
        args.close = Some(PyVal::Bool(closed));
        let poly = factories::add(self.db(), &version, record, "add_polyline2d", &args, &attribs)?;
        let vertices = self.db().records[poly].extra.subs.clone();
        for (vertex, p) in vertices.into_iter().zip(points) {
            if p.2 != 0.0 {
                self.db().set_ns(vertex, "bulge", json!(p.2))?;
            }
        }
        Ok(())
    }
}
