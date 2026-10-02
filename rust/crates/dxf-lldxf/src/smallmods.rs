//! Small pure modules: `tools.binarydata` (hex helpers), `tools.codepage`
//! (`toencoding`, `tocodepage`) and the `DXFAttr` `RETURN_DEFAULT` fixer.

use crate::util::*;
use dxf_codec::codepage::to_encoding;
use serde_json::Value;

const ENCODING_TO_CODEPAGE: &[(&str, &str)] = &[
    ("cp874", "874"),
    ("cp932", "932"),
    ("gbk", "936"),
    ("cp949", "949"),
    ("cp950", "950"),
    ("cp1250", "1250"),
    ("cp1251", "1251"),
    ("cp1252", "1252"),
    ("cp1253", "1253"),
    ("cp1254", "1254"),
    ("cp1255", "1255"),
    ("cp1256", "1256"),
    ("cp1257", "1257"),
    ("cp1258", "1258"),
];

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "hex_strings_to_bytes" => hex_strings_to_bytes(&a[0]),
        "bytes_to_hexstr" => bytes_to_hexstr(&a[0]),
        "toencoding" => text(&a[0]).map(|s| Value::from(to_encoding(s))),
        "tocodepage" => tocodepage(&a[0]),
        "dxfattr_return_default_fixer" => Ok(a[0].clone()),
        _ => return None,
    })
}

/// `binascii.unhexlify`: odd length and non-hex digits raise `binascii.Error`,
/// non-ASCII `str` raises `ValueError`.
fn unhexlify(s: &str) -> Result<Vec<u8>, String> {
    if !s.is_ascii() {
        return fail("ValueError");
    }
    let bytes = s.as_bytes();
    if bytes.len() % 2 != 0 {
        return fail("Error");
    }
    bytes
        .chunks(2)
        .map(|pair| {
            let hi = (pair[0] as char).to_digit(16);
            let lo = (pair[1] as char).to_digit(16);
            match (hi, lo) {
                (Some(h), Some(l)) => Ok((h * 16 + l) as u8),
                _ => fail("Error"),
            }
        })
        .collect()
}

fn hex_strings_to_bytes(data: &Value) -> R {
    let mut out: Vec<u8> = Vec::new();
    for item in arr(data)? {
        out.extend(unhexlify(text(item)?)?);
    }
    Ok(Value::from(out))
}

fn bytes_to_hexstr(data: &Value) -> R {
    let mut out = String::new();
    for b in arr(data)? {
        let n = int(b)?;
        if !(0..=255).contains(&n) {
            return fail("ValueError");
        }
        out.push_str(&format!("{n:02X}"));
    }
    Ok(Value::from(out))
}

fn tocodepage(encoding: &Value) -> R {
    let encoding = text(encoding)?;
    let page = ENCODING_TO_CODEPAGE
        .iter()
        .find(|(e, _)| *e == encoding)
        .map_or("1252", |(_, p)| p);
    Ok(Value::from(format!("ANSI_{page}")))
}
