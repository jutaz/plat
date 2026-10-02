//! Entity builders for the `ezdxf.xref` parity scenarios: MTEXT, ATTDEF with an
//! embedded MTEXT, polyface, TOLERANCE, LEADER with annotation and associative
//! HATCH. Built from entity attributes (no document dependent rendering).

use crate::drawing::Drawing;
use crate::entities::{create_db_entry, def_of};
use crate::entitydb::{ns_err, Embedded, Id, Res};
use crate::factories::{self, Args, Attribs};
use crate::hatch::{Hatch, Path};
use crate::layout_core;
use crate::pyval::{PyErr, PyVal};
use dxf_entity::ns::Namespace;
use serde_json::{json, Value};

const DXF2000: &str = "AC1015";
const POLYFACE_MESH: i64 = 64;
const VERTEX_FACE_RECORD: i64 = 128;
const MTEXT_DEFAULT_HEIGHT: f64 = 2.5;
const ATTDEF_TYPE_MULTI_LINE: i64 = 4;
const HATCH_EXTERNAL_POLYLINE_PATH: i64 = 3;

fn point(x: f64, y: f64, z: f64) -> PyVal {
    PyVal::List(vec![PyVal::Float(x), PyVal::Float(y), PyVal::Float(z)])
}

fn require_r2000(doc: &Drawing) -> Res<()> {
    if doc.version.as_str() < DXF2000 {
        return Err(PyErr::Named("DXFVersionError"));
    }
    Ok(())
}

fn str_attr(doc: &Drawing, id: Id, key: &str) -> Res<String> {
    match doc.tables.db.alive(id)?.entity.ns.attr(key).map_err(ns_err)? {
        Value::String(s) => Ok(s),
        _ => Err(PyErr::Unsupported),
    }
}

/// `layout.add_mtext(text, dxfattribs={"style": style})`.
pub fn add_mtext(doc: &mut Drawing, layout: Id, text: &str, style: &str) -> Res<Id> {
    require_r2000(doc)?;
    let attribs: Attribs = vec![("style".to_string(), PyVal::Str(style.to_string()))];
    let id = factories::new_entity(&mut doc.tables.db, layout, "MTEXT", &attribs)?;
    doc.tables.db.alive_mut(id)?.extra.text = Some(text.replace('\r', "").replace('\n', "\\P"));
    Ok(id)
}

const COLUMN_BREAK: &str = "\\N";
const COLUMN_STATIC: i64 = 1;

fn mtext_text(text: &str) -> String {
    text.replace('\r', "").replace('\n', "\\P")
}

/// `layout.add_mtext_static_columns(content, width, gutter_width, height,
/// dxfattribs={"style": style})` for DXF R2000..R2013 (linked MTEXT columns).
pub fn add_mtext_static_columns_r2000(
    doc: &mut Drawing,
    layout: Id,
    content: &[&str],
    width: f64,
    gutter: f64,
    height: f64,
    style: &str,
) -> Res<Id> {
    require_r2000(doc)?;
    if doc.version.as_str() >= "AC1032" || content.is_empty() {
        return Err(PyErr::Unsupported);
    }
    let count = content.len() as i64;
    let mut texts: Vec<String> = Vec::new();
    for (i, c) in content.iter().enumerate() {
        let broken = i + 1 < content.len() && !c.ends_with(COLUMN_BREAK);
        texts.push(mtext_text(&if broken { format!("{c}{COLUMN_BREAK}") } else { c.to_string() }));
    }
    let db = &mut doc.tables.db;
    let attribs: Attribs = vec![("style".to_string(), PyVal::Str(style.to_string()))];
    let main = factories::new_virtual(db, "MTEXT", &attribs)?;
    db.set_ns(main, "width", json!(width))?;
    db.set_ns(main, "defined_height", json!(height))?;
    let mut cols = crate::entitydb::MColumns {
        column_type: COLUMN_STATIC,
        count,
        width,
        gutter_width: gutter,
        defined_height: height,
        total_height: height,
        ..Default::default()
    };
    cols.total_width = if count > 0 { count as f64 * width + (count - 1) as f64 * gutter } else { 0.0 };

    let ns = &db.alive(main)?.entity.ns;
    let rotation = ns.get("rotation", json!(0.0)).map_err(ns_err)?.as_f64().unwrap_or(0.0);
    let direction = match ns.get("text_direction", Value::Null).map_err(ns_err)? {
        Value::Array(a) => dxf_math::vec3::Vec3::from_xyz(a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0)),
        _ => dxf_math::vec3::Vec3::from_deg_angle(rotation, 1.0),
    };
    let offset = direction.normalize(width + gutter);
    let mut insert = match ns.get("insert", Value::Null).map_err(ns_err)? {
        Value::Array(a) => dxf_math::vec3::Vec3::from_xyz(a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0)),
        _ => dxf_math::vec3::Vec3::from_xyz(0.0, 0.0, 0.0),
    };
    let common: Vec<(String, Value)> = ns
        .ordered_items()
        .into_iter()
        .filter(|(k, _)| !matches!(k.as_str(), "handle" | "owner"))
        .collect();
    for text in texts.iter().skip(1) {
        insert = insert.add(offset);
        let column = factories::new_virtual(db, "MTEXT", &Vec::new())?;
        for (key, value) in &common {
            db.set_ns(column, key, value.clone())?;
        }
        db.set_ns(column, "insert", json!([insert.x, insert.y, insert.z]))?;
        db.alive_mut(column)?.extra.text = Some(text.clone());
        cols.linked.push(column);
    }
    let record = db.alive_mut(main)?;
    record.extra.text = Some(texts[0].clone());
    record.extra.columns = Some(cols);

    // `entitydb.add(mtext)` also adds the linked columns, then `add_entity`
    crate::entities::bind(db, main)?;
    layout_core::add_entity(db, layout, main)?;
    Ok(main)
}

/// `attdef.embed_mtext(mtext)` for an MTEXT with default geometry: the
/// MTEXT is destroyed afterwards.
pub fn embed_mtext(doc: &mut Drawing, attdef: Id, mtext: Id) -> Res<()> {
    let style = str_attr(doc, mtext, "style")?;
    let layer = str_attr(doc, mtext, "layer")?;
    let text = doc.tables.db.alive(mtext)?.extra.text.clone().unwrap_or_default();
    let height = doc.tables.db.alive(mtext)?.entity.ns.attr("char_height").map_err(ns_err)?.as_f64().unwrap_or(MTEXT_DEFAULT_HEIGHT);

    let schema = def_of("MTEXT").ok_or(PyErr::Unsupported)?.schema.clone();
    let mut ns = Namespace::new(schema);
    ns.set("style", json!(style)).map_err(ns_err)?;
    let first_line = text.split("\\P").next().unwrap_or("").to_string();
    doc.tables.db.alive_mut(attdef)?.extra.embedded = Some(Embedded { ns, text });

    let db = &mut doc.tables.db;
    let origin = json!([0.0, 0.0, 0.0]);
    db.set_ns(attdef, "text", json!(first_line))?;
    db.set_ns(attdef, "rotation", json!(0.0))?;
    db.set_ns(attdef, "insert", origin.clone())?;
    db.set_ns(attdef, "align_point", origin)?;
    // MTEXT attachment point 1 (top left)
    db.set_ns(attdef, "halign", json!(0))?;
    db.set_ns(attdef, "valign", json!(3))?;
    db.set_ns(attdef, "attribute_type", json!(ATTDEF_TYPE_MULTI_LINE))?;
    db.set_ns(attdef, "style", json!(style))?;
    db.set_ns(attdef, "height", json!(height))?;
    let ns = &mut db.alive_mut(attdef)?.entity.ns;
    ns.discard("width");
    ns.discard("oblique");
    ns.discard("text_generation_flag");
    db.set_ns(attdef, "layer", json!(layer))?;
    db.destroy_tree(mtext);
    Ok(())
}

/// `layout.add_attdef(tag, insert=(0, 0))`.
pub fn add_attdef(doc: &mut Drawing, layout: Id, tag: &str) -> Res<Id> {
    let version = doc.version.clone();
    let args = Args { positional: vec![PyVal::Str(tag.to_string()), PyVal::List(vec![PyVal::Int(0), PyVal::Int(0)])], ..Args::default() };
    factories::add(&mut doc.tables.db, &version, layout, "add_attdef", &args, &Vec::new())
}

/// `layout.add_polyface().append_face(face)` for a face without shared vertices.
pub fn add_polyface(doc: &mut Drawing, layout: Id, face: &[[f64; 3]]) -> Res<Id> {
    let version = doc.version.clone();
    let points = PyVal::List(face.iter().map(|p| point(p[0], p[1], p[2])).collect());
    let attribs: Attribs = vec![("flags".to_string(), PyVal::Int(POLYFACE_MESH))];
    let args = Args { positional: vec![points], ..Args::default() };
    let polyface = factories::add(&mut doc.tables.db, &version, layout, "add_polyline2d", &args, &attribs)?;

    let db = &mut doc.tables.db;
    let parent = db.alive(polyface)?;
    let layer = parent.entity.ns.attr("layer").map_err(ns_err)?;
    let owner = parent.entity.ns.attr("owner").map_err(ns_err)?;
    let paperspace = parent.entity.ns.attr("paperspace").map_err(ns_err)?;
    let mut attribs = vec![
        ("flags".to_string(), json!(VERTEX_FACE_RECORD)),
        ("location".to_string(), json!([0.0, 0.0, 0.0])),
        ("layer".to_string(), layer),
    ];
    for index in 0..face.len() {
        attribs.push((format!("vtx{index}"), json!(index + 1)));
    }
    let record = create_db_entry(db, "VERTEX", attribs)?;
    db.set_ns(record, "owner", owner)?;
    db.set_ns(record, "paperspace", paperspace)?;
    db.records[polyface].extra.subs.push(record);
    db.set_ns(polyface, "m_count", json!(face.len()))?;
    db.set_ns(polyface, "n_count", json!(1))?;
    Ok(polyface)
}

/// `Tolerance.new(dxfattribs={"dimstyle": ...})` + `layout.add_entity()`.
pub fn add_tolerance(doc: &mut Drawing, layout: Id, dimstyle: &str) -> Res<Id> {
    let attribs: Attribs = vec![("dimstyle".to_string(), PyVal::Str(dimstyle.to_string()))];
    factories::new_entity(&mut doc.tables.db, layout, "TOLERANCE", &attribs)
}

/// `add_text("LEADER").set_placement((3, 1))`.
pub fn add_placed_text(doc: &mut Drawing, layout: Id, text: &str) -> Res<Id> {
    let version = doc.version.clone();
    let attribs: Attribs = vec![
        ("insert".to_string(), point(3.0, 1.0, 0.0)),
        ("align_point".to_string(), point(3.0, 1.0, 0.0)),
        ("halign".to_string(), PyVal::Int(0)),
        ("valign".to_string(), PyVal::Int(0)),
    ];
    let args = Args { positional: vec![PyVal::Str(text.to_string())], ..Args::default() };
    factories::add(&mut doc.tables.db, &version, layout, "add_text", &args, &attribs)
}

/// `layout.add_leader(vertices, dimstyle, dxfattribs={"annotation_type": 0,
/// "annotation_handle": annotation})` without overrides.
pub fn add_leader_with_annotation(doc: &mut Drawing, layout: Id, dimstyle: &str, annotation: Id) -> Res<Id> {
    require_r2000(doc)?;
    let handle = doc.tables.db.handle_of(annotation)?.ok_or(PyErr::Unsupported)?;
    let style = if doc.tables.has(crate::tables::DIMSTYLE, &PyVal::Str(dimstyle.to_string()))? { dimstyle } else { "Standard" };
    let attribs: Attribs = vec![
        ("dimstyle".to_string(), PyVal::Str(style.to_string())),
        ("annotation_type".to_string(), PyVal::Int(0)),
        ("annotation_handle".to_string(), PyVal::Str(handle)),
    ];
    let id = factories::new_entity(&mut doc.tables.db, layout, "LEADER", &attribs)?;
    doc.tables.db.alive_mut(id)?.extra.vertices = vec![vec![0.0, 0.0, 0.0], vec![1.0, 1.0, 0.0], vec![2.0, 1.0, 0.0]];
    Ok(id)
}

/// `layout.add_hatch()` with one polyline path whose
/// `source_boundary_objects` are the handles of `sources`.
pub fn add_associative_hatch(doc: &mut Drawing, layout: Id, sources: &[Id]) -> Res<Id> {
    require_r2000(doc)?;
    let source = sources.iter().map(|&s| doc.tables.db.handle_of(s)?.ok_or(PyErr::Unsupported)).collect::<Res<Vec<String>>>()?;
    let attribs: Attribs = vec![
        ("solid_fill".to_string(), PyVal::Int(1)),
        ("color".to_string(), PyVal::Int(7)),
        ("pattern_name".to_string(), PyVal::Str("SOLID".to_string())),
    ];
    let id = factories::new_entity(&mut doc.tables.db, layout, "HATCH", &attribs)?;
    let vertices = vec![[0.0, 0.0, 0.0], [2.0, 1.0, 0.0], [1.0, 2.0, 0.0]];
    let path = Path::Polyline { flags: HATCH_EXTERNAL_POLYLINE_PATH, is_closed: 1, vertices, source };
    doc.tables.db.alive_mut(id)?.extra.hatch = Some(Hatch { paths: vec![path], ..Hatch::default() });
    Ok(id)
}

/// `block.add_entity(Polyline())`.
pub fn add_empty_polyline(doc: &mut Drawing, record: Id) -> Res<Id> {
    let id = factories::new_virtual(&mut doc.tables.db, "POLYLINE", &Vec::new())?;
    layout_core::add_entity(&mut doc.tables.db, record, id)?;
    Ok(id)
}
