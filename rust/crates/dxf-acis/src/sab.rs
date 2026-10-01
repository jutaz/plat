//! ACIS SAB decoder / encoder / builder (mirrors `ezdxf/acis/sab.py`).
//!
//! The decoder keeps a signed `index` and Python slice / negative-index
//! semantics on purpose: a negative LITERAL_STR length moves it backwards.

use crate::consts::*;
use crate::pyfmt;
use crate::sat::{Header, Ref, Res};

pub const T_INT: i64 = 0x04;
pub const T_DOUBLE: i64 = 0x06;
pub const T_STR: i64 = 0x07;
pub const T_BOOL_TRUE: i64 = 0x0A;
pub const T_BOOL_FALSE: i64 = 0x0B;
pub const T_POINTER: i64 = 0x0C;
pub const T_ENTITY_TYPE: i64 = 0x0D;
pub const T_ENTITY_TYPE_EX: i64 = 0x0E;
pub const T_SUBTYPE_START: i64 = 0x0F;
pub const T_SUBTYPE_END: i64 = 0x10;
pub const T_RECORD_END: i64 = 0x11;
pub const T_LITERAL_STR: i64 = 0x12;
pub const T_LOCATION_VEC: i64 = 0x13;
pub const T_DIRECTION_VEC: i64 = 0x14;
pub const T_ENUM: i64 = 0x15;
pub const T_UNKNOWN_0X17: i64 = 0x17;

const SIGNATURES: [&[u8]; 2] = [b"ACIS BinaryFile", b"ASM BinaryFile4"];
const END_OF_ACIS_DATA_SAB: &[u8] = b"\x0e\x03End\x0e\x02of\x0e\x04ACIS\x0d\x04data";
const END_OF_ASM_DATA_SAB: &[u8] = b"\x0e\x03End\x0e\x02of\x0e\x03ASM\x0d\x04data";
const RES_TOL: f64 = 9.9999999999999995e-7;
const NOR_TOL: f64 = 1e-10;

#[derive(Clone, Debug, PartialEq)]
pub enum V {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    /// `ezdxf.math.Vec3`
    Vec3([f64; 3]),
    /// plain tuple of floats (decoder output)
    Tuple([f64; 3]),
    List(Vec<f64>),
    Ptr(Ref),
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tag: i64,
    pub value: V,
}

pub type Record = Vec<Token>;

fn tok(tag: i64, value: V) -> Token {
    Token { tag, value }
}

pub struct Decoder<'a> {
    data: &'a [u8],
    pub index: i64,
}

fn is_end_marker(s: &str) -> bool {
    s == END_OF_ACIS_DATA_SAT || s == BEGIN_OF_ACIS_HISTORY_DATA || s == END_OF_ASM_DATA_SAT
}

impl<'a> Decoder<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Decoder { data, index: 0 }
    }

    pub fn has_data(&self) -> bool {
        self.index < self.data.len() as i64
    }

    fn forward(&mut self, count: i64) -> i64 {
        let pos = self.index;
        self.index += count;
        pos
    }

    pub fn read_byte(&mut self) -> Res<u8> {
        let pos = self.forward(1);
        let n = self.data.len() as i64;
        let i = if pos < 0 { pos + n } else { pos };
        if i < 0 || i >= n {
            return Err("IndexError");
        }
        Ok(self.data[i as usize])
    }

    pub fn read_bytes(&mut self, count: i64) -> Vec<u8> {
        let pos = self.forward(count);
        let n = self.data.len() as i64;
        let norm = |i: i64| -> i64 {
            if i < 0 {
                (i + n).max(0)
            } else {
                i.min(n)
            }
        };
        let (a, b) = (norm(pos), norm(pos + count));
        if b <= a {
            return vec![];
        }
        self.data[a as usize..b as usize].to_vec()
    }

    fn unpack(&self, pos: i64, size: i64) -> Res<&[u8]> {
        let n = self.data.len() as i64;
        let mut off = pos;
        if off < 0 {
            off += n;
            if off < 0 {
                return Err("error");
            }
        }
        if n - off < size {
            return Err("error");
        }
        Ok(&self.data[off as usize..(off + size) as usize])
    }

    pub fn read_int(&mut self) -> Res<i32> {
        let pos = self.forward(4);
        let b = self.unpack(pos, 4)?;
        Ok(i32::from_le_bytes(b.try_into().unwrap()))
    }

    pub fn read_float(&mut self) -> Res<f64> {
        let pos = self.forward(8);
        let b = self.unpack(pos, 8)?;
        Ok(f64::from_le_bytes(b.try_into().unwrap()))
    }

    pub fn read_floats(&mut self, count: i64) -> Res<Vec<f64>> {
        let pos = self.forward(8 * count);
        let b = self.unpack(pos, 8 * count)?;
        Ok(b.chunks(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect())
    }

    pub fn read_str(&mut self, length: i64) -> Res<String> {
        let b = self.read_bytes(length);
        String::from_utf8(b).map_err(|_| "UnicodeDecodeError")
    }

    pub fn read_str_tag(&mut self) -> Res<String> {
        let tag = self.read_byte()?;
        if tag as i64 != T_STR {
            return Err("ParsingError");
        }
        let n = self.read_byte()?;
        self.read_str(n as i64)
    }

    pub fn read_double_tag(&mut self) -> Res<f64> {
        let tag = self.read_byte()?;
        if tag as i64 != T_DOUBLE {
            return Err("ParsingError");
        }
        self.read_float()
    }

    pub fn read_header(&mut self, builder_id: &str) -> Res<Header> {
        let mut h = Header::new(builder_id);
        match SIGNATURES.iter().find(|s| self.data.starts_with(s)) {
            Some(s) => self.index = s.len() as i64,
            None => return Err("ParsingError"),
        }
        h.version = self.read_int()? as i64;
        h.n_records = self.read_int()? as i64;
        h.n_entities = self.read_int()? as i64;
        h.flags = self.read_int()? as i64;
        h.product_id = self.read_str_tag()?;
        h.acis_version = self.read_str_tag()?;
        let date = self.read_str_tag()?;
        h.creation_date = Some(pyfmt::strptime(&date).ok_or("ValueError")?);
        h.units_in_mm = self.read_double_tag()?;
        self.read_double_tag()?;
        self.read_double_tag()?;
        Ok(h)
    }

    pub fn read_record(&mut self) -> Res<Record> {
        let mut values: Record = vec![];
        let mut entity_type: Vec<String> = vec![];
        let mut subtype_level: i64 = 0;
        loop {
            if !self.has_data() {
                if let Some(first) = values.first() {
                    if let V::Str(s) = &first.value {
                        if is_end_marker(s) {
                            return Ok(values);
                        }
                    }
                }
                return Err("ParsingError");
            }
            let tag = self.read_byte()? as i64;
            match tag {
                T_INT => values.push(tok(tag, V::Int(self.read_int()? as i64))),
                T_DOUBLE => values.push(tok(tag, V::Float(self.read_float()?))),
                T_STR => {
                    let n = self.read_byte()?;
                    values.push(tok(tag, V::Str(self.read_str(n as i64)?)));
                }
                T_POINTER => values.push(tok(tag, V::Int(self.read_int()? as i64))),
                T_BOOL_TRUE => values.push(tok(tag, V::Bool(true))),
                T_BOOL_FALSE => values.push(tok(tag, V::Bool(false))),
                T_LITERAL_STR => {
                    let n = self.read_int()?;
                    values.push(tok(tag, V::Str(self.read_str(n as i64)?)));
                }
                T_ENTITY_TYPE_EX => {
                    let n = self.read_byte()?;
                    entity_type.push(self.read_str(n as i64)?);
                }
                T_ENTITY_TYPE => {
                    let n = self.read_byte()?;
                    entity_type.push(self.read_str(n as i64)?);
                    values.push(tok(tag, V::Str(entity_type.join("-"))));
                    entity_type.clear();
                }
                T_LOCATION_VEC | T_DIRECTION_VEC => {
                    let f = self.read_floats(3)?;
                    values.push(tok(tag, V::Tuple([f[0], f[1], f[2]])));
                }
                T_ENUM => values.push(tok(tag, V::Int(self.read_int()? as i64))),
                T_UNKNOWN_0X17 => values.push(tok(tag, V::Float(self.read_float()?))),
                T_SUBTYPE_START => {
                    subtype_level += 1;
                    values.push(tok(tag, V::Int(subtype_level)));
                }
                T_SUBTYPE_END => {
                    values.push(tok(tag, V::Int(subtype_level)));
                    subtype_level -= 1;
                }
                T_RECORD_END => return Ok(values),
                _ => {
                    // the message formats values[0].value: IndexError when empty
                    if values.is_empty() {
                        return Err("IndexError");
                    }
                    return Err("ParsingError");
                }
            }
        }
    }

    /// Next record for the `read_records` generator: `None` ends iteration.
    pub fn next_record(&mut self) -> Res<Option<Record>> {
        if !self.has_data() {
            return Ok(None);
        }
        match self.read_record() {
            Ok(r) => Ok(Some(r)),
            Err("IndexError") => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn read_records(&mut self) -> Res<Vec<Record>> {
        let mut out = vec![];
        while let Some(r) = self.next_record()? {
            out.push(r);
        }
        Ok(out)
    }
}

#[derive(Clone, Debug)]
pub struct SEnt {
    pub name: String,
    pub attr_ptr: i64,
    pub id: i64,
    pub data: Record,
    /// `None` == Python `None` (not yet resolved)
    pub attributes: Option<Ref>,
}

impl SEnt {
    pub fn new(name: &str, attr_ptr: i64, id: i64, data: Record) -> SEnt {
        SEnt { name: name.into(), attr_ptr, id, data, attributes: None }
    }
}

/// One `build_entities` step; the bool is true for an end marker.
pub fn build_entity(record: &Record, version: i64) -> Res<(SEnt, bool)> {
    let first = record.first().ok_or("IndexError")?;
    if first.tag != T_ENTITY_TYPE {
        return Err("AssertionError");
    }
    let name = match &first.value {
        V::Str(s) => s.clone(),
        _ => return Err("AssertionError"),
    };
    if is_end_marker(&name) {
        return Ok((SEnt::new(&name, -1, -1, vec![]), true));
    }
    let second = record.get(1).ok_or("IndexError")?;
    if second.tag != T_POINTER {
        return Err("AssertionError");
    }
    let attr = match second.value {
        V::Int(i) => i,
        _ => return Err("AssertionError"),
    };
    let (id, data) = if version >= 700 {
        let t = record.get(2).ok_or("IndexError")?;
        if t.tag != T_INT {
            return Err("AssertionError");
        }
        let id = match t.value {
            V::Int(i) => i,
            _ => return Err("AssertionError"),
        };
        (id, record[3..].to_vec())
    } else {
        (-1, record[2..].to_vec())
    };
    Ok((SEnt::new(&name, attr, id, data), false))
}

pub fn build_entities(records: &[Record], version: i64) -> Res<Vec<SEnt>> {
    let mut out = vec![];
    for r in records {
        let (e, end) = build_entity(r, version)?;
        out.push(e);
        if end {
            break;
        }
    }
    Ok(out)
}

fn ptr(num: i64, n: usize) -> Res<Ref> {
    if num == -1 {
        return Ok(Ref::Null);
    }
    let idx = if num < 0 { n as i64 + num } else { num };
    if idx < 0 || idx >= n as i64 {
        return Err("IndexError");
    }
    Ok(Ref::Id(idx as usize))
}

pub fn resolve_pointers(arena: &mut [SEnt]) -> Res<()> {
    let n = arena.len();
    for e in arena.iter_mut() {
        e.attributes = Some(ptr(e.attr_ptr, n)?);
        e.attr_ptr = -1;
        for t in e.data.iter_mut() {
            if t.tag == T_POINTER {
                if let V::Int(i) = t.value {
                    t.value = V::Ptr(ptr(i, n)?);
                }
            }
        }
    }
    Ok(())
}

pub struct SabBuilder {
    pub header: Header,
    pub arena: Vec<SEnt>,
    pub bodies: Vec<usize>,
    pub entities: Vec<usize>,
}

impl SabBuilder {
    pub fn set_entities(&mut self, entities: Vec<usize>) {
        self.bodies = entities.iter().copied().filter(|i| self.arena[*i].name == "body").collect();
        self.entities = entities;
    }

    fn reorder_records(&mut self) {
        if self.entities.is_empty() {
            return;
        }
        let mut header: Vec<usize> = vec![];
        let mut rest: Vec<usize> = vec![];
        for &e in &self.entities {
            match self.arena[e].name.as_str() {
                "body" => header.push(e),
                "asmheader" => header.insert(0, e),
                _ => rest.push(e),
            }
        }
        header.extend(rest);
        self.entities = header;
    }

    pub fn dump_sab(&mut self) -> Res<Vec<u8>> {
        self.reorder_records();
        self.header.n_entities = self.bodies.len() as i64 + self.header.has_asm_header() as i64;
        self.header.n_records = 0;
        self.header.flags = 12;
        let mut out = dumpb(&self.header)?;
        let mut enc = Encoder::default();
        for &i in &self.entities {
            let record = build_sab_record(&self.arena, &self.entities, i)?;
            enc.write_record(&record)?;
        }
        out.extend(enc.buffer);
        out.extend_from_slice(if self.header.asm_end_marker {
            END_OF_ASM_DATA_SAB
        } else {
            END_OF_ACIS_DATA_SAB
        });
        Ok(out)
    }
}

pub fn parse_sab(data: &[u8], builder_id: &str) -> Res<SabBuilder> {
    let mut d = Decoder::new(data);
    let header = d.read_header(builder_id)?;
    let mut arena = vec![];
    while let Some(r) = d.next_record()? {
        let (e, end) = build_entity(&r, header.version)?;
        arena.push(e);
        if end {
            break;
        }
    }
    resolve_pointers(&mut arena)?;
    let n = arena.len();
    let mut b = SabBuilder { header, arena, bodies: vec![], entities: vec![] };
    b.set_entities((0..n).collect());
    Ok(b)
}

fn pack_i32(v: i64) -> Res<[u8; 4]> {
    i32::try_from(v).map(|x| x.to_le_bytes()).map_err(|_| "error")
}

fn encode_str(s: &str) -> Res<Vec<u8>> {
    let b = s.as_bytes();
    if b.len() > 255 {
        return Err("error");
    }
    let mut out = vec![T_STR as u8, b.len() as u8];
    out.extend_from_slice(b);
    Ok(out)
}

fn encode_double(v: f64) -> Vec<u8> {
    let mut out = vec![T_DOUBLE as u8];
    out.extend_from_slice(&v.to_le_bytes());
    out
}

/// `AcisHeader.dumpb()`
pub fn dumpb(h: &Header) -> Res<Vec<u8>> {
    let mut out: Vec<u8> = vec![];
    out.extend_from_slice(if h.version > 21800 { SIGNATURES[1] } else { SIGNATURES[0] });
    for v in [h.version, h.n_records, h.n_entities, h.flags] {
        out.extend_from_slice(&pack_i32(v)?);
    }
    out.extend(encode_str(&h.product_id)?);
    out.extend(encode_str(&h.acis_version)?);
    let date = pyfmt::ctime(&h.creation_date.ok_or("ValueError")?);
    out.extend(encode_str(&date)?);
    out.extend(encode_double(h.units_in_mm));
    out.extend(encode_double(RES_TOL));
    out.extend(encode_double(NOR_TOL));
    Ok(out)
}

pub fn encode_entity_type(name: &str) -> Res<Vec<Token>> {
    if name == NULL_PTR_NAME {
        return Err("InvalidLinkStructure");
    }
    let parts: Vec<&str> = name.split('-').collect();
    let mut tokens: Vec<Token> =
        parts[..parts.len() - 1].iter().map(|p| tok(T_ENTITY_TYPE_EX, V::Str((*p).into()))).collect();
    tokens.push(tok(T_ENTITY_TYPE, V::Str(parts[parts.len() - 1].into())));
    Ok(tokens)
}

fn encode_entity_ptr(arena: &[SEnt], r: Option<Ref>, entities: &[usize]) -> Res<Token> {
    let r = r.ok_or("AttributeError")?;
    match r {
        Ref::Null => Ok(tok(T_POINTER, V::Int(-1))),
        Ref::Id(a) => {
            if arena[a].name == NULL_PTR_NAME {
                return Ok(tok(T_POINTER, V::Int(-1)));
            }
            entities
                .iter()
                .position(|e| *e == a)
                .map(|i| tok(T_POINTER, V::Int(i as i64)))
                .ok_or("InvalidLinkStructure")
        }
    }
}

fn build_sab_record(arena: &[SEnt], entities: &[usize], i: usize) -> Res<Record> {
    let e = &arena[i];
    let mut record = encode_entity_type(&e.name)?;
    record.push(encode_entity_ptr(arena, e.attributes, entities)?);
    record.push(tok(T_INT, V::Int(e.id)));
    for t in &e.data {
        if t.tag == T_POINTER {
            let r = match &t.value {
                V::Ptr(r) => Some(*r),
                _ => return Err("AttributeError"),
            };
            record.push(encode_entity_ptr(arena, r, entities)?);
        } else if t.tag == T_ENTITY_TYPE {
            match &t.value {
                V::Str(s) => record.extend(encode_entity_type(s)?),
                _ => return Err("AttributeError"),
            }
        } else {
            record.push(t.clone());
        }
    }
    Ok(record)
}

#[derive(Default)]
pub struct Encoder {
    pub buffer: Vec<u8>,
}

impl Encoder {
    pub fn write_record(&mut self, record: &Record) -> Res<()> {
        for t in record {
            self.write_token(t)?;
        }
        self.buffer.push(T_RECORD_END as u8);
        Ok(())
    }

    pub fn write_token(&mut self, t: &Token) -> Res<()> {
        let tag = t.tag;
        match tag {
            T_INT | T_POINTER | T_ENUM => {
                let v = match t.value {
                    V::Int(i) => i,
                    V::Bool(b) => b as i64,
                    _ => return Err("AssertionError"),
                };
                self.buffer.push(tag as u8);
                self.buffer.extend_from_slice(&pack_i32(v)?);
            }
            T_DOUBLE => match t.value {
                V::Float(f) => {
                    self.buffer.push(tag as u8);
                    self.buffer.extend_from_slice(&f.to_le_bytes());
                }
                _ => return Err("AssertionError"),
            },
            T_STR | T_LITERAL_STR | T_ENTITY_TYPE | T_ENTITY_TYPE_EX => {
                let s = match &t.value {
                    V::Str(s) => s,
                    _ => return Err("AssertionError"),
                };
                let b = s.as_bytes();
                self.buffer.push(tag as u8);
                if tag == T_LITERAL_STR {
                    self.buffer.extend_from_slice(&pack_i32(b.len() as i64)?);
                } else {
                    if b.len() > 255 {
                        self.buffer.pop();
                        return Err("error");
                    }
                    self.buffer.push(b.len() as u8);
                }
                self.buffer.extend_from_slice(b);
            }
            T_LOCATION_VEC | T_DIRECTION_VEC => match t.value {
                V::Vec3(v) => {
                    self.buffer.push(tag as u8);
                    for x in v {
                        self.buffer.extend_from_slice(&x.to_le_bytes());
                    }
                }
                _ => return Err("AssertionError"),
            },
            T_BOOL_TRUE | T_BOOL_FALSE | T_SUBTYPE_START | T_SUBTYPE_END => self.buffer.push(tag as u8),
            _ => return Err("ValueError"),
        }
        Ok(())
    }
}
