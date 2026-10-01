//! `ezdxf.new(dxfversion)`: `Drawing.new` + `_setup` + `_finalize_setup` +
//! the `units=6` handling of `ezdxf.filemanagement.new`.
//!
//! The creation order of the entities (= handle numbers) follows Python:
//! table heads, root DICTIONARY, object management tables, the `Model` and
//! `Layout1` layouts (BLOCK_RECORD, BLOCK, ENDBLK, LAYOUT), required table
//! entries, object collections, metadata.
//!
//! Timestamps and GUIDs are Python-nondeterministic; like
//! `options.write_fixed_meta_data_for_testing` the constants are used.

use crate::blocks::BlocksSection;
use crate::classes::{ClassesSection, DocInfo};
use crate::drawing::{Drawing, CONST_MARKER_STRING};
use crate::entity_section::EntitySection;
use crate::entitydb::{EntityDb, Res};
use crate::header::HeaderSection;
use crate::objects::ObjectsSection;
use crate::pyval::{PyErr, PyVal};
use crate::tables::TablesSection;

const CREATED_BY_EZDXF: &str = "CREATED_BY_EZDXF";
const START_HANDLE: &str = "1";
const DEFAULT_UNITS: i64 = 6;
const IMPERIAL_UNITS: [i64; 6] = [1, 2, 3, 8, 9, 10];
const MODEL_SPACE: &str = "*Model_Space";
const PAPER_SPACE: &str = "*Paper_Space";
const FIXED_JULIAN_DATE: f64 = 2451545.0;
const NULL_VEC: [i64; 3] = [0, 0, 0];

const RELEASES: [(&str, &str); 7] = [
    ("R12", "AC1009"),
    ("R2000", "AC1015"),
    ("R2004", "AC1018"),
    ("R2007", "AC1021"),
    ("R2010", "AC1024"),
    ("R2013", "AC1027"),
    ("R2018", "AC1032"),
];

/// `Drawing.__init__` version handling (`versions_supported_by_new`).
fn resolve_version(requested: &str) -> Res<String> {
    let upper = requested.to_uppercase();
    let version = RELEASES.iter().find(|(release, _)| *release == upper).map_or(upper, |(_, v)| v.to_string());
    if RELEASES.iter().any(|(_, v)| *v == version) {
        Ok(version)
    } else {
        Err(PyErr::Named("DXFVersionError"))
    }
}

fn null_vec() -> PyVal {
    PyVal::Tuple(NULL_VEC.iter().map(|&v| PyVal::Int(v)).collect())
}

impl Drawing {
    /// `ezdxf.new(dxfversion)` with the default `setup=False`, `units=6`.
    pub fn new(dxfversion: &str) -> Res<Drawing> {
        let version = resolve_version(dxfversion)?;
        let header = HeaderSection::new(&version);
        let classes = ClassesSection::new(Some(DocInfo { dxfversion: version.clone(), entity_types: Vec::new() }));
        let mut tables = TablesSection::new(&version, EntityDb::new(START_HANDLE)?, None)?;
        let blocks = BlocksSection::new(&mut tables, None)?;
        let mut objects = ObjectsSection::new(&tables.db, None)?;
        let rootdict = objects.rootdict(&mut tables.db)?;
        objects.setup_object_management_tables(&mut tables.db, rootdict)?;

        let mut drawing = Drawing {
            version,
            header,
            classes,
            tables,
            blocks,
            entities: Self::scratch_entity_section()?,
            objects,
            rootdict,
            layouts: Vec::new(),
            acdsdata: Vec::new(),
            stored_sections: Vec::new(),
        };
        // `Layouts.setup`: `_new_special` creates the block layout first.
        for (name, block_name, taborder) in [("Model", MODEL_SPACE, 0), ("Layout1", PAPER_SPACE, 1)] {
            drawing.blocks.new_block(&mut drawing.tables, &PyVal::Str(block_name.into()), &null_vec(), Vec::new())?;
            drawing.restore(name, block_name, taborder)?;
        }
        drawing.entities = EntitySection::new(&mut drawing.tables, None)?;

        drawing.finalize_setup()?;
        drawing.setup_metadata()?;
        drawing.groups_post_load()?;
        drawing.tables.db.resolve_xdicts();
        drawing.set_units()?;
        Ok(drawing)
    }

    /// `EntitySection` needs both layout block records; the handle order of a
    /// new drawing needs the section after the layouts, so a placeholder
    /// built on a throw-away database holds the slot meanwhile.
    fn scratch_entity_section() -> Res<EntitySection> {
        let mut scratch = TablesSection::new("AC1015", EntityDb::new(START_HANDLE)?, None)?;
        let mut blocks = BlocksSection::new(&mut scratch, None)?;
        for name in [MODEL_SPACE, PAPER_SPACE] {
            blocks.new_block(&mut scratch, &PyVal::Str(name.into()), &null_vec(), Vec::new())?;
        }
        EntitySection::new(&mut scratch, None)
    }

    /// `Drawing._setup_metadata` + `_create_ezdxf_metadata`.
    fn setup_metadata(&mut self) -> Res<()> {
        let version = self.version.clone();
        self.header.set_item("$ACADVER", &PyVal::Str(version))?;
        self.header.set_item("$TDCREATE", &PyVal::Float(FIXED_JULIAN_DATE))?;
        self.set_ezdxf_metadata(CREATED_BY_EZDXF, CONST_MARKER_STRING)
    }

    /// `ezdxf.new`: `doc.units = 6` and `$MEASUREMENT`.
    fn set_units(&mut self) -> Res<()> {
        self.header.set_item("$INSUNITS", &PyVal::Int(DEFAULT_UNITS))?;
        let measurement = i64::from(!IMPERIAL_UNITS.contains(&DEFAULT_UNITS));
        self.header.set_item("$MEASUREMENT", &PyVal::Int(measurement))
    }
}

const VALID_LINEWEIGHTS: [i64; 27] =
    [-3, -2, -1, 0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];
const MAX_ACI_COLOR: i64 = 257;

/// `ezdxf.appsettings` (the `set_current_*` functions).
impl Drawing {
    fn require_entry(&self, table: usize, name: &str) -> Res<()> {
        if self.tables.has(table, &PyVal::Str(name.to_string()))? {
            Ok(())
        } else {
            Err(PyErr::DxfValueError)
        }
    }

    pub fn set_current_layer(&mut self, name: &str) -> Res<()> {
        self.require_entry(crate::tables::LAYER, name)?;
        self.header.set_item("$CLAYER", &PyVal::Str(name.to_string()))
    }

    pub fn set_current_color(&mut self, color: i64) -> Res<()> {
        if !(0..=MAX_ACI_COLOR).contains(&color) {
            return Err(PyErr::DxfValueError);
        }
        self.header.set_item("$CECOLOR", &PyVal::Int(color))
    }

    pub fn set_current_linetype(&mut self, name: &str) -> Res<()> {
        self.require_entry(crate::tables::LTYPE, name)?;
        self.header.set_item("$CELTYPE", &PyVal::Str(name.to_string()))
    }

    pub fn set_current_lineweight(&mut self, lineweight: i64) -> Res<()> {
        if !VALID_LINEWEIGHTS.contains(&lineweight) {
            return Err(PyErr::DxfValueError);
        }
        self.header.set_item("$CELWEIGHT", &PyVal::Int(lineweight))
    }

    pub fn set_current_linetype_scale(&mut self, scale: f64) -> Res<()> {
        if scale <= 0.0 {
            return Err(PyErr::DxfValueError);
        }
        self.header.set_item("$CELTSCALE", &PyVal::Float(scale))
    }

    pub fn set_current_textstyle(&mut self, name: &str) -> Res<()> {
        self.require_entry(crate::tables::STYLE, name)?;
        self.header.set_item("$TEXTSTYLE", &PyVal::Str(name.to_string()))
    }

    pub fn set_current_dimstyle(&mut self, name: &str) -> Res<()> {
        self.require_entry(crate::tables::DIMSTYLE, name)?;
        self.header.set_item("$DIMSTYLE", &PyVal::Str(name.to_string()))
    }
}
