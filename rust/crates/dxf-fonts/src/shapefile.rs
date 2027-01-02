//! Port of `ezdxf.fonts.shapefile` (SHX/SHP parser, glyph renderer, GlyphCache).
//!
//! Errors are Python exception type names, as compared across the bridge.

use dxf_math::bulge::bulge_to_arc;
use dxf_math::ellipse::EllipseGeom;
use dxf_math::{Matrix44, Vec3};
use dxf_path::Path;
use dxf_shapes::npshapes::{Path2d, P2};
use std::collections::HashMap;
use std::hash::Hash;

pub type E = &'static str;

pub const UNSUPPORTED_SHAPE_FILE: E = "UnsupportedShapeFile";
pub const UNSUPPORTED_SHAPE_NUMBER: E = "UnsupportedShapeNumber";
pub const INVALID_FONT_DEFINITION: E = "InvalidFontDefinition";
pub const INVALID_FONT_PARAMETERS: E = "InvalidFontParameters";
pub const INVALID_SHAPE_RECORD: E = "InvalidShapeRecord";
pub const FILE_STRUCTURE_ERROR: E = "FileStructureError";
pub const STACK_UNDERFLOW: E = "StackUnderflow";
const INDEX: E = "IndexError";
const VALUE: E = "ValueError";
const ASSERTION: E = "AssertionError";
const ATTRIBUTE: E = "AttributeError";
const ZERO_DIVISION: E = "ZeroDivisionError";
const RECURSION: E = "RecursionError";
const KEY: E = "KeyError";

const ORD_NULL: u8 = b'0';
const ORD_MINUS: u8 = b'-';
const SHX_SHAPES_START_INDEX: usize = 0x17;
const SHX_UNIFONT_START_INDEX: usize = 0x18;
const RECURSION_LIMIT: usize = 900;
const SINGLE_CODES: [i64; 5] = [1, 2, 5, 6, 14];
const VEC_X: [f64; 16] = [1.0, 1.0, 1.0, 0.5, 0.0, -0.5, -1.0, -1.0, -1.0, -1.0, -1.0, -0.5, 0.0, 0.5, 1.0, 1.0];
const VEC_Y: [f64; 16] = [0.0, 0.5, 1.0, 1.0, 1.0, 1.0, 1.0, 0.5, 0.0, -0.5, -1.0, -1.0, -1.0, -1.0, -1.0, -0.5];

pub const ENCODING_SHAPE_FILE: i64 = 2;

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

fn strip(s: &[u8]) -> &[u8] {
    let mut a = 0;
    let mut b = s.len();
    while a < b && is_ws(s[a]) {
        a += 1;
    }
    while b > a && is_ws(s[b - 1]) {
        b -= 1;
    }
    &s[a..b]
}

fn split_bytes(s: &[u8], sep: u8, maxsplit: Option<usize>) -> Vec<&[u8]> {
    let mut out = vec![];
    let mut start = 0;
    for (i, &b) in s.iter().enumerate() {
        if b == sep && maxsplit.map_or(true, |m| out.len() < m) {
            out.push(&s[start..i]);
            start = i + 1;
        }
    }
    out.push(&s[start..]);
    out
}

/// Python `int(bytes, base)` for base 10 and 16.
pub fn py_int(s: &[u8], base: u32) -> Result<i64, E> {
    let mut s = strip(s);
    let mut neg = false;
    if let Some(&c) = s.first() {
        if c == b'+' || c == b'-' {
            neg = c == b'-';
            s = &s[1..];
        }
    }
    let mut prefixed = false;
    if base == 16 && s.len() >= 2 && s[0] == b'0' && (s[1] == b'x' || s[1] == b'X') {
        s = &s[2..];
        prefixed = true;
    }
    let mut can_underscore = prefixed;
    let mut digits = 0;
    let mut value: i64 = 0;
    for &c in s {
        if c == b'_' {
            if !can_underscore {
                return Err(VALUE);
            }
            can_underscore = false;
            continue;
        }
        let d = (c as char).to_digit(base).ok_or(VALUE)?;
        can_underscore = true;
        digits += 1;
        value = value.checked_mul(base as i64).and_then(|v| v.checked_add(d as i64)).ok_or(VALUE)?;
    }
    if digits == 0 || s.last() == Some(&b'_') {
        return Err(VALUE);
    }
    Ok(if neg { -value } else { value })
}

pub struct OrderedMap<K, V> {
    entries: Vec<Option<(K, V)>>,
    index: HashMap<K, usize>,
}

impl<K: Hash + Eq + Clone, V> Default for OrderedMap<K, V> {
    fn default() -> Self {
        OrderedMap { entries: vec![], index: HashMap::new() }
    }
}

impl<K: Hash + Eq + Clone, V> OrderedMap<K, V> {
    pub fn insert(&mut self, k: K, v: V) {
        if let Some(&i) = self.index.get(&k) {
            self.entries[i] = Some((k, v));
            return;
        }
        self.index.insert(k.clone(), self.entries.len());
        self.entries.push(Some((k, v)));
    }

    pub fn get(&self, k: &K) -> Option<&V> {
        self.index.get(k).and_then(|&i| self.entries[i].as_ref().map(|e| &e.1))
    }

    pub fn contains_key(&self, k: &K) -> bool {
        self.index.contains_key(k)
    }

    pub fn remove(&mut self, k: &K) -> Option<V> {
        let i = self.index.remove(k)?;
        self.entries[i].take().map(|e| e.1)
    }

    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().filter_map(|e| e.as_ref().map(|e| (&e.0, &e.1)))
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.iter().map(|e| e.1)
    }
}

#[derive(Debug, Clone)]
pub struct Symbol {
    pub number: i64,
    pub byte_count: i64,
    pub name: Vec<u8>,
    pub data: Vec<i64>,
}

impl Symbol {
    pub fn export_str(&self, as_num: i64) -> Vec<Vec<u8>> {
        let num = if as_num != 0 { as_num } else { self.number };
        let digits = format!("{:X}", num.unsigned_abs());
        let width = if num < 0 { 4 } else { 5 };
        let sign = if num < 0 { "-" } else { "" };
        let mut head = format!("*{sign}{digits:0>width$},{},", self.byte_count).into_bytes();
        head.extend_from_slice(&self.name);
        let mut export = vec![head];
        export.extend(format_shape_data_string(&self.data));
        export
    }
}

pub fn format_shape_data_string(data: &[i64]) -> Vec<Vec<u8>> {
    let mut export = vec![];
    let mut s: Vec<u8> = vec![];
    for num in data {
        let mut s2 = s.clone();
        s2.extend_from_slice(format!("{num},").as_bytes());
        if s2.len() < 80 {
            s = s2;
        } else {
            export.push(s[..s.len().saturating_sub(1)].to_vec());
            s = format!(",{num},").into_bytes();
        }
    }
    if !s.is_empty() {
        export.push(s[..s.len() - 1].to_vec());
    }
    export
}

fn font_mode(v: i64) -> Result<i64, E> {
    if v == 0 || v == 2 {
        Ok(v)
    } else {
        Err(VALUE)
    }
}

fn font_encoding(v: i64) -> Result<i64, E> {
    if (0..=2).contains(&v) {
        Ok(v)
    } else {
        Err(VALUE)
    }
}

fn font_embedding(v: i64) -> Result<i64, E> {
    font_encoding(v)
}

pub struct ShapeFile {
    pub shapes: OrderedMap<i64, Symbol>,
    pub name: Vec<u8>,
    pub above: i64,
    pub below: i64,
    pub mode: i64,
    pub encoding: i64,
    pub embed: i64,
}

impl ShapeFile {
    pub fn new(name: Vec<u8>, above: i64, below: i64, mode: i64, encoding: i64, embed: i64) -> Self {
        ShapeFile { shapes: OrderedMap::default(), name, above, below, mode, encoding, embed }
    }

    pub fn cap_height(&self) -> f64 {
        self.above as f64
    }

    pub fn is_font(&self) -> bool {
        self.encoding != ENCODING_SHAPE_FILE
    }

    pub fn find(&self, name: &[u8]) -> Option<&Symbol> {
        self.shapes.values().find(|s| s.name == name)
    }

    /// `None` is the oracle's implicit `None` return for len(records) != 2.
    pub fn from_ascii_records(records: &[Vec<u8>]) -> Result<Option<ShapeFile>, E> {
        if records.len() != 2 {
            return Ok(None);
        }
        let (mut encoding, mut above, mut below, mut mode, mut embed): (i64, &[u8], &[u8], &[u8], i64) =
            (0, b"0", b"0", b"0", 0);
        let mut end: &[u8] = b"0";
        let parts = split_bytes(&records[0], b',', Some(2));
        if parts.len() != 3 {
            return Err(INVALID_FONT_DEFINITION);
        }
        let (spec, name) = (parts[0], parts[2]);
        let params = split_bytes(&records[1], b',', None);
        let mut embed_raw: Option<&[u8]> = None;
        let mut encoding_raw: Option<&[u8]> = None;
        if spec == b"*UNIFONT" {
            if params.len() != 6 {
                return Err(INVALID_FONT_PARAMETERS);
            }
            above = params[0];
            below = params[1];
            mode = params[2];
            encoding_raw = Some(params[3]);
            embed_raw = Some(params[4]);
            end = params[5];
        } else if spec == b"*0" {
            if params.len() < 3 {
                return Err(INVALID_FONT_PARAMETERS);
            }
            above = params[0];
            below = params[1];
            mode = params[2];
            if params.len() == 3 {
                return Err(INDEX);
            }
            end = params[params.len() - 1];
        } else {
            encoding = ENCODING_SHAPE_FILE;
        }
        if py_int(end, 10)? != 0 {
            return Err(ASSERTION);
        }
        let above = py_int(above, 10)?;
        let below = py_int(below, 10)?;
        let mode = font_mode(py_int(mode, 10)?)?;
        let encoding = match encoding_raw {
            Some(raw) => font_encoding(py_int(raw, 10)?)?,
            None => font_encoding(encoding)?,
        };
        let embed = match embed_raw {
            Some(raw) => font_embedding(py_int(raw, 10)?)?,
            None => font_embedding(embed)?,
        };
        Ok(Some(ShapeFile::new(strip(name).to_vec(), above, below, mode, encoding, embed)))
    }

    pub fn parse_ascii_records<'a>(&mut self, records: impl Iterator<Item = &'a Vec<Vec<u8>>>) -> Result<(), E> {
        for record in records {
            if record.len() < 2 {
                return Err(INVALID_SHAPE_RECORD);
            }
            let parts: Vec<&[u8]> = split_bytes(&record[0], b',', Some(2)).into_iter().map(strip).collect();
            if parts.len() != 3 {
                return Err(FILE_STRUCTURE_ERROR);
            }
            let (number, byte_count, name) = (parts[0], parts[1], parts[2]);
            if number.len() <= 1 {
                return Err(ASSERTION);
            }
            let int_num = if number[1] == ORD_NULL { py_int(&number[1..], 16)? } else { py_int(&number[1..], 10)? };
            let byte_count = py_int(byte_count, 10)?;
            let data = record[1..].concat();
            let codes = parse_codes(&split_bytes(&data, b',', None).into_iter().map(strip).collect::<Vec<_>>())?;
            let last = *codes.last().ok_or(INDEX)?;
            if last != 0 {
                return Err(FILE_STRUCTURE_ERROR);
            }
            self.shapes.insert(int_num, Symbol { number: int_num, byte_count, name: name.to_vec(), data: codes });
        }
        Ok(())
    }

    pub fn get_codes(&self, number: i64) -> Result<&[i64], E> {
        match self.shapes.get(&number) {
            Some(s) => Ok(&s.data),
            None => Err(UNSUPPORTED_SHAPE_NUMBER),
        }
    }

    pub fn render_shape(&self, number: i64, stacked: bool) -> Result<Path2d, E> {
        self.render_shapes(&[number], stacked)
    }

    pub fn render_shapes(&self, numbers: &[i64], stacked: bool) -> Result<Path2d, E> {
        render_shapes(numbers, &|n| self.get_codes(n), stacked, (0.0, 0.0), false)
    }

    pub fn render_text(&self, text: &str) -> Result<Path2d, E> {
        let numbers: Vec<i64> = text.chars().map(|c| c as i64).collect();
        render_shapes(&numbers, &|n| self.get_codes(n), false, (0.0, 0.0), true)
    }

    pub fn render_text_stacked(&self, text: &str, stacked: bool) -> Result<Path2d, E> {
        let numbers: Vec<i64> = text.chars().map(|c| c as i64).collect();
        render_shapes(&numbers, &|n| self.get_codes(n), stacked, (0.0, 0.0), true)
    }

    pub fn shape_string(&self, number: i64, as_num: i64) -> Result<Vec<Vec<u8>>, E> {
        self.shapes.get(&number).map(|s| s.export_str(as_num)).ok_or(KEY)
    }
}

pub fn readfile(filename: &str) -> Result<ShapeFile, E> {
    let data = std::fs::read(filename).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "FileNotFoundError",
        std::io::ErrorKind::PermissionDenied => "PermissionError",
        _ => "OSError",
    })?;
    let lower = filename.to_lowercase();
    if lower.ends_with(".shp") {
        shp_load(&data)
    } else if lower.ends_with(".shx") {
        shx_load(&data)
    } else {
        Err(UNSUPPORTED_SHAPE_FILE)
    }
}

pub fn parse_codes(codes: &[&[u8]]) -> Result<Vec<i64>, E> {
    let mut out = vec![];
    for code in codes {
        let mut c: &[u8] = code;
        while let Some((&f, rest)) = c.split_first() {
            if f == b'(' || f == b')' {
                c = rest;
            } else {
                break;
            }
        }
        while let Some((&l, rest)) = c.split_last() {
            if l == b'(' || l == b')' {
                c = rest;
            } else {
                break;
            }
        }
        if c.is_empty() {
            continue;
        }
        if c[0] == ORD_NULL {
            out.push(py_int(c, 16)?);
        } else if c[0] == ORD_MINUS {
            let second = *c.get(1).ok_or(INDEX)?;
            out.push(if second == ORD_NULL { py_int(c, 16)? } else { py_int(c, 10)? });
        } else {
            out.push(py_int(c, 10)?);
        }
    }
    Ok(out)
}

pub fn filter_noise(data: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![];
    for line in split_bytes(data, b'\n', None) {
        let line = strip(line);
        if line.is_empty() {
            continue;
        }
        let line = strip(split_bytes(line, b';', None)[0]);
        if !line.is_empty() {
            out.push(line.to_vec());
        }
    }
    out
}

pub fn merge_lines(lines: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut out = vec![];
    let mut current: Vec<u8> = vec![];
    for next in lines {
        if current.is_empty() {
            current = next.clone();
        } else if current.starts_with(b"*") {
            if next.starts_with(b",") {
                current.extend_from_slice(next);
            } else {
                out.push(std::mem::replace(&mut current, next.clone()));
            }
        } else if current.ends_with(b",") || next.starts_with(b",") {
            current.extend_from_slice(next);
        } else {
            out.push(std::mem::replace(&mut current, next.clone()));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

pub fn parse_string_records(lines: &[Vec<u8>]) -> Result<OrderedMap<Vec<u8>, Vec<Vec<u8>>>, E> {
    let mut records: OrderedMap<Vec<u8>, Vec<Vec<u8>>> = OrderedMap::default();
    let mut name: Option<Vec<u8>> = None;
    let mut record: Vec<Vec<u8>> = vec![];
    for line in lines {
        if line.starts_with(b"*BIGFONT") {
            return Err(UNSUPPORTED_SHAPE_FILE);
        }
        if line.starts_with(b"*") {
            if let Some(n) = name.take() {
                records.insert(n, std::mem::take(&mut record));
            }
            name = Some(strip(split_bytes(line, b',', None)[0]).to_vec());
            record = vec![line.clone()];
        } else {
            record.push(line.clone());
        }
    }
    if let Some(n) = name {
        records.insert(n, record);
    }
    Ok(records)
}

pub fn shp_load(data: &[u8]) -> Result<ShapeFile, E> {
    let mut records = parse_string_records(&merge_lines(&filter_noise(data)))?;
    let font_definition = if let Some(r) = records.remove(&b"*UNIFONT".to_vec()) {
        r
    } else if let Some(r) = records.remove(&b"*0".to_vec()) {
        r
    } else {
        vec![b"_,_,_".to_vec(), vec![]]
    };
    let mut shp = ShapeFile::from_ascii_records(&font_definition)?.ok_or(ATTRIBUTE)?;
    shp.parse_ascii_records(records.values())?;
    Ok(shp)
}

pub fn shx_load(data: &[u8]) -> Result<ShapeFile, E> {
    if data.starts_with(b"AutoCAD-86 shapes 1.0") || data.starts_with(b"AutoCAD-86 shapes 1.1") {
        load_shx_shape_file_1_0(data)
    } else if data.starts_with(b"AutoCAD-86 unifont 1.0") {
        load_shx_unifont_file_1_0(data)
    } else if data.starts_with(b"AutoCAD-86 bigfont 1.0") {
        Err(UNSUPPORTED_SHAPE_FILE)
    } else {
        Err(UNSUPPORTED_SHAPE_FILE)
    }
}

fn load_shx_shape_file_1_0(data: &[u8]) -> Result<ShapeFile, E> {
    let (mut above, mut below, mut mode) = (0, 0, 0);
    let mut shapes = parse_shx_shapes(data)?;
    if let Some(def) = shapes.remove(&0) {
        let d = &def.data;
        above = *d.first().ok_or(INDEX)?;
        below = *d.get(1).ok_or(INDEX)?;
        mode = font_mode(*d.get(2).ok_or(INDEX)?)?;
    }
    let mut sf = ShapeFile::new(vec![], above, below, mode, 0, 0);
    sf.shapes = shapes;
    Ok(sf)
}

pub struct DataReader<'a> {
    data: &'a [u8],
    index: usize,
}

impl<'a> DataReader<'a> {
    pub fn new(data: &'a [u8], index: usize) -> Self {
        DataReader { data, index }
    }

    pub fn has_data(&self) -> bool {
        self.index < self.data.len()
    }

    pub fn skip(&mut self, n: usize) {
        self.index += n;
    }

    pub fn u8(&mut self) -> Result<i64, E> {
        let i = self.index;
        self.index += 1;
        self.data.get(i).map(|&b| b as i64).ok_or(INDEX)
    }

    pub fn i8(&mut self) -> Result<i64, E> {
        let v = *self.data.get(self.index).ok_or(INDEX)? as i64;
        self.index += 1;
        Ok(if v > 127 { (v & 127) - 128 } else { v })
    }

    pub fn octant(&mut self) -> Result<i64, E> {
        let v = *self.data.get(self.index).ok_or(INDEX)? as i64;
        self.index += 1;
        Ok(if v & 128 != 0 { -(v & 127) } else { v })
    }

    pub fn read_str(&mut self) -> Result<Vec<u8>, E> {
        let mut out = vec![];
        loop {
            let c = self.u8()?;
            if c == 0 {
                return Ok(out);
            }
            out.push(c as u8);
        }
    }

    /// Python slice semantics: a short file is silently truncated.
    pub fn read_bytes(&mut self, n: i64) -> &'a [u8] {
        let start = self.index.min(self.data.len());
        if n <= 0 {
            self.index = (self.index as i64 + n).max(0) as usize;
            return &[];
        }
        self.index += n as usize;
        let end = self.index.min(self.data.len());
        &self.data[start..end]
    }

    pub fn u16(&mut self) -> Result<i64, E> {
        let i = self.index;
        self.index += 2;
        let lo = *self.data.get(i).ok_or(INDEX)? as i64;
        let hi = *self.data.get(i + 1).ok_or(INDEX)? as i64;
        Ok(lo + (hi << 8))
    }

    pub fn u16_big(&mut self) -> Result<i64, E> {
        let i = self.index;
        self.index += 2;
        let hi = *self.data.get(i).ok_or(INDEX)? as i64;
        let lo = *self.data.get(i + 1).ok_or(INDEX)? as i64;
        Ok((hi << 8) + lo)
    }
}

fn parse_shx_shapes(data: &[u8]) -> Result<OrderedMap<i64, Symbol>, E> {
    let mut shapes = OrderedMap::default();
    let mut reader = DataReader::new(data, SHX_SHAPES_START_INDEX);
    if reader.u8()? != 0x1A {
        return Err(FILE_STRUCTURE_ERROR);
    }
    let first_number = reader.u16()?;
    let last_number = reader.u16()?;
    let shape_count = reader.u16()?;
    let mut table: Vec<(i64, i64)> = vec![];
    for _ in 0..shape_count {
        let n = reader.u16()?;
        let s = reader.u16()?;
        table.push((n, s));
    }
    if table.first().ok_or(INDEX)?.0 != first_number {
        return Err(FILE_STRUCTURE_ERROR);
    }
    if table.last().ok_or(INDEX)?.0 != last_number {
        return Err(FILE_STRUCTURE_ERROR);
    }
    for (number, length) in table {
        let record = reader.read_bytes(length);
        let mut rr = DataReader::new(record, 0);
        let parsed = rr.read_str().and_then(|name| parse_shape_codes(&mut rr, false).map(|c| (name, c)));
        let (name, codes) = parsed.map_err(|_| FILE_STRUCTURE_ERROR)?;
        let byte_count = length - name.len() as i64 - 1;
        shapes.insert(number, Symbol { number, byte_count, name, data: codes });
    }
    if reader.read_bytes(3) != b"EOF" {
        return Err(FILE_STRUCTURE_ERROR);
    }
    Ok(shapes)
}

fn load_shx_unifont_file_1_0(data: &[u8]) -> Result<ShapeFile, E> {
    let mut reader = DataReader::new(data, SHX_UNIFONT_START_INDEX);
    if reader.u8()? != 0x1A {
        return Err(FILE_STRUCTURE_ERROR);
    }
    reader.skip(6);
    let name = reader.read_str()?;
    let above = reader.u8()?;
    let below = reader.u8()?;
    let mode = font_mode(reader.u8()?)?;
    let encoding = font_encoding(reader.u8()?)?;
    let embed = font_embedding(reader.u8()?)?;
    reader.skip(1);
    let mut sf = ShapeFile::new(name, above, below, mode, encoding, embed);
    sf.shapes = parse_shx_unifont_shapes(&mut reader).map_err(|e| if e == INDEX { FILE_STRUCTURE_ERROR } else { e })?;
    Ok(sf)
}

fn parse_shx_unifont_shapes(reader: &mut DataReader) -> Result<OrderedMap<i64, Symbol>, E> {
    let mut shapes = OrderedMap::default();
    while reader.has_data() {
        let number = reader.u16()?;
        let byte_count = reader.u16()?;
        let name = reader.read_str()?;
        let byte_count = byte_count - name.len() as i64 - 1;
        let record = reader.read_bytes(byte_count);
        let codes = parse_shape_codes(&mut DataReader::new(record, 0), true)?;
        shapes.insert(number, Symbol { number, byte_count, name, data: codes });
    }
    Ok(shapes)
}

pub fn parse_shape_codes(reader: &mut DataReader, unifont: bool) -> Result<Vec<i64>, E> {
    let mut codes: Vec<i64> = vec![];
    loop {
        let code = reader.u8()?;
        codes.push(code);
        if code == 0 {
            return Ok(codes);
        } else if SINGLE_CODES.contains(&code) || code > 14 {
            continue;
        } else if code == 3 || code == 4 {
            codes.push(reader.u8()?);
        } else if code == 7 {
            if unifont {
                // The sub shape number of unifont files is big-endian,
                // see #1468: in the compiled txt.shx and isocp.shx the
                // shape 0x80 is stored as the byte sequence 07 20 AC 00,
                // a reference to the existing shape 0x20AC (euro sign).
                codes.push(reader.u16_big()?);
            } else {
                codes.push(reader.u8()?);
            }
        } else if code == 8 {
            codes.push(reader.i8()?);
            codes.push(reader.i8()?);
        } else if code == 9 {
            let (mut x, mut y) = (1, 1);
            while x != 0 || y != 0 {
                x = reader.i8()?;
                y = reader.i8()?;
                codes.push(x);
                codes.push(y);
            }
        } else if code == 10 {
            codes.push(reader.u8()?);
            codes.push(reader.octant()?);
        } else if code == 11 {
            for _ in 0..4 {
                codes.push(reader.u8()?);
            }
            codes.push(reader.octant()?);
        } else if code == 12 {
            for _ in 0..3 {
                codes.push(reader.i8()?);
            }
        } else if code == 13 {
            let (mut x, mut y) = (1, 1);
            while x != 0 || y != 0 {
                x = reader.i8()?;
                y = reader.i8()?;
                codes.push(x);
                codes.push(y);
                if x != 0 || y != 0 {
                    codes.push(reader.i8()?);
                }
            }
        }
    }
}

pub fn decode_octant_specs(specs: i64) -> (i64, i64, bool) {
    let (ccw, specs) = if specs < 0 { (false, -specs) } else { (true, specs) };
    ((specs >> 4) & 0xF, specs & 0xF, ccw)
}

fn at(codes: &[i64], i: usize) -> Result<i64, E> {
    codes.get(i).copied().ok_or(INDEX)
}

/// `math.isclose(a, b)` with the default rel_tol=1e-9, abs_tol=0.
fn math_isclose(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    if a.is_infinite() || b.is_infinite() {
        return false;
    }
    let diff = (b - a).abs();
    diff <= 1e-9 * b.abs() || diff <= 1e-9 * a.abs()
}

pub(crate) fn geo(e: dxf_math::constructions::GeoError) -> E {
    e.name()
}

/// `path.add_ellipse(p, arc, reset=False)` with a single segment.
fn add_ellipse(p: &mut Path, arc: &EllipseGeom) -> Result<(), E> {
    dxf_path::tools::add_ellipse(p, arc, 1, false)
}

/// CPython >= 3.12 `sum()` of floats (Neumaier compensated, int 0 start).
pub fn py_sum(values: &[f64]) -> f64 {
    let (mut f, mut c) = (0.0f64, 0.0f64);
    for &x in values {
        let t = f + x;
        if f.abs() >= x.abs() {
            c += (f - t) + x;
        } else {
            c += (x - t) + f;
        }
        f = t;
    }
    if c != 0.0 && c.is_finite() {
        f += c;
    }
    f
}

/// `GlyphCache.get_empty_box` tail: closed box at `start`, pen parked at `end`.
pub(crate) fn empty_box_path(start: P2, end: P2, width: f64, height: f64) -> Result<Path2d, E> {
    let v = |x: f64, y: f64| Vec3::from_xyz(x, y, 0.0);
    let mut p = Path::new(v(start.0, start.1))?;
    p.line_to(v(start.0 + width, start.1 + 0.0))?;
    p.line_to(v(start.0 + width, start.1 + height))?;
    p.line_to(v(start.0 + 0.0, start.1 + height))?;
    p.close()?;
    p.move_to(v(end.0, end.1))?;
    to_glyph_path(&p).map_err(|e| e.name())
}

pub type GetCodes<'a> = &'a dyn Fn(i64) -> Result<&'a [i64], E>;

pub struct ShapeRenderer<'a> {
    pub p: Path,
    vector_length: f64,
    pen_down: bool,
    stacked: bool,
    stack: Vec<P2>,
    get_codes: GetCodes<'a>,
    baseline_y: f64,
    depth: usize,
}

impl<'a> ShapeRenderer<'a> {
    pub fn new(p: Path, get_codes: GetCodes<'a>, stacked: bool) -> Self {
        let baseline_y = p.start().y;
        ShapeRenderer { p, vector_length: 1.0, pen_down: true, stacked, stack: vec![], get_codes, baseline_y, depth: 0 }
    }

    fn current_location(&self) -> P2 {
        let e = self.p.end();
        (e.x, e.y)
    }

    pub fn render(&mut self, shape_number: i64, reset_to_baseline: bool) -> Result<(), E> {
        if self.depth >= RECURSION_LIMIT {
            return Err(RECURSION);
        }
        self.depth += 1;
        let r = self.render_inner(shape_number, reset_to_baseline);
        self.depth -= 1;
        r
    }

    fn render_inner(&mut self, shape_number: i64, reset_to_baseline: bool) -> Result<(), E> {
        self.pen_down = true;
        let codes = (self.get_codes)(shape_number)?;
        let mut index = 0usize;
        let mut skip_next = false;
        while index < codes.len() {
            let code = codes[index];
            index += 1;
            if code > 15 && !skip_next {
                self.draw_vector(code)?;
            } else if code == 0 {
                break;
            } else if code == 1 && !skip_next {
                self.pen_down = true;
            } else if code == 2 && !skip_next {
                self.pen_down = false;
            } else if code == 3 || code == 4 {
                let factor = at(codes, index)?;
                index += 1;
                if !skip_next {
                    if code == 3 {
                        if factor == 0 {
                            return Err(ZERO_DIVISION);
                        }
                        self.vector_length /= factor as f64;
                    } else {
                        self.vector_length *= factor as f64;
                    }
                    continue;
                }
            } else if code == 5 && !skip_next {
                let loc = self.current_location();
                self.stack.push(loc);
            } else if code == 6 && !skip_next {
                let loc = self.stack.pop().ok_or(STACK_UNDERFLOW)?;
                self.p.move_to(Vec3::from_xyz(loc.0, loc.1, 0.0))?;
            } else if code == 7 {
                let sub = at(codes, index)?;
                index += 1;
                if !skip_next {
                    self.render(sub, false)?;
                }
            } else if code == 8 {
                let x = at(codes, index)?;
                let y = at(codes, index + 1)?;
                index += 2;
                if !skip_next {
                    self.draw_displacement(x as f64, y as f64)?;
                }
            } else if code == 9 {
                loop {
                    let x = at(codes, index)?;
                    let y = at(codes, index + 1)?;
                    index += 2;
                    if x == 0 && y == 0 {
                        break;
                    }
                    if !skip_next {
                        self.draw_displacement(x as f64, y as f64)?;
                    }
                }
            } else if code == 10 {
                let radius = at(codes, index)?;
                let (start_octant, mut octant_span, ccw) = decode_octant_specs(at(codes, index + 1)?);
                if octant_span == 0 {
                    octant_span = 8;
                }
                index += 2;
                if !skip_next {
                    self.draw_arc_span(
                        radius as f64 * self.vector_length,
                        ((start_octant * 45) as f64).to_radians(),
                        ((octant_span * 45) as f64).to_radians(),
                        ccw,
                    )?;
                }
            } else if code == 11 {
                let start_offset = at(codes, index)?;
                let mut end_offset = at(codes, index + 1)?;
                let radius = (at(codes, index + 2)? << 8) + at(codes, index + 3)?;
                let (start_octant, octant_span, ccw) = decode_octant_specs(at(codes, index + 4)?);
                index += 5;
                if end_offset == 0 {
                    end_offset = 256;
                }
                let binary_deg = 45.0 / 256.0;
                let start_offset_angle = start_offset as f64 * binary_deg;
                let end_offset_angle = end_offset as f64 * binary_deg;
                let (start_angle, end_angle) = if ccw {
                    let end_octant = start_octant + octant_span - 1;
                    (start_octant as f64 * 45.0 + start_offset_angle, end_octant as f64 * 45.0 + end_offset_angle)
                } else {
                    let end_octant = start_octant - octant_span + 1;
                    (start_octant as f64 * 45.0 - start_offset_angle, end_octant as f64 * 45.0 - end_offset_angle)
                };
                if !skip_next {
                    self.draw_arc_start_to_end(
                        radius as f64 * self.vector_length,
                        start_angle.to_radians(),
                        end_angle.to_radians(),
                        ccw,
                    )?;
                }
            } else if code == 12 {
                let x = at(codes, index)?;
                let y = at(codes, index + 1)?;
                let bulge = at(codes, index + 2)?;
                index += 3;
                if !skip_next {
                    self.draw_bulge(x as f64, y as f64, bulge)?;
                }
            } else if code == 13 {
                loop {
                    let x = at(codes, index)?;
                    let y = at(codes, index + 1)?;
                    if x == 0 && y == 0 {
                        index += 2;
                        break;
                    }
                    let bulge = at(codes, index + 2)?;
                    index += 3;
                    if !skip_next {
                        self.draw_bulge(x as f64, y as f64, bulge)?;
                    }
                }
            } else if code == 14 && !self.stacked {
                skip_next = true;
                continue;
            }
            skip_next = false;
        }
        if reset_to_baseline {
            let end = self.p.end();
            if !math_isclose(end.y, self.baseline_y) {
                self.p.move_to(Vec3::from_xyz(end.x, self.baseline_y, 0.0))?;
            }
        }
        Ok(())
    }

    fn draw_vector(&mut self, code: i64) -> Result<(), E> {
        let angle = (code & 0xF) as usize;
        let length = ((code >> 4) & 0xF) as f64;
        self.draw_displacement(VEC_X[angle] * length, VEC_Y[angle] * length)
    }

    fn draw_displacement(&mut self, x: f64, y: f64) -> Result<(), E> {
        let scale = self.vector_length;
        let cur = self.current_location();
        let target = Vec3::from_xyz(cur.0 + x * scale, cur.1 + y * scale, 0.0);
        if self.pen_down {
            self.p.line_to(target)?;
        } else {
            self.p.move_to(target)?;
        }
        Ok(())
    }

    fn draw_arc_span(&mut self, radius: f64, start: f64, span: f64, ccw: bool) -> Result<(), E> {
        let end = start + if ccw { span } else { -span };
        self.draw_arc_start_to_end(radius, start, end, ccw)
    }

    fn arc(&self, center: Vec3, radius: f64, start: f64, end: f64, ccw: bool) -> Result<EllipseGeom, E> {
        EllipseGeom::new(center, Vec3::from_xyz(radius, 0.0, 0.0), Vec3::from_xyz(0.0, 0.0, 1.0), 1.0, start, end, ccw)
            .map_err(geo)
    }

    fn draw_arc_start_to_end(&mut self, radius: f64, start: f64, end: f64, ccw: bool) -> Result<(), E> {
        if !(radius > 0.0) {
            return Err(ASSERTION);
        }
        let mut arc = self.arc(Vec3::new(), radius, start, end, ccw)?;
        let anchor = if ccw { arc.start_point() } else { arc.end_point() }.map_err(geo)?;
        let cur = self.current_location();
        arc.center = arc.center.add(Vec3::from_xyz(cur.0 - anchor.x, cur.1 - anchor.y, 0.0));
        self.finish_arc(&arc, ccw)
    }

    fn finish_arc(&mut self, arc: &EllipseGeom, ccw: bool) -> Result<(), E> {
        if self.pen_down {
            return add_ellipse(&mut self.p, arc);
        }
        let target = if ccw { arc.end_point() } else { arc.start_point() }.map_err(geo)?;
        self.p.move_to(target)?;
        Ok(())
    }

    fn draw_bulge(&mut self, x: f64, y: f64, bulge: i64) -> Result<(), E> {
        if !(self.pen_down && bulge != 0) {
            self.draw_displacement(x, y)?;
            return Ok(());
        }
        let start = self.current_location();
        let scale = self.vector_length;
        let ccw = bulge > 0;
        let end = (start.0 + x * scale, start.1 + y * scale);
        let b = bulge.abs() as f64 / 127.0;
        let (center, start_angle, end_angle, radius) =
            if ccw { bulge_to_arc(start, end, b) } else { bulge_to_arc(end, start, b) }.map_err(|_| ZERO_DIVISION)?;
        let arc = self.arc(Vec3::from_xyz(center.0, center.1, 0.0), radius, start_angle, end_angle, true)?;
        self.finish_arc(&arc, true)
    }
}

pub fn to_glyph_path(p: &Path) -> Result<Path2d, dxf_shapes::npshapes::ShapeError> {
    let cv: Vec<P2> = p.control_vertices().iter().map(|v| (v.x, v.y)).collect();
    let s = p.start();
    let codes: Vec<i8> = p.command_codes().iter().map(|&c| c as i8).collect();
    Path2d::from_path_parts(&cv, (s.x, s.y), &codes)
}

pub fn render_shapes(
    numbers: &[i64],
    get_codes: GetCodes,
    stacked: bool,
    start: P2,
    reset_to_baseline: bool,
) -> Result<Path2d, E> {
    let mut ctx = ShapeRenderer::new(Path::new(Vec3::from_xyz(start.0, start.1, 0.0))?, get_codes, stacked);
    for &n in numbers {
        match ctx.render(n, reset_to_baseline) {
            Ok(()) | Err(UNSUPPORTED_SHAPE_NUMBER) => {}
            Err(e) => return Err(e),
        }
    }
    to_glyph_path(&ctx.p).map_err(|e| e.name())
}

pub(crate) fn bbox2(v: &[P2]) -> (P2, P2) {
    let Some(&first) = v.first() else {
        return ((f64::INFINITY, f64::INFINITY), (f64::INFINITY, f64::INFINITY));
    };
    let (mut lo, mut hi) = (first, first);
    for &(x, y) in &v[1..] {
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
    }
    (lo, hi)
}

#[derive(Debug, Clone, Copy)]
pub struct FontMeasurements {
    pub baseline: f64,
    pub cap_height: f64,
    pub x_height: f64,
    pub descender_height: f64,
}

pub struct GlyphCache {
    pub font: ShapeFile,
    glyph_cache: HashMap<i64, Path2d>,
    advance_width_cache: HashMap<i64, f64>,
    pub space_width: f64,
    pub empty_box: Option<Path2d>,
    pub font_measurements: Option<FontMeasurements>,
}

impl GlyphCache {
    pub fn new(font: ShapeFile) -> Result<GlyphCache, E> {
        let mut c = GlyphCache {
            font,
            glyph_cache: HashMap::new(),
            advance_width_cache: HashMap::new(),
            space_width: 0.0,
            empty_box: None,
            font_measurements: None,
        };
        c.space_width = c.detect_space_width(c.font.cap_height())?;
        c.empty_box = Some(c.get_empty_box(65)?);
        c.font_measurements = Some(c.get_font_measurements()?);
        Ok(c)
    }

    fn measurements(&self) -> FontMeasurements {
        self.font_measurements.expect("initialised")
    }

    pub fn get_scaling_factor(&self, cap_height: f64) -> f64 {
        let h = self.measurements().cap_height;
        if h == 0.0 {
            return 1.0;
        }
        cap_height / h
    }

    fn detect_space_width(&mut self, default_width: f64) -> Result<f64, E> {
        for n in [32, 65] {
            if self.font.shapes.contains_key(&n) {
                return Ok(self.get_shape(n)?.end().map_err(|e| e.name())?.0);
            }
        }
        Ok(default_width)
    }

    fn get_empty_box(&mut self, ch: i64) -> Result<Path2d, E> {
        let mut height = self.font.cap_height();
        let mut width = self.space_width;
        let mut start = (0.0, 0.0);
        let mut end = (width, 0.0);
        if self.font.shapes.contains_key(&ch) {
            let glyph = self.get_shape(ch)?;
            let (lo, hi) = bbox2(&glyph.v);
            height = hi.1 - lo.1;
            width = hi.0 - lo.0;
            start = glyph.start().map_err(|e| e.name())?;
            end = glyph.end().map_err(|e| e.name())?;
        }
        empty_box_path(start, end, width, height)
    }

    fn render_shape(&self, n: i64) -> Result<Path2d, E> {
        let font = &self.font;
        let get = |k: i64| font.get_codes(k);
        let mut ctx = ShapeRenderer::new(Path::default(), &get, false);
        match ctx.render(n, false) {
            Ok(()) | Err(STACK_UNDERFLOW) => {}
            Err(e) => return Err(e),
        }
        to_glyph_path(&ctx.p).map_err(|e| e.name())
    }

    pub fn get_shape(&mut self, n: i64) -> Result<Path2d, E> {
        if let Some(g) = self.glyph_cache.get(&n) {
            return Ok(g.clone());
        }
        let glyph = match self.render_shape(n) {
            Ok(g) => g,
            Err(UNSUPPORTED_SHAPE_NUMBER) => {
                if n < 32 {
                    Path2d::empty()
                } else {
                    self.empty_box.clone().ok_or(ATTRIBUTE)?
                }
            }
            Err(e) => return Err(e),
        };
        self.glyph_cache.insert(n, glyph.clone());
        let width = glyph.end().map(|p| p.0).unwrap_or(self.space_width);
        self.advance_width_cache.insert(n, width);
        Ok(glyph)
    }

    pub fn get_advance_width(&mut self, n: i64) -> Result<f64, E> {
        if n == 32 {
            return Ok(self.space_width);
        }
        if let Some(&w) = self.advance_width_cache.get(&n) {
            return Ok(w);
        }
        Ok(self.get_shape(n)?.end().map_err(|e| e.name())?.0)
    }

    fn get_font_measurements(&mut self) -> Result<FontMeasurements, E> {
        let drop_last = |p: &Path2d| p.v[..p.v.len().saturating_sub(1)].to_vec();
        let x = self.get_shape('x' as i64)?;
        let (lo, hi) = bbox2(&drop_last(&x));
        let baseline = lo.1;
        let x_height = hi.1 - baseline;
        let mut cap_height = self.font.above as f64;
        if self.font.above == 0 {
            let a = self.get_shape('A' as i64)?;
            cap_height = bbox2(&drop_last(&a)).1 .1 - baseline;
        }
        let mut descender_height = self.font.below as f64;
        if self.font.below == 0 {
            let p = self.get_shape('p' as i64)?;
            descender_height = baseline - bbox2(&drop_last(&p)).0 .1;
        }
        Ok(FontMeasurements { baseline, cap_height, x_height, descender_height })
    }

    pub fn get_text_length(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<f64, E> {
        let scaling = self.get_scaling_factor(cap_height) * width_factor;
        let mut advances = vec![];
        for c in text.chars() {
            advances.push(self.get_advance_width(c as i64)?);
        }
        Ok(py_sum(&advances) * scaling)
    }

    pub fn get_text_glyph_paths(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<Vec<Path2d>, E> {
        let sy = self.get_scaling_factor(cap_height);
        let sx = sy * width_factor;
        let mut m = Matrix44::scale(sx, Some(sy), Some(1.0)).as_array();
        let mut current_location = 0.0;
        let mut out = vec![];
        for c in text.chars() {
            let n = c as i64;
            if n > 32 {
                let mut glyph = self.get_shape(n)?;
                m[12] = current_location;
                glyph.transform_inplace(&m).map_err(|e| e.name())?;
                out.push(glyph);
            }
            current_location += self.get_advance_width(n)? * sx;
        }
        Ok(out)
    }

    pub fn get_text_path(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<Path2d, E> {
        let paths = self.get_text_glyph_paths(text, cap_height, width_factor)?;
        if paths.is_empty() {
            return Ok(Path2d::empty());
        }
        Path2d::concatenate(&paths).map_err(|e| e.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unifont_subshape_uses_big_endian_u16() {
        // Upstream #1468: unifont subshape number is big-endian.
        // 07 41 01 00 => code 7, subshape 0x4101, terminator 0.
        let data = [0x07u8, 0x41, 0x01, 0x00];
        let mut r = DataReader::new(&data, 0);
        let codes = parse_shape_codes(&mut r, true).unwrap();
        assert_eq!(codes, vec![7, 0x4101, 0]);
    }

    #[test]
    fn shape_subshape_uses_u8() {
        let data = [0x07u8, 0x41, 0x00];
        let mut r = DataReader::new(&data, 0);
        let codes = parse_shape_codes(&mut r, false).unwrap();
        assert_eq!(codes, vec![7, 0x41, 0]);
    }

    #[test]
    fn parse_shape_codes_invalid_empty_is_index_error() {
        let data: [u8; 0] = [];
        let mut r = DataReader::new(&data, 0);
        let err = parse_shape_codes(&mut r, false).unwrap_err();
        assert_eq!(err, INDEX);
    }
}
