use crate::pynum::{py_round, PyErr};

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub name: String,
    pub args: Vec<Vec<u8>>,
}

const ESCAPE: u8 = 27;
const SEMICOLON: u8 = b';';
const PERCENT: u8 = b'%';
const MINUS: u8 = b'-';
const QUOTE_CHAR: u8 = b'"';
const DEFAULT_TEXT_TERMINATOR: u8 = 3;

fn enter_mode_len(s: &[u8], mut i: usize) -> usize {
    let get = |k: usize| s.get(k).copied();
    if get(i) != Some(ESCAPE) || get(i + 1) != Some(PERCENT) {
        return 0;
    }
    let mut length = 4;
    match get(i + 2) {
        None => return 0,
        Some(MINUS) => {
            i += 1;
            length = 5;
        }
        _ => {}
    }
    match (get(i + 2), get(i + 3)) {
        (Some(a), Some(b)) if 47 < a && a < 52 && b == b'B' => length,
        _ => 0,
    }
}

const KNOWN_START_SEQUENCES: [&[u8]; 6] = [b"BPIN", b"BP;IN", b"INPS", b"IN;PS", b"INDF", b"IN;DF"];

fn find_entry_point(s: &[u8], mut start: usize) -> usize {
    loop {
        let found = if start > s.len() {
            None
        } else {
            s[start..].windows(2).position(|w| w == [ESCAPE, PERCENT]).map(|p| p + start)
        };
        let Some(index) = found else {
            return s.len();
        };
        let length = enter_mode_len(s, index);
        if length != 0 {
            return index + length;
        }
        start += 2;
    }
}

fn make_command(cmd: &[u8]) -> Result<Command, PyErr> {
    if cmd.is_empty() {
        return Ok(Command { name: "NOOP".into(), args: vec![] });
    }
    let name = String::from_utf8(cmd[..cmd.len().min(2)].to_vec()).map_err(|_| "UnicodeDecodeError")?;
    let rest = if cmd.len() > 2 { &cmd[2..] } else { &[][..] };
    let args = if name == "PE" {
        vec![rest.iter().copied().filter(|&c| c > 32).collect()]
    } else {
        rest.split(|&c| c == b',').map(|a| a.to_vec()).collect()
    };
    Ok(Command { name, args })
}

pub fn hpgl2_commands(s: &[u8]) -> Result<Vec<Command>, PyErr> {
    let length = s.len();
    let mut text_terminator = DEFAULT_TEXT_TERMINATOR;
    let mut commands: Vec<Command> = vec![];

    let find_mark = |mut i: usize, mark: u8| -> usize {
        while i < length && s[i] != mark {
            i += 1;
        }
        i + 1
    };
    let find_terminator = |mut i: usize| -> usize {
        while i < length {
            let c = s[i];
            if c == QUOTE_CHAR {
                i = find_mark(i + 1, QUOTE_CHAR);
            } else if c.is_ascii_uppercase() || c == SEMICOLON || c == ESCAPE {
                break;
            }
            i += 1;
        }
        i
    };

    let mut index = if KNOWN_START_SEQUENCES.iter().any(|k| s.starts_with(k)) { 0 } else { find_entry_point(s, 0) };
    while index < length {
        let ch = s[index];
        let start = index;
        if ch == ESCAPE {
            index = find_entry_point(s, index);
            continue;
        }
        if ch <= 32 {
            index += 1;
            continue;
        }
        let index_plus_2 = index + 2;
        let chunk: &[u8];
        if index_plus_2 >= length {
            chunk = &s[index..];
            append(&mut commands, &mut text_terminator, chunk)?;
            break;
        }
        let command = &s[start..index_plus_2];
        if command == b"PE" {
            index = find_mark(index_plus_2, SEMICOLON);
            index -= 1;
        } else if command == b"LB" {
            index = find_mark(index_plus_2, text_terminator);
        } else {
            index = find_terminator(index_plus_2);
        }
        chunk = &s[start..index.min(length)];
        append(&mut commands, &mut text_terminator, chunk)?;
        if index < length && s[index] == SEMICOLON {
            index += 1;
        }
    }
    Ok(commands)
}

fn append(commands: &mut Vec<Command>, text_terminator: &mut u8, b: &[u8]) -> Result<(), PyErr> {
    if b.starts_with(b"DT") {
        *text_terminator = if b.len() > 2 { b[2] } else { DEFAULT_TEXT_TERMINATOR };
    } else {
        commands.push(make_command(b)?);
    }
    Ok(())
}

pub fn fractional_bits(decimal_places: f64) -> Result<i64, PyErr> {
    py_round(decimal_places * 3.33)
}

pub fn pe_encode(value: f64, frac_bits: i64, base: i64) -> Result<Vec<u8>, PyErr> {
    let mut v = value;
    if frac_bits != 0 {
        if !(0..=1023).contains(&frac_bits) {
            return Err("ValueError");
        }
        v *= 2f64.powi(frac_bits as i32);
    }
    let mut x = py_round(v)? as i128;
    if x >= 0 {
        x *= 2;
    } else {
        x = x.abs() * 2 + 1;
    }
    let base = base as i128;
    let mut chars: Vec<u8> = vec![];
    while x >= base {
        let (q, r) = (x.div_euclid(base), x.rem_euclid(base));
        x = q;
        chars.push((63 + r) as u8);
    }
    let last = if base == 64 { 191 + x } else { 95 + x };
    if !(0..256).contains(&last) {
        return Err("ValueError");
    }
    chars.push(last as u8);
    Ok(chars)
}

pub fn pe_decode(s: &[u8], frac_bits: i64, base: i64, start: usize) -> Result<(Vec<f64>, usize), PyErr> {
    if frac_bits < 0 {
        return Err("ValueError");
    }
    let n = 2f64.powi(frac_bits.min(2000) as i32);
    let terminator: i64 = if base == 64 { 191 } else { 95 };
    let mut values: Vec<f64> = vec![];
    let mut factors: Vec<i64> = vec![];
    for index in start..s.len() {
        let value = s[index] as i64;
        if value < 63 {
            return Ok((values, index));
        }
        if value >= terminator {
            factors.push(value - terminator);
            let mut x: i128 = 0;
            for f in factors.iter().rev() {
                x = x.wrapping_mul(base as i128).wrapping_add(*f as i128);
            }
            factors.clear();
            if x & 1 == 1 {
                x = -(x - 1);
            }
            x >>= 1;
            if frac_bits != 0 {
                values.push(x as f64 / n);
            } else {
                values.push(x as f64);
            }
        } else {
            factors.push(value - 63);
        }
    }
    Ok((values, s.len()))
}
