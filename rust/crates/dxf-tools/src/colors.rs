//! Port of `ezdxf.colors` (RGB/RGBA conversions, raw-color codec,
//! transparency, ACI table, luminance).
//!
//! Integer bit-ops mirror CPython exactly (arithmetic `>>` on i32,
//! wrapping `|`); float ops keep oracle order; decimal rounding goes
//! through format/parse (probed identical to `round(x, 3)`); integer
//! banker's rounding mirrors `round()` on exact halves.

use crate::ToolError;

pub const COLOR_TYPE_BY_LAYER: i32 = 0xC0;
pub const COLOR_TYPE_BY_BLOCK: i32 = 0xC1;
pub const COLOR_TYPE_RGB: i32 = 0xC2;
pub const COLOR_TYPE_ACI: i32 = 0xC3;
pub const COLOR_TYPE_WINDOW_BG: i32 = 0xC8;

pub const BY_BLOCK_RAW_VALUE: i32 = -1056964608;
pub const BY_LAYER_RAW_VALUE: i32 = -1073741824;

const ACI_TABLE: [u32; 256] = [
    0x000000u32, 0xFF0000u32, 0xFFFF00u32, 0x00FF00u32, 0x00FFFFu32, 0x0000FFu32, 0xFF00FFu32, 0xFFFFFFu32,
    0x808080u32, 0xC0C0C0u32, 0xFF0000u32, 0xFF7F7Fu32, 0xA50000u32, 0xA55252u32, 0x7F0000u32, 0x7F3F3Fu32,
    0x4C0000u32, 0x4C2626u32, 0x260000u32, 0x261313u32, 0xFF3F00u32, 0xFF9F7Fu32, 0xA52900u32, 0xA56752u32,
    0x7F1F00u32, 0x7F4F3Fu32, 0x4C1300u32, 0x4C2F26u32, 0x260900u32, 0x261713u32, 0xFF7F00u32, 0xFFBF7Fu32,
    0xA55200u32, 0xA57C52u32, 0x7F3F00u32, 0x7F5F3Fu32, 0x4C2600u32, 0x4C3926u32, 0x261300u32, 0x261C13u32,
    0xFFBF00u32, 0xFFDF7Fu32, 0xA57C00u32, 0xA59152u32, 0x7F5F00u32, 0x7F6F3Fu32, 0x4C3900u32, 0x4C4226u32,
    0x261C00u32, 0x262113u32, 0xFFFF00u32, 0xFFFF7Fu32, 0xA5A500u32, 0xA5A552u32, 0x7F7F00u32, 0x7F7F3Fu32,
    0x4C4C00u32, 0x4C4C26u32, 0x262600u32, 0x262613u32, 0xBFFF00u32, 0xDFFF7Fu32, 0x7CA500u32, 0x91A552u32,
    0x5F7F00u32, 0x6F7F3Fu32, 0x394C00u32, 0x424C26u32, 0x1C2600u32, 0x212613u32, 0x7FFF00u32, 0xBFFF7Fu32,
    0x52A500u32, 0x7CA552u32, 0x3F7F00u32, 0x5F7F3Fu32, 0x264C00u32, 0x394C26u32, 0x132600u32, 0x1C2613u32,
    0x3FFF00u32, 0x9FFF7Fu32, 0x29A500u32, 0x67A552u32, 0x1F7F00u32, 0x4F7F3Fu32, 0x134C00u32, 0x2F4C26u32,
    0x092600u32, 0x172613u32, 0x00FF00u32, 0x7FFF7Fu32, 0x00A500u32, 0x52A552u32, 0x007F00u32, 0x3F7F3Fu32,
    0x004C00u32, 0x264C26u32, 0x002600u32, 0x132613u32, 0x00FF3Fu32, 0x7FFF9Fu32, 0x00A529u32, 0x52A567u32,
    0x007F1Fu32, 0x3F7F4Fu32, 0x004C13u32, 0x264C2Fu32, 0x002609u32, 0x135817u32, 0x00FF7Fu32, 0x7FFFBFu32,
    0x00A552u32, 0x52A57Cu32, 0x007F3Fu32, 0x3F7F5Fu32, 0x004C26u32, 0x264C39u32, 0x002613u32, 0x13581Cu32,
    0x00FFBFu32, 0x7FFFDFu32, 0x00A57Cu32, 0x52A591u32, 0x007F5Fu32, 0x3F7F6Fu32, 0x004C39u32, 0x264C42u32,
    0x00261Cu32, 0x135858u32, 0x00FFFFu32, 0x7FFFFFu32, 0x00A5A5u32, 0x52A5A5u32, 0x007F7Fu32, 0x3F7F7Fu32,
    0x004C4Cu32, 0x264C4Cu32, 0x002626u32, 0x135858u32, 0x00BFFFu32, 0x7FDFFFu32, 0x007CA5u32, 0x5291A5u32,
    0x005F7Fu32, 0x3F6F7Fu32, 0x00394Cu32, 0x26427Eu32, 0x001C26u32, 0x135858u32, 0x007FFFu32, 0x7FBFFFu32,
    0x0052A5u32, 0x527CA5u32, 0x003F7Fu32, 0x3F5F7Fu32, 0x00264Cu32, 0x26397Eu32, 0x001326u32, 0x131C58u32,
    0x003FFFu32, 0x7F9FFFu32, 0x0029A5u32, 0x5267A5u32, 0x001F7Fu32, 0x3F4F7Fu32, 0x00134Cu32, 0x262F7Eu32,
    0x000926u32, 0x131758u32, 0x0000FFu32, 0x7F7FFFu32, 0x0000A5u32, 0x5252A5u32, 0x00007Fu32, 0x3F3F7Fu32,
    0x00004Cu32, 0x26267Eu32, 0x000026u32, 0x131358u32, 0x3F00FFu32, 0x9F7FFFu32, 0x2900A5u32, 0x6752A5u32,
    0x1F007Fu32, 0x4F3F7Fu32, 0x13004Cu32, 0x2F267Eu32, 0x090026u32, 0x171358u32, 0x7F00FFu32, 0xBF7FFFu32,
    0x5200A5u32, 0x7C52A5u32, 0x3F007Fu32, 0x5F3F7Fu32, 0x26004Cu32, 0x39267Eu32, 0x130026u32, 0x1C1358u32,
    0xBF00FFu32, 0xDF7FFFu32, 0x7C00A5u32, 0x9152A5u32, 0x5F007Fu32, 0x6F3F7Fu32, 0x39004Cu32, 0x42264Cu32,
    0x1C0026u32, 0x581358u32, 0xFF00FFu32, 0xFF7FFFu32, 0xA500A5u32, 0xA552A5u32, 0x7F007Fu32, 0x7F3F7Fu32,
    0x4C004Cu32, 0x4C264Cu32, 0x260026u32, 0x581358u32, 0xFF00BFu32, 0xFF7FDFu32, 0xA5007Cu32, 0xA55291u32,
    0x7F005Fu32, 0x7F3F6Fu32, 0x4C0039u32, 0x4C2642u32, 0x26001Cu32, 0x581358u32, 0xFF007Fu32, 0xFF7FBFu32,
    0xA50052u32, 0xA5527Cu32, 0x7F003Fu32, 0x7F3F5Fu32, 0x4C0026u32, 0x4C2639u32, 0x260013u32, 0x58131Cu32,
    0xFF003Fu32, 0xFF7F9Fu32, 0xA50029u32, 0xA55267u32, 0x7F001Fu32, 0x7F3F4Fu32, 0x4C0013u32, 0x4C262Fu32,
    0x260009u32, 0x581317u32, 0x000000u32, 0x656565u32, 0x666666u32, 0x999999u32, 0xCCCCCCu32, 0xFFFFFFu32,
];

/// Python `round()` half-to-even on exact halves (mirrors
/// `dxf-math` `py_round`, kept local to avoid a cross-crate dep).
fn round_half_even(v: f64) -> f64 {
    let r = v.round();
    if (v - v.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        return r - v.signum();
    }
    r
}

/// CPython `round(v, 3)` via format/parse (probed identical).
fn round3(v: f64) -> f64 {
    format!("{:.3}", v).parse().unwrap_or(v)
}

pub fn int2rgb(value: u32) -> [u8; 3] {
    [(value >> 16) as u8, (value >> 8) as u8, value as u8]
}

pub fn rgb2int(rgb: [i64; 3]) -> u32 {
    ((rgb[0] & 0xFF) << 16) as u32 | ((rgb[1] & 0xFF) << 8) as u32 | (rgb[2] & 0xFF) as u32
}

pub fn aci2rgb(index: i64) -> Result<[u8; 3], ToolError> {
    if index < 1 || index > 255 {
        return Err(ToolError::Index);
    }
    Ok(int2rgb(ACI_TABLE[index as usize]))
}

pub fn luminance(rgb: [f64; 3]) -> f64 {
    let r = rgb[0] / 255.0;
    let g = rgb[1] / 255.0;
    let b = rgb[2] / 255.0;
    round3((0.299 * r * r + 0.587 * g * g + 0.114 * b * b).sqrt())
}

pub fn rgb_from_floats(f: [f64; 3]) -> [u8; 3] {
    f.map(|v| round_half_even(v * 255.0).clamp(0.0, 255.0) as u8)
}

pub fn rgba_from_floats(f: &[f64]) -> [u8; 4] {
    let a = if f.len() > 3 { round_half_even(f[3] * 255.0).clamp(0.0, 255.0) as u8 } else { 255 };
    let rgb = rgb_from_floats([f[0], f[1], f[2]]);
    [rgb[0], rgb[1], rgb[2], a]
}

pub fn rgb_to_floats(rgb: [i64; 3]) -> [f64; 3] {
    [rgb[0] as f64 / 255.0, rgb[1] as f64 / 255.0, rgb[2] as f64 / 255.0]
}

pub fn rgb_to_hex(rgb: [i64; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

pub fn rgba_to_hex(rgba: [i64; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", rgba[0], rgba[1], rgba[2], rgba[3])
}

/// Lenient `int(s, 16)`: surrounding whitespace, one sign, underscores.
/// Anything else (or an empty digit run) is a ValueError.
fn parse_hex2(s: &str) -> Result<u8, ToolError> {
    let t = s.trim();
    let t = t.strip_prefix(['+', '-']).unwrap_or(t);
    let digits: String = t.chars().filter(|c| *c != '_').collect();
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ToolError::Value);
    }
    u8::from_str_radix(&digits, 16).map_err(|_| ToolError::Value)
}

fn split_hex(color: &str) -> Vec<String> {
    // `lstrip("#")` strips every leading '#', slicing is char-wise.
    let c: Vec<char> = color.trim_start_matches('#').chars().collect();
    [0, 2, 4, 6]
        .iter()
        .map(|&i| c.iter().skip(i).take(2).collect())
        .collect()
}

pub fn rgb_from_hex(color: &str) -> Result<[u8; 3], ToolError> {
    let p = split_hex(color);
    Ok([parse_hex2(&p[0])?, parse_hex2(&p[1])?, parse_hex2(&p[2])?])
}

pub fn rgba_from_hex(color: &str) -> Result<[u8; 4], ToolError> {
    let p = split_hex(color);
    let a = if color.trim_start_matches('#').chars().count() > 6 {
        parse_hex2(&p[3])?
    } else {
        255
    };
    Ok([parse_hex2(&p[0])?, parse_hex2(&p[1])?, parse_hex2(&p[2])?, a])
}

/// Decoded payload: RGB triple for RGB, scalar otherwise (caller
/// branches on the type tag like the oracle).
pub fn decode_raw_value(value: i32) -> Result<(i32, u32), ToolError> {
    let flags = (value >> 24) & 0xFF;
    if flags == COLOR_TYPE_BY_BLOCK {
        return Ok((COLOR_TYPE_BY_BLOCK, 0));
    } else if flags == COLOR_TYPE_BY_LAYER {
        return Ok((COLOR_TYPE_BY_LAYER, 256));
    } else if flags == COLOR_TYPE_ACI {
        return Ok((COLOR_TYPE_ACI, (value & 0xFF) as u32));
    } else if flags == COLOR_TYPE_RGB {
        return Ok((COLOR_TYPE_RGB, (value & 0xFFFFFF) as u32));
    } else if flags == COLOR_TYPE_WINDOW_BG {
        return Ok((COLOR_TYPE_WINDOW_BG, 0));
    }
    Err(ToolError::Value)
}

/// Decoded payload: RGB triple for RGB, scalar otherwise.
pub fn encode_raw_int(value: i64) -> Result<i32, ToolError> {
    if value == 0 {
        return Ok(BY_BLOCK_RAW_VALUE);
    } else if value == 256 {
        return Ok(BY_LAYER_RAW_VALUE);
    } else if 0 < value && value < 256 {
        return Ok(((0xC3u32 << 24) as i32) | (value as i32));
    }
    Err(ToolError::Value)
}

pub fn encode_raw_rgb(rgb: [i64; 3]) -> i32 {
    ((0xC2u32 << 24) + rgb2int(rgb)) as i32
}

pub fn float2transparency(value: f64) -> i32 {
    ((1.0 - value) * 255.0) as i32 | 0x02000000
}

pub fn transparency2float(value: i32) -> f64 {
    1.0 - (value & 0xFF) as f64 / 255.0
}
