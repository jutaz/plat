//! ACIS entity model, loaders and exporters (mirrors `ezdxf/acis/entities.py`).
//!
//! Python object identity maps to arena ids (`Model::ents`), `NONE_REF` is
//! `Val::Ent(None)`. Python's instance-attribute order (`vars(self)`) drives
//! the exporter's breadth-first record order, so entities keep an ordered
//! variable list; class-level defaults are looked up lazily (`default_of`)
//! and are *not* instance attributes, exactly like in Python.
//!
//! Not mirrored: SAT `read_str` on ACIS < 700 handing a pointer through as a
//! string, integers beyond i64, cyclic `next_*` chains (Python never returns).

use std::collections::{HashMap, HashSet, VecDeque};

use crate::consts::*;
use crate::pyfmt;
use crate::sab::{self, Record, SEnt, SabBuilder, Token, V};
use crate::sab::{
    T_BOOL_FALSE, T_BOOL_TRUE, T_DIRECTION_VEC, T_DOUBLE, T_INT, T_LITERAL_STR, T_LOCATION_VEC,
    T_POINTER, T_STR,
};
use crate::sat::{self, Builder, Header, Ref, Res, Tok};
use dxf_math::Matrix44;

const INF: f64 = f64::INFINITY;
const FEATURE_PATTERN: i64 = 700;
const FEATURE_TOL_MODELING: i64 = 500;
const FEATURE_AT: i64 = 700;
const REL_TOL: f64 = 1e-9;
const ABS_TOL: f64 = 1e-12;
const CHAIN_LIMIT: usize = 1 << 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Unsupported,
    Transform,
    AsmHeader,
    Body,
    Wire,
    Pattern,
    Lump,
    Shell,
    Subshell,
    Face,
    Surface,
    Plane,
    Loop,
    Coedge,
    Edge,
    PCurve,
    Vertex,
    Curve,
    StraightCurve,
    Point,
}

impl Kind {
    pub fn type_name(self) -> &'static str {
        match self {
            Kind::Unsupported => "unsupported-entity",
            Kind::Transform => "transform",
            Kind::AsmHeader => "asmheader",
            Kind::Body => "body",
            Kind::Wire => "wire",
            Kind::Pattern => "pattern",
            Kind::Lump => "lump",
            Kind::Shell => "shell",
            Kind::Subshell => "subshell",
            Kind::Face => "face",
            Kind::Surface => "surface",
            Kind::Plane => "plane-surface",
            Kind::Loop => "loop",
            Kind::Coedge => "coedge",
            Kind::Edge => "edge",
            Kind::PCurve => "pcurve",
            Kind::Vertex => "vertex",
            Kind::Curve => "curve",
            Kind::StraightCurve => "straight-curve",
            Kind::Point => "point",
        }
    }

    /// `ENTITY_TYPES.get(raw_entity.name, AcisEntity)`
    pub fn from_raw_name(name: &str) -> Kind {
        match name {
            "transform" => Kind::Transform,
            "asmheader" => Kind::AsmHeader,
            "body" => Kind::Body,
            "wire" => Kind::Wire,
            "pattern" => Kind::Pattern,
            "lump" => Kind::Lump,
            "shell" => Kind::Shell,
            "subshell" => Kind::Subshell,
            "face" => Kind::Face,
            "surface" => Kind::Surface,
            "plane-surface" => Kind::Plane,
            "loop" => Kind::Loop,
            "coedge" => Kind::Coedge,
            "edge" => Kind::Edge,
            "pcurve" => Kind::PCurve,
            "vertex" => Kind::Vertex,
            "curve" => Kind::Curve,
            "straight-curve" => Kind::StraightCurve,
            "point" => Kind::Point,
            _ => Kind::Unsupported,
        }
    }

    fn supports_pattern(self) -> bool {
        !matches!(self, Kind::Unsupported | Kind::Transform | Kind::AsmHeader | Kind::Pattern)
    }

    /// Scalar attributes reported by graph dumps (bridge normalisation).
    pub fn scalar_names(self) -> &'static [&'static str] {
        match self {
            Kind::Transform => &["matrix"],
            Kind::AsmHeader => &["version"],
            Kind::Face => &["sense", "double_sided", "containment"],
            Kind::Surface => &["u_bounds", "v_bounds"],
            Kind::Plane => &["u_bounds", "v_bounds", "origin", "normal", "u_dir", "v_dir", "reverse_v"],
            Kind::Coedge => &["sense", "unknown"],
            Kind::Edge => &["start_param", "end_param", "sense", "convexity"],
            Kind::Vertex => &["ref_count"],
            Kind::Curve => &["bounds"],
            Kind::StraightCurve => &["bounds", "origin", "direction"],
            Kind::Point => &["location"],
            _ => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    /// entity slot; `None` == `NONE_REF`
    Ent(Option<usize>),
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Pair([f64; 2]),
    Vec3([f64; 3]),
    Mat([f64; 16]),
}

const ENT_NONE: Val = Val::Ent(None);

/// Class-level defaults (`type: str = ...; field = default`).
fn default_of(kind: Kind, name: &str) -> Option<Val> {
    if name == "attributes" {
        return Some(ENT_NONE);
    }
    if name == "pattern" && kind.supports_pattern() {
        return Some(ENT_NONE);
    }
    let ent = |names: &[&str]| names.contains(&name).then_some(ENT_NONE);
    let inf2 = Val::Pair([INF, INF]);
    match kind {
        Kind::Body => ent(&["lump", "wire", "transform"]),
        Kind::Lump => ent(&["next_lump", "shell", "body"]),
        Kind::Shell => ent(&["next_shell", "subshell", "face", "wire", "lump"]),
        Kind::Face => ent(&["next_face", "loop", "shell", "subshell", "surface"]).or(match name {
            "sense" | "double_sided" | "containment" => Some(Val::Bool(false)),
            _ => None,
        }),
        Kind::Surface => match name {
            "u_bounds" | "v_bounds" => Some(inf2),
            _ => None,
        },
        Kind::Plane => match name {
            "u_bounds" | "v_bounds" => Some(inf2),
            "origin" => Some(Val::Vec3([0.0, 0.0, 0.0])),
            "normal" => Some(Val::Vec3([0.0, 0.0, 1.0])),
            "u_dir" => Some(Val::Vec3([1.0, 0.0, 0.0])),
            "v_dir" => Some(Val::Vec3([0.0, 1.0, 0.0])),
            "reverse_v" => Some(Val::Bool(false)),
            _ => None,
        },
        Kind::Loop => ent(&["next_loop", "coedge", "face"]),
        Kind::Coedge => ent(&["next_coedge", "prev_coedge", "partner_coedge", "edge", "loop", "pcurve"]).or(
            match name {
                "sense" => Some(Val::Bool(true)),
                "unknown" => Some(Val::Int(0)),
                _ => None,
            },
        ),
        Kind::Edge => ent(&["start_vertex", "end_vertex", "coedge", "curve"]).or(match name {
            "start_param" | "end_param" => Some(Val::Float(0.0)),
            "sense" => Some(Val::Bool(false)),
            "convexity" => Some(Val::Str("unknown".into())),
            _ => None,
        }),
        Kind::Vertex => ent(&["edge", "point"]).or(match name {
            "ref_count" => Some(Val::Int(0)),
            _ => None,
        }),
        Kind::Curve => (name == "bounds").then_some(inf2),
        Kind::StraightCurve => match name {
            "bounds" => Some(inf2),
            "origin" => Some(Val::Vec3([0.0, 0.0, 0.0])),
            "direction" => Some(Val::Vec3([1.0, 0.0, 0.0])),
            _ => None,
        },
        Kind::Point => (name == "location").then_some(Val::Vec3([0.0, 0.0, 0.0])),
        Kind::Transform => (name == "matrix").then(|| Val::Mat(Matrix44::identity().as_array())),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct Entity {
    pub kind: Kind,
    pub id: i64,
    /// instance attributes in assignment order (`vars(self)`), without `id`
    pub vars: Vec<(String, Val)>,
}

#[derive(Default, Debug)]
pub struct Model {
    pub ents: Vec<Entity>,
}

impl Model {
    pub fn new_entity(&mut self, kind: Kind) -> usize {
        let vars = match kind {
            Kind::AsmHeader => vec![("version".to_string(), Val::Str(String::new()))],
            _ => vec![],
        };
        self.ents.push(Entity { kind, id: -1, vars });
        self.ents.len() - 1
    }

    pub fn get(&self, e: usize, name: &str) -> Res<Val> {
        let ent = &self.ents[e];
        if let Some((_, v)) = ent.vars.iter().find(|(k, _)| k == name) {
            return Ok(v.clone());
        }
        default_of(ent.kind, name).ok_or("AttributeError")
    }

    pub fn set(&mut self, e: usize, name: &str, v: Val) {
        let vars = &mut self.ents[e].vars;
        match vars.iter_mut().find(|(k, _)| k == name) {
            Some(slot) => slot.1 = v,
            None => vars.push((name.to_string(), v)),
        }
    }

    pub fn get_ref(&self, e: usize, name: &str) -> Res<Option<usize>> {
        match self.get(e, name)? {
            Val::Ent(r) => Ok(r),
            _ => Err("AttributeError"),
        }
    }

    pub fn set_ref(&mut self, e: usize, name: &str, r: Option<usize>) {
        self.set(e, name, Val::Ent(r));
    }

    fn get_bool(&self, e: usize, name: &str) -> Res<bool> {
        match self.get(e, name)? {
            Val::Bool(b) => Ok(b),
            _ => Err("TypeError"),
        }
    }

    fn get_vec3(&self, e: usize, name: &str) -> Res<[f64; 3]> {
        match self.get(e, name)? {
            Val::Vec3(v) => Ok(v),
            _ => Err("TypeError"),
        }
    }

    fn get_pair(&self, e: usize, name: &str) -> Res<[f64; 2]> {
        match self.get(e, name)? {
            Val::Pair(v) => Ok(v),
            _ => Err("TypeError"),
        }
    }

    /// `AcisEntity.entities()`: entity-valued instance attributes.
    pub fn entities_of(&self, e: usize) -> Vec<usize> {
        self.ents[e]
            .vars
            .iter()
            .filter_map(|(_, v)| match v {
                Val::Ent(Some(i)) => Some(*i),
                _ => None,
            })
            .collect()
    }

    fn need(&self, e: usize, kind: Kind) -> Res<()> {
        if self.ents[e].kind == kind {
            Ok(())
        } else {
            Err("AttributeError")
        }
    }

    fn walk(&self, start: Option<usize>, next: &str) -> Res<Vec<usize>> {
        let mut out = vec![];
        let mut cur = start;
        while let Some(c) = cur {
            if out.len() >= CHAIN_LIMIT {
                return Err("RuntimeError");
            }
            out.push(c);
            cur = self.get_ref(c, next)?;
        }
        Ok(out)
    }

    fn append_chain(&mut self, owner: usize, child: usize, slot: &str, back: &str, next: &str) -> Res<()> {
        self.set_ref(child, back, Some(owner));
        let first = self.get_ref(owner, slot)?;
        let Some(mut cur) = first else {
            self.set_ref(owner, slot, Some(child));
            return Ok(());
        };
        let mut steps = 0;
        while let Some(n) = self.get_ref(cur, next)? {
            steps += 1;
            if steps >= CHAIN_LIMIT {
                return Err("RuntimeError");
            }
            cur = n;
        }
        self.set_ref(cur, next, Some(child));
        Ok(())
    }

    pub fn append_lump(&mut self, body: usize, lump: usize) -> Res<()> {
        self.need(body, Kind::Body)?;
        self.append_chain(body, lump, "lump", "body", "next_lump")
    }

    pub fn append_shell(&mut self, lump: usize, shell: usize) -> Res<()> {
        self.need(lump, Kind::Lump)?;
        self.append_chain(lump, shell, "shell", "lump", "next_shell")
    }

    pub fn append_face(&mut self, shell: usize, face: usize) -> Res<()> {
        self.need(shell, Kind::Shell)?;
        self.append_chain(shell, face, "face", "shell", "next_face")
    }

    pub fn append_loop(&mut self, face: usize, lp: usize) -> Res<()> {
        self.need(face, Kind::Face)?;
        self.append_chain(face, lp, "loop", "face", "next_loop")
    }

    pub fn lumps(&self, body: usize) -> Res<Vec<usize>> {
        self.need(body, Kind::Body)?;
        self.walk(self.get_ref(body, "lump")?, "next_lump")
    }

    pub fn shells(&self, lump: usize) -> Res<Vec<usize>> {
        self.need(lump, Kind::Lump)?;
        self.walk(self.get_ref(lump, "shell")?, "next_shell")
    }

    pub fn faces(&self, shell: usize) -> Res<Vec<usize>> {
        self.need(shell, Kind::Shell)?;
        self.walk(self.get_ref(shell, "face")?, "next_face")
    }

    pub fn loops(&self, face: usize) -> Res<Vec<usize>> {
        self.need(face, Kind::Face)?;
        self.walk(self.get_ref(face, "loop")?, "next_loop")
    }

    pub fn coedges(&self, lp: usize) -> Res<Vec<usize>> {
        self.need(lp, Kind::Loop)?;
        let first = self.get_ref(lp, "coedge")?;
        let mut out = vec![];
        let mut cur = first;
        while let Some(c) = cur {
            if out.len() >= CHAIN_LIMIT {
                return Err("RuntimeError");
            }
            out.push(c);
            cur = self.get_ref(c, "next_coedge")?;
            if cur == first {
                break; // circular linked list: closed loop
            }
        }
        Ok(out)
    }

    pub fn set_coedges(&mut self, lp: usize, coedges: &[usize], close: bool) -> Res<()> {
        self.need(lp, Kind::Loop)?;
        if coedges.is_empty() {
            return Err("AssertionError");
        }
        self.set_ref(lp, "coedge", Some(coedges[0]));
        let mut next: Vec<Option<usize>> = coedges[1..].iter().map(|c| Some(*c)).collect();
        let mut prev: Vec<Option<usize>> = coedges[..coedges.len() - 1].iter().map(|c| Some(*c)).collect();
        if close {
            next.push(Some(coedges[0]));
            prev.insert(0, Some(coedges[coedges.len() - 1]));
        } else {
            next.push(None);
            prev.insert(0, None);
        }
        for ((&c, n), p) in coedges.iter().zip(next).zip(prev) {
            self.set_ref(c, "loop", Some(lp));
            self.set_ref(c, "prev_coedge", p);
            self.set_ref(c, "next_coedge", n);
        }
        Ok(())
    }

    pub fn add_partner_coedge(&mut self, this: usize, coedge: usize) -> Res<()> {
        self.need(this, Kind::Coedge)?;
        if self.get_ref(coedge, "partner_coedge")?.is_some() {
            return Err("AssertionError");
        }
        let partner = self.get_ref(this, "partner_coedge")?.unwrap_or(this);
        self.set_ref(this, "partner_coedge", Some(coedge));
        self.set_ref(coedge, "partner_coedge", Some(partner));
        Ok(())
    }

    pub fn partner_coedges(&self, this: usize) -> Res<Vec<usize>> {
        self.need(this, Kind::Coedge)?;
        let mut out = vec![];
        let Some(mut p) = self.get_ref(this, "partner_coedge")? else {
            return Ok(out);
        };
        loop {
            if out.len() >= CHAIN_LIMIT {
                return Err("RuntimeError");
            }
            out.push(p);
            match self.get_ref(p, "partner_coedge")? {
                None => break,
                Some(n) if n == this => break,
                Some(n) => p = n,
            }
        }
        Ok(out)
    }
}

fn v3_isclose(a: [f64; 3], b: [f64; 3]) -> bool {
    let close = |a: f64, b: f64| {
        let diff = (b - a).abs();
        diff <= (REL_TOL * b).abs() || diff <= (REL_TOL * a).abs() || diff <= ABS_TOL
    };
    close(a[0], b[0]) && close(a[1], b[1]) && close(a[2], b[2])
}

/// Python `round(x, 6)`: correctly rounded decimal, half-even on the exact value.
fn round6(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{x:.6}").parse().unwrap_or(x)
}

// ---------------------------------------------------------------------------
// loading
// ---------------------------------------------------------------------------

enum LData {
    Sat(Vec<Tok>),
    Sab(Record),
}

/// `SatDataLoader` / `SabDataLoader`
struct DataLoader {
    version: i64,
    data: LData,
    index: usize,
}

impl DataLoader {
    fn sat_tok(&self, v: &[Tok]) -> Res<Tok> {
        v.get(self.index).cloned().ok_or("IndexError")
    }

    fn sab_tok(&self, v: &Record) -> Res<Token> {
        v.get(self.index).cloned().ok_or("IndexError")
    }

    fn read_int(&mut self, skip_sat: Option<i64>) -> Res<i64> {
        match &self.data {
            LData::Sat(v) => {
                if let Some(s) = skip_sat {
                    return Ok(s);
                }
                match self.sat_tok(v)? {
                    Tok::P(_) => Err("TypeError"),
                    Tok::S(s) => {
                        let n = pyfmt::int(&s).ok_or("ParsingError")?;
                        let n = i64::try_from(n).map_err(|_| "OverflowError")?;
                        self.index += 1;
                        Ok(n)
                    }
                }
            }
            LData::Sab(v) => {
                let t = self.sab_tok(v)?;
                match (t.tag, t.value) {
                    (T_INT, V::Int(i)) => {
                        self.index += 1;
                        Ok(i)
                    }
                    _ => Err("ParsingError"),
                }
            }
        }
    }

    fn read_double(&mut self) -> Res<f64> {
        match &self.data {
            LData::Sat(v) => match self.sat_tok(v)? {
                Tok::P(_) => Err("TypeError"),
                Tok::S(s) => {
                    let f = pyfmt::float(&s).ok_or("ParsingError")?;
                    self.index += 1;
                    Ok(f)
                }
            },
            LData::Sab(v) => {
                let t = self.sab_tok(v)?;
                match (t.tag, t.value) {
                    (T_DOUBLE, V::Float(f)) => {
                        self.index += 1;
                        Ok(f)
                    }
                    _ => Err("ParsingError"),
                }
            }
        }
    }

    fn read_bool(&mut self, true_: &str, false_: &str) -> Res<bool> {
        match &self.data {
            LData::Sat(v) => match self.sat_tok(v)? {
                Tok::S(s) if s == true_ => {
                    self.index += 1;
                    Ok(true)
                }
                Tok::S(s) if s == false_ => {
                    self.index += 1;
                    Ok(false)
                }
                _ => Err("ParsingError"),
            },
            LData::Sab(v) => {
                let t = self.sab_tok(v)?;
                match t.tag {
                    T_BOOL_TRUE => {
                        self.index += 1;
                        Ok(true)
                    }
                    T_BOOL_FALSE => {
                        self.index += 1;
                        Ok(false)
                    }
                    _ => Err("ParsingError"),
                }
            }
        }
    }

    fn read_interval(&mut self) -> Res<f64> {
        if self.read_bool("F", "I")? {
            self.read_double()
        } else {
            Ok(INF)
        }
    }

    fn read_vec3(&mut self) -> Res<[f64; 3]> {
        match &self.data {
            LData::Sat(_) => {
                let x = self.read_double()?;
                let y = self.read_double()?;
                let z = self.read_double()?;
                Ok([x, y, z])
            }
            LData::Sab(v) => {
                let t = self.sab_tok(v)?;
                match (t.tag, t.value) {
                    (T_LOCATION_VEC | T_DIRECTION_VEC, V::Tuple(a) | V::Vec3(a)) => {
                        self.index += 1;
                        Ok(a)
                    }
                    _ => Err("ParsingError"),
                }
            }
        }
    }

    fn read_str(&mut self) -> Res<String> {
        match &self.data {
            LData::Sat(v) => {
                let value = self.sat_tok(v)?;
                let starts_at = match &value {
                    Tok::S(s) => s.starts_with('@'),
                    Tok::P(_) if self.version >= FEATURE_AT => return Err("AttributeError"),
                    Tok::P(_) => false,
                };
                if self.version < FEATURE_AT || starts_at {
                    self.index += 2;
                    return match v.get(self.index - 1) {
                        Some(Tok::S(s)) => Ok(s.clone()),
                        Some(Tok::P(_)) => Err("NotMirrored"),
                        None => Err("IndexError"),
                    };
                }
                Err("ParsingError")
            }
            LData::Sab(v) => {
                let t = self.sab_tok(v)?;
                match (t.tag, t.value) {
                    (T_STR | T_LITERAL_STR, V::Str(s)) => {
                        self.index += 1;
                        Ok(s)
                    }
                    _ => Err("ParsingError"),
                }
            }
        }
    }

    fn read_ptr(&mut self) -> Res<Ref> {
        match &self.data {
            LData::Sat(v) => match self.sat_tok(v)? {
                Tok::P(r) => {
                    self.index += 1;
                    Ok(r)
                }
                Tok::S(_) => Err("ParsingError"),
            },
            LData::Sab(v) => {
                let t = self.sab_tok(v)?;
                match (t.tag, t.value) {
                    (T_POINTER, V::Ptr(r)) => {
                        self.index += 1;
                        Ok(r)
                    }
                    _ => Err("ParsingError"),
                }
            }
        }
    }

    fn read_transform(&mut self) -> Res<Vec<f64>> {
        match &self.data {
            LData::Sat(_) => (0..12).map(|_| self.read_double()).collect(),
            LData::Sab(_) => {
                let s = self.read_str()?;
                s.split(' ').take(12).map(|v| pyfmt::float(v).ok_or("ValueError")).collect()
            }
        }
    }
}

struct Ctx<'a> {
    model: &'a mut Model,
    version: i64,
    names: Vec<String>,
    map: HashMap<usize, usize>,
    created: Vec<usize>,
}

impl Ctx<'_> {
    fn factory(&mut self, raw: usize) -> usize {
        if let Some(e) = self.map.get(&raw) {
            return *e;
        }
        let e = self.model.new_entity(Kind::from_raw_name(&self.names[raw]));
        self.map.insert(raw, e);
        self.created.push(e);
        e
    }

    fn is_null_ptr(&self, r: Ref) -> bool {
        match r {
            Ref::Null => true,
            Ref::Id(i) => self.names[i] == NULL_PTR_NAME,
        }
    }

    fn restore_entity(&mut self, expected: &str, dl: &mut DataLoader) -> Res<Option<usize>> {
        let raw = dl.read_ptr()?;
        if self.is_null_ptr(raw) {
            return Ok(None);
        }
        let Ref::Id(i) = raw else { return Ok(None) };
        if self.names[i].ends_with(expected) {
            Ok(Some(self.factory(i)))
        } else {
            Err("ParsingError")
        }
    }

    fn rp(&mut self, e: usize, name: &str, expected: &str, dl: &mut DataLoader) -> Res<()> {
        let r = self.restore_entity(expected, dl)?;
        self.model.set_ref(e, name, r);
        Ok(())
    }

    fn restore_interval_pair(&mut self, e: usize, name: &str, dl: &mut DataLoader) -> Res<()> {
        let a = dl.read_interval()?;
        let b = dl.read_interval()?;
        self.model.set(e, name, Val::Pair([a, b]));
        Ok(())
    }

    fn restore_vec(&mut self, e: usize, name: &str, dl: &mut DataLoader) -> Res<()> {
        let v = dl.read_vec3()?;
        self.model.set(e, name, Val::Vec3(v));
        Ok(())
    }

    fn restore_bool(&mut self, e: usize, name: &str, t: &str, f: &str, dl: &mut DataLoader) -> Res<bool> {
        let b = dl.read_bool(t, f)?;
        self.model.set(e, name, Val::Bool(b));
        Ok(b)
    }

    fn restore(&mut self, e: usize, dl: &mut DataLoader) -> Res<()> {
        let kind = self.model.ents[e].kind;
        if kind.supports_pattern() && dl.version >= FEATURE_PATTERN {
            self.rp(e, "pattern", "pattern", dl)?;
        }
        match kind {
            Kind::Unsupported | Kind::Pattern | Kind::Wire | Kind::Subshell | Kind::PCurve => {}
            Kind::Transform => {
                let mut data = dl.read_transform()?;
                for i in [3usize, 7, 11] {
                    data.insert(i.min(data.len()), 0.0);
                }
                data.push(1.0);
                let m = Matrix44::from_slice(&data).map_err(|_| "ValueError")?;
                self.model.set(e, "matrix", Val::Mat(m.as_array()));
            }
            Kind::AsmHeader => {
                let s = dl.read_str()?;
                self.model.set(e, "version", Val::Str(s));
            }
            Kind::Body => {
                self.rp(e, "lump", "lump", dl)?;
                self.rp(e, "wire", "wire", dl)?;
                self.rp(e, "transform", "transform", dl)?;
            }
            Kind::Lump => {
                self.rp(e, "next_lump", "lump", dl)?;
                self.rp(e, "shell", "shell", dl)?;
                self.rp(e, "body", "body", dl)?;
            }
            Kind::Shell => {
                // upstream passes "next_shell" as expected type: only NULL_PTR can pass
                self.rp(e, "next_shell", "next_shell", dl)?;
                self.rp(e, "subshell", "subshell", dl)?;
                self.rp(e, "face", "face", dl)?;
                self.rp(e, "wire", "wire", dl)?;
                self.rp(e, "lump", "lump", dl)?;
            }
            Kind::Face => {
                self.rp(e, "next_face", "face", dl)?;
                self.rp(e, "loop", "loop", dl)?;
                self.rp(e, "shell", "shell", dl)?;
                self.rp(e, "subshell", "subshell", dl)?;
                self.rp(e, "surface", "surface", dl)?;
                self.restore_bool(e, "sense", "reversed", "forward", dl)?;
                let double = self.restore_bool(e, "double_sided", "double", "single", dl)?;
                if double {
                    self.restore_bool(e, "containment", "in", "out", dl)?;
                }
            }
            Kind::Surface => self.restore_surface_data(e, dl)?,
            Kind::Plane => {
                self.restore_vec(e, "origin", dl)?;
                self.restore_vec(e, "normal", dl)?;
                self.restore_vec(e, "u_dir", dl)?;
                let rev = self.restore_bool(e, "reverse_v", "reverse_v", "forward_v", dl)?;
                let n = self.model.get_vec3(e, "normal")?;
                let u = self.model.get_vec3(e, "u_dir")?;
                let mut v = [n[1] * u[2] - n[2] * u[1], n[2] * u[0] - n[0] * u[2], n[0] * u[1] - n[1] * u[0]];
                if rev {
                    v = [-v[0], -v[1], -v[2]];
                }
                self.model.set(e, "v_dir", Val::Vec3(v));
                self.restore_surface_data(e, dl)?;
            }
            Kind::Loop => {
                self.rp(e, "next_loop", "loop", dl)?;
                self.rp(e, "coedge", "coedge", dl)?;
                self.rp(e, "face", "face", dl)?;
            }
            Kind::Coedge => {
                self.rp(e, "next_coedge", "coedge", dl)?;
                self.rp(e, "prev_coedge", "coedge", dl)?;
                self.rp(e, "partner_coedge", "coedge", dl)?;
                self.rp(e, "edge", "edge", dl)?;
                self.restore_bool(e, "sense", "reversed", "forward", dl)?;
                self.rp(e, "loop", "loop", dl)?;
                let u = dl.read_int(Some(0))?;
                self.model.set(e, "unknown", Val::Int(u));
                self.rp(e, "pcurve", "pcurve", dl)?;
            }
            Kind::Edge => {
                self.rp(e, "start_vertex", "vertex", dl)?;
                if dl.version >= FEATURE_TOL_MODELING {
                    let p = dl.read_double()?;
                    self.model.set(e, "start_param", Val::Float(p));
                }
                self.rp(e, "end_vertex", "vertex", dl)?;
                if dl.version >= FEATURE_TOL_MODELING {
                    let p = dl.read_double()?;
                    self.model.set(e, "end_param", Val::Float(p));
                }
                self.rp(e, "coedge", "coedge", dl)?;
                self.rp(e, "curve", "curve", dl)?;
                self.restore_bool(e, "sense", "reversed", "forward", dl)?;
                if dl.version >= FEATURE_TOL_MODELING {
                    let s = dl.read_str()?;
                    self.model.set(e, "convexity", Val::Str(s));
                }
            }
            Kind::Vertex => {
                self.rp(e, "edge", "edge", dl)?;
                let n = dl.read_int(Some(0))?;
                self.model.set(e, "ref_count", Val::Int(n));
                self.rp(e, "point", "point", dl)?;
            }
            Kind::Curve => self.restore_interval_pair(e, "bounds", dl)?,
            Kind::StraightCurve => {
                self.restore_vec(e, "origin", dl)?;
                self.restore_vec(e, "direction", dl)?;
                self.restore_interval_pair(e, "bounds", dl)?;
            }
            Kind::Point => self.restore_vec(e, "location", dl)?,
        }
        Ok(())
    }

    fn restore_surface_data(&mut self, e: usize, dl: &mut DataLoader) -> Res<()> {
        self.restore_interval_pair(e, "u_bounds", dl)?;
        self.restore_interval_pair(e, "v_bounds", dl)
    }
}

impl Ctx<'_> {
    fn load_entities(&mut self, records: Vec<(usize, i64, Ref, LData)>) -> Res<()> {
        for (raw, id, attributes, data) in records {
            let e = self.factory(raw);
            self.model.ents[e].id = id;
            if let (false, Ref::Id(a)) = (self.is_null_ptr(attributes), attributes) {
                let a = self.factory(a);
                self.model.set_ref(e, "attributes", Some(a));
            }
            let mut dl = DataLoader { version: self.version, data, index: 0 };
            self.restore(e, &mut dl)?;
        }
        Ok(())
    }
}

fn run_loader(
    model: &mut Model,
    version: i64,
    names: Vec<String>,
    records: Vec<(usize, i64, Ref, LData)>,
) -> Res<Vec<usize>> {
    let first_new = model.ents.len();
    let mut ctx = Ctx { model, version, names, map: HashMap::new(), created: vec![] };
    ctx.load_entities(records)?;
    let created = ctx.created;
    Ok(created.into_iter().filter(|e| *e >= first_new && model.ents[*e].kind == Kind::Body).collect())
}

/// `SatLoader.load`: returns the `Body` entities in creation order.
pub fn load_sat(model: &mut Model, lines: &[String], builder_id: &str) -> Res<Vec<usize>> {
    let b = sat::parse_sat(lines, builder_id)?;
    let names = b.arena.iter().map(|e| e.name.clone()).collect();
    let records = b
        .entities
        .iter()
        .map(|&i| {
            let e = &b.arena[i];
            (i, e.id, e.attributes, LData::Sat(e.data.clone()))
        })
        .collect();
    run_loader(model, b.header.version, names, records)
}

/// `SabLoader.load`
pub fn load_sab(model: &mut Model, data: &[u8], builder_id: &str) -> Res<Vec<usize>> {
    let b = sab::parse_sab(data, builder_id)?;
    let names = b.arena.iter().map(|e| e.name.clone()).collect();
    let records = b
        .entities
        .iter()
        .map(|&i| {
            let e = &b.arena[i];
            (i, e.id, e.attributes.unwrap_or(Ref::Null), LData::Sab(e.data.clone()))
        })
        .collect();
    run_loader(model, b.header.version, names, records)
}

// ---------------------------------------------------------------------------
// exporting
// ---------------------------------------------------------------------------

/// `SatDataExporter` / `SabDataExporter` writing into one record.
pub struct Writer<'a> {
    sab: bool,
    map: &'a HashMap<usize, usize>,
    sat: Vec<Tok>,
    tokens: Vec<Token>,
}

fn sab_tok(tag: i64, value: V) -> Token {
    Token { tag, value }
}

impl Writer<'_> {
    fn s(&mut self, v: impl Into<String>) {
        self.sat.push(Tok::S(v.into()));
    }

    fn int(&mut self, v: i64, skip_sat: bool) {
        if self.sab {
            self.tokens.push(sab_tok(T_INT, V::Int(v)));
        } else if !skip_sat {
            self.s(v.to_string());
        }
    }

    fn double(&mut self, v: f64) {
        if self.sab {
            self.tokens.push(sab_tok(T_DOUBLE, V::Float(v)));
        } else {
            self.s(pyfmt::fmt_g(v));
        }
    }

    fn interval(&mut self, v: f64) {
        if v.is_infinite() {
            if self.sab {
                self.tokens.push(sab_tok(T_BOOL_FALSE, V::Bool(false)));
            } else {
                self.s("I");
            }
        } else {
            if self.sab {
                self.tokens.push(sab_tok(T_BOOL_TRUE, V::Bool(true)));
            } else {
                self.s("F");
            }
            self.double(v);
        }
    }

    fn vec3(&mut self, v: [f64; 3], tag: i64) {
        if self.sab {
            self.tokens.push(sab_tok(tag, V::Vec3(v)));
        } else {
            for c in v {
                self.double(c);
            }
        }
    }

    fn boolean(&mut self, v: bool, t: &str, f: &str) {
        if self.sab {
            self.tokens.push(sab_tok(if v { T_BOOL_TRUE } else { T_BOOL_FALSE }, V::Bool(v)));
        } else {
            self.s(if v { t } else { f });
        }
    }

    fn string(&mut self, v: &str) {
        if self.sab {
            self.tokens.push(sab_tok(T_STR, V::Str(v.to_string())));
        } else {
            self.s(format!("@{}", v.chars().count()));
            self.s(v);
        }
    }

    fn ptr(&mut self, e: Option<usize>) -> Res<()> {
        let r = match e {
            None => Ref::Null,
            Some(i) => Ref::Id(*self.map.get(&i).ok_or("KeyError")?),
        };
        if self.sab {
            self.tokens.push(sab_tok(T_POINTER, V::Ptr(r)));
        } else {
            self.sat.push(Tok::P(r));
        }
        Ok(())
    }

    fn transform(&mut self, data: Vec<String>) {
        if self.sab {
            let joined = data.join(" ") + " ";
            self.tokens.push(sab_tok(T_LITERAL_STR, V::Str(joined)));
        } else {
            self.sat.extend(data.into_iter().map(Tok::S));
        }
    }
}

impl Model {
    fn get_f(&self, e: usize, name: &str) -> Res<f64> {
        match self.get(e, name)? {
            Val::Float(f) => Ok(f),
            _ => Err("TypeError"),
        }
    }

    fn get_i(&self, e: usize, name: &str) -> Res<i64> {
        match self.get(e, name)? {
            Val::Int(i) => Ok(i),
            _ => Err("TypeError"),
        }
    }

    fn get_s(&self, e: usize, name: &str) -> Res<String> {
        match self.get(e, name)? {
            Val::Str(s) => Ok(s),
            _ => Err("TypeError"),
        }
    }

    fn write_transform(&self, e: usize, w: &mut Writer) -> Res<()> {
        let m = match self.get(e, "matrix")? {
            Val::Mat(m) => m,
            _ => return Err("TypeError"),
        };
        let mut data: Vec<String> = vec![];
        for row in 0..4 {
            for col in 0..3 {
                data.push(pyfmt::fmt_g(m[row * 4 + col]));
            }
        }
        let r = Matrix44::from_slice(&m).map_err(|_| "ValueError")?.transform_direction(1.0, 0.0, 0.0);
        let mag = dxf_math::constructions::py_hypot(&[r[0], r[1], r[2]]);
        data.push(pyfmt::fmt_g(round6(mag)));
        if mag == 0.0 {
            return Err("ZeroDivisionError");
        }
        let f = 1.0 / mag;
        let rotated = !v3_isclose([r[0] * f, r[1] * f, r[2] * f], [1.0, 0.0, 0.0]);
        data.push(if rotated { "rotate" } else { "no_rotate" }.to_string());
        data.push("no_reflect".to_string());
        data.push("no_shear".to_string());
        w.transform(data);
        Ok(())
    }

    /// `write_common` + `write_data`
    fn export_entity(&self, e: usize, w: &mut Writer) -> Res<()> {
        let kind = self.ents[e].kind;
        match kind {
            Kind::Unsupported | Kind::Pattern => return Err("ExportError"),
            Kind::Transform => return self.write_transform(e, w),
            Kind::AsmHeader => {
                let v = self.get_s(e, "version")?;
                w.string(&v);
                return Ok(());
            }
            _ => {}
        }
        w.ptr(self.get_ref(e, "pattern")?)?;
        let ptrs = |names: &[&str], w: &mut Writer| -> Res<()> {
            for n in names {
                w.ptr(self.get_ref(e, n)?)?;
            }
            Ok(())
        };
        match kind {
            Kind::Body => ptrs(&["lump", "wire", "transform"], w)?,
            Kind::Lump => ptrs(&["next_lump", "shell", "body"], w)?,
            Kind::Shell => ptrs(&["next_shell", "subshell", "face", "wire", "lump"], w)?,
            Kind::Face => {
                ptrs(&["next_face", "loop", "shell", "subshell", "surface"], w)?;
                w.boolean(self.get_bool(e, "sense")?, "reversed", "forward");
                let double = self.get_bool(e, "double_sided")?;
                w.boolean(double, "double", "single");
                if double {
                    w.boolean(self.get_bool(e, "containment")?, "in", "out");
                }
            }
            Kind::Plane => {
                w.vec3(self.get_vec3(e, "origin")?, T_LOCATION_VEC);
                w.vec3(self.get_vec3(e, "normal")?, T_DIRECTION_VEC);
                w.vec3(self.get_vec3(e, "u_dir")?, T_DIRECTION_VEC);
                w.boolean(self.get_bool(e, "reverse_v")?, "reverse_v", "forward_v");
            }
            Kind::Loop => ptrs(&["next_loop", "coedge", "face"], w)?,
            Kind::Coedge => {
                ptrs(&["next_coedge", "prev_coedge", "partner_coedge", "edge"], w)?;
                w.boolean(self.get_bool(e, "sense")?, "reversed", "forward");
                ptrs(&["loop"], w)?;
                w.int(0, true);
                ptrs(&["pcurve"], w)?;
            }
            Kind::Edge => {
                ptrs(&["start_vertex"], w)?;
                w.double(self.get_f(e, "start_param")?);
                ptrs(&["end_vertex"], w)?;
                w.double(self.get_f(e, "end_param")?);
                ptrs(&["coedge", "curve"], w)?;
                w.boolean(self.get_bool(e, "sense")?, "reversed", "forward");
                w.string(&self.get_s(e, "convexity")?);
            }
            Kind::Vertex => {
                ptrs(&["edge"], w)?;
                w.int(self.get_i(e, "ref_count")?, true);
                ptrs(&["point"], w)?;
            }
            _ => {}
        }
        match kind {
            Kind::Surface | Kind::Plane => {
                for n in ["u_bounds", "v_bounds"] {
                    let p = self.get_pair(e, n)?;
                    w.interval(p[0]);
                    w.interval(p[1]);
                }
            }
            Kind::Curve => {
                let p = self.get_pair(e, "bounds")?;
                w.interval(p[0]);
                w.interval(p[1]);
            }
            Kind::StraightCurve => {
                w.vec3(self.get_vec3(e, "origin")?, T_LOCATION_VEC);
                w.vec3(self.get_vec3(e, "direction")?, T_DIRECTION_VEC);
                let p = self.get_pair(e, "bounds")?;
                w.interval(p[0]);
                w.interval(p[1]);
            }
            Kind::Point => w.vec3(self.get_vec3(e, "location")?, T_LOCATION_VEC),
            _ => {}
        }
        Ok(())
    }

    /// `Entity.export(SatDataExporter/SabDataExporter)` outside of an `EntityExporter`.
    pub fn export_single(&self, e: usize, sab: bool) -> Res<(Vec<Tok>, Vec<Token>)> {
        let map = HashMap::new();
        let mut w = Writer { sab, map: &map, sat: vec![], tokens: vec![] };
        self.export_entity(e, &mut w)?;
        Ok((w.sat, w.tokens))
    }
}

struct Records {
    sab: bool,
    /// export order of `EntityExporter._exported_entities`
    order: Vec<usize>,
    map: HashMap<usize, usize>,
    sat_data: Vec<Vec<Tok>>,
    sab_data: Vec<Vec<Token>>,
    attributes: Vec<Ref>,
}

impl Records {
    fn add(&mut self, e: usize) -> bool {
        if self.map.contains_key(&e) {
            return false;
        }
        self.map.insert(e, self.order.len());
        self.order.push(e);
        self.sat_data.push(vec![]);
        self.sab_data.push(vec![]);
        self.attributes.push(Ref::Null);
        true
    }

    fn make_all(&mut self, model: &Model, root: usize) {
        let mut queue: VecDeque<usize> = VecDeque::from([root]);
        while let Some(next) = queue.pop_front() {
            self.add(next);
            for sub in model.entities_of(next) {
                if self.add(sub) {
                    queue.push_back(sub);
                }
            }
        }
    }

    fn export_record(&mut self, model: &Model, done: &mut HashSet<usize>, e: usize) -> Res<bool> {
        if !done.insert(e) {
            return Ok(false);
        }
        let rec = self.map[&e];
        if let Some(a) = model.get_ref(e, "attributes")? {
            self.attributes[rec] = Ref::Id(self.map[&a]);
        }
        let mut w = Writer { sab: self.sab, map: &self.map, sat: vec![], tokens: vec![] };
        model.export_entity(e, &mut w)?;
        let (sat, tokens) = (w.sat, w.tokens);
        self.sat_data[rec].extend(sat);
        self.sab_data[rec].extend(tokens);
        Ok(true)
    }

    fn export(&mut self, model: &Model, root: usize) -> Res<()> {
        self.make_all(model, root);
        let mut queue: VecDeque<usize> = VecDeque::from([root]);
        let mut done = HashSet::new();
        while let Some(next) = queue.pop_front() {
            self.export_record(model, &mut done, next)?;
            for sub in model.entities_of(next) {
                if self.export_record(model, &mut done, sub)? {
                    queue.push_back(sub);
                }
            }
        }
        Ok(())
    }
}

pub const DEFAULT_DATE: [i64; 6] = [2000, 1, 1, 0, 0, 0];

fn setup_export_header(version: i64, builder_id: &str, date: Option<[i64; 6]>) -> Res<Header> {
    if version < MIN_EXPORT_VERSION || acis_version(version).is_none() {
        return Err("ExportError");
    }
    let mut h = Header::new(builder_id);
    h.set_version(version)?;
    h.creation_date = Some(date.unwrap_or(DEFAULT_DATE));
    Ok(h)
}

fn export_records(
    model: &mut Model,
    bodies: &[usize],
    version: i64,
    sab: bool,
    builder_id: &str,
    date: Option<[i64; 6]>,
) -> Res<(Header, Records)> {
    if version < MIN_EXPORT_VERSION {
        return Err("ExportError");
    }
    let mut header = setup_export_header(version, builder_id, date)?;
    let mut rec = Records {
        sab,
        order: vec![],
        map: HashMap::new(),
        sat_data: vec![],
        sab_data: vec![],
        attributes: vec![],
    };
    if header.has_asm_header() {
        let asm = model.new_entity(Kind::AsmHeader);
        model.set(asm, "version", Val::Str(header.asm_version.clone()));
        rec.export(model, asm)?;
    }
    header.asm_end_marker = sab;
    for &b in bodies {
        rec.export(model, b)?;
    }
    Ok((header, rec))
}

pub fn export_sat(
    model: &mut Model,
    bodies: &[usize],
    version: i64,
    builder_id: &str,
    date: Option<[i64; 6]>,
) -> Res<Vec<String>> {
    let (header, rec) = export_records(model, bodies, version, false, builder_id, date)?;
    let mut b = Builder::new(header);
    for (i, &e) in rec.order.iter().enumerate() {
        let mut ent = sat::Ent::new(model.ents[e].kind.type_name(), model.ents[e].id, rec.sat_data[i].clone());
        ent.attributes = rec.attributes[i];
        b.arena.push(ent);
    }
    let n = b.arena.len();
    b.set_entities((0..n).collect());
    b.dump_sat()
}

pub fn export_sab(
    model: &mut Model,
    bodies: &[usize],
    version: i64,
    builder_id: &str,
    date: Option<[i64; 6]>,
) -> Res<Vec<u8>> {
    let (header, rec) = export_records(model, bodies, version, true, builder_id, date)?;
    let mut arena = vec![];
    for (i, &e) in rec.order.iter().enumerate() {
        let mut ent = SEnt::new(model.ents[e].kind.type_name(), -1, model.ents[e].id, rec.sab_data[i].clone());
        ent.attributes = Some(rec.attributes[i]);
        arena.push(ent);
    }
    let n = arena.len();
    let mut b = SabBuilder { header, arena, bodies: vec![], entities: vec![] };
    b.set_entities((0..n).collect());
    b.dump_sab()
}

#[cfg(test)]
mod tests {
    #[test]
    fn transform_huge_scale_magnitude_is_finite() {
        let mag = dxf_math::constructions::py_hypot(&[1e300_f64, 0.0, 0.0]);
        assert!(mag.is_finite());
        assert_eq!(mag, 1e300_f64);
    }
}
