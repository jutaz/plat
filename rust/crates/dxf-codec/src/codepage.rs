//! DXF code page handling mirroring `src/ezdxf/tools/codepage.py`, plus byte
//! decoding by Python codec name.
//!
//! Python's `errors="surrogateescape"` preserves undecodable bytes as lone
//! surrogates, which Rust strings cannot hold; undecodable input becomes
//! U+FFFD here (documented divergence, absent from the repo corpus).

use encoding_rs::Encoding;

/// `codepage_to_encoding` in insertion order (order matters for `endswith`).
const CODEPAGE_TO_ENCODING: &[(&str, &str)] = &[
    ("874", "cp874"),
    ("932", "cp932"),
    ("936", "gbk"),
    ("949", "cp949"),
    ("950", "cp950"),
    ("1250", "cp1250"),
    ("1251", "cp1251"),
    ("1252", "cp1252"),
    ("1253", "cp1253"),
    ("1254", "cp1254"),
    ("1255", "cp1255"),
    ("1256", "cp1256"),
    ("1257", "cp1257"),
    ("1258", "cp1258"),
];

/// Mirrors `toencoding(dxfcodepage)`.
pub fn to_encoding(dxfcodepage: &str) -> &'static str {
    for (codepage, encoding) in CODEPAGE_TO_ENCODING {
        if dxfcodepage.ends_with(codepage) {
            return encoding;
        }
    }
    "cp1252"
}

fn label_for(python_name: &str) -> &'static str {
    match python_name {
        "cp874" => "windows-874",
        "cp932" => "shift_jis",
        "gbk" => "gbk",
        "cp949" => "euc-kr",
        "cp950" => "big5",
        "cp1250" => "windows-1250",
        "cp1251" => "windows-1251",
        "cp1253" => "windows-1253",
        "cp1254" => "windows-1254",
        "cp1255" => "windows-1255",
        "cp1256" => "windows-1256",
        "cp1257" => "windows-1257",
        "cp1258" => "windows-1258",
        "utf-8" | "utf8" => "utf-8",
        _ => "windows-1252",
    }
}

/// Decodes `bytes` with the Python codec `python_name`, no BOM sniffing
/// (Python's `utf-8` codec keeps a BOM as U+FEFF).
pub fn decode(bytes: &[u8], python_name: &str) -> String {
    let encoding = Encoding::for_label(label_for(python_name).as_bytes())
        .expect("static labels are valid encoding names");
    let (text, _) = encoding.decode_without_bom_handling(bytes);
    text.into_owned()
}

/// `bytes.decode("utf-8", errors="ignore")`: invalid sequences are dropped.
pub fn decode_utf8_ignore(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_codepages_like_python() {
        assert_eq!(to_encoding("ANSI_1251"), "cp1251");
        assert_eq!(to_encoding("ANSI_932"), "cp932");
        assert_eq!(to_encoding("ANSI_9999"), "cp1252");
        assert_eq!(to_encoding("dos850"), "cp1252");
    }

    #[test]
    fn decodes_cp1251_and_keeps_bom() {
        assert_eq!(decode(&[0xC6, 0xE6], "cp1251"), "\u{416}\u{436}");
        assert_eq!(decode(&[0xEF, 0xBB, 0xBF, b'a'], "utf-8"), "\u{feff}a");
    }
}
