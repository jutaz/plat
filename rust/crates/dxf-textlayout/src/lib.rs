//! `ezdxf.tools.text_layout`: cells, lines, paragraphs, columns and layouts.
//!
//! Objects live in an arena (`World`) addressed by `Id`; renderers are
//! callback objects (`ContentRenderer`). Python quirks are kept: a forced
//! (oversize) append does not advance the line offset, `Layout.content_width`
//! may be `None`, `Column.clone_empty` fixes the height of a flexible column.

use dxf_math::Matrix44;
use serde_json::{json, Value};
use std::collections::HashMap;

pub mod api;
pub mod bidi;
pub mod cjk;
pub mod estimate;
pub mod script;
mod util;
pub use util::fail;

pub type Id = usize;
pub type Res<T> = Result<T, String>;

const LEADING: f64 = 1.667;
const HEIGHT_SCALE: f64 = 1.2;
const LOREM_IPSUM: &str = "Lorem ipsum dolor sit amet, consetetur sadipscing elitr, sed \
diam nonumy eirmod tempor invidunt ut labore et dolore magna aliquyam erat, sed \
diam voluptua. At vero eos et accusam et justo duo dolores et ea rebum. Stet \
clita kasd gubergren, no sea takimata sanctus est Lorem ipsum dolor sit amet.";

const FAIL: i64 = 0;
const SUCCESS: i64 = 1;
const FORCED: i64 = 2;

pub const ALIGN_TOP: i64 = 2;
pub const ALIGN_CENTER: i64 = 1;
pub const STACK_OVER: i64 = 0;
pub const STACK_LINE: i64 = 1;
pub const STACK_SLANTED: i64 = 2;
pub const STROKE_UNDERLINE: i64 = 1;
pub const STROKE_STRIKE: i64 = 2;
pub const STROKE_OVERLINE: i64 = 4;
pub const STROKE_CONTINUE: i64 = 8;
pub const TAB_LEFT: i64 = 0;
pub const TAB_RIGHT: i64 = 1;
pub const TAB_CENTER: i64 = 2;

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
// ------------------------------------------------------------------ model

/// Callback renderer (`ContentRenderer`): `render` draws the box content,
/// `line` draws strokes and fraction dividers. `m` is the optional
/// transformation matrix passed through `render`.
pub trait ContentRenderer {
    fn render(&mut self, left: f64, bottom: f64, right: f64, top: f64, m: Option<&Matrix44>) -> Res<()>;
    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, m: Option<&Matrix44>) -> Res<()>;
}

pub type Renderer = std::rc::Rc<std::cell::RefCell<dyn ContentRenderer>>;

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
    BidiControl,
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

#[derive(Clone, Copy)]
struct LeafInfo {
    id: Id,
    level: BidiLevelVal,
    is_ws: bool,
    is_tab_sep: bool,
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

fn cell_align(v: f64) -> Res<i64> {
    if v.fract() == 0.0 && (0.0..=2.0).contains(&v) {
        Ok(v as i64)
    } else {
        fail("ValueError")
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BidiLevelVal {
    Int(i32),
    Float(f64),
    Invalid,
}

impl BidiLevelVal {
    fn numeric(self) -> Option<f64> {
        match self {
            BidiLevelVal::Int(v) => Some(v as f64),
            BidiLevelVal::Float(v) => Some(v),
            BidiLevelVal::Invalid => None,
        }
    }

    fn is_int(self) -> bool {
        matches!(self, BidiLevelVal::Int(_))
    }

    fn as_int(self) -> Option<i32> {
        match self {
            BidiLevelVal::Int(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct World {
    nodes: Vec<Node>,
    pub(crate) names: HashMap<String, Id>,
    pub(crate) log: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    cell_bidi_level: HashMap<Id, BidiLevelVal>,
    cell_bidi_ws: HashMap<Id, bool>,
    para_base_bidi: HashMap<Id, i32>,
    para_base_bidi_shadow: HashMap<Id, BidiLevelVal>,
    line_base_bidi: HashMap<Id, i32>,
    line_has_bidi_cells: HashMap<Id, bool>,
    glue_is_tab: HashMap<Id, bool>,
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
            Node::Glue { kind: GK::BidiControl, .. } => "_BidiControl",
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

    fn glue_is_tab_sep(&self, id: Id) -> bool {
        matches!(&self.nodes[id], Node::Glue { kind: GK::Tab, .. })
            || self.glue_is_tab.get(&id).copied().unwrap_or(false)
    }

    fn is_content(&self, id: Id) -> bool {
        matches!(self.nodes[id], Node::Text { .. } | Node::Fraction { .. })
    }

    fn is_no_break(&self, id: Id) -> bool {
        matches!(self.nodes[id], Node::Text { .. })
            || self.glue_is(id, GK::Nbsp)
            || self.glue_is(id, GK::BidiControl)
    }

    fn new_glue(&mut self, kind: GK, width: f64, min: Option<f64>, max: Option<f64>) -> Id {
        let min_width = match min {
            Some(m) if m != 0.0 => m,
            _ => width,
        };
        self.push(Node::Glue { kind, width, min_width, max_width: max })
    }

    /// `tl._BidiControl(level, controls)`: zero-width glue that keeps a
    /// control-only bidi run at its resolved level.
    pub fn new_bidi_control_cell(&mut self, level: i32, controls: &str) -> Id {
        let id = self.new_glue(GK::BidiControl, 0.0, Some(0.0), Some(0.0));
        let is_ws = !controls
            .chars()
            .any(|ch| matches!(ch, '\u{200e}' | '\u{200f}' | '\u{061c}'));
        self.set_cell_bidi(id, level, is_ws);
        id
    }

    fn to_space(&mut self, id: Id) -> Res<Id> {
        let Node::Glue { width, min_width, max_width, kind } = self.nodes[id] else {
            return fail("AttributeError");
        };
        let nid = self.new_glue(GK::Space, width, Some(min_width), max_width);
        if let Some(level) = self.cell_bidi_level.get(&id).copied() {
            self.cell_bidi_level.insert(nid, level);
        }
        if let Some(ws) = self.cell_bidi_ws.get(&id).copied() {
            self.cell_bidi_ws.insert(nid, ws);
        } else {
            // spaces are bidi whitespace by default
            self.cell_bidi_ws.insert(nid, true);
        }
        if kind == GK::Tab || self.glue_is_tab.get(&id).copied().unwrap_or(false) {
            self.glue_is_tab.insert(nid, true);
        }
        Ok(nid)
    }

    fn set_cell_bidi(&mut self, id: Id, level: i32, is_ws: bool) {
        self.cell_bidi_level.insert(id, BidiLevelVal::Int(level));
        self.cell_bidi_ws.insert(id, is_ws);
    }

    pub(crate) fn set_cell_bidi_result(&mut self, id: Id, level: BidiLevelVal, is_ws: bool) {
        self.cell_bidi_level.insert(id, level);
        self.cell_bidi_ws.insert(id, is_ws);
    }

    fn cell_bidi(&self, id: Id) -> i32 {
        match self.cell_bidi_level.get(&id).copied() {
            Some(BidiLevelVal::Int(v)) => v,
            Some(BidiLevelVal::Float(v)) => v as i32,
            _ => 0,
        }
    }

    fn cell_is_bidi_ws(&self, id: Id) -> bool {
        if let Some(v) = self.cell_bidi_ws.get(&id).copied() {
            return v;
        }
        matches!(self.nodes.get(id), Some(Node::Glue { .. }))
    }

    fn set_para_base_bidi(&mut self, id: Id, level: i32) {
        self.para_base_bidi.insert(id, level);
    }

    pub(crate) fn set_para_base_bidi_shadow(&mut self, id: Id, level: BidiLevelVal) {
        self.para_base_bidi_shadow.insert(id, level);
    }

    fn para_base_bidi_level(&self, id: Id) -> i32 {
        self.para_base_bidi.get(&id).copied().unwrap_or(0)
    }

    fn set_line_base_bidi(&mut self, id: Id, level: i32) {
        self.line_base_bidi.insert(id, level);
    }

    fn line_base_bidi_level(&self, id: Id) -> i32 {
        self.line_base_bidi.get(&id).copied().unwrap_or(0)
    }

    fn cell_has_bidi(&self, id: Id) -> bool {
        match self.cell_bidi_level.get(&id).copied() {
            Some(BidiLevelVal::Int(v)) if v != 0 => return true,
            Some(BidiLevelVal::Float(v)) if v != 0.0 => return true,
            Some(BidiLevelVal::Invalid) => return true,
            Some(BidiLevelVal::Int(_)) | Some(BidiLevelVal::Float(_)) => {}
            _ => {}
        }
        if let Node::Rigid { cells, .. } = &self.nodes[id] {
            return cells.iter().any(|c| self.cell_has_bidi(*c));
        }
        false
    }

    fn track_bidi_cell(&mut self, line: Id, cell: Id) {
        if !self.line_has_bidi_cells.get(&line).copied().unwrap_or(false) && self.cell_has_bidi(cell) {
            self.line_has_bidi_cells.insert(line, true);
        }
    }

    fn line_has_bidi(&self, line: Id) -> bool {
        self.line_base_bidi_level(line) != 0 || self.line_has_bidi_cells.get(&line).copied().unwrap_or(false)
    }

    fn is_word_at_level(&self, id: Id, level: i32) -> Res<bool> {
        if let Node::Rigid { cells, .. } = &self.nodes[id] {
            let mut parts: Vec<(Id, BidiLevelVal)> = Vec::new();
            for c in cells {
                self.collect_leaf_levels(*c, BidiLevelVal::Int(0), &mut parts)?;
            }
            let parts: Vec<(Id, BidiLevelVal)> =
                parts.into_iter().filter(|(p, _)| self.is_visible_node(*p)).collect();
            return Ok(!parts.is_empty()
                && parts.iter().all(|(p, lv)| {
                    matches!(self.nodes[*p], Node::Text { .. })
                        && lv.numeric() == Some(level as f64)
                }));
        }
        let bid = match self.cell_bidi_level.get(&id).copied() {
            Some(v) => v,
            None => BidiLevelVal::Int(0),
        };
        Ok(matches!(self.nodes[id], Node::Text { .. }) && bid.numeric() == Some(level as f64))
    }

    fn collect_leaf_levels(&self, id: Id, inherited: BidiLevelVal, out: &mut Vec<(Id, BidiLevelVal)>) -> Res<()> {
        let level = match self.cell_bidi_level.get(&id).copied() {
            Some(v) => v,
            None => inherited,
        };
        if let Node::Rigid { cells, .. } = &self.nodes[id] {
            for c in cells.clone() {
                self.collect_leaf_levels(c, level, out)?;
            }
        } else {
            out.push((id, level));
        }
        Ok(())
    }

    fn is_visible_node(&self, id: Id) -> bool {
        !matches!(self.nodes[id], Node::Glue { .. } | Node::Empty { .. })
    }

    fn autocad_keep_rtl_word_with_label(&self, line: Id, cells: &[Id], index: usize, pid: Id, first: bool) -> Res<bool> {
        if !(self.is_word_at_level(cells[index], 1)?
            && !self.line_cells(line).is_empty()
            && index + 2 < cells.len()
            && self.glue_is(cells[index - 1], GK::Space)
            && self.glue_is(cells[index + 1], GK::Space)
            && self.is_word_at_level(cells[index + 2], 0)?)
        {
            return Ok(false);
        }
        let mut pair_width = 0.0;
        for c in &cells[index..index + 3] {
            pair_width += self.total_width(*c)?;
        }
        let line_total = self.total_width(line)?;
        let line_width = match &self.nodes[line] {
            Node::Line { cc, .. } => cc.width,
            _ => return fail("AttributeError"),
        };
        let next_line_width = self.line_width_of(pid, false)?;
        let _ = (line_total, first); // keep for clarity; first not used in condition
        Ok(line_total + pair_width > line_width && pair_width <= next_line_width)
    }

    fn collect_leaf_info(&self, id: Id, inherited: BidiLevelVal, out: &mut Vec<LeafInfo>) -> Res<()> {
        let level = match self.cell_bidi_level.get(&id).copied() {
            Some(v) => v,
            None => inherited,
        };
        if let Node::Rigid { cells, .. } = &self.nodes[id] {
            for c in cells.clone() {
                self.collect_leaf_info(c, level, out)?;
            }
        } else {
            out.push(LeafInfo {
                id,
                level,
                is_ws: self.cell_is_bidi_ws(id),
                is_tab_sep: self.glue_is_tab_sep(id),
            });
        }
        Ok(())
    }

    fn line_visual_layout(&self, line: Id) -> Res<Vec<(Id, f64)>> {
        let Node::Line { cells, .. } = &self.nodes[line] else {
            return fail("AttributeError");
        };
        let line_cells = cells.clone();
        let base = self.line_base_bidi_level(line);
        let mut spans: Vec<(f64, Vec<LeafInfo>)> = Vec::new();
        let mut current: Vec<LeafInfo> = Vec::new();
        let mut span_start = 0.0f64;
        for lc in &line_cells {
            let mut leaves = Vec::new();
            self.collect_leaf_info(lc.cell, BidiLevelVal::Int(0), &mut leaves)?;
            if lc.locked {
                if !current.is_empty() {
                    spans.push((span_start, std::mem::take(&mut current)));
                }
                span_start = lc.offset;
                current = leaves;
            } else {
                if current.is_empty() {
                    span_start = lc.offset;
                }
                current.extend(leaves);
            }
        }
        if !current.is_empty() {
            spans.push((span_start, current));
        }
        let mut result: Vec<(Id, f64)> = Vec::new();
        for (start, span_cells) in spans {
            // Python reorder_visual_indices returns early for n<=1 without
            // comparing levels, so an invalid bidi_level is only an error when
            // it would actually be consumed by the reorder.
            let levels: Vec<BidiLevelVal> = if span_cells.len() <= 1 {
                span_cells
                    .iter()
                    .map(|l| match l.level {
                        BidiLevelVal::Invalid => BidiLevelVal::Int(0),
                        v => v,
                    })
                    .collect()
            } else {
                span_cells
                    .iter()
                    .map(|l| match l.level {
                        BidiLevelVal::Invalid => fail("TypeError"),
                        v => Ok(v),
                    })
                    .collect::<Res<_>>()?
            };
            let is_ws: Vec<bool> = span_cells.iter().map(|l| l.is_ws).collect();
            let is_sep: Vec<bool> = span_cells.iter().map(|l| l.is_tab_sep).collect();
            let order = bidi::reorder_visual_indices(&levels, &is_ws, base, Some(&is_sep))?;
            let mut offset = start;
            for idx in order {
                let leaf = span_cells[idx];
                result.push((leaf.id, offset));
                offset += self.total_width(leaf.id)?;
            }
        }
        Ok(result)
    }

    fn place_bidi_cell(&mut self, id: Id, visual_x: &HashMap<Id, f64>, y: f64) -> Res<Option<f64>> {
        if let Node::Rigid { cells, .. } = &self.nodes[id] {
            let cells = cells.clone();
            let mut min_x: Option<f64> = None;
            for child in cells {
                if let Some(cx) = self.place_bidi_cell(child, visual_x, y)? {
                    min_x = Some(match min_x {
                        Some(m) => py_min(m, cx),
                        None => cx,
                    });
                }
            }
            if let Some(mx) = min_x {
                self.set_final(id, mx, y);
            }
            return Ok(min_x);
        }
        let Some(&cx) = visual_x.get(&id) else {
            return Ok(None);
        };
        self.place(id, cx, y)?;
        Ok(Some(cx))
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
                if self.line_has_bidi(id) {
                    let visual = self.line_visual_layout(id)?;
                    let mut visual_x: HashMap<Id, f64> = HashMap::new();
                    for (leaf, off) in visual {
                        visual_x.insert(leaf, x + off);
                    }
                    let Node::Line { cells, .. } = &self.nodes[id] else {
                        unreachable!()
                    };
                    let cells: Vec<Id> = cells.iter().map(|c| c.cell).collect();
                    for cell in cells {
                        let cy = y + self.vertical_cell_shift(cell, group_height)?;
                        self.place_bidi_cell(cell, &visual_x, cy)?;
                    }
                    return Ok(());
                }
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

    fn emit_render(&mut self, r: &Option<Renderer>, l: f64, b: f64, rt: f64, t: f64, m: Option<&Matrix44>) -> Res<()> {
        match r {
            Some(r) => r.borrow_mut().render(l, b, rt, t, m),
            None => fail("AttributeError"),
        }
    }

    fn emit_line(&mut self, r: &Option<Renderer>, x1: f64, y1: f64, x2: f64, y2: f64, m: Option<&Matrix44>) -> Res<()> {
        match r {
            Some(r) => r.borrow_mut().line(x1, y1, x2, y2, m),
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

    pub fn render_cells(&mut self, cells: &[Id], m: Option<&Matrix44>) -> Res<()> {
        for c in cells {
            if self.visible(*c)? {
                self.render(*c, m)?;
            }
        }
        Ok(())
    }

    pub fn render_text_strokes(&mut self, cells: &[Id], m: Option<&Matrix44>, logical_cells: Option<&[Id]>) -> Res<()> {
        if let Some(logical_cells) = logical_cells {
            let mut glue_stroke: HashMap<Id, i64> = HashMap::new();
            let logical_count = logical_cells.len();
            for li in 0..logical_count {
                let cell = logical_cells[li];
                let Node::Text { stroke, .. } = self.nodes[cell] else {
                    continue;
                };
                if stroke & STROKE_CONTINUE == 0 {
                    continue;
                }
                let mask = stroke & !STROKE_CONTINUE;
                let mut j = li + 1;
                while j < logical_count && self.is_glue(logical_cells[j]) {
                    glue_stroke.insert(logical_cells[j], mask);
                    j += 1;
                }
            }

            let count = cells.len();
            let mut extend_left = vec![0.0; count];
            let mut extend_right = vec![0.0; count];
            let mut i = 0;
            while i < count {
                if self.is_glue(cells[i]) {
                    if let Some(&mask) = glue_stroke.get(&cells[i]) {
                        let mut j = i;
                        let mut span_width = 0.0;
                        while j < count
                            && self.is_glue(cells[j])
                            && glue_stroke.get(&cells[j]) == Some(&mask)
                        {
                            span_width += self.total_width(cells[j])?;
                            j += 1;
                        }
                        let left_idx = if i > 0 { Some(i - 1) } else { None };
                        let right_idx = if j < count { Some(j) } else { None };
                        let left_has = left_idx.is_some_and(|li| {
                            matches!(&self.nodes[cells[li]], Node::Text { stroke, .. } if (*stroke & mask) == mask)
                        });
                        let right_has = right_idx.is_some_and(|ri| {
                            matches!(&self.nodes[cells[ri]], Node::Text { stroke, .. } if (*stroke & mask) == mask)
                        });
                        if left_has {
                            extend_right[left_idx.unwrap()] += span_width;
                        } else if right_has {
                            extend_left[right_idx.unwrap()] += span_width;
                        }
                        i = j;
                        continue;
                    }
                }
                i += 1;
            }

            for (index, cell) in cells.iter().enumerate() {
                let Node::Text { stroke, .. } = self.nodes[*cell] else {
                    continue;
                };
                if stroke == 0 {
                    continue;
                }
                self.render_stroke(*cell, extend_left[index], extend_right[index], m)?;
            }
            return Ok(());
        }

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
            self.render_stroke(*cell, 0.0, extend, m)?;
        }
        Ok(())
    }

    pub fn render_stroke(&mut self, id: Id, extend_left: f64, extend_right: f64, m: Option<&Matrix44>) -> Res<()> {
        let (Node::Text { cc, stroke }, true) = (&self.nodes[id], self.kind(id) == Kind::Text) else {
            return fail("AttributeError");
        };
        let (cc, stroke) = (cc.clone(), *stroke);
        let left0 = cc.fx.ok_or_else(|| "TypeError".to_string())?;
        let top = cc.fy.ok_or_else(|| "TypeError".to_string())?;
        let height = cc.height;
        let bottom = top - height;
        let right = left0 + cc.width + extend_right;
        let left = left0 - extend_left;
        if cc.renderer.is_none() {
            return fail("AssertionError");
        }
        let spacing = height / 5.0;
        if stroke & STROKE_UNDERLINE != 0 {
            let y = bottom - spacing;
            self.emit_line(&cc.renderer, left, y, right, y, m)?;
        }
        if stroke & STROKE_STRIKE != 0 {
            let y = (top + bottom) / 2.0;
            self.emit_line(&cc.renderer, left, y, right, y, m)?;
        }
        if stroke & STROKE_OVERLINE != 0 {
            let y = top + spacing;
            self.emit_line(&cc.renderer, left, y, right, y, m)?;
        }
        Ok(())
    }

    pub fn render(&mut self, id: Id, m: Option<&Matrix44>) -> Res<()> {
        match self.kind(id) {
            Kind::Glue | Kind::Empty => Ok(()),
            Kind::Text => {
                let cc = self.cc(id).expect("cc").clone();
                let top = cc.fy.ok_or_else(|| "TypeError".to_string())?;
                let left = cc.fx.ok_or_else(|| "TypeError".to_string())?;
                self.emit_render(&cc.renderer, left, top - cc.height, left + cc.width, top, m)
            }
            Kind::Fraction => {
                let Node::Fraction { top, bottom, stacking, cc } = &self.nodes[id] else {
                    unreachable!()
                };
                let (top, bottom, stacking, renderer) = (*top, *bottom, *stacking, cc.renderer.clone());
                self.render(top, m)?;
                self.render(bottom, m)?;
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
                self.emit_line(&renderer, x1, y1, x2, y2, m)
            }
            Kind::Rigid => {
                let Node::Rigid { cells, .. } = &self.nodes[id] else {
                    unreachable!()
                };
                let cells = cells.clone();
                self.render_cells(&cells, m)?;
                self.render_text_strokes(&cells, m, None)
            }
            Kind::Line => {
                if self.line_has_bidi(id) {
                    let visual = self.line_visual_layout(id)?;
                    let visual_cells: Vec<Id> = visual.iter().map(|(c, _)| *c).collect();
                    let logical_cells = self.flatten(id);
                    self.render_cells(&visual_cells, m)?;
                    self.render_text_strokes(&visual_cells, m, Some(&logical_cells))
                } else {
                    let Node::Line { cells, .. } = &self.nodes[id] else {
                        unreachable!()
                    };
                    let cells: Vec<Id> = cells.iter().map(|c| c.cell).collect();
                    self.render_cells(&cells, m)?;
                    self.render_text_strokes(&cells, m, None)
                }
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
                    self.emit_render(&renderer, x, bottom, right, y, m)?;
                }
                for child in self.children(id) {
                    self.render(child, m)?;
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
        while content
            .last()
            .is_some_and(|c| self.is_glue(*c) && !self.glue_is(*c, GK::BidiControl))
        {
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
        self.track_bidi_cell(line, cell);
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
            let end = cur + width;
            if end < line_width || (end == line_width && (self.line_has_bidi(line) || self.cell_has_bidi(cell))) {
                self.track_bidi_cell(line, cell);
                self.line_push(line, cell, cur, false);
                self.set_offset(line, cur + width);
                return Ok(SUCCESS);
            }
            if count == 0 {
                self.track_bidi_cell(line, cell);
                self.line_push(line, cell, 0.0, false);
                return Ok(FORCED);
            }
            return Ok(FAIL);
        }
        let width = self.total_width(cell)?;
        if cur + width <= line_width {
            self.track_bidi_cell(line, cell);
            self.line_push(line, cell, cur, false);
            self.set_offset(line, cur + width);
            return Ok(SUCCESS);
        }
        if count == 0 {
            self.track_bidi_cell(line, cell);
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

    fn collect_leaf_ids(&self, id: Id, out: &mut Vec<Id>) {
        if let Node::Rigid { cells, .. } = &self.nodes[id] {
            for c in cells.clone() {
                self.collect_leaf_ids(c, out);
            }
        } else {
            out.push(id);
        }
    }

    fn flatten(&self, line: Id) -> Vec<Id> {
        let mut out = Vec::new();
        for lc in self.line_cells(line) {
            self.collect_leaf_ids(lc.cell, &mut out);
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
        let line = self.push(Node::Line { cc: Cc::new(width, 0.0, 0, None), kind, cells: vec![], offset: 0.0, tabs });
        let base = self.para_base_bidi_level(pid);
        if base != 0 {
            self.set_line_base_bidi(line, base);
        } else if self.para_base_bidi.contains_key(&pid) {
            self.set_line_base_bidi(line, 0);
        }
        Ok(line)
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
                if self.cell_has_bidi(cell)
                    && self.autocad_keep_rtl_word_with_label(line, &cells, index, pid, first)?
                {
                    break;
                }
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
        let nid = self.push(Node::Para(node));
        let base = self.para_base_bidi_level(pid);
        if base != 0 || self.para_base_bidi.contains_key(&pid) {
            self.set_para_base_bidi(nid, base);
        }
        Ok(nid)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Rec(Rc<RefCell<Vec<String>>>);
    impl ContentRenderer for Rec {
        fn render(&mut self, l: f64, b: f64, r: f64, t: f64, _m: Option<&Matrix44>) -> Res<()> {
            self.0.borrow_mut().push(format!("R({l},{b},{r},{t})"));
            Ok(())
        }
        fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, _m: Option<&Matrix44>) -> Res<()> {
            self.0.borrow_mut().push(format!("L({x1},{y1},{x2},{y2})"));
            Ok(())
        }
    }

    #[test]
    fn render_stroke_extends_both_sides_from_original_position() {
        let lines = Rc::new(RefCell::new(Vec::new()));
        let renderer: Renderer = Rc::new(RefCell::new(Rec(lines.clone())));
        let mut w = World::default();
        w.log = Rc::new(RefCell::new(Vec::new()));
        let t = w.push(Node::Text {
            cc: Cc {
                fx: Some(1.0),
                fy: Some(-2.0),
                width: 3.0,
                height: 1.0,
                valign: 0,
                renderer: Some(renderer),
            },
            stroke: STROKE_UNDERLINE,
        });
        w.render_stroke(t, 0.0, 0.0, None).unwrap();
        w.render_stroke(t, 0.5, 2.0, None).unwrap();
        let got = lines.borrow().clone();
        assert_eq!(got, vec!["L(1,-3.2,4,-3.2)", "L(0.5,-3.2,6,-3.2)"]);
    }

    #[test]
    fn render_text_strokes_uses_logical_cells_for_continuation() {
        // visual: [t1 UNDERLINE|CONTINUE w=3 at 0,0; space w=1 at 3,0; t2 UNDERLINE w=2 at 4,0]
        // logical: [t2, sp, t1]
        // Python strokes 3,2 (no continuation across space because t1 is last in logical order)
        let lines = Rc::new(RefCell::new(Vec::new()));
        let renderer: Renderer = Rc::new(RefCell::new(Rec(lines.clone())));
        let mut w = World::default();
        w.log = Rc::new(RefCell::new(Vec::new()));
        let t1 = w.push(Node::Text {
            cc: Cc {
                fx: Some(0.0),
                fy: Some(0.0),
                width: 3.0,
                height: 5.0,
                valign: 0,
                renderer: Some(renderer.clone()),
            },
            stroke: STROKE_UNDERLINE | STROKE_CONTINUE,
        });
        let sp = w.new_glue(GK::Space, 1.0, None, None);
        let t2 = w.push(Node::Text {
            cc: Cc {
                fx: Some(4.0),
                fy: Some(0.0),
                width: 2.0,
                height: 5.0,
                valign: 0,
                renderer: Some(renderer.clone()),
            },
            stroke: STROKE_UNDERLINE,
        });
        let visual = vec![t1, sp, t2];
        let logical = vec![t2, sp, t1];
        w.render_text_strokes(&visual, None, Some(&logical)).unwrap();
        let got = lines.borrow().clone();
        assert_eq!(got, vec!["L(0,-6,3,-6)", "L(4,-6,6,-6)"]);
    }

    fn make_para(w: &mut World, align: i64, width: f64, cells: Vec<Id>) -> Id {
        w.push(Node::Para(Para {
            c: Cont { fx: None, fy: None, cw: Some(width), ch: None, margins: [0.0; 4], renderer: None },
            align,
            indent: [0.0, 0.0, 0.0],
            ls: 1.0,
            tabs: vec![],
            cells,
            lines: vec![],
            last: 0.0,
        }))
    }

    fn text_cell(w: &mut World, width: f64) -> Id {
        w.push(Node::Text { cc: Cc::new(width, 1.0, 0, None), stroke: 0 })
    }

    #[test]
    fn paragraph_base_bidi_default_and_explicit() {
        let mut w = World::default();
        let p = make_para(&mut w, 1, 10.0, vec![]);
        assert_eq!(w.para_base_bidi_level(p), 0);
        w.set_para_base_bidi(p, 1);
        assert_eq!(w.para_base_bidi_level(p), 1);
        // negative/explicit values are stored as provided (Python stores int(value))
        let p2 = make_para(&mut w, 1, 10.0, vec![]);
        w.set_para_base_bidi(p2, -1);
        assert_eq!(w.para_base_bidi_level(p2), -1);
    }

    #[test]
    fn distribute_propagates_base_bidi_to_created_lines() {
        let mut w = World::default();
        let t1 = text_cell(&mut w, 2.0);
        let sp = w.new_glue(GK::Space, 1.0, None, None);
        let t2 = text_cell(&mut w, 2.0);
        w.set_cell_bidi(t1, 1, false);
        w.set_cell_bidi(t2, 1, false);
        w.set_cell_bidi(sp, 1, true);
        let p = make_para(&mut w, 1, 10.0, vec![t1, sp, t2]);
        w.set_para_base_bidi(p, 1);
        let rem = w.distribute_content(p, None).unwrap();
        assert!(rem.is_none());
        let lines = w.para(p).unwrap().lines.clone();
        assert_eq!(lines.len(), 1);
        assert_eq!(w.line_base_bidi_level(lines[0]), 1);
        // cells keep their levels after line creation
        let flat = w.flatten(lines[0]);
        assert_eq!(w.cell_bidi(flat[0]), 1);
        assert_eq!(w.cell_bidi(flat[1]), 1);
        assert_eq!(w.cell_bidi(flat[2]), 1);
    }

    #[test]
    fn wrapping_propagates_base_bidi_and_cell_levels() {
        let mut w = World::default();
        // widths force wrapping: "HELLO WORLD" like two words
        let a = text_cell(&mut w, 3.0);
        let sp = w.new_glue(GK::Space, 1.0, None, None);
        let b = text_cell(&mut w, 3.0);
        let sp2 = w.new_glue(GK::Space, 1.0, None, None);
        let c = text_cell(&mut w, 3.0);
        // mixed levels: rtl, neutral space, ltr, neutral space, rtl
        w.set_cell_bidi(a, 1, false);
        w.set_cell_bidi(sp, 1, true);
        w.set_cell_bidi(b, 2, false);
        w.set_cell_bidi(sp2, 1, true);
        w.set_cell_bidi(c, 1, false);
        let p = make_para(&mut w, 1, 4.0, vec![a, sp, b, sp2, c]);
        w.set_para_base_bidi(p, 1);
        let rem = w.distribute_content(p, None).unwrap();
        assert!(rem.is_none());
        let lines = w.para(p).unwrap().lines.clone();
        assert!(lines.len() >= 2);
        for line in &lines {
            assert_eq!(w.line_base_bidi_level(*line), 1);
        }
        // collect all flattened cell levels in order
        let mut levels = vec![];
        let mut ws = vec![];
        for line in &lines {
            for cell in w.flatten(*line) {
                levels.push(w.cell_bidi(cell));
                ws.push(w.cell_is_bidi_ws(cell));
            }
        }
        // spaces may be removed at line breaks but remaining content keeps levels
        assert!(levels.contains(&2)); // LTR word preserved
        assert!(levels.iter().all(|l| *l == 1 || *l == 2));
        // line break consumed trailing spaces; content cells remain
        assert!(levels.contains(&1));
        assert!(ws.iter().any(|v| !*v));
    }

    #[test]
    fn remainder_paragraph_inherits_base_bidi() {
        let mut w = World::default();
        let a = text_cell(&mut w, 3.0);
        let sp = w.new_glue(GK::Space, 1.0, None, None);
        let b = text_cell(&mut w, 3.0);
        w.set_cell_bidi(a, 1, false);
        w.set_cell_bidi(sp, 1, true);
        w.set_cell_bidi(b, 1, false);
        let p = make_para(&mut w, 1, 4.0, vec![a, sp, b]);
        w.set_para_base_bidi(p, 1);
        // height only enough for one line
        let rem = w.distribute_content(p, Some(1.0)).unwrap();
        let rem = rem.expect("remainder");
        assert_eq!(w.para_base_bidi_level(rem), 1);
        let lines = w.para(p).unwrap().lines.clone();
        assert_eq!(lines.len(), 1);
        assert_eq!(w.line_base_bidi_level(lines[0]), 1);
        // remainder cell keeps level
        let rem_cells = w.para(rem).unwrap().cells.clone();
        assert!(!rem_cells.is_empty());
        assert!(rem_cells.iter().any(|c| w.cell_bidi(*c) == 1));
    }

    #[test]
    fn line_default_base_bidi_is_zero() {
        let mut w = World::default();
        let a = text_cell(&mut w, 1.0);
        let p = make_para(&mut w, 1, 10.0, vec![a]);
        // no explicit base set
        let rem = w.distribute_content(p, None).unwrap();
        assert!(rem.is_none());
        let lines = w.para(p).unwrap().lines.clone();
        assert_eq!(w.line_base_bidi_level(lines[0]), 0);
        assert_eq!(w.para_base_bidi_level(p), 0);
    }

    #[test]
    fn non_breaking_space_to_space_preserves_bidi_level() {
        let mut w = World::default();
        let nbsp = w.new_glue(GK::Nbsp, 1.0, None, None);
        w.set_cell_bidi(nbsp, 1, true);
        let sp = w.to_space(nbsp).unwrap();
        assert_eq!(w.cell_bidi(sp), 1);
        assert!(w.cell_is_bidi_ws(sp));
    }

    #[test]
    fn grouping_preserves_leaf_bidi_levels() {
        let mut w = World::default();
        let a = text_cell(&mut w, 1.0);
        let nbsp = w.new_glue(GK::Nbsp, 1.0, None, None);
        let b = text_cell(&mut w, 1.0);
        w.set_cell_bidi(a, 1, false);
        w.set_cell_bidi(nbsp, 0, true);
        w.set_cell_bidi(b, 2, false);
        let normalized = w.normalize_cells(&[a, nbsp, b]).unwrap();
        let grouped = w.group_non_breakable(&normalized);
        assert_eq!(grouped.len(), 1);
        // rigid has no own level but leaves do
        let mut leaves = vec![];
        fn walk(w: &World, id: Id, out: &mut Vec<Id>) {
            if let Node::Rigid { cells, .. } = &w.nodes[id] {
                for c in cells { walk(w, *c, out); }
            } else { out.push(id); }
        }
        walk(&w, grouped[0], &mut leaves);
        assert_eq!(leaves.len(), 3);
        assert_eq!(w.cell_bidi(leaves[0]), 1);
        assert_eq!(w.cell_bidi(leaves[1]), 0);
        assert_eq!(w.cell_is_bidi_ws(leaves[1]), true);
        assert_eq!(w.cell_bidi(leaves[2]), 2);
        assert!(w.cell_has_bidi(grouped[0]));
    }

    fn place_para(w: &mut World, pid: Id) {
        w.distribute_content(pid, None).unwrap();
        w.place(pid, 0.0, 0.0).unwrap();
    }

    fn xy(w: &World, id: Id) -> (f64, f64) {
        let (x, y) = w.final_location(id).unwrap();
        (x.unwrap(), y.unwrap())
    }

    #[test]
    fn bidi_placement_mixed_rtl_ltr_visual_order() {
        // Python reference (see .scratch/task_3940ec50d542/py_place.py): base=0, LTR A, RTL run R1,R2,R3, LTR B.
        let mut w = World::default();
        let a = text_cell(&mut w, 2.0);
        let s1 = w.new_glue(GK::Space, 1.0, None, None);
        let r1 = text_cell(&mut w, 2.0);
        let s12 = w.new_glue(GK::Space, 1.0, None, None);
        let r2 = text_cell(&mut w, 3.0);
        let s23 = w.new_glue(GK::Space, 1.0, None, None);
        let r3 = text_cell(&mut w, 1.0);
        let s2 = w.new_glue(GK::Space, 1.0, None, None);
        let b = text_cell(&mut w, 2.0);
        w.set_cell_bidi(a, 0, false);
        w.set_cell_bidi(s1, 0, true);
        w.set_cell_bidi(r1, 1, false);
        w.set_cell_bidi(s12, 1, true);
        w.set_cell_bidi(r2, 1, false);
        w.set_cell_bidi(s23, 1, true);
        w.set_cell_bidi(r3, 1, false);
        w.set_cell_bidi(s2, 0, true);
        w.set_cell_bidi(b, 0, false);
        let p = make_para(&mut w, 1, 40.0, vec![a, s1, r1, s12, r2, s23, r3, s2, b]);
        w.set_para_base_bidi(p, 0);
        place_para(&mut w, p);
        assert_eq!(xy(&w, a), (0.0, 0.0));
        assert_eq!(xy(&w, r3), (3.0, 0.0));
        assert_eq!(xy(&w, r2), (5.0, 0.0));
        assert_eq!(xy(&w, r1), (9.0, 0.0));
        assert_eq!(xy(&w, b), (12.0, 0.0));
        // logical order preserved in line storage
        let lines = w.para(p).unwrap().lines.clone();
        let flat = w.flatten(lines[0]);
        assert_eq!(flat, vec![a, s1, r1, s12, r2, s23, r3, s2, b]);
    }

    #[test]
    fn bidi_placement_whitespace_l1_and_right_alignment() {
        // Python reference: base=1, trailing whitespace reset, right-aligned.
        let mut w = World::default();
        let r1 = text_cell(&mut w, 2.0);
        let s1 = w.new_glue(GK::Space, 1.0, None, None);
        let r2 = text_cell(&mut w, 3.0);
        let s2 = w.new_glue(GK::Space, 1.0, None, None);
        w.set_cell_bidi(r1, 1, false);
        w.set_cell_bidi(s1, 1, true);
        w.set_cell_bidi(r2, 1, false);
        w.set_cell_bidi(s2, 1, true);
        let p = make_para(&mut w, 2, 20.0, vec![r1, s1, r2, s2]); // RIGHT
        w.set_para_base_bidi(p, 1);
        place_para(&mut w, p);
        // content width 7, right start offset 13, whole line reversed (all level 1)
        assert_eq!(xy(&w, r2), (14.0, 0.0));
        assert_eq!(xy(&w, r1), (18.0, 0.0));
    }

    #[test]
    fn bidi_placement_nested_rigid_cells() {
        // Python reference: rigid [r1, rs, r2] at level 1 inside LTR context.
        let mut w = World::default();
        let a = text_cell(&mut w, 2.0);
        let s1 = w.new_glue(GK::Space, 1.0, None, None);
        let r1 = text_cell(&mut w, 2.0);
        let rs = w.new_glue(GK::Space, 1.0, None, None);
        let r2 = text_cell(&mut w, 3.0);
        let rigid = w.push(Node::Rigid { cc: Cc::new(0.0, 0.0, 0, None), cells: vec![r1, rs, r2] });
        let s2 = w.new_glue(GK::Space, 1.0, None, None);
        let b = text_cell(&mut w, 2.0);
        w.set_cell_bidi(a, 0, false);
        w.set_cell_bidi(s1, 0, true);
        w.set_cell_bidi(r1, 1, false);
        w.set_cell_bidi(rs, 1, true);
        w.set_cell_bidi(r2, 1, false);
        w.set_cell_bidi(s2, 0, true);
        w.set_cell_bidi(b, 0, false);
        let p = make_para(&mut w, 1, 30.0, vec![a, s1, rigid, s2, b]);
        w.set_para_base_bidi(p, 0);
        place_para(&mut w, p);
        assert_eq!(xy(&w, a), (0.0, 0.0));
        assert_eq!(xy(&w, r2), (3.0, 0.0));
        assert_eq!(xy(&w, r1), (7.0, 0.0));
        assert_eq!(xy(&w, b), (10.0, 0.0));
        assert_eq!(xy(&w, rigid), (3.0, 0.0));
        assert_eq!(w.total_width(rigid).unwrap(), 6.0);
    }

    #[test]
    fn bidi_placement_wrapping_preserves_line_visual_order() {
        // Python reference: width forces wrap, each line reordered independently.
        let mut w = World::default();
        let a = text_cell(&mut w, 2.0);
        let s1 = w.new_glue(GK::Space, 1.0, None, None);
        let r1 = text_cell(&mut w, 2.0);
        let s12 = w.new_glue(GK::Space, 1.0, None, None);
        let r2 = text_cell(&mut w, 2.0);
        let s2 = w.new_glue(GK::Space, 1.0, None, None);
        let b = text_cell(&mut w, 2.0);
        for (id, lvl, ws) in [(a,0,false),(s1,0,true),(r1,1,false),(s12,1,true),(r2,1,false),(s2,0,true),(b,0,false)] {
            w.set_cell_bidi(id, lvl, ws);
        }
        let p = make_para(&mut w, 1, 8.0, vec![a, s1, r1, s12, r2, s2, b]);
        w.set_para_base_bidi(p, 0);
        place_para(&mut w, p);
        let lines = w.para(p).unwrap().lines.clone();
        assert_eq!(lines.len(), 2);
        assert_eq!(xy(&w, a), (0.0, 0.0));
        assert_eq!(xy(&w, r1), (3.0, 0.0));
        // second line is below (y negative due to leading)
        let (r2x, r2y) = xy(&w, r2);
        let (bx, by) = xy(&w, b);
        assert_eq!(r2x, 0.0);
        assert_eq!(bx, 3.0);
        assert!(r2y < 0.0);
        assert_eq!(r2y, by);
    }

    #[test]
    fn bidi_placement_autocad_rtl_word_with_label_wrap() {
        // Python reference: keep RTL word + LTR label together on next line.
        let mut w = World::default();
        let x = text_cell(&mut w, 4.0);
        let s0 = w.new_glue(GK::Space, 1.0, None, None);
        let rtl = text_cell(&mut w, 3.0);
        let s1 = w.new_glue(GK::Space, 1.0, None, None);
        let ltr = text_cell(&mut w, 2.0);
        let s2 = w.new_glue(GK::Space, 1.0, None, None);
        let tail = text_cell(&mut w, 2.0);
        for (id, lvl, ws) in [(x,0,false),(s0,0,true),(rtl,1,false),(s1,0,true),(ltr,0,false),(s2,0,true),(tail,0,false)] {
            w.set_cell_bidi(id, lvl, ws);
        }
        let p = make_para(&mut w, 1, 9.0, vec![x, s0, rtl, s1, ltr, s2, tail]);
        w.set_para_base_bidi(p, 0);
        place_para(&mut w, p);
        let lines = w.para(p).unwrap().lines.clone();
        assert_eq!(lines.len(), 2);
        assert_eq!(xy(&w, x), (0.0, 0.0));
        let (rtlx, rtly) = xy(&w, rtl);
        let (ltrx, ltry) = xy(&w, ltr);
        let (tailx, taily) = xy(&w, tail);
        assert_eq!((rtlx, ltrx, tailx), (0.0, 4.0, 7.0));
        assert!(rtly < 0.0);
        assert_eq!(rtly, ltry);
        assert_eq!(ltry, taily);
    }

    fn bidi_text(w: &mut World, r: &Renderer, width: f64, level: i32) -> Id {
        let id = w.push(Node::Text {
            cc: Cc { fx: None, fy: None, width, height: 1.0, valign: 0, renderer: Some(r.clone()) },
            stroke: 0,
        });
        w.set_cell_bidi(id, level, false);
        id
    }

    #[test]
    fn bidi_line_render_emits_visual_order_and_coords() {
        let events = Rc::new(RefCell::new(Vec::new()));
        let renderer: Renderer = Rc::new(RefCell::new(Rec(events.clone())));
        let mut w = World::default();
        let a = bidi_text(&mut w, &renderer, 2.0, 0);
        let b = bidi_text(&mut w, &renderer, 3.0, 1);
        let c = bidi_text(&mut w, &renderer, 4.0, 1);
        let line = w.push(Node::Line {
            cc: Cc::new(20.0, 0.0, 0, None),
            kind: LK::Left,
            cells: vec![
                LineCell { cell: a, offset: 0.0, locked: false },
                LineCell { cell: b, offset: 2.0, locked: false },
                LineCell { cell: c, offset: 5.0, locked: false },
            ],
            offset: 9.0,
            tabs: vec![],
        });
        w.line_has_bidi_cells.insert(line, true);
        w.place(line, 0.0, 0.0).unwrap();
        w.render(line, None).unwrap();
        let got = events.borrow().clone();
        // levels [0,1,1], base 0 => visual [A,C,B] at offsets 0,2,6
        assert_eq!(got, vec!["R(0,-1,2,0)", "R(2,-1,6,0)", "R(6,-1,9,0)"]);
    }

    #[test]
    fn bidi_line_render_nested_rigid_leaves_visual_order() {
        let events = Rc::new(RefCell::new(Vec::new()));
        let renderer: Renderer = Rc::new(RefCell::new(Rec(events.clone())));
        let mut w = World::default();
        let a = bidi_text(&mut w, &renderer, 2.0, 0);
        let b = bidi_text(&mut w, &renderer, 2.0, 1);
        let c = bidi_text(&mut w, &renderer, 3.0, 1);
        let rigid = w.push(Node::Rigid { cc: Cc::new(5.0, 1.0, 0, None), cells: vec![b, c] });
        let d = bidi_text(&mut w, &renderer, 1.0, 0);
        let line = w.push(Node::Line {
            cc: Cc::new(20.0, 0.0, 0, None),
            kind: LK::Left,
            cells: vec![
                LineCell { cell: a, offset: 0.0, locked: false },
                LineCell { cell: rigid, offset: 2.0, locked: false },
                LineCell { cell: d, offset: 7.0, locked: false },
            ],
            offset: 8.0,
            tabs: vec![],
        });
        w.line_has_bidi_cells.insert(line, true);
        w.place(line, 0.0, 0.0).unwrap();
        w.render(line, None).unwrap();
        let got = events.borrow().clone();
        // logical leaves A,B,C,D levels 0,1,1,0 => visual A,C,B,D offsets 0,2,5,7
        assert_eq!(got, vec!["R(0,-1,2,0)", "R(2,-1,5,0)", "R(5,-1,7,0)", "R(7,-1,8,0)"]);
    }

    #[test]
    fn bidi_line_render_stroke_continuity_uses_logical_cells() {
        let events = Rc::new(RefCell::new(Vec::new()));
        let renderer: Renderer = Rc::new(RefCell::new(Rec(events.clone())));
        let mut w = World::default();
        let t1 = w.push(Node::Text {
            cc: Cc { fx: None, fy: None, width: 2.0, height: 5.0, valign: 0, renderer: Some(renderer.clone()) },
            stroke: STROKE_UNDERLINE | STROKE_CONTINUE,
        });
        w.set_cell_bidi(t1, 0, false);
        let sp = w.new_glue(GK::Space, 1.0, None, None);
        w.set_cell_bidi(sp, 0, true);
        let t2 = w.push(Node::Text {
            cc: Cc { fx: None, fy: None, width: 3.0, height: 5.0, valign: 0, renderer: Some(renderer.clone()) },
            stroke: STROKE_UNDERLINE,
        });
        w.set_cell_bidi(t2, 1, false);
        let t3 = w.push(Node::Text {
            cc: Cc { fx: None, fy: None, width: 2.0, height: 5.0, valign: 0, renderer: Some(renderer.clone()) },
            stroke: STROKE_UNDERLINE,
        });
        w.set_cell_bidi(t3, 1, false);
        let line = w.push(Node::Line {
            cc: Cc::new(20.0, 0.0, 0, None),
            kind: LK::Left,
            cells: vec![
                LineCell { cell: t1, offset: 0.0, locked: false },
                LineCell { cell: sp, offset: 2.0, locked: false },
                LineCell { cell: t2, offset: 3.0, locked: false },
                LineCell { cell: t3, offset: 6.0, locked: false },
            ],
            offset: 8.0,
            tabs: vec![],
        });
        w.line_has_bidi_cells.insert(line, true);
        w.place(line, 0.0, 0.0).unwrap();
        w.render(line, None).unwrap();
        let got = events.borrow().clone();
        // logical [t1,sp,t2,t3] levels [0,0,1,1] => visual [t1,sp,t3,t2] offsets 0,2,3,5
        // logical continuation: t1 CONTINUE extends across sp (logical next) to nothing after sp in logical? t2 is next after sp.
        // so sp gets mask from t1; t1 underline extends right by sp width. t3/t2 underlines normal.
        assert_eq!(
            got,
            vec![
                "R(0,-5,2,0)",
                "R(3,-5,5,0)",
                "R(5,-5,8,0)",
                "L(0,-6,3,-6)",
                "L(3,-6,5,-6)",
                "L(5,-6,8,-6)",
            ]
        );
    }

    #[test]
    fn bidi_wrapped_paragraph_render_emits_visual_order_per_line() {
        let events = Rc::new(RefCell::new(Vec::new()));
        let renderer: Renderer = Rc::new(RefCell::new(Rec(events.clone())));
        let mut w = World::default();
        // line 1: logical A(l0,2), B(rtl1,2), C(rtl1,3) => visual A,C,B
        let a = bidi_text(&mut w, &renderer, 2.0, 0);
        let b = bidi_text(&mut w, &renderer, 2.0, 1);
        let c = bidi_text(&mut w, &renderer, 3.0, 1);
        let line1 = w.push(Node::Line {
            cc: Cc::new(10.0, 1.0, 0, None),
            kind: LK::Left,
            cells: vec![
                LineCell { cell: a, offset: 0.0, locked: false },
                LineCell { cell: b, offset: 2.0, locked: false },
                LineCell { cell: c, offset: 4.0, locked: false },
            ],
            offset: 7.0,
            tabs: vec![],
        });
        w.line_has_bidi_cells.insert(line1, true);
        // line 2: logical D(l0,1), E(rtl1,2), F(rtl1,1) => visual D,F,E
        let d = bidi_text(&mut w, &renderer, 1.0, 0);
        let e = bidi_text(&mut w, &renderer, 2.0, 1);
        let f = bidi_text(&mut w, &renderer, 1.0, 1);
        let line2 = w.push(Node::Line {
            cc: Cc::new(10.0, 1.0, 0, None),
            kind: LK::Left,
            cells: vec![
                LineCell { cell: d, offset: 0.0, locked: false },
                LineCell { cell: e, offset: 1.0, locked: false },
                LineCell { cell: f, offset: 3.0, locked: false },
            ],
            offset: 4.0,
            tabs: vec![],
        });
        w.line_has_bidi_cells.insert(line2, true);
        let p = w.push(Node::Para(Para {
            c: Cont { fx: None, fy: None, cw: Some(10.0), ch: None, margins: [0.0; 4], renderer: None },
            align: 1,
            indent: [0.0, 0.0, 0.0],
            ls: 1.0,
            tabs: vec![],
            cells: vec![],
            lines: vec![line1, line2],
            last: 0.0,
        }));
        w.place(p, 0.0, 0.0).unwrap();
        w.render(p, None).unwrap();
        let got = events.borrow().clone();
        // line1 y=0: visual A,C,B => x 0,2,5
        // line2 y = -(1*1.667*1.0) = -1.667
        assert_eq!(
            got,
            vec![
                "R(0,-1,2,0)",
                "R(2,-1,5,0)",
                "R(5,-1,7,0)",
                "R(0,-2.667,1,-1.667)",
                "R(1,-2.667,2,-1.667)",
                "R(2,-2.667,4,-1.667)",
            ]
        );
    }

    #[test]
    fn caller_level_bidi_levels_propagate_through_layout() {
        // Production-style caller path: public World API, no private bidi helpers.
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut w = World::default();
        let r = |_name: &str| -> Renderer { Rc::new(RefCell::new(Rec(events.clone()))) };

        let a = w.new_text(2.0, 1.0, 0, 0, Some(r("A")));
        let sp1 = w.new_glue_cell(crate::api::GlueKind::Space, 1.0, None, None);
        let b = w.new_text(3.0, 1.0, 0, 0, Some(r("B")));
        let sp2 = w.new_glue_cell(crate::api::GlueKind::Space, 1.0, None, None);
        let c = w.new_text(1.0, 1.0, 0, 0, Some(r("C")));
        // base RTL paragraph, all RTL-level cells => visual order is reversed
        w.set_cell_bidi_level(a, 1);
        w.set_cell_bidi_level(sp1, 1);
        w.set_cell_bidi_level(b, 1);
        w.set_cell_bidi_level(sp2, 1);
        w.set_cell_bidi_level(c, 1);

        let p = w.new_paragraph_cell(1, [0.0, 0.0, 0.0], 1.0, vec![]);
        w.set_paragraph_base_bidi_level(p, 1);
        w.append_content(p, &[a, sp1, b, sp2, c]).unwrap();

        let layout = w.new_layout(Some(10.0));
        w.layout_append_column(layout, Some(10.0), None, 0.0, None).unwrap();
        w.layout_add_paragraphs(layout, &[p]).unwrap();
        w.layout_place(layout, 0.0, 0.0, 1).unwrap();
        w.render(layout, None).unwrap();

        // logical A,sp,B,sp,C with levels 1 and base 1 => visual C,sp,B,sp,A
        assert_eq!(
            *events.borrow(),
            vec!["R(0,-1,1,0)", "R(2,-1,5,0)", "R(6,-1,8,0)"]
        );
    }

    #[test]
    fn caller_level_non_bidi_layout_unchanged() {
        // Non-bidi regression through same public caller path.
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut w = World::default();
        let r = |_name: &str| -> Renderer { Rc::new(RefCell::new(Rec(events.clone()))) };

        let a = w.new_text(2.0, 1.0, 0, 0, Some(r("A")));
        let sp = w.new_glue_cell(crate::api::GlueKind::Space, 1.0, None, None);
        let b = w.new_text(3.0, 1.0, 0, 0, Some(r("B")));
        let p = w.new_paragraph_cell(1, [0.0, 0.0, 0.0], 1.0, vec![]);
        w.append_content(p, &[a, sp, b]).unwrap();

        let layout = w.new_layout(Some(10.0));
        w.layout_append_column(layout, Some(10.0), None, 0.0, None).unwrap();
        w.layout_add_paragraphs(layout, &[p]).unwrap();
        w.layout_place(layout, 0.0, 0.0, 1).unwrap();
        w.render(layout, None).unwrap();

        assert_eq!(*events.borrow(), vec!["R(0,-1,2,0)", "R(3,-1,6,0)"]);
    }

    // Script-path coverage for the three bidi cases added to the Python parity
    // test in 026d1a68b. Expected values are the exact Python oracle output
    // (layout_script) captured from ezdxf.tools.text_layout on 2026-12-31.
    fn run_layout_script(ops: serde_json::Value) -> serde_json::Value {
        crate::script::dispatch("layout_script", &[ops])
            .expect("layout_script dispatch")
            .expect("layout_script ok")
    }

    #[test]
    fn script_path_bidi_base_rtl_reorders_render_events() {
        // Python oracle (exact):
        // [null,5,null,null,null,null,null,null,null,null,null,
        //  ["Text(0.0, -1.0, 2.0, 0.0)","Text(3.0, -1.0, 5.0, 0.0)","Text(6.0, -1.0, 8.0, 0.0)"],
        //  [[0.0,0.0,8.0,1.0]]]
        let ops = serde_json::json!([
            ["new","p","Paragraph",10.0,1,[0,0,0],1.0,null,null,null,1],
            ["str2cells","c","t t t",2.0,1.0],
            ["set","c0","bidi_level",1],
            ["set","c1","bidi_level",1],
            ["set","c2","bidi_level",1],
            ["set","c3","bidi_level",1],
            ["set","c4","bidi_level",1],
            ["call",null,"p","append_content",[{"ref":"c0"},{"ref":"c1"},{"ref":"c2"},{"ref":"c3"},{"ref":"c4"}]],
            ["call","rem","p","distribute_content",null],
            ["call",null,"p","place",0.0,0.0],
            ["call",null,"p","render"],
            ["log"],
            ["line_boxes","p"]
        ]);
        let got = run_layout_script(ops);
        let expected = serde_json::json!([
            null, 5, null, null, null, null, null, null, null, null, null,
            ["Text(0.0, -1.0, 2.0, 0.0)", "Text(3.0, -1.0, 5.0, 0.0)", "Text(6.0, -1.0, 8.0, 0.0)"],
            [[0.0, 0.0, 8.0, 1.0]]
        ]);
        assert_eq!(got, expected);
        // Negative control: logical (non-reordered) render would place first text at x=0..2
        // but with different cell identity mapping; the key evidence is the exact oracle match
        // above plus the contrasting non-bidi and mixed-level cases below.
        let log = got.as_array().unwrap()[11].as_array().unwrap();
        assert_eq!(log.len(), 3);
        assert_ne!(log[0], "Text(6.0, -1.0, 8.0, 0.0)", "bidi case must not keep logical-first order");
    }

    #[test]
    fn script_path_bidi_explicit_base_zero_mixed_levels() {
        // Python oracle (exact):
        // [null,5,null,null,null,null,null,null,null,null,null,
        //  ["Text(1.0, -1.0, 3.0, 0.0)","Text(3.0, -1.0, 5.0, 0.0)","Text(5.0, -1.0, 7.0, 0.0)"],
        //  [[0.0,0.0,8.0,1.0]]]
        let ops = serde_json::json!([
            ["new","p","Paragraph",10.0,1,[0,0,0],1.0,null,null,null,0],
            ["str2cells","c","t t t",2.0,1.0],
            ["set","c0","bidi_level",2],
            ["set","c1","bidi_level",2],
            ["set","c2","bidi_level",1],
            ["set","c3","bidi_level",2],
            ["set","c4","bidi_level",2],
            ["call",null,"p","append_content",[{"ref":"c0"},{"ref":"c1"},{"ref":"c2"},{"ref":"c3"},{"ref":"c4"}]],
            ["call","rem","p","distribute_content",null],
            ["call",null,"p","place",0.0,0.0],
            ["call",null,"p","render"],
            ["log"],
            ["line_boxes","p"]
        ]);
        let got = run_layout_script(ops);
        let expected = serde_json::json!([
            null, 5, null, null, null, null, null, null, null, null, null,
            ["Text(1.0, -1.0, 3.0, 0.0)", "Text(3.0, -1.0, 5.0, 0.0)", "Text(5.0, -1.0, 7.0, 0.0)"],
            [[0.0, 0.0, 8.0, 1.0]]
        ]);
        assert_eq!(got, expected);
        // Negative control: this mixed-level case must differ from the pure-RTL case.
        let pure_rtl_log = serde_json::json!(["Text(0.0, -1.0, 2.0, 0.0)", "Text(3.0, -1.0, 5.0, 0.0)", "Text(6.0, -1.0, 8.0, 0.0)"]);
        assert_ne!(got.as_array().unwrap()[11], pure_rtl_log, "mixed levels must produce different visual placement than pure RTL");
    }

    #[test]
    fn script_path_bidi_non_bidi_regression_same_shape() {
        // Python oracle (exact):
        // [null,5,null,null,null,null,
        //  ["Text(0.0, -1.0, 2.0, 0.0)","Text(3.0, -1.0, 5.0, 0.0)","Text(6.0, -1.0, 8.0, 0.0)"],
        //  [[0.0,0.0,8.0,1.0]]]
        let ops = serde_json::json!([
            ["new","p","Paragraph",10.0,1,[0,0,0],1.0,null,null,null,0],
            ["str2cells","c","t t t",2.0,1.0],
            ["call",null,"p","append_content",[{"ref":"c0"},{"ref":"c1"},{"ref":"c2"},{"ref":"c3"},{"ref":"c4"}]],
            ["call","rem","p","distribute_content",null],
            ["call",null,"p","place",0.0,0.0],
            ["call",null,"p","render"],
            ["log"],
            ["line_boxes","p"]
        ]);
        let got = run_layout_script(ops);
        let expected = serde_json::json!([
            null, 5, null, null, null, null,
            ["Text(0.0, -1.0, 2.0, 0.0)", "Text(3.0, -1.0, 5.0, 0.0)", "Text(6.0, -1.0, 8.0, 0.0)"],
            [[0.0, 0.0, 8.0, 1.0]]
        ]);
        assert_eq!(got, expected);
        // Negative control: mixed-level bidi case must differ from this non-bidi baseline.
        let mixed_log = serde_json::json!(["Text(1.0, -1.0, 3.0, 0.0)", "Text(3.0, -1.0, 5.0, 0.0)", "Text(5.0, -1.0, 7.0, 0.0)"]);
        assert_ne!(got.as_array().unwrap()[6], mixed_log, "non-bidi baseline must not show mixed-level bidi reordering");
    }

    // Bidi script parity: Python layout_script (setattr) accepts a non-numeric
    // "bad" string for bidi_level/base_bidi_level without raising. The
    // paragraph constructor calls int(base_bidi_level), so "bad" is ValueError.
    // Oracle: actual upstream 5e3dc6c95 Python layout_script behavior.
    #[test]
    fn script_path_bidi_cell_setter_bad_string_assignment_only() {
        // Python: setattr(cell,"bidi_level","bad") -> no error.
        let got = run_layout_script(serde_json::json!([
            ["new","t","Text",3.0,1.0],
            ["set","t","bidi_level","bad"]
        ]));
        let expected = serde_json::json!([null, null]);
        assert_eq!(got, expected);
        // Negative control: a valid numeric level is accepted and used.
        let ok = run_layout_script(serde_json::json!([
            ["new","t","Text",3.0,1.0],
            ["set","t","bidi_level",1],
            ["new","p","Paragraph",10.0,1,[0,0,0],1.0,null,null,null,0],
            ["call",null,"p","append_content",[{"ref":"t"}]],
            ["call","rem","p","distribute_content",null],
            ["line_boxes","p"]
        ]));
        assert_eq!(ok, serde_json::json!([null, null, null, null, null, [[null, null, 3.0, 1.0]]]));
    }

    #[test]
    fn script_path_bidi_cell_setter_bad_string_overwrite_before_use() {
        // Python: bad set accepted, overwritten by valid level before use.
        let got = run_layout_script(serde_json::json!([
            ["new","t","Text",3.0,1.0],
            ["set","t","bidi_level","bad"],
            ["set","t","bidi_level",1],
            ["new","p","Paragraph",10.0,1,[0,0,0],1.0,null,null,null,0],
            ["call",null,"p","append_content",[{"ref":"t"}]],
            ["call","rem","p","distribute_content",null],
            ["line_boxes","p"]
        ]));
        let expected = serde_json::json!([null, null, null, null, null, null, [[null, null, 3.0, 1.0]]]);
        assert_eq!(got, expected);
        // Negative control: if the "bad" set wrongly errored, the script would
        // record a TypeError at index 1 instead of null.
        assert_ne!(got[1], serde_json::json!({"error":"TypeError"}));
    }

    #[test]
    fn script_path_bidi_cell_setter_bad_string_then_consume() {
        // Python: bad string set accepted at assignment and layout still runs.
        // Later-consumption semantics of a non-numeric bidi_level string are not
        // representable in the typed Rust store (no silent coercion); this asserts
        // the observable script outcome (no error, layout completes).
        let got = run_layout_script(serde_json::json!([
            ["new","t","Text",3.0,1.0],
            ["set","t","bidi_level","bad"],
            ["new","p","Paragraph",10.0,1,[0,0,0],1.0,null,null,null,0],
            ["call",null,"p","append_content",[{"ref":"t"}]],
            ["call","rem","p","distribute_content",null],
            ["line_boxes","p"]
        ]));
        let expected = serde_json::json!([null, null, null, null, null, [[null, null, 3.0, 1.0]]]);
        assert_eq!(got, expected);
        // Negative control: assignment must not raise.
        assert_ne!(got[1], serde_json::json!({"error":"TypeError"}));
    }

    #[test]
    fn script_path_bidi_para_setter_bad_string_assignment_only() {
        // Python: setattr(para,"base_bidi_level","bad") -> no error (plain attr).
        let got = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",10.0],
            ["set","p","base_bidi_level","bad"]
        ]));
        let expected = serde_json::json!([null, null]);
        assert_eq!(got, expected);
        // Negative control: valid numeric set is accepted.
        let ok = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",10.0],
            ["set","p","base_bidi_level",1]
        ]));
        assert_eq!(ok, serde_json::json!([null, null]));
    }

    #[test]
    fn script_path_bidi_para_setter_bad_string_overwrite_before_use() {
        // Python: bad set accepted, overwritten by valid level before use.
        let got = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",10.0,1,[0,0,0],1.0,null,null,null,0],
            ["set","p","base_bidi_level","bad"],
            ["set","p","base_bidi_level",1],
            ["str2cells","s","t",3.0,0.5],
            ["call",null,"p","append_content",[{"ref":"s0"}]],
            ["call","rem","p","distribute_content",null],
            ["line_boxes","p"]
        ]));
        let expected = serde_json::json!([null, null, null, 1, null, null, [[null, null, 3.0, 1.0]]]);
        assert_eq!(got, expected);
        assert_ne!(got[1], serde_json::json!({"error":"TypeError"}));
    }

    #[test]
    fn script_path_bidi_para_setter_bad_string_then_consume() {
        // Python: bad setattr accepted (no effect on internal _base_bidi_level),
        // layout completes. The typed Rust store cannot represent a non-numeric
        // string; observable script outcome is matched (no error, layout completes).
        let got = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",10.0,1,[0,0,0],1.0,null,null,null,0],
            ["set","p","base_bidi_level","bad"],
            ["str2cells","s","t",3.0,0.5],
            ["call",null,"p","append_content",[{"ref":"s0"}]],
            ["call","rem","p","distribute_content",null],
            ["line_boxes","p"]
        ]));
        let expected = serde_json::json!([null, null, 1, null, null, [[null, null, 3.0, 1.0]]]);
        assert_eq!(got, expected);
        assert_ne!(got[1], serde_json::json!({"error":"TypeError"}));
    }

    #[test]
    fn script_path_bidi_para_constructor_bad_string_is_value_error() {
        // Python: int("bad") in Paragraph.__init__ raises ValueError.
        let got = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",10.0,1,[0,0,0],1.0,null,null,null,"bad"]
        ]));
        let err = got[0].get("error").and_then(|v| v.as_str()).unwrap_or("");
        assert!(err.starts_with("ValueError"), "expected ValueError, got {got:?}");
        // Negative control: numeric base_bidi_level is accepted.
        let ok = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",10.0,1,[0,0,0],1.0,null,null,null,1]
        ]));
        assert_eq!(ok, serde_json::json!([null]));
    }

    // Regression: valid then bad cell bidi setter must preserve assignment and
    // fail at consumption (Python TypeError), not silently keep prior valid.
    // Oracle: actual upstream 5e3dc6c95 Python layout_script behavior.
    #[test]
    fn script_path_bidi_cell_bad_overwrite_errors_at_consumption() {
        let got = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",20.0,1,[0,0,0],1.0,null,null,null,1],
            ["new","t0","Text",2.0,1.0],
            ["new","s0","Space",0.5],
            ["new","t1","Text",5.0,1.0],
            ["new","s1","Space",0.5],
            ["new","t2","Text",3.0,1.0],
            ["set","t0","bidi_level",1],
            ["set","t1","bidi_level",2],
            ["set","t2","bidi_level",1],
            ["set","t1","bidi_level","bad"],
            ["call",null,"p","append_content",[{"ref":"t0"},{"ref":"s0"},{"ref":"t1"},{"ref":"s1"},{"ref":"t2"}]],
            ["call","rem","p","distribute_content",null],
            ["call",null,"p","place",0.0,0.0],
            ["call",null,"p","render"],
            ["log"],
            ["line_boxes","p"]
        ]));
        // Assignment accepted.
        assert_eq!(got[9], serde_json::json!(null), "bad setter assignment must be accepted");
        // distribute_content does not consume bidi_level; place/render do.
        assert_eq!(got[11], serde_json::json!(null), "distribute_content should not error: {got:?}");
        assert_eq!(got[12].get("error"), Some(&serde_json::json!("TypeError")), "place must error on bad bidi_level: {got:?}");
        assert_eq!(got[13].get("error"), Some(&serde_json::json!("TypeError")), "render must error on bad bidi_level: {got:?}");
        assert_eq!(got[14], serde_json::json!([]));
        assert_eq!(got[15], serde_json::json!([[0.0, 0.0, 11.0, 1.0]]));
        // Negative control: valid case renders with bidi layout.
        let ok = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",20.0,1,[0,0,0],1.0,null,null,null,1],
            ["new","t0","Text",2.0,1.0,0,0,{"rect":"A"}],
            ["new","s0","Space",0.5],
            ["new","t1","Text",5.0,1.0,0,0,{"rect":"B"}],
            ["new","s1","Space",0.5],
            ["new","t2","Text",3.0,1.0,0,0,{"rect":"C"}],
            ["set","t0","bidi_level",1],
            ["set","t1","bidi_level",2],
            ["set","t2","bidi_level",1],
            ["call",null,"p","append_content",[{"ref":"t0"},{"ref":"s0"},{"ref":"t1"},{"ref":"s1"},{"ref":"t2"}]],
            ["call","rem","p","distribute_content",null],
            ["call",null,"p","place",0.0,0.0],
            ["call",null,"p","render"],
            ["log"],
            ["line_boxes","p"]
        ]));
        assert_eq!(ok[10], serde_json::json!(null));
        assert_eq!(ok[11], serde_json::json!(null));
        assert_eq!(ok[12], serde_json::json!(null));
        assert_eq!(ok[13], serde_json::json!(["A(0.0, -1.0, 2.0, 0.0)", "B(2.5, -1.0, 7.5, 0.0)", "C(8.0, -1.0, 11.0, 0.0)"]));
        assert_eq!(ok[14], serde_json::json!([[0.0, 0.0, 11.0, 1.0]]));
    }

    #[test]
    fn script_path_bidi_para_constructor_bad_string_exact_value_error_name() {
        // Oracle (Python 5e3dc6c95 layout_script): int("bad") in Paragraph.__init__
        // raises ValueError; the script error name is exactly "ValueError".
        let got = run_layout_script(serde_json::json!([
            ["new", "p", "Paragraph", 10.0, 1, [0, 0, 0], 1.0, null, null, null, "bad"]
        ]));
        assert_eq!(got, serde_json::json!([{ "error": "ValueError" }]));
    }

    // Regression: non-integer float cell bidi_level (e.g. 1.5, 3.14) must be
    // accepted by setter but raise TypeError at consumption (place/render),
    // matching Python layout_script (5e3dc6c95) where range() rejects float.
    // Constructor int() conversion and integral-float values differ.
    #[test]
    fn script_path_bidi_cell_non_integer_float_errors_at_consumption() {
        // 1.5: setter accepted, distribute ok, place/render TypeError.
        let got = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",40.0,1,[0,0,0],1.0,null,null,null,1],
            ["new","t0","Text",2.0,1.0],
            ["new","s0","Space",0.5],
            ["new","t1","Text",3.0,1.0],
            ["set","t0","bidi_level",1],
            ["set","t1","bidi_level",1.5],
            ["call",null,"p","append_content",[{"ref":"t0"},{"ref":"s0"},{"ref":"t1"}]],
            ["call","rem","p","distribute_content",null],
            ["call",null,"p","place",0.0,0.0],
            ["call",null,"p","render"],
            ["line_boxes","p"]
        ]));
        assert_eq!(got[5], serde_json::json!(null), "float setter must be accepted");
        assert_eq!(got[7], serde_json::json!(null), "distribute must not consume bidi_level");
        assert_eq!(got[8].get("error"), Some(&serde_json::json!("TypeError")), "place must error: {got:?}");
        assert_eq!(got[9].get("error"), Some(&serde_json::json!("TypeError")), "render must error: {got:?}");

        // 3.14 overwrite: valid then non-integer float preserves bad assignment.
        let got2 = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",40.0,1,[0,0,0],1.0,null,null,null,1],
            ["new","t0","Text",2.0,1.0],
            ["new","s0","Space",0.5],
            ["new","t1","Text",3.0,1.0],
            ["set","t0","bidi_level",1],
            ["set","t1","bidi_level",2],
            ["set","t1","bidi_level",3.14],
            ["call",null,"p","append_content",[{"ref":"t0"},{"ref":"s0"},{"ref":"t1"}]],
            ["call","rem","p","distribute_content",null],
            ["call",null,"p","place",0.0,0.0],
            ["call",null,"p","render"]
        ]));
        assert_eq!(got2[6], serde_json::json!(null), "overwrite float setter accepted");
        assert_eq!(got2[8], serde_json::json!(null), "distribute ok");
        assert_eq!(got2[9].get("error"), Some(&serde_json::json!("TypeError")), "place must error: {got2:?}");

        // Integral value is accepted (integer, not non-integer float).
        let ok = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",40.0,1,[0,0,0],1.0,null,null,null,1],
            ["new","t0","Text",2.0,1.0,0,0,{"rect":"A"}],
            ["new","s0","Space",0.5],
            ["new","t1","Text",3.0,1.0,0,0,{"rect":"B"}],
            ["set","t0","bidi_level",1],
            ["set","t1","bidi_level",2],
            ["call",null,"p","append_content",[{"ref":"t0"},{"ref":"s0"},{"ref":"t1"}]],
            ["call","rem","p","distribute_content",null],
            ["call",null,"p","place",0.0,0.0],
            ["call",null,"p","render"],
            ["log"]
        ]));
        assert_eq!(ok[8], serde_json::json!(null));
        assert_eq!(ok[9], serde_json::json!(null));

        // Constructor int conversion accepts numeric base_bidi_level (not setter).
        let ctor = run_layout_script(serde_json::json!([
            ["new","p","Paragraph",40.0,1,[0,0,0],1.0,null,null,null,1.5]
        ]));
        assert_eq!(ctor, serde_json::json!([null]), "constructor uses int conversion");
    }

    #[test]
    fn script_path_bidi_single_leaf_text_invalid_level_place_and_boxes() {
        // Oracle (Python 5e3dc6c95): single-leaf span with invalid bidi_level is
        // not consumed by reorder (n<=1 early return), so place succeeds and line
        // boxes are available.
        let got = run_layout_script(serde_json::json!([
            ["new", "p", "Paragraph", 20.0, 1, [0, 0, 0], 1.0, null, null, null, 1],
            ["new", "t0", "Text", 3.0, 1.0, 0, 0, {"rect": "A"}],
            ["set", "t0", "bidi_level", "bad"],
            ["call", null, "p", "append_content", [{"ref": "t0"}]],
            ["call", "rem", "p", "distribute_content", null],
            ["call", null, "p", "place", 0.0, 0.0],
            ["line_boxes", "p"]
        ]));
        assert_eq!(got[2], serde_json::json!(null), "bad setter accepted");
        assert_eq!(got[4], serde_json::json!(null), "distribute ok");
        assert_eq!(got[5], serde_json::json!(null), "place ok");
        assert_eq!(got[6], serde_json::json!([[0.0, 0.0, 3.0, 1.0]]));
    }

    #[test]
    fn script_path_bidi_single_leaf_fraction_invalid_level_place_and_boxes() {
        // Oracle (Python 5e3dc6c95): single-leaf Fraction with invalid bidi_level
        // is not consumed by reorder, so place succeeds and line boxes are available.
        let got = run_layout_script(serde_json::json!([
            ["new", "p", "Paragraph", 20.0, 1, [0, 0, 0], 1.0, null, null, null, 1],
            ["new", "top", "Text", 2.0, 0.7],
            ["new", "bot", "Text", 2.0, 0.7],
            ["new", "f0", "Fraction", {"ref": "top"}, {"ref": "bot"}, 0, 0, null],
            ["set", "f0", "bidi_level", "bad"],
            ["call", null, "p", "append_content", [{"ref": "f0"}]],
            ["call", "rem", "p", "distribute_content", null],
            ["call", null, "p", "place", 0.0, 0.0],
            ["line_boxes", "p"]
        ]));
        assert_eq!(got[4], serde_json::json!(null), "bad setter accepted");
        assert_eq!(got[6], serde_json::json!(null), "distribute ok");
        assert_eq!(got[7], serde_json::json!(null), "place ok");
        assert_eq!(got[8], serde_json::json!([[0.0, 0.0, 2.0, 1.68]]));
    }

    #[test]
    fn script_path_bidi_missing_renderer_attribute_error_at_render() {
        // Oracle (Python 5e3dc6c95): rendering a Text cell with no renderer raises
        // AttributeError.
        let got = run_layout_script(serde_json::json!([
            ["new", "p", "Paragraph", 20.0, 1, [0, 0, 0], 1.0, null, null, null, 0],
            ["new", "t0", "Text", 3.0, 1.0],
            ["call", null, "p", "append_content", [{"ref": "t0"}]],
            ["call", "rem", "p", "distribute_content", null],
            ["call", null, "p", "place", 0.0, 0.0],
            ["call", null, "p", "render"]
        ]));
        assert_eq!(got[4], serde_json::json!(null), "place ok");
        assert_eq!(got[5], serde_json::json!({ "error": "AttributeError" }));
    }

    #[test]
    fn script_path_bidi_multi_leaf_invalid_type_error_at_correct_operation() {
        // Oracle (Python 5e3dc6c95): multi-leaf span with invalid bidi_level
        // errors at consumption (place) with TypeError; distribute succeeds.
        let got = run_layout_script(serde_json::json!([
            ["new", "p", "Paragraph", 20.0, 1, [0, 0, 0], 1.0, null, null, null, 1],
            ["new", "t0", "Text", 2.0, 1.0, 0, 0, {"rect": "A"}],
            ["new", "s0", "Space", 0.5],
            ["new", "t1", "Text", 5.0, 1.0, 0, 0, {"rect": "B"}],
            ["new", "s1", "Space", 0.5],
            ["new", "t2", "Text", 3.0, 1.0, 0, 0, {"rect": "C"}],
            ["set", "t0", "bidi_level", 1],
            ["set", "t1", "bidi_level", "bad"],
            ["set", "t2", "bidi_level", 1],
            ["call", null, "p", "append_content", [{"ref": "t0"}, {"ref": "s0"}, {"ref": "t1"}, {"ref": "s1"}, {"ref": "t2"}]],
            ["call", "rem", "p", "distribute_content", null],
            ["call", null, "p", "place", 0.0, 0.0]
        ]));
        assert_eq!(got[7], serde_json::json!(null), "bad setter accepted");
        assert_eq!(got[10], serde_json::json!(null), "distribute ok");
        assert_eq!(
            got[11],
            serde_json::json!({ "error": "TypeError" }),
            "place is the correct consumption operation"
        );
    }
}
