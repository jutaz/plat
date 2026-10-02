//! Port of `addons/binpacking.py` (DXF exporter lives in `docexport.rs`; no `__str__`).
//!
//! Items and bins are shared mutable objects in the oracle (a packed item is
//! visited again for every further bin and mutated there), so they are
//! `Rc<RefCell<..>>` here to reproduce that behavior exactly.

use crate::pyerr::{py_sum, PyErr, PyResult};
use crate::pyrand::Rand;
use dxf_math::bbox::BBox;
use dxf_math::Matrix44;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

pub const UNLIMITED_WEIGHT: f64 = 1e99;
const PI_2: f64 = std::f64::consts::PI / 2.0;
pub const START_POSITION: [f64; 3] = [0.0, 0.0, 0.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rot {
    Whd,
    Hwd,
    Hdw,
    Dhw,
    Dwh,
    Wdh,
}

pub const ALL_ROTATIONS: [Rot; 6] = [Rot::Whd, Rot::Hwd, Rot::Hdw, Rot::Dhw, Rot::Dwh, Rot::Wdh];
const FLAT_ROTATIONS: [Rot; 2] = [Rot::Whd, Rot::Hwd];

impl Rot {
    pub fn name(self) -> &'static str {
        match self {
            Rot::Whd => "WHD",
            Rot::Hwd => "HWD",
            Rot::Hdw => "HDW",
            Rot::Dhw => "DHW",
            Rot::Dwh => "DWH",
            Rot::Wdh => "WDH",
        }
    }

    pub fn from_name(s: &str) -> Rot {
        *ALL_ROTATIONS.iter().find(|r| r.name() == s).expect("rotation")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    SmallerFirst,
    BiggerFirst,
    Shuffle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    Width,
    Height,
    Depth,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub payload: Value,
    pub width: f64,
    pub height: f64,
    pub depth: f64,
    pub weight: f64,
    pub rotation: Rot,
    pub position: [f64; 3],
    pub flat: bool,
}

pub type ItemRef = Rc<RefCell<Item>>;
pub type BinRef = Rc<RefCell<Bin>>;

impl Item {
    pub fn new(payload: Value, width: f64, height: f64, depth: f64, weight: f64) -> Item {
        Item { payload, width, height, depth, weight, rotation: Rot::Whd, position: START_POSITION, flat: false }
    }

    pub fn new_flat(payload: Value, width: f64, height: f64, weight: f64) -> Item {
        Item { flat: true, ..Item::new(payload, width, height, 1.0, weight) }
    }

    pub fn volume(&self) -> f64 {
        self.width * self.height * self.depth
    }

    pub fn dimension(&self) -> [f64; 3] {
        let (w, h, d) = (self.width, self.height, self.depth);
        match self.rotation {
            Rot::Whd => [w, h, d],
            Rot::Hwd => [h, w, d],
            Rot::Hdw => [h, d, w],
            Rot::Dhw => [d, h, w],
            Rot::Dwh => [d, w, h],
            Rot::Wdh => [w, d, h],
        }
    }

    pub fn bbox(&self) -> BBox {
        let p = self.position;
        let d = self.dimension();
        if self.flat {
            BBox::new(2, &[[p[0], p[1], 0.0], [p[0] + d[0], p[1] + d[1], 0.0]])
        } else {
            BBox::new(3, &[p, [p[0] + d[0], p[1] + d[1], p[2] + d[2]]])
        }
    }

    pub fn transformation(&self) -> Matrix44 {
        let [x, y, z] = self.position;
        match self.rotation {
            Rot::Whd => Matrix44::translate(x, y, z),
            Rot::Hwd => Matrix44::z_rotate(PI_2).mul(Matrix44::translate(x + self.height, y, z)),
            Rot::Hdw => xyz_rotate(PI_2, 0.0, PI_2).mul(Matrix44::translate(x + self.height, y + self.depth, z)),
            Rot::Dhw => y_rotate(-PI_2).mul(Matrix44::translate(x + self.depth, y, z)),
            Rot::Dwh => xyz_rotate(0.0, PI_2, PI_2).mul(Matrix44::translate(x, y, z)),
            Rot::Wdh => x_rotate(PI_2).mul(Matrix44::translate(x, y + self.depth, z)),
        }
    }
}

fn mat(entries: &[(usize, f64)]) -> Matrix44 {
    let mut m = Matrix44::identity().as_array();
    for (i, v) in entries {
        m[*i] = *v;
    }
    Matrix44::from_slice(&m).expect("16 values")
}

fn x_rotate(a: f64) -> Matrix44 {
    let (s, c) = a.sin_cos();
    mat(&[(5, c), (6, s), (9, -s), (10, c)])
}

fn y_rotate(a: f64) -> Matrix44 {
    let (s, c) = a.sin_cos();
    mat(&[(0, c), (2, -s), (8, s), (10, c)])
}

fn xyz_rotate(ax: f64, ay: f64, az: f64) -> Matrix44 {
    let (sx, cx) = ax.sin_cos();
    let (sy, cy) = ay.sin_cos();
    let (sz, cz) = az.sin_cos();
    let sxsy = sx * sy;
    let cxsy = cx * sy;
    mat(&[
        (0, cy * cz),
        (1, sxsy * cz + cx * sz),
        (2, -cxsy * cz + sx * sz),
        (4, -cy * sz),
        (5, -sxsy * sz + cx * cz),
        (6, cxsy * sz + sx * cz),
        (8, sy),
        (9, -sx * cy),
        (10, cx * cy),
    ])
}

#[derive(Debug, Clone)]
pub struct Bin {
    pub name: Value,
    pub width: f64,
    pub height: f64,
    pub depth: f64,
    pub max_weight: f64,
    pub items: Vec<ItemRef>,
    pub envelope: bool,
}

impl Bin {
    pub fn new(name: Value, width: f64, height: f64, depth: f64, max_weight: f64, envelope: bool) -> PyResult<Bin> {
        if width <= 0.0 || height <= 0.0 || depth <= 0.0 {
            return Err(PyErr::Value);
        }
        Ok(Bin { name, width, height, depth, max_weight, items: Vec::new(), envelope })
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn capacity(&self) -> f64 {
        self.width * self.height * self.depth
    }

    pub fn total_weight(&self) -> f64 {
        py_sum(self.items.iter().map(|i| i.borrow().weight))
    }

    pub fn total_volume(&self) -> f64 {
        py_sum(self.items.iter().map(|i| i.borrow().volume()))
    }

    pub fn fill_ratio(&self) -> f64 {
        let c = self.capacity();
        if c == 0.0 {
            return 0.0;
        }
        self.total_volume() / c
    }

    fn rotations(&self) -> &'static [Rot] {
        if self.envelope {
            &FLAT_ROTATIONS
        } else {
            &ALL_ROTATIONS
        }
    }

    pub fn copy(&self) -> Bin {
        self.clone()
    }
}

pub fn put_item(bin: &BinRef, item: &ItemRef, pivot: [f64; 3]) -> bool {
    let valid = item.borrow().position;
    item.borrow_mut().position = pivot;
    let [x, y, z] = pivot;
    let rotations = bin.borrow().rotations();
    for rt in rotations {
        item.borrow_mut().rotation = *rt;
        let [w, h, d] = item.borrow().dimension();
        let fits = {
            let b = bin.borrow();
            !(b.width < x + w || b.height < y + h || b.depth < z + d)
        };
        if !fits {
            continue;
        }
        let bb = item.borrow().bbox();
        let ok = {
            let b = bin.borrow();
            let hit = b.items.iter().any(|i| bb.has_intersection(&i.borrow().bbox()));
            !hit && b.total_weight() + item.borrow().weight <= b.max_weight
        };
        if ok {
            bin.borrow_mut().items.push(item.clone());
            return true;
        }
    }
    item.borrow_mut().position = valid;
    false
}

#[derive(Debug, Clone)]
pub struct Packer {
    pub flat: bool,
    pub bins: Vec<BinRef>,
    pub items: Vec<ItemRef>,
    pub init_state: bool,
}

fn cmp(a: f64, b: f64) -> std::cmp::Ordering {
    a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
}

impl Packer {
    pub fn new(flat: bool) -> Packer {
        Packer { flat, bins: Vec::new(), items: Vec::new(), init_state: true }
    }

    pub fn is_packed(&self) -> bool {
        !self.init_state
    }

    pub fn copy(&self) -> PyResult<Packer> {
        if self.is_packed() {
            return Err(PyErr::Type);
        }
        if !self.bins.iter().all(|b| b.borrow().is_empty()) {
            return Err(PyErr::Type);
        }
        Ok(Packer {
            flat: self.flat,
            bins: self.bins.iter().map(|b| Rc::new(RefCell::new(b.borrow().copy()))).collect(),
            items: self.items.iter().map(|i| Rc::new(RefCell::new(i.borrow().clone()))).collect(),
            init_state: true,
        })
    }

    pub fn append_bin(&mut self, bin: BinRef) -> PyResult<()> {
        if self.is_packed() || !bin.borrow().is_empty() {
            return Err(PyErr::Type);
        }
        self.bins.push(bin);
        Ok(())
    }

    pub fn append_item(&mut self, item: ItemRef) -> PyResult<()> {
        if self.is_packed() {
            return Err(PyErr::Type);
        }
        self.items.push(item);
        Ok(())
    }

    pub fn capacity(&self) -> f64 {
        py_sum(self.bins.iter().map(|b| b.borrow().capacity()))
    }

    pub fn total_weight(&self) -> f64 {
        py_sum(self.bins.iter().map(|b| b.borrow().total_weight()))
    }

    pub fn total_volume(&self) -> f64 {
        py_sum(self.bins.iter().map(|b| b.borrow().total_volume()))
    }

    pub fn unfitted_volume(&self) -> f64 {
        py_sum(self.items.iter().map(|i| i.borrow().volume()))
    }

    pub fn fill_ratio(&self) -> f64 {
        let c = self.capacity();
        if c == 0.0 {
            return 0.0;
        }
        self.total_volume() / c
    }

    pub fn pack(&mut self, pick: Pick, rng: &mut Rand) -> PyResult<()> {
        match pick {
            Pick::SmallerFirst => {
                self.bins.sort_by(|a, b| cmp(a.borrow().capacity(), b.borrow().capacity()));
                self.items.sort_by(|a, b| cmp(a.borrow().volume(), b.borrow().volume()));
            }
            Pick::BiggerFirst => {
                self.bins.sort_by(|a, b| cmp(b.borrow().capacity(), a.borrow().capacity()));
                self.items.sort_by(|a, b| cmp(b.borrow().volume(), a.borrow().volume()));
            }
            Pick::Shuffle => {
                rng.shuffle(&mut self.bins);
                rng.shuffle(&mut self.items);
            }
        }
        let items = self.items.clone();
        self.init_state = false;
        for bin in self.bins.clone() {
            for item in &items {
                if self.pack_to_bin(&bin, item) {
                    // list.remove(): first identical element, ValueError if absent
                    let pos = self.items.iter().position(|i| Rc::ptr_eq(i, item)).ok_or(PyErr::Value)?;
                    self.items.remove(pos);
                }
            }
        }
        Ok(())
    }

    fn axes(&self) -> &'static [Axis] {
        if self.flat {
            &[Axis::Width, Axis::Height]
        } else {
            &[Axis::Width, Axis::Height, Axis::Depth]
        }
    }

    fn pack_to_bin(&self, bin: &BinRef, item: &ItemRef) -> bool {
        if bin.borrow().items.is_empty() {
            return put_item(bin, item, START_POSITION);
        }
        for axis in self.axes() {
            let placed: Vec<ItemRef> = bin.borrow().items.clone();
            for p in placed {
                let (w, h, d, x, y, z) = {
                    let p = p.borrow();
                    let [w, h, d] = p.dimension();
                    let [x, y, z] = p.position;
                    (w, h, d, x, y, z)
                };
                let pivot = match axis {
                    Axis::Width => [x + w, y, z],
                    Axis::Height => [x, y + h, z],
                    Axis::Depth => [x, y, z + d],
                };
                if put_item(bin, item, pivot) {
                    return true;
                }
            }
        }
        false
    }
}

pub fn shuffle_pack(packer: &Packer, attempts: i64, rng: &mut Rand) -> PyResult<Option<Packer>> {
    if attempts < 1 {
        return Err(PyErr::Value);
    }
    let mut best_ratio = 0.0;
    let mut best: Option<Packer> = None;
    for _ in 0..attempts {
        let mut p = packer.copy()?;
        p.pack(Pick::Shuffle, rng)?;
        let r = p.fill_ratio();
        if r > best_ratio {
            best_ratio = r;
            best = Some(p);
        }
    }
    Ok(best)
}

pub fn pack_item_subset(packer: &mut Packer, picker: &[bool], strategy: Pick, rng: &mut Rand) -> PyResult<()> {
    if packer.is_packed() {
        return Err(PyErr::Assertion);
    }
    let mut chosen = Vec::new();
    let mut rejects = Vec::new();
    let mut count = 0;
    for (item, pick) in packer.items.iter().zip(picker.iter()) {
        count += 1;
        if *pick {
            chosen.push(item.clone());
        } else {
            rejects.push(item.clone());
        }
    }
    if count < packer.items.len() {
        rejects.extend(packer.items[count..].iter().cloned());
    }
    packer.items = chosen;
    packer.pack(strategy, rng)?;
    packer.items.extend(rejects);
    Ok(())
}
