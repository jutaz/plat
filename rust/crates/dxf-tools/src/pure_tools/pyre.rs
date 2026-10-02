//! Backtracking engine for the subset of Python `re` used by the query
//! relations `?` / `!?`: `re.compile(pattern, flags).match(text)` (anchored at
//! the start only). Supports literals, `.`, classes, anchors, greedy/lazy/
//! possessive quantifiers, groups (capturing, named, non-capturing, atomic),
//! alternation, backreferences, lookaround and the inline flags `i`, `s`, `m`.
//! `\d` is ASCII-only here (Python matches every Unicode `Nd`).

use std::collections::HashMap;

type Caps = Vec<Option<(usize, usize)>>;

#[derive(Clone, Copy)]
struct Flags {
    ic: bool,
    dotall: bool,
    multi: bool,
}

#[derive(Debug)]
enum Item {
    Range(char, char),
    Set(char, bool),
}

#[derive(Debug)]
enum Node {
    Char(char, bool),
    Any(bool),
    Class(Vec<Item>, bool, bool),
    Set(char, bool),
    Start(bool),
    End(bool),
    TextStart,
    TextEnd,
    WordB(bool),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    Group(Box<Node>, Option<usize>),
    Atomic(Box<Node>),
    Repeat(Box<Node>, usize, usize, bool),
    Backref(usize, bool),
    Ahead(Box<Node>, bool),
    Behind(Box<Node>, bool),
}

pub struct Regex {
    root: Node,
    groups: usize,
}

fn is_word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

fn set_has(kind: char, neg: bool, c: char) -> bool {
    let r = match kind {
        'd' => c.is_ascii_digit(),
        'w' => is_word(c),
        _ => is_space(c),
    };
    r != neg
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn upper(c: char) -> char {
    c.to_uppercase().next().unwrap_or(c)
}

fn char_eq(a: char, b: char, ic: bool) -> bool {
    a == b || (ic && (lower(a) == lower(b) || upper(a) == upper(b)))
}

fn class_has(items: &[Item], neg: bool, ic: bool, c: char) -> bool {
    let probe = |x: char| {
        items.iter().any(|it| match it {
            Item::Range(lo, hi) => *lo <= x && x <= *hi,
            Item::Set(k, n) => set_has(*k, *n, x),
        })
    };
    let hit = probe(c) || (ic && (probe(lower(c)) || probe(upper(c))));
    hit != neg
}

struct Parser {
    s: Vec<char>,
    i: usize,
    groups: usize,
    names: HashMap<String, usize>,
}

type PRes<T> = Result<T, String>;

impl Parser {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            return true;
        }
        false
    }

    fn starts(&self, lit: &str) -> bool {
        lit.chars().enumerate().all(|(k, c)| self.s.get(self.i + k) == Some(&c))
    }

    fn alt(&mut self, f: Flags) -> PRes<Node> {
        let mut branches = vec![self.seq(f)?];
        while self.eat('|') {
            branches.push(self.seq(f)?);
        }
        Ok(if branches.len() == 1 { branches.pop().unwrap() } else { Node::Alt(branches) })
    }

    /// `{m}`, `{m,}`, `{,n}`, `{m,n}` at the cursor; anything else is a literal `{`.
    fn quant_at(&self, at: usize) -> Option<(usize, usize, usize)> {
        let mut j = at;
        if self.s.get(j) != Some(&'{') {
            return None;
        }
        j += 1;
        let num = |j: &mut usize| -> Option<usize> {
            let st = *j;
            while self.s.get(*j).is_some_and(|c| c.is_ascii_digit()) {
                *j += 1;
            }
            if *j == st {
                return None;
            }
            self.s[st..*j].iter().collect::<String>().parse().ok()
        };
        let lo = num(&mut j);
        let (min, max) = if self.s.get(j) == Some(&',') {
            j += 1;
            let hi = num(&mut j);
            (lo.unwrap_or(0), hi.unwrap_or(usize::MAX))
        } else {
            let v = lo?;
            (v, v)
        };
        if self.s.get(j) != Some(&'}') {
            return None;
        }
        Some((min, max, j + 1))
    }

    fn quantifier(&mut self) -> PRes<Option<(usize, usize)>> {
        let q = match self.peek() {
            Some('*') => {
                self.i += 1;
                (0, usize::MAX)
            }
            Some('+') => {
                self.i += 1;
                (1, usize::MAX)
            }
            Some('?') => {
                self.i += 1;
                (0, 1)
            }
            Some('{') => match self.quant_at(self.i) {
                Some((a, b, end)) => {
                    self.i = end;
                    (a, b)
                }
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        if q.0 > q.1 {
            return Err("min repeat greater than max repeat".into());
        }
        Ok(Some(q))
    }

    fn seq(&mut self, f: Flags) -> PRes<Node> {
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            if matches!(c, '*' | '+' | '?') || (c == '{' && self.quant_at(self.i).is_some()) {
                return Err("nothing to repeat".into());
            }
            let atom = self.atom(f)?;
            let Some((min, max)) = self.quantifier()? else {
                items.push(atom);
                continue;
            };
            if matches!(atom, Node::Start(_)) {
                return Err("nothing to repeat".into());
            }
            let node = if self.eat('?') {
                Node::Repeat(Box::new(atom), min, max, false)
            } else if self.eat('+') {
                Node::Atomic(Box::new(Node::Repeat(Box::new(atom), min, max, true)))
            } else {
                Node::Repeat(Box::new(atom), min, max, true)
            };
            if matches!(self.peek(), Some('*' | '+' | '?')) || self.quant_at(self.i).is_some() {
                return Err("multiple repeat".into());
            }
            items.push(node);
        }
        Ok(if items.len() == 1 { items.pop().unwrap() } else { Node::Seq(items) })
    }

    fn close(&mut self) -> PRes<()> {
        if self.eat(')') {
            Ok(())
        } else {
            Err("missing ), unterminated subpattern".into())
        }
    }

    fn flag_spec(&mut self, mut f: Flags) -> PRes<Flags> {
        let mut on = true;
        loop {
            match self.peek() {
                Some('-') if on => on = false,
                Some('i') => f.ic = on,
                Some('s') => f.dotall = on,
                Some('m') => f.multi = on,
                Some('a' | 'u' | 'L' | 'x') => return Err("unsupported flag".into()),
                _ => return Ok(f),
            }
            self.i += 1;
        }
    }

    fn group(&mut self, f: Flags) -> PRes<Node> {
        if !self.eat('?') {
            self.groups += 1;
            let idx = self.groups;
            let inner = self.alt(f)?;
            self.close()?;
            return Ok(Node::Group(Box::new(inner), Some(idx)));
        }
        if self.eat(':') {
            let inner = self.alt(f)?;
            self.close()?;
            return Ok(Node::Group(Box::new(inner), None));
        }
        if self.eat('>') {
            let inner = self.alt(f)?;
            self.close()?;
            return Ok(Node::Atomic(Box::new(inner)));
        }
        if self.eat('#') {
            while let Some(c) = self.peek() {
                self.i += 1;
                if c == ')' {
                    return Ok(Node::Seq(vec![]));
                }
            }
            return Err("missing ), unterminated comment".into());
        }
        if self.eat('=') || self.starts("!") {
            let neg = self.eat('!');
            let inner = self.alt(f)?;
            self.close()?;
            return Ok(Node::Ahead(Box::new(inner), neg));
        }
        if self.starts("<=") || self.starts("<!") {
            self.i += 1;
            let neg = self.eat('!');
            if !neg {
                self.i += 1;
            }
            let inner = self.alt(f)?;
            self.close()?;
            return Ok(Node::Behind(Box::new(inner), neg));
        }
        if self.eat('P') {
            if self.eat('<') {
                let name = self.name('>')?;
                self.groups += 1;
                let idx = self.groups;
                if self.names.insert(name, idx).is_some() {
                    return Err("redefinition of group name".into());
                }
                let inner = self.alt(f)?;
                self.close()?;
                return Ok(Node::Group(Box::new(inner), Some(idx)));
            }
            if self.eat('=') {
                let name = self.name(')')?;
                let idx = *self.names.get(&name).ok_or("unknown group name")?;
                return Ok(Node::Backref(idx, f.ic));
            }
            return Err("unknown extension ?P".into());
        }
        if self.i == 2 {
            // `(?flags)` at the very start of the pattern is global
            let save = self.i;
            let nf = self.flag_spec(f)?;
            if self.peek() == Some(')') && self.i > save {
                self.i += 1;
                return self.global(nf);
            }
            self.i = save;
        }
        let nf = self.flag_spec(f)?;
        if self.eat(':') {
            let inner = self.alt(nf)?;
            self.close()?;
            return Ok(Node::Group(Box::new(inner), None));
        }
        if self.peek() == Some(')') {
            return Err("global flags not at the start of the expression".into());
        }
        Err("unknown extension".into())
    }

    /// The remainder of the pattern is parsed with the new flags.
    fn global(&mut self, f: Flags) -> PRes<Node> {
        let rest = self.alt(f)?;
        if self.peek() == Some(')') {
            return Err("unbalanced parenthesis".into());
        }
        Ok(Node::Group(Box::new(rest), None))
    }

    fn name(&mut self, end: char) -> PRes<String> {
        let mut name = String::new();
        loop {
            match self.peek() {
                Some(c) if c == end => {
                    self.i += 1;
                    break;
                }
                Some(c) => {
                    name.push(c);
                    self.i += 1;
                }
                None => return Err("missing group name terminator".into()),
            }
        }
        let mut cs = name.chars();
        let ok = cs.next().is_some_and(|c| c == '_' || c.is_alphabetic()) && cs.all(is_word);
        if !ok {
            return Err("bad character in group name".into());
        }
        Ok(name)
    }

    fn hex(&mut self, n: usize) -> PRes<char> {
        let txt: String = self.s.iter().skip(self.i).take(n).collect();
        if txt.chars().count() != n || !txt.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("incomplete escape".into());
        }
        self.i += n;
        char::from_u32(u32::from_str_radix(&txt, 16).unwrap()).ok_or_else(|| "bad escape".to_string())
    }

    /// Escapes shared by classes and the top level; `None` for category escapes.
    fn simple_escape(&mut self, c: char) -> PRes<Option<char>> {
        Ok(Some(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'f' => '\x0c',
            'v' => '\x0b',
            'a' => '\x07',
            '\\' => '\\',
            'x' => self.hex(2)?,
            'u' => self.hex(4)?,
            'U' => self.hex(8)?,
            c if c.is_ascii_alphanumeric() => return Ok(None),
            c => c,
        }))
    }

    fn class(&mut self, f: Flags) -> PRes<Node> {
        let neg = self.eat('^');
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let c = self.peek().ok_or("unterminated character set")?;
            self.i += 1;
            if c == ']' && !first {
                break;
            }
            first = false;
            let lo = match self.class_atom(c)? {
                Ok(ch) => ch,
                Err(item) => {
                    items.push(item);
                    continue;
                }
            };
            let is_range = self.peek() == Some('-') && self.s.get(self.i + 1).is_some_and(|&n| n != ']');
            if !is_range {
                items.push(Item::Range(lo, lo));
                continue;
            }
            self.i += 1;
            let c2 = self.peek().ok_or("unterminated character set")?;
            self.i += 1;
            match self.class_atom(c2)? {
                Ok(hi) if lo <= hi => items.push(Item::Range(lo, hi)),
                _ => return Err("bad character range".into()),
            }
        }
        Ok(Node::Class(items, neg, f.ic))
    }

    fn class_atom(&mut self, c: char) -> PRes<Result<char, Item>> {
        if c != '\\' {
            return Ok(Ok(c));
        }
        let e = self.peek().ok_or("bad escape (end of pattern)")?;
        self.i += 1;
        Ok(match e {
            'd' | 'w' | 's' => Err(Item::Set(e, false)),
            'D' | 'W' | 'S' => Err(Item::Set(e.to_ascii_lowercase(), true)),
            'b' => Ok('\x08'),
            '0'..='7' => {
                let mut v = e.to_digit(8).unwrap();
                for _ in 0..2 {
                    match self.peek().and_then(|d| d.to_digit(8)) {
                        Some(d) if v < 32 || e == '0' => {
                            v = v * 8 + d;
                            self.i += 1;
                        }
                        _ => break,
                    }
                }
                Ok(char::from_u32(v).ok_or("bad escape")?)
            }
            _ => match self.simple_escape(e)? {
                Some(ch) => Ok(ch),
                None => return Err(format!("bad escape \\{e}")),
            },
        })
    }

    fn atom(&mut self, f: Flags) -> PRes<Node> {
        let c = self.peek().unwrap();
        self.i += 1;
        Ok(match c {
            '.' => Node::Any(f.dotall),
            '^' => Node::Start(f.multi),
            '$' => Node::End(f.multi),
            '(' => self.group(f)?,
            '[' => self.class(f)?,
            '\\' => self.escape(f)?,
            c => Node::Char(c, f.ic),
        })
    }

    fn escape(&mut self, f: Flags) -> PRes<Node> {
        let e = self.peek().ok_or("bad escape (end of pattern)")?;
        self.i += 1;
        Ok(match e {
            'd' | 'w' | 's' => Node::Set(e, false),
            'D' | 'W' | 'S' => Node::Set(e.to_ascii_lowercase(), true),
            'b' => Node::WordB(false),
            'B' => Node::WordB(true),
            'A' => Node::TextStart,
            'Z' => Node::TextEnd,
            '0' => {
                let mut v = 0;
                for _ in 0..2 {
                    match self.peek().and_then(|d| d.to_digit(8)) {
                        Some(d) => {
                            v = v * 8 + d;
                            self.i += 1;
                        }
                        None => break,
                    }
                }
                Node::Char(char::from_u32(v).unwrap(), f.ic)
            }
            '1'..='9' => {
                let mut n = e.to_digit(10).unwrap() as usize;
                if let Some(d) = self.peek().and_then(|d| d.to_digit(10)) {
                    n = n * 10 + d as usize;
                    self.i += 1;
                }
                if n > self.groups {
                    return Err("invalid group reference".into());
                }
                Node::Backref(n, f.ic)
            }
            _ => match self.simple_escape(e)? {
                Some(ch) => Node::Char(ch, f.ic),
                None => return Err(format!("bad escape \\{e}")),
            },
        })
    }
}

struct Ctx<'a> {
    s: &'a [char],
}

type Cont<'k> = &'k mut dyn FnMut(usize, &mut Caps) -> bool;

impl Ctx<'_> {
    fn word_at(&self, p: usize) -> bool {
        self.s.get(p).is_some_and(|&c| is_word(c))
    }

    fn one(&self, pos: usize, caps: &mut Caps, k: Cont, ok: impl Fn(char) -> bool) -> bool {
        match self.s.get(pos) {
            Some(&c) if ok(c) => k(pos + 1, caps),
            _ => false,
        }
    }

    fn seq(&self, nodes: &[Node], pos: usize, caps: &mut Caps, k: Cont) -> bool {
        match nodes.split_first() {
            None => k(pos, caps),
            Some((head, tail)) => self.m(head, pos, caps, &mut |p, c| self.seq(tail, p, c, k)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rep(&self, n: &Node, min: usize, max: usize, greedy: bool, count: usize, pos: usize, caps: &mut Caps, k: Cont) -> bool {
        let mut more = |caps: &mut Caps, k: Cont| {
            count < max
                && self.m(n, pos, caps, &mut |p, c| {
                    if p == pos && count >= min {
                        return false;
                    }
                    self.rep(n, min, max, greedy, count + 1, p, c, k)
                })
        };
        if greedy {
            more(caps, k) || (count >= min && k(pos, caps))
        } else {
            (count >= min && k(pos, caps)) || more(caps, k)
        }
    }

    fn m(&self, node: &Node, pos: usize, caps: &mut Caps, k: Cont) -> bool {
        let s = self.s;
        match node {
            Node::Char(c, ic) => self.one(pos, caps, k, |x| char_eq(x, *c, *ic)),
            Node::Any(dotall) => self.one(pos, caps, k, |x| *dotall || x != '\n'),
            Node::Set(kind, neg) => self.one(pos, caps, k, |x| set_has(*kind, *neg, x)),
            Node::Class(items, neg, ic) => self.one(pos, caps, k, |x| class_has(items, *neg, *ic, x)),
            Node::Start(multi) => (pos == 0 || (*multi && s[pos - 1] == '\n')) && k(pos, caps),
            Node::End(multi) => {
                let at_end = pos == s.len() || (pos + 1 == s.len() && s[pos] == '\n');
                (at_end || (*multi && s[pos] == '\n')) && k(pos, caps)
            }
            Node::TextStart => pos == 0 && k(pos, caps),
            Node::TextEnd => pos == s.len() && k(pos, caps),
            Node::WordB(neg) => {
                let b = (pos > 0 && self.word_at(pos - 1)) != self.word_at(pos);
                (b != *neg) && k(pos, caps)
            }
            Node::Seq(nodes) => self.seq(nodes, pos, caps, k),
            Node::Alt(branches) => branches.iter().any(|b| self.m(b, pos, caps, k)),
            Node::Group(inner, None) => self.m(inner, pos, caps, k),
            Node::Group(inner, Some(i)) => self.m(inner, pos, caps, &mut |e, c| {
                let prev = c[*i];
                c[*i] = Some((pos, e));
                if k(e, c) {
                    return true;
                }
                c[*i] = prev;
                false
            }),
            Node::Atomic(inner) => {
                let mut end = None;
                if !self.m(inner, pos, caps, &mut |e, _| {
                    end = Some(e);
                    true
                }) {
                    return false;
                }
                k(end.unwrap(), caps)
            }
            Node::Repeat(inner, min, max, greedy) => self.rep(inner, *min, *max, *greedy, 0, pos, caps, k),
            Node::Backref(i, ic) => {
                let Some((a, b)) = caps[*i] else { return false };
                let len = b - a;
                if pos + len > s.len() || !(0..len).all(|j| char_eq(s[a + j], s[pos + j], *ic)) {
                    return false;
                }
                k(pos + len, caps)
            }
            Node::Ahead(inner, neg) => {
                let mut scratch = caps.clone();
                let hit = self.m(inner, pos, &mut scratch, &mut |_, _| true);
                if hit && !*neg {
                    *caps = scratch;
                }
                (hit != *neg) && k(pos, caps)
            }
            Node::Behind(inner, neg) => {
                let mut scratch = caps.clone();
                let hit = (0..=pos).rev().any(|j| self.m(inner, j, &mut scratch, &mut |e, _| e == pos));
                if hit && !*neg {
                    *caps = scratch;
                }
                (hit != *neg) && k(pos, caps)
            }
        }
    }
}

impl Regex {
    /// `re.compile(pattern, re.IGNORECASE if ignore_case else 0)`; the error is
    /// Python's `re.error` message.
    pub fn new(pattern: &str, ignore_case: bool) -> Result<Regex, String> {
        let mut p = Parser { s: pattern.chars().collect(), i: 0, groups: 0, names: HashMap::new() };
        let flags = Flags { ic: ignore_case, dotall: false, multi: false };
        let root = p.alt(flags)?;
        if p.peek() == Some(')') {
            return Err("unbalanced parenthesis".into());
        }
        Ok(Regex { root, groups: p.groups })
    }

    /// `pattern.match(text) is not None`.
    pub fn is_match(&self, text: &str) -> bool {
        let s: Vec<char> = text.chars().collect();
        let ctx = Ctx { s: &s };
        let mut caps: Caps = vec![None; self.groups + 1];
        ctx.m(&self.root, 0, &mut caps, &mut |_, _| true)
    }
}
