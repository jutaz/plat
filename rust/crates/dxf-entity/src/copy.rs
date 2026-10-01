//! `CopySettings` and the entity-local part of `CopyStrategy.copy`
//! (`src/ezdxf/entities/copy.rs` counterpart: `src/ezdxf/entities/copy.py`).
//!
//! The linked parts (extension dictionary, DICTIONARY entries, sub-entities)
//! need the entity database and are driven by the document layer, which
//! calls [`copy_entity`] for every entity it copies.

use crate::entity::Entity;
use serde_json::Value;

/// Python exception type raised by entities that cannot be copied.
pub const COPY_NOT_SUPPORTED: &str = "CopyNotSupported";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopySettings {
    pub reset_handles: bool,
    pub copy_extension_dict: bool,
    pub copy_xdata: bool,
    pub copy_appdata: bool,
    pub copy_reactors: bool,
    pub copy_proxy_graphic: bool,
    pub set_source_of_copy: bool,
    pub ignore_copy_errors_in_linked_entities: bool,
}

impl Default for CopySettings {
    fn default() -> Self {
        Self {
            reset_handles: true,
            copy_extension_dict: true,
            copy_xdata: true,
            copy_appdata: true,
            copy_reactors: false,
            copy_proxy_graphic: true,
            set_source_of_copy: true,
            ignore_copy_errors_in_linked_entities: true,
        }
    }
}

impl CopySettings {
    /// `CopySettings(**kwargs)`; an unknown keyword is a `TypeError`.
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let mut settings = Self::default();
        let Some(map) = value.as_object() else {
            return Ok(settings);
        };
        for (key, value) in map {
            let flag = value.as_bool().ok_or("TypeError")?;
            match key.as_str() {
                "reset_handles" => settings.reset_handles = flag,
                "copy_extension_dict" => settings.copy_extension_dict = flag,
                "copy_xdata" => settings.copy_xdata = flag,
                "copy_appdata" => settings.copy_appdata = flag,
                "copy_reactors" => settings.copy_reactors = flag,
                "copy_proxy_graphic" => settings.copy_proxy_graphic = flag,
                "set_source_of_copy" => settings.set_source_of_copy = flag,
                "ignore_copy_errors_in_linked_entities" => {
                    settings.ignore_copy_errors_in_linked_entities = flag
                }
                _ => return Err("TypeError".to_string()),
            }
        }
        Ok(settings)
    }
}

/// Namespace, reactors, app-data and XDATA of the copy; a destroyed entity
/// raises `AttributeError` like the lost `dxf` attribute of the oracle.
pub fn copy_entity(entity: &Entity, settings: &CopySettings) -> Result<Entity, String> {
    if !entity.alive {
        return Err("AttributeError".to_string());
    }
    let mut clone = entity.clone();
    if settings.reset_handles {
        clone.ns.unprotected_set("handle", Value::Null);
        clone.ns.unprotected_set("owner", Value::Null);
    }
    if !settings.copy_reactors {
        clone.reactors.clear();
    }
    if !settings.copy_appdata {
        clone.appdata.clear();
    }
    if !settings.copy_xdata {
        clone.xdata.clear();
    }
    Ok(clone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_defaults_and_overrides() {
        let s = CopySettings::from_json(&json!({"copy_reactors": true})).unwrap();
        assert!(s.copy_reactors && s.reset_handles);
        assert_eq!(CopySettings::from_json(&json!({"x": true})), Err("TypeError".to_string()));
    }
}
