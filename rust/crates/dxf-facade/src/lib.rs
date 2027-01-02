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

/// Explode one INSERT into DXF primitives.
/// The dimension render hook is wired internally.
pub fn explode_block_reference(
    doc: &mut dxf_doc::drawing::Drawing,
    insert: dxf_doc::entitydb::Id,
    target_layout: Option<dxf_doc::entitydb::Id>,
    redraw_order: bool,
) -> dxf_doc::entitydb::Res<dxf_doc::explode_doc::ExplodeBlockRefResult> {
    let mut render_dimension: dxf_doc::explode_doc::RenderDimensionFn<'_> =
        Some(&mut |doc: &mut dxf_doc::drawing::Drawing, dim: dxf_doc::entitydb::Id| -> dxf_doc::entitydb::Res<()> {
            dxf_dimrender::doc_render::render_dimension(doc, dim)
        });
    let mut mleader_ve_fn = |doc: &mut dxf_doc::drawing::Drawing, id: dxf_doc::entitydb::Id| {
        dxf_mleader::doc::virtual_mleader_entities(doc, id)
    };
    let mut mleader_ve: dxf_doc::explode_doc::MLeaderVirtualEntitiesFn<'_> = Some(&mut mleader_ve_fn);
    dxf_doc::explode_doc::explode_block_reference(
        doc,
        insert,
        target_layout,
        redraw_order,
        &mut render_dimension,
        &mut mleader_ve,
    )
}

/// Run an explode session case through the facade.
/// The dimension render hook is wired internally.
pub fn run_explode_session(case: &serde_json::Value) -> serde_json::Value {
    let mut render_dimension: dxf_doc::explode_doc::RenderDimensionFn<'_> =
        Some(&mut |doc: &mut dxf_doc::drawing::Drawing, dim: dxf_doc::entitydb::Id| -> dxf_doc::entitydb::Res<()> {
            dxf_dimrender::doc_render::render_dimension(doc, dim)
        });
    let mut mleader_ve_fn = |doc: &mut dxf_doc::drawing::Drawing, id: dxf_doc::entitydb::Id| {
        dxf_mleader::doc::virtual_mleader_entities(doc, id)
    };
    let mut mleader_ve: dxf_doc::explode_doc::MLeaderVirtualEntitiesFn<'_> = Some(&mut mleader_ve_fn);
    let mut setup: Option<&mut dyn FnMut(&mut dxf_doc::drawing::Drawing) -> dxf_doc::entitydb::Res<()>> =
        Some(&mut |doc: &mut dxf_doc::drawing::Drawing| dxf_dimrender::setup::setup_drawing(doc));
    if case.get("dxf").is_some() {
        return dxf_doc::explode_doc::run_block_parts_case_with_hooks(
            case,
            &mut render_dimension,
            &mut mleader_ve,
            &mut setup,
        );
    }
    dxf_doc::explode_doc::run_session_with_hooks(case, &mut render_dimension, &mut mleader_ve, &mut setup)
}


