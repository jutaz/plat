//! Port of `addons/drawing/recorder.py`: `Recorder`, `Player`, record cropping.
//!
//! Records are shared by reference like in the oracle (`Recorder.player()`
//! shares the record list, `Player.copy()` deep-copies it); cropping mutates
//! records in place and replaces the player's list.

use crate::backend::{BackendInterface, BackendProps, ImageData};
use dxf_math::bbox::BBox;
use dxf_shapes::clipping_portal::{bbox_of, matrix44, pts, ClippingShape};
use dxf_shapes::npshapes::{Path2d, Points2d, ShapeError, P2};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub type PathRef = Rc<RefCell<Path2d>>;
pub type Paths = Rc<Vec<PathRef>>;

#[derive(Clone)]
pub enum Kind {
    Points(Points2d),
    SolidLines(Points2d),
    Path(Path2d),
    FilledPaths(Paths),
    Image { boundary: Points2d, image: ImageData },
}

#[derive(Clone)]
pub struct Record {
    pub kind: Kind,
    pub property_hash: String,
    pub handle: String,
}

pub type RecordRef = Rc<RefCell<Record>>;
pub type Records = Rc<RefCell<Vec<RecordRef>>>;

fn box_of_extents(r: Result<(P2, P2), ShapeError>) -> BBox {
    match r {
        Ok((lo, hi)) => bbox_of(&[lo, hi]),
        Err(_) => BBox::empty(2),
    }
}

fn mat_mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let a = dxf_math::Matrix44::from_slice(a).unwrap();
    let b = dxf_math::Matrix44::from_slice(b).unwrap();
    (a * b).as_array()
}

impl Record {
    pub fn bbox(&self) -> Result<BBox, ShapeError> {
        match &self.kind {
            Kind::Points(p) | Kind::SolidLines(p) => Ok(box_of_extents(p.extents())),
            Kind::Path(p) => Ok(box_of_extents(p.extents())),
            Kind::Image { boundary, .. } => Ok(box_of_extents(boundary.extents())),
            Kind::FilledPaths(paths) => {
                let mut bbox = BBox::empty(2);
                for p in paths.iter() {
                    let p = p.borrow();
                    if p.len() > 0 {
                        if let Ok((lo, hi)) = p.extents() {
                            bbox.extend(&[[lo.0, lo.1, 0.0], [hi.0, hi.1, 0.0]])
                                .map_err(ShapeError::from)?;
                        }
                    }
                }
                Ok(bbox)
            }
        }
    }

    pub fn transform_inplace(&mut self, m: &[f64]) -> Result<(), ShapeError> {
        match &mut self.kind {
            Kind::Points(p) | Kind::SolidLines(p) => p.transform_inplace(m),
            Kind::Path(p) => p.transform_inplace(m),
            Kind::FilledPaths(paths) => {
                for p in paths.iter() {
                    p.borrow_mut().transform_inplace(m)?;
                }
                Ok(())
            }
            Kind::Image { boundary, image } => {
                boundary.transform_inplace(m)?;
                let new = mat_mul(&image.transform.as_array(), &matrix44(m)?.as_array());
                image.transform = matrix44(&new)?;
                Ok(())
            }
        }
    }

    fn deep_copy(&self) -> Record {
        let kind = match &self.kind {
            Kind::FilledPaths(paths) => Kind::FilledPaths(Rc::new(
                paths.iter().map(|p| Rc::new(RefCell::new(p.borrow().clone()))).collect(),
            )),
            Kind::Image { boundary, image } => {
                let mut image = image.clone();
                let pb = image.pixel_boundary_path.borrow().clone();
                image.pixel_boundary_path = Rc::new(RefCell::new(pb));
                Kind::Image { boundary: boundary.clone(), image }
            }
            other => other.clone(),
        };
        Record { kind, property_hash: self.property_hash.clone(), handle: self.handle.clone() }
    }
}

fn prop_key(p: &BackendProps) -> String {
    format!("{}|{:016x}|{}|{}", p.color, p.lineweight.to_bits(), p.layer, p.pen)
}

pub struct Recorder {
    pub config: Value,
    pub background: String,
    pub records: Records,
    pub properties: Rc<RefCell<HashMap<String, BackendProps>>>,
}

impl Default for Recorder {
    fn default() -> Self {
        Recorder {
            config: Value::Null,
            background: "#000000".into(),
            records: Rc::new(RefCell::new(vec![])),
            properties: Rc::new(RefCell::new(HashMap::new())),
        }
    }
}

impl Recorder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn player(&self) -> Player {
        Player {
            config: self.config.clone(),
            background: self.background.clone(),
            records: Rc::clone(&self.records),
            properties: Rc::clone(&self.properties),
            bbox: BBox::empty(2),
            has_shared_recordings: true,
        }
    }

    fn store(&mut self, kind: Kind, p: &BackendProps) {
        let key = prop_key(p);
        self.records.borrow_mut().push(Rc::new(RefCell::new(Record {
            kind,
            property_hash: key.clone(),
            handle: p.handle.clone(),
        })));
        self.properties.borrow_mut().insert(key, p.clone());
    }
}

impl BackendInterface for Recorder {
    fn configure(&mut self, config: &Value) {
        self.config = config.clone();
    }

    fn set_background(&mut self, color: &str) {
        self.background = color.to_string();
    }

    fn draw_point(&mut self, pos: P2, p: &BackendProps) {
        self.store(Kind::Points(Points2d { v: vec![pos] }), p);
    }

    fn draw_line(&mut self, start: P2, end: P2, p: &BackendProps) {
        self.store(Kind::Points(Points2d { v: vec![start, end] }), p);
    }

    fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &BackendProps) {
        let flat: Vec<P2> = lines.iter().flat_map(|(s, e)| [*s, *e]).collect();
        self.store(Kind::SolidLines(Points2d { v: flat }), p);
    }

    fn draw_path(&mut self, path: &Path2d, p: &BackendProps) {
        self.store(Kind::Path(path.clone()), p);
    }

    fn draw_filled_polygon(&mut self, points: &Points2d, p: &BackendProps) {
        self.store(Kind::Points(points.clone()), p);
    }

    fn draw_filled_paths(&mut self, paths: &[Path2d], p: &BackendProps) {
        if paths.is_empty() {
            return;
        }
        let paths: Vec<PathRef> = paths.iter().map(|x| Rc::new(RefCell::new(x.clone()))).collect();
        self.store(Kind::FilledPaths(Rc::new(paths)), p);
    }

    fn draw_image(&mut self, image: &ImageData, p: &BackendProps) {
        let mut boundary = image.pixel_boundary_path.borrow().clone();
        let _ = boundary.transform_inplace(&image.transform.as_array());
        let mut image = image.clone();
        let pb = image.pixel_boundary_path.borrow().clone();
        image.pixel_boundary_path = Rc::new(RefCell::new(pb));
        self.store(Kind::Image { boundary, image }, p);
    }

    fn finalize(&mut self) {}
}

pub struct Override {
    pub properties: BackendProps,
    pub is_visible: bool,
}

pub struct Player {
    pub config: Value,
    pub background: String,
    pub records: Records,
    pub properties: Rc<RefCell<HashMap<String, BackendProps>>>,
    pub bbox: BBox,
    pub has_shared_recordings: bool,
}

impl Player {
    /// `Player.copy()`: non-shared recordings.
    pub fn copy(&self) -> Player {
        let records: Vec<RecordRef> =
            self.records.borrow().iter().map(|r| Rc::new(RefCell::new(r.borrow().deep_copy()))).collect();
        Player {
            config: self.config.clone(),
            background: self.background.clone(),
            records: Rc::new(RefCell::new(records)),
            properties: Rc::clone(&self.properties),
            bbox: BBox::empty(2),
            has_shared_recordings: false,
        }
    }

    pub fn recordings(&self) -> Vec<(RecordRef, BackendProps)> {
        let props = self.properties.borrow();
        self.records
            .borrow()
            .iter()
            .map(|r| {
                let rec = r.borrow();
                let mut p = props[&rec.property_hash].clone();
                p.handle = rec.handle.clone();
                (Rc::clone(r), p)
            })
            .collect()
    }

    pub fn replay(&self, backend: &mut dyn BackendInterface, over: Option<&dyn Fn(&BackendProps) -> Override>) {
        backend.configure(&self.config);
        backend.set_background(&self.background);
        for (record, mut properties) in self.recordings() {
            if let Some(f) = over {
                let state = f(&properties);
                if !state.is_visible {
                    continue;
                }
                properties = state.properties;
            }
            match &record.borrow().kind {
                Kind::Points(p) => {
                    let count = p.len();
                    if count == 0 {
                        continue;
                    }
                    if count > 2 {
                        backend.draw_filled_polygon(p, &properties);
                        continue;
                    }
                    if count == 1 {
                        backend.draw_point(p.v[0], &properties);
                    } else {
                        backend.draw_line(p.v[0], p.v[1], &properties);
                    }
                }
                Kind::SolidLines(p) => {
                    let lines: Vec<(P2, P2)> = p.v.chunks_exact(2).map(|c| (c[0], c[1])).collect();
                    backend.draw_solid_lines(&lines, &properties);
                }
                Kind::Path(p) => backend.draw_path(p, &properties),
                Kind::FilledPaths(paths) => {
                    let v: Vec<Path2d> = paths.iter().map(|p| p.borrow().clone()).collect();
                    backend.draw_filled_paths(&v, &properties);
                }
                Kind::Image { image, .. } => backend.draw_image(image, &properties),
            }
        }
        backend.finalize();
    }

    pub fn transform(&mut self, m: &[f64]) -> Result<(), ShapeError> {
        for r in self.records.borrow().iter() {
            r.borrow_mut().transform_inplace(m)?;
        }
        if self.bbox.has_data() {
            let mm = matrix44(m)?.as_array();
            let v: Vec<[f64; 3]> = self
                .bbox
                .rect_vertices()
                .map_err(|_| ShapeError::Value)?
                .iter()
                .map(|p| [p[0] * mm[0] + p[1] * mm[4] + mm[12], p[0] * mm[1] + p[1] * mm[5] + mm[13], 0.0])
                .collect();
            self.bbox = BBox::new(2, &v);
        }
        Ok(())
    }

    pub fn bbox(&mut self) -> Result<BBox, ShapeError> {
        if !self.bbox.has_data() {
            self.update_bbox()?;
        }
        Ok(self.bbox)
    }

    pub fn update_bbox(&mut self) -> Result<(), ShapeError> {
        let mut bbox = BBox::empty(2);
        for r in self.records.borrow().iter() {
            let b = r.borrow().bbox()?;
            if b.has_data() {
                bbox.extend(&[b.min, b.max]).map_err(ShapeError::from)?;
            }
        }
        self.bbox = bbox;
        Ok(())
    }

    pub fn crop_rect(&mut self, p1: P2, p2: P2, distance: f64) -> Result<(), ShapeError> {
        let crop = bbox_of(&[p1, p2]);
        let cropped = crop_records_rect(&self.records.borrow(), &crop, distance)?;
        self.records = Rc::new(RefCell::new(cropped));
        self.bbox = BBox::empty(2);
        Ok(())
    }
}

fn new_record(kind: Kind, like: &Record) -> RecordRef {
    Rc::new(RefCell::new(Record { kind, property_hash: like.property_hash.clone(), handle: like.handle.clone() }))
}

pub fn crop_records_rect(records: &[RecordRef], crop: &BBox, distance: f64) -> Result<Vec<RecordRef>, ShapeError> {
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
                        let pb = bbox_of(&[lo, hi]);
                        if !crop.has_intersection(&pb) {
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
                Kind::Points(points) => {
                    let count = points.len();
                    if count == 1 {
                        keep = true;
                    } else if count == 2 {
                        for (a, b) in clipper.clip_line(points.v[0], points.v[1])? {
                            out.push(new_record(Kind::Points(Points2d { v: vec![a, b] }), &like));
                        }
                    } else {
                        for polygon in clipper.clip_polygon(&pts(points.v.clone())?)? {
                            let v = polygon.borrow().clone();
                            if v.is_empty() {
                                continue;
                            }
                            out.push(new_record(Kind::Points(v), &like));
                        }
                    }
                }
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
                Kind::Image { .. } => {}
            }
        }
        if keep {
            out.push(Rc::clone(record));
        }
    }
    Ok(out)
}
