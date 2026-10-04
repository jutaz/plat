//! Curated public facade over `dxf-doc` for bindings (Node/TS, future WASM).
//!
//! Design: `Facade` owns a `Drawing`. Views (`EntityView`) are detached data.
//! All fallible ops return `FacadeError`, whose `kind` is the Python
//! exception-type name the oracle would raise for the same misuse.

pub mod core;
pub mod dim_entities;
pub mod entities;
pub mod hatch_entities;
pub mod mleader_entities;
pub mod query;
pub mod tables;
pub mod typed_attribs;

use serde_json::Value as Json;

/// Error with the oracle's exception-type name in `kind`.
#[derive(Debug, Clone)]
pub struct FacadeError {
    pub kind: String,
    pub message: String,
}

impl FacadeError {
    pub fn new(kind: &str, message: impl Into<String>) -> Self {
        Self {
            kind: kind.to_string(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for FacadeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

pub type Res<T> = Result<T, FacadeError>;

/// Detached snapshot of one graphical entity.
#[derive(Debug, Clone)]
pub struct EntityView {
    pub dxftype: String,
    pub handle: String,
    /// Full DXF attribs as JSON (numbers, strings, 3-vectors as arrays).
    pub attribs: Json,
}

/// Axis-aligned bounding box in WCS.
#[derive(Debug, Clone)]
pub struct BBox {
    pub min: [f64; 3],
    pub max: [f64; 3],
}
