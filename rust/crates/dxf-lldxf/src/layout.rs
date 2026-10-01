//! `tools.text_layout`: cells, lines, paragraphs, columns and layouts.
//!
//! Objects live in an arena and are driven by op-scripts (see
//! `tests/test_rust_backend/test_lldxf_layout_parity.py`). All renderers append
//! to one shared log. Python quirks are kept: a forced (oversize) append does
//! not advance the line offset, `Layout.content_width` may be `None`,
//! `Column.clone_empty` fixes the height of a flexible column, etc.

use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;

type Id = usize;
type Res<T> = Result<T, String>;

const LEADING: f64 = 1.667;
const HEIGHT_SCALE: f64 = 1.2;
const LOREM_IPSUM: &str = "Lorem ipsum dolor sit amet, consetetur sadipscing elitr, sed \
diam nonumy eirmod tempor invidunt ut labore et dolore magna aliquyam erat, sed \
diam voluptua. At vero eos et accusam et justo duo dolores et ea rebum. Stet \
clita kasd gubergren, no sea takimata sanctus est Lorem ipsum dolor sit amet.";

const FAIL: i64 = 0;
const SUCCESS: i64 = 1;
const FORCED: i64 = 2;

const ALIGN_TOP: i64 = 2;
const ALIGN_CENTER: i64 = 1;
const STACK_OVER: i64 = 0;
const STACK_LINE: i64 = 1;
const STACK_SLANTED: i64 = 2;
const STROKE_UNDERLINE: i64 = 1;
const STROKE_STRIKE: i64 = 2;
const STROKE_OVERLINE: i64 = 4;
const STROKE_CONTINUE: i64 = 8;
const TAB_LEFT: i64 = 0;
const TAB_RIGHT: i64 = 1;
const TAB_CENTER: i64 = 2;

fn py_min(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}

fn py_max(a: f64, b: f64) -> f64 {
    if b > a {
        b
    } else {
        a
    }
}

fn leading(cap_height: f64, line_spacing: f64) -> f64 {
    cap_height * LEADING * line_spacing
}

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "layout_script" => Ok(script(&a[0])),
        _ => return None,
    })
}

fn script(ops: &Value) -> Value {
    let mut world = World::default();
    let mut out = Vec::new();
    for op in ops.as_array().expect("ops") {
        out.push(match world.run_op(op) {
            Ok(v) => v,
            Err(e) => json!({ "error": e }),
        });
    }
    Value::Array(out)
}

// ------------------------------------------------------------------ model

#[derive(Clone)]
enum Renderer {
    Rect(String),
    Stroke(String),
}

#[derive(Clone)]
struct Cc {
    fx: Option<f64>,
    fy: Option<f64>,
    width: f64,
    height: f64,
    valign: i64,
    renderer: Option<Renderer>,
}

impl Cc {
    fn new(width: f64, height: f64, valign: i64, renderer: Option<Renderer>) -> Self {
        Self { fx: None, fy: None, width, height, valign, renderer }
    }
}

#[derive(Clone)]
struct Cont {
    fx: Option<f64>,
    fy: Option<f64>,
    cw: Option<f64>,
    ch: Option<f64>,
    margins: [f64; 4],
    renderer: Option<Renderer>,
}

#[derive(Clone, Copy, PartialEq)]
enum GK {
    Space,
    Nbsp,
    Tab,
}

#[derive(Clone, Copy, PartialEq)]
enum LK {
    Left,
    Justified,
    Center,
    Right,
}

#[derive(Clone, Copy)]
struct LineCell {
    cell: Id,
    offset: f64,
    locked: bool,
}

struct Para {
    c: Cont,
    align: i64,
    indent: [f64; 3],
    ls: f64,
    tabs: Vec<(f64, i64)>,
    cells: Vec<Id>,
    lines: Vec<Id>,
    last: f64,
}

struct Col {
    c: Cont,
    gutter: f64,
    paras: Vec<Id>,
}

struct Lay {
    c: Cont,
    ref_width: Option<f64>,
    cur: i64,
    cols: Vec<Id>,
}

enum Node {
    Glue { kind: GK, width: f64, min_width: f64, max_width: Option<f64> },
    Text { cc: Cc, stroke: i64 },
    Fraction { cc: Cc, top: Id, bottom: Id, stacking: i64 },
    Rigid { cc: Cc, cells: Vec<Id> },
    Line { cc: Cc, kind: LK, cells: Vec<LineCell>, offset: f64, tabs: Vec<(f64, i64)> },
    Empty { height: f64, width: f64, last: f64 },
    Para(Para),
    Col(Col),
    Lay(Lay),
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Glue,
    Text,
    Fraction,
    Rigid,
    Line,
    Empty,
    Para,
    Col,
    Lay,
}

enum Ret {
    V(Value),
    Obj(Id),
    Objs(Vec<Id>),
}

fn null() -> Res<Ret> {
    Ok(Ret::V(Value::Null))
}

fn val(v: Value) -> Res<Ret> {
    Ok(Ret::V(v))
}

// ------------------------------------------------------------------- args

enum Arg {
    Null,
    Num(f64),
    Str(String),
    List(Vec<Arg>),
    Ref(Id),
    Rect(String),
    Stroke(String),
    Tab(f64, i64),
}

impl Arg {
    fn num(&self) -> Res<f64> {
        match self {
            Arg::Num(x) => Ok(*x),
            _ => fail("TypeError"),
        }
    }

    fn opt(&self) -> Res<Option<f64>> {
        match self {
            Arg::Null => Ok(None),
            Arg::Num(x) => Ok(Some(*x)),
            _ => fail("TypeError"),
        }
    }

    fn id(&self) -> Res<Id> {
        match self {
            Arg::Ref(i) => Ok(*i),
            _ => fail("AttributeError"),
        }
    }

    fn list(&self) -> Res<&Vec<Arg>> {
        match self {
            Arg::List(l) => Ok(l),
            _ => fail("TypeError"),
        }
    }

    fn ids(&self) -> Res<Vec<Id>> {
        self.list()?.iter().map(Arg::id).collect()
    }

    fn renderer(&self) -> Res<Option<Renderer>> {
        match self {
            Arg::Null => Ok(None),
            Arg::Rect(n) => Ok(Some(Renderer::Rect(n.clone()))),
            Arg::Stroke(n) => Ok(Some(Renderer::Stroke(n.clone()))),
            _ => fail("TypeError"),
        }
    }

    fn tabs(&self) -> Res<Vec<(f64, i64)>> {
        match self {
            Arg::Null => Ok(vec![]),
            Arg::List(l) => l
                .iter()
                .map(|t| match t {
                    Arg::Tab(p, k) => Ok((*p, *k)),
                    _ => fail("TypeError"),
                })
                .collect(),
            _ => fail("TypeError"),
        }
    }

    fn nums(&self) -> Res<Vec<f64>> {
        self.list()?.iter().map(Arg::num).collect()
    }
}

fn req(a: &[Arg], i: usize) -> Res<&Arg> {
    a.get(i).ok_or_else(|| "TypeError".to_string())
}

fn rf(a: &[Arg], i: usize) -> Res<f64> {
    req(a, i)?.num()
}

fn df(a: &[Arg], i: usize, default: f64) -> Res<f64> {
    match a.get(i) {
        None => Ok(default),
        Some(x) => x.num(),
    }
}

fn of(a: &[Arg], i: usize) -> Res<Option<f64>> {
    match a.get(i) {
        None => Ok(None),
        Some(x) => x.opt(),
    }
}

fn od(a: &[Arg], i: usize) -> Res<Option<Renderer>> {
    match a.get(i) {
        None => Ok(None),
        Some(x) => x.renderer(),
    }
}

fn cell_align(v: f64) -> Res<i64> {
    if v.fract() == 0.0 && (0.0..=2.0).contains(&v) {
        Ok(v as i64)
    } else {
        fail("ValueError")
    }
}

fn margins_of(a: &[Arg], i: usize) -> Res<[f64; 4]> {
    match a.get(i) {
        None | Some(Arg::Null) => Ok([0.0; 4]),
        Some(m) => Ok(resolve_margins(&m.nums()?)),
    }
}

fn resolve_margins(m: &[f64]) -> [f64; 4] {
    match m.len() {
        4 => [m[0], m[1], m[2], m[3]],
        3 => [m[0], m[1], m[2], m[1]],
        2 => [m[0], m[1], m[0], m[1]],
        1 => [m[0]; 4],
        _ => [0.0; 4],
    }
}

fn insert_location(align: f64, width: f64, height: f64) -> (f64, f64) {
    let center = width / 2.0;
    let middle = height / 2.0;
    match align as i64 {
        _ if align.fract() != 0.0 => (0.0, 0.0),
        2 => (-center, 0.0),
        3 => (-width, 0.0),
        4 => (0.0, middle),
        5 => (-center, middle),
        6 => (-width, middle),
        7 => (0.0, height),
        8 => (-center, height),
        9 => (-width, height),
        _ => (0.0, 0.0),
    }
}

fn shift_tab_stops(tabs: &[(f64, i64)], offset: f64, right_border: f64) -> Vec<(f64, i64)> {
    tabs.iter()
        .map(|(pos, kind)| (pos + offset, *kind))
        .filter(|(pos, _)| 0.0 < *pos && *pos <= right_border)
        .collect()
}

// ------------------------------------------------------------------ world

#[derive(Default)]
struct World {
    nodes: Vec<Node>,
    names: HashMap<String, Id>,
    log: Vec<String>,
}

impl World {
    fn push(&mut self, n: Node) -> Id {
        self.nodes.push(n);
        self.nodes.len() - 1
    }

    fn lookup(&self, name: &str) -> Res<Id> {
        self.names.get(name).copied().ok_or_else(|| "KeyError".to_string())
    }

    fn kind(&self, id: Id) -> Kind {
        match &self.nodes[id] {
            Node::Glue { .. } => Kind::Glue,
            Node::Text { .. } => Kind::Text,
            Node::Fraction { .. } => Kind::Fraction,
            Node::Rigid { .. } => Kind::Rigid,
            Node::Line { .. } => Kind::Line,
            Node::Empty { .. } => Kind::Empty,
            Node::Para(_) => Kind::Para,
            Node::Col(_) => Kind::Col,
            Node::Lay(_) => Kind::Lay,
        }
    }

    fn type_name(&self, id: Id) -> &'static str {
        match &self.nodes[id] {
            Node::Glue { kind: GK::Space, .. } => "Space",
            Node::Glue { kind: GK::Nbsp, .. } => "NonBreakingSpace",
            Node::Glue { kind: GK::Tab, .. } => "Tabulator",
            Node::Text { .. } => "Text",
            Node::Fraction { .. } => "Fraction",
            Node::Rigid { .. } => "RigidConnection",
            Node::Line { kind: LK::Left, .. } => "LeftLine",
            Node::Line { kind: LK::Justified, .. } => "JustifiedLine",
            Node::Line { kind: LK::Center, .. } => "CenterLine",
            Node::Line { kind: LK::Right, .. } => "RightLine",
            Node::Empty { .. } => "EmptyParagraph",
            Node::Para(_) => "Paragraph",
            Node::Col(_) => "Column",
            Node::Lay(_) => "Layout",
        }
    }

    fn describe(&self, id: Id) -> Value {
        if let Node::Rigid { cells, .. } = &self.nodes[id] {
            let inner: Vec<Value> = cells.iter().map(|c| self.describe(*c)).collect();
            return json!(["RigidConnection", inner]);
        }
        json!(self.type_name(id))
    }

    fn cc(&self, id: Id) -> Option<&Cc> {
        match &self.nodes[id] {
            Node::Text { cc, .. } | Node::Fraction { cc, .. } | Node::Rigid { cc, .. } | Node::Line { cc, .. } => {
                Some(cc)
            }
            _ => None,
        }
    }

    fn cc_mut(&mut self, id: Id) -> Option<&mut Cc> {
        match &mut self.nodes[id] {
            Node::Text { cc, .. } | Node::Fraction { cc, .. } | Node::Rigid { cc, .. } | Node::Line { cc, .. } => {
                Some(cc)
            }
            _ => None,
        }
    }

    fn cont(&self, id: Id) -> Option<&Cont> {
        match &self.nodes[id] {
            Node::Para(p) => Some(&p.c),
            Node::Col(c) => Some(&c.c),
            Node::Lay(l) => Some(&l.c),
            _ => None,
        }
    }

    fn cont_mut(&mut self, id: Id) -> Option<&mut Cont> {
        match &mut self.nodes[id] {
            Node::Para(p) => Some(&mut p.c),
            Node::Col(c) => Some(&mut c.c),
            Node::Lay(l) => Some(&mut l.c),
            _ => None,
        }
    }

    fn is_glue(&self, id: Id) -> bool {
        matches!(self.nodes[id], Node::Glue { .. })
    }

    fn glue_is(&self, id: Id, k: GK) -> bool {
        matches!(&self.nodes[id], Node::Glue { kind, .. } if *kind == k)
    }

    fn is_content(&self, id: Id) -> bool {
        matches!(self.nodes[id], Node::Text { .. } | Node::Fraction { .. })
    }

    fn is_no_break(&self, id: Id) -> bool {
        matches!(self.nodes[id], Node::Text { .. }) || self.glue_is(id, GK::Nbsp)
    }

    fn new_glue(&mut self, kind: GK, width: f64, min: Option<f64>, max: Option<f64>) -> Id {
        let min_width = match min {
            Some(m) if m != 0.0 => m,
            _ => width,
        };
        self.push(Node::Glue { kind, width, min_width, max_width: max })
    }

    fn to_space(&mut self, id: Id) -> Res<Id> {
        let Node::Glue { width, min_width, max_width, .. } = self.nodes[id] else {
            return fail("AttributeError");
        };
        Ok(self.new_glue(GK::Space, width, Some(min_width), max_width))
    }

    // ------------------------------------------------------------- sizes

    fn total_width(&self, id: Id) -> Res<f64> {
        match &self.nodes[id] {
            Node::Glue { width, .. } => Ok(*width),
            Node::Text { cc, .. } | Node::Fraction { cc, .. } => Ok(cc.width),
            Node::Rigid { cells, .. } => {
                let mut sum = 0.0;
                for c in cells {
                    sum += self.total_width(*c)?;
                }
                Ok(sum)
            }
            Node::Line { cells, .. } => match cells.last() {
                Some(lc) => Ok(lc.offset + self.total_width(lc.cell)?),
                None => Ok(0.0),
            },
            Node::Empty { width, .. } => Ok(*width),
            _ => {
                let cw = self.content_width(id)?.ok_or_else(|| "TypeError".to_string())?;
                let m = self.cont(id).map(|c| c.margins).unwrap_or_default();
                Ok(cw + m[1] + m[3])
            }
        }
    }

    fn total_height(&self, id: Id) -> Res<f64> {
        match &self.nodes[id] {
            Node::Glue { .. } => Ok(0.0),
            Node::Text { cc, .. } | Node::Fraction { cc, .. } => Ok(cc.height),
            Node::Rigid { cells, .. } => {
                let mut it = cells.iter();
                let Some(first) = it.next() else {
                    return fail("ValueError");
                };
                let mut best = self.total_height(*first)?;
                for c in it {
                    best = py_max(best, self.total_height(*c)?);
                }
                Ok(best)
            }
            Node::Line { cells, .. } => {
                let mut it = cells.iter();
                let Some(first) = it.next() else {
                    return Ok(0.0);
                };
                let mut best = self.total_height(first.cell)?;
                for c in it {
                    best = py_max(best, self.total_height(c.cell)?);
                }
                Ok(best)
            }
            Node::Empty { height, .. } => Ok(*height),
            _ => {
                let ch = self.content_height(id)?.ok_or_else(|| "TypeError".to_string())?;
                let m = self.cont(id).map(|c| c.margins).unwrap_or_default();
                Ok(ch + m[0] + m[2])
            }
        }
    }

    fn content_width(&self, id: Id) -> Res<Option<f64>> {
        match &self.nodes[id] {
            Node::Lay(l) => {
                if l.cols.is_empty() {
                    return Ok(l.c.cw);
                }
                let mut width = 0.0;
                for c in &l.cols[..l.cols.len() - 1] {
                    width += self.total_width(*c)? + self.gutter(*c);
                }
                width += self.total_width(*l.cols.last().expect("column"))?;
                Ok(Some(width))
            }
            Node::Para(_) | Node::Col(_) => Ok(Some(self.cont(id).and_then(|c| c.cw).unwrap_or(0.0))),
            _ => fail("AttributeError"),
        }
    }

    fn content_height(&self, id: Id) -> Res<Option<f64>> {
        match &self.nodes[id] {
            Node::Col(c) => match c.c.ch {
                None => Ok(Some(self.used_content_height(id)?)),
                Some(h) => Ok(Some(h)),
            },
            Node::Lay(l) => {
                if l.cols.is_empty() {
                    return Ok(Some(l.c.ch.unwrap_or(0.0)));
                }
                let mut best = self.total_height(l.cols[0])?;
                for c in &l.cols[1..] {
                    best = py_max(best, self.total_height(*c)?);
                }
                Ok(Some(best))
            }
            Node::Para(p) => Ok(Some(p.c.ch.unwrap_or(0.0))),
            _ => fail("AttributeError"),
        }
    }

    fn gutter(&self, id: Id) -> f64 {
        match &self.nodes[id] {
            Node::Col(c) => c.gutter,
            _ => 0.0,
        }
    }

    fn used_content_height(&self, id: Id) -> Res<f64> {
        let Node::Col(c) = &self.nodes[id] else {
            return fail("AttributeError");
        };
        let mut height = 0.0;
        if let Some((last, rest)) = c.paras.split_last() {
            for p in rest {
                height += self.total_height(*p)? + self.distance(*p)?;
            }
            height += self.total_height(*last)?;
        }
        Ok(height)
    }

    fn distance(&self, id: Id) -> Res<f64> {
        match &self.nodes[id] {
            Node::Para(p) => Ok(p.last),
            Node::Empty { last, .. } => Ok(*last),
            _ => fail("AttributeError"),
        }
    }

    fn final_location(&self, id: Id) -> Res<(Option<f64>, Option<f64>)> {
        match &self.nodes[id] {
            Node::Glue { .. } | Node::Empty { .. } => Ok((Some(0.0), Some(0.0))),
            Node::Para(_) | Node::Col(_) | Node::Lay(_) => {
                let c = self.cont(id).expect("container");
                match (c.fx, c.fy) {
                    (Some(x), Some(y)) => Ok((Some(x), Some(y))),
                    _ => fail("LayoutError"),
                }
            }
            _ => {
                let cc = self.cc(id).expect("cc");
                Ok((cc.fx, cc.fy))
            }
        }
    }

    fn is_placed(&self, id: Id) -> bool {
        self.cont(id).is_some_and(|c| c.fx.is_some() && c.fy.is_some())
    }

    // ----------------------------------------------------------- placing

    fn vertical_cell_shift(&self, id: Id, group_height: f64) -> Res<f64> {
        let mut dy = 0.0;
        if let Some(cc) = self.cc(id) {
            if cc.valign != ALIGN_TOP {
                dy = self.total_height(id)? - group_height;
                if cc.valign == ALIGN_CENTER {
                    dy /= 2.0;
                }
            }
        }
        Ok(dy)
    }

    fn linear_placing(&mut self, cells: &[Id], mut x: f64, y: f64) -> Res<()> {
        for c in cells {
            self.place(*c, x, y)?;
            x += self.total_width(*c)?;
        }
        Ok(())
    }

    fn set_final(&mut self, id: Id, x: f64, y: f64) {
        if let Some(cc) = self.cc_mut(id) {
            cc.fx = Some(x);
            cc.fy = Some(y);
        } else if let Some(c) = self.cont_mut(id) {
            c.fx = Some(x);
            c.fy = Some(y);
        }
    }

    fn start_offset(&self, id: Id) -> Res<f64> {
        let Node::Line { cc, kind, cells, .. } = &self.nodes[id] else {
            return fail("AttributeError");
        };
        let mut real = 0.0;
        for c in cells {
            real += self.total_width(c.cell)?;
        }
        match kind {
            LK::Center => Ok((cc.width - real) / 2.0),
            LK::Right => Ok(cc.width - real),
            _ => fail("AttributeError"),
        }
    }

    fn place(&mut self, id: Id, x: f64, y: f64) -> Res<()> {
        match self.kind(id) {
            Kind::Glue | Kind::Empty => Ok(()),
            Kind::Text => {
                self.set_final(id, x, y);
                Ok(())
            }
            Kind::Fraction => {
                let Node::Fraction { top, bottom, stacking, .. } = self.nodes[id] else {
                    unreachable!()
                };
                self.set_final(id, x, y);
                let width = self.total_width(id)?;
                let height = self.total_height(id)?;
                if stacking == STACK_SLANTED {
                    self.place(top, x, y)?;
                    let nx = x + (width - self.total_width(bottom)?);
                    let ny = y - (height - self.total_height(bottom)?);
                    self.place(bottom, nx, ny)
                } else {
                    let center = x + width / 2.0;
                    let tx = center - self.total_width(top)? / 2.0;
                    self.place(top, tx, y)?;
                    let bx = center - self.total_width(bottom)? / 2.0;
                    let ny = y - (height - self.total_height(bottom)?);
                    self.place(bottom, bx, ny)
                }
            }
            Kind::Rigid => {
                self.set_final(id, x, y);
                let Node::Rigid { cells, .. } = &self.nodes[id] else {
                    unreachable!()
                };
                let cells = cells.clone();
                self.linear_placing(&cells, x, y)
            }
            Kind::Line => {
                let kind = match &self.nodes[id] {
                    Node::Line { kind, .. } => *kind,
                    _ => unreachable!(),
                };
                let x = if matches!(kind, LK::Center | LK::Right) { x + self.start_offset(id)? } else { x };
                self.set_final(id, x, y);
                let group_height = self.total_height(id)?;
                let Node::Line { cells, .. } = &self.nodes[id] else {
                    unreachable!()
                };
                for lc in cells.clone() {
                    let cy = y + self.vertical_cell_shift(lc.cell, group_height)?;
                    self.place(lc.cell, x + lc.offset, cy)?;
                }
                Ok(())
            }
            Kind::Para | Kind::Col | Kind::Lay => {
                self.set_final(id, x, y);
                self.place_content(id)
            }
        }
    }

    fn place_content(&mut self, id: Id) -> Res<()> {
        let (fx, fy) = self.final_location(id)?;
        let (mut x, mut y) = (fx.unwrap_or_default(), fy.unwrap_or_default());
        let m = self.cont(id).expect("container").margins;
        match &self.nodes[id] {
            Node::Para(p) => {
                x += m[3];
                y -= m[0];
                let (lines, indent, ls) = (p.lines.clone(), p.indent, p.ls);
                for (i, line) in lines.iter().enumerate() {
                    let xf = x + if i == 0 { indent[0] } else { indent[1] };
                    self.place(*line, xf, y)?;
                    y -= leading(self.total_height(*line)?, ls);
                }
            }
            Node::Col(c) => {
                x += m[3];
                y -= m[0];
                for p in c.paras.clone() {
                    self.place(p, x, y)?;
                    y -= self.total_height(p)? + self.distance(p)?;
                }
            }
            Node::Lay(l) => {
                x += m[3];
                y -= m[0];
                for c in l.cols.clone() {
                    self.place(c, x, y)?;
                    x += self.total_width(c)? + self.gutter(c);
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    // --------------------------------------------------------- rendering

    fn emit_render(&mut self, r: &Option<Renderer>, l: f64, b: f64, rt: f64, t: f64) -> Res<()> {
        match r {
            Some(Renderer::Rect(n)) | Some(Renderer::Stroke(n)) => {
                self.log.push(format!("{n}({l:.1}, {b:.1}, {rt:.1}, {t:.1})"));
                Ok(())
            }
            None => fail("AttributeError"),
        }
    }

    fn emit_line(&mut self, r: &Option<Renderer>, x1: f64, y1: f64, x2: f64, y2: f64) -> Res<()> {
        match r {
            Some(Renderer::Rect(_)) => {
                self.log.push(format!("LINE({x1:.1}, {y1:.1})TO({x2:.1}, {y2:.1})"));
                Ok(())
            }
            Some(Renderer::Stroke(n)) => {
                let length = x2 - x1;
                let location = if y1 < -1.0 {
                    "UNDERLINE"
                } else if y1 > 0.0 {
                    "OVERLINE"
                } else {
                    "STRIKE_THROUGH"
                };
                self.log.push(format!("{n}({location}, {length:.1})"));
                Ok(())
            }
            None => fail("AttributeError"),
        }
    }

    fn visible(&self, id: Id) -> Res<bool> {
        match self.kind(id) {
            Kind::Glue | Kind::Empty => Ok(false),
            Kind::Text | Kind::Fraction | Kind::Rigid | Kind::Line => Ok(true),
            _ => fail("AttributeError"),
        }
    }

    fn render_cells(&mut self, cells: &[Id]) -> Res<()> {
        for c in cells {
            if self.visible(*c)? {
                self.render(*c)?;
            }
        }
        Ok(())
    }

    fn render_text_strokes(&mut self, cells: &[Id]) -> Res<()> {
        for (index, cell) in cells.iter().enumerate() {
            let Node::Text { stroke, .. } = self.nodes[*cell] else {
                continue;
            };
            if stroke == 0 {
                continue;
            }
            let mut extend = 0.0;
            if stroke & STROKE_CONTINUE != 0 {
                for next in &cells[index + 1..] {
                    if !self.is_glue(*next) {
                        break;
                    }
                    extend += self.total_width(*next)?;
                }
            }
            self.render_stroke(*cell, 0.0, extend)?;
        }
        Ok(())
    }

    fn render_stroke(&mut self, id: Id, extend_left: f64, extend_right: f64) -> Res<()> {
        let (Node::Text { cc, stroke }, true) = (&self.nodes[id], self.kind(id) == Kind::Text) else {
            return fail("AttributeError");
        };
        let (cc, stroke) = (cc.clone(), *stroke);
        let left = cc.fx.ok_or_else(|| "TypeError".to_string())? - extend_left;
        let top = cc.fy.ok_or_else(|| "TypeError".to_string())?;
        let height = cc.height;
        let bottom = top - height;
        let right = left + cc.width + extend_right;
        if cc.renderer.is_none() {
            return fail("AssertionError");
        }
        let spacing = height / 5.0;
        if stroke & STROKE_UNDERLINE != 0 {
            let y = bottom - spacing;
            self.emit_line(&cc.renderer, left, y, right, y)?;
        }
        if stroke & STROKE_STRIKE != 0 {
            let y = (top + bottom) / 2.0;
            self.emit_line(&cc.renderer, left, y, right, y)?;
        }
        if stroke & STROKE_OVERLINE != 0 {
            let y = top + spacing;
            self.emit_line(&cc.renderer, left, y, right, y)?;
        }
        Ok(())
    }

    fn render(&mut self, id: Id) -> Res<()> {
        match self.kind(id) {
            Kind::Glue | Kind::Empty => Ok(()),
            Kind::Text => {
                let cc = self.cc(id).expect("cc").clone();
                let top = cc.fy.ok_or_else(|| "TypeError".to_string())?;
                let left = cc.fx.ok_or_else(|| "TypeError".to_string())?;
                self.emit_render(&cc.renderer, left, top - cc.height, left + cc.width, top)
            }
            Kind::Fraction => {
                let Node::Fraction { top, bottom, stacking, cc } = &self.nodes[id] else {
                    unreachable!()
                };
                let (top, bottom, stacking, renderer) = (*top, *bottom, *stacking, cc.renderer.clone());
                self.render(top)?;
                self.render(bottom)?;
                if stacking == STACK_OVER {
                    return Ok(());
                }
                let (x, y) = self.final_location(id)?;
                let tw = self.total_width(id)?;
                let th = self.total_height(id)?;
                let nil = || "TypeError".to_string();
                let (x, y) = (x.ok_or_else(nil)?, y.ok_or_else(nil)?);
                let (x1, y1, x2, y2);
                if stacking == STACK_LINE {
                    x1 = x;
                    x2 = x + tw;
                    y1 = y - th / 2.0;
                    y2 = y1;
                } else {
                    let delta = py_min(tw, th) / 2.0;
                    let cx = x + self.total_width(top)?;
                    let cy = y - self.total_height(top)?;
                    x1 = cx - delta;
                    y1 = cy - delta;
                    x2 = cx + delta;
                    y2 = cy + delta;
                }
                self.emit_line(&renderer, x1, y1, x2, y2)
            }
            Kind::Rigid => {
                let Node::Rigid { cells, .. } = &self.nodes[id] else {
                    unreachable!()
                };
                let cells = cells.clone();
                self.render_cells(&cells)?;
                self.render_text_strokes(&cells)
            }
            Kind::Line => {
                let Node::Line { cells, .. } = &self.nodes[id] else {
                    unreachable!()
                };
                let cells: Vec<Id> = cells.iter().map(|c| c.cell).collect();
                self.render_cells(&cells)?;
                self.render_text_strokes(&cells)
            }
            Kind::Para | Kind::Col | Kind::Lay => {
                if !self.is_placed(id) {
                    return fail("LayoutError");
                }
                let renderer = self.cont(id).and_then(|c| c.renderer.clone());
                if renderer.is_some() {
                    let (x, y) = self.final_location(id)?;
                    let (x, y) = (x.unwrap_or_default(), y.unwrap_or_default());
                    let bottom = y - self.total_height(id)?;
                    let right = x + self.total_width(id)?;
                    self.emit_render(&renderer, x, bottom, right, y)?;
                }
                for child in self.children(id) {
                    self.render(child)?;
                }
                Ok(())
            }
        }
    }

    fn children(&self, id: Id) -> Vec<Id> {
        match &self.nodes[id] {
            Node::Para(p) => p.lines.clone(),
            Node::Col(c) => c.paras.clone(),
            Node::Lay(l) => l.cols.clone(),
            _ => vec![],
        }
    }

    // ------------------------------------------------------------- cells

    fn can_grow(&self, id: Id) -> bool {
        matches!(&self.nodes[id], Node::Glue { width, max_width, .. } if max_width.is_none_or(|m| *width < m))
    }

    fn resize(&mut self, id: Id, w: f64) {
        if let Node::Glue { width, min_width, max_width, .. } = &mut self.nodes[id] {
            let w = match max_width {
                Some(m) => py_min(*m, w),
                None => w,
            };
            *width = py_max(w, *min_width);
        }
    }

    fn normalize_cells(&mut self, cells: &[Id]) -> Res<Vec<Id>> {
        let mut content: Vec<Id> = Vec::new();
        let mut prev: Option<Id> = None;
        for (index, original) in cells.iter().enumerate() {
            let mut cell = *original;
            if self.is_content(cell) {
                if prev.is_some_and(|p| self.is_content(p)) {
                    return fail("LayoutError");
                }
            } else if self.glue_is(cell, GK::Nbsp) {
                let useless = match cells.get(index + 1) {
                    None => true,
                    Some(peek) => !prev.is_some_and(|p| self.is_no_break(p)) || !self.is_no_break(*peek),
                };
                if useless {
                    cell = self.to_space(cell)?;
                    let mut i = content.len();
                    while i > 0 {
                        let c = content[i - 1];
                        if !self.glue_is(c, GK::Nbsp) {
                            break;
                        }
                        content[i - 1] = self.to_space(c)?;
                        i -= 1;
                    }
                }
            }
            prev = Some(cell);
            content.push(cell);
        }
        while content.last().is_some_and(|c| self.is_glue(*c)) {
            content.pop();
        }
        Ok(content)
    }

    fn group_non_breakable(&mut self, cells: &[Id]) -> Vec<Id> {
        let count = cells.len();
        let mut out = Vec::new();
        let mut index = 0;
        while index < count {
            let cell = cells[index];
            if self.is_no_break(cell) {
                let start = index;
                index += 1;
                let mut broke = false;
                while index < count {
                    if !self.is_no_break(cells[index]) {
                        self.append_rigid(&mut out, &cells[start..index]);
                        broke = true;
                        break;
                    }
                    index += 1;
                }
                if broke {
                    continue;
                }
                self.append_rigid(&mut out, &cells[start..index]);
            } else {
                out.push(cell);
            }
            index += 1;
        }
        out
    }

    fn append_rigid(&mut self, out: &mut Vec<Id>, run: &[Id]) {
        if run.len() > 1 {
            let id = self.push(Node::Rigid { cc: Cc::new(0.0, 0.0, 0, None), cells: run.to_vec() });
            out.push(id);
        } else {
            out.push(run[0]);
        }
    }

    fn growable(&self, cells: &[Id]) -> Vec<Id> {
        let mut out = Vec::new();
        for c in cells {
            if self.is_glue(*c) && self.can_grow(*c) {
                out.push(*c);
            } else if let Node::Rigid { cells, .. } = &self.nodes[*c] {
                out.extend(cells.iter().filter(|g| self.is_glue(**g) && self.can_grow(**g)));
            }
        }
        out
    }

    fn content_width_of(&self, cells: &[Id]) -> Res<f64> {
        let mut sum = 0.0;
        for c in cells {
            sum += self.total_width(*c)?;
        }
        Ok(sum)
    }

    // ------------------------------------------------------------- lines

    fn line_push(&mut self, line: Id, cell: Id, offset: f64, locked: bool) {
        if let Node::Line { cells, .. } = &mut self.nodes[line] {
            cells.push(LineCell { cell, offset, locked });
        }
    }

    fn line_state(&self, line: Id) -> Res<(LK, f64, f64, usize)> {
        match &self.nodes[line] {
            Node::Line { kind, cc, offset, cells, .. } => Ok((*kind, cc.width, *offset, cells.len())),
            _ => fail("AttributeError"),
        }
    }

    fn set_offset(&mut self, line: Id, value: f64) {
        if let Node::Line { offset, .. } = &mut self.nodes[line] {
            *offset = value;
        }
    }

    fn line_append(&mut self, line: Id, cell: Id) -> Res<i64> {
        let (kind, line_width, cur, count) = self.line_state(line)?;
        if matches!(kind, LK::Center | LK::Right) {
            let cell = if self.glue_is(cell, GK::Tab) { self.to_space(cell)? } else { cell };
            let width = self.total_width(cell)?;
            if cur + width < line_width {
                self.line_push(line, cell, cur, false);
                self.set_offset(line, cur + width);
                return Ok(SUCCESS);
            }
            if count == 0 {
                self.line_push(line, cell, 0.0, false);
                return Ok(FORCED);
            }
            return Ok(FAIL);
        }
        let width = self.total_width(cell)?;
        if cur + width <= line_width {
            self.line_push(line, cell, cur, false);
            self.set_offset(line, cur + width);
            return Ok(SUCCESS);
        }
        if count == 0 {
            self.line_push(line, cell, 0.0, false);
            return Ok(FORCED);
        }
        Ok(FAIL)
    }

    fn line_append_with_tab(&mut self, line: Id, cell: Id, tab: Id) -> Res<i64> {
        let (kind, line_width, pos, _) = self.line_state(line)?;
        if matches!(kind, LK::Center | LK::Right) {
            return fail("NotImplementedError");
        }
        let width = self.total_width(cell)?;
        if pos + width > line_width {
            return Ok(FAIL);
        }
        let (left_pos, center_pos, right_pos) = (pos, pos + width / 2.0, pos + width);
        let stop = {
            let Node::Line { tabs, .. } = &self.nodes[line] else {
                unreachable!()
            };
            tabs.iter().copied().find(|(p, k)| match *k {
                TAB_LEFT => *p > left_pos,
                TAB_CENTER => *p > center_pos,
                TAB_RIGHT => *p > right_pos,
                _ => false,
            })
        };
        let Some((tab_pos, tab_kind)) = stop else {
            let pos0 = pos;
            let space = self.to_space(tab)?;
            let pos1 = pos0 + self.total_width(space)?;
            if pos1 + width <= line_width {
                self.line_push(line, space, pos0, false);
                self.line_push(line, cell, pos1, false);
                self.set_offset(line, pos1 + width);
                return Ok(SUCCESS);
            }
            return Ok(FAIL);
        };
        match tab_kind {
            TAB_LEFT => {
                if tab_pos + width <= line_width {
                    self.line_push(line, cell, tab_pos, true);
                    self.set_offset(line, tab_pos + width);
                    return Ok(SUCCESS);
                }
                Ok(FAIL)
            }
            TAB_CENTER => {
                let width2 = width / 2.0;
                if pos + width2 > tab_pos {
                    return self.line_append(line, cell);
                }
                if tab_pos + width2 <= line_width {
                    self.line_push(line, cell, tab_pos - width2, true);
                    self.set_offset(line, tab_pos + width2);
                    return Ok(SUCCESS);
                }
                Ok(FAIL)
            }
            _ => {
                let end = pos + width;
                if end > line_width {
                    return Ok(FAIL);
                }
                if end > tab_pos {
                    return self.line_append(line, cell);
                }
                self.line_push(line, cell, tab_pos - width, true);
                self.set_offset(line, tab_pos);
                Ok(SUCCESS)
            }
        }
    }

    fn line_cells(&self, line: Id) -> Vec<LineCell> {
        match &self.nodes[line] {
            Node::Line { cells, .. } => cells.clone(),
            _ => vec![],
        }
    }

    fn flatten(&self, line: Id) -> Vec<Id> {
        let mut out = Vec::new();
        for lc in self.line_cells(line) {
            match &self.nodes[lc.cell] {
                Node::Rigid { cells, .. } => out.extend(cells.iter().copied()),
                _ => out.push(lc.cell),
            }
        }
        out
    }

    fn remove_line_breaking_space(&mut self, line: Id) -> bool {
        let last = self.line_cells(line).last().map(|c| c.cell);
        if last.is_some_and(|c| self.glue_is(c, GK::Space)) {
            if let Node::Line { cells, .. } = &mut self.nodes[line] {
                cells.pop();
            }
            return true;
        }
        false
    }

    fn distribute(&mut self, line: Id) -> Res<()> {
        if !matches!(&self.nodes[line], Node::Line { kind: LK::Justified, .. }) {
            return fail("AttributeError");
        }
        let cells = self.line_cells(line);
        let mut last_locked = 0;
        let mut index = cells.len() as i64 - 1;
        while index > 0 {
            if cells[index as usize].locked {
                last_locked = index as usize;
                break;
            }
            index -= 1;
        }
        if last_locked == cells.len() {
            return Ok(());
        }
        let (_, line_width, _, _) = self.line_state(line)?;
        let anchor = cells[last_locked];
        let available = line_width - (anchor.offset + self.total_width(anchor.cell)?);
        let sub: Vec<Id> = cells[last_locked + 1..].iter().map(|c| c.cell).collect();
        let mut modified = false;
        loop {
            let growable = self.growable(&sub);
            if growable.is_empty() {
                break;
            }
            let space = available - self.content_width_of(&sub)?;
            if space <= 1e-9 {
                break;
            }
            let delta = space / growable.len() as f64;
            for g in growable {
                let w = self.total_width(g)? + delta;
                self.resize(g, w);
            }
            modified = true;
        }
        if modified {
            self.update_offsets(line, last_locked + 1)?;
        }
        Ok(())
    }

    fn update_offsets(&mut self, line: Id, index: usize) -> Res<()> {
        let cells = self.line_cells(line);
        let count = cells.len();
        if count == 0 || index > count {
            return Ok(());
        }
        let last = cells[index - 1];
        let mut offset = last.offset + self.total_width(last.cell)?;
        let mut updated = cells.clone();
        for slot in updated.iter_mut().take(count).skip(index) {
            let cell = slot.cell;
            *slot = LineCell { cell, offset, locked: false };
            offset += self.total_width(cell)?;
        }
        if let Node::Line { cells, .. } = &mut self.nodes[line] {
            *cells = updated;
        }
        Ok(())
    }

    // -------------------------------------------------------- paragraphs

    fn para(&self, id: Id) -> Res<&Para> {
        match &self.nodes[id] {
            Node::Para(p) => Ok(p),
            _ => fail("AttributeError"),
        }
    }

    fn para_mut(&mut self, id: Id) -> Res<&mut Para> {
        match &mut self.nodes[id] {
            Node::Para(p) => Ok(p),
            _ => fail("AttributeError"),
        }
    }

    fn line_width_of(&self, id: Id, first: bool) -> Res<f64> {
        let p = self.para(id)?;
        let mut indent = p.indent[2];
        indent += if first { p.indent[0] } else { p.indent[1] };
        Ok(p.c.cw.unwrap_or(0.0) - indent)
    }

    fn set_total_width(&mut self, id: Id, width: f64) -> Res<()> {
        match &mut self.nodes[id] {
            Node::Empty { width: w, .. } => {
                *w = width;
                Ok(())
            }
            Node::Para(p) => {
                p.c.cw = Some(width - p.c.margins[3] - p.c.margins[1]);
                if p.c.cw.unwrap_or_default() < 1e-6 {
                    return fail("LayoutError");
                }
                Ok(())
            }
            _ => fail("AttributeError"),
        }
    }

    fn new_line(&mut self, pid: Id, width: f64, first: bool) -> Res<Id> {
        let p = self.para(pid)?;
        let (align, indent, tabs) = (p.align, if first { p.indent[0] } else { p.indent[1] }, p.tabs.clone());
        let (kind, tabs) = match align {
            1 | 4 => (if align == 1 { LK::Left } else { LK::Justified }, shift_tab_stops(&tabs, -indent, width)),
            2 => (LK::Right, vec![]),
            3 => (LK::Center, vec![]),
            _ => return fail("LayoutError"),
        };
        Ok(self.push(Node::Line { cc: Cc::new(width, 0.0, 0, None), kind, cells: vec![], offset: 0.0, tabs }))
    }

    fn distribute_content(&mut self, pid: Id, height: Option<f64>) -> Res<Option<Id>> {
        let raw = self.para(pid)?.cells.clone();
        let normalized = self.normalize_cells(&raw)?;
        let cells = self.group_non_breakable(&normalized);
        self.para_mut(pid)?.cells.clear();
        let align = self.para(pid)?.align;
        let ls = self.para(pid)?.ls;
        let margins = self.para(pid)?.c.margins;
        let count = cells.len();
        let mut index = 0;
        let mut first = true;
        let mut paragraph_height = margins[0] + margins[2];
        while index < count {
            let undo = index;
            let width = self.line_width_of(pid, first)?;
            let line = self.new_line(pid, width, first)?;
            let has_tab_support = matches!(self.line_state(line)?.0, LK::Left | LK::Justified);
            while index < count {
                let cell = cells[index];
                let state;
                if self.glue_is(cell, GK::Tab) && has_tab_support {
                    let Some(next) = cells.get(index + 1) else {
                        return fail("IndexError");
                    };
                    state = self.line_append_with_tab(line, *next, cell)?;
                    if state == SUCCESS {
                        index += 1;
                    } else if self.line_cells(line).is_empty() {
                        index += 1;
                    }
                } else {
                    state = self.line_append(line, cell)?;
                }
                if state == SUCCESS {
                    index += 1;
                } else if state == FAIL {
                    break;
                } else if state == FORCED {
                    index += 1;
                    break;
                }
            }
            if self.line_cells(line).is_empty() {
                continue;
            }
            self.remove_line_breaking_space(line);
            if index < count && self.glue_is(cells[index], GK::Space) {
                index += 1;
            }
            let line_height = self.total_height(line)?;
            if height.is_some_and(|h| paragraph_height + line_height > h) {
                index = undo;
                break;
            }
            first = false;
            self.para_mut(pid)?.lines.push(line);
            paragraph_height += leading(line_height, ls);
        }
        let not_all = index < count;
        if align == 4 {
            let lines = self.para(pid)?.lines.clone();
            let end = if not_all { lines.len() } else { lines.len().saturating_sub(1) };
            for line in &lines[..end] {
                self.distribute(*line)?;
            }
        }
        let content_height = self.calculate_content_height(pid)?;
        self.para_mut(pid)?.c.ch = Some(content_height);
        if not_all {
            return Ok(Some(self.new_paragraph(pid, &cells[index..], first)?));
        }
        Ok(None)
    }

    fn calculate_content_height(&mut self, pid: Id) -> Res<f64> {
        let (lines, ls) = {
            let p = self.para(pid)?;
            (p.lines.clone(), p.ls)
        };
        let mut height = 0.0;
        if let Some((last, rest)) = lines.split_last() {
            for line in rest {
                height += leading(self.total_height(*line)?, ls);
            }
            let last_height = self.total_height(*last)?;
            self.para_mut(pid)?.last = leading(last_height, ls) - last_height;
            height += last_height;
        }
        Ok(height)
    }

    fn new_paragraph(&mut self, pid: Id, cells: &[Id], first: bool) -> Res<Id> {
        let p = self.para(pid)?;
        let indent_first = if first { p.indent[0] } else { p.indent[1] };
        let node = Para {
            c: Cont { fx: None, fy: None, cw: p.c.cw, ch: None, margins: p.c.margins, renderer: p.c.renderer.clone() },
            align: p.align,
            indent: [indent_first, p.indent[1], p.indent[2]],
            ls: p.ls,
            tabs: p.tabs.clone(),
            cells: cells.to_vec(),
            lines: vec![],
            last: 0.0,
        };
        Ok(self.push(Node::Para(node)))
    }

    // ----------------------------------------------------------- columns

    fn column_append_paragraphs(&mut self, col: Id, paragraphs: &[Id]) -> Res<Vec<Id>> {
        let mut remainder: Vec<Id> = Vec::new();
        for p in paragraphs {
            if !remainder.is_empty() {
                remainder.push(*p);
                continue;
            }
            let cw = self.content_width(col)?.ok_or_else(|| "TypeError".to_string())?;
            self.set_total_width(*p, cw)?;
            let flex = match &self.nodes[col] {
                Node::Col(c) => c.c.ch.is_none(),
                _ => return fail("AttributeError"),
            };
            let height = if flex {
                None
            } else {
                let max = match &self.nodes[col] {
                    Node::Col(c) => c.c.ch.unwrap_or_default(),
                    _ => unreachable!(),
                };
                Some(max - self.used_content_height(col)?)
            };
            let rest = match self.kind(*p) {
                Kind::Empty => None,
                Kind::Para => self.distribute_content(*p, height)?,
                _ => return fail("AttributeError"),
            };
            if let Node::Col(c) = &mut self.nodes[col] {
                c.paras.push(*p);
            }
            if let Some(r) = rest {
                remainder.push(r);
            }
        }
        Ok(remainder)
    }

    fn clone_empty(&mut self, col: Id) -> Res<Id> {
        let Node::Col(c) = &self.nodes[col] else {
            return fail("AttributeError");
        };
        let (gutter, margins, renderer) = (c.gutter, c.c.margins, c.c.renderer.clone());
        let width = self.content_width(col)?;
        let height = self.content_height(col)?;
        Ok(self.push(Node::Col(Col {
            c: Cont { fx: None, fy: None, cw: width, ch: height, margins, renderer },
            gutter,
            paras: vec![],
        })))
    }

    fn layout_new_column(&mut self, lay: Id) -> Res<Id> {
        let last = match &self.nodes[lay] {
            Node::Lay(l) => l.cols.last().copied(),
            _ => return fail("AttributeError"),
        };
        let Some(last) = last else {
            return fail("LayoutError");
        };
        let empty = self.clone_empty(last)?;
        if let Node::Lay(l) = &mut self.nodes[lay] {
            l.cols.push(empty);
        }
        Ok(empty)
    }

    fn layout_append_paragraphs(&mut self, lay: Id, paragraphs: &[Id]) -> Res<()> {
        let mut remainder = paragraphs.to_vec();
        loop {
            let (cur, cols) = match &self.nodes[lay] {
                Node::Lay(l) => (l.cur, l.cols.clone()),
                _ => return fail("AttributeError"),
            };
            if cur as usize >= cols.len() {
                break;
            }
            remainder = self.column_append_paragraphs(cols[cur as usize], &remainder)?;
            if remainder.is_empty() {
                return Ok(());
            }
            if let Node::Lay(l) = &mut self.nodes[lay] {
                l.cur += 1;
            }
        }
        while !remainder.is_empty() {
            let column = self.layout_new_column(lay)?;
            let cur = match &mut self.nodes[lay] {
                Node::Lay(l) => {
                    l.cur = l.cols.len() as i64 - 1;
                    l.cur
                }
                _ => unreachable!(),
            };
            remainder = self.column_append_paragraphs(column, &remainder)?;
            if cur > 100 {
                return fail("LayoutError");
            }
        }
        Ok(())
    }
}

// ----------------------------------------------------------------- ops

impl World {
    fn conv(&self, v: &Value) -> Res<Arg> {
        Ok(match v {
            Value::Null => Arg::Null,
            Value::Bool(b) => Arg::Num(*b as i64 as f64),
            Value::Number(n) => Arg::Num(n.as_f64().unwrap_or_default()),
            Value::String(s) => Arg::Str(s.clone()),
            Value::Array(items) => Arg::List(items.iter().map(|i| self.conv(i)).collect::<Res<_>>()?),
            Value::Object(o) => {
                if let Some(n) = o.get("ref") {
                    Arg::Ref(self.lookup(n.as_str().unwrap_or_default())?)
                } else if let Some(n) = o.get("rect") {
                    Arg::Rect(n.as_str().unwrap_or_default().to_string())
                } else if let Some(n) = o.get("stroke") {
                    Arg::Stroke(n.as_str().unwrap_or_default().to_string())
                } else {
                    let t = o.get("tab").and_then(Value::as_array).expect("tab");
                    let kind = t[1].as_f64().unwrap_or_default();
                    if kind.fract() != 0.0 || !(0.0..=2.0).contains(&kind) {
                        return fail("ValueError");
                    }
                    Arg::Tab(t[0].as_f64().unwrap_or_default(), kind as i64)
                }
            }
        })
    }

    fn conv_all(&self, items: &[Value]) -> Res<Vec<Arg>> {
        items.iter().map(|i| self.conv(i)).collect()
    }

    fn run_op(&mut self, op: &Value) -> Res<Value> {
        let op = op.as_array().expect("op");
        let kind = op[0].as_str().expect("op kind");
        match kind {
            "new" => {
                let args = self.conv_all(&op[3..])?;
                let id = self.construct(op[2].as_str().expect("class"), &args)?;
                self.names.insert(op[1].as_str().expect("name").to_string(), id);
                Ok(Value::Null)
            }
            "str2cells" => self.str2cells(op),
            "call" => {
                let id = self.lookup(op[2].as_str().expect("id"))?;
                let args = self.conv_all(&op[4..])?;
                let ret = self.call(id, op[3].as_str().expect("method"), &args)?;
                self.finish(op[1].as_str(), ret)
            }
            "fn" => {
                let args = self.conv_all(&op[3..])?;
                let ret = self.module_fn(op[2].as_str().expect("fn"), &args)?;
                self.finish(op[1].as_str(), ret)
            }
            "set" => {
                let id = self.lookup(op[1].as_str().expect("id"))?;
                let value = self.conv(&op[3])?;
                self.set_attr(id, op[2].as_str().expect("attr"), &value)?;
                Ok(Value::Null)
            }
            "log" => Ok(json!(self.log)),
            "iter" => {
                let id = self.lookup(op[1].as_str().expect("id"))?;
                let items = self.iterate(id)?;
                Ok(Value::Array(items.iter().map(|i| self.describe(*i)).collect()))
            }
            "lines2str" => {
                let id = self.lookup(op[1].as_str().expect("id"))?;
                let p = self.para(id)?;
                let mut out = Vec::new();
                for line in p.lines.clone() {
                    let mut s = String::new();
                    for c in self.flatten(line) {
                        s.push(match &self.nodes[c] {
                            Node::Text { .. } => 't',
                            Node::Fraction { .. } => 'f',
                            Node::Glue { kind: GK::Space, .. } => ' ',
                            Node::Glue { kind: GK::Nbsp, .. } => '~',
                            Node::Glue { kind: GK::Tab, .. } => '#',
                            _ => return fail("KeyError"),
                        });
                    }
                    out.push(s);
                }
                Ok(json!(out))
            }
            "line_boxes" => {
                let id = self.lookup(op[1].as_str().expect("id"))?;
                let mut out = Vec::new();
                for line in self.para(id)?.lines.clone() {
                    let (x, y) = self.final_location(line)?;
                    out.push(json!([x, y, self.total_width(line)?, self.total_height(line)?]));
                }
                Ok(json!(out))
            }
            other => panic!("unknown layout op {other}"),
        }
    }

    fn finish(&mut self, out: Option<&str>, ret: Ret) -> Res<Value> {
        match ret {
            Ret::V(v) => Ok(v),
            Ret::Obj(id) => {
                if let Some(n) = out {
                    self.names.insert(n.to_string(), id);
                }
                Ok(self.describe(id))
            }
            Ret::Objs(ids) => {
                if let Some(n) = out {
                    for (i, id) in ids.iter().enumerate() {
                        self.names.insert(format!("{n}{i}"), *id);
                    }
                }
                Ok(Value::Array(ids.iter().map(|i| self.describe(*i)).collect()))
            }
        }
    }

    fn iterate(&self, id: Id) -> Res<Vec<Id>> {
        match &self.nodes[id] {
            Node::Rigid { cells, .. } => Ok(cells.clone()),
            Node::Line { .. } => Ok(self.flatten(id)),
            Node::Para(_) | Node::Col(_) | Node::Lay(_) => Ok(self.children(id)),
            _ => fail("TypeError"),
        }
    }

    fn str2cells(&mut self, op: &[Value]) -> Res<Value> {
        let prefix = op[1].as_str().expect("prefix");
        let s = op[2].as_str().expect("cells");
        let num = |i: usize, d: f64| op.get(i).and_then(Value::as_f64).unwrap_or(d);
        let (content, space, tab) = (num(3, 3.0), num(4, 0.5), num(5, 0.0));
        if let Some(bad) = s.to_lowercase().chars().find(|c| !matches!(c, 't' | 'f' | ' ' | '~' | '#')) {
            let _ = bad;
            return fail("ValueError");
        }
        let mut ids = Vec::new();
        for c in s.to_lowercase().chars() {
            let id = match c {
                't' => self.push(Node::Text {
                    cc: Cc::new(content, 1.0, 0, Some(Renderer::Rect("Text".into()))),
                    stroke: 0,
                }),
                'f' => {
                    let half = self.push(Node::Text { cc: Cc::new(content / 2.0, 1.0, 0, None), stroke: 0 });
                    self.new_fraction(half, half, STACK_SLANTED, 0, Some(Renderer::Rect("Fraction".into())))?
                }
                ' ' => self.new_glue(GK::Space, space, None, None),
                '~' => self.new_glue(GK::Nbsp, space, None, None),
                _ => self.new_glue(GK::Tab, tab, None, None),
            };
            ids.push(id);
        }
        for (i, id) in ids.iter().enumerate() {
            self.names.insert(format!("{prefix}{i}"), *id);
        }
        Ok(json!(ids.len()))
    }

    fn new_fraction(&mut self, top: Id, bottom: Id, stacking: i64, valign: i64, r: Option<Renderer>) -> Res<Id> {
        let (tw, th) = (self.total_width(top)?, self.total_height(top)?);
        let (bw, bh) = (self.total_width(bottom)?, self.total_height(bottom)?);
        let (width, height) = if stacking == STACK_SLANTED {
            (tw + bw, th + bh)
        } else {
            (py_max(tw, bw), HEIGHT_SCALE * (th + bh))
        };
        Ok(self.push(Node::Fraction { cc: Cc::new(width, height, valign, r), top, bottom, stacking }))
    }

    fn construct(&mut self, class: &str, a: &[Arg]) -> Res<Id> {
        let line = |this: &mut Self, kind: LK, a: &[Arg]| -> Res<Id> {
            let width = rf(a, 0)?;
            let tabs = match (kind, a.get(1)) {
                (LK::Left | LK::Justified, Some(t)) => t.tabs()?,
                _ => vec![],
            };
            Ok(this.push(Node::Line { cc: Cc::new(width, 0.0, 0, None), kind, cells: vec![], offset: 0.0, tabs }))
        };
        match class {
            "Text" => {
                let (width, height) = (rf(a, 0)?, rf(a, 1)?);
                let valign = cell_align(df(a, 2, 0.0)?)?;
                let stroke = df(a, 3, 0.0)? as i64;
                Ok(self.push(Node::Text { cc: Cc::new(width, height, valign, od(a, 4)?), stroke }))
            }
            "Fraction" => {
                let (top, bottom) = (req(a, 0)?.id()?, req(a, 1)?.id()?);
                let stacking = df(a, 2, 0.0)? as i64;
                let valign = cell_align(df(a, 3, 0.0)?)?;
                self.new_fraction(top, bottom, stacking, valign, od(a, 4)?)
            }
            "Space" | "NonBreakingSpace" | "Tabulator" => {
                let kind = match class {
                    "Space" => GK::Space,
                    "NonBreakingSpace" => GK::Nbsp,
                    _ => GK::Tab,
                };
                Ok(self.new_glue(kind, rf(a, 0)?, of(a, 1)?, of(a, 2)?))
            }
            "RigidConnection" => {
                let cells = match a.first() {
                    None | Some(Arg::Null) => vec![],
                    Some(l) => l.ids()?,
                };
                let valign = cell_align(df(a, 1, 0.0)?)?;
                Ok(self.push(Node::Rigid { cc: Cc::new(0.0, 0.0, valign, None), cells }))
            }
            "LeftLine" => line(self, LK::Left, a),
            "JustifiedLine" => line(self, LK::Justified, a),
            "CenterLine" => line(self, LK::Center, a),
            "RightLine" => line(self, LK::Right, a),
            "Paragraph" => {
                let indent = match a.get(2) {
                    None => vec![0.0; 3],
                    Some(i) => i.nums()?,
                };
                if indent.len() != 3 {
                    return fail("ValueError");
                }
                let tabs = match a.get(5) {
                    None => vec![],
                    Some(t) => t.tabs()?,
                };
                Ok(self.push(Node::Para(Para {
                    c: Cont { fx: None, fy: None, cw: of(a, 0)?, ch: None, margins: margins_of(a, 4)?, renderer: od(a, 6)? },
                    align: df(a, 1, 1.0)? as i64,
                    indent: [indent[0], indent[1], indent[2]],
                    ls: df(a, 3, 1.0)?,
                    tabs,
                    cells: vec![],
                    lines: vec![],
                    last: 0.0,
                })))
            }
            "Column" => Ok(self.push(Node::Col(Col {
                c: Cont { fx: None, fy: None, cw: of(a, 0)?, ch: of(a, 1)?, margins: margins_of(a, 3)?, renderer: od(a, 4)? },
                gutter: df(a, 2, 0.0)?,
                paras: vec![],
            }))),
            "Layout" => {
                let width = of(a, 0)?;
                Ok(self.push(Node::Lay(Lay {
                    c: Cont { fx: None, fy: None, cw: width, ch: of(a, 1)?, margins: margins_of(a, 2)?, renderer: od(a, 3)? },
                    ref_width: width,
                    cur: 0,
                    cols: vec![],
                })))
            }
            "EmptyParagraph" => {
                let cap = rf(a, 0)?;
                let ls = df(a, 1, 1.0)?;
                Ok(self.push(Node::Empty { height: cap, width: 0.0, last: leading(cap, ls) - cap }))
            }
            _ => fail("KeyError"),
        }
    }

    fn set_attr(&mut self, id: Id, attr: &str, v: &Arg) -> Res<()> {
        match attr {
            "renderer" => {
                let r = v.renderer()?;
                match self.cc_mut(id) {
                    Some(cc) => cc.renderer = r,
                    None => match self.cont_mut(id) {
                        Some(c) => c.renderer = r,
                        None => return fail("AttributeError"),
                    },
                }
                Ok(())
            }
            "valign" => match self.cc_mut(id) {
                Some(cc) => {
                    cc.valign = v.num()? as i64;
                    Ok(())
                }
                None => fail("AttributeError"),
            },
            "stroke" => match &mut self.nodes[id] {
                Node::Text { stroke, .. } => {
                    *stroke = v.num()? as i64;
                    Ok(())
                }
                _ => fail("AttributeError"),
            },
            _ => fail("AttributeError"),
        }
    }

    fn module_fn(&mut self, name: &str, a: &[Arg]) -> Res<Ret> {
        match name {
            "resolve_margins" => match a.first() {
                Some(Arg::Null) | None => val(json!([0, 0, 0, 0])),
                Some(m) => val(json!(resolve_margins(&m.nums()?))),
            },
            "insert_location" => {
                let (x, y) = insert_location(rf(a, 0)?, rf(a, 1)?, rf(a, 2)?);
                val(json!([x, y]))
            }
            "shift_tab_stops" => {
                let tabs = req(a, 0)?.list()?;
                let tabs = Arg::List(tabs.iter().map(|t| match t {
                    Arg::Tab(p, k) => Arg::Tab(*p, *k),
                    _ => Arg::Null,
                }).collect()).tabs()?;
                let out: Vec<Value> = shift_tab_stops(&tabs, rf(a, 1)?, rf(a, 2)?)
                    .iter()
                    .map(|(p, k)| json!([p, k]))
                    .collect();
                val(Value::Array(out))
            }
            "leading" => val(json!(leading(rf(a, 0)?, df(a, 1, 1.0)?))),
            "normalize_cells" => Ok(Ret::Objs(self.normalize_cells(&req(a, 0)?.ids()?)?)),
            "group_non_breakable_cells" => Ok(Ret::Objs(self.group_non_breakable(&req(a, 0)?.ids()?))),
            "render_cells" => {
                self.render_cells(&req(a, 0)?.ids()?)?;
                null()
            }
            "render_text_strokes" => {
                self.render_text_strokes(&req(a, 0)?.ids()?)?;
                null()
            }
            "linear_placing" => {
                self.linear_placing(&req(a, 0)?.ids()?, rf(a, 1)?, rf(a, 2)?)?;
                null()
            }
            "content_width" => val(json!(self.content_width_of(&req(a, 0)?.ids()?)?)),
            "growable_cells" => Ok(Ret::Objs(self.growable(&req(a, 0)?.ids()?))),
            "vertical_cell_shift" => val(json!(self.vertical_cell_shift(req(a, 0)?.id()?, rf(a, 1)?)?)),
            "lorem_ipsum" => {
                let words: Vec<&str> = LOREM_IPSUM.split_whitespace().collect();
                let n = rf(a, 0)? as usize;
                val(json!((0..n).map(|i| words[i % words.len()]).collect::<Vec<_>>()))
            }
            _ => fail("AttributeError"),
        }
    }

    fn call(&mut self, id: Id, name: &str, a: &[Arg]) -> Res<Ret> {
        let k = self.kind(id);
        let is_cc = matches!(k, Kind::Text | Kind::Fraction | Kind::Rigid | Kind::Line);
        let is_cont = matches!(k, Kind::Para | Kind::Col | Kind::Lay);
        match (name, k) {
            ("total_width", _) => val(json!(self.total_width(id)?)),
            ("total_height", _) => val(json!(self.total_height(id)?)),
            ("final_location", _) => {
                let (x, y) = self.final_location(id)?;
                val(json!([x, y]))
            }
            ("place", Kind::Lay) => {
                let (x, y, align) = (df(a, 0, 0.0)?, df(a, 1, 0.0)?, df(a, 2, 1.0)?);
                let (width, height) = (self.total_width(id)?, self.total_height(id)?);
                let (left, top) = insert_location(align, width, height);
                self.place(id, x + left, y + top)?;
                null()
            }
            ("place", _) => {
                self.place(id, rf(a, 0)?, rf(a, 1)?)?;
                null()
            }
            ("render", _) => {
                self.render(id)?;
                null()
            }
            ("bbox", _) => {
                let (x, y) = match self.final_location(id) {
                    Ok(p) => p,
                    Err(e) if e == "LayoutError" => (Some(0.0), Some(0.0)),
                    Err(e) => return Err(e),
                };
                let tw = self.total_width(id)?;
                let nil = || "TypeError".to_string();
                let x2 = x.ok_or_else(nil)? + tw;
                let th = self.total_height(id)?;
                let (x1, y1) = (x.unwrap_or_default(), y.ok_or_else(nil)?);
                let y2 = y1 - th;
                val(json!([[py_min(x1, x2), py_min(y1, y2)], [py_max(x1, x2), py_max(y1, y2)]]))
            }
            ("is_visible", _) => val(json!(self.visible(id)?)),
            ("set_final_location", _) if is_cc => {
                let (x, y) = (rf(a, 0)?, rf(a, 1)?);
                self.set_final(id, x, y);
                null()
            }
            ("valign", _) if is_cc => val(json!(self.cc(id).map(|c| c.valign))),
            ("stroke", Kind::Text) => match &self.nodes[id] {
                Node::Text { stroke, .. } => val(json!(stroke)),
                _ => unreachable!(),
            },
            ("render_stroke", Kind::Text) => {
                self.render_stroke(id, df(a, 0, 0.0)?, df(a, 1, 0.0)?)?;
                null()
            }
            // glue
            ("resize", Kind::Glue) => {
                self.resize(id, rf(a, 0)?);
                null()
            }
            ("can_shrink", Kind::Glue) => match &self.nodes[id] {
                Node::Glue { width, min_width, .. } => val(json!(*min_width < *width)),
                _ => unreachable!(),
            },
            ("can_grow", Kind::Glue) => val(json!(self.can_grow(id))),
            ("to_space", Kind::Glue) => Ok(Ret::Obj(self.to_space(id)?)),
            ("_width", Kind::Glue) | ("_min_width", Kind::Glue) | ("_max_width", Kind::Glue) => match &self.nodes[id] {
                Node::Glue { width, min_width, max_width, .. } => val(match name {
                    "_width" => json!(width),
                    "_min_width" => json!(min_width),
                    _ => json!(max_width),
                }),
                _ => unreachable!(),
            },
            ("growable_glue", Kind::Rigid) => match &self.nodes[id] {
                Node::Rigid { cells, .. } => {
                    let cells = cells.clone();
                    Ok(Ret::Objs(cells.into_iter().filter(|c| self.is_glue(*c) && self.can_grow(*c)).collect()))
                }
                _ => unreachable!(),
            },
            // lines
            ("append", Kind::Line) => val(json!(self.line_append(id, req(a, 0)?.id()?)?)),
            ("append_with_tab", Kind::Line) => {
                val(json!(self.line_append_with_tab(id, req(a, 0)?.id()?, req(a, 1)?.id()?)?))
            }
            ("has_content", Kind::Line) => val(json!(!self.line_cells(id).is_empty())),
            ("line_width", Kind::Line) => val(json!(self.line_state(id)?.1)),
            ("has_tab_support", Kind::Line) => val(json!(matches!(self.line_state(id)?.0, LK::Left | LK::Justified))),
            ("cells", Kind::Line) => Ok(Ret::Objs(self.line_cells(id).iter().map(|c| c.cell).collect())),
            ("flatten", Kind::Line) => Ok(Ret::Objs(self.flatten(id))),
            ("remove_line_breaking_space", Kind::Line) => val(json!(self.remove_line_breaking_space(id))),
            ("distribute", Kind::Line) => {
                self.distribute(id)?;
                null()
            }
            ("start_offset", Kind::Line) => val(json!(self.start_offset(id)?)),
            ("_current_offset", Kind::Line) => val(json!(self.line_state(id)?.2)),
            ("_cells", Kind::Line) => {
                let out: Vec<Value> = self
                    .line_cells(id)
                    .iter()
                    .map(|c| json!([self.describe(c.cell), c.offset, c.locked]))
                    .collect();
                val(Value::Array(out))
            }
            // paragraphs
            ("append_content", Kind::Para) => {
                let ids = req(a, 0)?.ids()?;
                self.para_mut(id)?.cells.extend(ids);
                null()
            }
            ("distribute_content", Kind::Para) => match self.distribute_content(id, of(a, 0)?)? {
                Some(p) => Ok(Ret::Obj(p)),
                None => null(),
            },
            ("distribute_content", Kind::Empty) => null(),
            ("line_width", Kind::Para) => val(json!(self.line_width_of(id, rf(a, 0)? != 0.0)?)),
            ("set_total_width", Kind::Para | Kind::Empty) => {
                self.set_total_width(id, rf(a, 0)?)?;
                null()
            }
            ("distance_to_next_paragraph", Kind::Para | Kind::Empty) => val(json!(self.distance(id)?)),
            // containers
            ("content_width", Kind::Para | Kind::Col | Kind::Lay) => val(json!(self.content_width(id)?)),
            ("content_height", Kind::Para | Kind::Col | Kind::Lay) => val(json!(self.content_height(id)?)),
            ("has_flex_height", _) if is_cont => val(json!(self.cont(id).is_some_and(|c| c.ch.is_none()))),
            ("is_placed", _) if is_cont => val(json!(self.is_placed(id))),
            ("top_margin", _) if is_cont => val(json!(self.cont(id).map(|c| c.margins[0]))),
            ("right_margin", _) if is_cont => val(json!(self.cont(id).map(|c| c.margins[1]))),
            ("bottom_margin", _) if is_cont => val(json!(self.cont(id).map(|c| c.margins[2]))),
            ("left_margin", _) if is_cont => val(json!(self.cont(id).map(|c| c.margins[3]))),
            ("clone_empty", Kind::Col) => Ok(Ret::Obj(self.clone_empty(id)?)),
            ("used_content_height", Kind::Col) => val(json!(self.used_content_height(id)?)),
            ("max_content_height", Kind::Col) => val(json!(self.cont(id).and_then(|c| c.ch))),
            ("gutter", Kind::Col) => val(json!(self.gutter(id))),
            ("has_free_space", Kind::Col) => {
                let max = self.cont(id).and_then(|c| c.ch);
                val(json!(match max {
                    None => true,
                    Some(m) => self.used_content_height(id)? < m,
                }))
            }
            ("append_paragraphs", Kind::Col) => {
                let rest = self.column_append_paragraphs(id, &req(a, 0)?.ids()?)?;
                Ok(Ret::Objs(rest))
            }
            ("__len__", Kind::Col | Kind::Lay) => val(json!(self.children(id).len())),
            ("current_column_index", Kind::Lay) => match &self.nodes[id] {
                Node::Lay(l) => val(json!(l.cur)),
                _ => unreachable!(),
            },
            ("append_column", Kind::Lay) => {
                let (reference, margins) = match &self.nodes[id] {
                    Node::Lay(l) => (l.ref_width, margins_of(a, 3)?),
                    _ => unreachable!(),
                };
                let width = match of(a, 0)? {
                    Some(w) if w != 0.0 => Some(w),
                    _ => reference,
                };
                let column = self.push(Node::Col(Col {
                    c: Cont { fx: None, fy: None, cw: width, ch: of(a, 1)?, margins, renderer: od(a, 4)? },
                    gutter: df(a, 2, 0.0)?,
                    paras: vec![],
                }));
                if let Node::Lay(l) = &mut self.nodes[id] {
                    l.cols.push(column);
                }
                Ok(Ret::Obj(column))
            }
            ("append_paragraphs", Kind::Lay) => {
                self.layout_append_paragraphs(id, &req(a, 0)?.ids()?)?;
                null()
            }
            ("next_column", Kind::Lay) => {
                if let Node::Lay(l) = &mut self.nodes[id] {
                    l.cur += 1;
                }
                let (cur, len) = match &self.nodes[id] {
                    Node::Lay(l) => (l.cur, l.cols.len()),
                    _ => unreachable!(),
                };
                if cur as usize >= len {
                    self.layout_new_column(id)?;
                }
                null()
            }
            _ => fail("AttributeError"),
        }
    }
}
