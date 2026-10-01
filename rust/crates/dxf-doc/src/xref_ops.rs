//! Module functions of `ezdxf.xref`: `define`, `attach`, `find_xref`, `embed`, `detach`,
//! `block_to_xref`, `write_block` and `dxf_info`.
//!
//! `Loader` exposes no `LoadEntities(entities, layout)` command; the same command is
//! built through `load_block_layout_into` on a temporary view of the source record
//! (layout entry hidden, entity space replaced by the requested entities).
//! Paperspace sources are therefore not reachable (`LayoutError`).

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, Id, Res};
use crate::factories::{self, Args};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use crate::tables::BLOCK_RECORD;
use crate::xref::{ConflictPolicy, Loader};
use dxf_codec::codepage::decode_utf8_ignore;
use dxf_codec::info::{detect_dxf_info, is_dxf_stream, DxfInfo};
use dxf_codec::tagger::BinaryLoader;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const BLK_XREF: i64 = 4;
const BLK_XREF_OVERLAY: i64 = 8;
const BLK_EXTERNAL: i64 = 16;
const BINARY_SENTINEL: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\x00";
const BINARY_HEADER_BYTES: usize = 8192;
const MODEL: &str = "MODEL";
const DEFAULT_VERSION: &str = "AC1027";
const IMPERIAL_UNITS: [i64; 6] = [1, 2, 3, 8, 9, 10];
const ERRNO_IS_A_DIRECTORY: i32 = 21;

fn xref_definition_error() -> PyErr {
    PyErr::Named("XrefDefinitionError")
}

fn io_error(e: std::io::Error) -> PyErr {
    if e.kind() == std::io::ErrorKind::NotFound {
        return PyErr::Named("FileNotFoundError");
    }
    if e.raw_os_error() == Some(ERRNO_IS_A_DIRECTORY) {
        return PyErr::Named("IsADirectoryError");
    }
    PyErr::Named("OSError")
}

fn model_record(doc: &Drawing) -> Res<Id> {
    doc.layouts.iter().find(|(k, _)| k == MODEL).map(|(_, l)| l.block_record).ok_or(PyErr::KeyError)
}

fn name_of(doc: &Drawing, record: Id) -> Res<String> {
    match doc.tables.db.alive(record)?.entity.ns.attr("name").map_err(ns_err)? {
        Value::String(s) => Ok(s),
        _ => Err(PyErr::Unsupported),
    }
}

fn block_entity(doc: &Drawing, record: Id) -> Res<Id> {
    doc.tables.db.records[record].extra.block.ok_or(PyErr::AttributeError)
}

fn flags_of(doc: &Drawing, block: Id) -> Res<i64> {
    Ok(doc.tables.db.alive(block)?.entity.ns.get("flags", json!(0)).map_err(ns_err)?.as_i64().unwrap_or(0))
}

fn float_list(v: [f64; 3]) -> PyVal {
    PyVal::List(v.iter().map(|&x| PyVal::Float(x)).collect())
}

/// `make_xref_flags`.
pub fn make_xref_flags(overlay: bool) -> i64 {
    if overlay {
        BLK_XREF_OVERLAY | BLK_EXTERNAL
    } else {
        BLK_XREF | BLK_EXTERNAL
    }
}

/// `xref.define`: returns the new block record.
pub fn define(doc: &mut Drawing, block_name: &str, filename: &str, overlay: bool) -> Res<Id> {
    if doc.tables.has(BLOCK_RECORD, &PyVal::Str(block_name.to_string()))? {
        return Err(xref_definition_error());
    }
    let attribs = vec![
        ("flags".to_string(), PyVal::Int(make_xref_flags(overlay))),
        ("xref_path".to_string(), PyVal::Str(filename.to_string())),
    ];
    let base = PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0), PyVal::Int(0)]);
    doc.blocks.new_block(&mut doc.tables, &PyVal::Str(block_name.to_string()), &base, attribs)
}

/// `xref.attach`: returns the default INSERT in the modelspace.
pub fn attach(
    doc: &mut Drawing,
    block_name: &str,
    filename: &str,
    insert: [f64; 3],
    scale: f64,
    rotation: f64,
    overlay: bool,
) -> Res<Id> {
    define(doc, block_name, filename, overlay)?;
    let mut attribs = Vec::new();
    if rotation != 0.0 {
        attribs.push(("rotation".to_string(), PyVal::Float(rotation)));
    }
    if scale != 1.0 {
        for key in ["xscale", "yscale", "zscale"] {
            attribs.push((key.to_string(), PyVal::Float(scale)));
        }
    }
    let args = Args { positional: vec![PyVal::Str(block_name.to_string()), float_list(insert)], ..Args::default() };
    let version = doc.version.clone();
    let record = model_record(doc)?;
    factories::add(&mut doc.tables.db, &version, record, "add_blockref", &args, &attribs)
}

/// `Path.resolve()` (non-strict).
fn resolve(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().map(|cwd| cwd.join(path)).unwrap_or_else(|_| path.to_path_buf())
        }
    })
}

/// `xref.find_xref`.
pub fn find_xref(xref_filename: &str, search_paths: &[PathBuf]) -> PathBuf {
    let filepath = PathBuf::from(xref_filename);
    if filepath.exists() {
        return filepath;
    }
    let name = filepath.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    for path in search_paths {
        let dir = if path.is_dir() {
            path.clone()
        } else {
            match path.parent() {
                Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
                _ => PathBuf::from("."),
            }
        };
        let search_path = resolve(&dir);
        let candidate = search_path.join(xref_filename);
        if candidate.exists() {
            return candidate;
        }
        let candidate = search_path.join(&name);
        if candidate.exists() {
            return candidate;
        }
    }
    filepath
}

/// `LoadEntities(entities, target)` for entities owned by `record`.
fn load_entities(loader: &mut Loader, sdoc: &mut Drawing, tdoc: &Drawing, record: Id, entities: &[Id], target: Id) -> Res<()> {
    let layout_index = sdoc.layouts.iter().position(|(_, l)| l.block_record == record);
    let hidden = layout_index.map(|i| sdoc.layouts.remove(i));
    let saved = std::mem::replace(&mut sdoc.tables.db.records[record].extra.space, entities.to_vec());
    let result = loader.load_block_layout_into(sdoc, tdoc, record, target);
    sdoc.tables.db.records[record].extra.space = saved;
    if let (Some(i), Some(layout)) = (layout_index, hidden) {
        sdoc.layouts.insert(i, layout);
    }
    result
}

fn set_base_point(doc: &mut Drawing, block: Id, origin: &Value) -> Res<()> {
    doc.tables.db.set_ns(block, "base_point", origin.clone())
}

/// `xref.embed`; `host_filename` stands for `doc.filename`.
pub fn embed(
    host: &mut Drawing,
    host_filename: Option<&str>,
    xref_record: Option<Id>,
    search_paths: &[PathBuf],
    policy: ConflictPolicy,
) -> Res<()> {
    let record = match xref_record {
        Some(r) if host.tables.db.records[r].extra.has_layout => r,
        _ => return Err(PyErr::AssertionError),
    };
    let block = block_entity(host, record)?;
    if flags_of(host, block)? & BLK_XREF == 0 {
        return Err(xref_definition_error());
    }
    let xref_path = match host.tables.db.alive(block)?.entity.ns.get("xref_path", json!("")).map_err(ns_err)? {
        Value::String(s) => s,
        _ => String::new(),
    };
    if xref_path.is_empty() {
        return Err(xref_definition_error());
    }
    let host_path = match host_filename {
        Some(f) if !f.is_empty() => resolve(Path::new(f)),
        _ => PathBuf::from("."),
    };
    let mut paths = vec![host_path];
    paths.extend(search_paths.iter().cloned());
    let filepath = find_xref(&xref_path, &paths);
    if !filepath.exists() {
        return Err(PyErr::Named("FileNotFoundError"));
    }
    let mut source = Drawing::load(&fs::read(&filepath).map_err(io_error)?)?;
    if source.version > host.version {
        return Err(PyErr::Named("DXFVersionError"));
    }
    let name = name_of(host, record)?;
    let mut loader = Loader::new(policy, None);
    let source_model = model_record(&source)?;
    let entities = layout_core::entities(&source.tables.db, source_model);
    load_entities(&mut loader, &mut source, host, source_model, &entities, record)?;
    loader.execute(&mut source, host, &name)?;
    let flags = flags_of(host, block)? & !(BLK_XREF | BLK_EXTERNAL);
    host.tables.db.set_ns(block, "flags", json!(flags))?;
    if let PyVal::Tuple(_) | PyVal::List(_) = source.header.get("$INSBASE", PyVal::None) {
        let origin = source.header.get("$INSBASE", PyVal::None);
        let coords: Vec<Value> = (0..3).map(|i| origin.index(i).map(|v| json!(crate::pyval::py_float(&v).unwrap_or(0.0)))).collect::<Res<_>>()?;
        set_base_point(host, block, &Value::Array(coords))?;
    }
    Ok(())
}

/// `ezdxf.new(dxfversion, units=units)`.
fn new_document(version: &str, units: i64) -> Res<Drawing> {
    let mut doc = Drawing::new(version)?;
    doc.set_units_enum(units)?;
    let measurement = i64::from(!IMPERIAL_UNITS.contains(&units));
    doc.header.set_item("$MEASUREMENT", &PyVal::Int(measurement))?;
    Ok(doc)
}

fn base_point_of(doc: &Drawing, block: Id) -> Res<Value> {
    doc.tables.db.alive(block)?.entity.ns.attr("base_point").map_err(ns_err)
}

fn json_to_pyval(v: &Value) -> Res<PyVal> {
    PyVal::from_json(v)
}

/// `xref.block_to_xref`.
pub fn block_to_xref(doc: &mut Drawing, record: Id, xref_filename: &str, overlay: bool) -> Res<()> {
    layout_core::delete_all_entities(&mut doc.tables.db, record)?;
    let block = block_entity(doc, record)?;
    doc.tables.db.set_ns(block, "xref_path", json!(xref_filename))?;
    doc.tables.db.set_ns(block, "flags", json!(make_xref_flags(overlay)))
}

/// `xref.detach`: returns the new document, `block` becomes an XREF definition.
pub fn detach(source: &mut Drawing, record: Id, xref_filename: &str, overlay: bool) -> Res<Drawing> {
    let units = source.tables.db.alive(record)?.entity.ns.attr("units").map_err(ns_err)?.as_i64().unwrap_or(0);
    let mut target = new_document(&source.version.clone(), units)?;
    let mut loader = Loader::new(ConflictPolicy::Keep, None);
    let target_model = model_record(&target)?;
    loader.load_block_layout_into(source, &target, record, target_model)?;
    loader.execute(source, &mut target, "")?;
    let block = block_entity(source, record)?;
    let base = base_point_of(source, block)?;
    target.header.set_item("$INSBASE", &json_to_pyval(&base)?)?;
    block_to_xref(source, record, xref_filename, overlay)?;
    Ok(target)
}

/// `xref.write_block`.
pub fn write_block(source: &mut Drawing, entities: &[Id], origin: [f64; 3]) -> Res<Drawing> {
    if entities.is_empty() {
        return Drawing::new(DEFAULT_VERSION).and_then(|mut d| {
            d.set_units_enum(6)?;
            d.header.set_item("$MEASUREMENT", &PyVal::Int(1))?;
            Ok(d)
        });
    }
    for &e in entities {
        if source.tables.db.alive(e)?.entity.ns.attr("owner").map_err(ns_err)?.is_null() {
            return Err(PyErr::Named("EntityError"));
        }
    }
    let units = match source.header.get("$INSUNITS", PyVal::Int(0)) {
        PyVal::Int(i) => i,
        _ => 0,
    };
    let mut target = new_document(&source.version.clone(), units)?;
    let mut loader = Loader::new(ConflictPolicy::Keep, None);
    let target_model = model_record(&target)?;
    let mut runs: Vec<(Id, Vec<Id>)> = Vec::new();
    for &e in entities {
        let owner = match source.tables.db.alive(e)?.entity.ns.attr("owner").map_err(ns_err)? {
            Value::String(h) => h,
            _ => return Err(PyErr::Unsupported),
        };
        let record = source.tables.db.get(&owner).ok_or(PyErr::Unsupported)?;
        match runs.last_mut() {
            Some((r, list)) if *r == record => list.push(e),
            _ => runs.push((record, vec![e])),
        }
    }
    for (record, list) in &runs {
        load_entities(&mut loader, source, &target, *record, list, target_model)?;
    }
    loader.execute(source, &mut target, "")?;
    target.header.set_item("$INSBASE", &float_list(origin))?;
    Ok(target)
}

/// `xref.dxf_info(filename)`.
pub fn dxf_info(path: &Path) -> Res<DxfInfo> {
    let data = fs::read(path).map_err(io_error)?;
    if data.starts_with(BINARY_SENTINEL) {
        let head = &data[..data.len().min(BINARY_HEADER_BYTES)];
        return Ok(detect_dxf_info(&mut BinaryLoader::new(head))?);
    }
    let text = decode_utf8_ignore(&data);
    if !is_dxf_stream(&text) {
        return Err(PyErr::Named("OSError"));
    }
    Ok(dxf_codec::info::dxf_info(&text)?)
}
