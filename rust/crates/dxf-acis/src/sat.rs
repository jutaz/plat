//! ACIS SAT header, record parsing and dumping (mirrors `ezdxf/acis/sat.py`, `hdr.py`).
//!
//! Entity graphs live in an arena (`Vec<Ent>`); pointers are arena ids.
//! Python identity (`entities.index(e)`, `e is NULL_PTR`) maps to arena ids.

use crate::consts::*;
use crate::pyfmt;

pub type Res<T> = Result<T, &'static str>;

#[derive(Clone, Debug)]
pub struct Header {
    pub version: i64,
    pub n_records: i64,
    pub n_entities: i64,
    pub flags: i64,
    pub product_id: String,
    pub acis_version: String,
    pub creation_date: Option<[i64; 6]>,
    pub units_in_mm: f64,
    pub asm_version: String,
    pub asm_end_marker: bool,
}

impl Header {
    pub fn new(builder_id: &str) -> Header {
        Header {
            version: MIN_EXPORT_VERSION,
            n_records: 0,
            n_entities: 0,
            flags: 0,
            product_id: builder_id.to_string(),
            acis_version: acis_version(MIN_EXPORT_VERSION).unwrap().to_string(),
            creation_date: None,
            units_in_mm: 1.0,
            asm_version: String::new(),
            asm_end_marker: false,
        }
    }

    pub fn has_asm_header(&self) -> bool {
        !self.asm_version.is_empty()
    }

    pub fn set_version(&mut self, version: i64) -> Res<()> {
        let v = acis_version(version).ok_or("ValueError")?;
        self.acis_version = v.to_string();
        self.version = version;
        self.asm_version = asm_version(version).unwrap_or("").to_string();
        Ok(())
    }

    fn date_str(&self) -> String {
        pyfmt::ctime(&self.creation_date.unwrap_or([1970, 1, 1, 0, 0, 0]))
    }

    fn header_str(&self) -> String {
        let p = self.product_id.chars().count();
        let a = self.acis_version.chars().count();
        let date = self.date_str();
        if self.version > 400 {
            format!("@{p} {} @{a} {} @{} {date} ", self.product_id, self.acis_version, date.chars().count())
        } else {
            format!("{p} {} {a} {} {} {date} ", self.product_id, self.acis_version, date.chars().count())
        }
    }

    pub fn dumps(&self) -> Vec<String> {
        vec![
            format!("{} {} {} {} ", self.version, self.n_records, self.n_entities, self.flags),
            self.header_str(),
            format!("{} 9.9999999999999995e-007 1e-010 ", pyfmt::fmt_g(self.units_in_mm)),
        ]
    }

    pub fn sat_end_marker(&self) -> String {
        if self.asm_end_marker {
            format!("{END_OF_ASM_DATA_SAT} ")
        } else {
            format!("{END_OF_ACIS_DATA_SAT} ")
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ref {
    Null,
    Id(usize),
}

#[derive(Clone, Debug)]
pub enum Tok {
    S(String),
    P(Ref),
}

#[derive(Clone, Debug)]
pub struct Ent {
    pub name: String,
    pub attr_ptr: String,
    pub id: i64,
    pub data: Vec<Tok>,
    pub attributes: Ref,
}

impl Ent {
    pub fn new(name: &str, id: i64, data: Vec<Tok>) -> Ent {
        Ent { name: name.into(), attr_ptr: "$-1".into(), id, data, attributes: Ref::Null }
    }
}

pub struct Builder {
    pub header: Header,
    pub arena: Vec<Ent>,
    pub bodies: Vec<usize>,
    pub entities: Vec<usize>,
}

impl Builder {
    pub fn new(header: Header) -> Builder {
        Builder { header, arena: vec![], bodies: vec![], entities: vec![] }
    }

    pub fn set_entities(&mut self, entities: Vec<usize>) {
        self.bodies = entities.iter().copied().filter(|i| self.arena[*i].name == "body").collect();
        self.entities = entities;
    }

    pub fn reorder_records(&mut self) {
        if self.entities.is_empty() {
            return;
        }
        let mut header: Vec<usize> = vec![];
        let mut rest: Vec<usize> = vec![];
        for &e in &self.entities {
            match self.arena[e].name.as_str() {
                "body" => header.push(e),
                "asmheader" => header.insert(0, e),
                _ => rest.push(e),
            }
        }
        header.extend(rest);
        self.entities = header;
    }

    pub fn dump_sat(&mut self) -> Res<Vec<String>> {
        self.reorder_records();
        self.header.n_entities = self.bodies.len() as i64 + self.header.has_asm_header() as i64;
        self.header.n_records = if self.header.version == 700 { 0 } else { self.entities.len() as i64 };
        let mut data = self.header.dumps();
        data.extend(build_str_records(&self.arena, &self.entities, self.header.version)?);
        data.push(self.header.sat_end_marker());
        Ok(data)
    }
}

pub fn build_str_records(arena: &[Ent], entities: &[usize], version: i64) -> Res<Vec<String>> {
    let ptr_str = |r: Ref| -> Res<String> {
        match r {
            Ref::Null => Ok("$-1".into()),
            Ref::Id(a) => entities
                .iter()
                .position(|e| *e == a)
                .map(|i| format!("${i}"))
                .ok_or("InvalidLinkStructure"),
        }
    };
    let mut out = vec![];
    for &i in entities {
        let e = &arena[i];
        let mut tokens = vec![e.name.clone(), ptr_str(e.attributes)?];
        if version >= 700 {
            tokens.push(e.id.to_string());
        }
        for d in &e.data {
            tokens.push(match d {
                Tok::S(s) => s.clone(),
                Tok::P(r) => ptr_str(*r)?,
            });
        }
        tokens.push("#".into());
        out.push(tokens.join(" "));
    }
    Ok(out)
}

pub fn parse_header_str(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut num = String::new();
    let mut collect: usize = 0;
    let mut token = String::new();
    for c in pyfmt::rstrip(s).chars() {
        if collect > 0 {
            token.push(c);
            collect -= 1;
            if collect == 0 {
                out.push(std::mem::take(&mut token));
            }
        } else if c == '@' {
            continue;
        } else if c.is_ascii_digit() {
            num.push(c);
        } else if c == ' ' && !num.is_empty() {
            collect = num.parse().unwrap_or(0);
            num.clear();
        }
    }
    out
}

pub fn parse_header(data: &[String], builder_id: &str) -> Res<(Header, Vec<String>)> {
    let mut h = Header::new(builder_id);
    let line0 = data.first().ok_or("IndexError")?;
    let tokens = pyfmt::split(line0);
    let first = tokens.first().ok_or("IndexError")?;
    h.version = pyfmt::int(first).ok_or("ValueError")? as i64;
    let mut seq = || -> Option<()> {
        h.n_records = pyfmt::int(tokens.get(1)?)? as i64;
        h.n_entities = pyfmt::int(tokens.get(2)?)? as i64;
        h.flags = pyfmt::int(tokens.get(3)?)? as i64;
        Some(())
    };
    let _ = seq();
    let tokens = parse_header_str(data.get(1).ok_or("IndexError")?);
    if let (Some(p), Some(a)) = (tokens.first(), tokens.get(1)) {
        h.product_id = p.clone();
        h.acis_version = a.clone();
    } else if let Some(p) = tokens.first() {
        h.product_id = p.clone();
    }
    if tokens.len() > 2 {
        if let Some(d) = pyfmt::strptime(&tokens[2]) {
            h.creation_date = Some(d);
        }
    }
    let tokens = pyfmt::split(data.get(2).ok_or("IndexError")?);
    if let Some(u) = tokens.first().and_then(|t| pyfmt::float(t)) {
        h.units_in_mm = u;
    }
    Ok((h, data[3..].to_vec()))
}

pub fn merge_record_strings(data: &[String]) -> Vec<String> {
    let mut lines: Vec<&str> = vec![];
    for line in data {
        if line.starts_with(END_OF_ACIS_DATA_SAT) || line.starts_with(BEGIN_OF_ACIS_HISTORY_DATA) {
            break;
        }
        lines.push(line);
    }
    lines
        .join(" ")
        .split('#')
        .map(|r| pyfmt::strip(r).to_string())
        .filter(|r| !r.is_empty())
        .collect()
}

pub fn parse_records(data: &[String]) -> Res<Vec<Vec<String>>> {
    let mut expected: i128 = 0;
    let mut records = vec![];
    for line in merge_record_strings(data) {
        let mut tokens = pyfmt::split(&line);
        let first = pyfmt::strip(&tokens[0]).to_string();
        if first.starts_with('-') {
            let num = -pyfmt::int(&first).ok_or("ValueError")?;
            if num != expected {
                return Err("ParsingError");
            }
            tokens.remove(0);
        }
        records.push(tokens);
        expected += 1;
    }
    Ok(records)
}

pub fn build_entities(records: &[Vec<String>], version: i64) -> Res<Vec<Ent>> {
    let mut out = vec![];
    for r in records {
        let name = r.first().ok_or("IndexError")?;
        let attr = r.get(1).ok_or("IndexError")?;
        let (id, data): (i64, &[String]) = if version >= 700 {
            let id = pyfmt::int(r.get(2).ok_or("IndexError")?).ok_or("ValueError")? as i64;
            (id, &r[3..])
        } else {
            (-1, &r[2..])
        };
        let mut e = Ent::new(name, id, data.iter().map(|s| Tok::S(s.clone())).collect());
        e.attr_ptr = attr.clone();
        out.push(e);
    }
    Ok(out)
}

fn resolve(s: &str, n: usize) -> Res<Ref> {
    let rest: String = s.chars().skip(1).collect();
    let num = pyfmt::int(&rest).ok_or("ValueError")?;
    if num == -1 {
        return Ok(Ref::Null);
    }
    let idx = if num < 0 { n as i128 + num } else { num };
    if idx < 0 || idx >= n as i128 {
        return Err("IndexError");
    }
    Ok(Ref::Id(idx as usize))
}

pub fn resolve_str_pointers(arena: &mut [Ent]) -> Res<()> {
    let n = arena.len();
    for i in 0..n {
        let attr = resolve(&arena[i].attr_ptr.clone(), n)?;
        arena[i].attributes = attr;
        arena[i].attr_ptr = "$-1".into();
        let mut data = vec![];
        for t in std::mem::take(&mut arena[i].data) {
            data.push(match t {
                Tok::S(s) if s.starts_with('$') => Tok::P(resolve(&s, n)?),
                other => other,
            });
        }
        arena[i].data = data;
    }
    Ok(())
}

pub fn parse_sat(data: &[String], builder_id: &str) -> Res<Builder> {
    let (header, rest) = parse_header(data, builder_id)?;
    let records = parse_records(&rest)?;
    let mut arena = build_entities(&records, header.version)?;
    resolve_str_pointers(&mut arena)?;
    let mut b = Builder::new(header);
    let n = arena.len();
    b.arena = arena;
    b.set_entities((0..n).collect());
    Ok(b)
}
