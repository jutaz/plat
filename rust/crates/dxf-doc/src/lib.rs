//! Document layer of the Rust port: sections, tables and (later) the
//! `Drawing` container, built on `dxf-codec`.

pub mod classes;
pub mod drawing;
pub mod drawing_new;
pub mod entitydb;
pub mod blocks;
pub mod blockref;
pub mod entities;
pub mod entity_section;
pub mod hatch;
pub mod mleader;
pub mod objects;
pub mod header;
pub mod pyval;
pub mod tabledefs;
pub mod tables;
pub mod view;
pub mod table;
pub mod factories;
pub mod layout_core;
pub mod query;
pub mod world;

pub use header::{CustomVars, HeaderSection, HeaderVar};
pub use pyval::{PyErr, PyVal};
pub mod audit;
pub mod blkrefs;
pub mod docops;
pub mod xref;
pub mod audit_doc;
pub mod collections;
pub mod drawing_obj;
pub mod issues;
pub mod zipread;
pub mod layer_ovr;
pub mod copy_strategy;
pub mod limits;
pub mod replace;
pub mod xclip;
pub mod factories_more;
pub mod factories_gfx;
pub mod xref_ops;
pub mod image_doc;
pub mod acis_doc;
pub mod hatch_doc;
pub mod layout_api;
