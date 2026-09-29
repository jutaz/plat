//! Document layer of the Rust port: sections, tables and (later) the
//! `Drawing` container, built on `dxf-codec`.

pub mod classes;
pub mod entitydb;
pub mod header;
pub mod pyval;
pub mod tabledefs;
pub mod tables;
pub mod table;

pub use header::{CustomVars, HeaderSection, HeaderVar};
pub use pyval::{PyErr, PyVal};
