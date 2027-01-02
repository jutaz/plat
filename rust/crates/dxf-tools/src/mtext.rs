//! Port of the MText editing/parsing surface of `ezdxf.tools.text`
//! (MTextEditor, MTextContext/ParagraphProperties, MTextParser).
//!
//! Token contexts cross as full structs; a custom initial parser
//! context is out of scope (upstream never passes one). Decimal
//! rounding goes through format/parse (probed), `:g` formatting
//! through the verified `fmt_g`, int banker's rounding through
//! `round_half_even`.

use crate::ToolError;

/// CPython `round(v, ndigits)` via format/parse (probed identical).
fn round_dec(v: f64, nd: usize) -> f64 {
    format!("{:.*}", nd, v).parse().unwrap_or(v)
}

/// Python repr(float): shortest round-trip digits; fixed for
/// -3 <= exp <= 16 (integer digit count) else scientific with 2+
/// digit exponent; integral floats keep ".0". Verified against 60k
/// oracle values.
fn py_repr(v: f64) -> String {
    if v.is_nan() {
        return "nan".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".to_string() } else { "-inf".to_string() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0.0".to_string() } else { "0.0".to_string() };
    }
    let neg = v.is_sign_negative();
    let s = format!("{}", v.abs());
    let (digits, exp): (String, i32) = match s.split_once('e') {
        Some((mant, ex)) => {
            let e: i32 = ex.parse().unwrap();
            let d: String = mant.chars().filter(|c| *c != '.').collect();
            (d.trim_start_matches('0').to_string(), e + 1)
        }
        None => match s.split_once('.') {
            Some((i, f)) => {
                let d = format!("{i}{f}");
                let leading = d.len() - d.trim_start_matches('0').len();
                (d.trim_start_matches('0').to_string(), i.len() as i32 - leading as i32)
            }
            None => (s.clone(), s.len() as i32),
        },
    };
    let digits = digits.trim_end_matches('0').to_string();
    let digits = if digits.is_empty() { "0".to_string() } else { digits };
    let mut out = if (-3..=16).contains(&exp) {
        let (intpart, fracpart) = if exp <= 0 {
            ("0".to_string(), "0".repeat(-exp as usize) + &digits)
        } else if (exp as usize) >= digits.len() {
            (digits.clone() + &"0".repeat(exp as usize - digits.len()), String::new())
        } else {
            (digits[..exp as usize].to_string(), digits[exp as usize..].to_string())
        };
        if fracpart.is_empty() {
            format!("{intpart}.0")
        } else {
            format!("{intpart}.{fracpart}")
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let mant = if rest.is_empty() { first.to_string() } else { format!("{first}.{rest}") };
        let e = exp - 1;
        let esign = if e < 0 { "-" } else { "+" };
        format!("{mant}e{esign}{:0>2}", e.abs())
    };
    if neg {
        out = format!("-{out}");
    }
    out
}
/// Python `f"{v:g}"` (precision 6): 6 significant digits, fixed for
/// -4 <= exp < 6 else scientific with 2+ digit exponent. Verified
/// against 200k oracle values.
fn fmt_g(v: f64) -> String {
    if v.is_nan() {
        return "nan".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".to_string() } else { "-inf".to_string() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".to_string() } else { "0".to_string() };
    }
    let neg = v.is_sign_negative();
    let s = format!("{:.5e}", v.abs());
    let (mant, exp) = s.split_once('e').unwrap();
    let e: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let mut out = if (-4..6).contains(&e) {
        let cut = e + 1;
        let (intpart, fracpart) = if cut <= 0 {
            ("0".to_string(), "0".repeat(-cut as usize) + &digits)
        } else if (cut as usize) >= digits.len() {
            (digits.clone() + &"0".repeat(cut as usize - digits.len()), String::new())
        } else {
            (digits[..cut as usize].to_string(), digits[cut as usize..].to_string())
        };
        let frac = fracpart.trim_end_matches('0');
        if frac.is_empty() {
            intpart
        } else {
            format!("{intpart}.{frac}")
        }
    } else {
        let mant = mant.trim_end_matches('0').trim_end_matches('.');
        let esign = if e < 0 { "-" } else { "+" };
        format!("{mant}e{esign}{:0>2}", e.abs())
    };
    if neg {
        out = format!("-{out}");
    }
    out
}

// ---------------------------------------------------------------------------
// font face / paragraph / context
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct FontFace {
    pub filename: String,
    pub family: String,
    pub style: String,
    pub weight: i64,
    pub width: i64,
}

impl FontFace {
    fn default_face() -> FontFace {
        FontFace {
            filename: String::new(),
            family: "sans-serif".to_string(),
            style: "Regular".to_string(),
            weight: 400,
            width: 5,
        }
    }
}

#[derive(Debug, Clone)]
pub enum TabStop {
    Int(i64),
    Float(f64),
    Str(String),
}

impl TabStop {
    fn g(&self) -> String {
        match self {
            TabStop::Int(i) => fmt_g(*i as f64),
            TabStop::Float(f) => fmt_g(*f),
            TabStop::Str(s) => s.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Paragraph {
    pub indent: Num,
    pub left: Num,
    pub right: Num,
    pub align: i64,
    pub tabs: Vec<TabStop>,
}

#[derive(Debug, Clone, Copy)]
pub enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    fn g(&self) -> String {
        match self {
            Num::Int(i) => fmt_g(*i as f64),
            Num::Float(f) => fmt_g(*f),
        }
    }

    fn is_zero(&self) -> bool {
        match self {
            Num::Int(i) => *i == 0,
            Num::Float(f) => *f == 0.0,
        }
    }
}

fn align_char(align: i64) -> Result<&'static str, ToolError> {
    match align {
        0 => Ok(""),
        1 => Ok("l"),
        2 => Ok("r"),
        3 => Ok("c"),
        4 => Ok("j"),
        5 => Ok("d"),
        _ => Err(ToolError::Key),
    }
}

impl Paragraph {
    pub fn tostring(&self) -> Result<String, ToolError> {
        let mut args: Vec<String> = vec![];
        if !self.indent.is_zero() {
            args.push(format!("i{}", self.indent.g()));
            args.push(",".to_string());
        }
        if !self.left.is_zero() {
            args.push(format!("l{}", self.left.g()));
            args.push(",".to_string());
        }
        if !self.right.is_zero() {
            args.push(format!("r{}", self.right.g()));
            args.push(",".to_string());
        }
        if self.align != 0 {
            args.push(format!("q{}", align_char(self.align)?));
            args.push(",".to_string());
        }
        if !self.tabs.is_empty() {
            args.push(format!("t{}", self.tabs.iter().map(|t| t.g()).collect::<Vec<_>>().join(",")));
            args.push(",".to_string());
        }
        if args.is_empty() {
            return Ok(String::new());
        }
        args.pop();
        Ok(format!("\\px{};", args.join("")))
    }
}

pub const UNDERLINE: i64 = 1;
pub const STRIKE_THROUGH: i64 = 2;
pub const OVERLINE: i64 = 4;

#[derive(Debug, Clone)]
pub struct MTextContext {
    pub stroke: i64,
    pub continue_stroke: bool,
    pub aci: i64,
    pub rgb: Option<[i64; 3]>,
    pub align: i64,
    pub font_face: FontFace,
    pub cap_height: f64,
    pub width_factor: f64,
    pub char_tracking_factor: f64,
    pub oblique: f64,
    pub paragraph: Paragraph,
}

impl MTextContext {
    pub fn new() -> MTextContext {
        MTextContext {
            stroke: 0,
            continue_stroke: false,
            aci: 7,
            rgb: None,
            align: 0,
            font_face: FontFace::default_face(),
            cap_height: 1.0,
            width_factor: 1.0,
            char_tracking_factor: 1.0,
            oblique: 0.0,
            paragraph: Paragraph {
                indent: Num::Int(0),
                left: Num::Int(0),
                right: Num::Int(0),
                align: 0,
                tabs: vec![],
            },
        }
    }

    pub fn set_aci(&mut self, aci: i64) -> Result<(), ToolError> {
        if (0..=256).contains(&aci) {
            self.aci = aci;
            self.rgb = None;
            Ok(())
        } else {
            Err(ToolError::Value)
        }
    }

    fn set_stroke(&mut self, flag: i64, state: bool) {
        if state {
            self.stroke |= flag;
        } else {
            self.stroke &= !flag;
        }
    }

    pub fn underline(&self) -> bool {
        self.stroke & UNDERLINE != 0
    }

    pub fn strike_through(&self) -> bool {
        self.stroke & STRIKE_THROUGH != 0
    }

    pub fn overline(&self) -> bool {
        self.stroke & OVERLINE != 0
    }

    pub fn has_any_stroke(&self) -> bool {
        self.stroke != 0
    }
}

// ---------------------------------------------------------------------------
// editor
// ---------------------------------------------------------------------------

const MTEXT_COLOR_INDEX: [(&str, i64); 7] = [
    ("red", 1),
    ("yellow", 2),
    ("green", 3),
    ("cyan", 4),
    ("blue", 5),
    ("magenta", 6),
    ("white", 7),
];

pub struct MTextEditor {
    text: String,
}

impl MTextEditor {
    pub fn new(init: &str) -> MTextEditor {
        MTextEditor { text: init.to_string() }
    }

    pub fn result(self) -> String {
        self.text
    }

    fn append(&mut self, s: &str) {
        self.text.push_str(s);
    }

    fn round3s(v: Num) -> String {
        match v {
            Num::Int(i) => i.to_string(),
            // f"{round(x, 3)}": decimal rounding, then repr formatting
            Num::Float(f) => py_repr(round_dec(f, 3)),
        }
    }

    pub fn apply(&mut self, op: &EditorOp) -> Result<(), ToolError> {
        match op {
            EditorOp::Append(t) => self.append(t),
            EditorOp::Stack(u, l, t) => {
                if !["^", "/", "#"].contains(&t.as_str()) {
                    return Err(ToolError::Value);
                }
                let t = if t == "^" { "^ ".to_string() } else { t.clone() };
                self.append(&format!("\\S{u}{t}{l};"));
            }
            EditorOp::Color(name) => {
                let key = name.to_lowercase();
                let aci = MTEXT_COLOR_INDEX
                    .iter()
                    .find(|(n, _)| *n == key)
                    .map(|(_, v)| *v)
                    .ok_or(ToolError::Key)?;
                self.append(&format!("\\C{aci};"));
            }
            EditorOp::Aci(a) => {
                if !(0..=256).contains(a) {
                    return Err(ToolError::Value);
                }
                self.append(&format!("\\C{a};"));
            }
            EditorOp::Rgb(c) => {
                // stored order is (b, g, r)!
                let v = crate::colors::rgb2int([c[2], c[1], c[0]]);
                self.append(&format!("\\c{v};"));
            }
            EditorOp::Font(n, b, i) => {
                self.append(&format!("\\f{n}|b{}|i{};", *b as u8, *i as u8));
            }
            EditorOp::Height(v) => self.append(&format!("\\H{};", Self::round3s(*v))),
            EditorOp::ScaleHeight(v) => self.append(&format!("\\H{}x;", Self::round3s(*v))),
            EditorOp::WidthFactor(v) => self.append(&format!("\\W{};", Self::round3s(*v))),
            EditorOp::CharTracking(v) => self.append(&format!("\\T{};", Self::round3s(*v))),
            EditorOp::Oblique(v) => self.append(&format!("\\Q{};", v.trunc() as i64)),
            EditorOp::Group(t) => self.append(&format!("{{{t}}}")),
            EditorOp::Underline(t) => self.append(&format!("\\L{t}\\l")),
            EditorOp::Overline(t) => self.append(&format!("\\O{t}\\o")),
            EditorOp::Strike(t) => self.append(&format!("\\K{t}\\k")),
            EditorOp::Paragraph(p) => self.append(&p.tostring()?),
            EditorOp::BulletList(indent, bullets, content) => {
                let items = Paragraph {
                    indent: Num::Float(-indent * 0.75),
                    left: Num::Float(*indent),
                    right: Num::Int(0),
                    align: 0,
                    tabs: vec![TabStop::Float(*indent)],
                }
                .tostring()?;
                let mut body = String::new();
                for (b, c) in bullets.iter().zip(content.iter()) {
                    body.push_str(&format!("{b}^I{c}\\P"));
                }
                self.append(&format!("{{{items}{body}}}"));
            }
            EditorOp::Clear => self.text.clear(),
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub enum EditorOp {
    Append(String),
    Stack(String, String, String),
    Color(String),
    Aci(i64),
    Rgb([i64; 3]),
    Font(String, bool, bool),
    Height(Num),
    ScaleHeight(Num),
    WidthFactor(Num),
    CharTracking(Num),
    Oblique(f64),
    Group(String),
    Underline(String),
    Overline(String),
    Strike(String),
    Paragraph(Paragraph),
    BulletList(f64, Vec<String>, Vec<String>),
    Clear,
}

// ---------------------------------------------------------------------------
// scanner / caret / float lexer
// ---------------------------------------------------------------------------

pub struct Scanner {
    chars: Vec<char>,
    index: usize,
}

impl Scanner {
    pub fn new(text: &str) -> Scanner {
        Scanner { chars: text.chars().collect(), index: 0 }
    }

    pub fn has_data(&self) -> bool {
        self.index < self.chars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index >= self.chars.len()
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn peek(&self, offset: usize) -> Option<char> {
        self.chars.get(self.index + offset).copied()
    }

    pub fn peek_checked(&self, offset: i64) -> Result<Option<char>, ToolError> {
        if offset < 0 {
            return Err(ToolError::Value);
        }
        Ok(self.peek(offset as usize))
    }

    pub fn get(&mut self) -> Option<char> {
        let c = self.chars.get(self.index).copied();
        if c.is_some() {
            self.index += 1;
        }
        c
    }

    pub fn consume(&mut self, count: i64) -> Result<(), ToolError> {
        if count < 1 {
            return Err(ToolError::Value);
        }
        self.index += count as usize;
        Ok(())
    }

    pub fn consume_unchecked(&mut self, count: usize) {
        self.index += count;
    }

    pub fn tail(&self) -> String {
        self.chars[self.index.min(self.chars.len())..].iter().collect()
    }

    pub fn find(&self, target: char, escape: bool) -> i64 {
        let mut i = self.index;
        while i < self.chars.len() {
            let c = self.chars[i];
            if escape && c == '\\' && self.chars.get(i + 1) == Some(&target) {
                i += 2;
                continue;
            }
            if c == target {
                return i as i64;
            }
            i += 1;
        }
        -1
    }

    pub fn substr(&self, stop: i64) -> Result<String, ToolError> {
        if stop < self.index as i64 {
            return Err(ToolError::Index);
        }
        let end = (stop as usize).min(self.chars.len());
        Ok(self.chars[self.index..end].iter().collect())
    }

    pub fn substr2(&self, start: usize, stop: usize) -> String {
        self.chars[start..stop].iter().collect()
    }
}

/// DXF caret decoding (`^X` -> control char); `^` before a newline
/// or at the end stays verbatim, like the `\\^(.)` regex.
pub fn caret_decode(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '^' && i + 1 < chars.len() && chars[i + 1] != '\n' {
            let c = chars[i + 1] as u32;
            let d = ((c as i64 - 64).rem_euclid(126)) as u32;
            out.push(char::from_u32(d).unwrap());
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Manual `re.match(RE_FLOAT)` prefix lexer; returns match length
/// (0 = no match). Greedy exactly like the regex.
fn match_float_prefix(chars: &[char], allow_x: bool) -> usize {
    let mut i = 0;
    if chars.get(i) == Some(&'+') || chars.get(i) == Some(&'-') {
        i += 1;
    }
    let mut j = i;
    while j < chars.len() && dxf_lldxf::recover::digit_val(chars[j], false).is_some() {
        j += 1;
    }
    if j > i {
        i = j;
        if chars.get(i) == Some(&'.') {
            i += 1;
            while i < chars.len() && dxf_lldxf::recover::digit_val(chars[i], false).is_some() {
                i += 1;
            }
        }
    } else if chars.get(i) == Some(&'.') {
        i += 1;
        let k = i;
        while i < chars.len() && dxf_lldxf::recover::digit_val(chars[i], false).is_some() {
            i += 1;
        }
        if i == k {
            return 0;
        }
    } else {
        return 0;
    }
    if chars.get(i) == Some(&'e') || chars.get(i) == Some(&'E') {
        let mut k = i + 1;
        if chars.get(k) == Some(&'+') || chars.get(k) == Some(&'-') {
            k += 1;
        }
        let m = k;
        while k < chars.len() && dxf_lldxf::recover::digit_val(chars[k], false).is_some() {
            k += 1;
        }
        if k > m {
            i = k;
        }
    }
    if allow_x && chars.get(i) == Some(&'x') {
        i += 1;
    }
    i
}

fn match_int_prefix(chars: &[char]) -> usize {
    let mut i = 0;
    while i < chars.len() && dxf_lldxf::recover::digit_val(chars[i], false).is_some() {
        i += 1;
    }
    i
}

// ---------------------------------------------------------------------------
// parser
// ---------------------------------------------------------------------------

pub const T_NONE: i64 = 0;
pub const T_WORD: i64 = 1;
pub const T_STACK: i64 = 2;
pub const T_SPACE: i64 = 3;
pub const T_NBSP: i64 = 4;
pub const T_TABULATOR: i64 = 5;
pub const T_NEW_PARAGRAPH: i64 = 6;
pub const T_NEW_COLUMN: i64 = 7;
pub const T_WRAP_AT_DIMLINE: i64 = 8;
pub const T_PROPERTIES_CHANGED: i64 = 9;

#[derive(Debug, Clone)]
pub enum TokData {
    Str(String),
    Stack(String, String, String),
}

struct UnknownCommand;

pub struct Parser {
    scanner: Scanner,
    ctx: MTextContext,
    stack: Vec<MTextContext>,
    continue_stroke: bool,
    yield_props: bool,
}

impl Parser {
    pub fn new(content: &str, yield_props: bool) -> Parser {
        Parser {
            scanner: Scanner::new(&caret_decode(content)),
            ctx: MTextContext::new(),
            stack: vec![],
            continue_stroke: false,
            yield_props,
        }
    }

    /// `MTextParser(content, ctx)`: parse with a custom initial context.
    pub fn with_context(content: &str, ctx: MTextContext, yield_props: bool) -> Parser {
        let mut p = Parser::new(content, yield_props);
        p.ctx = ctx;
        p
    }

    pub fn context(&self) -> &MTextContext {
        &self.ctx
    }

    fn word_and_token(
        &mut self,
        word: String,
        token: i64,
        followup: &mut Option<i64>,
    ) -> (i64, Option<TokData>) {
        self.scanner.consume_unchecked(1);
        if !word.is_empty() {
            *followup = Some(token);
            (T_WORD, Some(TokData::Str(word)))
        } else {
            (token, None)
        }
    }

    fn next_token(&mut self, followup: &mut Option<i64>) -> Result<Option<(i64, Option<TokData>)>, ToolError> {
        let mut word = String::new();
        while self.scanner.has_data() {
            let mut escape = false;
            // A missing char behaves like "" (notably `"" in "\\{}"`
            // is True, yielding the trailing-backslash SPACE).
            let mut letter = self.scanner.peek(0);
            let cmd_start = self.scanner.index();
            if letter == Some('\\') {
                let p1 = self.scanner.peek(1);
                if p1 == Some('\\') || p1 == Some('{') || p1 == Some('}') || p1.is_none() {
                    escape = true;
                    self.scanner.consume_unchecked(1);
                    letter = self.scanner.peek(0);
                } else {
                    if !word.is_empty() {
                        return Ok(Some((T_WORD, Some(TokData::Str(word)))));
                    }
                    self.scanner.consume_unchecked(1);
                    // get() is Some: peek(1) was a real char above
                    let cmd = self.scanner.get().unwrap_or('\0');
                    if cmd == '~' {
                        return Ok(Some((T_NBSP, None)));
                    }
                    if cmd == 'P' {
                        return Ok(Some((T_NEW_PARAGRAPH, None)));
                    }
                    if cmd == 'N' {
                        return Ok(Some((T_NEW_COLUMN, None)));
                    }
                    if cmd == 'X' {
                        return Ok(Some((T_WRAP_AT_DIMLINE, None)));
                    }
                    if cmd == 'S' {
                        let (n, d, t) = self.parse_stacking()?;
                        return Ok(Some((T_STACK, Some(TokData::Stack(n, d, t)))));
                    }
                    if cmd != '\0' {
                        match self.parse_properties(cmd) {
                            Ok(()) => {
                                if self.yield_props {
                                    let s = self.scanner.substr2(cmd_start, self.scanner.index());
                                    return Ok(Some((T_PROPERTIES_CHANGED, Some(TokData::Str(s)))));
                                }
                            }
                            Err(UnknownCommand) => {
                                word.push('\\');
                                word.push(cmd);
                            }
                        }
                    }
                    continue;
                }
            }
            // control chars (caret decoding already done)
            let mut ch = letter;
            if ch.is_some() && ch.unwrap() < ' ' {
                if ch.unwrap() == '\t' {
                    let r = self.word_and_token(word, T_TABULATOR, followup);
                    return Ok(Some(r));
                }
                if ch.unwrap() == '\n' {
                    let r = self.word_and_token(word, T_NEW_PARAGRAPH, followup);
                    return Ok(Some(r));
                }
                ch = Some(' ');
            }
            if ch.is_none() {
                ch = Some(' ');
            }
            let mut ch = ch.unwrap();
            if ch == '%' && self.scanner.peek(1) == Some('%') {
                if let Some(code) = self.scanner.peek(2) {
                    let key = code.to_lowercase().next().unwrap_or(code);
                    let special = match key {
                        'c' => Some('Ø'),
                        'd' => Some('°'),
                        'p' => Some('±'),
                        '%' => Some('%'),
                        _ => None,
                    };
                    if let Some(sp) = special {
                        self.scanner.consume_unchecked(2);
                        ch = sp;
                    }
                }
            }
            if ch == ' ' {
                let r = self.word_and_token(word, T_SPACE, followup);
                return Ok(Some(r));
            }
            if !escape {
                if ch == '{' {
                    if !word.is_empty() {
                        return Ok(Some((T_WORD, Some(TokData::Str(word)))));
                    } else {
                        self.scanner.consume_unchecked(1);
                        self.stack.push(self.ctx.clone());
                        continue;
                    }
                } else if ch == '}' {
                    if !word.is_empty() {
                        return Ok(Some((T_WORD, Some(TokData::Str(word)))));
                    } else {
                        self.scanner.consume_unchecked(1);
                        if let Some(c) = self.stack.pop() {
                            self.ctx = c;
                        }
                        continue;
                    }
                }
            }
            self.scanner.consume_unchecked(1);
            if ch >= ' ' {
                word.push(ch);
            }
        }
        if !word.is_empty() {
            return Ok(Some((T_WORD, Some(TokData::Str(word)))));
        }
        Ok(None)
    }

    pub fn parse(&mut self) -> Result<(Vec<(i64, MTextContext, Option<TokData>)>, MTextContext), ToolError> {
        let mut out = vec![];
        let mut followup: Option<i64> = None;
        loop {
            match self.next_token(&mut followup)? {
                Some((t, d)) => {
                    out.push((t, self.ctx.clone(), d));
                    if let Some(f) = followup.take() {
                        out.push((f, self.ctx.clone(), None));
                    }
                }
                None => break,
            }
        }
        Ok((out, self.ctx.clone()))
    }

    fn extract_expression(&mut self, escape: bool) -> String {
        let stop = self.scanner.find(';', escape);
        let expr = if stop < 0 {
            self.scanner.tail()
        } else {
            self.scanner.substr2(self.scanner.index(), stop as usize)
        };
        self.scanner.consume_unchecked(expr.chars().count() + 1);
        expr
    }

    fn parse_stacking(&mut self) -> Result<(String, String, String), ToolError> {
        let text = self.extract_expression(true);
        let chars: Vec<char> = text.chars().collect();
        let mut sc = Scanner { chars, index: 0 };
        // peek with control-char folding; None only when the caller
        // overruns, which the oracle turns into TypeError (ord("")).
        let peek_char = |sc: &Scanner| -> Result<char, ToolError> {
            match sc.peek(0) {
                Some(c) => Ok(if (c as u32) < 32 { ' ' } else { c }),
                None => Err(ToolError::Type),
            }
        };
        let get_next = |s: &mut Scanner| -> Result<(char, bool), ToolError> {
            let mut esc = false;
            let mut c = peek_char(s)?;
            if c == '\\' {
                esc = true;
                s.consume_unchecked(1);
                c = peek_char(s)?;
            }
            s.consume_unchecked(1);
            Ok((c, esc))
        };
        // numerator
        let mut word = String::new();
        let mut stacking_type = String::new();
        while sc.has_data() {
            let (c, esc) = get_next(&mut sc)?;
            if !esc && (c == '^' || c == '/' || c == '#') {
                stacking_type = c.to_string();
                break;
            }
            word.push(c);
        }
        let numerator = word;
        // denominator
        let mut den = String::new();
        while sc.has_data() {
            let (c, _) = get_next(&mut sc)?;
            den.push(c);
        }
        Ok((numerator, den, stacking_type))
    }

    fn parse_properties(&mut self, cmd: char) -> Result<(), UnknownCommand> {
        let mut new_ctx = self.ctx.clone();
        match cmd {
            'L' => {
                new_ctx.set_stroke(UNDERLINE, true);
                self.continue_stroke = true;
            }
            'l' => {
                new_ctx.set_stroke(UNDERLINE, false);
                if !new_ctx.has_any_stroke() {
                    self.continue_stroke = false;
                }
            }
            'O' => {
                new_ctx.set_stroke(OVERLINE, true);
                self.continue_stroke = true;
            }
            'o' => {
                new_ctx.set_stroke(OVERLINE, false);
                if !new_ctx.has_any_stroke() {
                    self.continue_stroke = false;
                }
            }
            'K' => {
                new_ctx.set_stroke(STRIKE_THROUGH, true);
                self.continue_stroke = true;
            }
            'k' => {
                new_ctx.set_stroke(STRIKE_THROUGH, false);
                if !new_ctx.has_any_stroke() {
                    self.continue_stroke = false;
                }
            }
            'A' => self.parse_align(&mut new_ctx),
            'C' => self.parse_aci_color(&mut new_ctx),
            'c' => self.parse_rgb_color(&mut new_ctx),
            'H' => self.parse_height(&mut new_ctx),
            'W' => self.parse_width(&mut new_ctx),
            'Q' => self.parse_oblique(&mut new_ctx),
            'T' => self.parse_char_tracking(&mut new_ctx),
            'p' => self.parse_paragraph_properties(&mut new_ctx),
            'f' | 'F' => self.parse_font_properties(&mut new_ctx),
            _ => return Err(UnknownCommand),
        }
        new_ctx.continue_stroke = self.continue_stroke;
        self.ctx = new_ctx;
        Ok(())
    }

    fn parse_align(&mut self, ctx: &mut MTextContext) {
        let c = self.scanner.get().unwrap_or('\0');
        if c == '0' || c == '1' || c == '2' {
            ctx.align = c as i64 - '0' as i64;
        } else {
            ctx.align = 0;
        }
        self.consume_optional_terminator();
    }

    fn parse_float_value_or_factor(&mut self, value: f64, relative: bool) -> f64 {
        let tail: Vec<char> = self.scanner.tail().chars().collect();
        let n = match_float_prefix(&tail, relative);
        if n == 0 {
            return value;
        }
        let expr: String = tail[..n]
            .iter()
            .map(|&c| {
                match dxf_lldxf::recover::digit_val(c, false).and_then(|d| char::from_digit(d, 10)) {
                    Some(d) => d,
                    None => c,
                }
            })
            .collect();
        self.scanner.consume_unchecked(n);
        let mut expr = expr;
        if expr.starts_with('.') {
            expr = format!("0{expr}");
        }
        if relative && expr.ends_with('x') {
            let factor: f64 = expr[..expr.len() - 1].parse().unwrap_or(1.0);
            value * factor.abs()
        } else {
            expr.parse::<f64>().unwrap_or(value).abs()
        }
    }

    fn parse_height(&mut self, ctx: &mut MTextContext) {
        ctx.cap_height = self.parse_float_value_or_factor(ctx.cap_height, true);
        self.consume_optional_terminator();
    }

    fn parse_width(&mut self, ctx: &mut MTextContext) {
        ctx.width_factor = self.parse_float_value_or_factor(ctx.width_factor, true);
        self.consume_optional_terminator();
    }

    fn parse_char_tracking(&mut self, ctx: &mut MTextContext) {
        ctx.char_tracking_factor =
            self.parse_float_value_or_factor(ctx.char_tracking_factor, true);
        self.consume_optional_terminator();
    }

    fn parse_oblique(&mut self, ctx: &mut MTextContext) {
        let tail: Vec<char> = self.scanner.tail().chars().collect();
        let n = match_float_prefix(&tail, false);
        if n > 0 {
            let expr: String = tail[..n]
            .iter()
            .map(|&c| {
                match dxf_lldxf::recover::digit_val(c, false).and_then(|d| char::from_digit(d, 10)) {
                    Some(d) => d,
                    None => c,
                }
            })
            .collect();
            self.scanner.consume_unchecked(n);
            let expr = if expr.starts_with('.') { format!("0{expr}") } else { expr };
            if let Ok(v) = expr.parse::<f64>() {
                ctx.oblique = v;
            }
        }
        self.consume_optional_terminator();
    }

    fn parse_aci_color(&mut self, ctx: &mut MTextContext) {
        let tail: Vec<char> = self.scanner.tail().chars().collect();
        let n = match_int_prefix(&tail);
        if n > 0 {
            let expr: String = tail[..n]
            .iter()
            .map(|&c| {
                match dxf_lldxf::recover::digit_val(c, false).and_then(|d| char::from_digit(d, 10)) {
                    Some(d) => d,
                    None => c,
                }
            })
            .collect();
            self.scanner.consume_unchecked(n);
            if let Ok(aci) = expr.parse::<i64>() {
                if aci < 257 {
                    let _ = ctx.set_aci(aci);
                }
            }
        }
        self.consume_optional_terminator();
    }

    fn parse_rgb_color(&mut self, ctx: &mut MTextContext) {
        let tail: Vec<char> = self.scanner.tail().chars().collect();
        let n = match_int_prefix(&tail);
        if n > 0 {
            let expr: String = tail[..n]
            .iter()
            .map(|&c| {
                match dxf_lldxf::recover::digit_val(c, false).and_then(|d| char::from_digit(d, 10)) {
                    Some(d) => d,
                    None => c,
                }
            })
            .collect();
            self.scanner.consume_unchecked(n);
            if let Ok(v) = expr.parse::<u128>() {
                // stored order is (r, g, b) from an (r, g, b) int:
                // oracle unpacks `b, g, r = int2rgb(...)`, i.e. swapped
                let rgb = crate::colors::int2rgb((v & 0xFFFFFF) as u32);
                ctx.rgb = Some([rgb[2] as i64, rgb[1] as i64, rgb[0] as i64]);
            }
        }
        self.consume_optional_terminator();
    }

    fn parse_paragraph_properties(&mut self, ctx: &mut MTextContext) {
        let text = self.extract_expression(false);
        let chars: Vec<char> = text.chars().collect();
        let mut sc = Scanner { chars, index: 0 };
        let mut indent = ctx.paragraph.indent_num();
        let mut left = ctx.paragraph.left_num();
        let mut right = ctx.paragraph.right_num();
        let mut align = ctx.paragraph.align;
        let mut tabs: Vec<TabStop> = ctx.paragraph.tabs.clone();
        let skip_commas = |sc: &mut Scanner| {
            while sc.peek(0) == Some(',') {
                sc.consume_unchecked(1);
            }
        };
        let float_expr = |sc: &mut Scanner| -> String {
            let tail: Vec<char> = sc.tail().chars().collect();
            let n = match_float_prefix(&tail, false);
            if n == 0 {
                return String::new();
            }
            let expr: String = tail[..n]
            .iter()
            .map(|&c| {
                match dxf_lldxf::recover::digit_val(c, false).and_then(|d| char::from_digit(d, 10)) {
                    Some(d) => d,
                    None => c,
                }
            })
            .collect();
            sc.consume_unchecked(n);
            // skip commas like the oracle
            while sc.peek(0) == Some(',') {
                sc.consume_unchecked(1);
            }
            expr
        };
        while sc.has_data() {
            let cmd = sc.get().unwrap_or('\0');
            match cmd {
                'i' => {
                    let e = float_expr(&mut sc);
                    if !e.is_empty() {
                        indent = Num::Float(e.parse().unwrap_or(0.0));
                    }
                }
                'l' => {
                    let e = float_expr(&mut sc);
                    if !e.is_empty() {
                        left = Num::Float(e.parse().unwrap_or(0.0));
                    }
                }
                'r' => {
                    let e = float_expr(&mut sc);
                    if !e.is_empty() {
                        right = Num::Float(e.parse().unwrap_or(0.0));
                    }
                }
                'x' => {}
                'q' => {
                    let a = sc.get().unwrap_or('\0');
                    align = match a {
                        'l' => 1,
                        'r' => 2,
                        'c' => 3,
                        'j' => 4,
                        'd' => 5,
                        _ => 0,
                    };
                    skip_commas(&mut sc);
                }
                't' => {
                    tabs = vec![];
                    while sc.has_data() {
                        let t = sc.peek(0).unwrap_or('\0');
                        if t == 'r' || t == 'c' {
                            sc.consume_unchecked(1);
                            let e = float_expr(&mut sc);
                            tabs.push(TabStop::Str(format!("{t}{e}")));
                        } else {
                            let e = float_expr(&mut sc);
                            if !e.is_empty() {
                                tabs.push(TabStop::Float(e.parse().unwrap_or(0.0)));
                            } else {
                                sc.consume_unchecked(1);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        ctx.paragraph = Paragraph { indent, left, right, align, tabs };
    }

    fn parse_font_properties(&mut self, ctx: &mut MTextContext) {
        let expr = self.extract_expression(false);
        let parts: Vec<&str> = expr.split('|').collect();
        if !parts.is_empty() && !parts[0].is_empty() {
            let mut style = "Regular".to_string();
            let mut weight = 400i64;
            for part in &parts[1..] {
                if part.starts_with("b1") {
                    weight = 700;
                } else if part.starts_with("i1") {
                    style = "Italic".to_string();
                }
            }
            ctx.font_face = FontFace {
                filename: String::new(),
                family: parts[0].to_string(),
                style,
                weight,
                width: 5,
            };
        }
    }

    fn consume_optional_terminator(&mut self) {
        if self.scanner.peek(0) == Some(';') {
            self.scanner.consume_unchecked(1);
        }
    }
}

impl Paragraph {
    fn indent_num(&self) -> Num {
        match self.indent {
            Num::Int(i) => Num::Float(i as f64),
            n => n,
        }
    }

    fn left_num(&self) -> Num {
        match self.left {
            Num::Int(i) => Num::Float(i as f64),
            n => n,
        }
    }

    fn right_num(&self) -> Num {
        match self.right {
            Num::Int(i) => Num::Float(i as f64),
            n => n,
        }
    }
}
