//! Node.js binding spike over `dxf_doc::Drawing` (sync API, LINE only).

use dxf_doc::entities::create_db_entry;
use dxf_doc::entitydb::Id;
use dxf_doc::layout_core;
use dxf_doc::tables::BLOCK_RECORD;
use dxf_doc::drawing::Drawing;
use dxf_doc::{PyErr, PyVal};
use napi::bindgen_prelude::Uint8Array;
use napi_derive::napi;
use serde_json::{json, Map, Value};

const MODEL_SPACE: &str = "*Model_Space";
const DEFAULT_VERSION: &str = "AC1027";

fn to_napi(e: PyErr) -> napi::Error {
    napi::Error::from_reason(e.to_string())
}

#[napi(object)]
pub struct EntityInfo {
    pub dxftype: String,
    pub handle: String,
    /// Spike only: attribs as a JSON object string. MVP: typed per-entity objects.
    pub attribs_json: String,
}

#[napi]
pub struct DxfDocument {
    inner: Drawing,
}

#[napi]
pub fn load_dxf(bytes: Uint8Array) -> napi::Result<DxfDocument> {
    Drawing::load(&bytes).map(|inner| DxfDocument { inner }).map_err(to_napi)
}

#[napi]
pub fn new_dxf(version: Option<String>) -> napi::Result<DxfDocument> {
    let version = version.unwrap_or_else(|| DEFAULT_VERSION.to_string());
    Drawing::new(&version).map(|inner| DxfDocument { inner }).map_err(to_napi)
}

impl DxfDocument {
    fn msp(&self) -> Result<Id, PyErr> {
        Ok(self.inner.tables.get(BLOCK_RECORD, &PyVal::Str(MODEL_SPACE.to_string()))?[0])
    }
}

fn point(name: &str, v: &[f64]) -> napi::Result<Value> {
    match v {
        [x, y] => Ok(json!([x, y, 0.0])),
        [x, y, z] => Ok(json!([x, y, z])),
        _ => Err(napi::Error::from_reason(format!("ValueError: {name} needs 2 or 3 numbers"))),
    }
}

#[napi]
impl DxfDocument {
    #[napi]
    pub fn write_string(&mut self) -> napi::Result<String> {
        self.inner.write_string().map_err(to_napi)
    }

    #[napi]
    pub fn entity_count(&self) -> napi::Result<u32> {
        let msp = self.msp().map_err(to_napi)?;
        Ok(layout_core::entities(&self.inner.tables.db, msp).len() as u32)
    }

    #[napi]
    pub fn entities(&self) -> napi::Result<Vec<EntityInfo>> {
        let db = &self.inner.tables.db;
        let msp = self.msp().map_err(to_napi)?;
        layout_core::entities(db, msp)
            .into_iter()
            .map(|id| {
                let entity = &db.records[id].entity;
                let attribs: Map<String, Value> = entity.ns.ordered_items().into_iter().collect();
                Ok(EntityInfo {
                    dxftype: entity.dxftype.clone(),
                    handle: db.handle_of(id).map_err(to_napi)?.unwrap_or_default(),
                    attribs_json: Value::Object(attribs).to_string(),
                })
            })
            .collect()
    }

    /// Adds a LINE to the modelspace and returns its handle.
    #[napi]
    pub fn add_line(&mut self, layer: String, start: Vec<f64>, end: Vec<f64>) -> napi::Result<String> {
        let attribs = vec![
            ("layer".to_string(), json!(layer)),
            ("start".to_string(), point("start", &start)?),
            ("end".to_string(), point("end", &end)?),
        ];
        let msp = self.msp().map_err(to_napi)?;
        let db = &mut self.inner.tables.db;
        let id = create_db_entry(db, "LINE", attribs).map_err(to_napi)?;
        layout_core::add_entity(db, msp, id).map_err(to_napi)?;
        Ok(db.handle_of(id).map_err(to_napi)?.unwrap_or_default())
    }
}
