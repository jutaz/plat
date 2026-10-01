//! Stand-in document used by the layout parity runner: TABLES + BLOCKS +
//! ENTITIES + OBJECTS on one entity database (what `Drawing` will own later)
//! and the JSON views of entities, layouts and the whole state that the
//! Python oracle reports.

use crate::blocks::BlocksSection;
use crate::entity_section::EntitySection;
use crate::entitydb::{EntityDb, Id, Res};
use crate::objects::{object_view, ObjectsSection};
use crate::pyval::PyVal;
use crate::tables::{TablesSection, BLOCK_RECORD};
use crate::view;
use serde_json::{json, Value};

pub struct World {
    pub tables: TablesSection,
    pub blocks: BlocksSection,
    pub entities: EntitySection,
    pub objects: ObjectsSection,
}

/// `Drawing._create_required_block_records`.
fn create_required(tables: &mut TablesSection) -> Res<()> {
    for name in ["*Model_Space", "*Paper_Space"] {
        let key = PyVal::Str(name.to_string());
        if !tables.has(BLOCK_RECORD, &key)? {
            tables.new_op(BLOCK_RECORD, &key, Vec::new())?;
        }
    }
    Ok(())
}

/// An empty drawing stand-in (`kind: "new"`).
pub fn new_world(version: &str, seed: &str) -> Res<World> {
    let db = EntityDb::new(seed)?;
    let objects = ObjectsSection::new(&db, None)?;
    let mut tables = TablesSection::new(version, db, None)?;
    create_required(&mut tables)?;
    let blocks = BlocksSection::new(&mut tables, None)?;
    let entities = EntitySection::new(&mut tables, None)?;
    Ok(World { tables, blocks, entities, objects })
}

fn alive_view(tables: &TablesSection, id: Option<Id>) -> Res<Value> {
    match id {
        Some(id) if tables.db.records[id].entity.alive => view::view(&tables.db, id),
        _ => Ok(Value::Null),
    }
}

pub fn entity_view(tables: &TablesSection, id: Id) -> Res<Value> {
    let mut out = view::view(&tables.db, id)?;
    let extra = &tables.db.records[id].extra;
    match tables.db.records[id].entity.dxftype.as_str() {
        "LWPOLYLINE" => out["lwpoints"] = json!(extra.lw),
        "IMAGE" | "WIPEOUT" | "PDFUNDERLAY" | "DWFUNDERLAY" | "DGNUNDERLAY" | "PDFREFERENCE" => out["boundary"] = json!(extra.boundary),
        "SPLINE" | "HELIX" => {
            let data = extra.spline.clone().unwrap_or_default();
            out["spline"] = json!({
                "fit": data.fit_points, "control": data.control_points,
                "knots": data.knots, "weights": data.weights,
            });
        }
        "BODY" | "REGION" | "3DSOLID" | "SURFACE" => out["sat"] = json!(extra.sat),
        "EXTRUDEDSURFACE" | "LOFTEDSURFACE" | "REVOLVEDSURFACE" | "SWEPTSURFACE" => {
            out["sat"] = json!(extra.sat);
            out["matrices"] = json!(extra.matrices);
        }
        "OLE2FRAME" | "ACAD_PROXY_ENTITY" => {
            out["raw"] = match &extra.raw {
                Some(tags) => json!(tags.iter().map(dxf_codec::text::CompiledItem::to_json).collect::<Vec<_>>()),
                None => Value::Null,
            };
        }
        "MLINE" => {
            out["mline"] = json!(extra.mline.iter().map(|v| json!({
                "location": v.location, "direction": v.line_direction, "miter": v.miter_direction,
                "line": v.line_params, "fill": v.fill_params,
            })).collect::<Vec<_>>());
        }
        "MULTILEADER" | "MLEADER" => {
            if let Some(m) = &extra.mleader {
                out["mleader"] = json!({
                    "heads": m.arrow_heads.iter().map(|(i, h)| json!([i, h])).collect::<Vec<_>>(),
                    "attribs": m.attribs.iter().map(|a| json!([a.handle, a.index, a.width, a.text])).collect::<Vec<_>>(),
                    "leaders": m.context.leaders.len(),
                    "lines": m.context.leaders.iter().map(|d| d.lines.len()).collect::<Vec<_>>(),
                    "mtext": m.context.mtext.is_some(),
                    "block": m.context.block.is_some(),
                });
            }
        }
        "LEADER" => out["vertices"] = json!(extra.vertices),
        "MESH" => {
            let data = extra.mesh.clone().unwrap_or_default();
            out["mesh"] = json!({
                "vertices": data.vertices, "faces": data.faces, "edges": data.edges,
                "creases": data.creases.iter().map(|c| f64::from(*c)).collect::<Vec<_>>(),
            });
        }
        "ACAD_TABLE" => {
            if let (Value::Object(map), Value::Object(more)) = (&mut out, object_view(&tables.db, id)) {
                map.extend(more);
            }
        }
        "MTEXT" => out["text"] = json!(extra.text.as_deref().unwrap_or("")),
        "VIEWPORT" => out["frozen_layers"] = json!(extra.frozen),
        "HATCH" | "MPOLYGON" => out["hatch"] = extra.hatch.as_ref().map_or(Value::Null, |h| h.to_json()),
        "ATTRIB" | "ATTDEF" => {
            out["xrecord"] = match &extra.xrecord {
                Some(tags) => json!(tags.iter().map(dxf_codec::text::CompiledItem::to_json).collect::<Vec<_>>()),
                None => Value::Null,
            };
            out["embedded"] = match &extra.embedded {
                Some(e) => json!({"attribs": view::attribs_view(&e.ns), "text": e.text}),
                None => Value::Null,
            };
        }
        _ => {}
    }
    if matches!(tables.db.records[id].entity.dxftype.as_str(), "INSERT" | "POLYLINE") {
        let mut subs = Vec::new();
        for &sub in &extra.subs {
            if tables.db.records[sub].entity.alive {
                subs.push(entity_view(tables, sub)?);
            }
        }
        out["subs"] = Value::Array(subs);
        out["seqend"] = alive_view(tables, extra.seqend)?;
    }
    Ok(out)
}

pub fn layout_view(tables: &TablesSection, record: Id) -> Res<Value> {
    let extra = &tables.db.records[record].extra;
    let mut space = Vec::new();
    for &id in &extra.space {
        if tables.db.records[id].entity.alive {
            space.push(entity_view(tables, id)?);
        }
    }
    Ok(json!({
        "record": view::view(&tables.db, record)?,
        "block": alive_view(tables, extra.block)?,
        "endblk": alive_view(tables, extra.endblk)?,
        "layout": extra.has_layout,
        "space": space,
    }))
}

pub fn state(world: &World) -> Res<Value> {
    let tables = &world.tables;
    let mut records = Vec::new();
    for id in tables.iter_entries(BLOCK_RECORD) {
        records.push(layout_view(tables, id)?);
    }
    let keys: Vec<Value> = tables.tables[BLOCK_RECORD].entries.iter().map(|(k, _)| json!(k)).collect();
    let db: Vec<Value> =
        tables.db.items().map(|(handle, id)| json!([handle, tables.db.records[id].entity.dxftype])).collect();
    Ok(json!({
        "records": records,
        "keys": keys,
        "db": db,
        "seed": tables.db.seed_str(),
        "counter": world.blocks.counter(),
    }))
}
