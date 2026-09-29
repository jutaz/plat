//! Table entry definitions generated from the Python schemas
//! (`tools/export_table_defs.py` -> `data/table_defs.json`).

use dxf_entity::attr::Schema;
use dxf_entity::pipeline::MappingEntry;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

const RAW: &str = include_str!("../data/table_defs.json");

/// Fixed table order of the section (index into `TablesSection::tables`).
pub const ORDER: [&str; 9] =
    ["LAYER", "LTYPE", "APPID", "DIMSTYLE", "STYLE", "UCS", "VIEW", "VPORT", "BLOCK_RECORD"];

#[derive(Debug, Clone)]
pub struct ExportLayout {
    pub markers: Vec<String>,
    pub names: Vec<String>,
}

#[derive(Debug)]
pub struct TableDef {
    pub dxftype: String,
    pub fast: bool,
    pub handle_code: i32,
    pub schema: Schema,
    pub mapping: HashMap<i32, MappingEntry>,
    /// r12, r2000, r2007
    pub export: [Option<ExportLayout>; 3],
    pub default_attribs: Vec<(String, Value)>,
}

pub struct Defs {
    pub tables: Vec<TableDef>,
    pub head_schema: Schema,
    pub foreign_schema: Schema,
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .expect("string list")
        .iter()
        .map(|s| s.as_str().expect("string").to_string())
        .collect()
}

fn layout(v: &Value) -> Option<ExportLayout> {
    if v.is_null() {
        return None;
    }
    Some(ExportLayout { markers: strings(&v["markers"]), names: strings(&v["names"]) })
}

fn build() -> Defs {
    let raw: Value = serde_json::from_str(RAW).expect("table_defs.json");
    let entries = raw["entries"].as_object().expect("entries");
    let mut tables = Vec::new();
    for dxftype in ORDER {
        let e = &entries[dxftype];
        let mut mapping = HashMap::new();
        for pair in e["group_codes"].as_array().expect("group_codes") {
            let code = pair[0].as_i64().expect("code") as i32;
            let entry = match &pair[1] {
                Value::String(s) => MappingEntry::Single(s.clone()),
                other => MappingEntry::Multi(strings(other)),
            };
            mapping.insert(code, entry);
        }
        let default_attribs = e["default_attribs"]
            .as_object()
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        tables.push(TableDef {
            dxftype: dxftype.to_string(),
            fast: e["loader"] == "fast",
            handle_code: e["handle_code"].as_i64().expect("handle_code") as i32,
            schema: Schema::from_json(&e["schema"]).expect("schema"),
            mapping,
            export: [
                layout(&e["export"]["r12"]),
                layout(&e["export"]["r2000"]),
                layout(&e["export"]["r2007"]),
            ],
            default_attribs,
        });
    }
    let attr = |code: i32| json!({"code": code, "default": null, "optional": false, "xtype": null,
        "validator": null, "fixer": null, "dxfversion": "AC1009"});
    let mut foreign = Map::new();
    foreign.insert("handle".into(), attr(5));
    foreign.insert("owner".into(), attr(330));
    Defs {
        tables,
        head_schema: Schema::from_json(&raw["head_schema"]).expect("head schema"),
        foreign_schema: Schema::from_json(&Value::Object(foreign)).expect("foreign schema"),
    }
}

pub fn defs() -> &'static Defs {
    static DEFS: OnceLock<Defs> = OnceLock::new();
    DEFS.get_or_init(build)
}

pub fn index_of(dxftype: &str) -> Option<usize> {
    ORDER.iter().position(|t| *t == dxftype)
}

/// Loaded entity class of a `dxftype` name (table position or none).
pub fn export_layout<'a>(def: &'a TableDef, version: &str) -> Option<&'a ExportLayout> {
    let slot = if version == "AC1009" {
        0
    } else if version < "AC1021" {
        1
    } else {
        2
    };
    def.export[slot].as_ref()
}
