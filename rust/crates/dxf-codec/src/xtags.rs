//! Extended tag structures mirroring `src/ezdxf/lldxf/extendedtags.py`.
//!
//! Splits flat tags into subclasses, app-data, XDATA and embedded objects,
//! and flattens them back. Structures are built from `text::CompiledItem`,
//! so vertices and binary tags survive the round-trip as units.

use crate::text::{compile_text, CompiledItem};
use crate::tag::TagValue;
use serde_json::{json, Value};

pub const SUBCLASS_MARKER: i32 = 100;
pub const APP_DATA_MARKER: i32 = 102;
pub const EMBEDDED_OBJ_MARKER: i32 = 101;
pub const XDATA_MARKER: i32 = 1001;
const EMBEDDED_OBJ_STR: &str = "Embedded Object";

/// Error with the Python exception type name the oracle would raise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XError {
    Structure,
    Value,
    Key,
    Index,
}

impl std::fmt::Display for XError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Structure => write!(f, "DXFStructureError"),
            Self::Value => write!(f, "DXFValueError"),
            Self::Key => write!(f, "DXFKeyError"),
            Self::Index => write!(f, "IndexError"),
        }
    }
}

impl std::error::Error for XError {}

#[derive(Debug, Clone, PartialEq)]
pub struct XTags {
    pub subclasses: Vec<Vec<CompiledItem>>,
    pub appdata: Vec<Vec<CompiledItem>>,
    pub xdata: Vec<Vec<CompiledItem>>,
    pub embedded: Option<Vec<Vec<CompiledItem>>>,
}

fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

fn str_value_of(item: &CompiledItem) -> Option<&str> {
    match item {
        CompiledItem::Tag(t) => match &t.value {
            TagValue::Str(s) => Some(s),
            _ => None,
        },
        _ => None,
    }
}

fn is_app_data_marker(item: &CompiledItem) -> bool {
    code_of(item) == APP_DATA_MARKER
        && str_value_of(item).is_some_and(|v| v.starts_with('{'))
}

fn is_embedded_object_marker(item: &CompiledItem) -> bool {
    code_of(item) == EMBEDDED_OBJ_MARKER && str_value_of(item) == Some(EMBEDDED_OBJ_STR)
}

fn is_end_of_class(item: &CompiledItem) -> bool {
    match code_of(item) {
        SUBCLASS_MARKER | XDATA_MARKER => true,
        EMBEDDED_OBJ_MARKER => str_value_of(item) == Some(EMBEDDED_OBJ_STR),
        _ => false,
    }
}

impl XTags {
    pub fn empty() -> Self {
        Self {
            subclasses: Vec::new(),
            appdata: Vec::new(),
            xdata: Vec::new(),
            embedded: None,
        }
    }

    /// Mirrors `ExtendedTags(tags)`.
    pub fn split(items: Vec<CompiledItem>) -> Result<Self, XError> {
        let mut xt = Self::empty();
        let mut tags = items.into_iter();

        // Base class: collects AppData, ends at a class marker.
        let mut data = Vec::new();
        let mut pending: Option<CompiledItem> = loop {
            match tags.next() {
                None => {
                    xt.subclasses.push(data);
                    break None;
                }
                Some(t) if is_app_data_marker(&t) => {
                    let pos = xt.appdata.len();
                    data.push(placeholder(pos));
                    xt.collect_app_data(t, &mut tags)?;
                }
                Some(t) if is_end_of_class(&t) => {
                    xt.subclasses.push(data);
                    break Some(t);
                }
                Some(t) => data.push(t),
            }
        };

        while pending.as_ref().is_some_and(|t| code_of(t) == SUBCLASS_MARKER) {
            pending = xt.collect_subclass(pending.unwrap(), &mut tags);
        }
        while pending.as_ref().is_some_and(is_embedded_object_marker) {
            pending = xt.collect_embedded_object(pending.unwrap(), &mut tags);
        }
        while pending.as_ref().is_some_and(|t| code_of(t) == XDATA_MARKER) {
            pending = xt.collect_xdata(pending.unwrap(), &mut tags);
        }
        if pending.is_some() {
            return Err(XError::Structure);
        }
        Ok(xt)
    }

    /// Mirrors `ExtendedTags.from_text(text)`.
    pub fn from_text(text: &str) -> Result<Self, Value> {
        let items = compile_text(text).map_err(|e| json!({"error": e.to_string()}))?;
        Self::split(items).map_err(|e| json!({"error": e.to_string()}))
    }

    fn collect_app_data(
        &mut self,
        start: CompiledItem,
        tags: &mut std::vec::IntoIter<CompiledItem>,
    ) -> Result<(), XError> {
        // AppData can't contain XDATA or subclasses and only appears in
        // the first unnamed subclass.
        let start_name = str_value_of(&start).unwrap_or("");
        let suffix_close = format!("{}}}", start_name.get(1..).unwrap_or(""));
        let mut data = vec![start];
        loop {
            let tag = tags.next().ok_or(XError::Structure)?;
            let closed = code_of(&tag) == APP_DATA_MARKER
                && matches!(str_value_of(&tag), Some(v) if v == "}" || v == suffix_close);
            data.push(tag);
            if closed {
                self.appdata.push(data);
                return Ok(());
            }
        }
    }

    fn collect_subclass(
        &mut self,
        start: CompiledItem,
        tags: &mut std::vec::IntoIter<CompiledItem>,
    ) -> Option<CompiledItem> {
        // A subclass does NOT contain AppData or XDATA.
        let mut data = vec![start];
        loop {
            match tags.next() {
                None => {
                    self.subclasses.push(data);
                    return None;
                }
                Some(t) if is_end_of_class(&t) => {
                    self.subclasses.push(data);
                    return Some(t);
                }
                Some(t) => data.push(t),
            }
        }
    }

    fn collect_xdata(
        &mut self,
        start: CompiledItem,
        tags: &mut std::vec::IntoIter<CompiledItem>,
    ) -> Option<CompiledItem> {
        // XDATA is always at the end, even past an embedded object.
        let mut data = vec![start];
        loop {
            match tags.next() {
                None => {
                    self.xdata.push(data);
                    return None;
                }
                Some(t) if code_of(&t) == XDATA_MARKER => {
                    self.xdata.push(data);
                    return Some(t);
                }
                Some(t) => data.push(t),
            }
        }
    }

    fn collect_embedded_object(
        &mut self,
        start: CompiledItem,
        tags: &mut std::vec::IntoIter<CompiledItem>,
    ) -> Option<CompiledItem> {
        // Embedded object data is stored as-is, no sub-structure parsing.
        let embedded = self.embedded.get_or_insert_with(Vec::new);
        let mut data = vec![start];
        loop {
            match tags.next() {
                None => {
                    embedded.push(data);
                    return None;
                }
                Some(t) if is_embedded_object_marker(&t) || code_of(&t) == XDATA_MARKER => {
                    embedded.push(data);
                    return Some(t);
                }
                Some(t) => data.push(t),
            }
        }
    }

    /// Mirrors `ExtendedTags.__iter__`: subclasses with app-data placeholders
    /// expanded, then XDATA, then embedded objects.
    pub fn flatten(&self) -> Result<Vec<CompiledItem>, XError> {
        let mut out = Vec::new();
        for subclass in &self.subclasses {
            for tag in subclass {
                match tag {
                    CompiledItem::Tag(t)
                        if t.code == APP_DATA_MARKER && matches!(t.value, TagValue::Int(_)) =>
                    {
                        let TagValue::Int(i) = &t.value else {
                            unreachable!()
                        };
                        let group = self.appdata.get(*i as usize).ok_or(XError::Index)?;
                        out.extend(group.iter().cloned());
                    }
                    _ => out.push(tag.clone()),
                }
            }
        }
        for group in &self.xdata {
            out.extend(group.iter().cloned());
        }
        if let Some(embedded) = &self.embedded {
            for group in embedded {
                out.extend(group.iter().cloned());
            }
        }
        Ok(out)
    }

    pub fn to_json(&self) -> Value {
        let groups = |lists: &[Vec<CompiledItem>]| {
            lists
                .iter()
                .map(|g| g.iter().map(|t| t.to_json()).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        json!({
            "subclasses": groups(&self.subclasses),
            "appdata": groups(&self.appdata),
            "xdata": groups(&self.xdata),
            "embedded": self.embedded.as_ref().map(|e| groups(e)),
        })
    }

    /// Mirrors `get_subclass(name, pos)`.
    pub fn get_subclass(&self, name: &str, pos: usize) -> Result<&Vec<CompiledItem>, XError> {
        for (index, subclass) in self.subclasses.iter().enumerate() {
            if index < pos {
                continue;
            }
            // Ignore empty subclasses, like Python ignores IndexError.
            if subclass.first().is_some_and(|t| str_value_of(t) == Some(name)) {
                return Ok(subclass);
            }
        }
        Err(XError::Key)
    }

    /// Mirrors `get_xdata(appid)`.
    pub fn get_xdata(&self, appid: &str) -> Result<&Vec<CompiledItem>, XError> {
        for group in &self.xdata {
            if group.first().is_some_and(|t| str_value_of(t) == Some(appid)) {
                return Ok(group);
            }
        }
        Err(XError::Value)
    }

    pub fn has_xdata(&self, appid: &str) -> bool {
        self.get_xdata(appid).is_ok()
    }

    /// Mirrors `get_app_data(appid)`, markers included.
    pub fn get_app_data(&self, appid: &str) -> Result<&Vec<CompiledItem>, XError> {
        for group in &self.appdata {
            if group.first().is_some_and(|t| str_value_of(t) == Some(appid)) {
                return Ok(group);
            }
        }
        Err(XError::Value)
    }
}

fn placeholder(pos: usize) -> CompiledItem {
    use crate::tag::DxfTag;
    CompiledItem::Tag(DxfTag::new(APP_DATA_MARKER, TagValue::Int(pos as i64)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::write_items;

    const ENTITY: &str = "  0\nLINE\n  5\nAB\n102\n{A\n330\n1A\n102\n}\n100\nAcDbLine\n  8\nL\n1001\nA\n1000\ns\n";

    fn items(text: &str) -> Vec<CompiledItem> {
        compile_text(text).unwrap()
    }

    #[test]
    fn splits_subclasses_appdata_xdata() {
        let xt = XTags::split(items(ENTITY)).unwrap();
        assert_eq!(xt.subclasses.len(), 2);
        assert_eq!(xt.appdata.len(), 1);
        assert_eq!(xt.xdata.len(), 1);
        assert!(xt.embedded.is_none());
    }

    #[test]
    fn placeholder_expands_on_flatten() {
        let xt = XTags::split(items(ENTITY)).unwrap();
        // (102, 0) placeholder sits where the app-data block was:
        assert!(xt.subclasses[0].iter().any(|t| t.to_json() == json!(["tag", 102, 0])));
        let flat = xt.flatten().unwrap();
        // ... and the block content comes back on iteration:
        assert!(flat.iter().any(|t| t.to_json() == json!(["tag", 330, "1A"])));
        assert!(!flat.iter().any(|t| t.to_json() == json!(["tag", 102, 0])));
    }

    #[test]
    fn roundtrip_is_identity() {
        let xt = XTags::split(items(ENTITY)).unwrap();
        assert_eq!(write_items(&xt.flatten().unwrap()), ENTITY);
    }

    #[test]
    fn unterminated_appdata_is_structure_error() {
        assert_eq!(
            XTags::split(items("  0\nX\n102\n{A\n330\n1A\n")),
            Err(XError::Structure)
        );
    }

    #[test]
    fn subclass_lookup() {
        let xt = XTags::split(items(ENTITY)).unwrap();
        assert!(xt.get_subclass("AcDbLine", 0).is_ok());
        assert_eq!(xt.get_subclass("Nope", 0), Err(XError::Key));
    }
}
