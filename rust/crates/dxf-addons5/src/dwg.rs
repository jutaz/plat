//! Port of `ezdxf.addons.dwg` (R13-R2000 file header, header section, classes
//! section, `DwgDocument.load`) plus `ezdxf.tools.test.parse_hex_dump`.
//!
//! Errors are Python exception type names. `skip_next_if` is `eval()`-ed in
//! Python; here only `<operand> ==|!= <operand>` with int literals and
//! `header['$NAME']` operands is evaluated (all `HEADER_DESCRIPTION` needs).

use dxf_backends::crc::crc8;
use dxf_doc::classes::{ClassesSection, DxfClass};
use dxf_doc::PyVal;
use dxf_tools::binstream::BitStream;
use serde_json::{json, Map, Value};

pub type R<T> = Result<T, &'static str>;

pub const HEADER_DESCRIPTION: &str = include_str!("../data/header_description.txt");

const ACAD_13: &str = "AC1012";
const ACAD_2000: &str = "AC1015";
const ACAD_LATEST: &str = "AC1032";
const SUPPORTED: [&str; 3] = ["AC1012", "AC1014", "AC1015"];
const SENTINEL_SIZE: usize = 16;

const FILE_HEADER_SENTINEL: [u8; 16] =
    [0x95, 0xA0, 0x4E, 0x28, 0x99, 0x82, 0x1A, 0xE5, 0x5E, 0x41, 0xE0, 0x5F, 0x9D, 0x3A, 0x4D, 0x00];
const HEADER_START_SENTINEL: [u8; 16] =
    [0xCF, 0x7B, 0x1F, 0x23, 0xFD, 0xDE, 0x38, 0xA9, 0x5F, 0x7C, 0x68, 0xB8, 0x4E, 0x6D, 0x33, 0x5F];
const HEADER_END_SENTINEL: [u8; 16] =
    [0x30, 0x84, 0xE0, 0xDC, 0x02, 0x21, 0xC7, 0x56, 0xA0, 0x83, 0x97, 0x47, 0xB1, 0x92, 0xCC, 0xA0];
const CLASSES_START_SENTINEL: [u8; 16] =
    [0x8D, 0xA1, 0xC4, 0xB8, 0xC4, 0xA9, 0xF8, 0xC5, 0xC0, 0xDC, 0xF4, 0x5F, 0xE7, 0xCF, 0xB6, 0x8A];
const CLASSES_END_SENTINEL: [u8; 16] =
    [0x72, 0x5E, 0x3B, 0x47, 0x3B, 0x56, 0x07, 0x3A, 0x3F, 0x23, 0x0B, 0xA0, 0x18, 0x30, 0x49, 0x75];

const CODEPAGE_TO_ENCODING: [(i64, &str); 13] = [
    (37, "cp874"),
    (38, "cp932"),
    (39, "gbk"),
    (40, "cp949"),
    (41, "cp950"),
    (28, "cp1250"),
    (29, "cp1251"),
    (30, "cp1252"),
    (32, "cp1253"),
    (33, "cp1254"),
    (34, "cp1255"),
    (35, "cp1256"),
    (36, "cp1257"),
];

/// `encoding_to_codepage` of `ezdxf.tools.codepage` for the encodings above.
fn tocodepage(encoding: &str) -> String {
    let n = match encoding {
        "cp874" => "874",
        "cp932" => "932",
        "gbk" => "936",
        "cp949" => "949",
        "cp950" => "950",
        "cp1250" => "1250",
        "cp1251" => "1251",
        "cp1252" => "1252",
        "cp1253" => "1253",
        "cp1254" => "1254",
        "cp1255" => "1255",
        "cp1256" => "1256",
        "cp1257" => "1257",
        _ => "1252",
    };
    format!("ANSI_{n}")
}

fn release_to_version(r: &str) -> R<&'static str> {
    Ok(match r {
        "R9" => "AC1004",
        "R10" => "AC1006",
        "R12" => "AC1009",
        "R13" => "AC1012",
        "R14" => "AC1014",
        "R2000" => "AC1015",
        "R2004" => "AC1018",
        "R2007" => "AC1021",
        "R2010" => "AC1024",
        "R2013" => "AC1027",
        "R2018" => "AC1032",
        _ => return Err("KeyError"),
    })
}

fn slice(data: &[u8], start: usize, end: usize) -> &[u8] {
    let end = end.min(data.len());
    let start = start.min(end);
    &data[start..end]
}

fn unpack_u32(data: &[u8], at: usize) -> R<u32> {
    let b = data.get(at..at.checked_add(4).ok_or("error")?).ok_or("error")?;
    Ok(u32::from_le_bytes(b.try_into().unwrap()))
}

fn unpack_u16(data: &[u8], at: usize) -> R<u16> {
    let b = data.get(at..at.checked_add(2).ok_or("error")?).ok_or("error")?;
    Ok(u16::from_le_bytes(b.try_into().unwrap()))
}

// ---------------------------------------------------------------------------
// header description commands
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Ver(String, String),
    SkipBits(String),
    SkipNextIf(String),
    Var(String, String),
}

fn min_max_versions(version: &str) -> R<(String, String)> {
    let mut min = ACAD_13.to_string();
    let mut max = ACAD_LATEST.to_string();
    if version == "all" {
        return Ok((min, max));
    }
    let parts: Vec<&str> = version.split('-').collect();
    if parts.len() > 1 {
        min = release_to_version(parts[0].trim())?.to_string();
        max = release_to_version(parts[1].trim())?.to_string();
        return Ok((min, max));
    }
    let v = parts[0].trim();
    let last = v.chars().last().ok_or("IndexError")?;
    if last == '+' {
        min = release_to_version(&v[..v.len() - 1])?.to_string();
    } else {
        min = release_to_version(v)?.to_string();
        max = min.clone();
    }
    Ok((min, max))
}

pub fn load_commands(desc: &str) -> R<Vec<Cmd>> {
    let mut commands = Vec::new();
    for line in desc.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() != 2 {
            return Err("ValueError");
        }
        let command = parts[0].trim();
        let param = parts[1].split('#').next().unwrap_or("").trim();
        if command == "ver" {
            let (a, b) = min_max_versions(param)?;
            commands.push(Cmd::Ver(a, b));
        } else if command == "skip_bits" {
            commands.push(Cmd::SkipBits(param.to_string()));
        } else if command == "skip_next_if" {
            commands.push(Cmd::SkipNextIf(param.to_string()));
        } else if command.chars().next().ok_or("IndexError")? == '$' {
            commands.push(Cmd::Var(command.to_string(), param.to_string()));
        } else {
            return Err("ValueError");
        }
    }
    Ok(commands)
}

pub fn commands_json(cmds: &[Cmd]) -> Value {
    Value::Array(
        cmds.iter()
            .map(|c| match c {
                Cmd::Ver(a, b) => json!(["ver", [a, b]]),
                Cmd::SkipBits(p) => json!(["skip_bits", p]),
                Cmd::SkipNextIf(p) => json!(["skip_next_if", p]),
                Cmd::Var(n, c) => json!(["var", [n, c]]),
            })
            .collect(),
    )
}

fn float_json(f: f64) -> Value {
    if f.is_nan() {
        json!("nan")
    } else if f.is_infinite() {
        json!(if f > 0.0 { "inf" } else { "-inf" })
    } else {
        json!(f)
    }
}

/// `"%X" % handle` of `BitStream.read_handle(0)` with Python integer range.
fn read_hex_handle(bs: &mut BitStream) -> R<String> {
    let err = |e: dxf_tools::binstream::StreamError| e.name();
    let code = bs.read_bits(4).map_err(err)?;
    let length = bs.read_bits(4).map_err(err)?;
    let value: i128 = if code == 6 {
        1
    } else if code == 8 {
        -1
    } else {
        let mut data = [0u8; 8];
        for i in 0..length {
            if i >= 8 {
                return Err("IndexError");
            }
            data[i as usize] = bs.read_unsigned_byte().map_err(err)? as u8;
        }
        let offset = u64::from_le_bytes(data) as i128;
        if code < 6 {
            offset
        } else if code == 10 {
            offset
        } else if code == 12 {
            -offset
        } else {
            0
        }
    };
    Ok(if value < 0 { format!("-{:X}", -value) } else { format!("{value:X}") })
}

fn read_code(bs: &mut BitStream, code: &str) -> R<Value> {
    if code == "H" {
        return Ok(Value::String(read_hex_handle(bs)?));
    }
    use dxf_tools::binstream::CodeValue;
    let v = bs.read_code(code).map_err(|e| e.name())?;
    Ok(match (code, v) {
        (_, CodeValue::Int(i)) => json!(i),
        (_, CodeValue::Ints(v)) => json!(v[0]),
        (_, CodeValue::Str(s)) => json!(s),
        ("BD" | "RD", CodeValue::Floats(f)) => float_json(f[0]),
        (_, CodeValue::Floats(f)) => Value::Array(f.into_iter().map(float_json).collect()),
    })
}

/// Insertion-ordered dict with Python overwrite semantics.
#[derive(Default)]
pub struct Vars(pub Vec<(String, Value)>);

impl Vars {
    fn set(&mut self, k: &str, v: Value) {
        match self.0.iter_mut().find(|(n, _)| n == k) {
            Some(e) => e.1 = v,
            None => self.0.push((k.to_string(), v)),
        }
    }

    fn get(&self, k: &str) -> Option<&Value> {
        self.0.iter().find(|(n, _)| n == k).map(|e| &e.1)
    }

    pub fn json(&self) -> Value {
        Value::Array(self.0.iter().map(|(k, v)| json!([k, v])).collect())
    }
}

fn operand(s: &str, hdr: &Vars) -> R<Value> {
    let s = s.trim();
    if let Ok(i) = s.parse::<i64>() {
        return Ok(json!(i));
    }
    let inner = s.strip_prefix("header[").and_then(|r| r.strip_suffix(']')).ok_or("Unsupported")?;
    let key = inner
        .strip_prefix('\'')
        .and_then(|r| r.strip_suffix('\''))
        .or_else(|| inner.strip_prefix('"').and_then(|r| r.strip_suffix('"')))
        .ok_or("Unsupported")?;
    hdr.get(key).cloned().ok_or("KeyError")
}

fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

fn eval_predicate(expr: &str, hdr: &Vars) -> R<bool> {
    let (pos, negate) = match (expr.find("!="), expr.find("==")) {
        (Some(p), _) => (p, true),
        (None, Some(p)) => (p, false),
        _ => return Err("Unsupported"),
    };
    let a = operand(&expr[..pos], hdr)?;
    let b = operand(&expr[pos + 2..], hdr)?;
    Ok(values_equal(&a, &b) != negate)
}

pub fn parse_bitstream(bs: &mut BitStream, commands: &[Cmd]) -> R<Vars> {
    let version = bs.dxfversion.clone();
    let mut min_ver = ACAD_13.to_string();
    let mut max_ver = ACAD_LATEST.to_string();
    let mut hdr = Vars::default();
    let mut skip_next = false;
    for cmd in commands {
        if skip_next {
            skip_next = false;
            continue;
        }
        match cmd {
            Cmd::Ver(a, b) => {
                min_ver = a.clone();
                max_ver = b.clone();
            }
            Cmd::SkipBits(p) => bs.skip(p.trim().parse::<i64>().map_err(|_| "ValueError")?),
            Cmd::SkipNextIf(p) => skip_next = eval_predicate(p, &hdr)?,
            Cmd::Var(name, code) => {
                if min_ver <= version && version <= max_ver {
                    let v = read_code(bs, code)?;
                    hdr.set(name, v);
                }
            }
        }
    }
    Ok(hdr)
}

pub fn parse_header(bs: &mut BitStream) -> R<Vars> {
    let commands = load_commands(HEADER_DESCRIPTION)?;
    parse_bitstream(bs, &commands)
}

// ---------------------------------------------------------------------------
// file header
// ---------------------------------------------------------------------------

pub struct FileHeader {
    pub version: String,
    pub encoding: &'static str,
    pub maintenance_release_version: u8,
    pub sections: Vec<(i64, (u32, u32))>,
}

impl FileHeader {
    pub fn new(data: &[u8], crc_check: bool) -> R<FileHeader> {
        if data.len() < 6 {
            return Err("DwgVersionError");
        }
        let ver = dxf_codec::codepage::decode_utf8_ignore(&data[..6]);
        if !SUPPORTED.contains(&ver.as_str()) {
            return Err("DwgVersionError");
        }
        let codepage = unpack_u16(data, 0x13)? as i16 as i64;
        let encoding = CODEPAGE_TO_ENCODING
            .iter()
            .find(|(c, _)| *c == codepage)
            .map(|(_, e)| *e)
            .unwrap_or("cp1252");
        let maint = *data.get(0xB).ok_or("IndexError")?;
        let mut fh = FileHeader { version: ver, encoding, maintenance_release_version: maint, sections: vec![] };
        debug_assert!(fh.version.as_str() <= ACAD_2000);
        fh.r2000_header(data, crc_check)?;
        Ok(fh)
    }

    fn r2000_header(&mut self, data: &[u8], crc_check: bool) -> R<()> {
        let mut index = 0x15usize;
        let count = unpack_u32(data, index)?;
        index += 4;
        for _ in 0..count {
            let rec = data.get(index..index + 9).ok_or("error")?;
            let num = rec[0] as i64;
            let seeker = u32::from_le_bytes(rec[1..5].try_into().unwrap());
            let size = u32::from_le_bytes(rec[5..9].try_into().unwrap());
            index += 9;
            match self.sections.iter_mut().find(|(n, _)| *n == num) {
                Some(e) => e.1 = (seeker, size),
                None => self.sections.push((num, (seeker, size))),
            }
        }
        if crc_check {
            let magic: i64 = match self.sections.len() {
                3 => 0xA598,
                4 => 0x8101,
                5 => 0x3CC4,
                6 => 0x8461,
                _ => return Err("KeyError"),
            };
            let check = crc8(&data[..index], 0) ^ magic;
            let crc = unpack_u16(data, index)? as i64;
            if crc != check {
                return Err("CRCError");
            }
        }
        index += 2;
        if slice(data, index, index + SENTINEL_SIZE) != FILE_HEADER_SENTINEL {
            return Err("DwgCorruptedFileHeader");
        }
        Ok(())
    }

    fn section(&self, id: i64) -> R<(usize, usize)> {
        let (s, z) = self.sections.iter().find(|(n, _)| *n == id).map(|e| e.1).ok_or("KeyError")?;
        Ok((s as usize, z as usize))
    }

    pub fn json(&self) -> Value {
        json!({
            "version": self.version,
            "encoding": self.encoding,
            "maint": self.maintenance_release_version,
            "sections": self.sections.iter().map(|(k, (s, z))| json!([k, [s, z]])).collect::<Vec<_>>(),
        })
    }
}

// ---------------------------------------------------------------------------
// sections
// ---------------------------------------------------------------------------

/// `DwgDocument.__init__` creates a `Drawing(dxfversion=...)`, which only accepts AC1015 of the DWG versions.
pub fn document_specs(data: &[u8], crc_check: bool) -> R<FileHeader> {
    let specs = FileHeader::new(data, crc_check)?;
    if specs.version != "AC1015" {
        return Err("DXFVersionError");
    }
    Ok(specs)
}

pub fn load_header_vars(specs: &FileHeader, data: &[u8], crc_check: bool) -> R<Vars> {
    let (seeker, size) = specs.section(0)?;
    let data = slice(data, seeker, seeker + size);
    if slice(data, 0, 16) != HEADER_START_SENTINEL {
        return Err("DwgCorruptedHeaderSection");
    }
    let mut index = 16usize;
    let size = unpack_u32(data, index)? as usize;
    index += 4;
    let mut bs = BitStream::new(slice(data, index, index + size).to_vec(), &specs.version, specs.encoding);
    let hdr_vars = parse_header(&mut bs)?;
    index += size;
    if crc_check {
        let check = unpack_u16(data, index)? as i64;
        let end = data.len().saturating_sub(18);
        let crc = crc8(slice(data, 16, end), 0xC0C1);
        if check != crc {
            return Err("CRCError");
        }
    }
    let tail = &data[data.len().saturating_sub(16)..];
    if tail != HEADER_END_SENTINEL {
        return Err("DwgCorruptedHeaderSection");
    }
    Ok(hdr_vars)
}

pub fn class_json(c: &DxfClass) -> Value {
    let mut m = Map::new();
    for (k, v) in c.existing() {
        m.insert(
            k.to_string(),
            match v {
                PyVal::Int(i) => json!(i),
                PyVal::Str(s) => json!(s),
                _ => Value::Null,
            },
        );
    }
    Value::Object(m)
}

pub fn load_classes(specs: &FileHeader, data: &[u8]) -> R<Vec<(i64, DxfClass)>> {
    let (seeker, size) = specs.section(1)?;
    let data = slice(data, seeker, seeker + size);
    if slice(data, 0, SENTINEL_SIZE) != CLASSES_START_SENTINEL {
        return Err("DwgCorruptedClassesSection");
    }
    let err = |e: dxf_tools::binstream::StreamError| e.name();
    let mut bs = BitStream::new(data[SENTINEL_SIZE..].to_vec(), &specs.version, specs.encoding);
    let class_data_size = bs.read_unsigned_long().map_err(err)? as usize;
    let end_sentinel_index = SENTINEL_SIZE + 6 + class_data_size;
    let end_bit_index = ((3 + class_data_size) << 3) as i64;
    let mut out = Vec::new();
    while bs.bit_index < end_bit_index {
        let num = bs.read_bit_short(1).map_err(err)?[0];
        let flags = bs.read_bit_short(1).map_err(err)?[0];
        let app_name = bs.read_text().map_err(err)?;
        let cpp = bs.read_text().map_err(err)?;
        let name = bs.read_text().map_err(err)?;
        let proxy = bs.read_bit().map_err(err)?;
        let is_entity = (bs.read_bit_short(1).map_err(err)?[0] == 0x1F2) as i64;
        let attribs = vec![
            ("flags".to_string(), PyVal::Int(flags)),
            ("app_name".to_string(), PyVal::Str(app_name)),
            ("cpp_class_name".to_string(), PyVal::Str(cpp)),
            ("name".to_string(), PyVal::Str(name)),
            ("was_a_proxy".to_string(), PyVal::Int(proxy)),
            ("is_an_entity".to_string(), PyVal::Int(is_entity)),
        ];
        out.push((num, DxfClass::from_attribs(&attribs).map_err(|_| "DXFAttributeError")?));
    }
    if slice(data, end_sentinel_index, end_sentinel_index + SENTINEL_SIZE) != CLASSES_END_SENTINEL {
        return Err("DwgCorruptedClassesSection");
    }
    Ok(out)
}

pub fn classes_json(list: &[(i64, DxfClass)]) -> Value {
    Value::Array(list.iter().map(|(n, c)| json!([n, class_json(c)])).collect())
}

/// `DwgDocument(data, crc_check).load()` reduced to its observable state.
pub fn load(data: &[u8], crc_check: bool) -> R<Value> {
    let specs = document_specs(data, crc_check)?;
    load_header_vars(&specs, data, crc_check)?;
    let classes = load_classes(&specs, data)?;
    let mut registry = ClassesSection::new(None);
    let mut types: Vec<(i64, String)> = Vec::new();
    for (num, class) in classes {
        let name = match class.get("name") {
            Some(PyVal::Str(s)) => s.clone(),
            _ => String::new(),
        };
        registry.register([class]);
        match types.iter_mut().find(|(n, _)| *n == num) {
            Some(e) => e.1 = name,
            None => types.push((num, name)),
        }
    }
    Ok(json!({
        "object_types": types.iter().map(|(n, s)| json!([n, s])).collect::<Vec<_>>(),
        "classes": registry.iter().map(class_json).collect::<Vec<_>>(),
        "acadver": specs.version,
        "maint": specs.maintenance_release_version,
        "codepage": tocodepage(specs.encoding),
        "encoding": specs.encoding,
    }))
}

// ---------------------------------------------------------------------------
// ezdxf.tools.test.parse_hex_dump
// ---------------------------------------------------------------------------

/// `int(s, 16)` for a token without surrounding spaces.
fn py_int16(s: &str) -> R<i128> {
    let t = s.trim();
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    if t.is_empty() || t.starts_with('_') || t.ends_with('_') || t.contains("__") {
        return Err("ValueError");
    }
    let mut v: i128 = 0;
    for c in t.chars().filter(|c| *c != '_') {
        let d = c.to_digit(16).ok_or("ValueError")? as i128;
        v = v.saturating_mul(16).saturating_add(d);
    }
    Ok(if neg { -v } else { v })
}

pub fn parse_hex_dump(txt: &str) -> R<Vec<u8>> {
    let mut b: Vec<u8> = Vec::new();
    for line in txt.split('\n') {
        if line.is_empty() {
            continue;
        }
        let data = line.trim().split(' ').map(py_int16).collect::<R<Vec<_>>>()?;
        if data[0] != b.len() as i128 {
            return Err("AssertionError");
        }
        for v in &data[1..] {
            if !(0..256).contains(v) {
                return Err("ValueError");
            }
        }
        b.extend(data[1..].iter().map(|v| *v as u8));
    }
    Ok(b)
}
