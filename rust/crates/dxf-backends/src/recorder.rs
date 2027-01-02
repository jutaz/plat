//! Port of the `Recorder` / `Player` pair of `addons/drawing/recorder.py` as used by
//! `SVGBackend` and `PlotterBackend`: records are shared by reference like in the
//! oracle (`Recorder.player()` shares the list, so `transform` mutates the originals;
//! cropping replaces only the player's list).
use dxf_addons::layout::{Layout, LayoutError, Page, Settings as LayoutSettings};
use dxf_math::bbox::BBox;
use dxf_shapes::clipping_portal::{bbox_of, pts, ClippingShape};
use dxf_shapes::npshapes::{Path2d, Points2d, ShapeError, P2};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::pynum::PyErr;

type PathRef = Rc<RefCell<Path2d>>;

#[derive(Clone)]
pub enum Kind {
    Points(Points2d),
    SolidLines(Points2d),
    Path(Path2d),
    FilledPaths(Rc<Vec<PathRef>>),
    Image(Points2d),
}

#[derive(Clone)]
pub struct Record {
    pub kind: Kind,
    pub key: String,
}

pub type RecordRef = Rc<RefCell<Record>>;

/// `BackendProperties[:4]`: the fields that take part in the hash.
#[derive(Debug, Clone)]
pub struct RecProps {
    pub color: String,
    pub lineweight: f64,
    pub layer: String,
    pub pen: i64,
}

/// Receiver of a replay (`BackendInterface` subset used by the render backends).
pub trait Sink {
    fn set_background(&mut self, color: &str);
    fn draw_point(&mut self, pos: P2, p: &RecProps) -> Result<(), PyErr>;
    fn draw_line(&mut self, a: P2, b: P2, p: &RecProps) -> Result<(), PyErr>;
    fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &RecProps) -> Result<(), PyErr>;
    fn draw_path(&mut self, path: &Path2d, p: &RecProps) -> Result<(), PyErr>;
    fn draw_filled_paths(&mut self, paths: &[Path2d], p: &RecProps) -> Result<(), PyErr>;
    fn draw_filled_polygon(&mut self, points: &[P2], p: &RecProps) -> Result<(), PyErr>;
    fn draw_image(&mut self, p: &RecProps);
}

fn shape(e: ShapeError) -> PyErr {
    e.name()
}

fn layout_err(e: LayoutError) -> PyErr {
    e.name()
}

fn box_of_extents(r: Result<(P2, P2), ShapeError>) -> BBox {
    match r {
        Ok((lo, hi)) => bbox_of(&[lo, hi]),
        Err(_) => BBox::empty(2),
    }
}

impl Record {
    fn bbox(&self) -> Result<BBox, ShapeError> {
        match &self.kind {
            Kind::Points(p) | Kind::SolidLines(p) | Kind::Image(p) => Ok(box_of_extents(p.extents())),
            Kind::Path(p) => Ok(box_of_extents(p.extents())),
            Kind::FilledPaths(paths) => {
                let mut bbox = BBox::empty(2);
                for p in paths.iter() {
                    let p = p.borrow();
                    if p.len() > 0 {
                        if let Ok((lo, hi)) = p.extents() {
                            bbox.extend(&[[lo.0, lo.1, 0.0], [hi.0, hi.1, 0.0]])
                                .map_err(|_| ShapeError::Value)?;
                        }
                    }
                }
                Ok(bbox)
            }
        }
    }

    fn transform_inplace(&mut self, m: &[f64]) -> Result<(), ShapeError> {
        match &mut self.kind {
            Kind::Points(p) | Kind::SolidLines(p) | Kind::Image(p) => p.transform_inplace(m),
            Kind::Path(p) => p.transform_inplace(m),
            Kind::FilledPaths(paths) => {
                for p in paths.iter() {
                    p.borrow_mut().transform_inplace(m)?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Default)]
pub struct Recorder {
    pub records: Vec<RecordRef>,
    properties: HashMap<String, RecProps>,
}

impl Recorder {
    fn store(&mut self, kind: Kind, p: &RecProps) {
        let key = format!("{}|{:016x}|{}|{}", p.color, p.lineweight.to_bits(), p.layer, p.pen);
        self.properties.entry(key.clone()).or_insert_with(|| p.clone());
        self.records.push(Rc::new(RefCell::new(Record { kind, key })));
    }

    pub fn draw_point(&mut self, pos: P2, p: &RecProps) {
        self.store(Kind::Points(Points2d { v: vec![pos] }), p);
    }

    pub fn draw_line(&mut self, a: P2, b: P2, p: &RecProps) {
        self.store(Kind::Points(Points2d { v: vec![a, b] }), p);
    }

    pub fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &RecProps) {
        let flat: Vec<P2> = lines.iter().flat_map(|(s, e)| [*s, *e]).collect();
        self.store(Kind::SolidLines(Points2d { v: flat }), p);
    }

    pub fn draw_path(&mut self, path: &Path2d, p: &RecProps) {
        self.store(Kind::Path(path.clone()), p);
    }

    pub fn draw_filled_polygon(&mut self, points: &[P2], p: &RecProps) {
        self.store(Kind::Points(Points2d { v: points.to_vec() }), p);
    }

    pub fn draw_filled_paths(&mut self, paths: &[Path2d], p: &RecProps) {
        if paths.is_empty() {
            return;
        }
        let v: Vec<PathRef> = paths.iter().map(|x| Rc::new(RefCell::new(x.clone()))).collect();
        self.store(Kind::FilledPaths(Rc::new(v)), p);
    }

    /// `draw_image`: only the boundary (already in drawing coordinates) matters.
    pub fn draw_image(&mut self, boundary: &[P2], p: &RecProps) {
        self.store(Kind::Image(Points2d { v: boundary.to_vec() }), p);
    }

    pub fn bbox(&self) -> Result<BBox, ShapeError> {
        let mut bbox = BBox::empty(2);
        for r in &self.records {
            let b = r.borrow().bbox()?;
            if b.has_data() {
                bbox.extend(&[b.min, b.max]).map_err(|_| ShapeError::Value)?;
            }
        }
        Ok(bbox)
    }

    pub fn transform(&self, m: &[f64]) -> Result<(), PyErr> {
        for r in &self.records {
            r.borrow_mut().transform_inplace(m).map_err(shape)?;
        }
        Ok(())
    }

    fn replay(&self, records: &[RecordRef], sink: &mut dyn Sink) -> Result<(), PyErr> {
        sink.set_background("#000000");
        for r in records {
            let rec = r.borrow();
            let p = &self.properties[&rec.key];
            match &rec.kind {
                Kind::Points(pt) => match pt.len() {
                    0 => {}
                    1 => sink.draw_point(pt.v[0], p)?,
                    2 => sink.draw_line(pt.v[0], pt.v[1], p)?,
                    _ => sink.draw_filled_polygon(&pt.v, p)?,
                },
                Kind::SolidLines(pt) => {
                    let lines: Vec<(P2, P2)> = pt.v.chunks_exact(2).map(|c| (c[0], c[1])).collect();
                    sink.draw_solid_lines(&lines, p)?;
                }
                Kind::Path(path) => sink.draw_path(path, p)?,
                Kind::FilledPaths(paths) => {
                    let v: Vec<Path2d> = paths.iter().map(|x| x.borrow().clone()).collect();
                    sink.draw_filled_paths(&v, p)?;
                }
                Kind::Image(_) => sink.draw_image(p),
            }
        }
        Ok(())
    }
}

/// `Settings` plus the stroke width fields the render backends consume.
#[derive(Debug, Clone, Copy)]
pub struct OutSettings {
    pub layout: LayoutSettings,
    pub crop_at_margins: bool,
    pub max_stroke_width: f64,
    pub min_stroke_width: f64,
    pub fixed_stroke_width: f64,
}

type RenderBox = ((f64, f64), (f64, f64));

fn box_tuple(b: &BBox) -> RenderBox {
    ((b.min[0], b.min[1]), (b.max[0], b.max[1]))
}

/// Layout + transform + optional crop shared by both backends. Returns the final
/// page, or `None` for an empty page; the cropped record list is returned too.
pub struct Prepared {
    pub page: Page,
    pub settings: OutSettings,
    pub records: Vec<RecordRef>,
}

impl Recorder {
    pub fn prepare(
        &self,
        page: &Page,
        settings: &OutSettings,
        render_box: Option<RenderBox>,
        flip_y: bool,
        top_origin: bool,
        plotter: bool,
        max_sagitta: f64,
    ) -> Result<Option<Prepared>, PyErr> {
        let mut settings = *settings;
        let bbox = self.bbox().map_err(shape)?;
        let (rb, has_data) = match render_box {
            Some(b) => (b, true),
            None => (box_tuple(&bbox), bbox.has_data()),
        };
        let out_layout = Layout::new(rb, flip_y);
        let page = out_layout.get_final_page(page, &settings.layout).map_err(layout_err)?;
        if page.width == 0.0 || page.height == 0.0 {
            return Ok(None);
        }
        if plotter {
            settings.layout.output_coordinate_space =
                page.width_in_mm().max(page.height_in_mm()) * crate::plotter_backend::MM_TO_PLU;
        }
        if !has_data {
            return Err("ValueError");
        }
        let m = out_layout.get_placement_matrix(&page, &settings.layout, top_origin).map_err(layout_err)?;
        self.transform(&m.as_array())?;
        let mut records = self.records.clone();
        if settings.crop_at_margins {
            let (p1, p2) = page.get_margin_rect(top_origin);
            let scale = settings.layout.page_output_scale_factor(&page);
            let sag = if plotter { max_sagitta } else { 0.1 * scale };
            records = crop_records_rect(&records, &bbox_of(&[(p1.0 * scale, p1.1 * scale), (p2.0 * scale, p2.1 * scale)]), sag)
                .map_err(shape)?;
        }
        Ok(Some(Prepared { page, settings, records }))
    }

    pub fn replay_prepared(&self, prep: &Prepared, sink: &mut dyn Sink) -> Result<(), PyErr> {
        self.replay(&prep.records, sink)
    }
}

fn new_record(kind: Kind, like: &Record) -> RecordRef {
    Rc::new(RefCell::new(Record { kind, key: like.key.clone() }))
}

fn crop_records_rect(records: &[RecordRef], crop: &BBox, distance: f64) -> Result<Vec<RecordRef>, ShapeError> {
    if !crop.has_data() {
        return Ok(records.to_vec());
    }
    let size = crop.size();
    let mut out: Vec<RecordRef> = vec![];
    if size[0] < 1e-12 || size[1] < 1e-12 {
        return Ok(out);
    }
    let rect = crop.rect_vertices().map_err(|_| ShapeError::Value)?;
    let rect: Vec<P2> = rect.iter().map(|p| (p[0], p[1])).collect();
    let clipper = ClippingShape::rect(&rect)?;

    for record in records {
        let rb = record.borrow().bbox()?;
        if !crop.has_intersection(&rb) {
            continue;
        }
        if crop.inside(rb.min).map_err(|_| ShapeError::Value)? && crop.inside(rb.max).map_err(|_| ShapeError::Value)? {
            out.push(Rc::clone(record));
            continue;
        }
        let like = record.borrow().clone();
        let mut keep = false;
        {
            let mut rec = record.borrow_mut();
            match &mut rec.kind {
                Kind::FilledPaths(paths) => {
                    let mut to_crop: Vec<Path2d> = vec![];
                    let mut inside_paths: Vec<PathRef> = vec![];
                    for p in paths.iter() {
                        let (lo, hi) = p.borrow().extents()?;
                        if !crop.has_intersection(&bbox_of(&[lo, hi])) {
                            continue;
                        }
                        let b3 = |q: P2| [q.0, q.1, 0.0];
                        if crop.inside(b3(lo)).map_err(|_| ShapeError::Value)? && crop.inside(b3(hi)).map_err(|_| ShapeError::Value)? {
                            inside_paths.push(Rc::clone(p));
                        } else {
                            to_crop.push(p.borrow().clone());
                        }
                    }
                    let mut cropped: Vec<PathRef> = clipper
                        .clip_filled_paths(&to_crop, distance)?
                        .into_iter()
                        .map(|p| Rc::new(RefCell::new(p)))
                        .collect();
                    cropped.extend(inside_paths);
                    if !cropped.is_empty() {
                        *paths = Rc::new(cropped);
                        keep = true;
                    }
                }
                Kind::Path(path) => {
                    for p in clipper.clip_paths(std::slice::from_ref(path), distance)? {
                        out.push(new_record(Kind::Path(p), &like));
                    }
                }
                Kind::Points(points) => match points.len() {
                    1 => keep = true,
                    2 => {
                        for (a, b) in clipper.clip_line(points.v[0], points.v[1])? {
                            out.push(new_record(Kind::Points(Points2d { v: vec![a, b] }), &like));
                        }
                    }
                    _ => {
                        for polygon in clipper.clip_polygon(&pts(points.v.clone())?)? {
                            let v = polygon.borrow().clone();
                            if v.is_empty() {
                                continue;
                            }
                            out.push(new_record(Kind::Points(v), &like));
                        }
                    }
                },
                Kind::SolidLines(lines) => {
                    let mut points: Vec<P2> = vec![];
                    for c in lines.v.chunks_exact(2) {
                        for (a, b) in clipper.clip_line(c[0], c[1])? {
                            points.push(a);
                            points.push(b);
                        }
                    }
                    *lines = Points2d { v: points };
                    keep = true;
                }
                Kind::Image(_) => {}
            }
        }
        if keep {
            out.push(Rc::clone(record));
        }
    }
    Ok(out)
}
