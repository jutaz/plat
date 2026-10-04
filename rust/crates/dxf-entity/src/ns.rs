//! DXF attribute namespace mirroring `DXFNamespace`
//! (`src/ezdxf/entities/dxfns.py`).
//!
//! Values are stored as JSON; `set` casts through the group-code table like
//! `cast_value`, then validates like `DXFAttr.is_valid_value`, applying the
//! fixer or raising like `__setattr__`. Unknown names raise
//! `DXFAttributeError` on every access path, like the oracle.

use crate::attr::{FixerKind, Schema};
use dxf_codec::tag::cast_tag_value;
use dxf_codec::validate::fix_lineweight;
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

/// Error with the Python exception type name the oracle would raise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NsError {
    Attribute,
    DxfValue,
    Value,
    Type,
}

impl std::fmt::Display for NsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Attribute => write!(f, "DXFAttributeError"),
            Self::DxfValue => write!(f, "DXFValueError"),
            Self::Value => write!(f, "ValueError"),
            Self::Type => write!(f, "TypeError"),
        }
    }
}

impl std::error::Error for NsError {}

/// Attributes `update()` protects unless explicitly excluded.
pub fn default_excludes() -> HashSet<String> {
    ["handle", "owner"].iter().map(|s| s.to_string()).collect()
}

#[derive(Debug, Clone)]
pub struct Namespace {
    schema: Schema,
    /// Python dict: insertion ordered, keys interned (few attributes per entity).
    values: Vec<(Arc<str>, Value)>,
}

thread_local! {
    static KEYS: RefCell<HashSet<Arc<str>>> = RefCell::new(HashSet::new());
}

fn intern(key: &str) -> Arc<str> {
    KEYS.with(|keys| {
        let mut keys = keys.borrow_mut();
        if let Some(existing) = keys.get(key) {
            return existing.clone();
        }
        let new: Arc<str> = Arc::from(key);
        keys.insert(new.clone());
        new
    })
}

impl Namespace {
    pub fn new(schema: Schema) -> Self {
        // Mirrors construction: reset_handles() always seeds both keys.
        let values = vec![(intern("handle"), Value::Null), (intern("owner"), Value::Null)];
        Self { schema, values }
    }

    /// Existing attributes in Python dict insertion order.
    pub fn ordered_items(&self) -> Vec<(String, Value)> {
        self.values.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn store(&mut self, key: &str, value: Value) {
        match self.values.iter_mut().find(|(k, _)| &**k == key) {
            Some(slot) => slot.1 = value,
            None => self.values.push((intern(key), value)),
        }
    }

    fn drop_key(&mut self, key: &str) {
        self.values.retain(|(k, _)| &**k != key);
    }

    /// Mirrors `unprotected_set`: stores without any checks (loading path).
    pub fn unprotected_set(&mut self, key: &str, value: Value) {
        self.store(key, value);
    }

    /// Clears all values (destroy path).
    pub fn clear(&mut self) {
        self.values.clear();
    }

    pub fn schema_clone(&self) -> Schema {
        self.schema.clone()
    }

    pub fn values_clone(&self) -> Map<String, Value> {
        self.values.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn get_value(&self, key: &str) -> Option<&Value> {
        self.values.iter().find(|(k, _)| &**k == key).map(|(_, v)| v)
    }

    /// Drops the growth slack of the attribute store (after loading).
    pub fn shrink(&mut self) {
        self.values.shrink_to_fit();
    }

    pub fn hasattr(&self, key: &str) -> bool {
        self.get_value(key).is_some()
    }

    pub fn is_supported(&self, key: &str) -> bool {
        self.schema.is_supported(key)
    }

    fn def(&self, key: &str) -> Result<&crate::attr::DxfAttrDef, NsError> {
        self.schema.get(key).ok_or(NsError::Attribute)
    }

    /// Mirrors attribute access: existing value, else the DXF default.
    pub fn attr(&self, key: &str) -> Result<Value, NsError> {
        if let Some(value) = self.get_value(key) {
            return Ok(value.clone());
        }
        let def = self.def(key)?;
        Ok(def.default.clone().unwrap_or(Value::Null))
    }

    /// Mirrors `get(key, default)`: existing value, else the given default.
    pub fn get(&self, key: &str, default: Value) -> Result<Value, NsError> {
        if let Some(value) = self.get_value(key) {
            return Ok(value.clone());
        }
        self.def(key)?;
        Ok(default)
    }

    /// Mirrors `get_default(key)`: existing value, else the DXF default.
    pub fn get_default(&self, key: &str) -> Result<Value, NsError> {
        if let Some(value) = self.get_value(key) {
            return Ok(value.clone());
        }
        let def = self.def(key)?;
        Ok(def.default.clone().unwrap_or(Value::Null))
    }

    /// Casts a raw value the way `cast_value` does for `set`.
    fn cast(code: i32, is_point: bool, raw: &Value) -> Result<Value, NsError> {
        if raw.is_null() {
            // None is always accepted and stored as-is.
            return Ok(Value::Null);
        }
        if is_point {
            // Mirrors Vec3(value): 2 or 3 components, z defaults to 0.
            let coords = raw.as_array().ok_or(NsError::Type)?;
            if coords.len() != 2 && coords.len() != 3 {
                return Err(NsError::Type);
            }
            let mut xyz = Vec::with_capacity(3);
            for c in coords {
                xyz.push(c.as_f64().ok_or(NsError::Value)?);
            }
            while xyz.len() < 3 {
                xyz.push(0.0);
            }
            return Ok(Value::Array(xyz.into_iter().map(|x| x.into()).collect()));
        }
        cast_tag_value(code, raw).map(|v| v.to_json()).map_err(|e| match e {
            dxf_codec::tag::TagError::TypeError => NsError::Type,
            _ => NsError::Value,
        })
    }

    /// Mirrors `set` / `__setattr__`: cast, validate, fix or raise.
    pub fn set(&mut self, key: &str, raw: Value) -> Result<(), NsError> {
        let def = self.def(key)?.clone();
        let mut value = Self::cast(def.code, def.is_point, &raw)?;
        if !value.is_null() {
            if let Some(validator) = def.validator {
                match validator.check(&value) {
                    Ok(true) => {}
                    Ok(false) => match def.fixer {
                        Some(FixerKind::ReturnDefault) => {
                            value = def.default.clone().unwrap_or(Value::Null);
                        }
                        Some(FixerKind::FixLineweight) => {
                            value = fix_lineweight(&value);
                        }
                        Some(FixerKind::FixLayerColor) => {
                            value = dxf_codec::validate::fix_layer_color(&value);
                        }
                        // lambda x: 0 for VIEW ucs_ortho_type.
                        Some(FixerKind::FixZero) => {
                            value = serde_json::json!(0);
                        }
                        Some(FixerKind::FixLayerLineweight) => {
                            value = dxf_codec::validate::fix_layer_lineweight(&value);
                        }
                        Some(FixerKind::ClampRatio) => {
                            let r = value.as_f64().unwrap_or(0.0);
                            value = dxf_math::ellipse::clamp_axis_ratio(r).into();
                        }
                        Some(FixerKind::FixText) => {
                            value = dxf_codec::validate::fix_one_line_text(&value);
                        }
                        Some(FixerKind::IntBool) => {
                            let truthy = match &value {
                                Value::Bool(b) => *b,
                                Value::Number(n) => n.as_i64().is_some_and(|v| v != 0) || n.as_f64().is_some_and(|v| v != 0.0),
                                Value::String(s) => !s.is_empty(),
                                _ => true,
                            };
                            value = serde_json::json!(if truthy { 1 } else { 0 });
                        }
                        Some(FixerKind::FitFloatRange(lo, hi)) => {
                            value = dxf_codec::validate::fit_into_float_range(&value, lo, hi);
                        }
                        Some(FixerKind::BgFillMask) => {
                            let v = value.as_i64().unwrap_or(0);
                            value = serde_json::json!(v & 19);
                        }
                        Some(FixerKind::FitIntRange(lo, hi)) => {
                            // Mirrors fit_into_integer_range: clamp into [lo, hi).
                            let v = match &value {
                                Value::Number(n) => n.as_i64().unwrap_or(lo),
                                Value::Bool(b) => *b as i64,
                                _ => lo,
                            };
                            value = serde_json::json!(v.clamp(lo, hi - 1));
                        }
                        None => return Err(NsError::DxfValue),
                    },
                    Err(()) => return Err(NsError::Type),
                }
            }
        }
        self.store(key, value);
        Ok(())
    }

    /// Mirrors `__delattr__`.
    pub fn del(&mut self, key: &str) -> Result<(), NsError> {
        if self.hasattr(key) {
            self.drop_key(key);
            Ok(())
        } else {
            Err(NsError::Attribute)
        }
    }

    /// Mirrors `discard`: silent removal.
    pub fn discard(&mut self, key: &str) {
        self.drop_key(key);
    }

    /// Mirrors `update(values, exclude, ignore_errors)`.
    pub fn update(
        &mut self,
        values: Map<String, Value>,
        exclude: Option<HashSet<String>>,
        ignore_errors: bool,
    ) -> Result<(), NsError> {
        let exclude = exclude.unwrap_or_else(default_excludes);
        for (key, value) in values {
            if exclude.contains(&key) {
                continue;
            }
            match self.set(&key, value) {
                Ok(()) => {}
                // Mirrors `except (AttributeError, ValueError)`: TypeError
                // always propagates, like the oracle.
                Err(e @ (NsError::Attribute | NsError::DxfValue | NsError::Value)) => {
                    if !ignore_errors {
                        return Err(e);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attr::Schema;
    use serde_json::json;

    fn schema() -> Schema {
        Schema::from_json(&json!({
            "handle": {"code": 5, "default": null, "optional": false, "xtype": null, "validator": null, "fixer": null},
            "layer": {"code": 8, "default": "0", "optional": false, "xtype": null, "validator": "is_valid_layer_name", "fixer": null},
            "color": {"code": 62, "default": 256, "optional": true, "xtype": null, "validator": "is_valid_aci_color", "fixer": "default"},
            "start": {"code": 10, "default": [0.0, 0.0, 0.0], "optional": false, "xtype": "point3d", "validator": null, "fixer": null},
        }))
        .unwrap()
    }

    #[test]
    fn defaults_and_existence() {
        let ns = Namespace::new(schema());
        assert_eq!(ns.attr("layer"), Ok(json!("0")));
        assert!(!ns.hasattr("layer"));
        assert_eq!(ns.get("layer", json!("mozman")), Ok(json!("mozman")));
        assert_eq!(ns.attr("hallo"), Err(NsError::Attribute));
    }

    #[test]
    fn set_casts_validates_fixes() {
        let mut ns = Namespace::new(schema());
        ns.set("handle", json!(123)).unwrap();
        assert_eq!(ns.attr("handle"), Ok(json!("123")));
        ns.set("color", json!(7)).unwrap();
        assert_eq!(ns.attr("color"), Ok(json!(7)));
        // Bad cast raises ValueError:
        assert_eq!(ns.set("color", json!("xxx")), Err(NsError::Value));
        // Failed validation with fixer resets to default:
        ns.set("color", json!(999)).unwrap();
        assert_eq!(ns.attr("color"), Ok(json!(256)));
        assert_eq!(ns.set("hallo", json!(0)), Err(NsError::Attribute));
    }

    #[test]
    fn points_normalize_to_3d() {
        let mut ns = Namespace::new(schema());
        ns.set("start", json!([1, 2])).unwrap();
        assert_eq!(ns.attr("start"), Ok(json!([1.0, 2.0, 0.0])));
        assert_eq!(ns.set("start", json!(5)), Err(NsError::Type));
    }

    #[test]
    fn delete_and_update() {
        let mut ns = Namespace::new(schema());
        ns.set("layer", json!("mozman")).unwrap();
        ns.del("layer").unwrap();
        assert_eq!(ns.attr("layer"), Ok(json!("0")));
        assert_eq!(ns.del("color"), Err(NsError::Attribute));
        ns.discard("color"); // silent
        let mut values = Map::new();
        values.insert("color".into(), json!(1));
        values.insert("handle".into(), json!("BAAB"));
        ns.update(values, None, false).unwrap();
        assert_eq!(ns.attr("color"), Ok(json!(1)));
        // handle/owner are seeded to null at construction (reset_handles)
        // and protected from default updates:
        assert_eq!(ns.attr("handle"), Ok(Value::Null));
    }
}
