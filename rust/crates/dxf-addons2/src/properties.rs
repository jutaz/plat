//! Port of the pure colour helpers and `LayoutProperties` colour setup of
//! `ezdxf.addons.drawing.properties`. Errors are Python exception names.

use serde_json::{json, Value};

pub const MODEL_SPACE_BG_COLOR: &str = "#212830";
pub const PAPER_SPACE_BG_COLOR: &str = "#ffffff";

type Res<T> = Result<T, &'static str>;

fn round_half_even(v: f64) -> f64 {
    let r = v.round();
    if (v - v.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        return r - v.signum();
    }
    r
}

fn round3(v: f64) -> f64 {
    format!("{:.3}", v).parse().unwrap_or(v)
}

pub fn luminance(rgb: [i64; 3]) -> f64 {
    let r = rgb[0] as f64 / 255.0;
    let g = rgb[1] as f64 / 255.0;
    let b = rgb[2] as f64 / 255.0;
    round3((0.299 * r * r + 0.587 * g * g + 0.114 * b * b).sqrt())
}

/// `int(s, 16)` for a slice of at most two characters.
fn int16(s: &str) -> Res<i64> {
    let t = s.trim();
    let (neg, digits) = match t.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("ValueError");
    }
    let v = i64::from_str_radix(digits, 16).map_err(|_| "ValueError")?;
    Ok(if neg { -v } else { v })
}

fn slice(chars: &[char], a: usize, b: usize) -> String {
    let end = b.min(chars.len());
    if a >= end {
        return String::new();
    }
    chars[a..end].iter().collect()
}

pub fn is_valid_color(v: &Value) -> Res<bool> {
    let s = v.as_str().ok_or("TypeError")?;
    let n = s.chars().count();
    if n != 7 && n != 9 {
        return Ok(false);
    }
    let mut it = s.chars();
    Ok(it.next() == Some('#') && it.all(|c| c.is_ascii_hexdigit()))
}

pub fn rgb_to_hex(v: &Value) -> Res<String> {
    let a = v.as_array().ok_or("TypeError")?;
    let nums: Vec<f64> = a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect();
    if !nums.iter().all(|x| (0.0..=255.0).contains(x)) {
        return Err("AssertionError");
    }
    if a.iter().any(|x| !x.is_i64() && !x.is_u64()) {
        return Err("ValueError");
    }
    Ok(format!("#{:02x}{:02x}{:02x}", nums[0] as i64, nums[1] as i64, nums[2] as i64))
}

pub fn hex_to_rgb(s: &str) -> Res<[i64; 3]> {
    let chars: Vec<char> = s.trim_start_matches('#').chars().collect();
    if chars.len() != 6 {
        return Err("AssertionError");
    }
    Ok([int16(&slice(&chars, 0, 2))?, int16(&slice(&chars, 2, 4))?, int16(&slice(&chars, 4, 6))?])
}

pub fn set_color_alpha(color: &str, alpha: i64) -> Res<String> {
    let n = color.chars().count();
    if !color.starts_with('#') || (n != 7 && n != 9) {
        return Err("AssertionError");
    }
    if !(0..256).contains(&alpha) {
        return Err("AssertionError");
    }
    let head: String = color.chars().take(7).collect();
    Ok(format!("{head}{alpha:02x}"))
}

pub fn transparency_to_alpha(value: f64) -> i64 {
    let v = value.max(0.0).min(1.0);
    round_half_even((1.0 - v) * 255.0) as i64
}

pub fn is_dark_color(color: &str, dark: f64) -> Res<bool> {
    let rgb = hex_to_rgb_lenient(color)?;
    Ok(luminance(rgb) <= dark)
}

/// `RGB.from_hex`: no length check, alpha ignored.
fn hex_to_rgb_lenient(s: &str) -> Res<[i64; 3]> {
    let chars: Vec<char> = s.trim_start_matches('#').chars().collect();
    Ok([int16(&slice(&chars, 0, 2))?, int16(&slice(&chars, 2, 4))?, int16(&slice(&chars, 4, 6))?])
}

pub fn layout_colors(bg: &Value, fg: &Value, dark_background: &Value) -> Res<Value> {
    if !is_valid_color(bg)? {
        return Err("ValueError");
    }
    let bg_s = bg.as_str().unwrap();
    let bg_rgb: String = bg_s.chars().take(7).collect();
    let mut has_dark = is_dark_color(&bg_rgb, 0.2)?;
    let default_color = if fg.is_null() {
        if has_dark { "#ffffff" } else { "#000000" }.to_string()
    } else {
        if !is_valid_color(fg)? {
            return Err("ValueError");
        }
        fg.as_str().unwrap().to_string()
    };
    if let Some(d) = dark_background.as_bool() {
        has_dark = d;
    }
    Ok(json!([bg_s, default_color, has_dark]))
}

pub fn run(args: &[Value]) -> Res<Value> {
    let op = args[0].as_str().unwrap();
    match op {
        "is_valid_color" => is_valid_color(&args[1]).map(|b| json!(b)),
        "rgb_to_hex" => rgb_to_hex(&args[1]).map(|s| json!(s)),
        "hex_to_rgb" => hex_to_rgb(args[1].as_str().unwrap()).map(|v| json!(v)),
        "set_color_alpha" => set_color_alpha(args[1].as_str().unwrap(), args[2].as_i64().unwrap()).map(|s| json!(s)),
        "transparency_to_alpha" => Ok(json!(transparency_to_alpha(args[1].as_f64().unwrap()))),
        "is_dark_color" => {
            let dark = args.get(2).and_then(|v| v.as_f64()).unwrap_or(0.2);
            is_dark_color(args[1].as_str().unwrap(), dark).map(|b| json!(b))
        }
        "layout_colors" => layout_colors(&args[1], &args[2], &args[3]),
        _ => panic!("props op {op}"),
    }
}
