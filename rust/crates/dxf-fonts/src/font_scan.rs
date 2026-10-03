//! System font scan of `ezdxf.fonts.font_manager`: platform font directories and
//! `get_ttf_font_face()` (family/style from the `name` table, weight/width from `OS/2`).
//!
//! Hand-rolled on `ttf-parser` instead of `fontdb`: the oracle takes the *first pair* of
//! nameID 1/2 records in table order (decoded strictly, a decode error skips the font) and
//! keys the cache by file name, which fontdb's family/PostScript-name model cannot express.

use crate::fonts::FontFace;
use ttf_parser::name::{self, PlatformId};
use ttf_parser::{RawFace, Tag};

const NAME_TAG: Tag = Tag::from_bytes(b"name");
const OS2_TAG: Tag = Tag::from_bytes(b"OS/2");
const NAME_ID_FAMILY: u16 = 1;
const NAME_ID_STYLE: u16 = 2;
/// Shortest `OS/2` table fontTools decompiles (version 0), shorter ones raise.
const OS2_MIN_LEN: usize = 78;
const OS2_WEIGHT_OFFSET: usize = 4;
const OS2_WIDTH_OFFSET: usize = 6;
const DEFAULT_WEIGHT: i64 = 400;
const DEFAULT_WIDTH: i64 = 5;
const MAC_ROMAN_LANG_SPECIFIC: [u16; 13] = [15, 17, 18, 24, 25, 26, 27, 28, 36, 37, 38, 39, 40];

const MAC_ROMAN_HIGH: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»… ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

pub const WIN_FONT_DIRS: [&str; 2] = ["~/AppData/Local/Microsoft/Windows/Fonts", "{SystemRoot}/Fonts"];
pub const LINUX_FONT_DIRS: [&str; 5] =
    ["/usr/share/fonts", "/usr/local/share/fonts", "~/.fonts", "~/.local/share/fonts", "~/.local/share/texmf/fonts"];
pub const MACOS_FONT_DIRS: [&str; 2] = ["/Library/Fonts/", "/System/Library/Fonts/"];

/// `FONT_DIRECTORIES.get(platform.system(), LINUX_FONT_DIRS)`.
pub fn platform_font_dirs() -> Vec<String> {
    if cfg!(target_os = "windows") {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:/Windows".to_string());
        return WIN_FONT_DIRS.iter().map(|d| d.replace("{SystemRoot}", &root)).collect();
    }
    let dirs: &[&str] = if cfg!(target_os = "macos") { &MACOS_FONT_DIRS } else { &LINUX_FONT_DIRS };
    dirs.iter().map(|d| d.to_string()).collect()
}

fn platform_num(p: PlatformId) -> u16 {
    match p {
        PlatformId::Unicode => 0,
        PlatformId::Macintosh => 1,
        PlatformId::Iso => 2,
        PlatformId::Windows => 3,
        PlatformId::Custom => 4,
    }
}

fn ascii_only(raw: &[u8]) -> Option<String> {
    raw.is_ascii().then(|| raw.iter().map(|&b| b as char).collect())
}

/// `record.string.decode(record.getEncoding())`; `None` is a decode error. Multi-byte CJK
/// and the rare Mac code pages are only decoded when the bytes are plain ASCII.
fn decode_record(platform: u16, encoding: u16, lang: u16, raw: &[u8]) -> Option<String> {
    let utf16 = match platform {
        0 => encoding <= 6,
        2 => encoding == 1,
        3 => matches!(encoding, 0 | 1 | 10),
        _ => false,
    };
    if utf16 {
        if raw.len() % 2 != 0 {
            return None;
        }
        let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16(&units).ok();
    }
    if platform == 1 && encoding == 0 && !MAC_ROMAN_LANG_SPECIFIC.contains(&lang) {
        let high: Vec<char> = MAC_ROMAN_HIGH.chars().collect();
        return Some(raw.iter().map(|&b| if b < 128 { b as char } else { high[usize::from(b) - 128] }).collect());
    }
    if platform == 2 && encoding == 2 {
        return Some(raw.iter().map(|&b| b as char).collect());
    }
    ascii_only(raw)
}

fn normalize_style(style: String) -> String {
    if style == "Book" {
        "Regular".to_string()
    } else {
        style
    }
}

/// `get_ttf_font_face(Path)` on the file contents; `None` where the oracle raises (the
/// scan skips such files with a warning).
pub fn get_ttf_font_face(file_name: &str, data: &[u8]) -> Option<FontFace> {
    let raw = RawFace::parse(data, 0).ok()?;
    let names = name::Table::parse(raw.table(NAME_TAG)?)?;
    let (mut family, mut style) = (String::new(), String::new());
    for i in 0..names.names.len() {
        let Some(rec) = names.names.get(i) else { continue };
        if rec.name_id != NAME_ID_FAMILY && rec.name_id != NAME_ID_STYLE {
            continue;
        }
        let text = decode_record(platform_num(rec.platform_id), rec.encoding_id, rec.language_id, rec.name)?;
        if rec.name_id == NAME_ID_FAMILY {
            family = text;
        } else {
            style = text;
        }
        if !family.is_empty() && !style.is_empty() {
            break;
        }
    }
    let (weight, width) = match raw.table(OS2_TAG) {
        Some(os2) if os2.len() >= OS2_MIN_LEN => (
            i64::from(u16::from_be_bytes([os2[OS2_WEIGHT_OFFSET], os2[OS2_WEIGHT_OFFSET + 1]])),
            i64::from(u16::from_be_bytes([os2[OS2_WIDTH_OFFSET], os2[OS2_WIDTH_OFFSET + 1]])),
        ),
        _ => (DEFAULT_WEIGHT, DEFAULT_WIDTH),
    };
    Some(FontFace { filename: file_name.to_string(), family, style: normalize_style(style), weight, width })
}
