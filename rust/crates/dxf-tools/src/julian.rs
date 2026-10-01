//! Port of `ezdxf.tools.juliandate`.
//!
//! Float op order mirrors the oracle statement for statement
//! (`floor()` per factor, `round()` to int seconds is banker's like
//! CPython). Datetimes cross the bridge as components; invalid dates
//! are a ValueError on both sides.

use crate::ToolError;

/// Python `round()` half-to-even returning an integer value.
pub fn round_half_even(v: f64) -> f64 {
    let r = v.round();
    if (v - v.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        return r - v.signum();
    }
    r
}

fn frac(number: f64) -> f64 {
    number - number.floor()
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn valid_date(y: i64, mo: i64, d: i64) -> bool {
    if !(1..=9999).contains(&y) || !(1..=12).contains(&mo) || d < 1 {
        return false;
    }
    let mut dim = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if is_leap(y) {
        dim[1] = 29;
    }
    d <= dim[(mo - 1) as usize]
}

fn valid_time(h: i64, mi: i64, s: i64) -> bool {
    (0..=23).contains(&h) && (0..=59).contains(&mi) && (0..=59).contains(&s)
}

pub fn juliandate(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> Result<f64, ToolError> {
    // The oracle builds a `datetime` first, so invalid components
    // raise ValueError before any math happens.
    if !valid_date(y, mo, d) || !valid_time(h, mi, s) {
        return Err(ToolError::Value);
    }
    let (yf, mof, df) = (y as f64, mo as f64, d as f64);
    let y2 = yf + (mof - 2.85) / 12.0;
    let a = (367.0 * y2).floor() - 1.75 * y2.floor() + df;
    let b = a.floor() - 0.75 * (y2 / 100.0).floor();
    let jd = b.floor() + 1721115.0;
    let seconds = h as f64 * 3600.0 + mi as f64 * 60.0 + s as f64;
    Ok(jd + seconds / 86400.0)
}

pub fn calendardate(jdate: f64) -> Result<[i64; 6], ToolError> {
    let z = jdate.floor();
    let a = if z < 2299161.0 {
        z
    } else {
        let g = ((z - 1867216.25) / 36524.25).floor();
        z + 1.0 + g - (g / 4.0).floor()
    };
    let b = a + 1524.0;
    let c = ((b - 122.1) / 365.25).floor();
    let dd = (365.25 * c).floor();
    let e = ((b - dd) / 30.6001).floor();
    let day = b - dd - (30.6001 * e).floor();
    let month = if e < 14.0 { e - 1.0 } else { e - 13.0 };
    let year = if month > 2.0 { c - 4716.0 } else { c - 4715.0 };
    let mut seconds = round_half_even(frac(jdate) * 86400.0) as i64;
    if seconds >= 86400 {
        seconds = 86399;
    }
    let hour = seconds / 3600;
    seconds %= 3600;
    let minute = seconds / 60;
    let second = seconds % 60;
    let (year, month, day) = (year as i64, month as i64, day as i64);
    if !valid_date(year, month, day) {
        return Err(ToolError::Value);
    }
    Ok([year, month, day, hour, minute, second])
}
