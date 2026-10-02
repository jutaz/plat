//! `Mesh.audit`: crease count repair and removal of meshes without
//! vertices or faces.

use crate::audit::{entity_str, Auditor};
use crate::entitydb::{Id, Res};
use crate::tables::TablesSection;

pub const INVALID_VERTEX_COUNT: i64 = 212;
pub const INVALID_CREASE_VALUE_COUNT: i64 = 224;

impl Auditor {
    pub(crate) fn audit_mesh(&mut self, t: &mut TablesSection, id: Id) -> Res<()> {
        if !t.db.records[id].entity.alive {
            return Ok(());
        }
        self.audit_graphic(t, id)?;
        let data = t.db.records[id].extra.mesh.clone().unwrap_or_default();
        // edges are stored flat, two indices per edge
        let edge_count = data.edges.len() / 2;
        if edge_count != data.creases.len() {
            let mut creases = data.creases.clone();
            creases.truncate(edge_count);
            creases.resize(edge_count, 0.0);
            if let Some(m) = t.db.records[id].extra.mesh.as_mut() {
                m.creases = creases;
            }
            let message = format!("fixed invalid count of crease values in {}", entity_str(t, id));
            self.fixed_error(INVALID_CREASE_VALUE_COUNT, message, Some(id));
        }
        if data.vertices.is_empty() || data.faces.is_empty() {
            let message = format!("removed {} without vertices or faces", entity_str(t, id));
            self.fixed_error(INVALID_VERTEX_COUNT, message, None);
            self.trash(t, id);
        }
        Ok(())
    }
}
