//! Op-script driver for the text layout engine (used by the parity tests):
//! objects are created and driven by JSON op lists, all renderers append to
//! one shared log.

use super::*;
use std::cell::RefCell;
use std::rc::Rc;

pub type R = Result<Value, String>;

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "layout_script" => Ok(script(&a[0])),
        "estimate_mtext_extents" => {
            let f = |i: usize| a[i].as_f64().expect("number");
            let font = dxf_fonts::fonts::MonospaceFont::new(
                f(1),
                f(2),
                0.0,
                dxf_fonts::fonts::DESCENDER_FACTOR,
                dxf_fonts::fonts::X_HEIGHT_FACTOR,
            );
            let (w, h) = crate::estimate::estimate_with_safety(
                a[0].as_str().expect("content"),
                &font,
                f(3),
                f(4),
                f(5),
            );
            Ok(json!([w, h]))
        }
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

struct LogRenderer {
    name: String,
    stroke: bool,
    log: Rc<RefCell<Vec<String>>>,
}

impl ContentRenderer for LogRenderer {
    fn render(&mut self, l: f64, b: f64, rt: f64, t: f64, _m: Option<&Matrix44>) -> Res<()> {
        self.log
            .borrow_mut()
            .push(format!("{}({l:.1}, {b:.1}, {rt:.1}, {t:.1})", self.name));
        Ok(())
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, _m: Option<&Matrix44>) -> Res<()> {
        let mut log = self.log.borrow_mut();
        if !self.stroke {
            log.push(format!("LINE({x1:.1}, {y1:.1})TO({x2:.1}, {y2:.1})"));
            return Ok(());
        }
        let length = x2 - x1;
        let location = if y1 < -1.0 {
            "UNDERLINE"
        } else if y1 > 0.0 {
            "OVERLINE"
        } else {
            "STRIKE_THROUGH"
        };
        log.push(format!("{}({location}, {length:.1})", self.name));
        Ok(())
    }
}

impl World {
    fn log_rend(&self, name: &str, stroke: bool) -> Renderer {
        Rc::new(RefCell::new(LogRenderer {
            name: name.to_string(),
            stroke,
            log: self.log.clone(),
        }))
    }

    fn log_renderer(&self, name: &str, stroke: bool) -> Arg {
        Arg::Rend(self.log_rend(name, stroke))
    }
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
    Rend(Renderer),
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
            Arg::Rend(r) => Ok(Some(r.clone())),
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
fn margins_of(a: &[Arg], i: usize) -> Res<[f64; 4]> {
    match a.get(i) {
        None | Some(Arg::Null) => Ok([0.0; 4]),
        Some(m) => Ok(resolve_margins(&m.nums()?)),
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
            Value::Array(items) => {
                Arg::List(items.iter().map(|i| self.conv(i)).collect::<Res<_>>()?)
            }
            Value::Object(o) => {
                if let Some(n) = o.get("ref") {
                    Arg::Ref(self.lookup(n.as_str().unwrap_or_default())?)
                } else if let Some(n) = o.get("rect") {
                    self.log_renderer(n.as_str().unwrap_or_default(), false)
                } else if let Some(n) = o.get("stroke") {
                    self.log_renderer(n.as_str().unwrap_or_default(), true)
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
                self.names
                    .insert(op[1].as_str().expect("name").to_string(), id);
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
            "log" => Ok(json!(*self.log.borrow())),
            "iter" => {
                let id = self.lookup(op[1].as_str().expect("id"))?;
                let items = self.iterate(id)?;
                Ok(Value::Array(
                    items.iter().map(|i| self.describe(*i)).collect(),
                ))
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
                            Node::Glue {
                                kind: GK::Space, ..
                            } => ' ',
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
                    out.push(json!([
                        x,
                        y,
                        self.total_width(line)?,
                        self.total_height(line)?
                    ]));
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
                Ok(Value::Array(
                    ids.iter().map(|i| self.describe(*i)).collect(),
                ))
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
        if let Some(bad) = s
            .to_lowercase()
            .chars()
            .find(|c| !matches!(c, 't' | 'f' | ' ' | '~' | '#'))
        {
            let _ = bad;
            return fail("ValueError");
        }
        let mut ids = Vec::new();
        for c in s.to_lowercase().chars() {
            let id = match c {
                't' => self.push(Node::Text {
                    cc: Cc::new(content, 1.0, 0, Some(self.log_rend("Text", false))),
                    stroke: 0,
                }),
                'f' => {
                    let half = self.push(Node::Text {
                        cc: Cc::new(content / 2.0, 1.0, 0, None),
                        stroke: 0,
                    });
                    self.new_fraction(
                        half,
                        half,
                        STACK_SLANTED,
                        0,
                        Some(self.log_rend("Fraction", false)),
                    )?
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

    pub(crate) fn new_fraction(
        &mut self,
        top: Id,
        bottom: Id,
        stacking: i64,
        valign: i64,
        r: Option<Renderer>,
    ) -> Res<Id> {
        let (tw, th) = (self.total_width(top)?, self.total_height(top)?);
        let (bw, bh) = (self.total_width(bottom)?, self.total_height(bottom)?);
        let (width, height) = if stacking == STACK_SLANTED {
            (tw + bw, th + bh)
        } else {
            (py_max(tw, bw), HEIGHT_SCALE * (th + bh))
        };
        Ok(self.push(Node::Fraction {
            cc: Cc::new(width, height, valign, r),
            top,
            bottom,
            stacking,
        }))
    }

    fn construct(&mut self, class: &str, a: &[Arg]) -> Res<Id> {
        let line = |this: &mut Self, kind: LK, a: &[Arg]| -> Res<Id> {
            let width = rf(a, 0)?;
            let tabs = match (kind, a.get(1)) {
                (LK::Left | LK::Justified, Some(t)) => t.tabs()?,
                _ => vec![],
            };
            Ok(this.push(Node::Line {
                cc: Cc::new(width, 0.0, 0, None),
                kind,
                cells: vec![],
                offset: 0.0,
                tabs,
            }))
        };
        match class {
            "Text" => {
                let (width, height) = (rf(a, 0)?, rf(a, 1)?);
                let valign = cell_align(df(a, 2, 0.0)?)?;
                let stroke = df(a, 3, 0.0)? as i64;
                Ok(self.push(Node::Text {
                    cc: Cc::new(width, height, valign, od(a, 4)?),
                    stroke,
                }))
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
                Ok(self.push(Node::Rigid {
                    cc: Cc::new(0.0, 0.0, valign, None),
                    cells,
                }))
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
                let base_bidi_level = match a.get(7) {
                    None => 0i32,
                    Some(Arg::Num(x)) => *x as i32,
                    Some(Arg::Str(s)) => s.parse::<i32>().map_err(|e| format!("ValueError: {e}"))?,
                    Some(Arg::Null) => return fail("TypeError"),
                    Some(_) => return fail("TypeError"),
                };
                let id = self.push(Node::Para(Para {
                    c: Cont {
                        fx: None,
                        fy: None,
                        cw: of(a, 0)?,
                        ch: None,
                        margins: margins_of(a, 4)?,
                        renderer: od(a, 6)?,
                    },
                    align: df(a, 1, 1.0)? as i64,
                    indent: [indent[0], indent[1], indent[2]],
                    ls: df(a, 3, 1.0)?,
                    tabs,
                    cells: vec![],
                    lines: vec![],
                    last: 0.0,
                }));
                if a.get(7).is_some() || base_bidi_level != 0 {
                    self.set_para_base_bidi(id, base_bidi_level);
                }
                Ok(id)
            }
            "Column" => Ok(self.push(Node::Col(Col {
                c: Cont {
                    fx: None,
                    fy: None,
                    cw: of(a, 0)?,
                    ch: of(a, 1)?,
                    margins: margins_of(a, 3)?,
                    renderer: od(a, 4)?,
                },
                gutter: df(a, 2, 0.0)?,
                paras: vec![],
            }))),
            "Layout" => {
                let width = of(a, 0)?;
                Ok(self.push(Node::Lay(Lay {
                    c: Cont {
                        fx: None,
                        fy: None,
                        cw: width,
                        ch: of(a, 1)?,
                        margins: margins_of(a, 2)?,
                        renderer: od(a, 3)?,
                    },
                    ref_width: width,
                    cur: 0,
                    cols: vec![],
                })))
            }
            "EmptyParagraph" => {
                let cap = rf(a, 0)?;
                let ls = df(a, 1, 1.0)?;
                Ok(self.push(Node::Empty {
                    height: cap,
                    width: 0.0,
                    last: leading(cap, ls) - cap,
                }))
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
            "bidi_level" => {
                let level = v.num().map(|x| x as i32);
                let is_ws = self.cell_is_bidi_ws(id);
                self.set_cell_bidi_result(id, level, is_ws);
                Ok(())
            }
            "base_bidi_level" => match &self.nodes[id] {
                Node::Para(_) => {
                    let level = v.num().map(|x| x as i32);
                    self.set_para_base_bidi_shadow(id, level);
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
                let tabs = Arg::List(
                    tabs.iter()
                        .map(|t| match t {
                            Arg::Tab(p, k) => Arg::Tab(*p, *k),
                            _ => Arg::Null,
                        })
                        .collect(),
                )
                .tabs()?;
                let out: Vec<Value> = shift_tab_stops(&tabs, rf(a, 1)?, rf(a, 2)?)
                    .iter()
                    .map(|(p, k)| json!([p, k]))
                    .collect();
                val(Value::Array(out))
            }
            "leading" => val(json!(leading(rf(a, 0)?, df(a, 1, 1.0)?))),
            "normalize_cells" => Ok(Ret::Objs(self.normalize_cells(&req(a, 0)?.ids()?)?)),
            "group_non_breakable_cells" => {
                Ok(Ret::Objs(self.group_non_breakable(&req(a, 0)?.ids()?)))
            }
            "render_cells" => {
                self.render_cells(&req(a, 0)?.ids()?, None)?;
                null()
            }
            "render_text_strokes" => {
                self.render_text_strokes(&req(a, 0)?.ids()?, None, None)?;
                null()
            }
            "linear_placing" => {
                self.linear_placing(&req(a, 0)?.ids()?, rf(a, 1)?, rf(a, 2)?)?;
                null()
            }
            "content_width" => val(json!(self.content_width_of(&req(a, 0)?.ids()?)?)),
            "growable_cells" => Ok(Ret::Objs(self.growable(&req(a, 0)?.ids()?))),
            "vertical_cell_shift" => {
                val(json!(self.vertical_cell_shift(req(a, 0)?.id()?, rf(a, 1)?)?))
            }
            "lorem_ipsum" => {
                let words: Vec<&str> = LOREM_IPSUM.split_whitespace().collect();
                let n = rf(a, 0)? as usize;
                val(json!((0..n)
                    .map(|i| words[i % words.len()])
                    .collect::<Vec<_>>()))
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
                self.render(id, None)?;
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
                val(json!([
                    [py_min(x1, x2), py_min(y1, y2)],
                    [py_max(x1, x2), py_max(y1, y2)]
                ]))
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
                self.render_stroke(id, df(a, 0, 0.0)?, df(a, 1, 0.0)?, None)?;
                null()
            }
            // glue
            ("resize", Kind::Glue) => {
                self.resize(id, rf(a, 0)?);
                null()
            }
            ("can_shrink", Kind::Glue) => match &self.nodes[id] {
                Node::Glue {
                    width, min_width, ..
                } => val(json!(*min_width < *width)),
                _ => unreachable!(),
            },
            ("can_grow", Kind::Glue) => val(json!(self.can_grow(id))),
            ("to_space", Kind::Glue) => Ok(Ret::Obj(self.to_space(id)?)),
            ("_width", Kind::Glue) | ("_min_width", Kind::Glue) | ("_max_width", Kind::Glue) => {
                match &self.nodes[id] {
                    Node::Glue {
                        width,
                        min_width,
                        max_width,
                        ..
                    } => val(match name {
                        "_width" => json!(width),
                        "_min_width" => json!(min_width),
                        _ => json!(max_width),
                    }),
                    _ => unreachable!(),
                }
            }
            ("growable_glue", Kind::Rigid) => match &self.nodes[id] {
                Node::Rigid { cells, .. } => {
                    let cells = cells.clone();
                    Ok(Ret::Objs(
                        cells
                            .into_iter()
                            .filter(|c| self.is_glue(*c) && self.can_grow(*c))
                            .collect(),
                    ))
                }
                _ => unreachable!(),
            },
            // lines
            ("append", Kind::Line) => val(json!(self.line_append(id, req(a, 0)?.id()?)?)),
            ("append_with_tab", Kind::Line) => val(json!(self.line_append_with_tab(
                id,
                req(a, 0)?.id()?,
                req(a, 1)?.id()?
            )?)),
            ("has_content", Kind::Line) => val(json!(!self.line_cells(id).is_empty())),
            ("line_width", Kind::Line) => val(json!(self.line_state(id)?.1)),
            ("has_tab_support", Kind::Line) => val(json!(matches!(
                self.line_state(id)?.0,
                LK::Left | LK::Justified
            ))),
            ("cells", Kind::Line) => Ok(Ret::Objs(
                self.line_cells(id).iter().map(|c| c.cell).collect(),
            )),
            ("flatten", Kind::Line) => Ok(Ret::Objs(self.flatten(id))),
            ("remove_line_breaking_space", Kind::Line) => {
                val(json!(self.remove_line_breaking_space(id)))
            }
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
            ("distance_to_next_paragraph", Kind::Para | Kind::Empty) => {
                val(json!(self.distance(id)?))
            }
            // containers
            ("content_width", Kind::Para | Kind::Col | Kind::Lay) => {
                val(json!(self.content_width(id)?))
            }
            ("content_height", Kind::Para | Kind::Col | Kind::Lay) => {
                val(json!(self.content_height(id)?))
            }
            ("has_flex_height", _) if is_cont => {
                val(json!(self.cont(id).is_some_and(|c| c.ch.is_none())))
            }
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
                    c: Cont {
                        fx: None,
                        fy: None,
                        cw: width,
                        ch: of(a, 1)?,
                        margins,
                        renderer: od(a, 4)?,
                    },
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
