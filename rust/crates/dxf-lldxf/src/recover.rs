//! `ezdxf.recover`: tolerant tag loaders, tag compiler and the `Recover` tool
//! (section rebuilding, table rebuilding, root dictionary recovery, entity
//! structure checks), everything up to the `Drawing` construction.
//!
//! Raw loader tags carry `bytes` values; they cross the JSON bridge as latin-1
//! strings (one char per byte). Compiled tags are `(code, Value)` where a list
//! value is a `DXFVertex` and `{"bin": HEX}` a `DXFBinaryTag`.
//!
//! Divergences (not representable through the bridge): integers beyond `i64`
//! (Python bigints), `errors="surrogateescape"` (lone surrogates; decodes like
//! `replace` here) and CJK code page tables of `encoding_rs` vs Python codecs.

use crate::util::*;
use dxf_codec::codepage;
use dxf_codec::pynum::{is_py_space, py_float_parse, py_float_repr, py_int_parse};
use dxf_codec::tag::{code_kind, is_binary_data, is_point_code, CodeKind, DxfBinaryTag, DxfTag, DxfVertex, TagValue};
use dxf_codec::text::CompiledItem;
use dxf_codec::validate::validate_entity;
use serde_json::{json, Value};

type RawTag = (i64, Vec<u8>);
type Tag = (i64, Value);
type Msgs = Vec<(i64, String)>;
type Entity = Vec<Tag>;
type SectionDict = Vec<(String, Vec<Entity>)>;

const STRUCTURE_ERROR: &str = "DXFStructureError";
const UNICODE_ERROR: &str = "UnicodeDecodeError";
const DXF12: &str = "AC1009";
const DXF2007: &str = "AC1021";
const DEFAULT_ENCODING: &str = "cp1252";
const MAX_GROUP_CODE: i64 = 1071;

const MISSING_SECTION_TAG: i64 = 5;
const MISSING_SECTION_NAME_TAG: i64 = 6;
const MISSING_ENDSEC_TAG: i64 = 7;
const FOUND_TAG_OUTSIDE_SECTION: i64 = 8;
const REMOVED_UNSUPPORTED_SECTION: i64 = 9;
const REMOVED_UNSUPPORTED_TABLE: i64 = 10;
const MISPLACED_ROOT_DICT: i64 = 14;
const DECODING_ERROR: i64 = 111;
const INVALID_INTEGER_VALUE: i64 = 116;
const INVALID_FLOATING_POINT_VALUE: i64 = 117;

const MANAGED_SECTIONS: [&str; 7] = ["HEADER", "CLASSES", "TABLES", "BLOCKS", "ENTITIES", "OBJECTS", "ACDSDATA"];
const EXCLUDE_STRUCTURE_CHECK: [&str; 7] = ["SECTION", "ENDSEC", "EOF", "TABLE", "ENDTAB", "ENDBLK", "SEQEND"];
const TABLE_NAMES_ACAD_ORDER: [&str; 9] =
    ["VPORT", "LTYPE", "LAYER", "STYLE", "VIEW", "UCS", "APPID", "DIMSTYLE", "BLOCK_RECORD"];

/// First code point of every Unicode `Nd` block (each a run of ten digits).
const ND_STARTS: [u32; 76] = [
    0x30, 0x660, 0x6F0, 0x7C0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66, 0xDE6, 0xE50, 0xED0,
    0xF20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80, 0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620,
    0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0, 0xFF10, 0x104A0, 0x10D30, 0x10D40, 0x11066, 0x110F0, 0x11136,
    0x111D0, 0x112F0, 0x11450, 0x114D0, 0x11650, 0x116C0, 0x116D0, 0x116DA, 0x11730, 0x118E0, 0x11950, 0x11BF0,
    0x11C50, 0x11D50, 0x11DA0, 0x11F50, 0x16130, 0x16A60, 0x16AC0, 0x16B50, 0x16D70, 0x1CCF0, 0x1D7CE, 0x1D7D8,
    0x1D7E2, 0x1D7EC, 0x1D7F6, 0x1E140, 0x1E2F0, 0x1E4F0, 0x1E5F1, 0x1E950, 0x1FBF0,
];

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "bytes_loader" => run_loader(a, "bytes"),
        "synced_bytes_loader" => run_loader(a, "synced"),
        "detect_encoding" => detect_encoding_case(a),
        "detect_dxf_version" => tags_of(&a[0]).map(|t| Value::from(detect_dxf_version(&t))),
        "search_int" => text(&a[0]).and_then(|s| search_int(&s.chars().collect::<Vec<_>>(), false)).map(Value::from),
        "search_int_bytes" => bytes_arg(&a[0]).and_then(|b| search_int(&latin1_chars(&b), true)).map(Value::from),
        "search_float" => text(&a[0]).and_then(search_float_str).map(Value::from),
        "search_float_bytes" => bytes_arg(&a[0]).and_then(|b| search_float_bytes(&b)).map(Value::from),
        "byte_tag_compiler" => compiler_case(a),
        "safe_tag_loader" => safe_loader_case(a),
        "rebuild_sections" => rebuild_sections_case(&a[0]),
        "load_section_dict" => load_section_dict_case(&a[0]),
        "rebuild_tables" => rebuild_tables_case(&a[0], &a[1]),
        "recover_rootdict" => recover_rootdict_case(&a[0]),
        "check_entities" => check_entities_case(&a[0], &a[1]),
        "recover" => recover_case(a),
        _ => return None,
    })
}

// ---------------------------------------------------------------- bridge helpers

fn bytes_arg(v: &Value) -> Result<Vec<u8>, String> {
    text(v)?
        .chars()
        .map(|c| u8::try_from(c as u32).map_err(|_| "TypeError".to_string()))
        .collect()
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|x| *x as char).collect()
}

fn latin1_chars(b: &[u8]) -> Vec<char> {
    b.iter().map(|x| *x as char).collect()
}

fn tags_of(v: &Value) -> Result<Vec<Tag>, String> {
    arr(v)?
        .iter()
        .map(|t| {
            let p = arr(t)?;
            if p.len() != 2 {
                return fail("ValueError");
            }
            Ok((int(&p[0])?, p[1].clone()))
        })
        .collect()
}

fn entities_of(v: &Value) -> Result<Vec<Entity>, String> {
    arr(v)?.iter().map(tags_of).collect()
}

fn tags_json(tags: &[Tag]) -> Value {
    Value::Array(tags.iter().map(|(c, v)| pair(*c, v.clone())).collect())
}

fn entities_json(e: &[Entity]) -> Value {
    Value::Array(e.iter().map(|t| tags_json(t)).collect())
}

fn msgs_json(m: &Msgs) -> Value {
    Value::Array(m.iter().map(|(c, s)| pair(*c, Value::from(s.as_str()))).collect())
}

fn section_dict_json(d: &SectionDict) -> Value {
    Value::Array(d.iter().map(|(n, e)| json!([n, entities_json(e)])).collect())
}

fn raw_json(raw: &[RawTag]) -> Value {
    Value::Array(raw.iter().map(|(c, v)| pair(*c, Value::from(latin1(v)))).collect())
}

fn raw_of(v: &Value) -> Result<Vec<RawTag>, String> {
    arr(v)?
        .iter()
        .map(|t| {
            let p = arr(t)?;
            Ok((int(&p[0])?, bytes_arg(&p[1])?))
        })
        .collect()
}

// ---------------------------------------------------------------- number parsing

fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

fn strip_ascii(b: &[u8]) -> &[u8] {
    let start = b.iter().position(|x| !is_ascii_ws(*x)).unwrap_or(b.len());
    let end = b.iter().rposition(|x| !is_ascii_ws(*x)).map_or(start, |i| i + 1);
    &b[start..end]
}

/// ASCII-only text of a bytes number after `bytes` style whitespace stripping.
fn bytes_number_text(b: &[u8]) -> Option<&str> {
    let s = strip_ascii(b);
    let (first, last) = (*s.first()?, *s.last()?);
    if !s.is_ascii() || is_py_space(first as char) || is_py_space(last as char) {
        return None;
    }
    std::str::from_utf8(s).ok()
}

/// `int(bytes)`
fn py_int_bytes(b: &[u8]) -> Option<i64> {
    py_int_parse(bytes_number_text(b)?)
}

/// `float(bytes)`
fn py_float_bytes(b: &[u8]) -> Option<f64> {
    py_float_parse(bytes_number_text(b)?)
}

pub fn digit_val(c: char, ascii: bool) -> Option<u32> {
    if c.is_ascii_digit() {
        return Some(c as u32 - '0' as u32);
    }
    if ascii || c.is_ascii() {
        return None;
    }
    ND_STARTS.iter().find(|s| (**s..**s + 10).contains(&(c as u32))).map(|s| c as u32 - s)
}

/// Leftmost start of `[+-]?\d+`.
fn number_start(cs: &[char], ascii: bool) -> Option<usize> {
    (0..cs.len()).find(|&i| {
        digit_val(cs[i], ascii).is_some()
            || (matches!(cs[i], '+' | '-') && cs.get(i + 1).is_some_and(|c| digit_val(*c, ascii).is_some()))
    })
}

fn digits_end(cs: &[char], mut i: usize, ascii: bool) -> usize {
    while cs.get(i).is_some_and(|c| digit_val(*c, ascii).is_some()) {
        i += 1;
    }
    i
}

fn ascii_text(cs: &[char], ascii: bool) -> String {
    cs.iter()
        .map(|c| digit_val(*c, ascii).map_or(*c, |d| char::from_digit(d, 10).expect("digit")))
        .collect()
}

/// `_search_int`; a string without any digit fails in `int()` with ValueError.
fn search_int(cs: &[char], ascii: bool) -> Result<i64, String> {
    let Some(start) = number_start(cs, ascii) else {
        return fail("ValueError");
    };
    let sign = usize::from(matches!(cs[start], '+' | '-'));
    let end = digits_end(cs, start + sign, ascii);
    ascii_text(&cs[start..end], ascii).parse::<i64>().map_err(|_| "OverflowError".to_string())
}

/// `_search_float` core; `None` when the regex does not match at all.
/// The oracle pattern has `(:?...)` groups (a stray optional colon), so a
/// match like `1:.5` is found and then rejected by `float()`.
fn search_float_core(cs: &[char], ascii: bool) -> Option<Result<f64, String>> {
    let start = number_start(cs, ascii)?;
    let sign = usize::from(matches!(cs[start], '+' | '-'));
    let mut p = digits_end(cs, start + sign, ascii);

    let mut q = p;
    if cs.get(q) == Some(&':') {
        q += 1;
    }
    if cs.get(q) == Some(&'.') {
        p = digits_end(cs, q + 1, ascii);
    }

    let mut q = p;
    if cs.get(q) == Some(&':') {
        q += 1;
    }
    if matches!(cs.get(q), Some('e' | 'E')) {
        q += 1;
        if matches!(cs.get(q), Some('+' | '-')) {
            q += 1;
        }
        if cs.get(q).is_some_and(|c| digit_val(*c, ascii).is_some()) {
            p = digits_end(cs, q, ascii);
        }
    }

    let m = ascii_text(&cs[start..p], ascii);
    if m.contains(':') {
        return Some(fail("ValueError"));
    }
    Some(py_float_parse(&m).ok_or_else(|| "ValueError".to_string()))
}

fn search_float_str(s: &str) -> Result<f64, String> {
    let cs: Vec<char> = s.chars().collect();
    match search_float_core(&cs, false) {
        Some(r) => r,
        None => py_float_parse(s).ok_or_else(|| "ValueError".to_string()),
    }
}

fn search_float_bytes(b: &[u8]) -> Result<f64, String> {
    match search_float_core(&latin1_chars(b), true) {
        Some(r) => r,
        None => py_float_bytes(b).ok_or_else(|| "ValueError".to_string()),
    }
}

// ---------------------------------------------------------------- decoding

#[derive(Debug, PartialEq)]
enum DecErr {
    Unicode,
    Lookup,
}

impl DecErr {
    fn name(&self) -> String {
        match self {
            Self::Unicode => UNICODE_ERROR.to_string(),
            Self::Lookup => "LookupError".to_string(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Handler {
    Ignore,
    Replace,
}

fn handler(errors: &str) -> Result<Handler, DecErr> {
    match errors {
        "ignore" => Ok(Handler::Ignore),
        "replace" | "surrogateescape" => Ok(Handler::Replace),
        "strict" => Err(DecErr::Unicode),
        _ => Err(DecErr::Lookup),
    }
}

/// Bytes Python's single byte code pages leave undefined.
fn undefined_bytes(enc: &str) -> Option<&'static [u8]> {
    Some(match enc {
        "cp874" => &[
            0x81, 0x82, 0x83, 0x84, 0x86, 0x87, 0x88, 0x89, 0x8A, 0x8B, 0x8C, 0x8D, 0x8E, 0x8F, 0x90, 0x98, 0x99, 0x9A,
            0x9B, 0x9C, 0x9D, 0x9E, 0x9F, 0xDB, 0xDC, 0xDD, 0xDE, 0xFC, 0xFD, 0xFE, 0xFF,
        ],
        "cp1250" => &[0x81, 0x83, 0x88, 0x90, 0x98],
        "cp1251" => &[0x98],
        "cp1252" => &[0x81, 0x8D, 0x8F, 0x90, 0x9D],
        "cp1253" => &[
            0x81, 0x88, 0x8A, 0x8C, 0x8D, 0x8E, 0x8F, 0x90, 0x98, 0x9A, 0x9C, 0x9D, 0x9E, 0x9F, 0xAA, 0xD2, 0xFF,
        ],
        "cp1254" => &[0x81, 0x8D, 0x8E, 0x8F, 0x90, 0x9D, 0x9E],
        "cp1255" => &[
            0x81, 0x8A, 0x8C, 0x8D, 0x8E, 0x8F, 0x90, 0x9A, 0x9C, 0x9D, 0x9E, 0x9F, 0xCA, 0xD9, 0xDA, 0xDB, 0xDC, 0xDD,
            0xDE, 0xDF, 0xFB, 0xFC, 0xFF,
        ],
        "cp1256" => &[],
        "cp1257" => &[0x81, 0x83, 0x88, 0x8A, 0x8C, 0x90, 0x98, 0x9A, 0x9C, 0x9F, 0xA1, 0xA5],
        "cp1258" => &[0x81, 0x8A, 0x8D, 0x8E, 0x8F, 0x90, 0x9A, 0x9D, 0x9E],
        _ => return None,
    })
}

/// `bytes.decode(encoding, errors)`.
fn decode_bytes(b: &[u8], enc: &str, errors: &str) -> Result<String, DecErr> {
    if matches!(enc, "utf8" | "utf-8") {
        return match std::str::from_utf8(b) {
            Ok(s) => Ok(s.to_string()),
            Err(_) => match handler(errors)? {
                Handler::Ignore => Ok(codepage::decode_utf8_ignore(b)),
                Handler::Replace => Ok(String::from_utf8_lossy(b).into_owned()),
            },
        };
    }
    if let Some(undefined) = undefined_bytes(enc) {
        if !b.iter().any(|x| undefined.contains(x)) {
            return Ok(codepage::decode(b, enc));
        }
        let h = handler(errors)?;
        let mut out = String::new();
        for x in b {
            if !undefined.contains(x) {
                out.push_str(&codepage::decode(&[*x], enc));
            } else if h == Handler::Replace {
                out.push('\u{FFFD}');
            }
        }
        return Ok(out);
    }
    if matches!(enc, "cp932" | "gbk" | "cp949" | "cp950") {
        let s = codepage::decode(b, enc);
        if !s.contains('\u{FFFD}') {
            return Ok(s);
        }
        return match handler(errors)? {
            Handler::Replace => Ok(s),
            Handler::Ignore => Ok(s.replace('\u{FFFD}', "")),
        };
    }
    Err(DecErr::Lookup)
}

// ---------------------------------------------------------------- loaders

fn read_lines(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    data.split_inclusive(|b| *b == b'\n')
}

fn rstrip_crlf(b: &[u8]) -> &[u8] {
    let end = b.iter().rposition(|x| *x != b'\r' && *x != b'\n').map_or(0, |i| i + 1);
    &b[..end]
}

/// Tags yielded before the loader raised (if it did).
type Loaded = (Vec<RawTag>, Option<String>);

fn bytes_loader(data: &[u8]) -> Loaded {
    let mut out = Vec::new();
    let mut lines = read_lines(data);
    loop {
        let Some(code_line) = lines.next() else {
            return (out, None);
        };
        let code = match py_int_bytes(code_line) {
            Some(c) => c,
            None => match search_int(&latin1_chars(code_line), true) {
                Ok(c) => c,
                Err(_) => return (out, Some(STRUCTURE_ERROR.to_string())),
            },
        };
        let Some(value_line) = lines.next() else {
            return (out, None);
        };
        let value = rstrip_crlf(value_line);
        let eof = code == 0 && value == b"EOF";
        if code != 999 {
            out.push((code, value.to_vec()));
        }
        if eof {
            return (out, None);
        }
    }
}

fn synced_bytes_loader(data: &[u8]) -> Loaded {
    let mut out = Vec::new();
    let mut lines = read_lines(data);
    loop {
        let code = loop {
            let Some(code_line) = lines.next() else {
                return (out, None);
            };
            if let Ok(c) = search_int(&latin1_chars(code_line), true) {
                if (0..=MAX_GROUP_CODE).contains(&c) {
                    break c;
                }
            }
        };
        let Some(value_line) = lines.next() else {
            return (out, None);
        };
        if code != 999 {
            out.push((code, rstrip_crlf(value_line).to_vec()));
        }
    }
}

fn load_raw(data: &[u8], loader: &str) -> Result<Loaded, String> {
    match loader {
        "bytes" => Ok(bytes_loader(data)),
        "synced" => Ok(synced_bytes_loader(data)),
        _ => fail("TypeError"),
    }
}

fn run_loader(a: &[Value], loader: &str) -> R {
    let (raw, err) = load_raw(&bytes_arg(&a[0])?, loader)?;
    match err {
        Some(e) => Err(e),
        None => Ok(raw_json(&raw)),
    }
}

// ---------------------------------------------------------------- detect_encoding

/// Decoded header value, `value.decode("cp1252")` (strict).
fn header_text(value: &[u8]) -> Result<String, String> {
    decode_bytes(value, DEFAULT_ENCODING, "strict").map_err(|e| e.name())
}

/// `Some(encoding)` where the oracle returns before the stream ends.
fn detect_encoding_early(tags: &[RawTag]) -> Result<Option<String>, String> {
    #[derive(PartialEq)]
    enum Next {
        None,
        CodePage,
        AcadVer,
    }
    let mut encoding: Option<&'static str> = None;
    let mut dxfversion: Option<String> = None;
    let mut next = Next::None;
    for (code, value) in tags {
        if *code == 9 {
            if value == b"$DWGCODEPAGE" {
                next = Next::CodePage;
            } else if value == b"$ACADVER" {
                next = Next::AcadVer;
            }
        } else if *code == 3 && next == Next::CodePage {
            encoding = Some(codepage::to_encoding(&header_text(value)?));
            next = Next::None;
        } else if *code == 1 && next == Next::AcadVer {
            dxfversion = Some(header_text(value)?);
            next = Next::None;
        }
        if let (Some(enc), Some(ver)) = (encoding, &dxfversion) {
            if !ver.is_empty() {
                return Ok(Some(if ver.as_str() >= DXF2007 { "utf8" } else { enc }.to_string()));
            }
        }
    }
    Ok(None)
}

fn detect_encoding_case(a: &[Value]) -> R {
    let (raw, err) = load_raw(&bytes_arg(&a[0])?, text(&a[1])?)?;
    match detect_encoding_early(&raw)? {
        Some(e) => Ok(Value::from(e)),
        None => match err {
            Some(e) => Err(e),
            None => Ok(Value::from(DEFAULT_ENCODING)),
        },
    }
}

fn detect_dxf_version(header: &[Tag]) -> String {
    let mut next = false;
    for (code, value) in header {
        if next {
            let owned = pystr(value);
            let v = py_strip_str(&owned);
            let ok = v.len() == 6 && v.starts_with("AC") && v[2..].bytes().all(|b| b.is_ascii_digit());
            return if ok { v.to_string() } else { DXF12.to_string() };
        }
        if *code == 9 && value.as_str() == Some("$ACADVER") {
            next = true;
        }
    }
    DXF12.to_string()
}

fn py_strip_str(s: &str) -> &str {
    dxf_codec::pynum::py_strip(s)
}

// ---------------------------------------------------------------- repair filters

fn ascii_only(b: &[u8]) -> Vec<u8> {
    b.iter().copied().filter(u8::is_ascii).collect()
}

fn call_repair(name: &str, args: &[Value]) -> Result<Vec<RawTag>, String> {
    let out = crate::repair::dispatch(name, args).expect("repair fn")?;
    raw_of(&out)
}

fn tag_reorder_layer(tags: Vec<RawTag>) -> Result<Vec<RawTag>, String> {
    let fix = |collected: &[RawTag]| call_repair("fix_coordinate_order", &[raw_json(collected), json!([10, 11])]);
    let mut collector: Option<Vec<RawTag>> = None;
    let mut out = Vec::new();
    for tag in tags {
        if tag.0 == 0 {
            if let Some(collected) = collector.take() {
                out.extend(fix(&collected)?);
            }
            if ascii_only(&tag.1) == b"LINE" {
                collector = Some(vec![tag]);
                continue;
            }
        } else if let Some(collected) = collector.as_mut() {
            collected.push(tag);
            continue;
        }
        out.push(tag);
    }
    Ok(out)
}

/// `int(bytes, 16)` succeeds.
fn int16_bytes_ok(b: &[u8]) -> bool {
    bytes_number_text(b).is_some_and(crate::repair::py_int16_ok)
}

fn filter_invalid_handles(tags: Vec<RawTag>) -> Vec<RawTag> {
    let mut handle_code = 5;
    let mut out = Vec::new();
    for tag in tags {
        if tag.0 == 0 {
            handle_code = if ascii_only(&tag.1) == b"DIMSTYLE" { 105 } else { 5 };
        } else if tag.0 == handle_code && !int16_bytes_ok(&tag.1) {
            continue;
        }
        out.push(tag);
    }
    out
}

// ---------------------------------------------------------------- byte_tag_compiler

fn point_code(code: i64) -> bool {
    i32::try_from(code).is_ok_and(is_point_code)
}

fn kind_of(code: i64) -> CodeKind {
    i32::try_from(code).map_or(CodeKind::Str, code_kind)
}

fn has_escape(name: &str, s: &str) -> bool {
    crate::encoding::dispatch(name, &[Value::from(s)])
        .and_then(Result::ok)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn recover_int(raw: &[u8], line: i64, msgs: &mut Msgs) -> Result<i64, String> {
    let s = codepage::decode_utf8_ignore(raw);
    let value = search_int(&s.chars().collect::<Vec<_>>(), false)?;
    msgs.push((INVALID_INTEGER_VALUE, format!("recovered invalid integer value \"{s}\" near line {line} as \"{value}\"")));
    Ok(value)
}

fn recover_float(raw: &[u8], line: i64, msgs: &mut Msgs) -> Result<f64, String> {
    let s: String = codepage::decode_utf8_ignore(raw)
        .chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c'))
        .collect();
    let value = search_float_str(&s)?;
    msgs.push((
        INVALID_FLOATING_POINT_VALUE,
        format!("recovered invalid floating point value \"{s}\" near line {line} as \"{}\"", py_float_repr(value)),
    ));
    Ok(value)
}

fn float_value(f: f64) -> Value {
    Value::from(f)
}

fn compile_tags(tags: &[RawTag], enc: &str, errors: &str, msgs: &mut Msgs) -> Result<Vec<Tag>, String> {
    let n = tags.len();
    let mut i = 0;
    let mut undo: Option<RawTag> = None;
    let mut line: i64 = 0;
    let mut out: Vec<Tag> = Vec::new();
    loop {
        let x = match undo.take() {
            Some(t) => t,
            None => {
                if i >= n {
                    return Ok(out);
                }
                i += 1;
                line += 2;
                tags[i - 1].clone()
            }
        };
        let code = x.0;

        if point_code(code) {
            if i >= n {
                return Ok(out);
            }
            let y = tags[i].clone();
            i += 1;
            line += 2;
            if y.0 != code + 10 {
                return fail(STRUCTURE_ERROR);
            }
            if i >= n {
                return Ok(out);
            }
            let z = tags[i].clone();
            i += 1;
            line += 2;

            let has_z = z.0 == code + 20;
            let fast: Vec<Option<f64>> = if has_z {
                vec![py_float_bytes(&x.1), py_float_bytes(&y.1), py_float_bytes(&z.1)]
            } else {
                vec![py_float_bytes(&x.1), py_float_bytes(&y.1)]
            };
            let coords: Vec<f64> = if fast.iter().all(Option::is_some) {
                fast.into_iter().flatten().collect()
            } else {
                let mut recovered = Vec::new();
                let parts: &[&RawTag] = if has_z { &[&x, &y, &z] } else { &[&x, &y] };
                for part in parts {
                    recovered.push(recover_float(&part.1, line, msgs).map_err(|_| STRUCTURE_ERROR.to_string())?);
                }
                recovered
            };
            if !has_z {
                undo = Some(z);
            }
            out.push((code, Value::Array(coords.into_iter().map(float_value).collect())));
            continue;
        }

        if i32::try_from(code).is_ok_and(is_binary_data) {
            let bin = DxfBinaryTag::from_hex(code as i32, &latin1(&x.1)).map_err(|_| STRUCTURE_ERROR.to_string())?;
            out.push((code, json!({"bin": bin.to_hex_string()})));
            continue;
        }

        let error_msg = || -> String {
            match decode_bytes(&x.1, enc, "strict") {
                Ok(_) => STRUCTURE_ERROR.to_string(),
                Err(e) => e.name(),
            }
        };
        match kind_of(code) {
            CodeKind::Str => {
                let raw: Vec<u8> = if code == 0 {
                    strip_ascii(&x.1).to_ascii_uppercase()
                } else {
                    x.1.clone()
                };
                let mut s = match decode_bytes(&raw, enc, "strict") {
                    Ok(s) => s,
                    Err(DecErr::Lookup) => return fail("LookupError"),
                    Err(DecErr::Unicode) => {
                        let s = decode_bytes(&raw, enc, errors).map_err(|e| e.name())?;
                        msgs.push((DECODING_ERROR, format!("Fixed unicode decoding error near line {line}")));
                        s
                    }
                };
                if code != 0 {
                    if has_escape("has_dxf_unicode", &s) {
                        s = crate::encoding::decode_dxf_unicode(&s)?;
                    } else if has_escape("has_mif_encoding", &s) {
                        s = crate::encoding::decode_mif_to_unicode(&s);
                    }
                }
                out.push((code, Value::from(s)));
            }
            CodeKind::Double => {
                let v = match py_float_bytes(&x.1) {
                    Some(v) => v,
                    None => recover_float(&x.1, line, msgs).map_err(|_| error_msg())?,
                };
                out.push((code, float_value(v)));
            }
            _ => {
                let v = match py_int_bytes(&x.1) {
                    Some(v) => v,
                    None => recover_int(&x.1, line, msgs).map_err(|_| error_msg())?,
                };
                out.push((code, Value::from(v)));
            }
        }
    }
}

// ---------------------------------------------------------------- safe_tag_loader

/// `safe_tag_loader` consumed to the end (messages go to `msgs`).
fn safe_tag_loader(data: &[u8], loader: &str, errors: &str, msgs: &mut Msgs) -> Result<Vec<Tag>, String> {
    let (raw, loader_error) = load_raw(data, loader)?;
    let encoding = match detect_encoding_early(&raw)? {
        Some(e) => e,
        None => match &loader_error {
            Some(e) => return Err(e.clone()),
            None => DEFAULT_ENCODING.to_string(),
        },
    };

    let raw = tag_reorder_layer(raw)?;
    let raw = call_repair("filter_invalid_point_codes", &[raw_json(&raw)])?;
    let raw = filter_invalid_handles(raw);
    let tags = compile_tags(&raw, &encoding, errors, msgs)?;
    match loader_error {
        Some(e) => Err(e),
        None => Ok(tags),
    }
}

fn compiled_json(tags: &[Tag], msgs: &Msgs) -> Value {
    json!({"tags": tags_json(tags), "messages": msgs_json(msgs)})
}

fn compiler_case(a: &[Value]) -> R {
    let (raw, loader_error) = load_raw(&bytes_arg(&a[0])?, text(&a[1])?)?;
    let mut msgs = Vec::new();
    let tags = compile_tags(&raw, text(&a[2])?, text(&a[3])?, &mut msgs)?;
    if let Some(e) = loader_error {
        return Err(e);
    }
    Ok(compiled_json(&tags, &msgs))
}

fn safe_loader_case(a: &[Value]) -> R {
    let mut msgs = Vec::new();
    let tags = safe_tag_loader(&bytes_arg(&a[0])?, text(&a[1])?, text(&a[2])?, &mut msgs)?;
    Ok(compiled_json(&tags, &msgs))
}

// ---------------------------------------------------------------- Recover

fn is_tag(t: &Tag, code: i64, value: &str) -> bool {
    t.0 == code && t.1.as_str() == Some(value)
}

fn rebuild_sections(tags: &[Tag], fixes: &mut Msgs) -> Vec<Entity> {
    let mut orphans: Entity = Vec::new();
    let mut sections: Vec<Entity> = Vec::new();
    let mut collector: Entity = Vec::new();
    let mut inside = false;

    fn close(sections: &mut Vec<Entity>, collector: &mut Entity, inside: &mut bool, fixes: &mut Msgs) {
        if *inside {
            sections.push(std::mem::take(collector));
        } else {
            fixes.push((MISSING_SECTION_TAG, "DXF structure error: missing SECTION tag.".to_string()));
            collector.clear();
        }
        *inside = false;
    }
    let missing_endsec = || (MISSING_ENDSEC_TAG, "DXF structure error: missing ENDSEC tag.".to_string());

    for tag in tags {
        let value = tag.1.as_str();
        let collect = tag.0 != 0 || !matches!(value, Some("SECTION" | "ENDSEC" | "EOF"));
        if collect {
            if inside {
                collector.push(tag.clone());
            } else {
                fixes.push((
                    FOUND_TAG_OUTSIDE_SECTION,
                    format!("DXF structure error: found tag outside section: ({}, {})", tag.0, py_value_str(&tag.1)),
                ));
                orphans.push(tag.clone());
            }
            continue;
        }
        match value {
            Some("SECTION") => {
                if inside {
                    fixes.push(missing_endsec());
                    close(&mut sections, &mut collector, &mut inside, fixes);
                }
                collector.push(tag.clone());
                inside = true;
            }
            Some("ENDSEC") => close(&mut sections, &mut collector, &mut inside, fixes),
            _ => {
                if inside {
                    fixes.push(missing_endsec());
                    close(&mut sections, &mut collector, &mut inside, fixes);
                }
            }
        }
    }
    sections.push(orphans);
    sections
}

/// Python `repr(bytes)`.
fn bytes_repr(b: &[u8]) -> String {
    let quote = if b.contains(&b'\'') && !b.contains(&b'"') { '"' } else { '\'' };
    let mut out = String::from("b");
    out.push(quote);
    for &x in b {
        match x {
            b'\\' => out.push_str("\\\\"),
            b'\t' => out.push_str("\\t"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            _ if x as char == quote => {
                out.push('\\');
                out.push(quote);
            }
            0x20..=0x7e => out.push(x as char),
            _ => out.push_str(&format!("\\x{x:02x}")),
        }
    }
    out.push(quote);
    out
}

/// `f"{value}"` of a compiled tag value; vertices render as Python tuples,
/// binary tags as `bytes`.
fn py_value_str(v: &Value) -> String {
    if let Some(hex) = v.get("bin").and_then(Value::as_str) {
        let bytes = DxfBinaryTag::from_hex(0, hex).map(|t| t.data).unwrap_or_default();
        return bytes_repr(&bytes);
    }
    match v {
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(pystr).collect();
            if parts.len() == 1 {
                format!("({},)", parts[0])
            } else {
                format!("({})", parts.join(", "))
            }
        }
        other => pystr(other),
    }
}

fn group_tags(tags: &[Tag]) -> Vec<Entity> {
    let mut groups: Vec<Entity> = Vec::new();
    for tag in tags {
        if tag.0 == 0 {
            groups.push(vec![tag.clone()]);
        } else if let Some(g) = groups.last_mut() {
            g.push(tag.clone());
        }
    }
    groups
}

fn dict_key(v: &Value) -> String {
    pystr(v)
}

/// `Recover.load_section_dict`; returns the managed section dict and the version.
fn load_section_dict(mut sections: Vec<Entity>, fixes: &mut Msgs) -> Result<(SectionDict, String), String> {
    let mut orphans = sections.pop().ok_or("IndexError")?;
    if orphans.first().is_some_and(|t| is_tag(t, 0, "SECTION")) {
        sections.push(std::mem::take(&mut orphans));
    }

    let mut dict: Vec<(String, Entity)> = Vec::new();
    for section in sections {
        let (code, name) = section.get(1).ok_or("IndexError")?.clone();
        if code != 2 {
            fixes.push((
                MISSING_SECTION_NAME_TAG,
                "DXF structure error: missing section name tag, ignore section.".to_string(),
            ));
            continue;
        }
        let key = dict_key(&name);
        match dict.iter_mut().find(|(n, _)| *n == key) {
            Some((_, existing)) => existing.extend(section[2..].iter().cloned()),
            None => dict.push((key, section)),
        }
    }

    if !dict.iter().any(|(n, _)| n == "HEADER") {
        dict.push(("HEADER".to_string(), vec![(0, Value::from("SECTION")), (2, Value::from("HEADER"))]));
    }
    let header = &mut dict.iter_mut().find(|(n, _)| n == "HEADER").expect("header").1;
    let mut var_name: Option<Tag> = None;
    for tag in orphans {
        if tag.0 == 9 {
            var_name = Some(tag);
        } else if let Some(name) = var_name.take() {
            header.push(name);
            header.push(tag);
        }
    }
    let dxfversion = detect_dxf_version(header);

    if dxfversion.as_str() <= DXF12 {
        for name in ["CLASSES", "OBJECTS", "ACDSDATA"] {
            if let Some(pos) = dict.iter().position(|(n, _)| n == name) {
                dict.remove(pos);
                fixes.push((REMOVED_UNSUPPORTED_SECTION, format!("Removed unsupported {name} section for DXF R12.")));
            }
        }
    }

    let section_dict = dict
        .into_iter()
        .filter(|(n, _)| MANAGED_SECTIONS.contains(&n.as_str()))
        .map(|(n, s)| (n, group_tags(&s)))
        .collect();
    Ok((section_dict, dxfversion))
}

fn upper_value(t: &Tag) -> Result<String, String> {
    t.1.as_str().map(str::to_uppercase).ok_or_else(|| "AttributeError".to_string())
}

fn rebuild_tables(tables: Vec<Entity>, dxfversion: &str, fixes: &mut Msgs) -> Result<Vec<Entity>, String> {
    let mut heads: Vec<(String, Entity)> = Vec::new();
    let mut content: Vec<(String, Vec<Entity>)> = Vec::new();

    for entry in tables {
        let name = upper_value(entry.first().ok_or("IndexError")?)?;
        if name == "TABLE" {
            if let Some(Ok(table_name)) = entry.get(1).map(upper_value) {
                match heads.iter_mut().find(|(n, _)| *n == table_name) {
                    Some(slot) => slot.1 = entry,
                    None => heads.push((table_name, entry)),
                }
            }
        } else if TABLE_NAMES_ACAD_ORDER.contains(&name.as_str()) {
            match content.iter_mut().find(|(n, _)| *n == name) {
                Some(slot) => slot.1.push(entry),
                None => content.push((name, vec![entry])),
            }
        }
    }

    let mut out: Vec<Entity> = vec![vec![(0, Value::from("SECTION")), (2, Value::from("TABLES"))]];
    let mut names: Vec<&str> = TABLE_NAMES_ACAD_ORDER.to_vec();
    if dxfversion <= DXF12 {
        names.retain(|n| *n != "BLOCK_RECORD");
        if content.iter().any(|(n, _)| n == "BLOCK_RECORD") {
            fixes.push((REMOVED_UNSUPPORTED_TABLE, "Removed unsupported BLOCK_RECORD table for DXF R12.".to_string()));
        }
    }
    for name in names {
        let Some((_, entries)) = content.iter().find(|(n, _)| n == name) else {
            continue;
        };
        match heads.iter().find(|(n, _)| n == name) {
            Some((_, head)) => out.push(head.clone()),
            None => out.push(vec![(0, Value::from("TABLE")), (2, Value::from(name))]),
        }
        out.extend(entries.iter().cloned());
        out.push(vec![(0, Value::from("ENDTAB"))]);
    }
    Ok(out)
}

fn is_rootdict(entity: &[Tag]) -> Result<bool, String> {
    let first = entity.first().ok_or("IndexError")?;
    Ok(is_tag(first, 0, "DICTIONARY") && entity.iter().any(|t| is_tag(t, 3, "ACAD_GROUP")))
}

fn entity_handle(entity: &[Tag]) -> Option<&Value> {
    let second = entity.get(1)?;
    if second.0 == 5 || second.0 == 105 {
        return Some(&second.1);
    }
    entity.iter().find(|t| t.0 == 5 || t.0 == 105).map(|t| &t.1)
}

fn recover_rootdict(objects: &mut [Entity], fixes: &mut Msgs) -> Result<(), String> {
    if objects.len() < 2 || is_rootdict(&objects[1])? {
        return Ok(());
    }
    let mut found = None;
    for (i, e) in objects.iter().enumerate() {
        if is_rootdict(e)? {
            found = Some(i);
            break;
        }
    }
    let Some(index) = found.filter(|i| *i != 0) else {
        return Ok(());
    };
    objects.swap(index, 1);
    let handle = entity_handle(&objects[1]).map_or_else(|| "None".to_string(), pystr);
    fixes.push((MISPLACED_ROOT_DICT, format!("Recovered misplaced root DICTIONARY(#{handle}).")));
    Ok(())
}

fn to_compiled(tag: &Tag) -> Result<CompiledItem, String> {
    let code = i32::try_from(tag.0).map_err(|_| "OverflowError".to_string())?;
    Ok(match &tag.1 {
        Value::Array(items) => {
            let coords = items.iter().map(num).collect::<Result<Vec<_>, _>>()?;
            CompiledItem::Vertex(DxfVertex::new(code, coords))
        }
        Value::Object(o) => {
            let hex = o.get("bin").and_then(Value::as_str).ok_or("TypeError")?;
            CompiledItem::Binary(DxfBinaryTag::from_hex(code, hex).map_err(|_| "Error".to_string())?)
        }
        Value::String(s) => CompiledItem::Tag(DxfTag::new(code, TagValue::Str(s.clone()))),
        Value::Number(n) if n.is_i64() => CompiledItem::Tag(DxfTag::new(code, TagValue::Int(n.as_i64().unwrap_or(0)))),
        other => CompiledItem::Tag(DxfTag::new(code, TagValue::Float(num(other)?))),
    })
}

fn check_entities(entities: Vec<Entity>, is_r12: bool) -> Result<Vec<Entity>, String> {
    let mut out = Vec::with_capacity(entities.len());
    for entity in entities {
        let first = entity.first().ok_or("IndexError")?;
        if first.1.as_str().is_some_and(|t| EXCLUDE_STRUCTURE_CHECK.contains(&t)) {
            out.push(entity);
            continue;
        }
        let items = entity.iter().map(to_compiled).collect::<Result<Vec<_>, _>>()?;
        validate_entity(items).map_err(|e| e.to_string())?;
        // subclass markers (100, ...) in DXF R12 files confuse the parser (#1106)
        out.push(if is_r12 { entity.into_iter().filter(|t| t.0 != 100).collect() } else { entity });
    }
    Ok(out)
}

struct Recovered {
    section_dict: SectionDict,
    errors: Msgs,
    fixes: Msgs,
    dxfversion: String,
}

fn run_recover(data: &[u8], loader: &str, errors: &str) -> Result<Recovered, String> {
    let mut errs: Msgs = Vec::new();
    let mut fixes: Msgs = Vec::new();
    let tags = safe_tag_loader(data, loader, errors, &mut errs)?;
    let sections = rebuild_sections(&tags, &mut fixes);
    let (mut section_dict, dxfversion) = load_section_dict(sections, &mut fixes)?;

    if let Some(slot) = section_dict.iter_mut().find(|(n, _)| n == "TABLES") {
        if !slot.1.is_empty() {
            slot.1 = rebuild_tables(std::mem::take(&mut slot.1), &dxfversion, &mut fixes)?;
        }
    }
    if dxfversion.as_str() > DXF12 {
        if let Some(slot) = section_dict.iter_mut().find(|(n, _)| n == "OBJECTS") {
            recover_rootdict(&mut slot.1, &mut fixes)?;
        }
    }
    let is_r12 = dxfversion.as_str() <= DXF12;
    for (name, entities) in section_dict.iter_mut() {
        if matches!(name.as_str(), "TABLES" | "BLOCKS" | "OBJECTS" | "ENTITIES") {
            *entities = check_entities(std::mem::take(entities), is_r12)?;
        }
    }
    Ok(Recovered { section_dict, errors: errs, fixes, dxfversion })
}

fn recover_case(a: &[Value]) -> R {
    let r = run_recover(&bytes_arg(&a[0])?, text(&a[1])?, text(&a[2])?)?;
    Ok(json!({
        "section_dict": section_dict_json(&r.section_dict),
        "errors": msgs_json(&r.errors),
        "fixes": msgs_json(&r.fixes),
        "dxfversion": r.dxfversion,
    }))
}

fn rebuild_sections_case(tags: &Value) -> R {
    let mut fixes = Vec::new();
    let sections = rebuild_sections(&tags_of(tags)?, &mut fixes);
    Ok(json!({"sections": entities_json(&sections), "fixes": msgs_json(&fixes)}))
}

fn load_section_dict_case(sections: &Value) -> R {
    let mut fixes = Vec::new();
    let (dict, version) = load_section_dict(entities_of(sections)?, &mut fixes)?;
    Ok(json!({"section_dict": section_dict_json(&dict), "fixes": msgs_json(&fixes), "dxfversion": version}))
}

fn rebuild_tables_case(tables: &Value, dxfversion: &Value) -> R {
    let mut fixes = Vec::new();
    let out = rebuild_tables(entities_of(tables)?, text(dxfversion)?, &mut fixes)?;
    Ok(json!({"tables": entities_json(&out), "fixes": msgs_json(&fixes)}))
}

fn recover_rootdict_case(objects: &Value) -> R {
    let mut fixes = Vec::new();
    let mut objects = entities_of(objects)?;
    recover_rootdict(&mut objects, &mut fixes)?;
    Ok(json!({"objects": entities_json(&objects), "fixes": msgs_json(&fixes)}))
}

fn check_entities_case(entities: &Value, is_r12: &Value) -> R {
    let out = check_entities(entities_of(entities)?, is_r12.as_bool().ok_or("TypeError")?)?;
    Ok(entities_json(&out))
}
