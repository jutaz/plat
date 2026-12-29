//! MULTILEADER / MLEADER: the CONTEXT_DATA tree (`MLeaderContext`, `MTextData`,
//! `BlockData`, `LeaderData`, `LeaderLine`), the arrow head and block attribute
//! repeat groups of `src/ezdxf/entities/mleader.py`. Transform, resource
//! mapping and the content setters need a real `Drawing` and are not modelled.

use crate::entitydb::{ns_err, Res};
use crate::entities::{int_item, number_of, vec3_of};
use crate::pyval::PyErr;
use crate::tables::{code_of, line, value_text};
use dxf_codec::pynum::py_float_repr;
use dxf_codec::tag::TagValue;
use dxf_codec::text::CompiledItem;
use dxf_entity::ns::Namespace;
use serde_json::{json, Value};

const BY_BLOCK_RAW_VALUE: i64 = -1056964608;
const WINDOW_BG_RAW_VALUE: i64 = -939524096;
const EXT_MAX_STR_LEN: usize = 2049;
const CONTEXT_STR: &str = "CONTEXT_DATA{";
const LEADER_STR: &str = "LEADER{";
const LEADER_LINE_STR: &str = "LEADER_LINE{";
const START_CONTEXT_DATA: i32 = 300;
const END_CONTEXT_DATA: i32 = 301;
const START_LEADER: i32 = 302;
const END_LEADER: i32 = 303;
const START_LEADER_LINE: i32 = 304;
const END_LEADER_LINE: i32 = 305;
const DXF2007: &str = "AC1021";
const DXF2010: &str = "AC1024";
const DXF2013: &str = "AC1027";
const IDENTITY: [f64; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

type Vec3 = [f64; 3];

const NULLVEC: Vec3 = [0.0, 0.0, 0.0];
const X_AXIS: Vec3 = [1.0, 0.0, 0.0];
const Y_AXIS: Vec3 = [0.0, 1.0, 0.0];
const Z_AXIS: Vec3 = [0.0, 0.0, 1.0];

fn v3(v: Vec3) -> dxf_math::Vec3 { dxf_math::Vec3::from_xyz(v[0], v[1], v[2]) }
fn a3(v: dxf_math::Vec3) -> Vec3 { [v.x, v.y, v.z] }
fn a3a(v: [f64; 3]) -> Vec3 { [v[0], v[1], v[2]] }
fn isclose(a: f64, b: f64) -> bool { (a - b).abs() <= 1e-9 }

fn norm_dir_arr(v: [f64; 3]) -> Result<dxf_math::Vec3, PyErr> {
    let m = (v[0]*v[0] + v[1]*v[1] + v[2]*v[2]).sqrt();
    if !m.is_finite() || m <= 1e-12 { return Err(PyErr::DxfValueError); }
    Ok(dxf_math::Vec3::from_xyz(v[0]/m, v[1]/m, v[2]/m))
}
fn norm_dir(v: dxf_math::Vec3) -> Result<dxf_math::Vec3, PyErr> {
    let m = v.magnitude();
    if !m.is_finite() || m <= 1e-12 { return Err(PyErr::DxfValueError); }
    Ok(v / m)
}



#[derive(Debug, Clone)]
pub struct Attrib {
    pub handle: String,
    pub index: i64,
    pub width: f64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct MLeader {
    pub context: Context,
    pub arrow_heads: Vec<(i64, String)>,
    pub attribs: Vec<Attrib>,
}

#[derive(Debug, Clone)]
pub struct Context {
    pub leaders: Vec<LeaderData>,
    pub scale: f64,
    pub base_point: Vec3,
    pub char_height: f64,
    pub arrow_head_size: f64,
    pub landing_gap_size: f64,
    pub left_attachment: i64,
    pub right_attachment: i64,
    pub text_align_type: i64,
    pub attachment_type: i64,
    pub mtext: Option<MTextData>,
    pub block: Option<BlockData>,
    pub plane_origin: Vec3,
    pub plane_x_axis: Vec3,
    pub plane_y_axis: Vec3,
    pub plane_normal_reversed: i64,
    pub top_attachment: i64,
    pub bottom_attachment: i64,
}

impl Default for Context {
    fn default() -> Self {
        Context {
            leaders: Vec::new(),
            scale: 1.0,
            base_point: NULLVEC,
            char_height: 4.0,
            arrow_head_size: 4.0,
            landing_gap_size: 2.0,
            left_attachment: 1,
            right_attachment: 1,
            text_align_type: 0,
            attachment_type: 0,
            mtext: None,
            block: None,
            plane_origin: NULLVEC,
            plane_x_axis: X_AXIS,
            plane_y_axis: Y_AXIS,
            plane_normal_reversed: 0,
            top_attachment: 9,
            bottom_attachment: 9,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MTextData {
    pub default_content: String,
    pub extrusion: Vec3,
    pub style_handle: String,
    pub insert: Vec3,
    pub text_direction: Vec3,
    pub rotation: f64,
    pub width: f64,
    pub defined_height: f64,
    pub line_spacing_factor: f64,
    pub line_spacing_style: i64,
    pub color: i64,
    pub alignment: i64,
    pub flow_direction: i64,
    pub bg_color: i64,
    pub bg_scale_factor: f64,
    pub bg_transparency: i64,
    pub use_window_bg_color: i64,
    pub has_bg_fill: i64,
    pub column_type: i64,
    pub use_auto_height: i64,
    pub column_width: f64,
    pub column_gutter_width: f64,
    pub column_flow_reversed: i64,
    pub column_sizes: Vec<f64>,
    pub use_word_break: i64,
}

impl Default for MTextData {
    fn default() -> Self {
        MTextData {
            default_content: String::new(),
            extrusion: Z_AXIS,
            style_handle: "0".to_string(),
            insert: NULLVEC,
            text_direction: X_AXIS,
            rotation: 0.0,
            width: 0.0,
            defined_height: 0.0,
            line_spacing_factor: 1.0,
            line_spacing_style: 1,
            color: BY_BLOCK_RAW_VALUE,
            alignment: 1,
            flow_direction: 1,
            bg_color: WINDOW_BG_RAW_VALUE,
            bg_scale_factor: 1.5,
            bg_transparency: 0,
            use_window_bg_color: 0,
            has_bg_fill: 0,
            column_type: 0,
            use_auto_height: 0,
            column_width: 0.0,
            column_gutter_width: 0.0,
            column_flow_reversed: 0,
            column_sizes: Vec::new(),
            use_word_break: 1,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BlockData {
    pub block_record_handle: Option<String>,
    pub extrusion: Vec3,
    pub insert: Vec3,
    pub scale: Vec3,
    /// `None` is the integer default `0`, which exports without a decimal point.
    pub rotation: Option<f64>,
    pub color: i64,
    pub matrix: Vec<f64>,
}

impl Default for BlockData {
    fn default() -> Self {
        BlockData {
            block_record_handle: None,
            extrusion: Z_AXIS,
            insert: NULLVEC,
            scale: [1.0, 1.0, 1.0],
            rotation: None,
            color: BY_BLOCK_RAW_VALUE,
            matrix: Vec::new(),
        }
    }
}

impl MLeader {
    pub fn transform(&mut self, m: &dxf_math::Matrix44, ns: &mut dxf_entity::ns::Namespace) -> Result<(), PyErr> {
        let wcs = dxf_math::ocs::WcsTransform::new(m).map_err(|_| PyErr::DxfValueError)?;
        if !wcs.has_uniform_xy_scaling {
            return Err(PyErr::Named("NonUniformScalingError"));
        }
        let px = self.context.plane_x_axis;
        let py = self.context.plane_y_axis;
        if px[2].abs() > 1e-12 || py[2].abs() > 1e-12 {
            if !wcs.has_uniform_xyz_scaling {
                return Err(PyErr::Named("NonUniformScalingError"));
            }
        }
        self.context.transform(&wcs)?;
        // copy redundant attributes from sub-structures
        if let Some(n) = serde_json::Number::from_f64(self.context.arrow_head_size) {
            ns.set("arrow_head_size", Value::Number(n)).map_err(ns_err)?;
        }
        if let Some(n) = serde_json::Number::from_f64(self.context.scale) {
            ns.set("scale", Value::Number(n)).map_err(ns_err)?;
        }
        if let Some(v) = ns.attr("dogleg_length").ok().and_then(|v| v.as_f64()) {
            if let Some(n) = serde_json::Number::from_f64(v * wcs.uniform_scale) {
                ns.set("dogleg_length", Value::Number(n)).map_err(ns_err)?;
            }
        }
        if let Some(block) = &self.context.block {
            if let Some(rot) = block.rotation {
                if let Some(n) = serde_json::Number::from_f64(rot) {
                    ns.set("block_rotation", Value::Number(n)).map_err(ns_err)?;
                }
            }
            ns.set("block_scale_vector", Value::Array(vec![
                json!(block.scale[0]), json!(block.scale[1]), json!(block.scale[2])
            ])).map_err(ns_err)?;
        }
        ns.discard("proxy_graphic");
        Ok(())
    }
}

impl Context {
    pub fn transform(&mut self, wcs: &dxf_math::ocs::WcsTransform) -> Result<(), PyErr> {
        let m = &wcs.m;
        let scale = wcs.uniform_scale;
        self.scale *= scale;
        self.base_point = a3a(m.transform(self.base_point[0], self.base_point[1], self.base_point[2]));
        self.char_height *= scale;
        self.arrow_head_size *= scale;
        self.landing_gap_size *= scale;
        self.plane_origin = a3a(m.transform(self.plane_origin[0], self.plane_origin[1], self.plane_origin[2]));
        let px = m.transform_direction(self.plane_x_axis[0], self.plane_x_axis[1], self.plane_x_axis[2]);
        let py = m.transform_direction(self.plane_y_axis[0], self.plane_y_axis[1], self.plane_y_axis[2]);
        self.plane_x_axis = a3(norm_dir_arr(px)?);
        self.plane_y_axis = a3(norm_dir_arr(py)?);
        self.plane_normal_reversed = 0;
        let z = norm_dir_arr(m.transform_direction(0.0, 0.0, 1.0))?;
        let plane_z = norm_dir(
            dxf_math::Vec3::from_xyz(self.plane_x_axis[0], self.plane_x_axis[1], self.plane_x_axis[2])
                .cross(dxf_math::Vec3::from_xyz(self.plane_y_axis[0], self.plane_y_axis[1], self.plane_y_axis[2])),
        )?;
        if (z.x + plane_z.x).abs() <= 1e-9 && (z.y + plane_z.y).abs() <= 1e-9 && (z.z + plane_z.z).abs() <= 1e-9 {
            self.plane_normal_reversed = 1;
        }
        for leader in &mut self.leaders {
            leader.transform(wcs)?;
        }
        if let Some(mtext) = &mut self.mtext {
            mtext.transform(wcs)?;
        }
        if let Some(block) = &mut self.block {
            block.transform(wcs)?;
        }
        Ok(())
    }
}

impl MTextData {
    pub fn transform(&mut self, wcs: &dxf_math::ocs::WcsTransform) -> Result<(), PyErr> {
        let m = &wcs.m;
        let ext = v3(self.extrusion);
        let ocs = dxf_math::ocs::OcsTransform::from_extrusion(ext, m).map_err(|_| PyErr::DxfValueError)?;
        self.extrusion = a3(ocs.new_extrusion());
        self.insert = a3a(m.transform(self.insert[0], self.insert[1], self.insert[2]));
        let td = m.transform_direction(self.text_direction[0], self.text_direction[1], self.text_direction[2]);
        self.text_direction = a3(norm_dir_arr(td)?);
        self.rotation = ocs.transform_angle(self.rotation);
        let scale = wcs.uniform_scale;
        if isclose(scale, 1.0) || scale.abs() <= 1e-12 {
            return Ok(());
        }
        self.width *= scale;
        self.defined_height *= scale;
        self.column_width *= scale;
        self.column_gutter_width *= scale;
        self.column_sizes = self.column_sizes.iter().map(|s| s * scale).collect();
        self.default_content = dxf_tools::texthelp::scale_mtext_inline_commands(&self.default_content, scale);
        Ok(())
    }
}

impl BlockData {
    pub fn transform(&mut self, wcs: &dxf_math::ocs::WcsTransform) -> Result<(), PyErr> {
        let m = &wcs.m;
        let ext = v3(self.extrusion);
        let ocs = dxf_math::ocs::OcsTransform::from_extrusion(ext, m).map_err(|_| PyErr::DxfValueError)?;
        self.extrusion = a3(ocs.new_extrusion());
        self.insert = a3a(m.transform(self.insert[0], self.insert[1], self.insert[2]));
        let sx = self.scale[0] * wcs.uniform_scale;
        let sy = self.scale[1] * wcs.uniform_scale;
        let sz = ocs.transform_thickness(self.scale[2]);
        self.scale = [sx, sy, sz];
        let rot = match self.rotation { Some(r) => r, None => 0.0 }; self.rotation = Some(ocs.transform_angle(rot));
        let base = if self.matrix.len() == 16 {
            dxf_math::Matrix44::from_slice(&self.matrix).map_err(|_| PyErr::DxfValueError)?
        } else {
            dxf_math::Matrix44::identity()
        };
        let p = base * (*m);
        let c0 = p.transform_direction(1.0, 0.0, 0.0);
        let c1 = p.transform_direction(0.0, 1.0, 0.0);
        let c2 = p.transform_direction(0.0, 0.0, 1.0);
        let c3 = p.transform(0.0, 0.0, 0.0);
        self.matrix = vec![
            c0[0], c0[1], c0[2], 0.0,
            c1[0], c1[1], c1[2], 0.0,
            c2[0], c2[1], c2[2], 0.0,
            c3[0], c3[1], c3[2], 1.0,
        ];
        Ok(())
    }
}

impl LeaderData {
    pub fn transform(&mut self, wcs: &dxf_math::ocs::WcsTransform) -> Result<(), PyErr> {
        let m = &wcs.m;
        self.last_leader_point = a3a(m.transform(self.last_leader_point[0], self.last_leader_point[1], self.last_leader_point[2]));
        let dogleg_vec = v3(self.dogleg_vector);
        let dogleg_len = self.dogleg_length;
        let base = if dogleg_vec.magnitude() > 1e-12 {
            let n = dogleg_vec.normalize(1.0);
            [n.x * dogleg_len, n.y * dogleg_len, n.z * dogleg_len]
        } else {
            [dogleg_len, 0.0, 0.0]
        };
        let dog = m.transform_direction(base[0], base[1], base[2]);
        let mag = (dog[0]*dog[0] + dog[1]*dog[1] + dog[2]*dog[2]).sqrt();
        if mag > 1e-12 {
            self.dogleg_vector = [dog[0]/mag, dog[1]/mag, dog[2]/mag];
        } else {
            self.dogleg_vector = [1.0, 0.0, 0.0];
        }
        self.dogleg_length = mag;
        self.breaks = self.breaks.iter().map(|p| a3a(m.transform(p[0], p[1], p[2]))).collect();
        for line in &mut self.lines {
            line.transform(wcs)?;
        }
        Ok(())
    }
}

impl LeaderLine {
    pub fn transform(&mut self, wcs: &dxf_math::ocs::WcsTransform) -> Result<(), PyErr> {
        let m = &wcs.m;
        self.vertices = self.vertices.iter().map(|p| a3a(m.transform(p[0], p[1], p[2]))).collect();
        if !self.breaks.is_empty() {
            let mut out = Vec::with_capacity(self.breaks.len());
            for b in &self.breaks {
                match b {
                    Break::Vertex(p) => out.push(Break::Vertex(a3a(m.transform(p[0], p[1], p[2])))),
                    Break::Index(i) => out.push(Break::Index(*i)),
                }
            }
            self.breaks = out;
        }
        Ok(())
    }
}


#[derive(Debug, Clone)]
pub struct LeaderData {
    pub lines: Vec<LeaderLine>,
    pub has_last_leader_line: i64,
    pub has_dogleg_vector: i64,
    pub last_leader_point: Vec3,
    pub dogleg_vector: Vec3,
    pub dogleg_length: f64,
    pub index: i64,
    pub attachment_direction: i64,
    pub breaks: Vec<Vec3>,
}

impl Default for LeaderData {
    fn default() -> Self {
        LeaderData {
            lines: Vec::new(),
            has_last_leader_line: 0,
            has_dogleg_vector: 0,
            last_leader_point: NULLVEC,
            dogleg_vector: X_AXIS,
            dogleg_length: 1.0,
            index: 0,
            attachment_direction: 0,
            breaks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Break {
    Index(i64),
    Vertex(Vec3),
}

#[derive(Debug, Clone)]
pub struct LeaderLine {
    pub vertices: Vec<Vec3>,
    pub breaks: Vec<Break>,
    pub index: i64,
    pub color: i64,
}

#[derive(Debug, Clone)]
pub enum Node {
    Item(CompiledItem),
    List(Vec<Node>),
}

fn is_text(item: &CompiledItem, text: &str) -> bool {
    matches!(item, CompiledItem::Tag(t) if matches!(&t.value, TagValue::Str(s) if s == text))
}

fn str_of(item: &CompiledItem) -> Res<String> {
    match item {
        CompiledItem::Tag(t) => match &t.value {
            TagValue::Str(s) => Ok(s.clone()),
            _ => Err(PyErr::Unsupported),
        },
        _ => Err(PyErr::Unsupported),
    }
}

/// `compile_context_tags`; `None` is the `StopIteration` of an unterminated structure.
pub fn build(items: &[CompiledItem], pos: &mut usize, stop: i32) -> Option<Vec<Node>> {
    let mut collector = vec![Node::Item(items[*pos].clone())];
    *pos += 1;
    loop {
        let item = items.get(*pos)?;
        let code = code_of(item);
        if code == stop {
            *pos += 1;
            return Some(collector);
        }
        if code == START_LEADER {
            collector.push(Node::List(build(items, pos, END_LEADER)?));
        } else if code == START_LEADER_LINE && is_text(item, LEADER_LINE_STR) {
            collector.push(Node::List(build(items, pos, END_LEADER_LINE)?));
        } else {
            collector.push(Node::Item(item.clone()));
            *pos += 1;
        }
    }
}

fn first_item(nodes: &[Node], code: i32, text: &str) -> Res<()> {
    match nodes.first() {
        Some(Node::Item(item)) if code_of(item) == code && is_text(item, text) => Ok(()),
        _ => Err(PyErr::AssertionError),
    }
}

impl MTextData {
    /// `MTextData.parse`: false ends the MTEXT section.
    pub fn parse(&mut self, code: i32, item: &CompiledItem) -> Res<bool> {
        match code {
            144 => self.column_sizes.push(number_of(item)?),
            304 => self.default_content = str_of(item)?,
            11 => self.extrusion = vec3_of(item)?,
            340 => self.style_handle = str_of(item)?,
            12 => self.insert = vec3_of(item)?,
            13 => self.text_direction = vec3_of(item)?,
            42 => self.rotation = number_of(item)?,
            43 => self.width = number_of(item)?,
            44 => self.defined_height = number_of(item)?,
            45 => self.line_spacing_factor = number_of(item)?,
            170 => self.line_spacing_style = int_item(item)?,
            90 => self.color = int_item(item)?,
            171 => self.alignment = int_item(item)?,
            172 => self.flow_direction = int_item(item)?,
            91 => self.bg_color = int_item(item)?,
            141 => self.bg_scale_factor = number_of(item)?,
            92 => self.bg_transparency = int_item(item)?,
            291 => self.use_window_bg_color = int_item(item)?,
            292 => self.has_bg_fill = int_item(item)?,
            173 => self.column_type = int_item(item)?,
            293 => self.use_auto_height = int_item(item)?,
            142 => self.column_width = number_of(item)?,
            143 => self.column_gutter_width = number_of(item)?,
            294 => self.column_flow_reversed = int_item(item)?,
            295 => self.use_word_break = int_item(item)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub fn write(&self, out: &mut String) {
        line(out, 304, &safe_string(&self.default_content));
        write_vertex(out, 11, &self.extrusion);
        line(out, 340, &safe_handle(Some(&self.style_handle)));
        write_vertex(out, 12, &self.insert);
        write_vertex(out, 13, &self.text_direction);
        line(out, 42, &py_float_repr(self.rotation));
        line(out, 43, &py_float_repr(self.width));
        line(out, 44, &py_float_repr(self.defined_height));
        line(out, 45, &py_float_repr(self.line_spacing_factor));
        line(out, 170, &self.line_spacing_style.to_string());
        line(out, 90, &self.color.to_string());
        line(out, 171, &self.alignment.to_string());
        line(out, 172, &self.flow_direction.to_string());
        line(out, 91, &self.bg_color.to_string());
        line(out, 141, &py_float_repr(self.bg_scale_factor));
        line(out, 92, &self.bg_transparency.to_string());
        line(out, 291, &self.use_window_bg_color.to_string());
        line(out, 292, &self.has_bg_fill.to_string());
        line(out, 173, &self.column_type.to_string());
        line(out, 293, &self.use_auto_height.to_string());
        line(out, 142, &py_float_repr(self.column_width));
        line(out, 143, &py_float_repr(self.column_gutter_width));
        line(out, 294, &self.column_flow_reversed.to_string());
        for size in &self.column_sizes {
            line(out, 144, &py_float_repr(*size));
        }
        line(out, 295, &self.use_word_break.to_string());
    }
}

impl BlockData {
    /// `BlockData.parse`: false ends the BLOCK section.
    pub fn parse(&mut self, code: i32, item: &CompiledItem) -> Res<bool> {
        match code {
            341 => self.block_record_handle = Some(str_of(item)?),
            14 => self.extrusion = vec3_of(item)?,
            15 => self.insert = vec3_of(item)?,
            16 => self.scale = vec3_of(item)?,
            46 => self.rotation = Some(number_of(item)?),
            93 => self.color = int_item(item)?,
            47 => self.matrix.push(number_of(item)?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub fn write(&self, out: &mut String) {
        match self.block_record_handle.as_deref() {
            Some(handle) if !handle.is_empty() => line(out, 341, handle),
            _ => line(out, 341, "0"),
        }
        write_vertex(out, 14, &self.extrusion);
        write_vertex(out, 15, &self.insert);
        write_vertex(out, 16, &self.scale);
        match self.rotation {
            Some(rotation) => line(out, 46, &py_float_repr(rotation)),
            None => line(out, 46, "0"),
        }
        line(out, 93, &self.color.to_string());
        let matrix: &[f64] = if self.matrix.len() == 16 { &self.matrix } else { &IDENTITY };
        for value in matrix {
            line(out, 47, &py_float_repr(*value));
        }
    }
}

impl LeaderData {
    pub fn load(nodes: &[Node]) -> Res<LeaderData> {
        first_item(nodes, START_LEADER, LEADER_STR)?;
        let mut leader = LeaderData::default();
        for node in nodes {
            let item = match node {
                Node::List(tags) => {
                    leader.lines.push(LeaderLine::load(tags)?);
                    continue;
                }
                Node::Item(item) => item,
            };
            match code_of(item) {
                290 => leader.has_last_leader_line = int_item(item)?,
                291 => leader.has_dogleg_vector = int_item(item)?,
                10 => leader.last_leader_point = vec3_of(item)?,
                11 => leader.dogleg_vector = vec3_of(item)?,
                40 => leader.dogleg_length = number_of(item)?,
                90 => leader.index = int_item(item)?,
                271 => leader.attachment_direction = int_item(item)?,
                12 | 13 => leader.breaks.push(vec3_of(item)?),
                _ => {}
            }
        }
        Ok(leader)
    }

    pub fn write(&self, version: &str, out: &mut String) {
        line(out, START_LEADER, LEADER_STR);
        line(out, 290, &self.has_last_leader_line.to_string());
        line(out, 291, &self.has_dogleg_vector.to_string());
        write_vertex(out, 10, &self.last_leader_point);
        write_vertex(out, 11, &self.dogleg_vector);
        let mut alternate = 0;
        for vertex in &self.breaks {
            write_vertex(out, 12 + alternate, vertex);
            alternate = 1 - alternate;
        }
        line(out, 90, &self.index.to_string());
        line(out, 40, &py_float_repr(self.dogleg_length));
        for leader_line in &self.lines {
            leader_line.write(out);
        }
        if version >= DXF2010 {
            line(out, 271, &self.attachment_direction.to_string());
        }
        line(out, END_LEADER, "}");
    }
}

impl LeaderLine {
    pub fn load(nodes: &[Node]) -> Res<LeaderLine> {
        first_item(nodes, START_LEADER_LINE, LEADER_LINE_STR)?;
        let mut leader_line = LeaderLine { vertices: Vec::new(), breaks: Vec::new(), index: 0, color: BY_BLOCK_RAW_VALUE };
        for node in nodes {
            let item = match node {
                // A nested list unpacks as `code, value`: only a pair survives.
                Node::List(tags) if tags.len() == 2 => continue,
                Node::List(_) => return Err(PyErr::ValueError),
                Node::Item(item) => item,
            };
            match code_of(item) {
                10 => leader_line.vertices.push(vec3_of(item)?),
                90 => leader_line.breaks.push(Break::Index(int_item(item)?)),
                11 | 12 => leader_line.breaks.push(Break::Vertex(vec3_of(item)?)),
                91 => leader_line.index = int_item(item)?,
                92 => leader_line.color = int_item(item)?,
                _ => {}
            }
        }
        Ok(leader_line)
    }

    pub fn write(&self, out: &mut String) {
        line(out, START_LEADER_LINE, LEADER_LINE_STR);
        for vertex in &self.vertices {
            write_vertex(out, 10, vertex);
        }
        let mut alternate = 0;
        for value in &self.breaks {
            match value {
                Break::Index(index) => line(out, 90, &index.to_string()),
                Break::Vertex(vertex) => {
                    write_vertex(out, 11 + alternate, vertex);
                    alternate = 1 - alternate;
                }
            }
        }
        line(out, 91, &self.index.to_string());
        line(out, 92, &self.color.to_string());
        line(out, END_LEADER_LINE, "}");
    }
}

impl Context {
    /// `MLeaderContext.load`.
    pub fn load(nodes: &[Node]) -> Res<Context> {
        first_item(nodes, START_CONTEXT_DATA, CONTEXT_STR)?;
        #[derive(PartialEq)]
        enum Content {
            None,
            MText,
            Block,
        }
        let mut ctx = Context::default();
        let mut content = Content::None;
        for node in nodes {
            let item = match node {
                Node::List(tags) => {
                    ctx.leaders.push(LeaderData::load(tags)?);
                    continue;
                }
                Node::Item(item) => item,
            };
            let code = code_of(item);
            let parsed = match content {
                Content::MText => ctx.mtext.as_mut().map_or(Ok(false), |m| m.parse(code, item))?,
                Content::Block => ctx.block.as_mut().map_or(Ok(false), |b| b.parse(code, item))?,
                Content::None => false,
            };
            if parsed {
                continue;
            }
            content = Content::None;
            let is_one = matches!(item, CompiledItem::Tag(t) if matches!(t.value, TagValue::Int(1)));
            if code == 290 && is_one {
                ctx.mtext = Some(MTextData::default());
                content = Content::MText;
                continue;
            }
            if code == 296 && is_one {
                ctx.block = Some(BlockData::default());
                content = Content::Block;
                continue;
            }
            match code {
                40 => ctx.scale = number_of(item)?,
                10 => ctx.base_point = vec3_of(item)?,
                41 => ctx.char_height = number_of(item)?,
                140 => ctx.arrow_head_size = number_of(item)?,
                145 => ctx.landing_gap_size = number_of(item)?,
                174 => ctx.left_attachment = int_item(item)?,
                175 => ctx.right_attachment = int_item(item)?,
                176 => ctx.text_align_type = int_item(item)?,
                177 => ctx.attachment_type = int_item(item)?,
                110 => ctx.plane_origin = vec3_of(item)?,
                111 => ctx.plane_x_axis = vec3_of(item)?,
                112 => ctx.plane_y_axis = vec3_of(item)?,
                297 => ctx.plane_normal_reversed = int_item(item)?,
                272 => ctx.top_attachment = int_item(item)?,
                273 => ctx.bottom_attachment = int_item(item)?,
                _ => {}
            }
        }
        Ok(ctx)
    }

    pub fn write(&self, version: &str, out: &mut String) {
        line(out, START_CONTEXT_DATA, CONTEXT_STR);
        line(out, 40, &py_float_repr(self.scale));
        write_vertex(out, 10, &self.base_point);
        line(out, 41, &py_float_repr(self.char_height));
        line(out, 140, &py_float_repr(self.arrow_head_size));
        line(out, 145, &py_float_repr(self.landing_gap_size));
        line(out, 174, &self.left_attachment.to_string());
        line(out, 175, &self.right_attachment.to_string());
        line(out, 176, &self.text_align_type.to_string());
        line(out, 177, &self.attachment_type.to_string());
        match &self.mtext {
            Some(mtext) => {
                line(out, 290, "1");
                mtext.write(out);
            }
            None => line(out, 290, "0"),
        }
        match &self.block {
            Some(block) => {
                line(out, 296, "1");
                block.write(out);
            }
            None => line(out, 296, "0"),
        }
        write_vertex(out, 110, &self.plane_origin);
        write_vertex(out, 111, &self.plane_x_axis);
        write_vertex(out, 112, &self.plane_y_axis);
        line(out, 297, &self.plane_normal_reversed.to_string());
        for leader in &self.leaders {
            leader.write(version, out);
        }
        if version >= DXF2010 {
            line(out, 272, &self.top_attachment.to_string());
            line(out, 273, &self.bottom_attachment.to_string());
        }
        line(out, END_CONTEXT_DATA, "}");
    }
}

fn write_vertex(out: &mut String, code: i32, v: &Vec3) {
    for (i, value) in v.iter().enumerate() {
        line(out, code + 10 * i as i32, &py_float_repr(*value));
    }
}

/// `safe_string(s, EXT_MAX_STR_LEN)`.
fn safe_string(text: &str) -> String {
    text.replace('\r', "").replace('\n', "\\P").chars().take(EXT_MAX_STR_LEN).collect()
}

/// `safe_handle(handle)` without a document.
fn safe_handle(handle: Option<&str>) -> String {
    match handle {
        Some(h) if crate::entitydb::parse_hex_py(h).is_some() => h.to_uppercase(),
        _ => "0".to_string(),
    }
}

/// `MultiLeader.extract_context_data`: the range from the last 300 to the last 301.
pub fn extract_context(tags: &mut Vec<CompiledItem>) -> Vec<CompiledItem> {
    let (mut start, mut end) = (None, None);
    for (index, item) in tags.iter().enumerate() {
        match code_of(item) {
            START_CONTEXT_DATA => start = Some(index),
            END_CONTEXT_DATA => end = Some(index + 1),
            _ => {}
        }
    }
    match (start, end) {
        (Some(s), Some(e)) if s != 0 && e > s => tags.drain(s..e).collect(),
        _ => Vec::new(),
    }
}

fn consecutive(tags: &[CompiledItem], codes: &[i32], start: usize) -> usize {
    tags[start..].iter().take_while(|i| codes.contains(&code_of(i))).count()
}

/// `MultiLeader.extract_arrow_heads`.
fn extract_arrow_heads(tags: &mut Vec<CompiledItem>) -> Res<Vec<(i64, String)>> {
    let mut heads = Vec::new();
    let Some(start) = tags.iter().position(|i| code_of(i) == 94) else { return Ok(heads) };
    let len = consecutive(tags, &[94, 345], start);
    let (mut index, mut handle): (Option<i64>, Option<String>) = (None, None);
    for item in &tags[start..start + len] {
        match code_of(item) {
            94 => index = Some(int_item(item)?),
            _ => {
                handle = Some(str_of(item)?);
                heads.push((index.take().unwrap_or(0), handle.take().unwrap_or_else(|| "0".to_string())));
            }
        }
    }
    tags.drain(start..start + len);
    Ok(heads)
}

#[derive(Default)]
struct AttribCollector {
    handle: Option<String>,
    index: Option<i64>,
    width: Option<f64>,
    text: Option<String>,
}

impl AttribCollector {
    fn is_empty(&self) -> bool {
        self.handle.is_none() && self.index.is_none() && self.width.is_none() && self.text.is_none()
    }

    fn take(&mut self) -> Attrib {
        let c = std::mem::take(self);
        Attrib {
            handle: c.handle.unwrap_or_else(|| "0".to_string()),
            index: c.index.unwrap_or(0),
            width: c.width.unwrap_or(1.0),
            text: c.text.unwrap_or_default(),
        }
    }
}

/// `MultiLeader.extract_block_attribs`.
fn extract_block_attribs(tags: &mut Vec<CompiledItem>) -> Res<Vec<Attrib>> {
    let mut attribs = Vec::new();
    let Some(start) = tags.iter().position(|i| code_of(i) == 330) else { return Ok(attribs) };
    let len = consecutive(tags, &[330, 177, 44, 302], start);
    let mut collector = AttribCollector::default();
    for item in &tags[start..start + len] {
        let code = code_of(item);
        if code == 330 && !collector.is_empty() {
            attribs.push(collector.take());
        }
        match code {
            330 => collector.handle = Some(str_of(item)?),
            177 => collector.index = Some(int_item(item)?),
            44 => collector.width = Some(number_of(item)?),
            _ => collector.text = Some(str_of(item)?),
        }
    }
    if !collector.is_empty() {
        attribs.push(collector.take());
    }
    tags.drain(start..start + len);
    Ok(attribs)
}

impl MLeader {
    /// `MultiLeader.load_dxf_attribs` up to `fast_load_dxfattribs`: takes the
    /// AcDbMLeader subclass and returns the remaining attribute tags.
    pub fn load(subclass: &[CompiledItem]) -> Res<(MLeader, Vec<CompiledItem>)> {
        let mut tags = subclass.to_vec();
        let data = extract_context(&mut tags);
        let mut context = Context::default();
        if !data.is_empty() {
            let mut pos = 0;
            if let Some(nodes) = build(&data, &mut pos, END_CONTEXT_DATA) {
                context = Context::load(&nodes)?;
            }
        }
        let arrow_heads = extract_arrow_heads(&mut tags)?;
        let attribs = extract_block_attribs(&mut tags)?;
        Ok((MLeader { context, arrow_heads, attribs }, tags))
    }

    /// `MultiLeader.export_entity` after the `AcDbEntity` part.
    pub fn write(&self, ns: &Namespace, version: &str, out: &mut String) -> Res<()> {
        let attr = |out: &mut String, code: i32, name: &str| -> Res<()> {
            let value = ns.attr(name).map_err(ns_err)?;
            line(out, code, &value_text(&value)?);
            Ok(())
        };
        let handle_if_exist = |out: &mut String, code: i32, name: &str| -> Res<()> {
            let value = ns.get(name, Value::Null).map_err(ns_err)?;
            if !value.is_null() {
                line(out, code, &value_text(&value)?);
            }
            Ok(())
        };
        line(out, 100, "AcDbMLeader");
        attr(out, 270, "version")?;
        self.context.write(version, out);

        attr(out, 340, "style_handle")?;
        attr(out, 90, "property_override_flags")?;
        attr(out, 170, "leader_type")?;
        attr(out, 91, "leader_line_color")?;
        attr(out, 341, "leader_linetype_handle")?;
        attr(out, 171, "leader_lineweight")?;
        attr(out, 290, "has_landing")?;
        attr(out, 291, "has_dogleg")?;
        attr(out, 41, "dogleg_length")?;
        handle_if_exist(out, 342, "arrow_head_handle")?;
        attr(out, 42, "arrow_head_size")?;
        attr(out, 172, "content_type")?;
        attr(out, 343, "text_style_handle")?;
        attr(out, 173, "text_left_attachment_type")?;
        attr(out, 95, "text_right_attachment_type")?;
        attr(out, 174, "text_angle_type")?;
        attr(out, 175, "text_alignment_type")?;
        attr(out, 92, "text_color")?;
        attr(out, 292, "has_text_frame")?;
        handle_if_exist(out, 344, "block_record_handle")?;
        attr(out, 93, "block_color")?;
        match ns.attr("block_scale_vector").map_err(ns_err)? {
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    line(out, 10 + 10 * i as i32, &py_float_repr(item.as_f64().ok_or(PyErr::Unsupported)?));
                }
            }
            _ => return Err(PyErr::Unsupported),
        }
        attr(out, 43, "block_rotation")?;
        attr(out, 176, "block_connection_type")?;
        attr(out, 293, "is_annotative")?;
        if version >= DXF2007 {
            for (index, handle) in &self.arrow_heads {
                line(out, 94, &index.to_string());
                line(out, 345, handle);
            }
            for a in &self.attribs {
                line(out, 330, &a.handle);
                line(out, 177, &a.index.to_string());
                line(out, 44, &py_float_repr(a.width));
                line(out, 302, &safe_string(&a.text));
            }
            attr(out, 294, "is_text_direction_negative")?;
            attr(out, 178, "text_IPE_align")?;
            attr(out, 179, "text_attachment_point")?;
            attr(out, 45, "scale")?;
        }
        if version >= DXF2010 {
            attr(out, 271, "text_attachment_direction")?;
            attr(out, 272, "text_bottom_attachment_type")?;
            attr(out, 273, "text_top_attachment_type")?;
        }
        if version >= DXF2013 {
            attr(out, 295, "leader_extend_to_text")?;
        }
        Ok(())
    }
}
