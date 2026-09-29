//! Structure loader mirroring `load_dxf_structure` in
//! `src/ezdxf/lldxf/loader.py` and the `readfile()` file dispatch of
//! `src/ezdxf/filemanagement.py`.

use crate::codepage;
use crate::info::{dxf_file_info, is_dxf_stream};
use crate::tagger::{AsciiLoader, BinaryLoader, LoadError, TagCompiler};
use crate::text::CompiledItem;
use sha2::{Digest, Sha256};

/// One DXF structure entity: the tags from a `(0, ...)` tag up to the next.
pub type Entity = Vec<CompiledItem>;

/// Sections in first-insertion order; a repeated name replaces the value in
/// place, like assigning to an `OrderedDict` key.
pub type Sections = Vec<(String, Vec<Entity>)>;

const BINARY_SIGNATURE: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\x00";

fn is_tag(item: &CompiledItem, code: i32, value: &str) -> bool {
    matches!(item, CompiledItem::Tag(t) if t.code == code
        && matches!(&t.value, crate::TagValue::Str(s) if s == value))
}

fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

struct Builder {
    sections: Sections,
    section: Vec<Entity>,
    eof: bool,
}

impl Builder {
    fn inside_section(&self) -> bool {
        self.section.first().is_some_and(|e| is_tag(&e[0], 0, "SECTION"))
    }

    fn outside_section(&self) -> bool {
        !self.inside_section()
    }

    fn feed(&mut self, entity: Entity) -> Result<(), LoadError> {
        let head = &entity[0];
        if is_tag(head, 0, "SECTION") {
            if self.inside_section() {
                return Err(LoadError::DxfStructure);
            }
            self.section = vec![entity];
        } else if is_tag(head, 0, "ENDSEC") {
            if self.outside_section() {
                return Err(LoadError::DxfStructure);
            }
            let name = match self.section[0].get(1) {
                Some(CompiledItem::Tag(t)) if t.code == 2 => match &t.value {
                    crate::TagValue::Str(s) => s.clone(),
                    _ => return Err(LoadError::DxfStructure),
                },
                _ => return Err(LoadError::DxfStructure),
            };
            let section = std::mem::take(&mut self.section);
            match self.sections.iter_mut().find(|(n, _)| *n == name) {
                Some(slot) => slot.1 = section,
                None => self.sections.push((name, section)),
            }
        } else if is_tag(head, 0, "EOF") {
            self.eof = true;
        } else {
            self.section.push(entity);
        }
        Ok(())
    }
}

/// Mirrors `load_dxf_structure(tagger, ignore_missing_eof)`, consuming the
/// compiled tag stream lazily so tagger errors keep their Python ordering.
pub fn load_dxf_structure(
    tags: impl Iterator<Item = Result<CompiledItem, LoadError>>,
    ignore_missing_eof: bool,
) -> Result<Sections, LoadError> {
    let mut builder = Builder { sections: Vec::new(), section: Vec::new(), eof: false };
    let mut group: Option<Entity> = None;
    for item in tags {
        let item = item?;
        if code_of(&item) == 0 {
            if let Some(done) = group.take() {
                builder.feed(done)?;
            }
            group = Some(vec![item]);
        } else if let Some(open) = group.as_mut() {
            open.push(item);
        }
    }
    if let Some(done) = group.take() {
        builder.feed(done)?;
    }
    if builder.inside_section() {
        return Err(LoadError::DxfStructure);
    }
    if !builder.eof && !ignore_missing_eof {
        return Err(LoadError::DxfStructure);
    }
    Ok(builder.sections)
}

/// `readfile()` dispatch on raw file bytes, up to the section dict.
pub fn read_structure(data: &[u8]) -> Result<Sections, LoadError> {
    if data.starts_with(BINARY_SIGNATURE) {
        return load_dxf_structure(TagCompiler::new(BinaryLoader::new(data)), false);
    }
    if !is_dxf_stream(&codepage::decode_utf8_ignore(data)) {
        return Err(LoadError::Os);
    }
    let info = dxf_file_info(data)?;
    let text = codepage::decode(data, &info.encoding);
    load_dxf_structure(TagCompiler::new(AsciiLoader::new(&text, true)), false)
}

/// Structure of ASCII text (universal newlines), as `Drawing.read` sees it.
pub fn structure_of_text(text: &str, ignore_missing_eof: bool) -> Result<Sections, LoadError> {
    load_dxf_structure(TagCompiler::new(AsciiLoader::new(text, true)), ignore_missing_eof)
}

/// Structure of binary DXF data.
pub fn structure_of_binary(data: &[u8], ignore_missing_eof: bool) -> Result<Sections, LoadError> {
    load_dxf_structure(TagCompiler::new(BinaryLoader::new(data)), ignore_missing_eof)
}

/// Per-section summary compared against the oracle.
pub fn summarize(sections: &Sections) -> serde_json::Value {
    let list: Vec<serde_json::Value> = sections
        .iter()
        .map(|(name, entities)| {
            let mut hasher = Sha256::new();
            let mut tags = 0usize;
            for entity in entities {
                tags += entity.len();
                for item in entity {
                    hasher.update(item.dxfstr().as_bytes());
                }
            }
            let digest: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
            serde_json::json!([name, {"entities": entities.len(), "tags": tags, "sha256": digest}])
        })
        .collect();
    serde_json::Value::Array(list)
}
