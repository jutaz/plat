//! `ezdxf.queryparser` (pyparsing grammar, pyparsing 3.3 result shape) and
//! the data-only parts of `ezdxf.query` (name matcher, entity matcher).

use serde_json::{json, Map, Value};
use super::pyre;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub enum Err {
    Parse,
    Value,
    Type,
    Unsupported,
    /// `re.error` from compiling a `?` / `!?` pattern.
    Regex,
}

impl Err {
    pub fn name(&self) -> &'static str {
        match self {
            Err::Parse => "ParseException",
            Err::Value => "ValueError",
            Err::Type => "TypeError",
            Err::Unsupported => "Unsupported",
            Err::Regex => "error",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Val {
    Num(f64),
    Str(String),
}

#[derive(Debug, Clone)]
pub enum Tok {
    Op(String),
    Rel(String, String, Val),
    Group(Vec<Tok>),
}

pub struct Parsed {
    pub entity: Vec<String>,
    pub attrib: Option<Tok>,
    pub opts: String,
}

const RELATIONS: [&str; 8] = ["==", "!=", "<=", ">=", "!?", "<", ">", "?"];

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

struct P {
    s: Vec<char>,
    pos: usize,
}

impl P {
    fn skip_ws(&mut self) {
        while self.pos < self.s.len() && matches!(self.s[self.pos], ' ' | '\t' | '\n' | '\r') {
            self.pos += 1;
        }
    }

    fn lit(&mut self, lit: &str) -> bool {
        self.skip_ws();
        let l: Vec<char> = lit.chars().collect();
        if self.s[self.pos..].starts_with(&l) {
            self.pos += l.len();
            return true;
        }
        false
    }

    fn word(&mut self) -> Option<String> {
        self.skip_ws();
        let start = self.pos;
        while self.pos < self.s.len() && is_word_char(self.s[self.pos]) {
            self.pos += 1;
        }
        if self.pos == start {
            return None;
        }
        Some(self.s[start..self.pos].iter().collect())
    }

    fn exclude_name(&mut self) -> Option<String> {
        let save = self.pos;
        self.skip_ws();
        let start = self.pos;
        if self.pos < self.s.len() && self.s[self.pos] == '!' {
            self.pos += 1;
            let w = self.pos;
            while self.pos < self.s.len() && (self.s[self.pos].is_alphanumeric() || self.s[self.pos] == '_') {
                self.pos += 1;
            }
            if self.pos > w {
                return Some(self.s[start..self.pos].iter().collect());
            }
        }
        self.pos = save;
        None
    }

    fn digits(&self, mut p: usize) -> usize {
        while p < self.s.len() && self.s[p].is_ascii_digit() {
            p += 1;
        }
        p
    }

    fn number(&mut self) -> Result<f64, Err> {
        let save = self.pos;
        self.skip_ws();
        let start = self.pos;
        let mut p = start;
        if p < self.s.len() && (self.s[p] == '+' || self.s[p] == '-') {
            p += 1;
        }
        let d = self.digits(p);
        if d == p {
            self.pos = save;
            return Err(Err::Parse);
        }
        p = d;
        // (:?\.\d*)?
        let mut q = p;
        if q < self.s.len() && self.s[q] == ':' {
            q += 1;
        }
        if q < self.s.len() && self.s[q] == '.' {
            p = self.digits(q + 1);
        }
        // (:?[eE][+-]?\d+)?
        let mut q = p;
        if q < self.s.len() && self.s[q] == ':' {
            q += 1;
        }
        if q < self.s.len() && (self.s[q] == 'e' || self.s[q] == 'E') {
            q += 1;
            if q < self.s.len() && (self.s[q] == '+' || self.s[q] == '-') {
                q += 1;
            }
            let e = self.digits(q);
            if e > q {
                p = e;
            }
        }
        self.pos = p;
        let text: String = self.s[start..p].iter().collect();
        text.parse::<f64>().map_err(|_| Err::Value)
    }

    fn quoted(&mut self) -> Option<String> {
        let save = self.pos;
        self.skip_ws();
        let start = self.pos;
        let quote = match self.s.get(start) {
            Some(&c) if c == '"' || c == '\'' => c,
            _ => {
                self.pos = save;
                return None;
            }
        };
        let mut p = start + 1;
        let mut end: Option<usize> = None;
        while p < self.s.len() {
            let c = self.s[p];
            if c == quote {
                end = Some(p + 1);
                if self.s.get(p + 1) == Some(&quote) {
                    p += 2;
                    continue;
                }
                break;
            }
            if c == '\n' || c == '\r' {
                break;
            }
            if c == '\\' {
                match self.s.get(p + 1) {
                    None => break,
                    Some('x') => {
                        let h = {
                            let mut h = p + 2;
                            while h < self.s.len() && self.s[h].is_ascii_hexdigit() {
                                h += 1;
                            }
                            h
                        };
                        if h == p + 2 {
                            break;
                        }
                        p = h;
                    }
                    Some(_) => p += 2,
                }
                continue;
            }
            p += 1;
        }
        match end {
            Some(e) => {
                self.pos = e;
                Some(self.s[start + 1..e - 1].iter().collect())
            }
            None => {
                self.pos = save;
                None
            }
        }
    }

    fn value(&mut self) -> Result<Val, Err> {
        if let Some(s) = self.quoted() {
            return Ok(Val::Str(s));
        }
        self.number().map(Val::Num)
    }

    fn relation(&mut self) -> Result<Tok, Err> {
        let save = self.pos;
        let r = self.relation_inner();
        if r.is_err() {
            self.pos = save;
        }
        r
    }

    fn relation_inner(&mut self) -> Result<Tok, Err> {
        let name = self.word().ok_or(Err::Parse)?;
        self.skip_ws();
        let mut op = None;
        for r in RELATIONS {
            let l: Vec<char> = r.chars().collect();
            if self.s[self.pos..].starts_with(&l) {
                op = Some(r);
                self.pos += l.len();
                break;
            }
        }
        let op = op.ok_or(Err::Parse)?;
        let v = self.value()?;
        Ok(Tok::Rel(name, op.to_string(), v))
    }

    fn last(&mut self) -> Result<Tok, Err> {
        match self.relation() {
            Err(Err::Parse) => {}
            other => return other,
        }
        let save = self.pos;
        if self.lit("(") {
            match self.or_level() {
                Ok(t) if self.lit(")") => return Ok(t),
                Err(e) if e != Err::Parse => return Err(e),
                _ => {}
            }
        }
        self.pos = save;
        Err(Err::Parse)
    }

    fn not_level(&mut self) -> Result<Tok, Err> {
        let save = self.pos;
        if self.lit("!") {
            match self.not_level() {
                Ok(t) => return Ok(Tok::Group(vec![Tok::Op("!".into()), t])),
                Err(e) if e != Err::Parse => return Err(e),
                _ => {}
            }
        }
        self.pos = save;
        self.last()
    }

    fn bin_level(&mut self, op: &str, next: fn(&mut P) -> Result<Tok, Err>) -> Result<Tok, Err> {
        let first = next(self)?;
        let mut items = vec![first];
        loop {
            let save = self.pos;
            if self.lit(op) {
                match next(self) {
                    Ok(t) => {
                        items.push(Tok::Op(op.into()));
                        items.push(t);
                        continue;
                    }
                    Err(e) if e != Err::Parse => return Err(e),
                    _ => {}
                }
            }
            self.pos = save;
            break;
        }
        if items.len() == 1 {
            return Ok(items.pop().unwrap());
        }
        Ok(Tok::Group(items))
    }

    fn and_level(&mut self) -> Result<Tok, Err> {
        self.bin_level("&", P::not_level)
    }

    fn or_level(&mut self) -> Result<Tok, Err> {
        self.bin_level("|", P::and_level)
    }

    fn entity_names(&mut self) -> Result<Vec<String>, Err> {
        if self.lit("*") {
            let mut v = vec!["*".to_string()];
            while let Some(n) = self.exclude_name() {
                v.push(n);
            }
            return Ok(v);
        }
        let mut v = Vec::new();
        while let Some(w) = self.word() {
            v.push(w);
        }
        if v.is_empty() {
            return Err(Err::Parse);
        }
        Ok(v)
    }

    fn bracket(&mut self) -> Result<(Tok, String), Err> {
        if !self.lit("[") {
            return Err(Err::Parse);
        }
        let t = self.or_level()?;
        if !self.lit("]") {
            return Err(Err::Parse);
        }
        let opts = if self.lit("i") { "i" } else { "" };
        Ok((t, opts.to_string()))
    }
}

pub fn parse(q: &str) -> Result<Parsed, Err> {
    let mut p = P { s: q.chars().collect(), pos: 0 };
    let entity = p.entity_names()?;
    let save = p.pos;
    let (attrib, opts) = match p.bracket() {
        Ok((t, o)) => (Some(t), o),
        Err(Err::Parse) => {
            p.pos = save;
            (None, String::new())
        }
        Err(e) => return Err(e),
    };
    p.skip_ws();
    if p.pos != p.s.len() {
        return Err(Err::Parse);
    }
    Ok(Parsed { entity, attrib, opts })
}

fn tok_json(t: &Tok) -> Value {
    match t {
        Tok::Op(s) => json!(s),
        Tok::Rel(n, o, v) => json!([n, o, val_json(v)]),
        Tok::Group(g) => Value::Array(g.iter().map(tok_json).collect()),
    }
}

fn val_json(v: &Val) -> Value {
    match v {
        Val::Num(f) => json!(f),
        Val::Str(s) => json!(s),
    }
}

pub fn parse_json(q: &str) -> Value {
    match parse(q) {
        Err(e) => json!({"error": e.name()}),
        Ok(p) => {
            let attrib = match &p.attrib {
                Some(t) => Value::Array(vec![tok_json(t)]),
                None => json!(""),
            };
            json!({"entity": p.entity, "attrib": attrib, "opts": p.opts})
        }
    }
}

pub fn name_matcher(query: &str) -> impl Fn(&str) -> bool {
    let mut take_all = false;
    let mut exclude: HashSet<String> = HashSet::new();
    let mut include: HashSet<String> = HashSet::new();
    for name in query.to_uppercase().split_whitespace() {
        if name == "*" {
            take_all = true;
        } else if let Some(rest) = name.strip_prefix('!') {
            exclude.insert(rest.to_string());
        } else {
            include.insert(name.to_string());
        }
    }
    move |e: &str| {
        if take_all {
            !exclude.contains(e)
        } else {
            include.contains(e)
        }
    }
}

#[derive(Debug, Clone)]
enum Attr {
    Missing,
    Null,
    V(Val),
}

fn lower(v: Val) -> Val {
    match v {
        Val::Str(s) => Val::Str(s.to_lowercase()),
        o => o,
    }
}

fn compare(a: &Val, op: &str, b: &Val) -> Result<bool, Err> {
    use std::cmp::Ordering::*;
    let ord = match (a, b) {
        (Val::Num(x), Val::Num(y)) => x.partial_cmp(y),
        (Val::Str(x), Val::Str(y)) => Some(x.cmp(y)),
        _ => {
            return match op {
                "==" => Ok(false),
                "!=" => Ok(true),
                _ => Err(Err::Type),
            }
        }
    };
    Ok(match op {
        "==" => ord == Some(Equal),
        "!=" => ord != Some(Equal),
        "<" => ord == Some(Less),
        "<=" => matches!(ord, Some(Less | Equal)),
        ">" => ord == Some(Greater),
        ">=" => matches!(ord, Some(Greater | Equal)),
        _ => return Err(Err::Unsupported),
    })
}

fn eval(t: &Tok, attribs: &Map<String, Value>, ic: bool) -> Result<bool, Err> {
    match t {
        Tok::Op(_) => Err(Err::Value),
        Tok::Rel(name, op, v) => {
            let attr = match attribs.get(name) {
                None => Attr::Missing,
                Some(Value::Null) => Attr::Null,
                Some(Value::String(s)) => Attr::V(Val::Str(s.clone())),
                Some(Value::Number(n)) => Attr::V(Val::Num(n.as_f64().unwrap())),
                Some(_) => return Err(Err::Unsupported),
            };
            let ev = match attr {
                Attr::Missing | Attr::Null => return Ok(false),
                Attr::V(v) => v,
            };
            if op.contains('?') {
                let Val::Str(pattern) = v else { return Err(Err::Type) };
                let Val::Str(text) = ev else { return Err(Err::Type) };
                let re = pyre::Regex::new(&format!("{pattern}$"), ic).map_err(|_| Err::Regex)?;
                return Ok(re.is_match(&text) == (op == "?"));
            }
            let (ev, qv) = if ic { (lower(ev), lower(v.clone())) } else { (ev, v.clone()) };
            compare(&ev, op, &qv)
        }
        Tok::Group(items) => {
            let mut values = Vec::new();
            let mut ops = Vec::new();
            for it in items {
                match it {
                    Tok::Op(o) => ops.push(o.as_str()),
                    other => values.push(eval(other, attribs, ic)?),
                }
            }
            values.reverse();
            for op in ops {
                let v = if op == "!" {
                    !values.pop().ok_or(Err::Value)?
                } else {
                    let a = values.pop().ok_or(Err::Value)?;
                    let b = values.pop().ok_or(Err::Value)?;
                    if op == "&" { a & b } else { a | b }
                };
                values.push(v);
            }
            values.pop().ok_or(Err::Value)
        }
    }
}

/// Python compiles every regex relation when the matcher is built.
fn precompile(t: &Tok, ic: bool) -> Result<(), Err> {
    match t {
        Tok::Op(_) => Ok(()),
        Tok::Rel(_, op, v) if op.contains('?') => {
            let Val::Str(pattern) = v else { return Err(Err::Type) };
            pyre::Regex::new(&format!("{pattern}$"), ic).map(|_| ()).map_err(|_| Err::Regex)
        }
        Tok::Rel(..) => Ok(()),
        Tok::Group(items) => items.iter().try_for_each(|i| precompile(i, ic)),
    }
}

pub fn match_entities(query: &str, ents: &[Value]) -> Result<Vec<bool>, Err> {
    let p = parse(query)?;
    if let Some(t) = &p.attrib {
        precompile(t, p.opts == "i")?;
    }
    let names = name_matcher(&p.entity.join(" "));
    let ic = p.opts == "i";
    let empty = Map::new();
    let mut out = Vec::new();
    for e in ents {
        let ty = e["type"].as_str().unwrap_or("");
        let attribs = e["attribs"].as_object().unwrap_or(&empty);
        if !names(ty) {
            out.push(false);
            continue;
        }
        match &p.attrib {
            None => out.push(true),
            Some(t) => out.push(eval(t, attribs, ic)?),
        }
    }
    Ok(out)
}
