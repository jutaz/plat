//! Typed accessors for the common graphic attribs (`layer`, `color`,
//! `linetype`, `true_color`, `lineweight`, `ltscale`, `transparency`,
//! `invisible`), replacing stringly `set_attrib` for the frequent cases.
//!
//! Every setter goes through the same `Namespace.set` validation as
//! `set_attrib`, so error kinds are identical (e.g. layer "a<b" ->
//! `DXFValueError`); `set_color` is stricter, see there. Getters return the stored value or the DXF default
//! (`DXFNamespace.__getattr__`); entities without the attribute in their
//! schema raise `DXFAttributeError`.
use super::{FacadeError, Json, Res};
use crate::core::err;
use crate::core::Facade;
use dxf_doc::entitydb::ns_err as db_ns_err;
use dxf_entity::gfx_api;
use serde_json::json;

const LAYER: &str = "layer";
const COLOR: &str = "color";
const LINETYPE: &str = "linetype";
const TRUE_COLOR: &str = "true_color";
const LINEWEIGHT: &str = "lineweight";
const LTSCALE: &str = "ltscale";
const INVISIBLE: &str = "invisible";

const DEFAULT_LAYER: &str = "0";
const DEFAULT_COLOR: i32 = 256;
const MAX_ACI: i32 = 256;
const DEFAULT_LINETYPE: &str = "BYLAYER";
const DEFAULT_LINEWEIGHT: i32 = -1;
const DEFAULT_LTSCALE: f64 = 1.0;

fn ns_err(kind: &str) -> FacadeError {
    FacadeError::new(kind, format!("{kind} raised by the document layer"))
}

fn kind_of(e: String) -> FacadeError {
    ns_err(&e)
}

fn type_err(name: &str) -> FacadeError {
    FacadeError::new("TypeError", format!("stored '{name}' has an unexpected type"))
}

impl Facade {
    fn read_attr(&self, handle: &str, name: &str) -> Res<Json> {
        let id = self.id_of(handle)?;
        let record = self.doc.tables.db.alive(id).map_err(err)?;
        record.entity.ns.attr(name).map_err(|e| err(db_ns_err(e)))
    }

    fn read_str(&self, handle: &str, name: &str, default: &str) -> Res<String> {
        match self.read_attr(handle, name)? {
            Json::Null => Ok(default.to_string()),
            Json::String(s) => Ok(s),
            _ => Err(type_err(name)),
        }
    }

    fn read_int(&self, handle: &str, name: &str, default: i32) -> Res<i32> {
        match self.read_attr(handle, name)? {
            Json::Null => Ok(default),
            other => other.as_i64().and_then(|v| i32::try_from(v).ok()).ok_or_else(|| type_err(name)),
        }
    }

    /// `entity.dxf.layer` (named `entity_layer`: `layer(name)` is the table lookup in tables.rs).
    pub fn entity_layer(&self, handle: &str) -> Res<String> {
        self.read_str(handle, LAYER, DEFAULT_LAYER)
    }

    /// `entity.dxf.layer = name`; the layer need not exist, but the name is validated
    /// (`is_valid_layer_name`, else `DXFValueError`).
    pub fn set_layer(&mut self, handle: &str, name: &str) -> Res<()> {
        self.set_attrib(handle, LAYER, json!(name))
    }

    /// `entity.dxf.color`; default 256 (BYLAYER).
    pub fn color(&self, handle: &str) -> Res<i32> {
        self.read_int(handle, COLOR, DEFAULT_COLOR)
    }

    /// `entity.dxf.color = aci`; outside 0..=256 -> `DXFValueError`. Deliberately
    /// stricter than raw `set_attrib("color", ..)`, where the oracle's namespace fixer
    /// silently resets invalid values to 256 (and accepts 257).
    pub fn set_color(&mut self, handle: &str, aci: i32) -> Res<()> {
        if !(0..=MAX_ACI).contains(&aci) {
            return Err(FacadeError::new("DXFValueError", format!("invalid ACI color {aci}, expected 0..=256")));
        }
        self.set_attrib(handle, COLOR, json!(aci))
    }

    /// `entity.dxf.linetype` (named `entity_linetype`, see `entity_layer`); default "BYLAYER".
    pub fn entity_linetype(&self, handle: &str) -> Res<String> {
        self.read_str(handle, LINETYPE, DEFAULT_LINETYPE)
    }

    /// `entity.dxf.linetype = name`; the linetype need not exist.
    pub fn set_linetype(&mut self, handle: &str, name: &str) -> Res<()> {
        self.set_attrib(handle, LINETYPE, json!(name))
    }

    /// `entity.dxf.true_color` as `"0xRRGGBB"`; `None` when unset. (The parity
    /// runners carry the raw 24-bit int, i.e. the same value.)
    pub fn true_color(&self, handle: &str) -> Res<Option<String>> {
        let id = self.id_of(handle)?;
        let record = self.doc.tables.db.alive(id).map_err(err)?;
        if !record.entity.ns.hasattr(TRUE_COLOR) {
            return Ok(None);
        }
        match self.read_attr(handle, TRUE_COLOR)? {
            Json::Null => Ok(None),
            other => {
                let value = other.as_i64().ok_or_else(|| type_err(TRUE_COLOR))?;
                Ok(Some(format!("0x{:06X}", value & 0xFFFFFF)))
            }
        }
    }

    /// `entity.dxf.true_color = int`; accepts "0xRRGGBB", "#RRGGBB" or a
    /// decimal integer. Unparsable text -> `ValueError`.
    pub fn set_true_color(&mut self, handle: &str, value: &str) -> Res<()> {
        let text = value.trim();
        let parsed = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).or_else(|| text.strip_prefix('#')) {
            Some(hex) => i64::from_str_radix(hex, 16),
            None => text.parse::<i64>(),
        };
        let int = parsed.map_err(|_| FacadeError::new("ValueError", format!("invalid true color '{value}'")))?;
        self.set_attrib(handle, TRUE_COLOR, json!(int))
    }

    /// `del entity.dxf.true_color` (silent when unset).
    pub fn clear_true_color(&mut self, handle: &str) -> Res<()> {
        let id = self.id_of(handle)?;
        self.doc.tables.db.alive_mut(id).map_err(err)?.entity.ns.discard(TRUE_COLOR);
        Ok(())
    }

    /// `entity.dxf.lineweight`; default -1 (BYLAYER).
    pub fn lineweight(&self, handle: &str) -> Res<i32> {
        self.read_int(handle, LINEWEIGHT, DEFAULT_LINEWEIGHT)
    }

    /// `entity.dxf.lineweight = value`; invalid weights are fixed to the nearest valid one, as the oracle does.
    pub fn set_lineweight(&mut self, handle: &str, value: i32) -> Res<()> {
        self.set_attrib(handle, LINEWEIGHT, json!(value))
    }

    /// `entity.dxf.ltscale`; default 1.0.
    pub fn linetype_scale(&self, handle: &str) -> Res<f64> {
        match self.read_attr(handle, LTSCALE)? {
            Json::Null => Ok(DEFAULT_LTSCALE),
            other => other.as_f64().ok_or_else(|| type_err(LTSCALE)),
        }
    }

    /// `entity.dxf.ltscale = value`; non-positive values are rejected by the oracle validator (`DXFValueError`).
    pub fn set_linetype_scale(&mut self, handle: &str, value: f64) -> Res<()> {
        self.set_attrib(handle, LTSCALE, json!(value))
    }

    /// `DXFGraphic.transparency` as a float: 0.0 opaque .. 1.0 fully transparent;
    /// unset (by layer) and by-block both read 0.0. Use `set_attrib("transparency", int)` for the raw DXF int.
    pub fn transparency(&self, handle: &str) -> Res<f64> {
        let id = self.id_of(handle)?;
        let record = self.doc.tables.db.alive(id).map_err(err)?;
        gfx_api::transparency(&record.entity).map_err(kind_of)
    }

    /// `DXFGraphic.transparency = float` (stored as `int((1 - v) * 255) | 0x02000000`).
    pub fn set_transparency(&mut self, handle: &str, value: f64) -> Res<()> {
        let id = self.id_of(handle)?;
        let record = self.doc.tables.db.alive_mut(id).map_err(err)?;
        gfx_api::set_transparency(&mut record.entity, &json!(value)).map_err(kind_of)
    }

    /// Entity-level visibility only: `invisible == 0`. Layer off/frozen state is NOT consulted.
    pub fn is_visible(&self, handle: &str) -> Res<bool> {
        Ok(self.read_int(handle, INVISIBLE, 0)? == 0)
    }

    /// `entity.dxf.invisible = 0 | 1`.
    pub fn set_visible(&mut self, handle: &str, visible: bool) -> Res<()> {
        self.set_attrib(handle, INVISIBLE, json!(if visible { 0 } else { 1 }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dxf_doc::factories::{self, Args, Attribs};
    use dxf_doc::pyval::PyVal;

    fn line(f: &mut Facade) -> String {
        let record = f.record_of("Model").unwrap();
        let pt = |x: f64| PyVal::List(vec![PyVal::Float(x), PyVal::Float(x)]);
        let args = Args { positional: vec![pt(0.0), pt(1.0)], ..Args::default() };
        let version = f.doc.version.clone();
        let id = factories::add(&mut f.doc.tables.db, &version, record, "add_line", &args, &Attribs::new()).unwrap();
        f.doc.tables.db.handle_of(id).unwrap().unwrap()
    }

    fn fresh() -> (Facade, String) {
        let mut f = Facade::new("R2018").unwrap();
        let h = line(&mut f);
        (f, h)
    }

    #[test]
    fn typed_defaults() {
        let (f, h) = fresh();
        assert_eq!(f.entity_layer(&h).unwrap(), "0");
        assert_eq!(f.color(&h).unwrap(), 256);
        assert_eq!(f.entity_linetype(&h).unwrap(), "BYLAYER");
        assert_eq!(f.true_color(&h).unwrap(), None);
        assert_eq!(f.lineweight(&h).unwrap(), -1);
        assert_eq!(f.linetype_scale(&h).unwrap(), 1.0);
        assert_eq!(f.transparency(&h).unwrap(), 0.0);
        assert!(f.is_visible(&h).unwrap());
    }

    #[test]
    fn typed_roundtrips() {
        let (mut f, h) = fresh();
        f.set_layer(&h, "Walls").unwrap();
        f.set_color(&h, 3).unwrap();
        f.set_linetype(&h, "DASHED").unwrap();
        f.set_lineweight(&h, 25).unwrap();
        f.set_linetype_scale(&h, 2.5).unwrap();
        f.set_visible(&h, false).unwrap();
        assert_eq!(f.entity_layer(&h).unwrap(), "Walls");
        assert_eq!(f.color(&h).unwrap(), 3);
        assert_eq!(f.entity_linetype(&h).unwrap(), "DASHED");
        assert_eq!(f.lineweight(&h).unwrap(), 25);
        assert_eq!(f.linetype_scale(&h).unwrap(), 2.5);
        assert!(!f.is_visible(&h).unwrap());
        f.set_visible(&h, true).unwrap();
        assert!(f.is_visible(&h).unwrap());
        assert_eq!(f.entity(&h).unwrap().attribs["layer"], json!("Walls"));
        f.set_color(&h, 0).unwrap();
        f.set_color(&h, 256).unwrap();
    }

    #[test]
    fn typed_true_color() {
        let (mut f, h) = fresh();
        f.set_true_color(&h, "0xFF8000").unwrap();
        assert_eq!(f.true_color(&h).unwrap().as_deref(), Some("0xFF8000"));
        assert_eq!(f.entity(&h).unwrap().attribs["true_color"], json!(0xFF8000));
        f.set_true_color(&h, "#00000A").unwrap();
        assert_eq!(f.true_color(&h).unwrap().as_deref(), Some("0x00000A"));
        f.set_true_color(&h, "255").unwrap();
        assert_eq!(f.true_color(&h).unwrap().as_deref(), Some("0x0000FF"));
        f.clear_true_color(&h).unwrap();
        assert_eq!(f.true_color(&h).unwrap(), None);
        assert_eq!(f.set_true_color(&h, "red").unwrap_err().kind, "ValueError");
    }

    #[test]
    fn typed_transparency() {
        let (mut f, h) = fresh();
        f.set_transparency(&h, 0.5).unwrap();
        let raw = f.entity(&h).unwrap().attribs["transparency"].as_i64().unwrap();
        assert_eq!(raw, 127 | 0x0200_0000);
        assert!((f.transparency(&h).unwrap() - 0.5).abs() < 0.01);
        f.set_transparency(&h, 0.0).unwrap();
        assert_eq!(f.transparency(&h).unwrap(), 0.0);
        // raw by-block int reads as opaque; raw by-layer (unset) too
        f.set_attrib(&h, "transparency", json!(0x0100_0000)).unwrap();
        assert_eq!(f.transparency(&h).unwrap(), 0.0);
    }

    #[test]
    fn typed_validation_errors() {
        let (mut f, h) = fresh();
        for bad in [300, -1, 257] {
            assert_eq!(f.set_color(&h, bad).unwrap_err().kind, "DXFValueError");
        }
        f.set_color(&h, 5).unwrap();
        assert_eq!(f.set_color(&h, 300).unwrap_err().kind, "DXFValueError");
        assert_eq!(f.color(&h).unwrap(), 5);
        // raw set_attrib silently falls back to the default instead of raising
        f.set_attrib(&h, "color", json!(300)).unwrap();
        assert_eq!(f.color(&h).unwrap(), 256);
        assert_eq!(f.set_color("FFFF", 1).unwrap_err().kind, "KeyError");
        assert_eq!(f.entity_layer("FFFF").unwrap_err().kind, "KeyError");
        let raw = f.set_attrib(&h, "layer", json!("bad<name")).unwrap_err().kind;
        assert_eq!(f.set_layer(&h, "bad<name").unwrap_err().kind, raw);
        assert_eq!(raw, "DXFValueError");
        assert_eq!(f.entity_layer(&h).unwrap(), "0");
        f.set_linetype(&h, "NotDefinedYet").unwrap();
    }

    #[test]
    fn typed_destroyed_entity() {
        let (mut f, h) = fresh();
        f.delete_entity(&h).unwrap();
        assert_eq!(f.entity_layer(&h).unwrap_err().kind, "AttributeError");
        assert_eq!(f.set_color(&h, 1).unwrap_err().kind, "AttributeError");
    }
}
