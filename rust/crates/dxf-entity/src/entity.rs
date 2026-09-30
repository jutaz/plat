//! Generic entity lifecycle mirroring `DXFEntity` (`src/ezdxf/entities/dxfentity.py`).
//!
//! A schema-driven entity: loads namespaces from tag structures, stores
//! app-data/XDATA/reactors, exports version-gated tag streams, and tracks
//! the alive/destroyed lifecycle. Per-entity export ordering comes from the
//! payload subclass definitions; entity-specific overrides (proxy graphics,
//! extension dictionaries) are out of scope.

use crate::attr::Schema;
use crate::ns::Namespace;
use crate::pipeline::{parse_mapping, MappingEntry};
use dxf_codec::tag::TagValue;
use dxf_codec::text::{items_from_json, CompiledItem};
use dxf_codec::xtags::XTags;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

use crate::pipeline::DXF12;

pub const ACAD_REACTORS: &str = "{ACAD_REACTORS";

#[derive(Debug, Clone)]
pub struct SubDef {
    pub marker: Option<String>,
    pub attrs: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Entity {
    pub dxftype: String,
    pub ns: Namespace,
    pub appdata: Vec<(String, Vec<CompiledItem>)>,
    pub xdata: Vec<(String, Vec<CompiledItem>)>,
    pub reactors: HashSet<String>,
    pub alive: bool,
}

fn uniform_appid(appid: &str) -> String {
    if appid.starts_with('{') {
        appid.to_string()
    } else {
        format!("{{{appid}")
    }
}

fn str_value(item: &CompiledItem) -> Option<&str> {
    match item {
        CompiledItem::Tag(t) => match &t.value {
            TagValue::Str(s) => Some(s),
            _ => None,
        },
        _ => None,
    }
}

fn parse_hex_handle(handle: &str) -> Result<u64, String> {
    u64::from_str_radix(handle, 16).map_err(|_| "ValueError".to_string())
}

impl Entity {
    /// Mirrors `DXFEntity.load_tags` + the simple attribute loader:
    /// namespaces fill from all subclasses, app-data/XDATA/reactors split
    /// out like `setup_app_data`, invalid XDATA codes stripped like
    /// `XData.safe_init`.
    pub fn load(
        dxftype: &str,
        schema: Schema,
        mapping: &HashMap<i32, MappingEntry>,
        structure: &XTags,
    ) -> Self {
        let mut ns = Namespace::new(schema);
        // Rewire mirror: handle/owner come from the base-class tags.
        let handle_code = if dxftype == "DIMSTYLE" { 105 } else { 5 };
        if let Some(base) = structure.subclasses.first() {
            let mut handle: Option<Value> = None;
            let mut owner: Option<Value> = None;
            for item in base {
                match item {
                    CompiledItem::Tag(t) if t.code == handle_code => {
                        handle = Some(t.value.to_json());
                        if owner.is_some() {
                            break;
                        }
                    }
                    CompiledItem::Tag(t) if t.code == 330 => {
                        owner = Some(t.value.to_json());
                        if handle.is_some() {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(h) = handle {
                ns.unprotected_set("handle", h);
            }
            if let Some(o) = owner {
                ns.unprotected_set("owner", o);
            }
        }
        // Simple loader over all subclasses: unique string names only,
        // "*"-marked names skipped, validity checks bypassed.
        for group in &structure.subclasses {
            for item in group {
                let code = match item {
                    CompiledItem::Tag(t) => t.code,
                    CompiledItem::Vertex(v) => v.code,
                    CompiledItem::Binary(b) => b.code,
                };
                let name = match mapping.get(&code) {
                    Some(MappingEntry::Single(name)) if !name.starts_with('*') => name,
                    _ => continue,
                };
                if let Ok(value) = loaded_value(item) {
                    ns.unprotected_set(name, value);
                }
            }
        }
        let mut entity = Self {
            dxftype: dxftype.to_string(),
            ns,
            appdata: Vec::new(),
            xdata: Vec::new(),
            reactors: HashSet::new(),
            alive: true,
        };
        for group in &structure.appdata {
            let appid = group.first().and_then(str_value).unwrap_or("").to_string();
            if appid == ACAD_REACTORS {
                // Reactors.from_tags: middle values, any code.
                entity.reactors = group[1..group.len().saturating_sub(1)]
                    .iter()
                    .filter_map(str_value)
                    .map(|s| s.to_string())
                    .collect();
            } else {
                // Extension-dict groups have no standalone store here and
                // are kept as plain app-data; no case covers them.
                entity.appdata.push((appid, group.clone()));
            }
        }
        for group in &structure.xdata {
            let stripped: Vec<CompiledItem> = group
                .iter()
                .filter(|t| dxf_codec::tag::is_valid_xdata_code(code_of(t)))
                .cloned()
                .collect();
            if let Some(first) = stripped.first() {
                let appid = str_value(first).unwrap_or("").to_string();
                entity.set_xdata_group(appid, stripped);
            }
        }
        entity
    }

    fn check_alive(&self) -> Result<(), String> {
        if self.alive {
            Ok(())
        } else {
            // The oracle loses `dxf` and raises plain AttributeError.
            Err("AttributeError".to_string())
        }
    }

    pub fn display(&self) -> Result<String, String> {
        self.check_alive()?;
        let handle = self.ns.attr("handle").unwrap_or(Value::Null);
        let handle = match handle {
            Value::Null => "None".to_string(),
            Value::String(s) => s,
            v => v.to_string(),
        };
        Ok(format!("{}(#{})", self.dxftype, handle))
    }

    /// Mirrors `export_dxf` without extension dictionaries.
    /// Payload order is authoritative (oracle export_entity order);
    /// canonicalize only strips the schemaless count callback (the
    /// lwpolyline runner splices count_tag explicitly).
    pub fn export(
        &self,
        defs: &[SubDef],
        writer_version: &str,
        write_handles: bool,
    ) -> Result<Vec<Value>, String> {
        let defs = Self::canonicalize(defs);
        self.export_filtered(&defs, &[], writer_version, write_handles)
    }

    fn canonicalize(defs: &[SubDef]) -> Vec<SubDef> {
        defs.iter().map(|sub| {
            let mut attrs = sub.attrs.clone();
            // Strip the schemaless count callback (the lwpolyline
            // runner writes count_tag from storage and splices it after
            // the AcDbPolyline marker); payload order is authoritative
            // for the rest.
            attrs.retain(|a| a != "count");
            SubDef { marker: sub.marker.clone(), attrs }
        }).collect()
    }

    /// Minimum DXF version gate per entity type (mirrors
    /// `MIN_DXF_VERSION_FOR_EXPORT`; LWPOLYLINE needs R2000+).
    fn min_version(&self) -> &str {
        match self.dxftype.as_str() {
            "LWPOLYLINE" => "AC1015",
            "ELLIPSE" | "XLINE" | "RAY" => "AC1015",
            "TOLERANCE" => "AC1015",
            "LIGHT" => "AC1021",
            "SUN" => "AC1021",
            "MULTILEADER" | "MLEADER" => "AC1015",
            "ACAD_PROXY_ENTITY" => "AC1015",
            "LAYOUT" => "AC1015",
            "XRECORD" | "SORTENTSTABLE" => "AC1015",
            "IDBUFFER" | "DICTIONARYVAR" | "GROUP" => "AC1015",
            "RASTERVARIABLES" => "AC1015",
            "VISUALSTYLE" => "AC1015",
            "MLEADERSTYLE" | "MLINESTYLE" => "AC1015",
            "IMAGEDEF" | "IMAGEDEF_REACTOR" | "PDFDEFINITION" | "DWFDEFINITION"
            | "DGNDEFINITION" | "UNDERLAYDEFINITION" => "AC1015",
            "WIPEOUTVARIABLES" | "OLE2FRAME" | "SPATIAL_FILTER" | "PLOTSETTINGS" => "AC1015",
            "BODY" | "REGION" | "3DSOLID" | "SURFACE" | "EXTRUDEDSURFACE"
            | "LOFTEDSURFACE" | "REVOLVEDSURFACE" | "SWEPTSURFACE" => "AC1015",
            "ARC_DIMENSION" => "AC1015",
            "LARGE_RADIAL_DIMENSION" => "AC1018",
            "CLASS" | "ACDBDICTIONARYWDFLT" | "ACDBPLACEHOLDER" | "VBA_PROJECT" => "AC1015",
            "FIELDLIST" | "LAYER_FILTER" => "AC1015",
            _ => DXF12,
        }
    }

    /// Export skipping the named attributes (e.g. callbacks the generic
    /// path cannot resolve; the caller writes them explicitly).
    pub fn export_without(
        &self,
        defs: &[SubDef],
        skip: &[&str],
        writer_version: &str,
        write_handles: bool,
    ) -> Result<Vec<Value>, String> {
        self.export_filtered(defs, skip, writer_version, write_handles)
    }

    fn export_filtered(
        &self,
        defs: &[SubDef],
        skip: &[&str],
        writer_version: &str,
        write_handles: bool,
    ) -> Result<Vec<Value>, String> {
        self.check_alive()?;
        // Entities below their minimum export version export nothing
        // (mirrors the MIN_DXF_VERSION_FOR_EXPORT gate in export_dxf).
        if writer_version < self.min_version() {
            return Ok(Vec::new());
        }
        let modern = writer_version > DXF12;
        let mut out = Vec::new();
        out.push(json!(["tag", 0, self.dxftype]));
        if modern {
            let handle_code = if self.dxftype == "DIMSTYLE" { 105 } else { 5 };
            out.push(json!(["tag", handle_code, self.ns.attr("handle").unwrap_or(Value::Null)]));
            for (_, group) in &self.appdata {
                out.extend(group.iter().map(|t| t.to_json()));
            }
            if !self.reactors.is_empty() {
                let mut handles: Vec<&String> = self.reactors.iter().collect();
                handles.sort_by_key(|h| parse_hex_handle(h).unwrap_or(0));
                out.push(json!(["tag", 102, ACAD_REACTORS]));
                for h in handles {
                    out.push(json!(["tag", 330, h]));
                }
                out.push(json!(["tag", 102, "}"]));
            }
            let owner = self.ns.get("owner", Value::Null).unwrap_or(Value::Null);
            out.push(json!(["tag", 330, if owner.is_null() { json!("0") } else { owner }]));
        } else if write_handles {
            // DIMSTYLE writes the handle as 105 in every version.
            let handle_code = if self.dxftype == "DIMSTYLE" { 105 } else { 5 };
            out.push(json!(["tag", handle_code, self.ns.attr("handle").unwrap_or(Value::Null)]));
        }
        for (index, sub) in defs.iter().enumerate() {
            if index == 0 {
                continue; // base group handled above
            }
            if modern {
                if let Some(marker) = &sub.marker {
                    out.push(json!(["tag", 100, marker]));
                }
            }
            let attrs: Vec<String> = sub.attrs.iter().filter(|a| !skip.contains(&a.as_str())).cloned().collect();
            out.extend(crate::pipeline::export_attribs(
                &self.ns_schema(defs),
                &self.ns_values(),
                &attrs,
                writer_version,
                true,
            )?);
        }
        for (_, group) in &self.xdata {
            out.extend(group.iter().map(|t| t.to_json()));
        }
        Ok(out)
    }

    fn ns_schema(&self, _defs: &[SubDef]) -> Schema {
        // The namespace already owns its schema; export needs it back.
        self.ns.schema_clone()
    }

    fn ns_values(&self) -> Map<String, Value> {
        self.ns.values_clone()
    }

    // -- namespace delegates (all require a live entity) --

    pub fn ns_attr(&self, key: &str) -> Result<Value, String> {
        self.check_alive()?;
        self.ns.attr(key).map_err(|e| e.to_string())
    }

    pub fn ns_set(&mut self, key: &str, value: Value) -> Result<(), String> {
        self.check_alive()?;
        self.ns.set(key, value).map_err(|e| e.to_string())
    }

    // -- app-data (mirrors DXFEntity.has/get/discard_app_data) --

    pub fn has_app_data(&self, appid: &str) -> Result<bool, String> {
        self.check_alive()?;
        let key = uniform_appid(appid);
        Ok(self.appdata.iter().any(|(k, _)| *k == key))
    }

    pub fn get_app_data(&self, appid: &str) -> Result<Vec<Value>, String> {
        self.check_alive()?;
        let key = uniform_appid(appid);
        for (k, group) in &self.appdata {
            if *k == key {
                // Content without first and last marker tags.
                return Ok(group[1..group.len().saturating_sub(1)]
                    .iter()
                    .map(|t| t.to_json())
                    .collect());
            }
        }
        Err("DXFValueError".to_string())
    }

    pub fn discard_app_data(&mut self, appid: &str) -> Result<(), String> {
        self.check_alive()?;
        let key = uniform_appid(appid);
        self.appdata.retain(|(k, _)| *k != key);
        Ok(())
    }

    // -- xdata (mirrors DXFEntity.has/get/set/discard_xdata) --

    pub fn has_xdata(&self, appid: &str) -> Result<bool, String> {
        self.check_alive()?;
        Ok(self.xdata.iter().any(|(k, _)| k == appid))
    }

    pub fn get_xdata(&self, appid: &str) -> Result<Vec<Value>, String> {
        self.check_alive()?;
        for (k, group) in &self.xdata {
            if k == appid {
                // Without the (1001, appid) marker tag.
                return Ok(group.iter().skip(1).map(|t| t.to_json()).collect());
            }
        }
        Err("DXFValueError".to_string())
    }

    /// Mirrors `XData.add`: marker auto-prepended when missing.
    pub fn set_xdata(&mut self, appid: &str, triples: &Value) -> Result<(), String> {
        self.check_alive()?;
        let items = items_from_json(triples).map_err(|e| e.to_string())?;
        let mut group = Vec::new();
        let marker = CompiledItem::Tag(dxf_codec::tag::DxfTag::new(
            1001,
            TagValue::Str(appid.to_string()),
        ));
        if items.first() != Some(&marker) {
            group.push(marker);
        }
        group.extend(items);
        self.set_xdata_group(appid.to_string(), group);
        Ok(())
    }

    fn set_xdata_group(&mut self, appid: String, group: Vec<CompiledItem>) {
        if let Some(slot) = self.xdata.iter_mut().find(|(k, _)| *k == appid) {
            slot.1 = group;
        } else {
            self.xdata.push((appid, group));
        }
    }

    pub fn discard_xdata(&mut self, appid: &str) -> Result<(), String> {
        self.check_alive()?;
        self.xdata.retain(|(k, _)| k != appid);
        Ok(())
    }

    // -- reactors --

    pub fn has_reactors(&self) -> Result<bool, String> {
        self.check_alive()?;
        Ok(!self.reactors.is_empty())
    }

    pub fn get_reactors(&self) -> Result<Vec<String>, String> {
        self.check_alive()?;
        let mut handles: Vec<String> = self.reactors.iter().cloned().collect();
        // Sorted by handle value like Reactors.get(); garbage ordering
        // would raise ValueError in the oracle.
        for h in &handles {
            parse_hex_handle(h)?;
        }
        handles.sort_by_key(|h| parse_hex_handle(h).unwrap_or(0));
        Ok(handles)
    }

    pub fn set_reactors(&mut self, handles: Vec<String>) -> Result<(), String> {
        self.check_alive()?;
        self.reactors = handles.into_iter().collect();
        Ok(())
    }

    pub fn append_reactor(&mut self, handle: &str) -> Result<(), String> {
        self.check_alive()?;
        self.reactors.insert(handle.to_string());
        Ok(())
    }

    pub fn discard_reactor(&mut self, handle: &str) -> Result<(), String> {
        self.check_alive()?;
        self.reactors.remove(handle);
        Ok(())
    }

    // -- lifecycle --

    pub fn destroy(&mut self) {
        if !self.alive {
            return;
        }
        self.alive = false;
        self.ns.clear();
        self.appdata.clear();
        self.xdata.clear();
        self.reactors.clear();
    }

    pub fn dxfattribs(&self, drop: &HashSet<String>) -> Result<Map<String, Value>, String> {
        self.check_alive()?;
        let mut out = Map::new();
        for (k, v) in self.ns.values_clone() {
            if !drop.contains(&k) {
                out.insert(k, v);
            }
        }
        Ok(out)
    }
}

fn code_of(item: &CompiledItem) -> i32 {
    match item {
        CompiledItem::Tag(t) => t.code,
        CompiledItem::Vertex(v) => v.code,
        CompiledItem::Binary(b) => b.code,
    }
}

/// Casts a loaded value like `cast_value(tag.code, tag.value)`.
pub fn loaded_value(item: &CompiledItem) -> Result<Value, String> {
    match item {
        CompiledItem::Tag(t) => dxf_codec::tag::cast_tag_value(t.code, &t.value.to_json())
            .map(|v| v.to_json())
            .map_err(|e| e.to_string()),
        CompiledItem::Vertex(v) => {
            if v.coords.len() != 2 && v.coords.len() != 3 {
                return Err("TypeError".to_string());
            }
            let mut xyz = v.coords.clone();
            while xyz.len() < 3 {
                xyz.push(0.0);
            }
            Ok(json!(xyz))
        }
        CompiledItem::Binary(b) => Ok(json!(b.to_hex_string())),
    }
}

/// Parses the entity payload pieces shared by load and session arms.
pub struct EntityDef {
    pub dxftype: String,
    pub schema: Schema,
    pub mapping: HashMap<i32, MappingEntry>,
    pub subclasses: Vec<SubDef>,
}

impl EntityDef {
    pub fn from_case(case: &Value) -> Result<Self, String> {
        let dxftype = case
            .get("dxftype")
            .and_then(|v| v.as_str())
            .ok_or("entity missing dxftype")?
            .to_string();
        let schema = Schema::from_json(case.get("schema").ok_or("entity missing schema")?)?;
        let mapping = parse_mapping(case.get("mapping").ok_or("entity missing mapping")?)?;
        let mut subclasses = Vec::new();
        for sub in case.get("subclasses").and_then(|v| v.as_array()).ok_or("entity missing subclasses")? {
            let marker = match sub.get("marker") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => Some(s.clone()),
                _ => return Err("subclass marker not str|null".into()),
            };
            let attrs: Vec<String> = sub
                .get("attrs")
                .and_then(|v| v.as_array())
                .ok_or("subclass missing attrs")?
                .iter()
                .filter_map(|n| n.as_str().map(|s| s.to_string()))
                .collect();
            subclasses.push(SubDef { marker, attrs });
        }
        Ok(Self { dxftype, schema, mapping, subclasses })
    }

    /// Vertex sub-definition for compound entities (POLYLINE): reads the
    /// `vertex_*` payload fields with dxftype VERTEX.
    pub fn from_vertex_case(case: &Value) -> Result<Self, String> {
        let schema = Schema::from_json(case.get("vertex_schema").ok_or("entity missing vertex_schema")?)?;
        let mapping = parse_mapping(case.get("vertex_mapping").ok_or("entity missing vertex_mapping")?)?;
        let mut subclasses = Vec::new();
        for sub in case.get("vertex_subclasses").and_then(|v| v.as_array()).ok_or("entity missing vertex_subclasses")? {
            let marker = match sub.get("marker") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => Some(s.clone()),
                _ => return Err("subclass marker not str|null".into()),
            };
            let attrs: Vec<String> = sub
                .get("attrs")
                .and_then(|v| v.as_array())
                .ok_or("subclass missing attrs")?
                .iter()
                .filter_map(|n| n.as_str().map(|s| s.to_string()))
                .collect();
            subclasses.push(SubDef { marker, attrs });
        }
        Ok(Self { dxftype: "VERTEX".to_string(), schema, mapping, subclasses })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attr::Schema;
    use dxf_codec::text::compile_text;
    use dxf_codec::xtags::XTags;
    use serde_json::json;

    fn test_schema() -> Schema {
        Schema::from_json(&json!({
            "handle": {"code": 5, "default": null, "optional": false, "xtype": null, "dxfversion": "AC1009"},
            "layer": {"code": 8, "default": "0", "optional": false, "xtype": null, "dxfversion": "AC1009"},
            "start": {"code": 10, "default": [0.0, 0.0, 0.0], "optional": false, "xtype": "point3d", "dxfversion": "AC1009"},
        }))
        .unwrap()
    }

    fn test_mapping() -> HashMap<i32, MappingEntry> {
        parse_mapping(&json!({"0": "dxftype", "5": "handle", "8": "layer", "10": "start"})).unwrap()
    }

    fn test_defs() -> Vec<SubDef> {
        vec![
            SubDef { marker: None, attrs: vec![] },
            SubDef {
                marker: Some("AcDbEntity".to_string()),
                attrs: vec!["layer".to_string()],
            },
        ]
    }

    fn load(text: &str) -> Entity {
        let structure = XTags::split(items(text)).unwrap();
        Entity::load("LINE", test_schema(), &test_mapping(), &structure)
    }

    fn items(text: &str) -> Vec<dxf_codec::text::CompiledItem> {
        compile_text(text).unwrap()
    }

    #[test]
    fn load_rewires_handles_and_attrs() {
        let entity = load("  0\nLINE\n  5\nAB\n330\nCD\n100\nAcDbEntity\n  8\nWalls\n");
        assert_eq!(entity.ns.attr("handle").unwrap(), json!("AB"));
        assert_eq!(entity.ns.attr("owner").unwrap(), json!("CD"));
        assert_eq!(entity.ns.attr("layer").unwrap(), json!("Walls"));
    }

    #[test]
    fn display_and_attrs() {
        let entity = load("  0\nLINE\n  5\nAB\n");
        assert_eq!(entity.display().unwrap(), "LINE(#AB)");
        let attrs = entity.dxfattribs(&["owner".into()].iter().cloned().collect()).unwrap();
        assert_eq!(attrs.get("handle"), Some(&json!("AB")));
        assert!(!attrs.contains_key("owner"));
    }

    #[test]
    fn reactors_roundtrip_sorted() {
        let structure = XTags::split(items(
            "  0\nLINE\n102\n{ACAD_REACTORS\n330\nB000\n330\nFF\n102\n}\n",
        ))
        .unwrap();
        let entity = Entity::load("LINE", test_schema(), &test_mapping(), &structure);
        assert!(entity.has_reactors().unwrap());
        assert_eq!(entity.get_reactors().unwrap(), vec!["FF", "B000"]);
        let exported = entity.export(&test_defs(), "AC1032", true).unwrap();
        assert!(exported.contains(&json!(["tag", 102, "{ACAD_REACTORS"])));
        assert!(exported.contains(&json!(["tag", 330, "FF"])));
    }

    #[test]
    fn xdata_set_get_discard_and_bad_codes_stripped() {
        let structure =
            XTags::split(items("  0\nLINE\n1001\nBAD\n 70\n5\n1000\nok\n")).unwrap();
        let mut entity = Entity::load("LINE", test_schema(), &test_mapping(), &structure);
        assert!(entity.has_xdata("BAD").unwrap());
        assert_eq!(
            entity.get_xdata("BAD").unwrap(),
            vec![json!(["tag", 1000, "ok"])]
        );
        entity
            .set_xdata("NEW", &json!([[ "tag", 1000, "new" ]]))
            .unwrap();
        assert_eq!(
            entity.get_xdata("NEW").unwrap(),
            vec![json!(["tag", 1000, "new"])]
        );
        entity.discard_xdata("NEW").unwrap();
        assert!(!entity.has_xdata("NEW").unwrap());
        assert_eq!(entity.get_xdata("NOPE"), Err("DXFValueError".to_string()));
    }

    #[test]
    fn appdata_content_and_destroy_kills_access() {
        let structure = XTags::split(items(
            "  0\nLINE\n102\n{MOZMAN\n330\nDEAD\n102\n}\n",
        ))
        .unwrap();
        let mut entity = Entity::load("LINE", test_schema(), &test_mapping(), &structure);
        assert!(entity.has_app_data("{MOZMAN").unwrap());
        assert_eq!(
            entity.get_app_data("{MOZMAN").unwrap(),
            vec![json!(["tag", 330, "DEAD"])]
        );
        entity.discard_app_data("{MOZMAN").unwrap();
        assert!(!entity.has_app_data("{MOZMAN").unwrap());
        entity.destroy();
        assert!(!entity.alive);
        assert_eq!(entity.display(), Err("AttributeError".to_string()));
        assert_eq!(entity.ns_attr("layer"), Err("AttributeError".to_string()));
        entity.destroy(); // second call is a no-op
        assert!(!entity.alive);
    }

}
