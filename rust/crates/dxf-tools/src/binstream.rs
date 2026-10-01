//! Port of `ezdxf.tools.binarydata` (ByteStream/BitStream, hex helpers).
//!
//! Integer bit-ops mirror CPython exactly (arithmetic shifts, masking,
//! two's-complement negation); floats unpack from LE bytes; string
//! codecs cover utf-8/cp1252/latin1/utf-16(-le) with BOM rules probed
//! from the oracle. Scoped gaps: lone-surrogate UTF-16 (unrepresentable
//! in Rust strings), exotic `float(s)`/`int(s,16)` spellings, modular
//! values beyond 64 bits.

use crate::ToolError;

#[derive(Debug, Clone)]
pub enum StreamError {
    EndOfBuffer,
    Value,
    Index,
    Unicode,
    Lookup,
    Struct,
    Hex,
}

impl StreamError {
    pub fn name(self) -> &'static str {
        match self {
            StreamError::EndOfBuffer => "EndOfBufferError",
            StreamError::Value => "ValueError",
            StreamError::Index => "IndexError",
            StreamError::Unicode => "UnicodeDecodeError",
            StreamError::Lookup => "LookupError",
            StreamError::Struct => "error",
            StreamError::Hex => "Error",
        }
    }
}

impl From<StreamError> for ToolError {
    fn from(_: StreamError) -> ToolError {
        ToolError::Value
    }
}

// ---------------------------------------------------------------------------
// codecs
// ---------------------------------------------------------------------------

/// CP1252 byte -> char; the five undefined bytes yield None.
fn cp1252_byte(b: u8) -> Option<char> {
    if matches!(b, 0x81 | 0x8D | 0x8F | 0x90 | 0x9D) {
        return None;
    }
    if b < 0x80 || b >= 0xA0 {
        return Some(b as char);
    }
    const EXTRA: [u32; 32] = [
        0x20AC, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030,
        0x0160, 0x2039, 0x0152, 0x017D, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022,
        0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x017E, 0x0178,
        // slots 1, 13, 15, 16, 27 belong to the undefined bytes above
        0xFFFD, 0xFFFD, 0xFFFD, 0xFFFD, 0xFFFD,
    ];
    // NOTE: indexed by (b - 0x80) only for the 27 defined positions;
    // the undefined bytes returned early, so remap through a dense table:
    const DEFINED: [u8; 27] = [
        0x80, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8A, 0x8B, 0x8C,
        0x8E, 0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0x9B,
        0x9C, 0x9E, 0x9F,
    ];
    const CHARS: [u32; 27] = [
        0x20AC, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030,
        0x0160, 0x2039, 0x0152, 0x017D, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022,
        0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x017E, 0x0178,
    ];
    let _ = EXTRA;
    DEFINED
        .iter()
        .position(|b2| *b2 == b)
        .and_then(|i| char::from_u32(CHARS[i]))
}

fn normalize_encoding(name: &str) -> String {
    name.to_lowercase().replace('-', "_")
}

fn decode_bytes(data: &[u8], encoding: &str) -> Result<String, StreamError> {
    match normalize_encoding(encoding).as_str() {
        "utf_8" | "utf8" | "ascii" => {
            std::str::from_utf8(data).map(str::to_string).map_err(|_| StreamError::Unicode)
        }
        "latin1" | "latin_1" | "iso8859_1" | "iso_8859_1" => {
            Ok(data.iter().map(|b| *b as char).collect())
        }
        "cp1252" => data.iter().map(|b| cp1252_byte(*b).ok_or(StreamError::Unicode)).collect(),
        "utf_16_le" | "utf16_le" => decode_utf16_le(data),
        "utf16" | "utf_16" => {
            if data.starts_with(b"\xff\xfe") {
                decode_utf16_le(&data[2..])
            } else if data.starts_with(b"\xfe\xff") {
                decode_utf16_be(&data[2..])
            } else {
                decode_utf16_le(data)
            }
        }
        name @ ("cp874" | "cp932" | "gbk" | "cp949" | "cp950" | "cp1250" | "cp1251" | "cp1253"
        | "cp1254" | "cp1255" | "cp1256" | "cp1257" | "cp1258") => {
            Ok(dxf_codec::codepage::decode(data, name))
        }
        _ => Err(StreamError::Lookup),
    }
}

fn decode_utf16_le(data: &[u8]) -> Result<String, StreamError> {
    if data.len() % 2 != 0 {
        return Err(StreamError::Unicode);
    }
    let units: Vec<u16> = data
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    char::decode_utf16(units)
        .map(|r| r.map_err(|_| StreamError::Unicode))
        .collect()
}

fn decode_utf16_be(data: &[u8]) -> Result<String, StreamError> {
    if data.len() % 2 != 0 {
        return Err(StreamError::Unicode);
    }
    let units: Vec<u16> = data
        .chunks(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    char::decode_utf16(units)
        .map(|r| r.map_err(|_| StreamError::Unicode))
        .collect()
}

// ---------------------------------------------------------------------------
// struct format unpacking (little-endian subset + '>'/'=')
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub enum StructValue {
    Int(i64),
    Float(f64),
    Bool(bool),
}

impl StructValue {
    pub fn as_f64(self) -> f64 {
        match self {
            StructValue::Float(f) => f,
            StructValue::Int(i) => i as f64,
            StructValue::Bool(b) => if b { 1.0 } else { 0.0 },
        }
    }

    pub fn as_i64(self) -> i64 {
        match self {
            StructValue::Int(i) => i,
            StructValue::Float(f) => f as i64,
            StructValue::Bool(b) => if b { 1 } else { 0 },
        }
    }
}

fn struct_item_size(c: char) -> Result<usize, StreamError> {
    match c {
        'd' => Ok(8),
        'f' => Ok(4),
        'L' | 'l' => Ok(4),
        'Q' | 'q' => Ok(8),
        'H' | 'h' => Ok(2),
        'B' | 'b' | '?' => Ok(1),
        'x' => Ok(1),
        _ => Err(StreamError::Struct),
    }
}

fn unpack_struct(fmt: &str, data: &[u8]) -> Result<Vec<StructValue>, StreamError> {
    let mut chars = fmt.chars().peekable();
    let be = match chars.peek() {
        Some('<') => {
            chars.next();
            false
        }
        Some('>') | Some('!') => {
            chars.next();
            true
        }
        Some('=') | Some('@') => {
            chars.next();
            false
        }
        _ => false,
    };
    // layout first (struct.error on unknown chars, like the oracle)
    let mut items: Vec<char> = vec![];
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            let mut n = c.to_digit(10).unwrap() as usize;
            while matches!(chars.peek(), Some(d) if d.is_ascii_digit()) {
                n = n * 10 + chars.next().unwrap().to_digit(10).unwrap() as usize;
            }
            let code = chars.next().ok_or(StreamError::Struct)?;
            struct_item_size(code)?;
            items.extend(std::iter::repeat(code).take(n));
        } else {
            struct_item_size(c)?;
            items.push(c);
        }
    }
    let size: usize = items.iter().map(|c| struct_item_size(*c).unwrap()).sum();
    if data.len() < size {
        return Err(StreamError::Struct);
    }
    let (get_u16, get_u32, get_u64, get_f32, get_f64): (
        fn([u8; 2]) -> u16,
        fn([u8; 4]) -> u32,
        fn([u8; 8]) -> u64,
        fn([u8; 4]) -> f32,
        fn([u8; 8]) -> f64,
    ) = if be {
        (u16::from_be_bytes, u32::from_be_bytes, u64::from_be_bytes, f32::from_be_bytes, f64::from_be_bytes)
    } else {
        (u16::from_le_bytes, u32::from_le_bytes, u64::from_le_bytes, f32::from_le_bytes, f64::from_le_bytes)
    };
    let mut out = vec![];
    let mut off = 0usize;
    for c in items {
        let n = struct_item_size(c)?;
        let b = &data[off..off + n];
        off += n;
        out.push(match c {
            'd' => StructValue::Float(get_f64(b.try_into().unwrap())),
            'f' => StructValue::Float(get_f32(b.try_into().unwrap()) as f64),
            'L' => StructValue::Int(get_u32(b.try_into().unwrap()) as i64),
            'l' => StructValue::Int(get_u32(b.try_into().unwrap()) as i32 as i64),
            'Q' => StructValue::Int(get_u64(b.try_into().unwrap()) as i64),
            'q' => StructValue::Int(get_u64(b.try_into().unwrap()) as i64),
            'H' => StructValue::Int(get_u16(b.try_into().unwrap()) as i64),
            'h' => StructValue::Int(get_u16(b.try_into().unwrap()) as i16 as i64),
            'B' => StructValue::Int(b[0] as i64),
            'b' => StructValue::Int(b[0] as i8 as i64),
            '?' => StructValue::Bool(b[0] != 0),
            _ => continue, // 'x' pad
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// ByteStream
// ---------------------------------------------------------------------------

pub struct ByteStream {
    buffer: Vec<u8>,
    pub index: usize,
    align: usize,
}

impl ByteStream {
    pub fn new(buffer: Vec<u8>, align: usize) -> ByteStream {
        ByteStream { buffer, index: 0, align }
    }

    pub fn has_data(&self) -> bool {
        self.index < self.buffer.len()
    }

    pub fn align_index(&self, index: usize) -> usize {
        let modulo = index % self.align;
        if modulo != 0 {
            index + self.align - modulo
        } else {
            index
        }
    }

    fn struct_size(fmt: &str) -> Result<usize, StreamError> {
        // size via a dry unpack layout walk
        let mut chars = fmt.chars().peekable();
        match chars.peek() {
            Some('<') | Some('>') | Some('!') | Some('=') | Some('@') => {
                chars.next();
            }
            _ => {}
        }
        let mut size = 0usize;
        while let Some(c) = chars.next() {
            if c.is_ascii_digit() {
                let mut n = c.to_digit(10).unwrap() as usize;
                while matches!(chars.peek(), Some(d) if d.is_ascii_digit()) {
                    n = n * 10 + chars.next().unwrap().to_digit(10).unwrap() as usize;
                }
                let code = chars.next().ok_or(StreamError::Struct)?;
                size += struct_item_size(code)? * n;
            } else {
                size += struct_item_size(c)?;
            }
        }
        Ok(size)
    }

    pub fn read_struct(&mut self, fmt: &str) -> Result<Vec<StructValue>, StreamError> {
        if !self.has_data() {
            return Err(StreamError::EndOfBuffer);
        }
        let size = Self::struct_size(fmt)?;
        if self.index + size > self.buffer.len() {
            // struct.unpack_from raises struct.error when short
            return Err(StreamError::Struct);
        }
        let out = unpack_struct(fmt, &self.buffer[self.index..self.index + size])?;
        self.index = self.align_index(self.index + size);
        Ok(out)
    }

    pub fn read_padded_string(&mut self, encoding: &str) -> Result<String, StreamError> {
        let mut end = None;
        for i in self.index..self.buffer.len() {
            if self.buffer[i] == 0 {
                end = Some(i);
                break;
            }
        }
        match end {
            Some(e) => {
                let s = decode_bytes(&self.buffer[self.index..e], encoding)?;
                self.index = self.align_index(e + 1);
                Ok(s)
            }
            None => Err(StreamError::EndOfBuffer),
        }
    }

    pub fn read_padded_unicode_string(&mut self) -> Result<String, StreamError> {
        let mut end = None;
        let mut i = self.index;
        while i + 1 < self.buffer.len() {
            if self.buffer[i] == 0 && self.buffer[i + 1] == 0 {
                end = Some(i);
                break;
            }
            i += 2;
        }
        match end {
            Some(e) => {
                let s = decode_bytes(&self.buffer[self.index..e], "utf_16_le")?;
                self.index = self.align_index(e + 2);
                Ok(s)
            }
            None => Err(StreamError::EndOfBuffer),
        }
    }
}

// ---------------------------------------------------------------------------
// BitStream
// ---------------------------------------------------------------------------

pub struct BitStream {
    buffer: Vec<u8>,
    pub bit_index: i64,
    pub dxfversion: String,
    pub encoding: String,
}

impl BitStream {
    pub fn new(buffer: Vec<u8>, dxfversion: &str, encoding: &str) -> BitStream {
        BitStream { buffer, bit_index: 0, dxfversion: dxfversion.to_string(), encoding: encoding.to_string() }
    }

    pub fn has_data(&self) -> bool {
        (self.bit_index >> 3) < self.buffer.len() as i64
    }

    pub fn align(&mut self, count: i64) {
        let mut byte_index = (self.bit_index >> 3) + ((self.bit_index & 7 != 0) as i64);
        let modulo = byte_index % count;
        if modulo != 0 {
            byte_index += count - modulo;
        }
        self.bit_index = byte_index << 3;
    }

    pub fn skip(&mut self, count: i64) {
        self.bit_index += count;
    }

    fn byte_at(&self, i: i64) -> Result<u8, StreamError> {
        if i < 0 || i >= self.buffer.len() as i64 {
            return Err(StreamError::Index);
        }
        Ok(self.buffer[i as usize])
    }

    pub fn read_bit(&mut self) -> Result<i64, StreamError> {
        let index = self.bit_index;
        self.bit_index += 1;
        match self.byte_at(index >> 3) {
            Ok(b) => Ok(if b & (0x80 >> (index & 7)) != 0 { 1 } else { 0 }),
            Err(_) => Err(StreamError::EndOfBuffer),
        }
    }

    pub fn read_bits(&mut self, count: i64) -> Result<u64, StreamError> {
        let index = self.bit_index;
        let next = index + count;
        if (next - 1) >> 3 > self.buffer.len() as i64 {
            return Err(StreamError::EndOfBuffer);
        }
        self.bit_index = next;
        let mut test_bit = 0x80u8 >> ((index & 7) as u32);
        let mut test_byte_index = index >> 3;
        let mut value: u64 = 0;
        let mut test_byte = self.byte_at(test_byte_index)?;
        let mut left = count;
        while left > 0 {
            value <<= 1;
            if test_byte & test_bit != 0 {
                value |= 1;
            }
            left -= 1;
            test_bit >>= 1;
            if test_bit == 0 && left != 0 {
                test_bit = 0x80;
                test_byte_index += 1;
                test_byte = self.byte_at(test_byte_index)?;
            }
        }
        Ok(value)
    }

    pub fn read_unsigned_byte(&mut self) -> Result<u64, StreamError> {
        self.read_bits(8)
    }

    pub fn read_signed_byte(&mut self) -> Result<i64, StreamError> {
        let v = self.read_bits(8)? as i64;
        Ok(if v & 0x80 != 0 { -((( !v as u64) & 0xFF) as i64 + 1) } else { v })
    }

    pub fn read_aligned_bytes(&mut self, count: i64) -> Result<Vec<u8>, StreamError> {
        let start = self.bit_index >> 3;
        let end = start + count;
        if end <= self.buffer.len() as i64 {
            self.bit_index += count << 3;
            Ok(self.buffer[start as usize..end as usize].to_vec())
        } else {
            Err(StreamError::EndOfBuffer)
        }
    }

    pub fn read_unsigned_short(&mut self) -> Result<u64, StreamError> {
        if self.bit_index & 7 != 0 {
            let s1 = self.read_bits(8)?;
            let s2 = self.read_bits(8)?;
            Ok((s2 << 8) + s1)
        } else {
            let b = self.read_aligned_bytes(2)?;
            Ok(((b[1] as u64) << 8) + b[0] as u64)
        }
    }

    pub fn read_signed_short(&mut self) -> Result<i64, StreamError> {
        let v = self.read_unsigned_short()? as i64;
        Ok(if v & 0x8000 != 0 { -((((!v as u64) & 0xFFFF) as i64) + 1) } else { v })
    }

    pub fn read_unsigned_long(&mut self) -> Result<u64, StreamError> {
        if self.bit_index & 7 != 0 {
            let l1 = self.read_bits(8)?;
            let l2 = self.read_bits(8)?;
            let l3 = self.read_bits(8)?;
            let l4 = self.read_bits(8)?;
            Ok((l4 << 24) + (l3 << 16) + (l2 << 8) + l1)
        } else {
            let b = self.read_aligned_bytes(4)?;
            Ok(((b[3] as u64) << 24) + ((b[2] as u64) << 16) + ((b[1] as u64) << 8) + b[0] as u64)
        }
    }

    pub fn read_signed_long(&mut self) -> Result<i64, StreamError> {
        let v = self.read_unsigned_long()?;
        Ok(if v & 0x80000000 != 0 {
            -((((!v) & 0xFFFFFFFF) as i64) + 1)
        } else {
            v as i64
        })
    }

    pub fn read_float(&mut self) -> Result<f64, StreamError> {
        let data: Vec<u8> = if self.bit_index & 7 != 0 {
            let mut v = vec![];
            for _ in 0..8 {
                v.push(self.read_bits(8)? as u8);
            }
            v
        } else {
            self.read_aligned_bytes(8)?
        };
        Ok(f64::from_le_bytes(data.try_into().unwrap()))
    }

    pub fn read_3_bits(&mut self) -> Result<i64, StreamError> {
        if self.read_bit()? != 0 {
            if self.read_bit()? != 0 {
                if self.read_bit()? != 0 {
                    return Ok(7);
                }
                return Ok(6);
            }
            return Ok(2);
        }
        Ok(0)
    }

    fn bit_short_one(&mut self) -> Result<i64, StreamError> {
        match self.read_bits(2)? {
            0 => self.read_signed_short(),
            1 => Ok(self.read_unsigned_byte()? as i64),
            2 => Ok(0),
            _ => Ok(256),
        }
    }

    pub fn read_bit_short(&mut self, count: i64) -> Result<Vec<i64>, StreamError> {
        let mut out = vec![];
        for _ in 0..count {
            out.push(self.bit_short_one()?);
        }
        Ok(out)
    }

    fn bit_long_one(&mut self) -> Result<i64, StreamError> {
        match self.read_bits(2)? {
            0 => self.read_signed_long(),
            1 => Ok(self.read_unsigned_byte()? as i64),
            2 => Ok(0),
            _ => Ok(256),
        }
    }

    pub fn read_bit_long(&mut self, count: i64) -> Result<Vec<i64>, StreamError> {
        let mut out = vec![];
        for _ in 0..count {
            out.push(self.bit_long_one()?);
        }
        Ok(out)
    }

    pub fn read_bit_long_long(&mut self) -> Result<u64, StreamError> {
        let mut value: u64 = 0;
        let mut shifting = 0u32;
        let mut length = self.read_bits(3)?;
        while length > 0 {
            value += self.read_unsigned_byte()? << shifting;
            length -= 1;
            shifting += 8;
        }
        Ok(value)
    }

    pub fn read_raw_double(&mut self, count: i64) -> Result<Vec<f64>, StreamError> {
        let mut out = vec![];
        for _ in 0..count {
            out.push(self.read_float()?);
        }
        Ok(out)
    }

    fn bit_double_one(&mut self) -> Result<f64, StreamError> {
        match self.read_bits(2)? {
            0 => self.read_float(),
            1 => Ok(1.0),
            2 => Ok(0.0),
            _ => Ok(0.0),
        }
    }

    pub fn read_bit_double(&mut self, count: i64) -> Result<Vec<f64>, StreamError> {
        let mut out = vec![];
        for _ in 0..count {
            out.push(self.bit_double_one()?);
        }
        Ok(out)
    }

    pub fn read_bit_double_default(&mut self, count: i64, default: f64) -> Result<Vec<f64>, StreamError> {
        let data = default.to_le_bytes();
        let mut out = vec![];
        for _ in 0..count {
            out.push(match self.read_bits(2)? {
                0 => default,
                1 => {
                    let mut raw = [0u8; 8];
                    for i in 0..4 {
                        raw[i] = self.read_unsigned_byte()? as u8;
                    }
                    raw[4..].copy_from_slice(&data[4..]);
                    f64::from_le_bytes(raw)
                }
                2 => {
                    let mut raw = data;
                    raw[4] = self.read_unsigned_byte()? as u8;
                    raw[5] = self.read_unsigned_byte()? as u8;
                    raw[0] = self.read_unsigned_byte()? as u8;
                    raw[1] = self.read_unsigned_byte()? as u8;
                    raw[2] = self.read_unsigned_byte()? as u8;
                    raw[3] = self.read_unsigned_byte()? as u8;
                    f64::from_le_bytes(raw)
                }
                _ => self.read_float()?,
            });
        }
        Ok(out)
    }

    pub fn read_signed_modular_chars(&mut self) -> Result<i64, StreamError> {
        let mut shifting = 0u32;
        let mut value: u64 = 0;
        loop {
            let c = self.read_unsigned_byte()?;
            if c & 0x80 != 0 {
                value |= (c & 0x7F) << shifting;
                shifting += 7;
            } else {
                value |= (c & 0x3F) << shifting;
                let v = value as i64;
                return Ok(if c & 0x40 != 0 { -v } else { v });
            }
        }
    }

    pub fn read_unsigned_modular_chars(&mut self) -> Result<u64, StreamError> {
        let mut shifting = 0u32;
        let mut value: u64 = 0;
        loop {
            let c = self.read_unsigned_byte()?;
            value |= (c & 0x7F) << shifting;
            shifting += 7;
            if c & 0x80 == 0 {
                return Ok(value);
            }
        }
    }

    pub fn read_modular_shorts(&mut self) -> Result<u64, StreamError> {
        let short = self.read_unsigned_short()?;
        if short & 0x8000 != 0 {
            Ok((self.read_unsigned_short()? << 15) | (short & 0x7FFF))
        } else {
            Ok(short)
        }
    }

    pub fn read_bit_extrusion(&mut self) -> Result<[f64; 3], StreamError> {
        if self.read_bit()? != 0 {
            return Ok([0.0, 0.0, 1.0]);
        }
        let v = self.read_bit_double(3)?;
        Ok([v[0], v[1], v[2]])
    }

    pub fn read_bit_thickness(&mut self, dxfversion: &str) -> Result<f64, StreamError> {
        if dxfversion >= "AC1015" {
            if self.read_bit()? != 0 {
                return Ok(0.0);
            }
        }
        Ok(self.bit_double_one()?)
    }

    pub fn read_text(&mut self) -> Result<String, StreamError> {
        let length = self.bit_short_one()?;
        if length < 0 {
            // range(-x) is empty: same as reading zero bytes
            return Ok(String::new());
        }
        let mut data = vec![];
        for _ in 0..length {
            data.push(self.read_unsigned_byte()? as u8);
        }
        decode_bytes(&data, &self.encoding.clone())
    }

    pub fn read_text_unicode(&mut self) -> Result<String, StreamError> {
        let length = self.bit_short_one()?;
        if length < 0 {
            return Ok(String::new());
        }
        let mut data = vec![];
        for _ in 0..length * 2 {
            data.push(self.read_unsigned_byte()? as u8);
        }
        decode_bytes(&data, "utf16")
    }

    pub fn read_text_variable(&mut self) -> Result<String, StreamError> {
        if self.dxfversion < "AC1018".to_string() {
            self.read_text()
        } else {
            self.read_text_unicode()
        }
    }

    pub fn read_cm_color_cms(&mut self) -> Result<(u64, String, String), StreamError> {
        let _ = self.bit_short_one()?;
        let mut color_name = String::new();
        let mut book_name = String::new();
        let rgb = self.bit_long_one()? as u64;
        let rc = self.read_unsigned_byte()?;
        if rc & 1 != 0 {
            color_name = self.read_text_variable()?;
        }
        if rc & 2 != 0 {
            book_name = self.read_text_variable()?;
        }
        Ok((rgb, color_name, book_name))
    }

    pub fn read_cm_color_enc(&mut self) -> Result<CmEnc, StreamError> {
        let v = self.bit_short_one()?;
        let flags = v >> 8;
        let index = v & 0xFF;
        if flags == 0 {
            return Ok(CmEnc::Index(index));
        }
        let mut rgb = None;
        let mut handle = None;
        let mut ttype = None;
        let mut transparency = None;
        if flags & 0x80 != 0 {
            rgb = Some(self.bit_short_one()? as u64 & 0x00FFFFFF);
        }
        if flags & 0x40 != 0 {
            handle = Some(self.read_handle(0)?);
        }
        if flags & 0x20 != 0 {
            let data = self.bit_long_one()?;
            ttype = Some(data >> 24);
            transparency = Some(data & 0xFF);
        }
        Ok(CmEnc::Full { rgb, handle, ttype, transparency })
    }

    pub fn read_object_type(&mut self) -> Result<u64, StreamError> {
        match self.read_bits(2)? {
            0 => self.read_unsigned_byte(),
            1 => Ok(self.read_unsigned_byte()? + 0x1F0),
            _ => self.read_unsigned_short(),
        }
    }

    pub fn read_handle(&mut self, reference: i64) -> Result<i64, StreamError> {
        let code = self.read_bits(4)? as i64;
        let length = self.read_bits(4)? as i64;
        if code == 6 {
            return Ok(reference + 1);
        }
        if code == 8 {
            return Ok(reference - 1);
        }
        let mut data = [0u8; 8];
        for i in 0..length {
            if i >= 8 {
                return Err(StreamError::Index);
            }
            data[i as usize] = self.read_unsigned_byte()? as u8;
        }
        let offset = u64::from_le_bytes(data) as i64;
        if code < 6 {
            return Ok(offset);
        }
        if code == 10 {
            return Ok(reference + offset);
        }
        if code == 12 {
            return Ok(reference - offset);
        }
        Ok(0)
    }

    pub fn read_code(&mut self, code: &str) -> Result<CodeValue, StreamError> {
        match code {
            "B" => Ok(CodeValue::Int(self.read_bit()?)),
            "RC" => Ok(CodeValue::Int(self.read_unsigned_byte()? as i64)),
            "RS" => Ok(CodeValue::Int(self.read_signed_short()?)),
            "BS" => Ok(CodeValue::Ints(self.read_bit_short(1)?)),
            "RL" => Ok(CodeValue::Int(self.read_signed_long()?)),
            "BL" => Ok(CodeValue::Ints(self.read_bit_long(1)?)),
            "RD" => Ok(CodeValue::Floats(self.read_raw_double(1)?)),
            "2RD" => Ok(CodeValue::Floats(self.read_raw_double(2)?)),
            "BD" => Ok(CodeValue::Floats(self.read_bit_double(1)?)),
            "2BD" => Ok(CodeValue::Floats(self.read_bit_double(2)?)),
            "3BD" => Ok(CodeValue::Floats(self.read_bit_double(3)?)),
            "T" => Ok(CodeValue::Str(self.read_text()?)),
            "TV" => Ok(CodeValue::Str(self.read_text_variable()?)),
            "H" => Ok(CodeValue::Str(format!("{:X}", self.read_handle(0)?))),
            "BLL" => Ok(CodeValue::Int(self.read_bit_long_long()? as i64)),
            "CMC" => Ok(CodeValue::Ints(self.read_bit_short(1)?)),
            _ => Err(StreamError::Value),
        }
    }
}

#[derive(Debug, Clone)]
pub enum CmEnc {
    Index(i64),
    Full {
        rgb: Option<u64>,
        handle: Option<i64>,
        ttype: Option<i64>,
        transparency: Option<i64>,
    },
}

#[derive(Debug, Clone)]
pub enum CodeValue {
    Int(i64),
    Ints(Vec<i64>),
    Floats(Vec<f64>),
    Str(String),
}

// ---------------------------------------------------------------------------
// hex helpers
// ---------------------------------------------------------------------------

pub fn hex_strings_to_bytes(data: &[String]) -> Result<Vec<u8>, StreamError> {
    let mut out = vec![];
    for s in data {
        let b = s.as_bytes();
        if b.len() % 2 != 0 {
            return Err(StreamError::Hex);
        }
        for pair in b.chunks(2) {
            let hi = hex_val(pair[0]).ok_or(StreamError::Hex)?;
            let lo = hex_val(pair[1]).ok_or(StreamError::Hex)?;
            out.push((hi << 4) | lo);
        }
    }
    Ok(out)
}

fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

pub fn bytes_to_hexstr(data: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789ABCDEF";
    let mut s = String::with_capacity(data.len() * 2);
    for b in data {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 0xF) as usize] as char);
    }
    s
}
