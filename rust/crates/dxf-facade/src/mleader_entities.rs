//! `add_multileader`: MULTILEADER creation, mirroring the oracle's lowest
//! creation API. The oracle has no one-shot `add_multileader`; its entry points are
//! `layout.add_multileader_mtext(style)` / `add_multileader_block(style)`
//! (`graphicsfactory._make_multileader` + `MultiLeader{MText,Block}Builder`). This builder
//! follows `MultiLeaderMTextBuilder.quick_leader` (set_content, set_connection_types,
//! add_leader_line, build) and the same steps for BLOCK content, on top of
//! `dxf_mleader::builder::Builder`.
//!
//! `leader_points`: the first point is the arrow target, the last one the last leader point
//! (where the dogleg starts); the points before the last one are the leader line vertices.
//! The content is attached on the left side when `last.x > first.x`, else on the right side
//! (as in `quick_leader`; the MTEXT alignment follows the side). Only horizontal
//! connections and the xy-plane (z ignored, like the oracle's `Vec2`) are supported.
//!
//! Content `None` has no oracle builder: the entity gets `content_type` 0, no MTEXT/BLOCK
//! data and the content point at the end of the dogleg.
//!
//! Error kinds: R12 -> `DXFVersionError`, unknown MLEADERSTYLE -> `DXFValueError`, unknown
//! text style -> `DXFTableEntryError`, unknown BLOCK / bad scale -> `ValueError`, fewer than
//! two points -> `ValueError` (the oracle has no such check). Builder failures keep their
//! kind (`Unsupported` = a non-monospace style font needed for measuring but no font file
//! available; the pinned DejaVu file of the repo is used when it exists).
use super::core::{err, Facade};
use super::entities::CommonAttribs;
use super::{FacadeError, Res};
use dxf_doc::entitydb::Id;
use dxf_doc::factories;
use dxf_doc::layout_core;
use dxf_doc::mleader::{LeaderData, LeaderLine, MLeader};
use dxf_doc::pyval::PyVal;
use dxf_doc::tables::{LTYPE, STYLE};
use dxf_doc::xref;
use dxf_mleader::builder::{set_connection_types, BlockDef, Builder, Color, Style, StyleFont};
use serde_json::{json, Value};

const DXF2000: &str = "AC1015";
const BY_BLOCK_RAW_VALUE: i64 = -1056964608;
const MIDDLE_OF_TOP_LINE: i64 = 1;
const ALIGN_LEFT: i64 = 1;
const ALIGN_RIGHT: i64 = 3;
const BLOCK_CENTER_EXTENTS: i64 = 0;
const CONTENT_NONE: i64 = 0;
const ALL_OVERRIDES: i64 = 0x7FFF_FFFF;
const BY_LAYER_LINETYPE: &str = "BYLAYER";
const BUNDLED_FONT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../dxf-fonts/data/DejaVuSans.ttf");
const STYLE_KEYS: [&str; 41] = [
    "content_type", "draw_mleader_order_type", "draw_leader_order_type", "max_leader_segments_points",
    "first_segment_angle_constraint", "second_segment_angle_constraint", "leader_type", "leader_line_color",
    "leader_linetype_handle", "leader_lineweight", "has_landing", "landing_gap_size", "has_dogleg",
    "dogleg_length", "name", "arrow_head_handle", "arrow_head_size", "default_text_content",
    "text_style_handle", "text_left_attachment_type", "text_angle_type", "text_alignment_type",
    "text_right_attachment_type", "text_color", "char_height", "has_text_frame", "text_align_always_left",
    "align_space", "has_block_scaling", "block_record_handle", "block_color", "block_scale_x", "block_scale_y",
    "block_scale_z", "has_block_rotation", "block_rotation", "block_connection_type", "scale",
    "overwrite_property_value", "is_annotative", "break_gap_size",
];
const STYLE_KEYS_2010: [&str; 3] = ["text_attachment_direction", "text_bottom_attachment_type", "text_top_attachment_type"];

#[derive(Debug, Clone)]
pub enum MLeaderContent {
    MText {
        text: String,
        /// ACI; `None` = style value.
        color: Option<i64>,
        /// Unscaled; 0 = style value.
        char_height: f64,
        /// Text style name; `None` = style value.
        style: Option<String>,
    },
    /// Block content; `alignment` 0 = center of extents, 1 = insertion point.
    Block { name: String, color: Option<i64>, scale: f64, alignment: i64 },
    None,
}

#[derive(Debug, Clone)]
pub struct MLeaderParams {
    pub common: CommonAttribs,
    pub style: String,
    pub leader_points: Vec<[f64; 3]>,
    pub content: MLeaderContent,
    /// Horizontal connection type (0-8 / -1 by style); `None` = 1 (middle of top line).
    pub connection: Option<i64>,
    /// Overall scaling, > 0; `None` = style scale.
    pub scale: Option<f64>,
    /// Unscaled; `Some(0.0)` = no dogleg; `None` = style value.
    pub dogleg_length: Option<f64>,
    /// Unscaled; given together with or without a dogleg it replaces the style gap (0 when only
    /// `dogleg_length` is set, like `set_connection_properties`); `None` = style value.
    pub landing_gap: Option<f64>,
    /// Font files for text measuring; empty = the pinned DejaVuSans.ttf when it exists.
    pub font_files: Vec<String>,
}

impl Default for MLeaderParams {
    fn default() -> Self {
        Self {
            common: CommonAttribs::default(),
            style: "Standard".to_string(),
            leader_points: Vec::new(),
            content: MLeaderContent::None,
            connection: None,
            scale: None,
            dogleg_length: None,
            landing_gap: None,
            font_files: Vec::new(),
        }
    }
}

fn kind(e: String) -> FacadeError {
    FacadeError::new(&e, format!("{e} raised by the MULTILEADER builder"))
}

fn value_err(message: impl Into<String>) -> FacadeError {
    FacadeError::new("ValueError", message)
}

fn ns_get(f: &Facade, id: Id, key: &str) -> Res<Value> {
    f.doc.tables.db.alive(id).map_err(err)?.entity.ns.get_default(key).map_err(|e| err(dxf_doc::entitydb::ns_err(e)))
}

fn num(f: &Facade, id: Id, key: &str) -> Res<f64> {
    ns_get(f, id, key)?.as_f64().ok_or_else(|| value_err(format!("{key} is not a number")))
}

fn int(f: &Facade, id: Id, key: &str) -> Res<i64> {
    ns_get(f, id, key)?.as_i64().ok_or_else(|| value_err(format!("{key} is not an integer")))
}

fn text(f: &Facade, id: Id, key: &str) -> Res<String> {
    Ok(ns_get(f, id, key)?.as_str().unwrap_or_default().to_string())
}

fn xy(p: &[f64; 3]) -> [f64; 2] {
    [p[0], p[1]]
}

impl Facade {
    fn mleader_style(&mut self, name: &str) -> Res<Id> {
        let found = xref::collection_get(&mut self.doc, xref::ACAD_MLEADERSTYLE, name).map_err(err)?;
        found.ok_or_else(|| FacadeError::new("DXFValueError", format!("MLEADERSTYLE '{name}' does not exist")))
    }

    fn builder_style(&self, style: Id) -> Res<Style> {
        let handle = ns_get(self, style, "block_record_handle")?;
        Ok(Style {
            char_height: num(self, style, "char_height")?,
            landing_gap_size: num(self, style, "landing_gap_size")?,
            default_text_content: text(self, style, "default_text_content")?,
            text_style_handle: text(self, style, "text_style_handle")?,
            text_color: int(self, style, "text_color")?,
            text_left_attachment_type: int(self, style, "text_left_attachment_type")?,
            text_right_attachment_type: int(self, style, "text_right_attachment_type")?,
            text_top_attachment_type: int(self, style, "text_top_attachment_type")?,
            text_bottom_attachment_type: int(self, style, "text_bottom_attachment_type")?,
            scale: num(self, style, "scale")?,
            dogleg_length: num(self, style, "dogleg_length")?,
            block_scale_vector: [num(self, style, "block_scale_x")?, num(self, style, "block_scale_y")?, num(self, style, "block_scale_z")?],
            block_rotation: num(self, style, "block_rotation")?,
            block_color: int(self, style, "block_color")?,
            block_connection_type: int(self, style, "block_connection_type")?,
            block_record_handle: handle.as_str().map(str::to_string),
        })
    }

    fn style_fonts(&self) -> Res<Vec<StyleFont>> {
        let db = &self.doc.tables.db;
        let mut fonts = Vec::new();
        for id in self.doc.tables.iter_entries(STYLE) {
            fonts.push(StyleFont {
                handle: db.handle_of(id).map_err(err)?.unwrap_or_default(),
                name: text(self, id, "name")?,
                font: text(self, id, "font")?,
                height: num(self, id, "height")?,
                width: num(self, id, "width")?,
            });
        }
        Ok(fonts)
    }

    fn block_defs(&self) -> Res<Vec<BlockDef>> {
        let doc = &self.doc;
        let mut defs = Vec::new();
        for name in doc.blocks.block_names(&doc.tables) {
            let lower = name.to_lowercase();
            if lower.starts_with("*model_space") || lower.starts_with("*paper_space") {
                continue;
            }
            let Some(record) = doc.blocks.get(&doc.tables, &PyVal::Str(name.clone())).map_err(err)? else { continue };
            let block = doc.tables.db.alive(record).map_err(err)?.extra.block;
            let base = match block {
                Some(b) => ns_get(self, b, "base_point")?,
                None => json!([0.0, 0.0, 0.0]),
            };
            let entities = layout_core::entities(&doc.tables.db, record)
                .into_iter()
                .map(|e| {
                    let view = self.view_of(e)?;
                    Ok(json!({"type": view.dxftype, "attribs": view.attribs}))
                })
                .collect::<Res<Vec<Value>>>()?;
            let name = text(self, record, "name")?;
            defs.push(BlockDef {
                handle: doc.tables.db.handle_of(record).map_err(err)?.unwrap_or_default(),
                base_point: [base[0].as_f64().unwrap_or(0.0), base[1].as_f64().unwrap_or(0.0), base[2].as_f64().unwrap_or(0.0)],
                name,
                entities,
            });
        }
        Ok(defs)
    }

    /// `layout.add_multileader_*` + builder steps in one call; see the module docs.
    pub fn add_multileader(&mut self, layout: &str, p: MLeaderParams) -> Res<String> {
        let record = self.record_of(layout)?;
        if self.doc.version.as_str() < DXF2000 {
            return Err(FacadeError::new("DXFVersionError", "MULTILEADER requires DXF R2000"));
        }
        let style = self.mleader_style(&p.style)?;
        if p.leader_points.len() < 2 {
            return Err(value_err("a MULTILEADER needs at least 2 leader points"));
        }
        let style_handle = self.doc.tables.db.handle_of(style).map_err(err)?.unwrap_or_default();
        let mut attribs: factories::Attribs = vec![("layer".to_string(), PyVal::Str(p.common.layer.clone()))];
        if let Some(color) = p.common.color {
            attribs.push(("color".to_string(), PyVal::Int(color)));
        }
        if let Some(linetype) = &p.common.linetype {
            attribs.push(("linetype".to_string(), PyVal::Str(linetype.clone())));
        }
        attribs.push(("style_handle".to_string(), PyVal::Str(style_handle)));
        let id = factories::new_entity(&mut self.doc.tables.db, record, "MULTILEADER", &attribs).map_err(err)?;
        let handle = self.doc.tables.db.handle_of(id).map_err(err)?.unwrap_or_default();
        if let Err(e) = self.fill_multileader(id, style, &p) {
            let _ = self.delete_entity(&handle);
            return Err(e);
        }
        Ok(handle)
    }

    fn set_ml(&mut self, id: Id, key: &str, value: Value) -> Res<()> {
        self.doc.tables.db.set_ns(id, key, value).map_err(err)
    }

    fn fill_multileader(&mut self, id: Id, style: Id, p: &MLeaderParams) -> Res<()> {
        for key in STYLE_KEYS.iter().chain(STYLE_KEYS_2010.iter()) {
            let supported = self.doc.tables.db.alive(id).map_err(err)?.entity.ns.is_supported(key);
            if supported {
                let value = ns_get(self, style, key)?;
                self.set_ml(id, key, value)?;
            }
        }
        let scale_vector = json!([num(self, style, "block_scale_x")?, num(self, style, "block_scale_y")?, num(self, style, "block_scale_z")?]);
        self.set_ml(id, "block_scale_vector", scale_vector)?;

        let mtext_content = !matches!(p.content, MLeaderContent::Block { .. });
        let mut b = Builder::new(self.builder_style(style)?, mtext_content).map_err(kind)?;
        b.style_fonts = self.style_fonts()?;
        b.font_files = if p.font_files.is_empty() && std::path::Path::new(BUNDLED_FONT).exists() { vec![BUNDLED_FONT.to_string()] } else { p.font_files.clone() };
        b.layer = p.common.layer.clone();
        let mut has_dogleg = int(self, id, "has_dogleg")? != 0;

        if let Some(scale) = p.scale {
            let old = num(self, id, "scale")?;
            b.set_overall_scaling(scale).map_err(kind)?;
            let conversion = if old == 0.0 { scale } else { scale / old };
            let dogleg = num(self, id, "dogleg_length")? * conversion;
            self.set_ml(id, "scale", json!(scale))?;
            self.set_ml(id, "dogleg_length", json!(dogleg))?;
        }
        let scale = num(self, id, "scale")?;
        if let Some(dogleg) = p.dogleg_length {
            has_dogleg = dogleg != 0.0;
            if has_dogleg {
                self.set_ml(id, "dogleg_length", json!(dogleg * scale))?;
            }
            self.set_ml(id, "has_dogleg", json!(i64::from(has_dogleg)))?;
        }
        // set_connection_properties resets the gap (0.0 unless given) together with the dogleg
        if p.landing_gap.is_some() || p.dogleg_length.is_some() {
            b.ctx.landing_gap_size = p.landing_gap.unwrap_or(0.0) * scale;
        }
        let dogleg_length = num(self, id, "dogleg_length")?;
        b.dogleg_length = dogleg_length;

        match &p.content {
            MLeaderContent::MText { text, color, char_height, style: text_style } => {
                let handle = match text_style {
                    Some(name) => Some(self.text_style_handle(name)?),
                    None => None,
                };
                // quick_leader forces the alignment by the connection side below
                let side_right = p.leader_points[p.leader_points.len() - 1][0] - p.leader_points[0][0] <= 0.0;
                let alignment = if side_right { ALIGN_RIGHT } else { ALIGN_LEFT };
                b.set_content(text, color.map(Color::Aci), *char_height, alignment, handle).map_err(kind)?;
            }
            MLeaderContent::Block { name, color, scale: block_scale, alignment } => {
                let known = self.doc.blocks.get(&self.doc.tables, &PyVal::Str(name.clone())).map_err(err)?;
                if known.is_none() {
                    return Err(value_err(format!("undefined BLOCK '{name}'")));
                }
                b.blocks = self.block_defs()?;
                b.set_block_content(name, color.map(Color::Aci), *block_scale, *alignment).map_err(kind)?;
            }
            MLeaderContent::None => {
                b.ctx.mtext = None;
                b.ctx.block = None;
                b.content_type = CONTENT_NONE;
            }
        }
        let connection = p.connection.unwrap_or(MIDDLE_OF_TOP_LINE);
        set_connection_types(&mut b, connection, connection, 0, 0);

        self.build_leader(id, &mut b, p, has_dogleg, dogleg_length)?;
        self.store_multileader(id, &b)
    }

    fn text_style_handle(&self, name: &str) -> Res<String> {
        let ids = self.doc.tables.get(STYLE, &PyVal::Str(name.to_string())).map_err(err)?;
        self.doc.tables.db.handle_of(ids[0]).map_err(err)?.ok_or_else(|| value_err("text style without handle"))
    }

    fn build_leader(&mut self, id: Id, b: &mut Builder, p: &MLeaderParams, has_dogleg: bool, dogleg_length: f64) -> Res<()> {
        let points = &p.leader_points;
        let first = xy(&points[0]);
        let last = xy(&points[points.len() - 1]);
        // content is left of the leader's end point when the leader runs to the right
        let left_side = last[0] - first[0] > 0.0;
        let dir = if left_side { 1.0 } else { -1.0 };
        let dogleg = if has_dogleg { dogleg_length } else { 0.0 };
        let gap = b.ctx.landing_gap_size;

        let mut rel = [0.0, 0.0];
        if !matches!(p.content, MLeaderContent::None) {
            let mut probe = b.clone();
            probe.build((0.0, 0.0), 0.0).map_err(kind)?;
            rel = [probe.ctx.base_point[0], probe.ctx.base_point[1]];
        }
        let insert = match &p.content {
            MLeaderContent::None => [last[0] + dir * dogleg, last[1]],
            MLeaderContent::MText { .. } => [last[0] + dir * (dogleg + gap), last[1] - rel[1]],
            MLeaderContent::Block { alignment, .. } => {
                if !left_side && *alignment != BLOCK_CENTER_EXTENTS {
                    return Err(FacadeError::new("Unsupported", "right side block leaders need center_extents alignment"));
                }
                // right connection point of centered extents mirrors the left one
                let conn_x = if left_side { rel[0] } else { -rel[0] };
                [last[0] - conn_x + dir * dogleg, last[1] - rel[1]]
            }
        };
        if matches!(p.content, MLeaderContent::None) {
            b.ctx.base_point = [insert[0], insert[1], 0.0];
        } else {
            b.build((insert[0], insert[1]), 0.0).map_err(kind)?;
        }

        let linetype = self.doc.tables.get(LTYPE, &PyVal::Str(BY_LAYER_LINETYPE.to_string())).map_err(err)?;
        let current = self.doc.tables.db.alive(id).map_err(err)?.entity.ns.get("leader_linetype_handle", Value::Null);
        let known = matches!(&current, Ok(Value::String(h)) if self.doc.tables.db.get(h).is_some());
        if !known {
            let handle = self.doc.tables.db.handle_of(linetype[0]).map_err(err)?.unwrap_or_default();
            self.set_ml(id, "leader_linetype_handle", json!(handle))?;
        }
        self.set_ml(id, "property_override_flags", json!(ALL_OVERRIDES))?;
        self.set_ml(id, "text_attachment_direction", json!(0))?;

        let line = LeaderLine {
            vertices: points[..points.len() - 1].iter().map(|v| [v[0], v[1], 0.0]).collect(),
            breaks: Vec::new(),
            index: 0,
            color: BY_BLOCK_RAW_VALUE,
        };
        let leader = LeaderData {
            lines: vec![line],
            has_last_leader_line: 1,
            has_dogleg_vector: 1,
            last_leader_point: [last[0], last[1], 0.0],
            dogleg_vector: [dir, 0.0, 0.0],
            dogleg_length,
            index: 0,
            attachment_direction: 0,
            breaks: Vec::new(),
        };
        b.ctx.leaders.push(leader);
        Ok(())
    }

    fn store_multileader(&mut self, id: Id, b: &Builder) -> Res<()> {
        self.set_ml(id, "content_type", json!(b.content_type))?;
        self.set_ml(id, "text_color", json!(b.text_color))?;
        self.set_ml(id, "text_attachment_point", json!(b.text_attachment_point))?;
        self.set_ml(id, "text_style_handle", json!(b.text_style_handle))?;
        self.set_ml(id, "block_color", json!(b.block_color))?;
        self.set_ml(id, "block_scale_vector", json!(b.block_scale_vector))?;
        self.set_ml(id, "block_connection_type", json!(b.block_connection_type))?;
        self.set_ml(id, "block_record_handle", json!(b.block_record_handle))?;
        self.set_ml(id, "text_left_attachment_type", json!(b.ctx.left_attachment))?;
        self.set_ml(id, "text_right_attachment_type", json!(b.ctx.right_attachment))?;
        self.set_ml(id, "text_top_attachment_type", json!(b.ctx.top_attachment))?;
        self.set_ml(id, "text_bottom_attachment_type", json!(b.ctx.bottom_attachment))?;
        self.doc.tables.db.alive_mut(id).map_err(err)?.extra.mleader =
            Some(Box::new(MLeader { context: b.ctx.clone(), arrow_heads: Vec::new(), attribs: Vec::new() }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dxf_doc::mleader::Context;

    fn ctx_of(f: &Facade, handle: &str) -> Context {
        let id = f.id_of(handle).unwrap();
        f.doc.tables.db.alive(id).unwrap().extra.mleader.as_ref().unwrap().context.clone()
    }

    fn mtext_params(text: &str, points: Vec<[f64; 3]>) -> MLeaderParams {
        let content = MLeaderContent::MText { text: text.into(), color: None, char_height: 0.0, style: None };
        MLeaderParams { leader_points: points, content, ..MLeaderParams::default() }
    }

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    // Oracle values: ezdxf 1.4.5b0, R2018, `add_multileader_mtext("Standard").quick_leader(...)`.
    #[test]
    fn mtext_left_leader() {
        let mut f = Facade::new("R2018").unwrap();
        let h = f.add_multileader("Model", mtext_params("hello", vec![[0.0, 0.0, 0.0], [5.0, 5.0, 0.0]])).unwrap();
        let view = f.entity(&h).unwrap();
        assert_eq!(view.dxftype, "MULTILEADER");
        assert_eq!(view.attribs["content_type"], json!(2));
        assert_eq!(view.attribs["dogleg_length"], json!(8.0));
        assert_eq!(view.attribs["property_override_flags"], json!(2147483647));
        assert_eq!(view.attribs["has_dogleg"], json!(1));
        assert_eq!(view.attribs["text_attachment_direction"], json!(0));
        let c = ctx_of(&f, &h);
        assert!(close(c.base_point, [13.0, 5.0, 0.0]));
        assert!(close(c.mtext.as_ref().unwrap().insert, [15.0, 7.0, 0.0]));
        assert_eq!(c.mtext.as_ref().unwrap().default_content, "hello");
        assert_eq!(c.mtext.as_ref().unwrap().alignment, 1);
        assert_eq!((c.char_height, c.landing_gap_size, c.left_attachment), (4.0, 2.0, 1));
        let l = &c.leaders[0];
        assert!(close(l.last_leader_point, [5.0, 5.0, 0.0]));
        assert!(close(l.dogleg_vector, [1.0, 0.0, 0.0]));
        assert_eq!((l.dogleg_length, l.lines.len(), l.lines[0].vertices.len()), (8.0, 1, 1));
        assert!(close(l.lines[0].vertices[0], [0.0, 0.0, 0.0]));
    }

    #[test]
    fn mtext_right_and_two_segments() {
        let mut f = Facade::new("R2018").unwrap();
        let h = f.add_multileader("Model", mtext_params("hello", vec![[0.0, 0.0, 0.0], [-5.0, 5.0, 0.0]])).unwrap();
        let c = ctx_of(&f, &h);
        let m = c.mtext.as_ref().unwrap();
        assert_eq!(m.alignment, 3);
        assert!(close(m.insert, [-15.0, 7.0, 0.0]));
        assert!(close(c.leaders[0].last_leader_point, [-5.0, 5.0, 0.0]));
        assert_eq!(c.leaders[0].dogleg_vector[0], -1.0);

        let h = f.add_multileader("Model", mtext_params("hello", vec![[0.0, 0.0, 0.0], [2.0, 2.0, 0.0], [5.0, 5.0, 0.0]])).unwrap();
        let c = ctx_of(&f, &h);
        assert!(close(c.base_point, [13.0, 5.0, 0.0]));
        assert_eq!(c.leaders[0].lines[0].vertices.len(), 2);
        assert!(close(c.leaders[0].lines[0].vertices[1], [2.0, 2.0, 0.0]));
    }

    #[test]
    fn dogleg_and_scale_options() {
        let mut f = Facade::new("R2018").unwrap();
        let mut p = mtext_params("hello", vec![[0.0, 0.0, 0.0], [5.0, 5.0, 0.0]]);
        p.dogleg_length = Some(0.0);
        let h = f.add_multileader("Model", p).unwrap();
        let c = ctx_of(&f, &h);
        assert_eq!(f.entity(&h).unwrap().attribs["has_dogleg"], json!(0));
        assert!(close(c.base_point, [5.0, 5.0, 0.0]));
        assert!(close(c.mtext.as_ref().unwrap().insert, [5.0, 7.0, 0.0]));

        let mut p = mtext_params("hello", vec![[0.0, 0.0, 0.0], [5.0, 5.0, 0.0]]);
        p.scale = Some(2.0);
        let h = f.add_multileader("Model", p).unwrap();
        let c = ctx_of(&f, &h);
        let view = f.entity(&h).unwrap();
        assert_eq!((view.attribs["dogleg_length"].clone(), view.attribs["scale"].clone()), (json!(16.0), json!(2.0)));
        assert_eq!((c.char_height, c.landing_gap_size), (8.0, 4.0));
        assert!(close(c.base_point, [21.0, 5.0, 0.0]));
        assert!(close(c.mtext.as_ref().unwrap().insert, [25.0, 9.0, 0.0]));
    }

    #[test]
    fn monospace_right_aligned_text() {
        let mut f = Facade::new("R2018").unwrap();
        f.add_style("Mono", json!({"font": "*monospace"})).unwrap();
        let content = MLeaderContent::MText { text: "hello".into(), color: Some(1), char_height: 0.0, style: Some("Mono".into()) };
        let p = MLeaderParams { leader_points: vec![[0.0, 0.0, 0.0], [-5.0, 5.0, 0.0]], content, ..MLeaderParams::default() };
        let h = f.add_multileader("Model", p).unwrap();
        let c = ctx_of(&f, &h);
        assert!((c.base_point[0] + 37.2).abs() < 1e-9, "{:?}", c.base_point);
        assert!(close(c.mtext.as_ref().unwrap().insert, [-15.0, 7.0, 0.0]));
        assert_eq!(f.entity(&h).unwrap().attribs["text_color"], json!(-1023410175));
    }

    #[test]
    fn block_content() {
        let mut f = Facade::new("R2018").unwrap();
        let line = crate::entities::LineParams { common: CommonAttribs::default(), start: [0.0, 0.0, 0.0], end: [4.0, 0.0, 0.0] };
        f.doc.blocks.new_block(&mut f.doc.tables, &PyVal::Str("B".into()), &PyVal::List(vec![PyVal::Int(0), PyVal::Int(0), PyVal::Int(0)]), Vec::new()).unwrap();
        f.add_line("B", line).unwrap();
        let content = MLeaderContent::Block { name: "B".into(), color: None, scale: 1.0, alignment: 0 };
        let p = MLeaderParams { leader_points: vec![[0.0, 0.0, 0.0], [5.0, 5.0, 0.0]], content, ..MLeaderParams::default() };
        let h = f.add_multileader("Model", p).unwrap();
        let view = f.entity(&h).unwrap();
        assert_eq!(view.attribs["content_type"], json!(1));
        let c = ctx_of(&f, &h);
        assert!(c.mtext.is_none());
        let b = c.block.as_ref().unwrap();
        assert!(close(b.insert, [13.0, 5.0, 0.0]));
        assert!(close(c.base_point, [13.0, 5.0, 0.0]));
        assert_eq!(b.scale, [1.0, 1.0, 1.0]);
        assert_eq!(b.block_record_handle.as_deref(), view.attribs["block_record_handle"].as_str());
        assert!(close(c.leaders[0].last_leader_point, [5.0, 5.0, 0.0]));
    }

    #[test]
    fn no_content_leader() {
        let mut f = Facade::new("R2018").unwrap();
        let p = MLeaderParams { leader_points: vec![[0.0, 0.0, 0.0], [5.0, 5.0, 0.0]], ..MLeaderParams::default() };
        let h = f.add_multileader("Model", p).unwrap();
        assert_eq!(f.entity(&h).unwrap().attribs["content_type"], json!(0));
        let c = ctx_of(&f, &h);
        assert!(c.mtext.is_none() && c.block.is_none());
        assert_eq!(c.leaders.len(), 1);
        assert!(close(c.base_point, [13.0, 5.0, 0.0]));
        assert!(f.write_string().unwrap().contains("MULTILEADER"));
    }

    #[test]
    fn style_defaults_and_common_attribs() {
        let mut f = Facade::new("R2018").unwrap();
        let mut p = mtext_params("x", vec![[0.0, 0.0, 0.0], [5.0, 5.0, 0.0]]);
        p.common.layer = "L".into();
        p.common.color = Some(3);
        let h = f.add_multileader("Model", p).unwrap();
        let a = f.entity(&h).unwrap().attribs;
        assert_eq!((a["layer"].clone(), a["color"].clone()), (json!("L"), json!(3)));
        assert_eq!((a["leader_type"].clone(), a["arrow_head_size"].clone(), a["leader_lineweight"].clone()), (json!(1), json!(4.0), json!(-2)));
        assert_eq!(a["leader_line_color"], json!(-1056964608));
        let linetype = f.get_table_entry("linetypes", "BYLAYER").map(|_| ()).is_ok();
        let _ = linetype;
        assert!(a["leader_linetype_handle"].as_str().is_some());
    }

    #[test]
    fn write_read_and_make_mtext_round_trip() {
        let mut f = Facade::new("R2018").unwrap();
        let h = f.add_multileader("Model", mtext_params("hello", vec![[0.0, 0.0, 0.0], [5.0, 5.0, 0.0]])).unwrap();
        let before = ctx_of(&f, &h);
        let text = f.write_string().unwrap();
        let g = Facade::load(text.as_bytes()).unwrap();
        let after = ctx_of(&g, &h);
        assert_eq!(format!("{before:?}"), format!("{after:?}"));
        assert_eq!(g.entity(&h).unwrap().attribs["dogleg_length"], json!(8.0));

        let sid = f.mleader_style("Standard").unwrap();
        let style = f.builder_style(sid).unwrap();
        let mut b = Builder::new(style, true).unwrap();
        b.ctx = after;
        let styles = vec![(b.text_style_handle.clone(), "Standard".to_string())];
        let mtext = dxf_mleader::builder::make_mtext(&b, &styles).unwrap();
        assert_eq!(mtext["text"], json!("hello"));
        assert_eq!(mtext["insert"], json!([15.0, 7.0, 0.0]));
        assert_eq!(mtext["char_height"], json!(4.0));
    }

    #[test]
    fn errors_match_oracle() {
        let pts = vec![[0.0, 0.0, 0.0], [5.0, 5.0, 0.0]];
        let mut r12 = Facade::new("R12").unwrap();
        assert_eq!(r12.add_multileader("Model", mtext_params("x", pts.clone())).unwrap_err().kind, "DXFVersionError");

        let mut f = Facade::new("R2018").unwrap();
        let mut p = mtext_params("x", pts.clone());
        p.style = "Nope".into();
        assert_eq!(f.add_multileader("Model", p).unwrap_err().kind, "DXFValueError");

        let content = MLeaderContent::MText { text: "x".into(), color: None, char_height: 0.0, style: Some("nope".into()) };
        let p = MLeaderParams { leader_points: pts.clone(), content, ..MLeaderParams::default() };
        assert_eq!(f.add_multileader("Model", p).unwrap_err().kind, "DXFTableEntryError");

        let content = MLeaderContent::Block { name: "nob".into(), color: None, scale: 1.0, alignment: 0 };
        let p = MLeaderParams { leader_points: pts.clone(), content, ..MLeaderParams::default() };
        assert_eq!(f.add_multileader("Model", p).unwrap_err().kind, "ValueError");

        assert_eq!(f.add_multileader("Model", mtext_params("x", pts[..1].to_vec())).unwrap_err().kind, "ValueError");
        assert_eq!(f.add_multileader("Nowhere", mtext_params("x", pts.clone())).unwrap_err().kind, "KeyError");
        let mut p = mtext_params("x", pts);
        p.scale = Some(0.0);
        assert_eq!(f.add_multileader("Model", p).unwrap_err().kind, "ValueError");
        assert!(f.entities("Model").unwrap().is_empty());
    }
}
