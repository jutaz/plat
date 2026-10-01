//! Port of `ezdxf.tools.pattern` (hatch pattern load/scale/parse,
//! PatternAnalyser).
//!
//! Decimal rounding goes through format/parse (probed identical to
//! `round(x, 10)`); `rotate_deg` follows the Cython atan2/hypot path
//! exactly; `(angle0 + angle) % 360` uses Python floormod semantics.
//! The 172-entry ISO table ships as embedded JSON (correctly-rounded
//! parse on both sides, so literals match bit-for-bit).

use crate::ToolError;
use std::collections::BTreeMap;

const ISO_JSON: &str = include_str!("iso_pattern.json");

#[derive(Debug, Clone)]
pub struct PatLine {
    pub angle: f64,
    pub base: (f64, f64),
    pub offset: (f64, f64),
    pub dashes: Vec<f64>,
}

pub type Pattern = BTreeMap<String, Vec<PatLine>>;

fn to_lines(raw: Vec<[serde_json::Value; 4]>) -> Vec<PatLine> {
    raw.into_iter()
        .map(|l| PatLine {
            angle: l[0].as_f64().unwrap(),
            base: (l[1][0].as_f64().unwrap(), l[1][1].as_f64().unwrap()),
            offset: (l[2][0].as_f64().unwrap(), l[2][1].as_f64().unwrap()),
            dashes: l[3].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect(),
        })
        .collect()
}

fn iso_table() -> Pattern {
    let raw: BTreeMap<String, Vec<[serde_json::Value; 4]>> =
        serde_json::from_str(ISO_JSON).expect("iso table");
    raw.into_iter().map(|(k, v)| (k, to_lines(v))).collect()
}

/// CPython `round(x, 10)` via format/parse (probed identical).
fn round10(v: f64) -> f64 {
    format!("{:.10}", v).parse().unwrap_or(v)
}

/// Cython `Vec2.rotate_deg`: atan2/hypot/from_angle path.
fn rotate_deg(x: f64, y: f64, angle_deg: f64) -> (f64, f64) {
    let a = y.atan2(x) + angle_deg * (std::f64::consts::PI / 180.0);
    let m = x.hypot(y);
    (a.cos() * m, a.sin() * m)
}

/// Python float `%` (floormod, sign follows the divisor).
fn py_mod(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r != 0.0 && ((r < 0.0) != (b < 0.0)) {
        r + b
    } else {
        r
    }
}

/// Python `round()` half-to-even returning an integer value.
fn round_half_even(v: f64) -> f64 {
    let r = v.round();
    if (v - v.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        return r - v.signum();
    }
    r
}

pub fn load(measurement: i64, factor: Option<f64>) -> Pattern {
    let f = factor.unwrap_or(if measurement == 1 { 1.0 } else { 1.0 / 25.4 });
    let table = iso_table();
    if f != 1.0 {
        scale_all(&table, f, 0.0)
    } else {
        table
    }
}

pub fn scale_pattern(lines: &[PatLine], factor: f64, angle: f64) -> Vec<PatLine> {
    lines
        .iter()
        .map(|l| {
            let (mut base, mut offset, mut angle0) = (l.base, l.offset, l.angle);
            if angle != 0.0 {
                base = rotate_deg(base.0, base.1, angle);
                offset = rotate_deg(offset.0, offset.1, angle);
                angle0 = py_mod(angle0 + angle, 360.0);
            }
            PatLine {
                angle: round10(angle0),
                base: (round10(base.0 * factor), round10(base.1 * factor)),
                offset: (round10(offset.0 * factor), round10(offset.1 * factor)),
                dashes: l.dashes.iter().map(|d| round10(d * factor)).collect(),
            }
        })
        .collect()
}

pub fn scale_all(table: &Pattern, factor: f64, angle: f64) -> Pattern {
    table.iter().map(|(k, v)| (k.clone(), scale_pattern(v, factor, angle))).collect()
}

fn tokenize(line: &str) -> Vec<String> {
    // split(",", maxsplit=1 if startswith("*") else -1)
    if let Some(rest) = line.strip_prefix('*') {
        match rest.find(',') {
            Some(i) => vec![format!("*{}", &rest[..i]), rest[i + 1..].to_string()],
            None => vec![line.to_string()],
        }
    } else {
        line.split(',').map(str::to_string).collect()
    }
}

fn parse_float(s: &str) -> Result<f64, ToolError> {
    // Python float() also strips whitespace and accepts inf/nan/underscores;
    // the fixtures only need plain decimals, but accept the common extras.
    let t: String = s.chars().filter(|c| *c != '_').collect();
    t.trim().parse().map_err(|_| ToolError::Value)
}

pub fn parse(content: &str) -> Result<Pattern, ToolError> {
    enum Row {
        Header(String),
        Data(Vec<f64>),
    }
    let mut token_lines: Vec<Vec<String>> = vec![];
    for raw in content.split('\n') {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        token_lines.push(tokenize(line));
    }
    // group into patterns, like _parse_pattern
    let mut groups: Vec<(String, Vec<Vec<f64>>)> = vec![];
    let mut current: Option<(String, Vec<Vec<f64>>)> = None;
    for line in token_lines {
        if line[0].starts_with('*') {
            if let Some(g) = current.take() {
                groups.push(g);
            }
            let name = line[0][1..].to_string();
            let _ = line.get(1).ok_or(ToolError::Value)?;
            current = Some((name, vec![]));
        } else {
            let mut floats = vec![];
            for e in &line {
                floats.push(parse_float(e)?);
            }
            match current.as_mut() {
                Some((_, rows)) => rows.push(floats),
                // data before any header: `pattern.append` on the
                // unbound name would raise NameError in the oracle;
                // `parse()` maps every Exception to ValueError.
                None => return Err(ToolError::Value),
            }
        }
    }
    if let Some(g) = current.take() {
        groups.push(g);
    }
    let _ = Row::Header(String::new());
    let mut out = Pattern::new();
    for (name, rows) in groups {
        let mut pat = vec![];
        for f in rows {
            if f.len() < 5 {
                return Err(ToolError::Value);
            }
            let (ox, oy) = (f[3], f[4]);
            let rounded: Vec<f64> = f.iter().map(|e| round10(*e)).collect();
            let angle = rounded[0];
            let (rx, ry) = rotate_deg(ox, oy, angle);
            pat.push(PatLine {
                angle,
                base: (rounded[1], rounded[2]),
                offset: (round10(rx), round10(ry)),
                dashes: rounded[5..].to_vec(),
            });
        }
        out.insert(name, pat);
    }
    Ok(out)
}

pub fn is_solid(dashes: &[f64]) -> bool {
    dashes.is_empty()
}

pub fn round_angle_15_deg(angle: f64) -> i64 {
    (round_half_even(py_mod(angle, 180.0) / 15.0) * 15.0) as i64
}

pub struct PatternAnalyser {
    lines: Vec<(i64, bool)>,
}

impl PatternAnalyser {
    pub fn new(pattern: &[PatLine]) -> PatternAnalyser {
        PatternAnalyser {
            lines: pattern
                .iter()
                .map(|l| (round_angle_15_deg(l.angle), is_solid(&l.dashes)))
                .collect(),
        }
    }

    pub fn has_angle(&self, angle: i64) -> bool {
        self.lines.iter().any(|(a, _)| *a == angle)
    }

    pub fn all_angles(&self, angle: i64) -> bool {
        self.lines.iter().all(|(a, _)| *a == angle)
    }

    pub fn has_line(&self, angle: i64, solid: bool) -> bool {
        self.lines.iter().any(|(a, s)| *a == angle && *s == solid)
    }

    pub fn all_lines(&self, angle: i64, solid: bool) -> bool {
        self.lines.iter().all(|(a, s)| *a == angle && *s == solid)
    }

    pub fn has_solid_line(&self) -> bool {
        self.lines.iter().any(|(_, s)| *s)
    }

    pub fn has_dashed_line(&self) -> bool {
        self.lines.iter().any(|(_, s)| !*s)
    }

    pub fn all_solid_lines(&self) -> bool {
        self.lines.iter().all(|(_, s)| *s)
    }

    pub fn all_dashed_lines(&self) -> bool {
        self.lines.iter().all(|(_, s)| !*s)
    }
}
