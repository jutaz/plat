//! Tag streams mirroring `src/ezdxf/lldxf/tagger.py`: `ascii_tags_loader`,
//! `binary_tags_loader` and `tag_compiler`.
//!
//! The loaders are lazy iterators like the Python generators, so an error
//! surfaces at the same tag position (which decides between competing error
//! types) and consumers such as `dxf_info` stop early.

use crate::codepage;
use crate::pynum::{py_float_parse, py_int_parse, py_strip};
use crate::tag::{
    code_kind, is_binary_data, is_point_code, CodeKind, DxfBinaryTag, DxfTag, DxfVertex, TagValue,
};
use crate::text::CompiledItem;

/// Python exception type an operation would raise. `Display` yields
/// `type(e).__name__`, which is what the JSON bridge compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadError {
    DxfStructure,
    Value,
    Overflow,
    Index,
    StructError,
    UnicodeDecode,
    StopIteration,
    Os,
    Type,
    Attribute,
    /// `binascii.Error`, which prints as "Error".
    Hex,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::DxfStructure => "DXFStructureError",
            Self::Value => "ValueError",
            Self::Overflow => "OverflowError",
            Self::Index => "IndexError",
            Self::StructError => "error",
            Self::UnicodeDecode => "UnicodeDecodeError",
            Self::StopIteration => "StopIteration",
            Self::Os => "OSError",
            Self::Type => "TypeError",
            Self::Attribute => "AttributeError",
            Self::Hex => "Error",
        })
    }
}

impl std::error::Error for LoadError {}

/// Uncompiled tag value as produced by the low level loaders.
#[derive(Debug, Clone, PartialEq)]
pub enum Raw {
    Str(String),
    Int(i64),
    Float(f64),
    Bin(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawTag {
    pub code: i32,
    pub value: Raw,
}

impl RawTag {
    pub fn is(&self, code: i32, value: &str) -> bool {
        self.code == code && matches!(&self.value, Raw::Str(s) if s == value)
    }
}

pub type RawItem = Result<RawTag, LoadError>;

/// Splits like `TextIOWrapper` with universal newlines: `\n`, `\r` and `\r\n`
/// end a line; a trailing partial line counts only if non-empty.
pub fn universal_lines(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                lines.push(&text[start..i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                lines.push(&text[start..i]);
                i += 1;
                if i < bytes.len() && bytes[i] == b'\n' {
                    i += 1;
                }
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// Mirrors `ascii_tags_loader(stream, skip_comments)`.
pub struct AsciiLoader<'a> {
    lines: Vec<&'a str>,
    pos: usize,
    skip_comments: bool,
    eof: bool,
}

impl<'a> AsciiLoader<'a> {
    pub fn new(text: &'a str, skip_comments: bool) -> Self {
        Self { lines: universal_lines(text), pos: 0, skip_comments, eof: false }
    }
}

impl Iterator for AsciiLoader<'_> {
    type Item = RawItem;

    fn next(&mut self) -> Option<RawItem> {
        loop {
            if self.eof {
                return None;
            }
            let code_line = *self.lines.get(self.pos)?;
            let code = match py_int_parse(code_line).and_then(|c| i32::try_from(c).ok()) {
                Some(c) => c,
                None => {
                    self.eof = true;
                    return Some(Err(LoadError::DxfStructure));
                }
            };
            let value = *self.lines.get(self.pos + 1)?;
            self.pos += 2;
            if code == 0 && value == "EOF" {
                self.eof = true;
            }
            if code != 999 || !self.skip_comments {
                return Some(Ok(RawTag { code, value: Raw::Str(value.to_string()) }));
            }
        }
    }
}

const BINARY_SIGNATURE: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\x00";

fn find(data: &[u8], needle: &[u8], start: usize, end: usize) -> Option<usize> {
    let end = end.min(data.len());
    if start >= end {
        return None;
    }
    data[start..end].windows(needle.len()).position(|w| w == needle).map(|p| p + start)
}

/// Mirrors `scan_params()` of `binary_tags_loader`.
fn scan_binary_params(data: &[u8]) -> Result<(&'static str, String), LoadError> {
    let byte = |i: usize| data.get(i).copied().ok_or(LoadError::Index);
    let mut dxfversion = "AC1009".to_string();
    if let Some(idx) = find(data, b"$ACADVER", 22, 1024) {
        let mut start = idx + 10;
        if byte(start)? != 65 {
            start += 1;
        }
        let end = (start + 6).min(data.len());
        let raw = data.get(start..end).unwrap_or(&[]);
        dxfversion = std::str::from_utf8(raw).map_err(|_| LoadError::UnicodeDecode)?.to_string();
    }
    let encoding = if dxfversion.as_str() >= "AC1021" {
        "utf-8"
    } else if let Some(idx) = find(data, b"$DWGCODEPAGE", 22, 1024) {
        let mut start = idx + 14;
        if byte(start)? != 65 {
            start += 1;
        }
        let mut end = start + 5;
        while byte(end)? != 0 {
            end += 1;
        }
        let raw = data.get(start..end).unwrap_or(&[]);
        let name = std::str::from_utf8(raw).map_err(|_| LoadError::UnicodeDecode)?;
        codepage::to_encoding(name)
    } else {
        "cp1252"
    };
    Ok((encoding, dxfversion))
}

/// Mirrors `binary_tags_loader(data)`.
pub struct BinaryLoader<'a> {
    data: &'a [u8],
    index: usize,
    r12: bool,
    encoding: &'static str,
    pending_error: Option<LoadError>,
    done: bool,
}

impl<'a> BinaryLoader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        let mut loader = Self {
            data,
            index: 22,
            r12: false,
            encoding: "cp1252",
            pending_error: None,
            done: false,
        };
        if !data.starts_with(BINARY_SIGNATURE) {
            loader.pending_error = Some(LoadError::DxfStructure);
            return loader;
        }
        match scan_binary_params(data) {
            Ok((encoding, version)) => {
                loader.encoding = encoding;
                loader.r12 = version.as_str() <= "AC1009";
            }
            Err(e) => loader.pending_error = Some(e),
        }
        loader
    }

    fn byte(&self, i: usize) -> Result<u8, LoadError> {
        self.data.get(i).copied().ok_or(LoadError::Index)
    }

    fn fixed<const N: usize>(&self) -> Result<[u8; N], LoadError> {
        self.data
            .get(self.index..self.index + N)
            .and_then(|s| s.try_into().ok())
            .ok_or(LoadError::StructError)
    }

    fn read_tag(&mut self) -> Result<RawTag, LoadError> {
        let code = if self.r12 {
            let c = self.byte(self.index)?;
            if c == 255 {
                let code = (self.byte(self.index + 2)? as i32) << 8 | self.byte(self.index + 1)? as i32;
                self.index += 3;
                code
            } else {
                self.index += 1;
                c as i32
            }
        } else {
            let code = (self.byte(self.index + 1)? as i32) << 8 | self.byte(self.index)? as i32;
            self.index += 2;
            code
        };

        if is_binary_data(code) {
            let length = self.byte(self.index)? as usize;
            self.index += 1;
            let end = (self.index + length).min(self.data.len());
            let value = self.data.get(self.index..end).unwrap_or(&[]).to_vec();
            self.index += length;
            return Ok(RawTag { code, value: Raw::Bin(value) });
        }
        let value = match code_kind(code) {
            CodeKind::Int16 => {
                let v = i16::from_le_bytes(self.fixed::<2>()?);
                self.index += 2;
                Raw::Int(v as i64)
            }
            CodeKind::Double => {
                let v = f64::from_le_bytes(self.fixed::<8>()?);
                self.index += 8;
                Raw::Float(v)
            }
            CodeKind::Int32 => {
                let v = i32::from_le_bytes(self.fixed::<4>()?);
                self.index += 4;
                Raw::Int(v as i64)
            }
            CodeKind::Int64 => {
                let v = i64::from_le_bytes(self.fixed::<8>()?);
                self.index += 8;
                Raw::Int(v)
            }
            CodeKind::Bytes => {
                let v = self.byte(self.index)?;
                self.index += 1;
                Raw::Int(v as i64)
            }
            CodeKind::Str => {
                let rest = &self.data[self.index.min(self.data.len())..];
                let len = rest.iter().position(|&b| b == 0).ok_or(LoadError::Value)?;
                let s = codepage::decode(&rest[..len], self.encoding);
                self.index += len + 1;
                Raw::Str(s)
            }
        };
        Ok(RawTag { code, value })
    }
}

impl Iterator for BinaryLoader<'_> {
    type Item = RawItem;

    fn next(&mut self) -> Option<RawItem> {
        if self.done {
            return None;
        }
        if let Some(e) = self.pending_error.take() {
            self.done = true;
            return Some(Err(e));
        }
        if self.index >= self.data.len() {
            self.done = true;
            return None;
        }
        let item = self.read_tag();
        if item.is_err() {
            self.done = true;
        }
        Some(item)
    }
}

/// `float(value)` on a raw value.
pub fn raw_to_float(value: &Raw) -> Result<f64, LoadError> {
    match value {
        Raw::Str(s) => py_float_parse(s).ok_or(LoadError::Value),
        Raw::Int(i) => Ok(*i as f64),
        Raw::Float(f) => Ok(*f),
        Raw::Bin(_) => Err(LoadError::Type),
    }
}

/// Mirrors `tag_compiler(tags)`.
pub struct TagCompiler<I: Iterator<Item = RawItem>> {
    src: I,
    undo: Option<RawTag>,
    done: bool,
}

impl<I: Iterator<Item = RawItem>> TagCompiler<I> {
    pub fn new(src: I) -> Self {
        Self { src, undo: None, done: false }
    }

    fn compile(&mut self) -> Option<Result<CompiledItem, LoadError>> {
        let x = match self.undo.take() {
            Some(t) => t,
            None => match self.src.next()? {
                Ok(t) => t,
                Err(e) => return Some(Err(e)),
            },
        };
        let code = x.code;

        if is_point_code(code) {
            // A stream that ends inside a point silently ends the generator
            // in Python (`except StopIteration: return`), dropping the point.
            let y = match self.src.next()? {
                Ok(t) => t,
                Err(e) => return Some(Err(e)),
            };
            if y.code != code + 10 {
                return Some(Err(LoadError::DxfStructure));
            }
            let z = match self.src.next()? {
                Ok(t) => t,
                Err(e) => return Some(Err(e)),
            };
            let coords = (|| -> Result<Vec<f64>, LoadError> {
                let mut coords = vec![raw_to_float(&x.value)?, raw_to_float(&y.value)?];
                if z.code == code + 20 {
                    coords.push(raw_to_float(&z.value)?);
                }
                Ok(coords)
            })()
            .map_err(|_| LoadError::DxfStructure);
            return match coords {
                Ok(coords) => {
                    if coords.len() == 2 {
                        self.undo = Some(z);
                    }
                    Some(Ok(CompiledItem::Vertex(DxfVertex::new(code, coords))))
                }
                Err(e) => Some(Err(e)),
            };
        }

        if is_binary_data(code) {
            let tag = match x.value {
                Raw::Bin(data) => Ok(DxfBinaryTag { code, data }),
                Raw::Str(s) => DxfBinaryTag::from_hex(code, &s).map_err(|_| LoadError::DxfStructure),
                _ => Err(LoadError::DxfStructure),
            };
            return Some(tag.map(CompiledItem::Binary));
        }

        Some(compile_single(code, x.value).map(|v| CompiledItem::Tag(DxfTag::new(code, v))))
    }
}

fn compile_single(code: i32, value: Raw) -> Result<TagValue, LoadError> {
    let text = |value: &Raw| match value {
        Raw::Str(s) => s.clone(),
        Raw::Int(i) => i.to_string(),
        Raw::Float(f) => crate::pynum::py_float_repr(*f),
        Raw::Bin(_) => String::new(),
    };
    match code_kind(code) {
        CodeKind::Str => {
            let s = text(&value);
            Ok(TagValue::Str(if code == 0 { py_strip(&s).to_string() } else { s }))
        }
        CodeKind::Double => raw_to_float(&value).map(TagValue::Float).map_err(|_| LoadError::DxfStructure),
        _ => match &value {
            Raw::Int(i) => Ok(TagValue::Int(*i)),
            Raw::Float(f) => Ok(TagValue::Int(*f as i64)),
            Raw::Str(s) => {
                if let Some(i) = py_int_parse(s) {
                    return Ok(TagValue::Int(i));
                }
                // ProE stores int values as floats.
                let f = py_float_parse(s).ok_or(LoadError::DxfStructure)?;
                if f.is_infinite() {
                    return Err(LoadError::Overflow);
                }
                if f.is_nan() {
                    return Err(LoadError::DxfStructure);
                }
                Ok(TagValue::Int(f as i64))
            }
            Raw::Bin(_) => Err(LoadError::DxfStructure),
        },
    }
}

impl<I: Iterator<Item = RawItem>> Iterator for TagCompiler<I> {
    type Item = Result<CompiledItem, LoadError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let out = self.compile();
        if !matches!(out, Some(Ok(_))) {
            self.done = true;
        }
        out
    }
}
