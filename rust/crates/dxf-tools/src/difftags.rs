//! Port of `ezdxf.tools.difftags`: tag diffing on top of a port of
//! `difflib.SequenceMatcher` (no `isjunk`, `autojunk=True`).

use crate::texthelp::round_dec;
use dxf_codec::pynum::py_float_repr;
use dxf_codec::tag::{DxfBinaryTag, TagValue};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    Plain(i32, TagValue),
    Vertex(i32, Vec<f64>),
    Binary(DxfBinaryTag),
}

fn plain_eq(a: &TagValue, b: &TagValue) -> bool {
    match (a, b) {
        (TagValue::Str(x), TagValue::Str(y)) => x == y,
        (TagValue::Int(x), TagValue::Int(y)) => x == y,
        (TagValue::Float(x), TagValue::Float(y)) => x == y,
        (TagValue::Int(x), TagValue::Float(y)) | (TagValue::Float(y), TagValue::Int(x)) => *x as f64 == *y,
        _ => false,
    }
}

/// Python `==` of the tag classes (`DXFTag.__eq__`: `(code, value) == other`).
fn tag_eq(a: &Tag, b: &Tag) -> bool {
    match (a, b) {
        (Tag::Plain(c1, v1), Tag::Plain(c2, v2)) => c1 == c2 && plain_eq(v1, v2),
        (Tag::Vertex(c1, v1), Tag::Vertex(c2, v2)) => c1 == c2 && v1 == v2,
        (Tag::Binary(x), Tag::Binary(y)) => x == y,
        _ => false,
    }
}

pub fn tag_from_json(v: &Value) -> Tag {
    let a = v.as_array().expect("tag triple");
    let kind = a[0].as_str().expect("kind");
    let code = a[1].as_i64().expect("code") as i32;
    match kind {
        "vertex" => Tag::Vertex(code, a[2].as_array().expect("coords").iter().map(|x| x.as_f64().expect("f")).collect()),
        "binary" => Tag::Binary(DxfBinaryTag::from_hex(code, a[2].as_str().expect("hex")).expect("hex")),
        _ => Tag::Plain(code, TagValue::from_json(&a[2]).expect("value")),
    }
}

pub fn tag_to_json(t: &Tag) -> Value {
    match t {
        Tag::Plain(c, v) => serde_json::json!(["tag", c, v.to_json()]),
        Tag::Vertex(c, v) => serde_json::json!(["vertex", c, v]),
        Tag::Binary(b) => serde_json::json!(["binary", b.code, b.to_hex_string()]),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpCode {
    Replace,
    Delete,
    Insert,
    Equal,
}

impl OpCode {
    pub fn name(self) -> &'static str {
        match self {
            OpCode::Replace => "replace",
            OpCode::Delete => "delete",
            OpCode::Insert => "insert",
            OpCode::Equal => "equal",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operation {
    pub opcode: OpCode,
    pub i1: usize,
    pub i2: usize,
    pub j1: usize,
    pub j2: usize,
}

pub fn round_tags(tags: &[Tag], ndigits: usize) -> Vec<Tag> {
    tags.iter()
        .map(|t| match t {
            Tag::Vertex(c, v) => Tag::Vertex(*c, v.iter().map(|d| round_dec(*d, ndigits)).collect()),
            Tag::Plain(c, TagValue::Float(f)) => Tag::Plain(*c, TagValue::Float(round_dec(*f, ndigits))),
            other => other.clone(),
        })
        .collect()
}

/// `difflib.SequenceMatcher(a=a, b=b)` over element ids; `-1` in `a` marks
/// elements that never occur in `b`.
struct Matcher {
    a: Vec<i64>,
    b: Vec<i64>,
    b2j: Vec<Vec<usize>>,
}

impl Matcher {
    fn new(a: &[Tag], b: &[Tag]) -> Self {
        let mut uniq: Vec<&Tag> = Vec::new();
        let mut bi = Vec::with_capacity(b.len());
        for t in b {
            let id = match uniq.iter().position(|u| tag_eq(u, t)) {
                Some(p) => p,
                None => {
                    uniq.push(t);
                    uniq.len() - 1
                }
            };
            bi.push(id as i64);
        }
        let ai: Vec<i64> = a
            .iter()
            .map(|t| uniq.iter().position(|u| tag_eq(u, t)).map_or(-1, |p| p as i64))
            .collect();
        let mut b2j = vec![Vec::new(); uniq.len()];
        for (j, id) in bi.iter().enumerate() {
            b2j[*id as usize].push(j);
        }
        let n = b.len();
        if n >= 200 {
            let ntest = n / 100 + 1;
            for list in b2j.iter_mut() {
                if list.len() > ntest {
                    list.clear();
                }
            }
        }
        Matcher { a: ai, b: bi, b2j }
    }

    fn find_longest_match(&self, alo: usize, ahi: usize, blo: usize, bhi: usize) -> (usize, usize, usize) {
        let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
        let mut j2len: std::collections::HashMap<usize, usize> = Default::default();
        for i in alo..ahi {
            let mut newj2len: std::collections::HashMap<usize, usize> = Default::default();
            if self.a[i] >= 0 {
                for &j in &self.b2j[self.a[i] as usize] {
                    if j < blo {
                        continue;
                    }
                    if j >= bhi {
                        break;
                    }
                    let prev = if j > 0 { j2len.get(&(j - 1)).copied().unwrap_or(0) } else { 0 };
                    let k = prev + 1;
                    newj2len.insert(j, k);
                    if k > bestsize {
                        besti = i + 1 - k;
                        bestj = j + 1 - k;
                        bestsize = k;
                    }
                }
            }
            j2len = newj2len;
        }
        while besti > alo && bestj > blo && self.a[besti - 1] == self.b[bestj - 1] {
            besti -= 1;
            bestj -= 1;
            bestsize += 1;
        }
        while besti + bestsize < ahi && bestj + bestsize < bhi && self.a[besti + bestsize] == self.b[bestj + bestsize] {
            bestsize += 1;
        }
        (besti, bestj, bestsize)
    }

    fn matching_blocks(&self) -> Vec<(usize, usize, usize)> {
        let (la, lb) = (self.a.len(), self.b.len());
        let mut queue = vec![(0, la, 0, lb)];
        let mut blocks = Vec::new();
        while let Some((alo, ahi, blo, bhi)) = queue.pop() {
            let (i, j, k) = self.find_longest_match(alo, ahi, blo, bhi);
            if k == 0 {
                continue;
            }
            blocks.push((i, j, k));
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
        blocks.sort();
        let (mut i1, mut j1, mut k1) = (0, 0, 0);
        let mut out = Vec::new();
        for (i2, j2, k2) in blocks {
            if i1 + k1 == i2 && j1 + k1 == j2 {
                k1 += k2;
                continue;
            }
            if k1 > 0 {
                out.push((i1, j1, k1));
            }
            (i1, j1, k1) = (i2, j2, k2);
        }
        if k1 > 0 {
            out.push((i1, j1, k1));
        }
        out.push((la, lb, 0));
        out
    }

    fn opcodes(&self) -> Vec<Operation> {
        let (mut i, mut j) = (0, 0);
        let mut out = Vec::new();
        for (ai, bj, size) in self.matching_blocks() {
            let opcode = if i < ai && j < bj {
                Some(OpCode::Replace)
            } else if i < ai {
                Some(OpCode::Delete)
            } else if j < bj {
                Some(OpCode::Insert)
            } else {
                None
            };
            if let Some(opcode) = opcode {
                out.push(Operation { opcode, i1: i, i2: ai, j1: j, j2: bj });
            }
            i = ai + size;
            j = bj + size;
            if size > 0 {
                out.push(Operation { opcode: OpCode::Equal, i1: ai, i2: i, j1: bj, j2: j });
            }
        }
        out
    }
}

pub fn diff_tags(a: &[Tag], b: &[Tag], ndigits: Option<usize>) -> Vec<Operation> {
    match ndigits {
        Some(n) => Matcher::new(&round_tags(a, n), &round_tags(b, n)).opcodes(),
        None => Matcher::new(a, b).opcodes(),
    }
}

/// Python `repr(str)`.
fn py_str_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (0x7f..=0xa0).contains(&(c as u32)) || c as u32 == 0xad => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

fn py_float_tuple(v: &[f64]) -> String {
    let items: Vec<String> = v.iter().map(|x| py_float_repr(*x)).collect();
    if items.len() == 1 {
        format!("({},)", items[0])
    } else {
        format!("({})", items.join(", "))
    }
}

/// `str(tag)` of the DXF tag classes.
pub fn tag_str(t: &Tag) -> String {
    match t {
        Tag::Plain(c, v) => {
            let value = match v {
                TagValue::Str(s) => py_str_repr(s),
                TagValue::Int(n) => n.to_string(),
                TagValue::Float(f) => py_float_repr(*f),
            };
            format!("({c}, {value})")
        }
        Tag::Vertex(_, v) => py_float_tuple(v),
        Tag::Binary(b) => format!("({}, {})", b.code, b.to_hex_string()),
    }
}

/// Returns what `print_diff` writes to stdout (including the leading blank line).
pub fn print_diff(a: &[Tag], b: &[Tag], ops: &[Operation]) -> String {
    let mut out = String::from("\n");
    for op in ops {
        match op.opcode {
            OpCode::Insert => {
                for t in &b[op.j1..op.j2] {
                    out.push_str(&format!("insert a[{}:{}]: {}\n", op.i1, op.i2, tag_str(t)));
                }
            }
            OpCode::Replace => {
                for (n, t) in a[op.i1..op.i2].iter().enumerate() {
                    out.push_str(&format!("replace a[{}]: {}\n", op.i1 + n, tag_str(t)));
                }
                for (n, t) in b[op.j1..op.j2].iter().enumerate() {
                    out.push_str(&format!("     by b[{}]: {}\n", op.j1 + n, tag_str(t)));
                }
            }
            OpCode::Delete => {
                for (n, t) in a[op.i1..op.i2].iter().enumerate() {
                    out.push_str(&format!("delete a[{}]: {}\n", op.i1 + n, tag_str(t)));
                }
            }
            OpCode::Equal => {}
        }
    }
    out
}
