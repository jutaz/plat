//! Entity query (`EntityQueryParser` selector over modelspace or a layout).
//!
//! Error kinds (verified against the oracle): a malformed selector raises
//! pyparsing's `ParseException`; an invalid regex relation raises `error`
//! (`re.error`); an unknown layout raises `KeyError` (`Layouts.get`).
use super::core::{err, Facade};
use super::{EntityView, Res};
use dxf_doc::query;

const MODEL: &str = "Model";

impl Facade {
    /// `layout.query(selector)` = `EntityQuery(iter(layout), selector)`; covered
    /// by the `layout` parity runner (`query::build`, ops `q_*`). `None` = modelspace.
    pub fn query(&self, selector: &str, layout: Option<&str>) -> Res<Vec<EntityView>> {
        let record = self.record_of(layout.unwrap_or(MODEL))?;
        let db = &self.doc.tables.db;
        let ids = dxf_doc::layout_core::entities(db, record);
        let found = query::build(db, &ids, selector).map_err(err)?;
        self.views_of(&found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dxf_doc::factories::{self, Args, Attribs};
    use dxf_doc::pyval::PyVal;

    fn add(f: &mut Facade, op: &str, positional: Vec<PyVal>, layer: &str) {
        let record = f.record_of("Model").unwrap();
        let args = Args { positional, ..Args::default() };
        let attribs: Attribs = vec![("layer".to_string(), PyVal::Str(layer.to_string()))];
        let version = f.doc.version.clone();
        factories::add(&mut f.doc.tables.db, &version, record, op, &args, &attribs).unwrap();
    }

    fn pt(x: f64, y: f64) -> PyVal {
        PyVal::List(vec![PyVal::Float(x), PyVal::Float(y)])
    }

    fn sample() -> Facade {
        let mut f = Facade::new("R2018").unwrap();
        add(&mut f, "add_line", vec![pt(0.0, 0.0), pt(1.0, 1.0)], "Walls");
        add(&mut f, "add_line", vec![pt(0.0, 0.0), pt(2.0, 2.0)], "Doors");
        add(&mut f, "add_circle", vec![pt(0.0, 0.0), PyVal::Float(1.0)], "Walls");
        f
    }

    #[test]
    fn matches_by_type_and_attribute() {
        let f = sample();
        assert_eq!(f.query("*", None).unwrap().len(), 3);
        assert_eq!(f.query("LINE", None).unwrap().len(), 2);
        assert_eq!(f.query("LINE CIRCLE", Some("Model")).unwrap().len(), 3);
        let walls = f.query("*[layer==\"Walls\"]", None).unwrap();
        assert_eq!(walls.len(), 2);
        assert!(walls.iter().all(|e| e.attribs["layer"] == "Walls"));
        assert_eq!(f.query("LINE[layer==\"Walls\"]", None).unwrap().len(), 1);
    }

    #[test]
    fn no_match_and_empty_layout() {
        let f = sample();
        assert!(f.query("ARC", None).unwrap().is_empty());
        assert!(f.query("*[layer==\"Nope\"]", None).unwrap().is_empty());
        assert!(f.query("*", Some("Layout1")).unwrap().is_empty());
    }

    #[test]
    fn errors_use_oracle_kinds() {
        let f = sample();
        assert_eq!(f.query("LINE[", None).unwrap_err().kind, "ParseException");
        assert_eq!(f.query("[[", None).unwrap_err().kind, "ParseException");
        assert_eq!(f.query("LINE", Some("Nope")).unwrap_err().kind, "KeyError");
    }
}
