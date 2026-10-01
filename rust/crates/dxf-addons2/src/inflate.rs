//! Minimal zlib: inflate (stored/fixed/dynamic) + stored-block deflate.

pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

pub fn zlib_compress_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    if data.is_empty() {
        out.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    }
    let chunks: Vec<&[u8]> = data.chunks(65535).collect();
    for (i, c) in chunks.iter().enumerate() {
        out.push(if i + 1 == chunks.len() { 1 } else { 0 });
        let n = c.len() as u16;
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&(!n).to_le_bytes());
        out.extend_from_slice(c);
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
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

/// Python `zlib.decompress` equivalent; any failure maps to `Err(())`.
pub fn zlib_decompress(data: &[u8]) -> Result<Vec<u8>, ()> {
    if data.len() < 2 {
        return Err(());
    }
    if data[0] & 0x0f != 8 || (data[0] as u32 * 256 + data[1] as u32) % 31 != 0 || data[0] >> 4 > 7 || data[1] & 0x20 != 0 {
        return Err(());
    }
    let mut b = Bits { d: data, pos: 2, bit: 0 };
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
            break;
        }
    }
    if b.bit != 0 {
        b.pos += 1;
    }
    if b.pos + 4 > data.len() {
        return Err(());
    }
    let want = u32::from_be_bytes([data[b.pos], data[b.pos + 1], data[b.pos + 2], data[b.pos + 3]]);
    if want != adler32(&out) {
        return Err(());
    }
    Ok(out)
}
