//! Port of `ezdxf.addons.hpgl2.backend.Recorder` / `Player`. Like the oracle, the
//! player shares the recorder's record list (`transform` mutates the originals) and
//! `copy` deep-copies it.
use dxf_math::bbox::BBox;
use dxf_shapes::clipping_portal::bbox_of;
use dxf_shapes::npshapes::{Path2d, Points2d, ShapeError, P2};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::properties::{FillType, Properties, Rgb};
use crate::pynum::{py_round_n, PyErr};

#[derive(Clone)]
pub enum Data {
    Polyline(Points2d),
    Paths { filled: bool, paths: Vec<Path2d> },
}

#[derive(Clone)]
pub struct DataRecord {
    pub data: Data,
    pub hash: String,
}

pub type Records = Rc<RefCell<Vec<DataRecord>>>;
pub type PropertyMap = Rc<RefCell<HashMap<String, Properties>>>;

fn shape(e: ShapeError) -> PyErr {
    e.name()
}

pub fn properties_hash(p: &Properties) -> String {
    let c = match p.pen_color {
        Some(Rgb(r, g, b)) => format!("{r},{g},{b}"),
        None => "none".to_string(),
    };
    format!(
        "{}|{c}|{:x}|{}|{}|{:x}|{:x}|{:x}",
        p.pen_index,
        p.pen_width.to_bits(),
        p.fill_type as i64,
        p.fill_method,
        p.fill_hatch_line_angle.to_bits(),
        p.fill_hatch_line_spacing.to_bits(),
        p.fill_shading_density.to_bits()
    )
}

#[derive(Default)]
pub struct Recorder {
    records: Records,
    properties: PropertyMap,
}

impl Recorder {
    pub fn player(&self) -> Player {
        Player {
            records: Rc::clone(&self.records),
            properties: Rc::clone(&self.properties),
            bbox: BBox::empty(2),
        }
    }

    pub fn draw_polyline(&mut self, p: &Properties, points: &[P2]) {
        self.store(Data::Polyline(Points2d { v: points.to_vec() }), p);
    }

    pub fn draw_paths(&mut self, p: &Properties, paths: Vec<Path2d>, filled: bool) {
        self.store(Data::Paths { filled, paths }, p);
    }

    fn store(&mut self, data: Data, p: &Properties) {
        let hash = properties_hash(p);
        self.properties.borrow_mut().entry(hash.clone()).or_insert_with(|| p.clone());
        self.records.borrow_mut().push(DataRecord { data, hash });
    }
}

pub struct Player {
    records: Records,
    properties: PropertyMap,
    bbox: BBox,
}

fn luminance(c: Rgb) -> f64 {
    let (r, g, b) = (c.0 as f64 / 255.0, c.1 as f64 / 255.0, c.2 as f64 / 255.0);
    py_round_n((0.299 * r * r + 0.587 * g * g + 0.114 * b * b).sqrt(), 3)
}

impl Player {
    pub fn copy(&self) -> Player {
        Player {
            records: Rc::new(RefCell::new(self.records.borrow().clone())),
            properties: Rc::clone(&self.properties),
            bbox: self.bbox,
        }
    }

    pub fn recordings(&self) -> Vec<(DataRecord, Properties)> {
        let props = self.properties.borrow();
        self.records.borrow().iter().map(|r| (r.clone(), props[&r.hash].clone())).collect()
    }

    pub fn bbox(&mut self) -> Result<BBox, PyErr> {
        if !self.bbox.has_data() {
            self.update_bbox()?;
        }
        Ok(self.bbox)
    }

    pub fn update_bbox(&mut self) -> Result<(), PyErr> {
        let mut points: Vec<P2> = vec![];
        for r in self.records.borrow().iter() {
            match &r.data {
                Data::Polyline(p) => {
                    let (lo, hi) = p.extents().map_err(shape)?;
                    points.extend([lo, hi]);
                }
                Data::Paths { paths, .. } => {
                    for p in paths {
                        let (lo, hi) = p.extents().map_err(shape)?;
                        points.extend([lo, hi]);
                    }
                }
            }
        }
        self.bbox = bbox_of(&points);
        Ok(())
    }

    /// Replays on `draw_polyline`; recorded paths raise `AttributeError` upstream
    /// (`NumpyPath2d` has no `to_path2d`).
    pub fn replay(&self, mut draw_polyline: impl FnMut(&Properties, &[P2])) -> Result<(), PyErr> {
        for (rec, props) in self.recordings() {
            match &rec.data {
                Data::Polyline(p) => draw_polyline(&props, &p.v),
                Data::Paths { paths, .. } => {
                    if !paths.is_empty() {
                        return Err("AttributeError");
                    }
                }
            }
        }
        Ok(())
    }

    pub fn transform(&mut self, m: &[f64]) -> Result<(), PyErr> {
        for r in self.records.borrow_mut().iter_mut() {
            match &mut r.data {
                Data::Polyline(p) => p.transform_inplace(m).map_err(shape)?,
                Data::Paths { paths, .. } => {
                    for p in paths {
                        p.transform_inplace(m).map_err(shape)?;
                    }
                }
            }
        }
        if self.bbox.has_data() {
            let v: Vec<[f64; 3]> = self
                .bbox
                .rect_vertices()
                .map_err(|_| "ValueError")?
                .iter()
                .map(|p| [p[0] * m[0] + p[1] * m[4] + m[12], p[0] * m[1] + p[1] * m[5] + m[13], 0.0])
                .collect();
            self.bbox = BBox::new(2, &v);
        }
        Ok(())
    }

    /// Filled paths first, by descending luminance, then everything else.
    pub fn sort_filled_paths(&mut self) -> Result<(), PyErr> {
        let mut fillings: Vec<(f64, DataRecord)> = vec![];
        let mut outlines: Vec<DataRecord> = vec![];
        let props = self.properties.borrow();
        for r in self.records.borrow().iter() {
            if matches!(r.data, Data::Paths { filled: true, .. }) {
                let key = luminance(props[&r.hash].resolve_fill_color()?);
                fillings.push((key, r.clone()));
            } else {
                outlines.push(r.clone());
            }
        }
        fillings.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut records: Vec<DataRecord> = fillings.into_iter().map(|f| f.1).collect();
        records.extend(outlines);
        drop(props);
        *self.records.borrow_mut() = records;
        Ok(())
    }
}

pub fn fill_type_from(i: i64) -> FillType {
    match i {
        0 => FillType::None,
        1 => FillType::Solid,
        2 => FillType::Hatching,
        3 => FillType::CrossHatching,
        _ => FillType::Shading,
    }
}
