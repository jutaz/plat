//! Document level helpers shared by the document parity runners: object
//! creation in the root dictionary, APP data / XDATA and `add_leader`.

use crate::drawing::{required_dict_pub, Drawing};
use crate::entitydb::{Id, Obj, Res};
use crate::factories::{self, Attribs};
use crate::objects::{dict_add, new_object};
use crate::pyval::{PyErr, PyVal};
use crate::tables::{to_json, BLOCK_RECORD, DIMSTYLE};
use dxf_codec::tag::{DxfTag, TagValue};
use dxf_codec::text::{items_from_json, CompiledItem};
use serde_json::{json, Value};

const LEADER_UNSUPPORTED_DIMSTYLE_ATTRIBS: [&str; 3] = ["dimblk", "dimblk1", "dimblk2"];
const ACAD_APPID: &str = "ACAD";
const DSTYLE_NAME: &str = "DSTYLE";
const DSTYLE_LDRBLK_CODE: i64 = 341;
const DXF2000: &str = "AC1015";

fn tag(code: i32, value: TagValue) -> CompiledItem {
    CompiledItem::Tag(DxfTag::new(code, value))
}

/// `doc.rootdict.add_xrecord(name)` followed by `xrecord.reset(tags)`.
pub fn add_rootdict_xrecord(doc: &mut Drawing, name: &str, tags: &Value) -> Res<Id> {
    let items = items_from_json(tags).map_err(|_| PyErr::ValueError)?;
    let owner = doc.tables.db.handle_of(doc.rootdict)?.ok_or(PyErr::Unsupported)?;
    let id = new_object(&mut doc.tables.db, &mut doc.objects, "XRECORD", &[("owner", json!(owner))])?;
    dict_add(&mut doc.tables.db, doc.rootdict, name, id)?;
    doc.tables.db.alive_mut(id)?.extra.obj = Some(Obj::Xrecord(items));
    Ok(id)
}

/// `entity.set_app_data(appid, tags)`.
pub fn set_app_data(doc: &mut Drawing, id: Id, appid: &str, tags: &Value) -> Res<()> {
    let items = items_from_json(tags).map_err(|_| PyErr::ValueError)?;
    let key = if appid.starts_with('{') { appid.to_string() } else { format!("{{{appid}") };
    let mut group = vec![tag(102, TagValue::Str(key.clone()))];
    group.extend(items);
    group.push(tag(102, TagValue::Str("}".to_string())));
    let entity = &mut doc.tables.db.alive_mut(id)?.entity;
    match entity.appdata.iter_mut().find(|(k, _)| *k == key) {
        Some(slot) => slot.1 = group,
        None => entity.appdata.push((key, group)),
    }
    Ok(())
}

/// `entity.set_xdata(appid, tags)`.
pub fn set_xdata(doc: &mut Drawing, id: Id, appid: &str, tags: &Value) -> Res<()> {
    let entity = &mut doc.tables.db.alive_mut(id)?.entity;
    entity.set_xdata(appid, tags).map_err(|e| crate::tables::py_err(&e))
}

/// `doc.mleader_styles.new(name)` with the given DXF attributes.
pub fn new_mleader_style(doc: &mut Drawing, name: &str, attribs: &[(String, Value)]) -> Res<Id> {
    let dict = required_dict_pub(&mut doc.tables.db, doc.rootdict, "ACAD_MLEADERSTYLE")?;
    let owner = doc.tables.db.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
    let mut all: Vec<(&str, Value)> = vec![("name", json!(name)), ("owner", json!(owner.clone()))];
    all.extend(attribs.iter().map(|(k, v)| (k.as_str(), v.clone())));
    let id = new_object(&mut doc.tables.db, &mut doc.objects, "MLEADERSTYLE", &all)?;
    doc.tables.db.alive_mut(id)?.entity.reactors.insert(owner);
    dict_add(&mut doc.tables.db, dict, name, id)?;
    Ok(id)
}

/// `layout.add_leader(vertices, dimstyle="EZDXF", override=...)` for the
/// supported override `dimldrblk` (stored as handle in the ACAD:DSTYLE XDATA).
pub fn add_leader(doc: &mut Drawing, layout: Id, vertices: &[Vec<f64>], overrides: &[(String, PyVal)]) -> Res<Id> {
    if doc.version.as_str() < DXF2000 {
        return Err(PyErr::Named("DXFVersionError"));
    }
    let style = if doc.tables.has(DIMSTYLE, &PyVal::Str("EZDXF".into()))? { "EZDXF" } else { "Standard" };
    let attribs: Attribs = vec![("dimstyle".into(), PyVal::Str(style.into())), ("annotation_type".into(), PyVal::Int(3))];
    let id = factories::new_entity(&mut doc.tables.db, layout, "LEADER", &attribs)?;
    doc.tables.db.alive_mut(id)?.extra.vertices = vertices.to_vec();
    for (key, value) in overrides {
        if LEADER_UNSUPPORTED_DIMSTYLE_ATTRIBS.contains(&key.as_str()) || key != "dimldrblk" {
            continue;
        }
        let name = PyVal::Str(value.py_str());
        let ids = doc.tables.get(BLOCK_RECORD, &name).map_err(|_| PyErr::DxfValueError)?;
        let handle = doc.tables.db.handle_of(ids[0])?.ok_or(PyErr::Unsupported)?;
        let tags = json!([
            ["tag", 1000, DSTYLE_NAME], ["tag", 1002, "{"], ["tag", 1070, DSTYLE_LDRBLK_CODE], ["tag", 1005, handle], ["tag", 1002, "}"]
        ]);
        set_xdata(doc, id, ACAD_APPID, &tags)?;
    }
    let _ = to_json;
    Ok(id)
}
