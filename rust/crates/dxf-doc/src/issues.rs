//! Issue regressions: #557 dimstyle `dimtxsty` handle (group 340) on export.

use crate::drawing::Drawing;
use crate::entitydb::Res;
use crate::pyval::PyVal;
use crate::tables::DIMSTYLE;
use serde_json::{json, Value};

/// Handle of the text style referenced by dimstyle `name`, as exported in
/// group 340 (`null` when the dimstyle has none).
pub fn dimstyle_style_handle(doc: &mut Drawing, name: &str) -> Res<Value> {
    let version = doc.version.clone();
    let ids = doc.tables.get(DIMSTYLE, &PyVal::Str(name.to_string()))?;
    doc.tables.export_table(DIMSTYLE, &version)?;
    let ns = &doc.tables.db.records[ids[0]].entity.ns;
    Ok(match ns.get("dimtxsty_handle", Value::Null) {
        Ok(v) => v,
        Err(_) => json!(null),
    })
}
