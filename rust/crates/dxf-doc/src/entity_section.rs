//! ENTITIES section (`ezdxf.sections.entities.EntitySection`): a proxy for
//! the modelspace and the active paperspace block records. Without LAYOUT
//! objects the active paperspace is the `*Paper_Space` record.

use crate::blocks::{add_entity, layer_handles};
use crate::entities::{export_entity, Linker};
use crate::entitydb::{ns_err, Id, Res};
use crate::pyval::{PyErr, PyVal};
use crate::tables::{is_truthy, line, TablesSection, BLOCK_RECORD};
use dxf_codec::tag::TagValue;
use dxf_codec::text::CompiledItem;
use serde_json::Value;

const MODEL_SPACE: &str = "*Model_Space";
const PAPER_SPACE: &str = "*Paper_Space";

#[derive(Debug, Clone, Copy)]
pub struct EntitySection {
    modelspace: Id,
    paperspace: Id,
}

fn record_of(tables: &TablesSection, name: &str) -> Res<Id> {
    Ok(tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
}

fn handle_of(tables: &TablesSection, id: Id) -> Res<Value> {
    tables.db.alive(id)?.entity.ns.attr("handle").map_err(ns_err)
}

impl EntitySection {
    pub fn new(tables: &mut TablesSection, ids: Option<Vec<Id>>) -> Res<Self> {
        let modelspace = record_of(tables, MODEL_SPACE);
        let paperspace = record_of(tables, PAPER_SPACE);
        if let Some(ids) = ids {
            Self::build(tables, &ids, modelspace?, paperspace?)?;
        }
        Ok(Self { modelspace: modelspace?, paperspace: paperspace? })
    }

    fn build(tables: &mut TablesSection, ids: &[Id], modelspace: Id, paperspace: Id) -> Res<()> {
        let first = *ids.first().ok_or(PyErr::Named("StopIteration"))?;
        let head = &tables.db.records[first];
        let is_entities = head.entity.dxftype == "SECTION"
            && matches!(head.base.get(1), Some(CompiledItem::Tag(t)) if t.code == 2
                && matches!(&t.value, TagValue::Str(s) if s == "ENTITIES"));
        if !is_entities {
            return Err(PyErr::DxfStructureError);
        }
        let msp_key = handle_of(tables, modelspace)?;
        let psp_key = handle_of(tables, paperspace)?;
        let mut linker = Linker::default();
        for &id in &ids[1..] {
            if linker.link(&mut tables.db, id)? {
                continue;
            }
            let ns = &tables.db.alive(id)?.entity.ns;
            let owner = ns.attr("owner").map_err(ns_err)?;
            let in_paperspace = if owner == msp_key {
                false
            } else if owner == psp_key {
                true
            } else if ns.hasattr("paperspace") {
                is_truthy(&ns.attr("paperspace").map_err(ns_err)?)
            } else {
                false
            };
            add_entity(&mut tables.db, if in_paperspace { paperspace } else { modelspace }, id)?;
        }
        Ok(())
    }

    pub fn len(&self, tables: &TablesSection) -> usize {
        [self.modelspace, self.paperspace]
            .iter()
            .map(|&r| tables.db.records[r].extra.space.iter().filter(|&&e| tables.db.records[e].entity.alive).count())
            .sum()
    }

    pub fn is_empty(&self, tables: &TablesSection) -> bool {
        self.len(tables) == 0
    }

    pub fn export_dxf(&self, tables: &mut TablesSection, version: &str, out: &mut String) -> Res<()> {
        out.push_str("  0\nSECTION\n  2\nENTITIES\n");
        tables.db.layer_handles = layer_handles(tables);
        for record in [self.modelspace, self.paperspace] {
            for entity in tables.db.records[record].extra.space.clone() {
                if tables.db.records[entity].entity.alive {
                    export_entity(&mut tables.db, entity, version, out)?;
                }
            }
        }
        line(out, 0, "ENDSEC");
        Ok(())
    }
}
