//! Port of `ezdxf.render.dim_base` + `ezdxf.render.dim_linear`.
//!
//! Self-contained: the caller supplies the resolved DIMSTYLE attributes, the
//! text style table, the block names and the DIMENSION attributes instead of
//! a full `Drawing`. Geometry layout entities are produced as JSON maps with
//! the DXF attribute names of the oracle.

pub mod base;
pub mod setup;
pub mod curved;
pub mod doc_render;
pub mod dim_diameter;
pub mod dim_ordinate;
pub mod dim_radius;
pub mod linear;

pub type E = &'static str;
pub type R<T> = Result<T, E>;
