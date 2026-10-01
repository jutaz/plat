//! `ezdxf.readzip`: the zip archive reader (stored + deflate entries) and the
//! `ZipReader` selection rules (`tools/zipmanager.py`).

use crate::drawing::Drawing;
use crate::entitydb::Res;
use crate::pyval::PyErr;
use std::path::Path;

const EOCD_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const EOCD_SIZE: usize = 22;
const MAX_COMMENT: usize = 65535;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_HEADER_SIZE: usize = 46;
const LOCAL_HEADER_SIZE: usize = 30;
const FLAG_ENCRYPTED: u16 = 1;
const METHOD_STORED: u16 = 0;
const METHOD_DEFLATED: u16 = 8;
const ZIP64_MARK: u32 = 0xFFFF_FFFF;
const BINARY_SIGNATURE: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\x00";

fn bad_zip() -> PyErr {
    PyErr::Named("BadZipFile")
}

fn u16_at(d: &[u8], pos: usize) -> Res<u16> {
    d.get(pos..pos + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or_else(bad_zip)
}

fn u32_at(d: &[u8], pos: usize) -> Res<u32> {
    d.get(pos..pos + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(bad_zip)
}

struct Entry {
    name: String,
    flags: u16,
    method: u16,
    csize: usize,
    offset: usize,
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    if data.len() < EOCD_SIZE {
        return None;
    }
    let last = data.len() - EOCD_SIZE;
    let first = last.saturating_sub(MAX_COMMENT);
    (first..=last).rev().find(|&i| data[i..i + 4] == EOCD_SIGNATURE)
}

fn read_entries(data: &[u8], eocd: usize) -> Res<Vec<Entry>> {
    let count = u16_at(data, eocd + 10)? as usize;
    let size_cd = u32_at(data, eocd + 12)? as usize;
    let offset_cd = u32_at(data, eocd + 16)? as usize;
    let concat = eocd.checked_sub(size_cd + offset_cd).ok_or_else(bad_zip)?;
    let mut pos = offset_cd + concat;
    let mut entries = Vec::new();
    for _ in 0..count {
        if u32_at(data, pos)? != CENTRAL_SIGNATURE {
            return Err(bad_zip());
        }
        let (csize, offset) = (u32_at(data, pos + 20)?, u32_at(data, pos + 42)?);
        if csize == ZIP64_MARK || offset == ZIP64_MARK {
            return Err(PyErr::Unsupported);
        }
        let (nlen, elen, clen) = (u16_at(data, pos + 28)? as usize, u16_at(data, pos + 30)? as usize, u16_at(data, pos + 32)? as usize);
        let name = data.get(pos + CENTRAL_HEADER_SIZE..pos + CENTRAL_HEADER_SIZE + nlen).ok_or_else(bad_zip)?;
        entries.push(Entry {
            name: String::from_utf8_lossy(name).into_owned(),
            flags: u16_at(data, pos + 8)?,
            method: u16_at(data, pos + 10)?,
            csize: csize as usize,
            offset: offset as usize + concat,
        });
        pos += CENTRAL_HEADER_SIZE + nlen + elen + clen;
    }
    Ok(entries)
}

fn entry_bytes(data: &[u8], e: &Entry) -> Res<Vec<u8>> {
    if e.flags & FLAG_ENCRYPTED != 0 {
        return Err(PyErr::Unsupported);
    }
    if u32_at(data, e.offset)? != LOCAL_SIGNATURE {
        return Err(bad_zip());
    }
    let (nlen, elen) = (u16_at(data, e.offset + 26)? as usize, u16_at(data, e.offset + 28)? as usize);
    let start = e.offset + LOCAL_HEADER_SIZE + nlen + elen;
    let raw = data.get(start..start + e.csize).ok_or_else(bad_zip)?;
    match e.method {
        METHOD_STORED => Ok(raw.to_vec()),
        METHOD_DEFLATED => inflate_raw(raw).map_err(|()| PyErr::Named("error")),
        _ => Err(PyErr::Unsupported),
    }
}

/// `ZipReader.open`: the named entry or the first `*.dxf` entry.
fn select<'a>(entries: &'a [Entry], name: Option<&str>) -> Res<&'a Entry> {
    match name {
        Some(n) => entries.iter().rev().find(|e| e.name == n).ok_or(PyErr::KeyError),
        None => entries.iter().find(|e| e.name.to_lowercase().ends_with(".dxf")).ok_or(PyErr::Named("OSError")),
    }
}

/// The bytes of the DXF file `ezdxf.readzip(path, name)` would read.
pub fn read_zip_dxf(path: &Path, name: Option<&str>) -> Res<Vec<u8>> {
    let os_error = || PyErr::Named("OSError");
    let data = std::fs::read(path).map_err(|_| os_error())?;
    let eocd = find_eocd(&data).ok_or_else(os_error)?;
    let entries = read_entries(&data, eocd)?;
    let bytes = entry_bytes(&data, select(&entries, name)?)?;
    if bytes.starts_with(BINARY_SIGNATURE) {
        return Err(os_error());
    }
    Ok(bytes)
}

/// `ezdxf.readzip(path, name)`.
pub fn readzip(path: &Path, name: Option<&str>) -> Res<Drawing> {
    Drawing::load(&read_zip_dxf(path, name)?)
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    bit: u32,
}

impl<'a> Bits<'a> {
    fn get(&mut self, n: u32) -> Result<u32, ()> {
        let mut v = 0;
        for i in 0..n {
            let byte = *self.d.get(self.pos).ok_or(())?;
            v |= (((byte >> self.bit) & 1) as u32) << i;
            self.bit += 1;
            if self.bit == 8 {
                self.bit = 0;
                self.pos += 1;
            }
        }
        Ok(v)
    }
}

struct Huff {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

fn build(lengths: &[u8]) -> Huff {
    let mut counts = [0u16; 16];
    for &l in lengths {
        counts[l as usize] += 1;
    }
    counts[0] = 0;
    let mut offs = [0u16; 16];
    for i in 1..16 {
        offs[i] = offs[i - 1] + counts[i - 1];
    }
    let mut symbols = vec![0u16; lengths.len()];
    for (s, &l) in lengths.iter().enumerate() {
        if l != 0 {
            symbols[offs[l as usize] as usize] = s as u16;
            offs[l as usize] += 1;
        }
    }
    Huff { counts, symbols }
}

fn decode(b: &mut Bits, h: &Huff) -> Result<u16, ()> {
    let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
    for len in 1..16 {
        code |= b.get(1)? as i32;
        let count = h.counts[len] as i32;
        if code - count < first {
            return Ok(h.symbols[(index + (code - first)) as usize]);
        }
        index += count;
        first += count;
        first <<= 1;
        code <<= 1;
    }
    Err(())
}

const LBASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DEXT: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

fn codes(b: &mut Bits, out: &mut Vec<u8>, lit: &Huff, dist: &Huff) -> Result<(), ()> {
    loop {
        let s = decode(b, lit)? as usize;
        if s < 256 {
            out.push(s as u8);
        } else if s == 256 {
            return Ok(());
        } else {
            let s = s - 257;
            if s >= 29 {
                return Err(());
            }
            let len = LBASE[s] as usize + b.get(LEXT[s] as u32)? as usize;
            let ds = decode(b, dist)? as usize;
            if ds >= 30 {
                return Err(());
            }
            let d = DBASE[ds] as usize + b.get(DEXT[ds] as u32)? as usize;
            if d > out.len() {
                return Err(());
            }
            for _ in 0..len {
                out.push(out[out.len() - d]);
            }
        }
    }
}

fn inflate_raw(data: &[u8]) -> Result<Vec<u8>, ()> {
    let mut b = Bits { d: data, pos: 0, bit: 0 };
    let mut out = Vec::new();
    loop {
        let last = b.get(1)?;
        match b.get(2)? {
            0 => {
                if b.bit != 0 {
                    b.bit = 0;
                    b.pos += 1;
                }
                if b.pos + 4 > data.len() {
                    return Err(());
                }
                let n = u16::from_le_bytes([data[b.pos], data[b.pos + 1]]);
                let nn = u16::from_le_bytes([data[b.pos + 2], data[b.pos + 3]]);
                if n != !nn {
                    return Err(());
                }
                b.pos += 4;
                let end = b.pos + n as usize;
                if end > data.len() {
                    return Err(());
                }
                out.extend_from_slice(&data[b.pos..end]);
                b.pos = end;
            }
            1 => {
                let mut l = [8u8; 288];
                for x in l.iter_mut().take(256).skip(144) {
                    *x = 9;
                }
                for x in l.iter_mut().take(280).skip(256) {
                    *x = 7;
                }
                codes(&mut b, &mut out, &build(&l), &build(&[5u8; 30]))?;
            }
            2 => {
                let hlit = b.get(5)? as usize + 257;
                let hdist = b.get(5)? as usize + 1;
                let hclen = b.get(4)? as usize + 4;
                const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                let mut cl = [0u8; 19];
                for &o in ORDER.iter().take(hclen) {
                    cl[o] = b.get(3)? as u8;
                }
                let clh = build(&cl);
                let mut lens = Vec::new();
                while lens.len() < hlit + hdist {
                    let s = decode(&mut b, &clh)?;
                    match s {
                        0..=15 => lens.push(s as u8),
                        16 => {
                            let p = *lens.last().ok_or(())?;
                            for _ in 0..3 + b.get(2)? {
                                lens.push(p);
                            }
                        }
                        17 => {
                            for _ in 0..3 + b.get(3)? {
                                lens.push(0);
                            }
                        }
                        _ => {
                            for _ in 0..11 + b.get(7)? {
                                lens.push(0);
                            }
                        }
                    }
                }
                if lens.len() > hlit + hdist {
                    return Err(());
                }
                codes(&mut b, &mut out, &build(&lens[..hlit]), &build(&lens[hlit..]))?;
            }
            _ => return Err(()),
        }
        if last == 1 {
            return Ok(out);
        }
    }
}
