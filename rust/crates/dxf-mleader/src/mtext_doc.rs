//! Drawing-backed MTEXT linked columns (upstream test_248 entitydb tests):
//! `EntityDB.add` / `delete_entity` / `discard`, `layout.add_entity`,
//! `MText.destroy`, `copy` and `remove_dependencies(doc)`.
//!
//! The `Mt` column structure of `mtext_columns` carries the column logic, every
//! `Mt` (main column first, then the linked columns) owns an MTEXT record of
//! the `dxf-doc` entity database.

use crate::mtext_columns::{Cols, Mt};
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{ns_err, EntityDb, Id};
use dxf_doc::factories;
use dxf_doc::layout_core;
use dxf_doc::pyval::PyVal;
use dxf_doc::tables::{BLOCK_RECORD, STYLE};
use serde_json::{json, Value};

type Res<T> = Result<T, String>;

const STANDARD: &str = "Standard";

fn e<E: std::fmt::Display>(err: E) -> String {
    err.to_string()
}

struct Cluster {
    doc: Drawing,
    mt: Mt,
    ids: Vec<Id>,
}

fn virtual_records(db: &mut EntityDb, n: usize) -> Res<Vec<Id>> {
    (0..n).map(|_| factories::new_virtual(db, "MTEXT", &Vec::new()).map_err(e)).collect()
}

fn style_of(mt: &Mt) -> String {
    mt.style.clone().unwrap_or_else(|| STANDARD.to_string())
}

fn add_to_db(c: &mut Cluster) -> Res<()> {
    let db = &mut c.doc.tables.db;
    db.add(c.ids[0]).map_err(e)?;
    for &col in &c.ids[1..] {
        let rec = &db.records[col];
        let is_virtual = rec.entity.alive && db.handle_of(col).map_err(e)?.is_none();
        if is_virtual {
            db.add(col).map_err(e)?;
        }
    }
    Ok(())
}

fn destroy_all(c: &mut Cluster) {
    let db = &mut c.doc.tables.db;
    for &id in c.ids[1..].iter().rev() {
        db.destroy_tree(id);
    }
    db.destroy_tree(c.ids[0]);
    c.mt.alive = false;
    for col in &mut c.mt.linked {
        col.alive = false;
    }
}

fn discard_all(c: &mut Cluster) {
    let db = &mut c.doc.tables.db;
    for &id in &c.ids[1..] {
        db.discard(id);
    }
    db.discard(c.ids[0]);
}

fn remove_dependencies(c: &mut Cluster) -> Res<()> {
    let ids = c.ids.clone();
    for (index, id) in ids.iter().enumerate() {
        let style = if index == 0 { style_of(&c.mt) } else { style_of(&c.mt.linked[index - 1]) };
        let exists = c.doc.tables.has(STYLE, &PyVal::Str(style)).map_err(e)?;
        let db = &mut c.doc.tables.db;
        db.set_ns(*id, "handle", Value::Null).map_err(e)?;
        db.set_ns(*id, "owner", Value::Null).map_err(e)?;
        if !exists {
            let target = if index == 0 { &mut c.mt } else { &mut c.mt.linked[index - 1] };
            target.style = Some(STANDARD.to_string());
        }
    }
    Ok(())
}

fn dump_item(c: &Cluster, index: usize) -> Res<Value> {
    let db = &c.doc.tables.db;
    let id = c.ids[index];
    if !db.records[id].entity.alive {
        return Ok(json!({"alive": false}));
    }
    let handle = db.handle_of(id).map_err(e)?;
    let owner = db.records[id].entity.ns.attr("owner").map_err(ns_err).map_err(e)?;
    let mt = if index == 0 { &c.mt } else { &c.mt.linked[index - 1] };
    let in_db = handle.as_deref().is_some_and(|h| db.get(h) == Some(id));
    Ok(json!({
        "alive": true,
        "handle_none": handle.is_none(),
        "in_db": in_db,
        "owner_none": owner.is_null(),
        "style": style_of(mt),
    }))
}

pub fn run_case(case: &Value) -> Res<Value> {
    let doc = Drawing::new(case["version"].as_str().ok_or("TypeError")?).map_err(e)?;
    let mut cols = Cols::new();
    cols.count = case["count"].as_i64().ok_or("TypeError")?;
    cols.width = 10.0;
    cols.gutter = 0.5;
    cols.defined_height = 50.0;
    let mut mt = Mt::new();
    mt.setup_columns(cols, true)?;
    let mut c = Cluster { doc, mt, ids: vec![] };
    let n = c.mt.linked.len() + 1;
    c.ids = virtual_records(&mut c.doc.tables.db, n)?;
    let msp = c.doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".into())).map_err(e)?[0];

    let db_start = c.doc.tables.db.map_len();
    let msp_start = layout_core::len(&c.doc.tables.db, msp);
    let mut log: Vec<Value> = vec![];
    for op in case["ops"].as_array().cloned().unwrap_or_default() {
        match op.as_str().ok_or("TypeError")? {
            "add_db" => add_to_db(&mut c)?,
            "add_msp" => {
                layout_core::add_entity(&mut c.doc.tables.db, msp, c.ids[0]).map_err(e)?;
                add_to_db(&mut c)?;
            }
            "delete" => {
                c.doc.tables.db.delete_entity(c.ids[0]).map_err(e)?;
                destroy_all(&mut c);
            }
            "discard" => discard_all(&mut c),
            "destroy" => destroy_all(&mut c),
            "purge" => c.doc.tables.db.purge(),
            "style_sync" => {
                c.mt.style = Some("NewStyle".to_string());
                c.mt.sync_common_attribs();
            }
            "style_missing" => {
                c.mt.style = Some("StyleNotExist".to_string());
                c.mt.sync_common_attribs();
            }
            "remove_deps" => remove_dependencies(&mut c)?,
            "copy" => {
                let copy = c.mt.clone();
                let db = &mut c.doc.tables.db;
                let mut copies = vec![];
                for &id in &c.ids {
                    let record = db.copy_record(id).map_err(e)?;
                    copies.push(db.push(record));
                }
                let distinct: Vec<bool> = copies.iter().zip(&c.ids).map(|(a, b)| a != b).collect();
                log.push(json!({"n_linked": copy.linked.len(), "distinct": distinct}));
            }
            other => return Err(format!("unknown op {other}")),
        }
    }

    let mut state = vec![];
    for index in 0..c.ids.len() {
        state.push(dump_item(&c, index)?);
    }
    Ok(json!({
        "items": state,
        "db_delta": c.doc.tables.db.map_len() as i64 - db_start as i64,
        "msp_delta": layout_core::len(&c.doc.tables.db, msp) as i64 - msp_start as i64,
        "log": log,
    }))
}
