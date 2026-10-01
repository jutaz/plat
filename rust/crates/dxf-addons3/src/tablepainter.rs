//! Port of `ezdxf.addons.tablepainter`.
//!
//! Cells render into a block layout of a `Drawing`; the TEXT lines of a text
//! cell follow `MTextSurrogate.render` (re-implemented here, because that
//! add-on lives in a crate this one must not depend on).

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::Id;
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_math::Vec3;
use dxf_render::mesh::round_vec;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

type Res<T> = Result<T, PyErr>;

pub const DEFAULT_TABLE_BG_LAYER: &str = "TABLEBACKGROUND";
pub const DEFAULT_TABLE_FG_LAYER: &str = "TABLECONTENT";
pub const DEFAULT_TABLE_GRID_LAYER: &str = "TABLEGRID";
const BYLAYER: i64 = 256;
const LINEWEIGHT_BYLAYER: i64 = -1;
const DEFAULT_BORDER_COLOR: i64 = 5;
const DEFAULT_BORDER_PRIORITY: i64 = 50;
const NEW_BORDER_PRIORITY: i64 = 100;
const TOP_CENTER: i64 = 2;
const MIRROR_NONE: i64 = 0;

fn num(v: &Value) -> Res<f64> {
    v.as_f64().ok_or(PyErr::TypeError)
}

fn int(v: &Value) -> Res<i64> {
    v.as_i64().ok_or(PyErr::TypeError)
}

fn string(v: &Value) -> Res<String> {
    v.as_str().map(String::from).ok_or(PyErr::TypeError)
}

fn boolean(v: &Value) -> Res<bool> {
    v.as_bool().ok_or(PyErr::TypeError)
}

/// `list[index]` including negative indices.
fn py_index(len: usize, index: i64) -> Res<usize> {
    let idx = if index < 0 { index + len as i64 } else { index };
    if idx < 0 || idx >= len as i64 {
        return Err(PyErr::IndexError);
    }
    Ok(idx as usize)
}

/// `MAP_MTEXT_ALIGN_TO_FLAGS`: (halign, valign)
fn align_flags(align: i64) -> (usize, usize) {
    let n = align - 1;
    let valign = [3, 2, 1][(n / 3) as usize];
    ((n % 3) as usize, valign)
}

#[derive(Clone, Debug)]
pub struct BorderStyle {
    pub status: bool,
    pub color: i64,
    pub linetype: String,
    pub lineweight: i64,
    pub priority: i64,
}

impl Default for BorderStyle {
    fn default() -> Self {
        BorderStyle {
            status: true,
            color: DEFAULT_BORDER_COLOR,
            linetype: "BYLAYER".into(),
            lineweight: LINEWEIGHT_BYLAYER,
            priority: DEFAULT_BORDER_PRIORITY,
        }
    }
}

impl BorderStyle {
    /// `TablePainter.new_border_style(**args)`.
    pub fn from_new_args(args: &Value) -> Res<BorderStyle> {
        let mut b = BorderStyle { status: true, color: BYLAYER, linetype: "BYLAYER".into(), lineweight: LINEWEIGHT_BYLAYER, priority: NEW_BORDER_PRIORITY };
        for (k, v) in args.as_object().ok_or(PyErr::TypeError)? {
            match k.as_str() {
                "color" => b.color = int(v)?,
                "status" => b.status = boolean(v)?,
                "priority" => b.priority = int(v)?,
                "linetype" => b.linetype = string(v)?,
                "lineweight" => b.lineweight = int(v)?,
                _ => return Err(PyErr::TypeError),
            }
        }
        Ok(b)
    }

    pub fn to_json(&self) -> Value {
        json!({"status": self.status, "color": self.color, "linetype": self.linetype, "lineweight": self.lineweight, "priority": self.priority})
    }
}

#[derive(Clone, Debug)]
pub struct CellStyle {
    pub text_style: String,
    pub char_height: f64,
    pub line_spacing: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub text_color: i64,
    pub rotation: f64,
    pub stacked: bool,
    pub align: i64,
    pub margin_x: f64,
    pub margin_y: f64,
    pub bg_color: Option<i64>,
    pub left: BorderStyle,
    pub top: BorderStyle,
    pub right: BorderStyle,
    pub bottom: BorderStyle,
}

impl CellStyle {
    pub fn new() -> CellStyle {
        CellStyle {
            text_style: "STANDARD".into(),
            char_height: 0.7,
            line_spacing: 1.5,
            scale_x: 1.0,
            scale_y: 1.0,
            text_color: BYLAYER,
            rotation: 0.0,
            stacked: false,
            align: TOP_CENTER,
            margin_x: 0.1,
            margin_y: 0.1,
            bg_color: None,
            left: BorderStyle::default(),
            top: BorderStyle::default(),
            right: BorderStyle::default(),
            bottom: BorderStyle::default(),
        }
    }

    /// `CellStyle.__setitem__`
    pub fn set(&mut self, key: &str, v: &Value) -> Res<()> {
        match key {
            "text_style" => self.text_style = string(v)?,
            "char_height" => self.char_height = num(v)?,
            "line_spacing" => self.line_spacing = num(v)?,
            "scale_x" => self.scale_x = num(v)?,
            "scale_y" => self.scale_y = num(v)?,
            "text_color" => self.text_color = int(v)?,
            "rotation" => self.rotation = num(v)?,
            "stacked" => self.stacked = boolean(v)?,
            "align" => self.align = int(v)?,
            "margin_x" => self.margin_x = num(v)?,
            "margin_y" => self.margin_y = num(v)?,
            "bg_color" => self.bg_color = if v.is_null() { None } else { Some(int(v)?) },
            "left" => self.left = BorderStyle::from_new_args(v)?,
            "top" => self.top = BorderStyle::from_new_args(v)?,
            "right" => self.right = BorderStyle::from_new_args(v)?,
            "bottom" => self.bottom = BorderStyle::from_new_args(v)?,
            _ => return Err(PyErr::KeyError),
        }
        Ok(())
    }

    pub fn update(&mut self, data: &Value) -> Res<()> {
        for (k, v) in data.as_object().ok_or(PyErr::TypeError)? {
            self.set(k, v)?;
        }
        Ok(())
    }

    pub fn set_border_status(&mut self, left: bool, right: bool, top: bool, bottom: bool) {
        self.left.status = left;
        self.right.status = right;
        self.top.status = top;
        self.bottom.status = bottom;
    }

    pub fn set_border_style(&mut self, style: &BorderStyle, left: bool, right: bool, top: bool, bottom: bool) {
        for (target, flag) in [(&mut self.left, left), (&mut self.right, right), (&mut self.top, top), (&mut self.bottom, bottom)] {
            if flag {
                *target = style.clone();
            }
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "text_style": self.text_style, "char_height": self.char_height, "line_spacing": self.line_spacing,
            "scale_x": self.scale_x, "scale_y": self.scale_y, "text_color": self.text_color,
            "rotation": self.rotation, "stacked": self.stacked, "align": self.align,
            "margin_x": self.margin_x, "margin_y": self.margin_y, "bg_color": self.bg_color,
            "left": self.left.to_json(), "top": self.top.to_json(), "right": self.right.to_json(), "bottom": self.bottom.to_json(),
        })
    }
}

impl Default for CellStyle {
    fn default() -> Self {
        CellStyle::new()
    }
}

#[derive(Clone, Debug)]
pub enum CellKind {
    Empty,
    /// Test double of the upstream `MockCell(CustomCell)`: render only counts calls.
    Mock,
    Text(String),
    Block { name: String, attribs: Vec<(String, String)> },
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub kind: CellKind,
    pub stylename: String,
    pub span: (i64, i64),
}

impl Cell {
    fn new(kind: CellKind, stylename: &str, span: (i64, i64)) -> Cell {
        Cell { kind, stylename: stylename.into(), span: (span.0.max(1), span.1.max(1)) }
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({"span": [self.span.0, self.span.1], "style": self.stylename});
        match &self.kind {
            CellKind::Empty | CellKind::Mock => v["kind"] = json!("cell"),
            CellKind::Text(t) => {
                v["kind"] = json!("text");
                v["text"] = json!(t);
            }
            CellKind::Block { name, attribs } => {
                v["kind"] = json!("block");
                v["block"] = json!(name);
                v["attribs"] = json!(attribs);
            }
        }
        v
    }
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub pos: (i64, i64),
    pub span: (i64, i64),
    pub stylename: String,
}

pub struct TablePainter {
    pub insert: [f64; 2],
    pub nrows: i64,
    pub ncols: i64,
    pub row_heights: Vec<f64>,
    pub col_widths: Vec<f64>,
    pub styles: BTreeMap<String, CellStyle>,
    pub cells: BTreeMap<(i64, i64), Cell>,
    pub frames: Vec<Frame>,
    empty_cell: Cell,
    pub mock_counter: std::cell::Cell<i64>,
}

impl TablePainter {
    pub fn new(insert: [f64; 2], nrows: i64, ncols: i64, cell_width: f64, cell_height: f64, default_grid: bool) -> TablePainter {
        let mut styles = BTreeMap::new();
        let mut default_style = CellStyle::new();
        if !default_grid {
            default_style.set_border_status(false, false, false, false);
        }
        styles.insert("default".to_string(), default_style);
        TablePainter {
            insert,
            nrows,
            ncols,
            row_heights: vec![cell_height; nrows.max(0) as usize],
            col_widths: vec![cell_width; ncols.max(0) as usize],
            styles,
            cells: BTreeMap::new(),
            frames: Vec::new(),
            empty_cell: Cell::new(CellKind::Empty, "default", (1, 1)),
            mock_counter: std::cell::Cell::new(0),
        }
    }

    pub fn set_col_width(&mut self, index: i64, value: f64) -> Res<()> {
        let i = py_index(self.col_widths.len(), index)?;
        self.col_widths[i] = value;
        Ok(())
    }

    pub fn set_row_height(&mut self, index: i64, value: f64) -> Res<()> {
        let i = py_index(self.row_heights.len(), index)?;
        self.row_heights[i] = value;
        Ok(())
    }

    pub fn table_width(&self) -> f64 {
        self.col_widths.iter().fold(0.0, |a, b| a + b)
    }

    pub fn table_height(&self) -> f64 {
        self.row_heights.iter().fold(0.0, |a, b| a + b)
    }

    pub fn validate_index(&self, row: i64, col: i64) -> Res<(i64, i64)> {
        if row < 0 || row >= self.nrows || col < 0 || col >= self.ncols {
            return Err(PyErr::IndexError);
        }
        Ok((row, col))
    }

    pub fn set_cell(&mut self, row: i64, col: i64, cell: Cell) -> Res<()> {
        let key = self.validate_index(row, col)?;
        self.cells.insert(key, cell);
        Ok(())
    }

    pub fn mock_cell(&mut self, row: i64, col: i64, span: (i64, i64), style: &str) -> Res<()> {
        self.set_cell(row, col, Cell::new(CellKind::Mock, style, span))
    }

    pub fn text_cell(&mut self, row: i64, col: i64, text: &str, span: (i64, i64), style: &str) -> Res<()> {
        self.set_cell(row, col, Cell::new(CellKind::Text(text.into()), style, span))
    }

    pub fn block_cell(&mut self, row: i64, col: i64, block: &str, span: (i64, i64), attribs: Vec<(String, String)>, style: &str) -> Res<()> {
        self.set_cell(row, col, Cell::new(CellKind::Block { name: block.into(), attribs }, style, span))
    }

    pub fn get_cell(&self, row: i64, col: i64) -> Res<&Cell> {
        let key = self.validate_index(row, col)?;
        Ok(self.cells.get(&key).unwrap_or(&self.empty_cell))
    }

    pub fn frame(&mut self, row: i64, col: i64, width: i64, height: i64, style: &str) {
        self.frames.push(Frame { pos: (row, col), span: (height, width), stylename: style.into() });
    }

    pub fn new_cell_style(&mut self, name: &str, kwargs: &Value) -> Res<()> {
        let mut style = self.get_cell_style("default")?.clone();
        style.update(kwargs)?;
        self.styles.insert(name.into(), style);
        Ok(())
    }

    pub fn get_cell_style(&self, name: &str) -> Res<&CellStyle> {
        self.styles.get(name).ok_or(PyErr::KeyError)
    }

    pub fn style_mut(&mut self, name: &str) -> Res<&mut CellStyle> {
        self.styles.get_mut(name).ok_or(PyErr::KeyError)
    }

    fn cell_style(&self, cell: &Cell) -> Res<&CellStyle> {
        self.get_cell_style(&cell.stylename)
    }

    pub fn visible_cells(&self, vm: &VisibilityMap) -> Res<Vec<(i64, i64, &Cell)>> {
        vm.visible().into_iter().map(|(r, c)| Ok((r, c, self.get_cell(r, c)?))).collect()
    }

    pub fn render(&mut self, doc: &mut Drawing, layout: Id, insert: Option<[f64; 2]>) -> Res<()> {
        let backup = self.insert;
        if let Some(i) = insert {
            self.insert = i;
        }
        let vm = VisibilityMap::new(self)?;
        let grid = Grid::new(self);
        for (row, col, cell) in self.visible_cells(&vm)? {
            grid.render_cell_background(self, doc, layout, row, col, cell)?;
            grid.render_cell_content(self, doc, layout, row, col, cell)?;
        }
        grid.render_lines(self, doc, layout, &vm)?;
        self.insert = backup;
        Ok(())
    }

    pub fn state_json(&self) -> Value {
        let cells: BTreeMap<String, Value> = self.cells.iter().map(|((r, c), cell)| (format!("{r},{c}"), cell.to_json())).collect();
        let styles: BTreeMap<&String, Value> = self.styles.iter().map(|(k, s)| (k, s.to_json())).collect();
        let frames: Vec<Value> = self.frames.iter().map(|f| json!({"pos": [f.pos.0, f.pos.1], "span": [f.span.0, f.span.1], "style": f.stylename})).collect();
        json!({
            "col_widths": self.col_widths, "row_heights": self.row_heights,
            "table_width": self.table_width(), "table_height": self.table_height(),
            "cells": cells, "styles": styles, "frames": frames,
        })
    }
}

pub struct VisibilityMap {
    nrows: i64,
    ncols: i64,
    hidden: BTreeSet<(i64, i64)>,
}

impl VisibilityMap {
    pub fn new(table: &TablePainter) -> Res<VisibilityMap> {
        let mut vm = VisibilityMap { nrows: table.nrows, ncols: table.ncols, hidden: BTreeSet::new() };
        // lazily evaluated like the Python generator: cells hidden by an
        // earlier span are skipped
        for row in 0..vm.nrows {
            for col in 0..vm.ncols {
                if !vm.is_visible(row, col) {
                    continue;
                }
                let span = table.get_cell(row, col)?.span;
                vm.set_span_visibility(row, col, span);
            }
        }
        Ok(vm)
    }

    fn set_span_visibility(&mut self, row: i64, col: i64, span: (i64, i64)) {
        if span != (1, 1) {
            for rowx in 0..span.0 {
                for colx in 0..span.1 {
                    self.hidden.insert((row + rowx, col + colx));
                }
            }
        }
        self.hidden.remove(&(row, col));
    }

    pub fn is_visible(&self, row: i64, col: i64) -> bool {
        !self.hidden.contains(&(row, col))
    }

    pub fn visible(&self) -> Vec<(i64, i64)> {
        let mut out = Vec::new();
        for row in 0..self.nrows {
            for col in 0..self.ncols {
                if self.is_visible(row, col) {
                    out.push((row, col));
                }
            }
        }
        out
    }
}

pub fn sum_fields(start: f64, fields: &[f64], sign: f64) -> Vec<f64> {
    let mut position = start;
    let mut out = vec![position];
    for element in fields {
        position += element * sign;
        out.push(position);
    }
    out
}

fn floats(values: &[f64]) -> PyVal {
    PyVal::List(values.iter().map(|x| PyVal::Float(*x)).collect())
}

fn at(list: &[f64], index: i64) -> Res<f64> {
    list.get(py_index(list.len(), index)?).copied().ok_or(PyErr::IndexError)
}

pub struct Grid {
    pub col_pos: Vec<f64>,
    pub row_pos: Vec<f64>,
    ncols: i64,
}

impl Grid {
    pub fn new(table: &TablePainter) -> Grid {
        Grid {
            col_pos: sum_fields(table.insert[0], &table.col_widths, 1.0),
            row_pos: sum_fields(table.insert[1], &table.row_heights, -1.0),
            ncols: table.ncols,
        }
    }

    /// (left, right, top, bottom)
    pub fn cell_coords(&self, row: i64, col: i64, span: (i64, i64)) -> Res<(f64, f64, f64, f64)> {
        let top = at(&self.row_pos, row)?;
        let bottom = at(&self.row_pos, row + span.0)?;
        let left = at(&self.col_pos, col)?;
        let right = at(&self.col_pos, col + span.1)?;
        Ok((left, right, top, bottom))
    }

    pub fn render_cell_background(&self, table: &TablePainter, doc: &mut Drawing, layout: Id, row: i64, col: i64, cell: &Cell) -> Res<()> {
        let style = table.cell_style(cell)?;
        let Some(bg) = style.bg_color else { return Ok(()) };
        let (left, right, top, bottom) = self.cell_coords(row, col, cell.span)?;
        let points = PyVal::Tuple(vec![floats(&[left, top]), floats(&[left, bottom]), floats(&[right, top]), floats(&[right, bottom])]);
        let attribs: Attribs = vec![("color".into(), PyVal::Int(bg)), ("layer".into(), PyVal::Str(DEFAULT_TABLE_BG_LAYER.into()))];
        let version = doc.tables.version.clone();
        let args = Args { positional: vec![points], ..Args::default() };
        factories::add(&mut doc.tables.db, &version, layout, "add_solid", &args, &attribs)?;
        Ok(())
    }

    pub fn render_cell_content(&self, table: &TablePainter, doc: &mut Drawing, layout: Id, row: i64, col: i64, cell: &Cell) -> Res<()> {
        let coords = self.cell_coords(row, col, cell.span)?;
        render_cell(table, cell, doc, layout, coords, DEFAULT_TABLE_FG_LAYER)
    }

    pub fn render_lines(&self, table: &TablePainter, doc: &mut Drawing, layout: Id, vm: &VisibilityMap) -> Res<()> {
        let default_style = table.get_cell_style("default")?;
        let count = ((table.nrows + 1) * (table.ncols + 1)).max(0) as usize;
        let mut borders = Borders { x: vec![default_style.top.clone(); count], y: vec![default_style.left.clone(); count], ncols: self.ncols };
        let no_border = BorderStyle { status: false, color: 0, linetype: "BYLAYER".into(), lineweight: LINEWEIGHT_BYLAYER, priority: 999 };
        for frame in &table.frames {
            let style = table.get_cell_style(&frame.stylename)?;
            let (top_row, left_col) = frame.pos;
            borders.set_rect(top_row, top_row + frame.span.0, left_col, left_col + frame.span.1, style)?;
        }
        for (row, col, cell) in table.visible_cells(vm)? {
            let style = table.cell_style(cell)?;
            let (bottom_row, right_col) = (row + cell.span.0, col + cell.span.1);
            borders.set_rect(row, bottom_row, col, right_col, style)?;
            borders.set_inner(row, bottom_row, col, right_col, &no_border)?;
        }
        self.render_borders(table, doc, layout, &borders)
    }

    fn render_borders(&self, table: &TablePainter, doc: &mut Drawing, layout: Id, borders: &Borders) -> Res<()> {
        let version = doc.tables.version.clone();
        let mut line = |start: [f64; 2], end: [f64; 2], style: &BorderStyle| -> Res<()> {
            if !style.status {
                return Ok(());
            }
            let attribs: Attribs = vec![
                ("layer".into(), PyVal::Str(DEFAULT_TABLE_GRID_LAYER.into())),
                ("color".into(), PyVal::Int(style.color)),
                ("linetype".into(), PyVal::Str(style.linetype.clone())),
                ("lineweight".into(), PyVal::Int(style.lineweight)),
            ];
            let args = Args { positional: vec![floats(&start), floats(&end)], ..Args::default() };
            factories::add(&mut doc.tables.db, &version, layout, "add_line", &args, &attribs)?;
            Ok(())
        };
        for row in 0..=table.nrows {
            let y = at(&self.row_pos, row)?;
            for col in 0..table.ncols {
                let (left, right) = (at(&self.col_pos, col)?, at(&self.col_pos, col + 1)?);
                line([left, y], [right, y], borders.get(&borders.x, row, col)?)?;
            }
        }
        for col in 0..=table.ncols {
            let x = at(&self.col_pos, col)?;
            for row in 0..table.nrows {
                let (top, bottom) = (at(&self.row_pos, row)?, at(&self.row_pos, row + 1)?);
                line([x, top], [x, bottom], borders.get(&borders.y, row, col)?)?;
            }
        }
        Ok(())
    }
}

struct Borders {
    x: Vec<BorderStyle>,
    y: Vec<BorderStyle>,
    ncols: i64,
}

impl Borders {
    fn index(&self, borders: &[BorderStyle], row: i64, col: i64) -> Res<usize> {
        let i = row * (self.ncols + 1) + col;
        py_index(borders.len(), i)
    }

    fn get<'a>(&self, borders: &'a [BorderStyle], row: i64, col: i64) -> Res<&'a BorderStyle> {
        Ok(&borders[self.index(borders, row, col)?])
    }

    fn set_x(&mut self, row: i64, col: i64, style: &BorderStyle) -> Res<()> {
        let i = self.index(&self.x, row, col)?;
        if style.priority >= self.x[i].priority {
            self.x[i] = style.clone();
        }
        Ok(())
    }

    fn set_y(&mut self, row: i64, col: i64, style: &BorderStyle) -> Res<()> {
        let i = self.index(&self.y, row, col)?;
        if style.priority >= self.y[i].priority {
            self.y[i] = style.clone();
        }
        Ok(())
    }

    fn set_inner(&mut self, top_row: i64, bottom_row: i64, left_col: i64, right_col: i64, style: &BorderStyle) -> Res<()> {
        if bottom_row - top_row > 1 {
            for col in left_col..right_col {
                for row in top_row + 1..bottom_row {
                    self.set_x(row, col, style)?;
                }
            }
        }
        if right_col - left_col > 1 {
            for row in top_row..bottom_row {
                for col in left_col + 1..right_col {
                    self.set_y(row, col, style)?;
                }
            }
        }
        Ok(())
    }

    fn set_rect(&mut self, top_row: i64, bottom_row: i64, left_col: i64, right_col: i64, style: &CellStyle) -> Res<()> {
        for col in left_col..right_col {
            self.set_x(top_row, col, &style.top)?;
            self.set_x(bottom_row, col, &style.bottom)?;
        }
        for row in top_row..bottom_row {
            self.set_y(row, left_col, &style.left)?;
            self.set_y(row, right_col, &style.right)?;
        }
        Ok(())
    }
}

/// `Cell.get_workspace_coords`, then the (x, y) anchor of the cell alignment.
fn anchor(style: &CellStyle, coords: (f64, f64, f64, f64)) -> (f64, f64, (f64, f64)) {
    let (left, right, top, bottom) = (coords.0 + style.margin_x, coords.1 - style.margin_x, coords.2 - style.margin_y, coords.3 + style.margin_y);
    let (h_align, v_align) = align_flags(style.align);
    let xpos = [left, (left + right) / 2.0, right][h_align];
    let ypos = [bottom, (bottom + top) / 2.0, top][v_align - 1];
    (xpos, ypos, (0.0, 0.0))
}

fn render_cell(table: &TablePainter, cell: &Cell, doc: &mut Drawing, layout: Id, coords: (f64, f64, f64, f64), layer: &str) -> Res<()> {
    match &cell.kind {
        CellKind::Empty => Ok(()),
        CellKind::Mock => {
            table.mock_counter.set(table.mock_counter.get() + 1);
            Ok(())
        }
        CellKind::Text(text) => {
            if text.is_empty() {
                return Ok(());
            }
            let style = table.cell_style(cell)?;
            let (xpos, ypos, _) = anchor(style, coords);
            let (mut rotation, mut text) = (style.rotation, text.clone());
            if style.stacked {
                rotation = 0.0;
                text = text.replace('\n', " ").chars().map(String::from).collect::<Vec<_>>().join("\n");
            }
            render_mtext_surrogate(doc, layout, &text, (xpos, ypos), style, rotation, layer)
        }
        CellKind::Block { name, attribs } => {
            let style = table.cell_style(cell)?;
            let (xpos, ypos, _) = anchor(style, coords);
            let dxfattribs: Attribs = vec![
                ("xscale".into(), PyVal::Float(style.scale_x)),
                ("yscale".into(), PyVal::Float(style.scale_y)),
                ("rotation".into(), PyVal::Float(style.rotation)),
                ("layer".into(), PyVal::Str(layer.into())),
            ];
            dxf_doc::blockref::add_auto_blockref(&mut doc.tables, &mut doc.blocks, layout, &PyVal::Str(name.clone()), &floats(&[xpos, ypos]), attribs, &dxfattribs)?;
            Ok(())
        }
    }
}

/// `MTextSurrogate(...).render(layout)` for the cell text.
fn render_mtext_surrogate(doc: &mut Drawing, layout: Id, text: &str, insert: (f64, f64), style: &CellStyle, rotation: f64, layer: &str) -> Res<()> {
    let lines: Vec<&str> = text.split('\n').collect();
    let line_height = style.char_height * style.line_spacing;
    let (halign, valign) = align_flags(style.align);
    let version = doc.tables.version.clone();
    let rotate = |p: Vec3| {
        let (dx, dy) = (p.x - insert.0, p.y - insert.1);
        let beta = rotation.to_radians();
        let x = insert.0 + dx * beta.cos() - dy * beta.sin();
        let y = insert.1 + dy * beta.cos() + dx * beta.sin();
        let r = round_vec(Vec3::from_xyz(x, y, 0.0), 6);
        [r.x, r.y, p.z]
    };
    let align_point = |n: usize| -> [f64; 3] {
        let (x, mut y) = insert;
        let ln = n as f64;
        match style.align {
            1..=3 => y -= ln * line_height,
            4..=6 => {
                let y0 = ln * line_height;
                let full_height = (lines.len() - 1) as f64 * line_height;
                y += (full_height / 2.0) - y0;
            }
            _ => y += (lines.len() - 1 - n) as f64 * line_height,
        }
        rotate(Vec3::from_xyz(x, y, 0.0))
    };
    for (n, line) in lines.iter().enumerate() {
        let point = if lines.len() > 1 { align_point(n) } else { [insert.0, insert.1, 0.0] };
        let attribs: Attribs = vec![
            ("insert".into(), floats(&point)),
            ("align_point".into(), floats(&point)),
            ("layer".into(), PyVal::Str(layer.into())),
            ("color".into(), PyVal::Int(style.text_color)),
            ("style".into(), PyVal::Str(style.text_style.clone())),
            ("height".into(), PyVal::Float(style.char_height)),
            ("width".into(), PyVal::Float(style.scale_x)),
            ("text_generation_flag".into(), PyVal::Int(MIRROR_NONE)),
            ("rotation".into(), PyVal::Float(rotation)),
            ("oblique".into(), PyVal::Float(0.0)),
            ("halign".into(), PyVal::Int(halign as i64)),
            ("valign".into(), PyVal::Int(valign as i64)),
        ];
        let args = Args { positional: vec![PyVal::Str((*line).to_string())], ..Args::default() };
        factories::add(&mut doc.tables.db, &version, layout, "add_text", &args, &attribs)?;
    }
    Ok(())
}
