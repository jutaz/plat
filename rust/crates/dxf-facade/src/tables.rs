//! Table APIs: layers, linetypes, text styles.
//!
//! Error kinds (verified against the oracle): missing entry ->
//! `DXFTableEntryError` (`Table.get`), duplicate layer ->
//! `DXFTableEntryError` (`Table.new`), bad layer color -> `DXFValueError`,
//! unsupported entry attribute -> `DXFAttributeError`, text style without
//! `font` -> `TypeError` (required keyword of `TextstyleTable.add`). Python
//! has no unknown-table error for `get_table_entry`; `KeyError` is used.
//! Linetype/style `add` does not check duplicates in the oracle either.
use super::core::{err, Facade};
use super::{FacadeError, Json, Res};
use dxf_doc::entitydb::Id;
use dxf_doc::pyval::PyVal;
use dxf_doc::tabledefs::index_of;
use dxf_doc::tables::{LAYER, LTYPE, STYLE};
use serde_json::{Map, Value};

const HIDDEN_ATTRIBS: [&str; 2] = ["handle", "owner"];
const DEFAULT_LTYPE_PATTERN: [f64; 1] = [0.0];

fn invalid(message: &str) -> FacadeError {
    FacadeError::new("TypeError", message)
}

fn attribs_object(attribs: &Json) -> Res<Map<String, Value>> {
    match attribs {
        Value::Null => Ok(Map::new()),
        Value::Object(map) => Ok(map.clone()),
        _ => Err(invalid("attribs must be an object")),
    }
}

fn py(value: &Value) -> Res<PyVal> {
    PyVal::from_json(value).map_err(err)
}

fn take(map: &mut Map<String, Value>, key: &str) -> Res<Option<PyVal>> {
    map.remove(key).map(|v| py(&v)).transpose()
}

fn rest(map: Map<String, Value>) -> Res<Vec<(String, PyVal)>> {
    map.iter().map(|(k, v)| Ok((k.clone(), py(v)?))).collect()
}

impl Facade {
    fn entry_ids(&self, table: usize, name: &str) -> Res<Vec<Id>> {
        self.doc.tables.get(table, &PyVal::Str(name.to_string())).map_err(err)
    }

    fn entry_id(&self, table: usize, name: &str) -> Res<Id> {
        Ok(self.entry_ids(table, name)?[0])
    }

    fn entry_names(&self, table: usize) -> Res<Vec<String>> {
        let db = &self.doc.tables.db;
        let mut names = Vec::new();
        for id in self.doc.tables.iter_entries(table) {
            if let Value::String(name) = db.alive(id).map_err(err)?.entity.ns.attr("name").map_err(|e| err(dxf_doc::entitydb::ns_err(e)))? {
                names.push(name);
            }
        }
        Ok(names)
    }

    fn entry_json(&self, id: Id) -> Res<Json> {
        let db = &self.doc.tables.db;
        let record = db.alive(id).map_err(err)?;
        let mut out = Map::new();
        for (key, value) in record.entity.ns.ordered_items() {
            if !HIDDEN_ATTRIBS.contains(&key.as_str()) {
                out.insert(key, value);
            }
        }
        if let Some(pattern) = &record.pattern {
            let items: Vec<Value> = pattern.iter().map(|item| item.to_json()).collect();
            out.insert("pattern".to_string(), Value::Array(items));
        }
        Ok(Value::Object(out))
    }

    fn set_entry_attrib(&mut self, table: usize, name: &str, key: &str, value: Json) -> Res<()> {
        let id = self.entry_id(table, name)?;
        self.doc.tables.db.set_ns(id, key, value).map_err(err)
    }

    /// `doc.layers.get(name).dxf.<attr>`-style names; `tables` parity runner.
    pub fn layer_names(&self) -> Res<Vec<String>> {
        self.entry_names(LAYER)
    }

    /// `doc.layers.add(name, color=, linetype=, lineweight=, plot=, true_color=, dxfattribs=)`;
    /// `tables` parity runner (`add_layer`).
    pub fn add_layer(&mut self, name: &str, attribs: Json) -> Res<()> {
        let mut map = attribs_object(&attribs)?;
        let color = take(&mut map, "color")?;
        let linetype = take(&mut map, "linetype")?;
        let lineweight = take(&mut map, "lineweight")?;
        let plot = take(&mut map, "plot")?;
        let true_color = take(&mut map, "true_color")?;
        let extra = rest(map)?;
        self.doc
            .tables
            .add_layer(&PyVal::Str(name.to_string()), color, linetype, lineweight, plot, true_color, extra)
            .map_err(err)?;
        Ok(())
    }

    /// `doc.layers.get(name)`; `tables` parity runner. Missing -> `DXFTableEntryError`.
    pub fn layer(&self, name: &str) -> Res<Json> {
        self.entry_json(self.entry_id(LAYER, name)?)
    }

    /// `layer.set_dxf_attrib(key, value)`; namespace set covered by `tables`/entity runners.
    pub fn set_layer_attrib(&mut self, name: &str, key: &str, value: Json) -> Res<()> {
        self.set_entry_attrib(LAYER, name, key, value)
    }

    /// Linetype names; `tables` parity runner.
    pub fn linetype_names(&self) -> Res<Vec<String>> {
        self.entry_names(LTYPE)
    }

    /// `doc.linetypes.add(name, pattern, description=, length=, dxfattribs=)`;
    /// `tables` / `table_entries` parity runners. `pattern` is a float array
    /// (`[total, elem, ...]`) or a complex-linetype string.
    pub fn add_linetype(&mut self, name: &str, attribs: Json) -> Res<()> {
        let mut map = attribs_object(&attribs)?;
        let pattern = take(&mut map, "pattern")?.unwrap_or_else(|| PyVal::List(DEFAULT_LTYPE_PATTERN.iter().map(|v| PyVal::Float(*v)).collect()));
        let description = take(&mut map, "description")?;
        let length = match take(&mut map, "length")? {
            Some(value) => dxf_doc::pyval::py_float(&value).map_err(err)?,
            None => 0.0,
        };
        let extra = rest(map)?;
        self.doc
            .tables
            .add_ltype_len(&PyVal::Str(name.to_string()), pattern, description, length, extra)
            .map_err(err)?;
        Ok(())
    }

    /// `doc.linetypes.get(name)`; missing -> `DXFTableEntryError`.
    pub fn linetype(&self, name: &str) -> Res<Json> {
        self.entry_json(self.entry_id(LTYPE, name)?)
    }

    pub fn set_linetype_attrib(&mut self, name: &str, key: &str, value: Json) -> Res<()> {
        self.set_entry_attrib(LTYPE, name, key, value)
    }

    /// Text style names (shape-file entries have no name and are skipped).
    pub fn style_names(&self) -> Res<Vec<String>> {
        self.entry_names(STYLE)
    }

    /// `doc.styles.add(name, font=, dxfattribs=)`; `tables` parity runner.
    /// A missing `font` raises `TypeError` like the required Python keyword.
    pub fn add_style(&mut self, name: &str, attribs: Json) -> Res<()> {
        let mut map = attribs_object(&attribs)?;
        let font = take(&mut map, "font")?.ok_or_else(|| invalid("add_style() missing required keyword argument: 'font'"))?;
        let extra = rest(map)?;
        self.doc.tables.add_style(&PyVal::Str(name.to_string()), &font, extra).map_err(err)?;
        Ok(())
    }

    /// `doc.styles.get(name)`; missing -> `DXFTableEntryError`.
    pub fn style(&self, name: &str) -> Res<Json> {
        self.entry_json(self.entry_id(STYLE, name)?)
    }

    pub fn set_style_attrib(&mut self, name: &str, key: &str, value: Json) -> Res<()> {
        self.set_entry_attrib(STYLE, name, key, value)
    }

    /// `doc.<table>.get(name)` for any table name (LAYER, LTYPE, STYLE, APPID,
    /// DIMSTYLE, UCS, VIEW, VPORT, BLOCK_RECORD); case-insensitive table name.
    pub fn get_table_entry(&self, table: &str, name: &str) -> Res<Json> {
        let index = index_of(&table.to_uppercase()).ok_or_else(|| FacadeError::new("KeyError", format!("unknown table '{table}'")))?;
        self.entry_json(self.entry_id(index, name)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn facade() -> Facade {
        Facade::new("R2018").unwrap()
    }

    #[test]
    fn layers_add_get_set() {
        let mut f = facade();
        assert!(f.layer_names().unwrap().iter().any(|n| n == "0"));
        f.add_layer("Walls", json!({"color": 3, "linetype": "Continuous", "lineweight": 25})).unwrap();
        assert!(f.layer_names().unwrap().iter().any(|n| n == "Walls"));
        let layer = f.layer("walls").unwrap();
        assert_eq!(layer["name"], json!("Walls"));
        assert_eq!(layer["color"], json!(3));
        assert_eq!(layer["lineweight"], json!(25));

        f.set_layer_attrib("Walls", "color", json!(5)).unwrap();
        assert_eq!(f.layer("Walls").unwrap()["color"], json!(5));
        assert_eq!(f.get_table_entry("layer", "Walls").unwrap()["color"], json!(5));

        assert_eq!(f.layer("Nope").unwrap_err().kind, "DXFTableEntryError");
        assert_eq!(f.add_layer("Walls", json!({})).unwrap_err().kind, "DXFTableEntryError");
        assert_eq!(f.add_layer("Bad", json!({"color": 999})).unwrap_err().kind, "DXFValueError");
        assert_eq!(f.set_layer_attrib("Walls", "nope", json!(1)).unwrap_err().kind, "DXFAttributeError");
        assert_eq!(f.add_layer("X", json!(5)).unwrap_err().kind, "TypeError");
    }

    #[test]
    fn linetypes_add_get() {
        let mut f = facade();
        assert!(f.linetype_names().unwrap().iter().any(|n| n.eq_ignore_ascii_case("continuous")));
        f.add_linetype("DASHED", json!({"pattern": [0.75, 0.5, -0.25], "description": "Dashed"})).unwrap();
        assert!(f.linetype_names().unwrap().iter().any(|n| n == "DASHED"));
        let lt = f.linetype("dashed").unwrap();
        assert_eq!(lt["description"], json!("Dashed"));
        assert!(lt["pattern"].as_array().unwrap().len() >= 3);
        f.set_linetype_attrib("DASHED", "description", json!("Changed")).unwrap();
        assert_eq!(f.get_table_entry("LTYPE", "DASHED").unwrap()["description"], json!("Changed"));
        assert_eq!(f.linetype("Nope").unwrap_err().kind, "DXFTableEntryError");
    }

    #[test]
    fn styles_add_get() {
        let mut f = facade();
        assert!(f.style_names().unwrap().iter().any(|n| n.eq_ignore_ascii_case("standard")));
        f.add_style("Arial", json!({"font": "Arial.ttf", "height": 2.0})).unwrap();
        let style = f.style("arial").unwrap();
        assert_eq!(style["font"], json!("Arial.ttf"));
        assert_eq!(style["height"], json!(2.0));
        f.set_style_attrib("Arial", "height", json!(3.5)).unwrap();
        assert_eq!(f.style("Arial").unwrap()["height"], json!(3.5));
        assert_eq!(f.add_style("NoFont", json!({})).unwrap_err().kind, "TypeError");
        assert_eq!(f.style("Nope").unwrap_err().kind, "DXFTableEntryError");
    }

    #[test]
    fn generic_table_lookup_errors() {
        let f = facade();
        assert_eq!(f.get_table_entry("NOPE", "x").unwrap_err().kind, "KeyError");
        assert_eq!(f.get_table_entry("APPID", "ACAD").unwrap()["name"], json!("ACAD"));
    }
}
