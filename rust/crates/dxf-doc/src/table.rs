//! The HEADER variable table (`HEADER_VAR_MAP` in
//! `src/ezdxf/sections/headervars.py`), generated into
//! `data/header_vars.json` by `tools/export_header_vars.py`.

use crate::pyval::{PyErr, PyVal};
use std::collections::HashMap;
use std::sync::OnceLock;

const TABLE_JSON: &str = include_str!("../data/header_vars.json");

const DXF2010: &str = "AC1024";
const DXF2018: &str = "AC1032";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarKind {
    Single,
    Point2d,
    Point3d,
}

#[derive(Debug, Clone)]
pub struct VarDef {
    pub name: String,
    pub code: i32,
    pub kind: VarKind,
    pub mindxf: String,
    pub maxdxf: String,
    pub priority: i64,
    pub default: PyVal,
}

pub struct VarTable {
    defs: Vec<VarDef>,
    index: HashMap<String, usize>,
}

impl VarTable {
    /// Definitions in `HEADER_VAR_MAP` insertion order.
    pub fn defs(&self) -> &[VarDef] {
        &self.defs
    }

    pub fn get(&self, name: &str) -> Option<&VarDef> {
        self.index.get(name).map(|&i| &self.defs[i])
    }
}

fn parse_default(raw: &serde_json::Value, kind: VarKind) -> PyVal {
    match (raw, kind) {
        (serde_json::Value::Array(items), _) => PyVal::Tuple(
            items
                .iter()
                .map(|x| PyVal::Float(x.as_f64().expect("point default is numeric")))
                .collect(),
        ),
        (other, _) => PyVal::from_json(other).expect("scalar default"),
    }
}

pub fn table() -> &'static VarTable {
    static TABLE: OnceLock<VarTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(TABLE_JSON).expect("header_vars.json is valid");
        let mut defs = Vec::with_capacity(rows.len());
        for row in &rows {
            let kind = match row["kind"].as_str().expect("kind") {
                "single" => VarKind::Single,
                "point2d" => VarKind::Point2d,
                "point3d" => VarKind::Point3d,
                other => panic!("unknown header var kind {other}"),
            };
            defs.push(VarDef {
                name: row["name"].as_str().expect("name").to_string(),
                code: row["code"].as_i64().expect("code") as i32,
                kind,
                mindxf: row["mindxf"].as_str().expect("mindxf").to_string(),
                maxdxf: row["maxdxf"].as_str().expect("maxdxf").to_string(),
                priority: row["priority"].as_i64().expect("priority"),
                default: parse_default(&row["default"], kind),
            });
        }
        let index = defs.iter().enumerate().map(|(i, d)| (d.name.clone(), i)).collect();
        VarTable { defs, index }
    })
}

/// `version_specific_group_code(name, dxfversion)`; unknown names raise the
/// plain `KeyError` of the dict lookup.
pub fn version_specific_group_code(name: &str, dxfversion: &str) -> Result<i32, PyErr> {
    let def = table().get(name).ok_or(PyErr::KeyError)?;
    Ok(match name {
        "$ACADMAINTVER" => {
            if dxfversion < DXF2018 {
                70
            } else {
                90
            }
        }
        "$XCLIPFRAME" => {
            if dxfversion < DXF2010 {
                290
            } else {
                280
            }
        }
        _ => def.code,
    })
}
