//! `Facade` core: open/save, layout entity access, attrib edit, extents, header.
//!
//! Error kinds (verified against the Python oracle with `ezdxf` from `src/`):
//! unknown layout -> `KeyError` (`Layouts.get`), unknown handle -> `KeyError`
//! (`entitydb[handle]`), unknown/invalid header var -> `DXFKeyError` /
//! `DXFValueError` (`Header.__getitem__/__setitem__`), unsupported entity
//! attribute -> `DXFAttributeError`, bad attribute value -> `ValueError`/
//! `DXFValueError`/`TypeError` (from the namespace validators), deleting an
//! entity that is not in its layout -> `ValueError`, accessing a destroyed
//! entity -> `AttributeError`.
use super::{BBox, EntityView, FacadeError, Json, Res};
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res as DocRes};
use dxf_doc::layout_core;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{to_json, BLOCK_RECORD};
use serde_json::{json, Map, Value};

const MODEL: &str = "Model";
const MODEL_SPACE_RECORD: &str = "*model_space";
const PAPER_SPACE_RECORD: &str = "*paper_space";
const HANDLE_ATTRIB: &str = "handle";

pub struct Facade {
    pub doc: Drawing,
}

pub(crate) fn err(e: PyErr) -> FacadeError {
    let kind = e.to_string();
    FacadeError::new(&kind, format!("{kind} raised by the document layer"))
}

fn doc_res<T>(r: DocRes<T>) -> Res<T> {
    r.map_err(err)
}

impl Facade {
    /// `ezdxf.new(version)`; covered by the `drawing_new` parity runner.
    pub fn new(version: &str) -> Res<Facade> {
        Ok(Facade { doc: doc_res(Drawing::new(version))? })
    }

    /// `ezdxf.readfile` on bytes; covered by the `drawing` parity runner.
    pub fn load(data: &[u8]) -> Res<Facade> {
        Ok(Facade { doc: doc_res(Drawing::load(data))? })
    }

    /// `Drawing.write` to a string; covered by the `drawing` / `drawing_new` runners.
    pub fn write_string(&mut self) -> Res<String> {
        doc_res(self.doc.write_string())
    }

    /// `Layouts.names()` (original case, insertion order); `collections` runner.
    pub fn layouts(&self) -> Res<Vec<String>> {
        Ok(self.doc.layout_names())
    }

    /// Block record of a layout (`Layouts.get`, then block layouts); unknown -> `KeyError`.
    pub(crate) fn record_of(&self, layout: &str) -> Res<Id> {
        if let Ok(found) = self.doc.layouts_get(layout) {
            return Ok(found.block_record);
        }
        let block = self.doc.blocks.get(&self.doc.tables, &PyVal::Str(layout.to_string())).ok().flatten();
        block.ok_or_else(|| FacadeError::new("KeyError", format!("layout or block '{layout}' does not exist")))
    }

    /// `EntityDB.get(handle)`; unknown -> `KeyError`.
    pub(crate) fn id_of(&self, handle: &str) -> Res<Id> {
        let key = handle.to_uppercase();
        self.doc
            .tables
            .db
            .get(&key)
            .ok_or_else(|| FacadeError::new("KeyError", format!("handle '{handle}' does not exist")))
    }

    /// Detached view; LWPOLYLINE points and MTEXT text live outside the
    /// namespace and are added as `points` / `text`.
    pub(crate) fn view_of(&self, id: Id) -> Res<EntityView> {
        let db = &self.doc.tables.db;
        let record = doc_res(db.alive(id))?;
        let mut attribs = Map::new();
        for (key, value) in record.entity.ns.ordered_items() {
            if key != HANDLE_ATTRIB {
                attribs.insert(key, value);
            }
        }
        match record.entity.dxftype.as_str() {
            "LWPOLYLINE" => {
                attribs.insert("points".to_string(), json!(record.extra.lw));
            }
            "MTEXT" => {
                attribs.insert("text".to_string(), json!(record.extra.text.as_deref().unwrap_or("")));
            }
            _ => {}
        }
        let handle = doc_res(db.handle_of(id))?.unwrap_or_default();
        Ok(EntityView { dxftype: record.entity.dxftype.clone(), handle, attribs: Value::Object(attribs) })
    }

    pub(crate) fn views_of(&self, ids: &[Id]) -> Res<Vec<EntityView>> {
        ids.iter().map(|&id| self.view_of(id)).collect()
    }

    /// `iter(layout)`; covered by the `layout` parity runner (`layout_core::entities`).
    pub fn entities(&self, layout: &str) -> Res<Vec<EntityView>> {
        let record = self.record_of(layout)?;
        self.views_of(&layout_core::entities(&self.doc.tables.db, record))
    }

    /// `entitydb[handle]`; `layout` runner. Destroyed entities raise `AttributeError`.
    pub fn entity(&self, handle: &str) -> Res<EntityView> {
        self.view_of(self.id_of(handle)?)
    }

    /// `entity.set_dxf_attrib(name, value)`; `Namespace.set` is covered by the entity runners.
    pub fn set_attrib(&mut self, handle: &str, name: &str, value: Json) -> Res<()> {
        let id = self.id_of(handle)?;
        doc_res(self.doc.tables.db.set_ns(id, name, value))
    }

    /// `layout.delete_entity(entity)` on the owning layout; `layout` runner (`delete_entity`).
    pub fn delete_entity(&mut self, handle: &str) -> Res<()> {
        let id = self.id_of(handle)?;
        let db = &mut self.doc.tables.db;
        let owner = match doc_res(db.alive(id))?.entity.ns.attr("owner") {
            Ok(Value::String(owner)) => owner,
            _ => return Err(FacadeError::new("DXFStructureError", "entity has no owner layout")),
        };
        let record = db
            .get(&owner)
            .ok_or_else(|| FacadeError::new("KeyError", format!("owner '{owner}' does not exist")))?;
        doc_res(layout_core::delete_entity(db, record, id))
    }

    /// `ezdxf.bbox.extents(layout)` (precise, `fast=False`); `None` = modelspace.
    /// Delegates to the `extents` parity code. An empty layout yields the
    /// oracle's empty box (`inf` corners) rather than an error.
    pub fn extents(&self, layout: Option<&str>) -> Res<BBox> {
        let record = self.record_of(layout.unwrap_or(MODEL))?;
        let (own, plain): (Vec<Value>, Vec<Value>) = self.specs_of(record)?.into_iter().partition(needs_primitive);
        let case = json!({
            "ty": "extents",
            "fast": false,
            "entities": plain,
            "blocks": self.block_specs()?,
        });
        let mut corners = Vec::new();
        let result = dxf_entity::extents::run(&case);
        if let Some(found) = ok_value(&result, "extents")? {
            corners.push(found);
        }
        for spec in own {
            let result = dxf_entity::primitives_more::run(&json!({"entity": spec}));
            if let Some(found) = ok_value(&result, "extents")?.map(|v| v["bbox"].clone()).filter(|b| !b.is_null()) {
                corners.push(found);
            }
        }
        let mut acc: Option<([f64; 3], [f64; 3])> = None;
        for found in &corners {
            let (min, max) = (point(&found[0])?, point(&found[1])?);
            acc = Some(match acc {
                None => (min, max),
                Some((lo, hi)) => (std::array::from_fn(|i| lo[i].min(min[i])), std::array::from_fn(|i| hi[i].max(max[i]))),
            });
        }
        Ok(match acc {
            Some((min, max)) => BBox { min, max },
            None => BBox { min: [f64::INFINITY; 3], max: [f64::INFINITY; 3] },
        })
    }

    fn specs_of(&self, record: Id) -> Res<Vec<Value>> {
        let db = &self.doc.tables.db;
        layout_core::entities(db, record).into_iter().map(|id| self.spec_of(id)).collect()
    }

    /// Entity in the `extents` runner's input format.
    fn spec_of(&self, id: Id) -> Res<Value> {
        let db = &self.doc.tables.db;
        let record = doc_res(db.alive(id))?;
        let attribs = Value::Object(record.entity.ns.values_clone());
        let mut spec = json!({"type": record.entity.dxftype, "attribs": attribs});
        match record.entity.dxftype.as_str() {
            "LWPOLYLINE" => spec["points"] = json!(record.extra.lw),
            "MTEXT" => spec["text"] = json!(record.extra.text.as_deref().unwrap_or("")),
            "SPLINE" => {
                let data = record.extra.spline.clone().unwrap_or_default();
                spec["fit_points"] = json!(data.fit_points);
                spec["control_points"] = json!(data.control_points);
                spec["knots"] = json!(data.knots);
                spec["weights"] = json!(data.weights);
            }
            "POLYLINE" => {
                let mut vertices = Vec::new();
                for &sub in &record.extra.subs {
                    if db.records[sub].entity.alive {
                        let values = Value::Object(db.records[sub].entity.ns.values_clone());
                        vertices.push(json!({"attribs": values}));
                    }
                }
                spec["vertices"] = Value::Array(vertices);
            }
            _ => {}
        }
        Ok(spec)
    }

    /// All user blocks (INSERT resolution for the extents code).
    fn block_specs(&self) -> Res<Value> {
        let db = &self.doc.tables.db;
        let mut blocks = Map::new();
        for record in self.doc.tables.iter_entries(BLOCK_RECORD) {
            let Ok(Value::String(name)) = db.alive(record).map(|r| r.entity.ns.attr("name")).map_err(err)? else {
                continue;
            };
            let lower = name.to_lowercase();
            if lower == MODEL_SPACE_RECORD || lower.starts_with(PAPER_SPACE_RECORD) {
                continue;
            }
            let base = match db.records[record].extra.block {
                Some(block) => db.records[block].entity.ns.attr("base_point").unwrap_or(Value::Null),
                None => Value::Null,
            };
            let mut entry = json!({"entities": self.specs_of(record)?});
            if !base.is_null() {
                entry["base_point"] = base;
            }
            blocks.insert(name, entry);
        }
        Ok(Value::Object(blocks))
    }

    /// `doc.header[name]`; `header` parity runner. Unknown var -> `DXFKeyError`.
    pub fn header(&self, name: &str) -> Res<Json> {
        let value = doc_res(self.doc.header.get_item(name))?;
        doc_res(to_json(&value))
    }

    /// `doc.header[name] = value`; `header` parity runner. Unknown var -> `DXFKeyError`,
    /// uncastable value -> `DXFValueError`.
    pub fn set_header(&mut self, name: &str, value: Json) -> Res<()> {
        let value = doc_res(PyVal::from_json(&value))?;
        doc_res(self.doc.header.set_item(name, &value))
    }
}

/// TEXT/MTEXT and fit-point-only SPLINE are measured by the `primitives_more`
/// code (monospace metrics), the `extents` runner knows neither.
fn needs_primitive(spec: &Value) -> bool {
    let empty = |key: &str| spec.get(key).and_then(Value::as_array).map_or(true, |a| a.is_empty());
    match spec["type"].as_str() {
        Some("TEXT" | "MTEXT") => true,
        Some("SPLINE") => empty("control_points") && !empty("fit_points"),
        _ => false,
    }
}

/// `value.ok` of a runner result; `None` when the box is empty.
fn ok_value(result: &Value, what: &str) -> Res<Option<Value>> {
    let value = &result["value"];
    if let Some(kind) = value.get("error").and_then(Value::as_str) {
        return Err(FacadeError::new(kind, format!("{kind} raised while computing {what}")));
    }
    Ok(Some(value["ok"].clone()).filter(|v| !v.is_null()))
}

fn point(v: &Value) -> Res<[f64; 3]> {
    let mut out = [0.0; 3];
    for (slot, item) in out.iter_mut().zip(v.as_array().into_iter().flatten()) {
        *slot = item.as_f64().ok_or_else(|| FacadeError::new("TypeError", "extents corner is not numeric"))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dxf_doc::factories::{self, Args, Attribs};

    fn floats(v: &[f64]) -> PyVal {
        PyVal::List(v.iter().map(|x| PyVal::Float(*x)).collect())
    }

    fn add_line(f: &mut Facade, layout: &str, start: [f64; 2], end: [f64; 2]) -> String {
        let record = f.record_of(layout).unwrap();
        let args = Args { positional: vec![floats(&start), floats(&end)], ..Args::default() };
        let attribs: Attribs = vec![("layer".to_string(), PyVal::Str("0".to_string()))];
        let version = f.doc.version.clone();
        let id = factories::add(&mut f.doc.tables.db, &version, record, "add_line", &args, &attribs).unwrap();
        f.doc.tables.db.handle_of(id).unwrap().unwrap()
    }

    #[test]
    fn layouts_listing_and_unknown_layout() {
        let f = Facade::new("R2018").unwrap();
        assert_eq!(f.layouts().unwrap(), vec!["Model", "Layout1"]);
        assert!(f.entities("Model").unwrap().is_empty());
        assert!(f.entities("model").unwrap().is_empty());
        assert_eq!(f.entities("Nope").unwrap_err().kind, "KeyError");
        assert_eq!(Facade::new("R9").err().unwrap().kind, "DXFVersionError");
    }

    #[test]
    fn attrib_set_get_and_errors() {
        let mut f = Facade::new("R2018").unwrap();
        let handle = add_line(&mut f, "Model", [0.0, 0.0], [3.0, 4.0]);
        let view = f.entity(&handle).unwrap();
        assert_eq!(view.dxftype, "LINE");
        assert_eq!(view.handle, handle);
        assert_eq!(view.attribs["end"], json!([3.0, 4.0, 0.0]));

        f.set_attrib(&handle, "layer", json!("Walls")).unwrap();
        f.set_attrib(&handle, "end", json!([1, 2, 3])).unwrap();
        let view = f.entity(&handle).unwrap();
        assert_eq!(view.attribs["layer"], json!("Walls"));
        assert_eq!(view.attribs["end"], json!([1.0, 2.0, 3.0]));

        assert_eq!(f.set_attrib(&handle, "nope", json!(1)).unwrap_err().kind, "DXFAttributeError");
        assert_eq!(f.set_attrib(&handle, "color", json!("x")).unwrap_err().kind, "ValueError");
        assert_eq!(f.set_attrib("FFFF", "layer", json!("a")).unwrap_err().kind, "KeyError");
        assert_eq!(f.entity("FFFF").unwrap_err().kind, "KeyError");
    }

    #[test]
    fn delete_entity_removes_from_layout() {
        let mut f = Facade::new("R2018").unwrap();
        let a = add_line(&mut f, "Model", [0.0, 0.0], [1.0, 1.0]);
        let b = add_line(&mut f, "Model", [0.0, 0.0], [2.0, 2.0]);
        assert_eq!(f.entities("Model").unwrap().len(), 2);
        f.delete_entity(&a).unwrap();
        let left = f.entities("Model").unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].handle, b);
        assert_eq!(f.entity(&a).unwrap_err().kind, "AttributeError");
        assert_eq!(f.delete_entity(&a).unwrap_err().kind, "AttributeError");
        assert_eq!(f.delete_entity("FFFF").unwrap_err().kind, "KeyError");
    }

    #[test]
    fn header_roundtrip() {
        let mut f = Facade::new("R2018").unwrap();
        assert_eq!(f.header("$ACADVER").unwrap(), json!("AC1032"));
        f.set_header("$INSUNITS", json!(4)).unwrap();
        assert_eq!(f.header("$INSUNITS").unwrap(), json!(4));
        f.set_header("$EXTMIN", json!([1.5, 2.5, 3.5])).unwrap();
        assert_eq!(f.header("$EXTMIN").unwrap(), json!([1.5, 2.5, 3.5]));
        assert_eq!(f.header("$NOPE").unwrap_err().kind, "DXFKeyError");
        assert_eq!(f.set_header("$NOPE", json!(1)).unwrap_err().kind, "DXFKeyError");
        assert_eq!(f.set_header("$INSUNITS", json!("x")).unwrap_err().kind, "DXFValueError");
    }

    #[test]
    fn write_and_load_roundtrip() {
        let mut f = Facade::new("R2018").unwrap();
        let handle = add_line(&mut f, "Model", [0.0, 0.0], [5.0, 0.0]);
        let text = f.write_string().unwrap();
        assert!(text.contains("LINE"));
        let g = Facade::load(text.as_bytes()).unwrap();
        let view = g.entity(&handle).unwrap();
        assert_eq!(view.dxftype, "LINE");
        assert_eq!(view.attribs["end"], json!([5.0, 0.0, 0.0]));
        assert_eq!(g.layouts().unwrap(), vec!["Model", "Layout1"]);
        assert_eq!(Facade::load(b"garbage").err().is_some(), true);
    }

    #[test]
    fn extents_of_layouts() {
        let mut f = Facade::new("R2018").unwrap();
        let empty = f.extents(None).unwrap();
        assert!(empty.min[0].is_infinite());
        add_line(&mut f, "Model", [-1.0, -2.0], [3.0, 4.0]);
        add_line(&mut f, "Model", [0.0, 0.0], [10.0, 1.0]);
        let b = f.extents(Some("Model")).unwrap();
        assert_eq!(b.min, [-1.0, -2.0, 0.0]);
        assert_eq!(b.max, [10.0, 4.0, 0.0]);
        assert_eq!(f.extents(Some("Layout1")).unwrap().min[0], f64::INFINITY);
        assert_eq!(f.extents(Some("Nope")).unwrap_err().kind, "KeyError");
    }
}
