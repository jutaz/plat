//! `ezdxf.xclip.XClip`: clipping paths of INSERT entities (SPATIAL_FILTER).

use crate::blockref::{block_name, insert_matrix, json_vec};
use crate::drawing::Drawing;
use crate::entitydb::{ns_err, EntityDb, Id, Obj, Res};
use crate::layout_core;
use crate::objects::{dict_add, dict_entries, new_object};
use crate::pyval::PyErr;
use crate::replace::geo_err;
use crate::tables::dxf_type_error;
use dxf_codec::tag::{DxfTag, DxfVertex, TagValue};
use dxf_codec::text::CompiledItem;
use dxf_math::bbox::BBox;
use dxf_math::clipping::make_inverted_polygon;
use dxf_math::vec3::Vec3;
use dxf_math::Matrix44;
use serde_json::{json, Value};

const ACAD_FILTER: &str = "ACAD_FILTER";
const SPATIAL: &str = "SPATIAL";
const XREC_ROUNDTRIP: &str = "ACAD_XREC_ROUNDTRIP";
const INVERTED: &str = "ACAD_INVERTEDCLIP_ROUNDTRIP";
const COMPARE: &str = "ACAD_INVERTEDCLIP_ROUNDTRIP_COMPARE";
const SECTION_MARKER: i32 = 102;
const VERTEX_CODE: i32 = 10;
const IDENTITY12: [f64; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
const INVERT_GROW: f64 = 0.1;
const POLYGON_TOLERANCE: f64 = 1e-10;

pub type V2 = [f64; 2];

#[derive(Clone, Copy)]
pub struct Clipper {
    pub insert: Id,
    pub sf: Option<Id>,
}

#[derive(Default)]
pub struct ClipPath {
    pub vertices: Vec<V2>,
    pub inverted_clip: Vec<V2>,
    pub inverted_clip_compare: Vec<V2>,
    pub is_inverted_clip: bool,
}

impl ClipPath {
    pub fn to_json(&self) -> Value {
        json!({
            "vertices": self.vertices,
            "inverted_clip": self.inverted_clip,
            "inverted_clip_compare": self.inverted_clip_compare,
            "is_inverted_clip": self.is_inverted_clip,
        })
    }
}

fn mat16(v: &[f64; 12]) -> [f64; 16] {
    [v[0], v[4], v[8], 0.0, v[1], v[5], v[9], 0.0, v[2], v[6], v[10], 0.0, v[3], v[7], v[11], 1.0]
}

fn matrix(values: [f64; 16]) -> Res<Matrix44> {
    Matrix44::from_slice(&values).map_err(|_| PyErr::Unsupported)
}

fn transform(m: &Matrix44, vertices: &[V2]) -> Vec<V2> {
    vertices
        .iter()
        .map(|v| {
            let p = m.transform(v[0], v[1], 0.0);
            [p[0], p[1]]
        })
        .collect()
}

fn rect_path(vertices: &[V2]) -> Res<Vec<V2>> {
    let points: Vec<[f64; 3]> = vertices.iter().map(|v| [v[0], v[1], 0.0]).collect();
    let rect = BBox::new(2, &points).rect_vertices().map_err(geo_err)?;
    Ok(rect.iter().map(|p| [p[0], p[1]]).collect())
}

/// Cython `Matrix44.determinant`.
fn determinant(m: &[f64; 16]) -> f64 {
    m[0] * m[5] * m[10] * m[15] - m[0] * m[5] * m[11] * m[14] + m[0] * m[6] * m[11] * m[13] - m[0] * m[6] * m[9] * m[15] + m[0] * m[7] * m[9] * m[14]
        - m[0] * m[7] * m[10] * m[13]
        - m[1] * m[6] * m[11] * m[12]
        + m[1] * m[6] * m[8] * m[15]
        - m[1] * m[7] * m[8] * m[14]
        + m[1] * m[7] * m[10] * m[12]
        - m[1] * m[4] * m[10] * m[15]
        + m[1] * m[4] * m[11] * m[14]
        + m[2] * m[7] * m[8] * m[13]
        - m[2] * m[7] * m[9] * m[12]
        + m[2] * m[4] * m[9] * m[15]
        - m[2] * m[4] * m[11] * m[13]
        + m[2] * m[5] * m[11] * m[12]
        - m[2] * m[5] * m[8] * m[15]
        - m[3] * m[4] * m[9] * m[14]
        + m[3] * m[4] * m[10] * m[13]
        - m[3] * m[5] * m[10] * m[12]
        + m[3] * m[5] * m[8] * m[14]
        - m[3] * m[6] * m[8] * m[13]
        + m[3] * m[6] * m[9] * m[12]
}

/// Cython `Matrix44.inverse`: `ZeroDivisionError` for a zero determinant.
fn inverse(m: &[f64; 16]) -> Res<[f64; 16]> {
    let det = determinant(m);
    if det == 0.0 {
        return Err(PyErr::Named("ZeroDivisionError"));
    }
    let f = 1.0 / det;
    let mut r = [0.0; 16];
        r[0] = (m[6] * m[11] * m[13] - m[7] * m[10] * m[13] + m[7] * m[9] * m[14] - m[5] * m[11] * m[14] - m[6] * m[9] * m[15] + m[5] * m[10] * m[15]) * f;
        r[1] = (m[3] * m[10] * m[13] - m[2] * m[11] * m[13] - m[3] * m[9] * m[14] + m[1] * m[11] * m[14] + m[2] * m[9] * m[15] - m[1] * m[10] * m[15]) * f;
        r[2] = (m[2] * m[7] * m[13] - m[3] * m[6] * m[13] + m[3] * m[5] * m[14] - m[1] * m[7] * m[14] - m[2] * m[5] * m[15] + m[1] * m[6] * m[15]) * f;
        r[3] = (m[3] * m[6] * m[9] - m[2] * m[7] * m[9] - m[3] * m[5] * m[10] + m[1] * m[7] * m[10] + m[2] * m[5] * m[11] - m[1] * m[6] * m[11]) * f;
        r[4] = (m[7] * m[10] * m[12] - m[6] * m[11] * m[12] - m[7] * m[8] * m[14] + m[4] * m[11] * m[14] + m[6] * m[8] * m[15] - m[4] * m[10] * m[15]) * f;
        r[5] = (m[2] * m[11] * m[12] - m[3] * m[10] * m[12] + m[3] * m[8] * m[14] - m[0] * m[11] * m[14] - m[2] * m[8] * m[15] + m[0] * m[10] * m[15]) * f;
        r[6] = (m[3] * m[6] * m[12] - m[2] * m[7] * m[12] - m[3] * m[4] * m[14] + m[0] * m[7] * m[14] + m[2] * m[4] * m[15] - m[0] * m[6] * m[15]) * f;
        r[7] = (m[2] * m[7] * m[8] - m[3] * m[6] * m[8] + m[3] * m[4] * m[10] - m[0] * m[7] * m[10] - m[2] * m[4] * m[11] + m[0] * m[6] * m[11]) * f;
        r[8] = (m[5] * m[11] * m[12] - m[7] * m[9] * m[12] + m[7] * m[8] * m[13] - m[4] * m[11] * m[13] - m[5] * m[8] * m[15] + m[4] * m[9] * m[15]) * f;
        r[9] = (m[3] * m[9] * m[12] - m[1] * m[11] * m[12] - m[3] * m[8] * m[13] + m[0] * m[11] * m[13] + m[1] * m[8] * m[15] - m[0] * m[9] * m[15]) * f;
        r[10] = (m[1] * m[7] * m[12] - m[3] * m[5] * m[12] + m[3] * m[4] * m[13] - m[0] * m[7] * m[13] - m[1] * m[4] * m[15] + m[0] * m[5] * m[15]) * f;
        r[11] = (m[3] * m[5] * m[8] - m[1] * m[7] * m[8] - m[3] * m[4] * m[9] + m[0] * m[7] * m[9] + m[1] * m[4] * m[11] - m[0] * m[5] * m[11]) * f;
        r[12] = (m[6] * m[9] * m[12] - m[5] * m[10] * m[12] - m[6] * m[8] * m[13] + m[4] * m[10] * m[13] + m[5] * m[8] * m[14] - m[4] * m[9] * m[14]) * f;
        r[13] = (m[1] * m[10] * m[12] - m[2] * m[9] * m[12] + m[2] * m[8] * m[13] - m[0] * m[10] * m[13] - m[1] * m[8] * m[14] + m[0] * m[9] * m[14]) * f;
        r[14] = (m[2] * m[5] * m[12] - m[1] * m[6] * m[12] - m[2] * m[4] * m[13] + m[0] * m[6] * m[13] + m[1] * m[4] * m[14] - m[0] * m[5] * m[14]) * f;
        r[15] = (m[1] * m[6] * m[8] - m[2] * m[5] * m[8] + m[2] * m[4] * m[9] - m[0] * m[6] * m[9] - m[1] * m[4] * m[10] + m[0] * m[5] * m[10]) * f;
    Ok(r)
}

fn dict_get(db: &EntityDb, dict: Id, key: &str) -> Option<Id> {
    let Some(Obj::Dict { entries, .. }) = &db.records[dict].extra.obj else { return None };
    let handle = &entries.iter().find(|(k, _)| k == key)?.1;
    db.get(handle)
}

fn dict_has_key(db: &EntityDb, dict: Id, key: &str) -> bool {
    matches!(&db.records[dict].extra.obj, Some(Obj::Dict { entries, .. }) if entries.iter().any(|(k, _)| k == key))
}

fn is_dict(db: &EntityDb, id: Id) -> bool {
    db.records[id].entity.alive && matches!(db.records[id].extra.obj, Some(Obj::Dict { .. }))
}

fn is_type(db: &EntityDb, id: Id, dxftype: &str) -> bool {
    db.records[id].entity.alive && db.records[id].entity.dxftype == dxftype
}

/// `has_extension_dict`: the xdict of `id` if it is alive.
fn xdict_of(db: &EntityDb, id: Id) -> Option<Id> {
    db.records[id].extra.xdict.filter(|&d| db.records[d].entity.alive)
}

fn find_section(items: &[CompiledItem], key: &str) -> Option<(usize, usize)> {
    let mut start = None;
    for (index, item) in items.iter().enumerate() {
        let CompiledItem::Tag(tag) = item else { continue };
        if tag.code != SECTION_MARKER {
            continue;
        }
        if matches!(&tag.value, TagValue::Str(s) if s == key) {
            start = Some(index);
        } else if let Some(start) = start {
            return Some((start, index));
        }
    }
    start.map(|s| (s, items.len()))
}

fn set_section(items: &mut Vec<CompiledItem>, key: &str, tags: Vec<CompiledItem>) {
    match find_section(items, key) {
        None => {
            items.push(CompiledItem::Tag(DxfTag::new(SECTION_MARKER, TagValue::Str(key.to_string()))));
            items.extend(tags);
        }
        Some((start, end)) => {
            items.splice(start + 1..end, tags);
        }
    }
}

fn vertex_tags(vertices: &[V2]) -> Vec<CompiledItem> {
    vertices.iter().map(|v| CompiledItem::Vertex(DxfVertex::new(VERTEX_CODE, vec![v[0], v[1], 0.0]))).collect()
}

fn parse_vertices(values: &Value) -> Res<Vec<V2>> {
    let items = values.as_array().ok_or(PyErr::TypeError)?;
    items.iter().map(|v| json_vec(v).map(|p| [p.x, p.y])).collect()
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        _ => false,
    }
}

fn vec_json(v: &Value) -> Res<Value> {
    let p = json_vec(v)?;
    Ok(json!([p.x, p.y, p.z]))
}

impl Drawing {
    /// `get_spatial_filter(insert)`.
    fn find_spatial_filter(&self, entity: Id) -> Option<Id> {
        let db = &self.tables.db;
        let xdict = xdict_of(db, entity)?;
        let acad_filter = dict_get(db, xdict, ACAD_FILTER).filter(|&d| is_dict(db, d))?;
        dict_get(db, acad_filter, SPATIAL).filter(|&s| is_type(db, s, "SPATIAL_FILTER"))
    }

    /// `XClip(insert)`.
    pub fn xclip_new(&self, insert: Id) -> Res<Clipper> {
        if self.tables.db.records[insert].entity.dxftype != "INSERT" {
            return Err(dxf_type_error());
        }
        Ok(Clipper { insert, sf: self.find_spatial_filter(insert) })
    }

    /// `new_spatial_filter(insert)`.
    fn new_spatial_filter(&mut self, insert: Id) -> Res<Id> {
        let Drawing { tables, objects, .. } = self;
        let db = &mut tables.db;
        let xdict = match xdict_of(db, insert) {
            Some(d) => d,
            None => {
                layout_core::new_extension_dict(db, objects, insert)?;
                db.records[insert].extra.xdict.ok_or(PyErr::AssertionError)?
            }
        };
        let xdict_handle = db.handle_of(xdict)?.ok_or(PyErr::Unsupported)?;
        let acad_filter = match dict_get(db, xdict, ACAD_FILTER) {
            Some(d) if is_dict(db, d) => d,
            Some(_) => return Err(PyErr::DxfStructureError),
            None if dict_has_key(db, xdict, ACAD_FILTER) => return Err(PyErr::DxfStructureError),
            None => {
                let d = new_object(db, objects, "DICTIONARY", &[("owner", json!(xdict_handle)), ("hard_owned", json!(true))])?;
                dict_add(db, xdict, ACAD_FILTER, d)?;
                d
            }
        };
        if let Some(sf) = dict_get(db, acad_filter, SPATIAL).filter(|&s| is_type(db, s, "SPATIAL_FILTER")) {
            return Ok(sf);
        }
        let filter_handle = db.handle_of(acad_filter)?.ok_or(PyErr::Unsupported)?;
        let sf = new_object(db, objects, "SPATIAL_FILTER", &[("owner", json!(filter_handle))])?;
        db.records[sf].extra.obj = Some(Obj::Spatial { vertices: Vec::new(), inverse: IDENTITY12, transform: IDENTITY12 });
        db.records[sf].entity.reactors.insert(filter_handle);
        dict_add(db, acad_filter, SPATIAL, sf)?;
        Ok(sf)
    }

    fn roundtrip_xrecord(&self, sf: Option<Id>) -> Option<Id> {
        let db = &self.tables.db;
        let sf = sf.filter(|&s| db.records[s].entity.alive)?;
        let xdict = xdict_of(db, sf)?;
        dict_get(db, xdict, XREC_ROUNDTRIP).filter(|&x| is_type(db, x, "XRECORD"))
    }

    fn xrecord_items(&self, xrec: Id) -> &[CompiledItem] {
        match &self.tables.db.records[xrec].extra.obj {
            Some(Obj::Xrecord(items)) => items,
            _ => &[],
        }
    }

    fn section_vertices(&self, xrec: Id, key: &str, m: &Matrix44) -> Vec<V2> {
        let items = self.xrecord_items(xrec);
        let Some((start, end)) = find_section(items, key) else { return Vec::new() };
        let points: Vec<V2> = items[start + 1..end]
            .iter()
            .filter_map(|item| match item {
                CompiledItem::Vertex(v) => Some([v.coords[0], v.coords[1]]),
                _ => None,
            })
            .collect();
        transform(m, &points)
    }

    fn section_len(&self, xrec: Id, key: &str) -> usize {
        find_section(self.xrecord_items(xrec), key).map_or(0, |(start, end)| end - start - 1)
    }

    pub fn xclip_is_inverted(&self, c: &Clipper) -> bool {
        let Some(xrec) = self.roundtrip_xrecord(c.sf) else { return false };
        find_section(self.xrecord_items(xrec), INVERTED).is_some()
    }

    pub fn xclip_is_enabled(&self, c: &Clipper) -> Res<bool> {
        let Some(sf) = c.sf else { return Ok(false) };
        Ok(truthy(&self.clipping_flag(sf)?))
    }

    /// `dxf.is_clipping_enabled` with the DXF default of 1.
    fn clipping_flag(&self, sf: Id) -> Res<Value> {
        let value = self.tables.db.alive(sf)?.entity.ns.get("is_clipping_enabled", Value::Null).map_err(ns_err)?;
        Ok(if value.is_null() { json!(1) } else { value })
    }

    pub fn xclip_props(&self, c: &Clipper) -> Res<Value> {
        let has = c.sf.is_some();
        let enabled = self.xclip_is_enabled(c)?;
        Ok(json!({"has": has, "enabled": enabled, "inverted": self.xclip_is_inverted(c)}))
    }

    pub fn xclip_set_enabled(&mut self, c: &Clipper, enabled: bool) -> Res<()> {
        let Some(sf) = c.sf else { return Ok(()) };
        self.tables.db.alive_mut(sf)?.entity.ns.set("is_clipping_enabled", json!(enabled as i64)).map_err(ns_err)
    }

    fn spatial(&self, sf: Id) -> Res<(Vec<V2>, [f64; 12], [f64; 12])> {
        match &self.tables.db.alive(sf)?.extra.obj {
            Some(Obj::Spatial { vertices, inverse, transform }) => Ok((vertices.clone(), *inverse, *transform)),
            _ => Err(PyErr::Unsupported),
        }
    }

    pub fn xclip_block_path(&self, c: &Clipper) -> Res<ClipPath> {
        let Some(sf) = c.sf else { return Ok(ClipPath::default()) };
        let (boundary, inverse_values, _) = self.spatial(sf)?;
        let m = matrix(mat16(&inverse_values))?;
        let mut vertices = transform(&m, &boundary);
        if vertices.len() == 2 {
            vertices = rect_path(&vertices)?;
        }
        let mut path = ClipPath { vertices, ..ClipPath::default() };
        if let Some(xrec) = self.roundtrip_xrecord(c.sf) {
            path.inverted_clip = self.section_vertices(xrec, INVERTED, &m);
            path.inverted_clip_compare = self.section_vertices(xrec, COMPARE, &m);
            path.is_inverted_clip = true;
        }
        Ok(path)
    }

    fn base_point(&self, insert: Id) -> Res<Vec3> {
        let db = &self.tables.db;
        let name = block_name(db, insert)?;
        let Some(record) = self.blocks.get(&self.tables, &name)? else { return Ok(Vec3::from_xyz(0.0, 0.0, 0.0)) };
        let block = db.records[record].extra.block.ok_or(PyErr::AssertionError)?;
        json_vec(&db.alive(block)?.entity.ns.attr("base_point").map_err(ns_err)?)
    }

    fn xclip_insert_matrix(&self, insert: Id) -> Res<Matrix44> {
        let base = self.base_point(insert)?;
        insert_matrix(&self.tables.db, insert, base)
    }

    pub fn xclip_wcs_path(&self, c: &Clipper) -> Res<ClipPath> {
        if c.sf.is_none() {
            return Ok(ClipPath::default());
        }
        let block = self.xclip_block_path(c)?;
        let m = self.xclip_insert_matrix(c.insert)?;
        let mut vertices = transform(&m, &block.vertices);
        if vertices.len() == 2 {
            vertices = rect_path(&vertices)?;
        }
        let mut path = ClipPath { vertices, is_inverted_clip: block.is_inverted_clip, ..ClipPath::default() };
        if block.is_inverted_clip {
            let mut inverted = transform(&m, &block.inverted_clip);
            if inverted.len() == 2 {
                inverted = rect_path(&inverted)?;
            }
            path.inverted_clip = inverted;
            path.inverted_clip_compare = transform(&m, &block.inverted_clip_compare);
        }
        Ok(path)
    }

    pub fn xclip_set_block(&mut self, c: &mut Clipper, vertices: &[V2]) -> Res<()> {
        if c.sf.is_none() {
            c.sf = Some(self.new_spatial_filter(c.insert)?);
        }
        let sf = c.sf.ok_or(PyErr::AssertionError)?;
        let db = &mut self.tables.db;
        let record = db.alive_mut(sf)?;
        record.extra.obj = Some(Obj::Spatial { vertices: vertices.to_vec(), inverse: IDENTITY12, transform: IDENTITY12 });
        if vertices.len() < 2 {
            return Err(PyErr::DxfValueError);
        }
        let ns = &mut record.entity.ns;
        for (key, value) in [
            ("origin", json!([0.0, 0.0, 0.0])),
            ("extrusion", json!([0.0, 0.0, 1.0])),
            ("has_front_clipping_plane", json!(0)),
            ("front_clipping_plane_distance", json!(0.0)),
            ("has_back_clipping_plane", json!(0)),
            ("back_clipping_plane_distance", json!(0.0)),
        ] {
            ns.set(key, value).map_err(ns_err)?;
        }
        if let Some(xdict) = record.extra.xdict.take() {
            db.destroy_xdict(xdict);
        }
        Ok(())
    }

    pub fn xclip_set_wcs(&mut self, c: &mut Clipper, vertices: &[V2]) -> Res<()> {
        let m = self.xclip_insert_matrix(c.insert)?;
        let inv = matrix(inverse(&m.as_array())?)?;
        let mut list = vertices.to_vec();
        if list.len() == 2 {
            list = rect_path(&list)?;
        }
        let transformed = transform(&inv, &list);
        self.xclip_set_block(c, &transformed)
    }

    fn block_extents(&self, insert: Id) -> Res<Vec<V2>> {
        let db = &self.tables.db;
        let name = block_name(db, insert)?;
        let Some(record) = self.blocks.get(&self.tables, &name)? else { return Ok(Vec::new()) };
        let entities: Vec<Value> = layout_core::entities(db, record)
            .into_iter()
            .map(|e| {
                let entity = &db.records[e].entity;
                json!({"type": entity.dxftype, "attribs": entity.ns.values_clone()})
            })
            .collect();
        let result = dxf_entity::extents::run(&json!({"ty": "extents", "fast": true, "entities": entities, "blocks": {}}));
        match &result["value"]["ok"] {
            Value::Array(b) if b.len() == 2 => {
                let at = |i: usize, j: usize| b[i][j].as_f64().ok_or(PyErr::Unsupported);
                Ok(vec![[at(0, 0)?, at(0, 1)?], [at(1, 0)?, at(1, 1)?]])
            }
            Value::Null => Ok(Vec::new()),
            _ => Err(PyErr::Unsupported),
        }
    }

    pub fn xclip_invert(&mut self, c: &mut Clipper, extents: Option<Vec<V2>>, flag: bool) -> Res<()> {
        if !flag {
            return Ok(());
        }
        let current = self.xclip_block_path(c)?;
        if current.vertices.len() < 2 {
            return Err(PyErr::DxfValueError);
        }
        if current.is_inverted_clip {
            return Err(PyErr::DxfValueError);
        }
        let mut grow = 0.0;
        let extents = match extents {
            Some(e) => e,
            None => {
                grow = INVERT_GROW;
                self.block_extents(c.insert)?
            }
        };
        let to3 = |v: &[V2]| -> Vec<[f64; 3]> { v.iter().map(|p| [p[0], p[1], 0.0]).collect() };
        let mut bbox = BBox::new(2, &to3(&extents));
        bbox.extend(&to3(&current.vertices));
        if !bbox.has_data() {
            return Err(PyErr::DxfValueError);
        }
        if grow != 0.0 {
            let size = bbox.size();
            bbox.grow(size[0].max(size[1]) * grow).map_err(geo_err)?;
        }
        let hole: Vec<(f64, f64)> = current.vertices.iter().map(|v| (v[0], v[1])).collect();
        let compare = make_inverted_polygon(&hole, (bbox.min[0], bbox.min[1]), (bbox.max[0], bbox.max[1]), POLYGON_TOLERANCE).map_err(geo_err)?;
        let compare: Vec<V2> = compare.iter().map(|p| [p.0, p.1]).collect();
        self.xclip_set_block(c, &compare)?;
        self.set_inverted_sections(c, &current.vertices, &compare)
    }

    fn set_inverted_sections(&mut self, c: &Clipper, clip: &[V2], compare: &[V2]) -> Res<()> {
        let sf = c.sf.ok_or(PyErr::AssertionError)?;
        let Drawing { tables, objects, .. } = self;
        let db = &mut tables.db;
        let xdict = match xdict_of(db, sf) {
            Some(d) => d,
            None => {
                layout_core::new_extension_dict(db, objects, sf)?;
                db.records[sf].extra.xdict.ok_or(PyErr::AssertionError)?
            }
        };
        let xrec = match dict_get(db, xdict, XREC_ROUNDTRIP) {
            Some(x) if is_type(db, x, "XRECORD") => x,
            _ => {
                let x = layout_core::xdict_add(db, objects, sf, XREC_ROUNDTRIP, "xrecord")?;
                let handle = db.handle_of(xdict)?.ok_or(PyErr::Unsupported)?;
                db.records[x].entity.reactors = std::iter::once(handle).collect();
                x
            }
        };
        let Some(Obj::Xrecord(items)) = &mut db.records[xrec].extra.obj else { return Err(PyErr::Unsupported) };
        set_section(items, INVERTED, vertex_tags(clip));
        set_section(items, COMPARE, vertex_tags(compare));
        Ok(())
    }

    pub fn xclip_discard(&mut self, c: &mut Clipper) -> Res<()> {
        let Some(sf) = c.sf else { return Ok(()) };
        let db = &mut self.tables.db;
        let xdict = xdict_of(db, c.insert).ok_or(PyErr::AttributeError)?;
        dict_entries(db, xdict)?.retain(|(k, _)| k != ACAD_FILTER);
        db.delete_entity(sf)?;
        c.sf = None;
        Ok(())
    }

    pub fn xclip_cleanup(&mut self, c: &Clipper) {
        let db = &mut self.tables.db;
        let Some(xdict) = xdict_of(db, c.insert) else { return };
        let empty = matches!(&db.records[xdict].extra.obj, Some(Obj::Dict { entries, .. }) if entries.is_empty());
        if empty {
            db.destroy_xdict(xdict);
            db.records[c.insert].extra.xdict = None;
        }
    }

    pub fn xclip_insert_has_xdict(&self, c: &Clipper) -> bool {
        xdict_of(&self.tables.db, c.insert).is_some()
    }

    pub fn sf_in_objects(&self, sf: Id) -> bool {
        self.tables.db.records[sf].entity.alive && self.objects.ids().contains(&sf)
    }

    pub fn objects_alive_len(&self) -> usize {
        self.objects.ids().iter().filter(|&&id| self.tables.db.records[id].entity.alive).count()
    }

    pub fn xclip_structure(&self, c: &Clipper) -> Res<Value> {
        let Some(sf) = c.sf else { return Ok(json!({"sf": false})) };
        let db = &self.tables.db;
        let record = db.alive(sf)?;
        let owner = record.entity.ns.attr("owner").map_err(ns_err)?;
        let af = owner.as_str().and_then(|h| db.get(h)).ok_or(PyErr::AttributeError)?;
        let af_handle = db.handle_of(af)?;
        let hard_owned = truthy(&db.alive(af)?.entity.ns.attr("hard_owned").map_err(ns_err)?);
        let xdict = xdict_of(db, c.insert).ok_or(PyErr::AttributeError)?;
        let handle = db.handle_of(sf)?;
        Ok(json!({
            "sf": true,
            "bound": handle.as_deref().is_some_and(|h| db.get(h) == Some(sf)),
            "owner_is_dict": is_dict(db, af),
            "hard_owned": hard_owned,
            "spatial_is_sf": dict_get(db, af, SPATIAL) == Some(sf),
            "reactor": af_handle.as_ref().is_some_and(|h| record.entity.reactors.contains(h)),
            "xdict_ok": dict_get(db, xdict, ACAD_FILTER) == Some(af),
            "in_objects": self.sf_in_objects(sf),
        }))
    }

    pub fn xclip_sf_data(&self, c: &Clipper) -> Res<Value> {
        let Some(sf) = c.sf else { return Ok(Value::Null) };
        let (boundary, inverse_values, transform_values) = self.spatial(sf)?;
        let ns = &self.tables.db.alive(sf)?.entity.ns;
        let get = |key: &str| ns.get(key, Value::Null).map_err(ns_err);
        Ok(json!({
            "origin": vec_json(&get("origin")?)?,
            "extrusion": vec_json(&get("extrusion")?)?,
            "front": get("has_front_clipping_plane")?,
            "front_distance": get("front_clipping_plane_distance")?,
            "back": get("has_back_clipping_plane")?,
            "back_distance": get("back_clipping_plane_distance")?,
            "enabled": self.clipping_flag(sf)?,
            "inverse": mat16(&inverse_values),
            "transform": mat16(&transform_values),
            "boundary": boundary,
        }))
    }

    pub fn xclip_sections(&self, c: &Clipper) -> Res<Value> {
        let Some(xrec) = self.roundtrip_xrecord(c.sf) else { return Ok(Value::Null) };
        let db = &self.tables.db;
        let sf = c.sf.ok_or(PyErr::AssertionError)?;
        let xdict = xdict_of(db, sf).ok_or(PyErr::AttributeError)?;
        let handle = db.handle_of(xdict)?;
        Ok(json!({
            "inverted": self.section_len(xrec, INVERTED),
            "compare": self.section_len(xrec, COMPARE),
            "reactor": handle.as_ref().is_some_and(|h| db.records[xrec].entity.reactors.contains(h)),
        }))
    }
}

pub fn parse_xclip_vertices(values: &Value) -> Res<Vec<V2>> {
    parse_vertices(values)
}
