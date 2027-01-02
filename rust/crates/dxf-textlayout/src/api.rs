//! Typed construction/driving API of the layout engine (used by MTEXT renderers).

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlueKind {
    Space,
    NonBreakingSpace,
    Tabulator,
}

impl World {
    pub fn new_text(&mut self, width: f64, height: f64, valign: i64, stroke: i64, renderer: Option<Renderer>) -> Id {
        self.push(Node::Text { cc: Cc::new(width, height, valign, renderer), stroke })
    }

    pub fn new_fraction_cell(
        &mut self,
        top: Id,
        bottom: Id,
        stacking: i64,
        valign: i64,
        renderer: Option<Renderer>,
    ) -> Res<Id> {
        self.new_fraction(top, bottom, stacking, valign, renderer)
    }

    pub fn new_glue_cell(&mut self, kind: GlueKind, width: f64, min: Option<f64>, max: Option<f64>) -> Id {
        let kind = match kind {
            GlueKind::Space => GK::Space,
            GlueKind::NonBreakingSpace => GK::Nbsp,
            GlueKind::Tabulator => GK::Tab,
        };
        self.new_glue(kind, width, min, max)
    }

    pub fn is_content_cell(&self, id: Id) -> bool {
        self.is_content(id)
    }

    pub fn set_cell_bidi_level(&mut self, id: Id, level: i32) {
        let is_ws = self.cell_is_bidi_ws(id);
        self.set_cell_bidi(id, level, is_ws);
    }

    pub fn set_paragraph_base_bidi_level(&mut self, id: Id, level: i32) {
        self.set_para_base_bidi(id, level);
    }

    pub fn new_paragraph_cell(&mut self, align: i64, indent: [f64; 3], line_spacing: f64, tabs: Vec<(f64, i64)>) -> Id {
        self.push(Node::Para(Para {
            c: Cont { fx: None, fy: None, cw: None, ch: None, margins: [0.0; 4], renderer: None },
            align,
            indent,
            ls: line_spacing,
            tabs,
            cells: vec![],
            lines: vec![],
            last: 0.0,
        }))
    }

    pub fn append_content(&mut self, para: Id, cells: &[Id]) -> Res<()> {
        self.para_mut(para)?.cells.extend_from_slice(cells);
        Ok(())
    }

    pub fn new_empty_paragraph(&mut self, cap_height: f64, line_spacing: f64) -> Id {
        self.push(Node::Empty { height: cap_height, width: 0.0, last: leading(cap_height, line_spacing) - cap_height })
    }

    pub fn new_layout(&mut self, width: Option<f64>) -> Id {
        self.push(Node::Lay(Lay {
            c: Cont { fx: None, fy: None, cw: width, ch: None, margins: [0.0; 4], renderer: None },
            ref_width: width,
            cur: 0,
            cols: vec![],
        }))
    }

    pub fn layout_append_column(
        &mut self,
        lay: Id,
        width: Option<f64>,
        height: Option<f64>,
        gutter: f64,
        renderer: Option<Renderer>,
    ) -> Res<Id> {
        let reference = match &self.nodes[lay] {
            Node::Lay(l) => l.ref_width,
            _ => return fail("AttributeError"),
        };
        let width = match width {
            Some(w) if w != 0.0 => Some(w),
            _ => reference,
        };
        let column = self.push(Node::Col(Col {
            c: Cont { fx: None, fy: None, cw: width, ch: height, margins: [0.0; 4], renderer },
            gutter,
            paras: vec![],
        }));
        if let Node::Lay(l) = &mut self.nodes[lay] {
            l.cols.push(column);
        }
        Ok(column)
    }

    pub fn layout_add_paragraphs(&mut self, lay: Id, paragraphs: &[Id]) -> Res<()> {
        self.layout_append_paragraphs(lay, paragraphs)
    }

    pub fn layout_next_column(&mut self, lay: Id) -> Res<()> {
        let (cur, len) = match &mut self.nodes[lay] {
            Node::Lay(l) => {
                l.cur += 1;
                (l.cur, l.cols.len())
            }
            _ => return fail("AttributeError"),
        };
        if cur as usize >= len {
            self.layout_new_column(lay)?;
        }
        Ok(())
    }

    /// `Layout.place(x, y, align)`.
    pub fn layout_place(&mut self, lay: Id, x: f64, y: f64, align: i64) -> Res<()> {
        let (width, height) = (self.total_width(lay)?, self.total_height(lay)?);
        let (left, top) = insert_location(align as f64, width, height);
        self.place(lay, x + left, y + top)
    }
}

impl World {
    /// `list(layout)`: the column ids of a layout.
    pub fn layout_columns(&self, lay: Id) -> Res<Vec<Id>> {
        match &self.nodes[lay] {
            Node::Lay(l) => Ok(l.cols.clone()),
            _ => fail("AttributeError"),
        }
    }

    pub fn cell_total_width(&self, id: Id) -> Res<f64> {
        self.total_width(id)
    }

    pub fn cell_total_height(&self, id: Id) -> Res<f64> {
        self.total_height(id)
    }

    /// `Column.gutter` (0 for other containers).
    pub fn cell_gutter(&self, id: Id) -> f64 {
        self.gutter(id)
    }
}
