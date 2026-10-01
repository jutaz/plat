//! Port of `ezdxf.addons.drawing.frontend.Frontend` (2D) for the entity subset
//! the Rust crates can decompose: POINT, LINE/XLINE/RAY, CIRCLE/ARC/ELLIPSE/SPLINE,
//! LWPOLYLINE/POLYLINE (plain, banded, polymesh, polyface), SOLID/TRACE/3DFACE,
//! solid HATCH with polyline boundary paths and INSERT (incl. XCLIP clipping).
//!
//! The pipeline is ClippingStage -> LinetypeStage -> BackendStage. The property
//! resolver is internal (resolved layer table, linetype patterns and layout
//! colors come with the scene) until `context.rs` (RenderContext) offers one.
//! Entities are canonical specs `{"type","attribs",...}`, vectors `[x, y, z]`.
//! Errors are Python exception names.

use crate::backend::{BackendInterface, BackendProps};
use dxf_entity::{explode, extents};
use dxf_math::{Ocs, Vec3};
use dxf_path::shapes::from_vertices as path_from_vertices;
use dxf_path::{path_from_json, Path};
use dxf_shapes::clipping_portal::{bbox_of, pts, ClippingPortal, ClippingShape};
use dxf_shapes::npshapes::{Path2d, Points2d, P2};
use dxf_tools::colors::{aci2rgb, rgb_to_hex};
use dxf_tools::render_small::linetypes::LineTypeRenderer;
use dxf_tools::render_small::point::{self, PointPrimitive};
use dxf_tools::render_small::trace::{PolyPoint, TraceBuilder};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

pub type R<T> = Result<T, String>;

pub const MAX_FLATTENING_DISTANCE: f64 = 0.01;
const INFINITE_LINE_LENGTH: f64 = 20.0;
const MIN_DASH_LENGTH: f64 = 0.1;
const CIRCLE_APPROXIMATION_COUNT: i64 = 128;
const LINETYPE_PATH_SEGMENTS: i64 = 16;
const DEFAULT_LINEWEIGHT: f64 = 0.25;
const MIN_LINEWEIGHT: f64 = 0.01;
const BYLAYER: i64 = 256;
const BYBLOCK: i64 = 0;
const TRANSPARENCY_BYBLOCK: i64 = 0x0100_0000;

struct Layer {
    color: String,
    pen: i64,
    lineweight: f64,
    visible: bool,
    lt_name: String,
    lt_pattern: Vec<f64>,
    aci7: bool,
}

fn fallback_layer() -> &'static Layer {
    static DEFAULT: OnceLock<Layer> = OnceLock::new();
    DEFAULT.get_or_init(|| Layer {
        color: "#ffffff".into(),
        pen: 7,
        lineweight: DEFAULT_LINEWEIGHT,
        visible: true,
        lt_name: "CONTINUOUS".into(),
        lt_pattern: vec![],
        aci7: false,
    })
}

#[derive(Clone)]
struct Props {
    layer: String,
    color: String,
    pen: i64,
    lt_name: String,
    lt_pattern: Vec<f64>,
    lineweight: f64,
    lt_scale: f64,
    visible: bool,
}

struct Override {
    layer: Option<String>,
    set: Value,
}

fn num(v: &Value, key: &str, d: f64) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(d)
}

fn int(v: &Value, key: &str, d: i64) -> i64 {
    v.get(key).and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64))).unwrap_or(d)
}

fn text<'a>(v: &'a Value, key: &str, d: &'a str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or(d)
}

fn v3(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    Some(Vec3::from_xyz(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(Value::as_f64).unwrap_or(0.0)))
}

fn vattr(a: &Value, key: &str, d: Vec3) -> Vec3 {
    a.get(key).and_then(v3).unwrap_or(d)
}

fn z_axis() -> Vec3 {
    Vec3::from_xyz(0.0, 0.0, 1.0)
}

fn xy(v: Vec3) -> P2 {
    (v.x, v.y)
}

fn p2_of(v: &Value) -> P2 {
    (v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0))
}

fn v3_of_p2(p: P2) -> Vec3 {
    Vec3::from_xyz(p.0, p.1, 0.0)
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().into_iter().flatten().filter_map(Value::as_f64).collect()
}

fn to_path2d(p: &Path) -> Path2d {
    let cv: Vec<P2> = p.control_vertices().iter().map(|v| (v.x, v.y)).collect();
    let st = p.start();
    let codes: Vec<i8> = p.command_codes().iter().map(|c| *c as i8).collect();
    Path2d::from_path_parts(&cv, (st.x, st.y), &codes)
}

fn shape_err(e: dxf_shapes::npshapes::ShapeError) -> String {
    e.name().to_string()
}

fn geo_err(e: dxf_math::constructions::GeoError) -> String {
    e.name().to_string()
}

fn make_path(spec: &Value) -> R<Path> {
    let r = extents::run(&json!({"id": 0, "ty": "make_path", "entities": [spec]}));
    let v = &r["value"];
    if let Some(e) = v.get("error") {
        return Err(e.as_str().unwrap_or("Error").to_string());
    }
    Ok(path_from_json(&v["ok"]))
}

fn explode_entities(ty: &str, insert: &Value, blocks: &Value) -> R<Vec<Value>> {
    let r = explode::run(&json!({"id": 0, "ty": ty, "insert": insert, "blocks": blocks}));
    let v = &r["value"];
    if let Some(e) = v.get("error") {
        return Err(e.as_str().unwrap_or("Error").to_string());
    }
    Ok(v["ok"]["entities"].as_array().cloned().unwrap_or_default())
}

pub struct Frontend<'a> {
    backend: &'a mut dyn BackendInterface,
    portal: ClippingPortal,
    layers: HashMap<String, Layer>,
    patterns: HashMap<String, Vec<f64>>,
    ltscale: f64,
    fg: String,
    bg: String,
    pdmode: i64,
    pdsize: f64,
    show_defpoints: bool,
    xclipframe: i64,
    blocks: Value,
    overrides: Vec<Override>,
    exclude: Vec<String>,
    states: Vec<Props>,
    handle: String,
}

impl<'a> Frontend<'a> {
    pub fn new(scene: &Value, backend: &'a mut dyn BackendInterface) -> Self {
        let mut layers = HashMap::new();
        for (key, l) in scene["layers"].as_object().into_iter().flatten() {
            layers.insert(
                key.clone(),
                Layer {
                    color: text(l, "color", "#ffffff").into(),
                    pen: int(l, "pen", 7),
                    lineweight: num(l, "lineweight", DEFAULT_LINEWEIGHT),
                    visible: l.get("visible").and_then(Value::as_bool).unwrap_or(true),
                    lt_name: text(l, "linetype_name", "CONTINUOUS").into(),
                    lt_pattern: floats(&l["linetype_pattern"]),
                    aci7: l.get("aci7").and_then(Value::as_bool).unwrap_or(false),
                },
            );
        }
        let patterns = scene["patterns"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), floats(v)))
            .collect();
        let cfg = &scene["config"];
        let pdsize = num(cfg, "pdsize", 1.0);
        Frontend {
            backend,
            portal: ClippingPortal::new(),
            layers,
            patterns,
            ltscale: num(scene, "ltscale", 1.0),
            fg: text(scene, "fg", "#000000").into(),
            bg: text(scene, "bg", "#ffffff").into(),
            pdmode: int(cfg, "pdmode", 0),
            pdsize: if pdsize <= 0.0 { 1.0 } else { pdsize },
            show_defpoints: cfg.get("show_defpoints").and_then(Value::as_bool).unwrap_or(false),
            xclipframe: int(scene, "xclipframe", 2),
            blocks: scene["blocks"].clone(),
            overrides: scene["overrides"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|o| Override { layer: o["layer"].as_str().map(String::from), set: o["set"].clone() })
                .collect(),
            exclude: scene["exclude"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(String::from))
                .collect(),
            states: vec![],
            handle: String::new(),
        }
    }

    pub fn stack_depth(&self) -> usize {
        self.portal.stack_depth()
    }

    pub fn draw_layout(&mut self, entities: &[Value]) -> R<()> {
        let bg = self.bg.clone();
        self.backend.set_background(&bg);
        self.draw_entities(entities, true, true)?;
        self.backend.finalize();
        Ok(())
    }

    pub fn draw_entities(&mut self, entities: &[Value], top: bool, filter: bool) -> R<()> {
        for e in entities {
            if filter && self.exclude.iter().any(|l| l == text(&e["attribs"], "layer", "0")) {
                continue;
            }
            let mut props = self.resolve_all(e);
            self.exec_overrides(e, &mut props);
            if props.visible {
                self.draw_entity(e, &props, top)?;
            }
        }
        Ok(())
    }

    // ---- property resolving (internal stand-in for RenderContext) ----

    fn block_props(&self) -> Option<&Props> {
        self.states.last()
    }

    fn layer_of(&self, key: &str) -> &Layer {
        self.layers.get(key).unwrap_or_else(|| fallback_layer())
    }

    fn resolve_all(&self, spec: &Value) -> Props {
        let a = &spec["attribs"];
        let mut layer = text(a, "layer", "0").to_string();
        if layer == "0" {
            if let Some(b) = self.block_props() {
                layer = b.layer.clone();
            }
        }
        let key = layer.to_lowercase();
        let lp = self.layer_of(&key);
        let color_attr = int(a, "color", BYLAYER);
        let color = self.resolve_color(a, lp);
        let pen = match color_attr {
            BYLAYER => lp.pen,
            BYBLOCK => self.block_props().map(|b| b.pen).unwrap_or(7),
            257 => 7,
            p => p,
        };
        let lt = text(a, "linetype", "BYLAYER").to_uppercase();
        let (lt_name, lt_pattern) = match lt.as_str() {
            "BYLAYER" => (lp.lt_name.clone(), lp.lt_pattern.clone()),
            "BYBLOCK" => match self.block_props() {
                Some(b) => (b.lt_name.clone(), b.lt_pattern.clone()),
                None => ("STANDARD".to_string(), vec![]),
            },
            _ => {
                let pat = self.patterns.get(&lt).cloned().unwrap_or_default();
                (lt, pat)
            }
        };
        let lineweight = match int(a, "lineweight", -1) {
            -1 => lp.lineweight,
            -2 => self.block_props().map(|b| b.lineweight).unwrap_or(DEFAULT_LINEWEIGHT),
            -3 => DEFAULT_LINEWEIGHT,
            w => w as f64 / 100.0,
        }
        .max(MIN_LINEWEIGHT);
        let invisible = int(a, "invisible", 0) != 0;
        let visible = match text(spec, "type", "") {
            "INSERT" => !invisible,
            "3DFACE" => (0..4).any(|i| int(a, "invisible_edges", 0) & (1 << i) == 0),
            _ => lp.visible && !invisible,
        };
        Props {
            layer,
            color,
            pen,
            lt_name,
            lt_pattern,
            lineweight,
            lt_scale: num(a, "ltscale", 1.0) * self.ltscale,
            visible,
        }
    }

    fn resolve_color(&self, a: &Value, lp: &Layer) -> String {
        let true_color = a.get("true_color").and_then(Value::as_i64);
        let aci = if true_color.is_some() { 7 } else { int(a, "color", BYLAYER) };
        let color = match aci {
            BYLAYER => {
                if lp.aci7 {
                    self.fg.clone()
                } else {
                    lp.color.clone()
                }
            }
            BYBLOCK => match self.block_props() {
                Some(b) => b.color.clone(),
                None => self.fg.clone(),
            },
            _ => match true_color {
                Some(t) => rgb_to_hex([(t >> 16) & 255, (t >> 8) & 255, t & 255]),
                None if 0 < aci && aci < 256 => {
                    if aci == 7 {
                        self.fg.clone()
                    } else {
                        let c = aci2rgb(aci).unwrap_or([0, 0, 0]);
                        rgb_to_hex([c[0] as i64, c[1] as i64, c[2] as i64])
                    }
                }
                None => self.fg.clone(),
            },
        };
        let alpha = match a.get("transparency").and_then(Value::as_i64) {
            Some(TRANSPARENCY_BYBLOCK) => match self.block_props() {
                Some(b) => b.color.get(7..).unwrap_or("").to_string(),
                None => String::new(),
            },
            None => lp.color.get(7..).unwrap_or("").to_string(),
            Some(t) => {
                let alpha = t & 0xFF;
                if alpha < 255 {
                    format!("{:02x}", alpha)
                } else {
                    String::new()
                }
            }
        };
        format!("{}{}", &color[..7], alpha)
    }

    fn exec_overrides(&self, spec: &Value, p: &mut Props) {
        for o in &self.overrides {
            if let Some(l) = &o.layer {
                if l != text(&spec["attribs"], "layer", "0") {
                    continue;
                }
            }
            if let Some(c) = o.set.get("color").and_then(Value::as_str) {
                p.color = c.into();
            }
            if let Some(l) = o.set.get("layer").and_then(Value::as_str) {
                p.layer = l.into();
            }
            if let Some(w) = o.set.get("lineweight").and_then(Value::as_f64) {
                p.lineweight = w;
            }
            if let Some(b) = o.set.get("visible").and_then(Value::as_bool) {
                p.visible = b;
            }
        }
    }

    // ---- pipeline: clipping -> linetype -> backend ----

    fn bprops(&self, p: &Props) -> BackendProps {
        BackendProps {
            color: p.color.clone(),
            lineweight: p.lineweight,
            layer: p.layer.clone(),
            pen: p.pen,
            handle: self.handle.clone(),
        }
    }

    fn pattern(&self, p: &Props) -> Vec<f64> {
        let mut pat: Vec<f64> = p.lt_pattern.iter().map(|e| (e * p.lt_scale).max(MIN_DASH_LENGTH)).collect();
        if pat.len() % 2 == 1 {
            pat.pop();
        }
        pat
    }

    fn p_point(&mut self, pos: P2, p: &Props) {
        let mut pos = pos;
        if self.portal.is_active() {
            match self.portal.clip_point(pos) {
                Some(q) => pos = q,
                None => return,
            }
        }
        let bp = self.bprops(p);
        self.backend.draw_point(pos, &bp);
    }

    fn p_line(&mut self, s: P2, e: P2, p: &Props) {
        if self.portal.is_active() {
            for (a, b) in self.portal.clip_line(s, e) {
                self.l_line(a, b, p);
            }
            return;
        }
        self.l_line(s, e, p);
    }

    fn l_line(&mut self, s: P2, e: P2, p: &Props) {
        let bp = self.bprops(p);
        if p.lt_pattern.len() < 2 {
            self.backend.draw_line(s, e, &bp);
            return;
        }
        let mut r = LineTypeRenderer::new(&self.pattern(p));
        let segs: Vec<(P2, P2)> =
            r.line_segment(v3_of_p2(s), v3_of_p2(e)).into_iter().map(|(a, b)| (xy(a), xy(b))).collect();
        self.backend.draw_solid_lines(&segs, &bp);
    }

    fn p_path(&mut self, path: Path2d, p: &Props) -> R<()> {
        if self.portal.is_active() {
            for c in self.portal.clip_paths(vec![path], MAX_FLATTENING_DISTANCE).map_err(shape_err)? {
                self.l_path(&c, p)?;
            }
            return Ok(());
        }
        self.l_path(&path, p)
    }

    fn l_path(&mut self, path: &Path2d, p: &Props) -> R<()> {
        let bp = self.bprops(p);
        if p.lt_pattern.len() < 2 {
            self.backend.draw_path(path, &bp);
            return Ok(());
        }
        let mut r = LineTypeRenderer::new(&self.pattern(p));
        let verts: Vec<Vec3> = path
            .flattening(MAX_FLATTENING_DISTANCE, LINETYPE_PATH_SEGMENTS)
            .map_err(shape_err)?
            .into_iter()
            .map(v3_of_p2)
            .collect();
        let segs: Vec<(P2, P2)> = r.line_segments(&verts).into_iter().map(|(a, b)| (xy(a), xy(b))).collect();
        self.backend.draw_solid_lines(&segs, &bp);
        Ok(())
    }

    fn p_filled_paths(&mut self, paths: Vec<Path2d>, p: &Props) -> R<()> {
        let paths = if self.portal.is_active() {
            self.portal.clip_filled_paths(paths, MAX_FLATTENING_DISTANCE).map_err(shape_err)?
        } else {
            paths
        };
        if paths.is_empty() {
            return Ok(());
        }
        let bp = self.bprops(p);
        self.backend.draw_filled_paths(&paths, &bp);
        Ok(())
    }

    fn p_polygon(&mut self, points: Vec<P2>, p: &Props) -> R<()> {
        let bp = self.bprops(p);
        if self.portal.is_active() {
            for part in self.portal.clip_polygon(&pts(points)).map_err(shape_err)? {
                let part = part.borrow();
                if part.len() > 0 {
                    self.backend.draw_filled_polygon(&part, &bp);
                }
            }
            return Ok(());
        }
        if !points.is_empty() {
            self.backend.draw_filled_polygon(&Points2d { v: points }, &bp);
        }
        Ok(())
    }

    // ---- entity dispatch ----

    fn draw_entity(&mut self, spec: &Value, p: &Props, top: bool) -> R<()> {
        if top {
            self.handle = text(spec, "handle", "").to_string();
        }
        match text(spec, "type", "") {
            "POINT" => self.draw_point_entity(spec, p),
            "LINE" | "XLINE" | "RAY" => {
                self.draw_line_entity(spec, p);
                Ok(())
            }
            "CIRCLE" | "ARC" | "ELLIPSE" | "SPLINE" => {
                let path = to_path2d(&make_path(spec)?);
                self.p_path(path, p)
            }
            "3DFACE" | "SOLID" | "TRACE" => self.draw_solid_entity(spec, p),
            "POLYLINE" | "LWPOLYLINE" => self.draw_polyline_entity(spec, p),
            "HATCH" => self.draw_hatch_entity(spec, p),
            "INSERT" => self.draw_insert(spec, p),
            _ => Ok(()),
        }
    }

    fn draw_line_entity(&mut self, spec: &Value, p: &Props) {
        let a = &spec["attribs"];
        let start = vattr(a, "start", Vec3::new());
        match text(spec, "type", "") {
            "LINE" => self.p_line(xy(start), xy(vattr(a, "end", Vec3::new())), p),
            ty => {
                let delta = vattr(a, "unit_vector", Vec3::new()).mul(INFINITE_LINE_LENGTH);
                if ty == "XLINE" {
                    let h = delta.mul(0.5);
                    self.p_line(xy(start.sub(h)), xy(start.add(h)), p);
                } else {
                    self.p_line(xy(start), xy(start.add(delta)), p);
                }
            }
        }
    }

    fn draw_point_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        let mut pdmode = self.pdmode;
        if p.layer.to_lowercase() == "defpoints" {
            if !self.show_defpoints {
                return Ok(());
            }
            pdmode = 0;
        }
        let loc = vattr(a, "location", Vec3::new());
        if pdmode == 0 {
            self.p_point(xy(loc), p);
            return Ok(());
        }
        let ext = a.get("extrusion").and_then(v3);
        let prims =
            point::virtual_entities(loc, num(a, "angle", 0.0), ext, self.pdsize, pdmode).map_err(geo_err)?;
        for prim in prims {
            match prim {
                PointPrimitive::Line { start, end } => {
                    if start.isclose(end, 1e-9, 1e-12) {
                        self.p_point(xy(start), p);
                    } else {
                        self.p_line(xy(start), xy(end), p);
                    }
                }
                PointPrimitive::Circle { center, radius, extrusion } => {
                    let mut attribs = json!({"center": [center.x, center.y, center.z], "radius": radius});
                    if let Some(e) = extrusion {
                        attribs["extrusion"] = json!([e.x, e.y, e.z]);
                    }
                    let path = to_path2d(&make_path(&json!({"type": "CIRCLE", "attribs": attribs}))?);
                    self.p_path(path, p)?;
                }
            }
        }
        Ok(())
    }

    fn draw_solid_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        if text(spec, "type", "") == "3DFACE" {
            let mut points = vec![];
            for k in ["vtx0", "vtx1", "vtx2", "vtx3"] {
                match a.get(k).and_then(v3) {
                    Some(v) => points.push(v),
                    None => return Ok(()),
                }
            }
            points.push(points[0]);
            let inv = int(a, "invisible_edges", 0);
            let visible: Vec<bool> = (0..4).map(|i| inv & (1 << i) == 0).collect();
            if visible.iter().all(|v| *v) {
                self.p_path(to_path2d(&path_from_vertices(&points, false)), p)?;
            } else {
                for i in 0..4 {
                    if visible[i] {
                        self.p_line(xy(points[i]), xy(points[i + 1]), p);
                    }
                }
            }
            return Ok(());
        }
        let v0 = vattr(a, "vtx0", Vec3::new());
        let v1 = vattr(a, "vtx1", Vec3::new());
        let v2 = vattr(a, "vtx2", Vec3::new());
        let v3_ = a.get("vtx3").and_then(v3).unwrap_or(v2);
        let mut verts = vec![v0, v1, v2];
        if v3_ != v2 {
            verts.push(v3_);
            verts.swap(2, 3);
        }
        let ocs = Ocs::new(vattr(a, "extrusion", z_axis()));
        let points: Vec<P2> = verts.into_iter().map(|v| xy(ocs.to_wcs(v))).collect();
        self.p_polygon(points, p)
    }

    fn draw_polyline_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        let lw = text(spec, "type", "") == "LWPOLYLINE";
        let flags = int(a, "flags", 0);
        if !lw && flags & 64 != 0 {
            return self.draw_polyface(spec, p);
        }
        if !lw && flags & 16 != 0 {
            return self.draw_polymesh(spec, p);
        }
        let (points, has_width, elevation) = if lw {
            let const_width = a.get("const_width").and_then(Value::as_f64);
            let raw: Vec<[f64; 5]> = spec["points"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| {
                    let g = |i: usize| r[i].as_f64().unwrap_or(0.0);
                    [g(0), g(1), g(2), g(3), g(4)]
                })
                .collect();
            let has_width = match const_width {
                Some(c) => c != 0.0,
                None => raw.iter().any(|r| r[2] != 0.0 || r[3] != 0.0),
            };
            let cw = const_width.filter(|c| *c != 0.0);
            let points: Vec<PolyPoint> = raw
                .iter()
                .map(|r| PolyPoint {
                    loc: (r[0], r[1]),
                    start_width: cw.unwrap_or(r[2]),
                    end_width: cw.unwrap_or(r[3]),
                    bulge: r[4],
                })
                .collect();
            (points, has_width, num(a, "elevation", 0.0))
        } else {
            let dsw = num(a, "default_start_width", 0.0);
            let dew = num(a, "default_end_width", 0.0);
            let is_2d = flags & (8 | 16 | 64) == 0;
            let mut has_width = is_2d && (dsw != 0.0 || dew != 0.0);
            let mut points = vec![];
            for v in spec["vertices"].as_array().into_iter().flatten() {
                let va = &v["attribs"];
                let sw = va.get("start_width").and_then(Value::as_f64);
                let ew = va.get("end_width").and_then(Value::as_f64);
                if is_2d && (sw.unwrap_or(0.0) != 0.0 || ew.unwrap_or(0.0) != 0.0) {
                    has_width = true;
                }
                if int(va, "flags", 0) & (1 | 16) != 0 {
                    continue;
                }
                let loc = vattr(va, "location", Vec3::new());
                points.push(PolyPoint {
                    loc: (loc.x, loc.y),
                    start_width: sw.unwrap_or(dsw),
                    end_width: ew.unwrap_or(dew),
                    bulge: num(va, "bulge", 0.0),
                });
            }
            (points, has_width, vattr(a, "elevation", Vec3::new()).z)
        };
        if !has_width {
            let path = to_path2d(&make_path(spec)?);
            if path.len() > 0 {
                self.p_path(path, p)?;
            }
            return Ok(());
        }
        let ocs = Ocs::new(vattr(a, "extrusion", z_axis()));
        let tb = TraceBuilder::from_points(points, flags & 1 != 0, CIRCLE_APPROXIMATION_COUNT / 2)
            .map_err(geo_err)?;
        let polygons: Vec<Vec<P2>> = if ocs.transform {
            tb.polygons_wcs(&ocs, elevation)
                .map_err(geo_err)?
                .into_iter()
                .map(|g| g.into_iter().map(xy).collect())
                .collect()
        } else {
            tb.polygons().map_err(geo_err)?
        };
        for polygon in polygons {
            if polygon.len() < 3 {
                continue;
            }
            self.p_polygon(polygon, p)?;
        }
        Ok(())
    }

    fn draw_face(&mut self, face: &[Vec3], p: &Props) -> R<()> {
        self.p_path(to_path2d(&path_from_vertices(face, true)), p)
    }

    fn draw_polyface(&mut self, spec: &Value, p: &Props) -> R<()> {
        let mut verts = vec![];
        let mut faces: Vec<Vec<i64>> = vec![];
        for v in spec["vertices"].as_array().into_iter().flatten() {
            let va = &v["attribs"];
            let f = int(va, "flags", 0) & 192;
            if f == 192 {
                verts.push(vattr(va, "location", Vec3::new()));
            } else if f == 128 {
                faces.push(["vtx0", "vtx1", "vtx2", "vtx3"].iter().map(|k| int(va, k, 0)).filter(|i| *i != 0).collect());
            }
        }
        for face in faces {
            let pts: R<Vec<Vec3>> = face
                .iter()
                .map(|i| {
                    verts
                        .get((i.unsigned_abs() as usize).wrapping_sub(1))
                        .copied()
                        .ok_or_else(|| "IndexError".to_string())
                })
                .collect();
            self.draw_face(&pts?, p)?;
        }
        Ok(())
    }

    fn draw_polymesh(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        let (m_count, n_count) = (int(a, "m_count", 0), int(a, "n_count", 0));
        let verts: Vec<Vec3> = spec["vertices"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| vattr(&v["attribs"], "location", Vec3::new()))
            .collect();
        let at = |m: i64, n: i64| {
            verts.get((m * n_count + n) as usize).copied().ok_or_else(|| "IndexError".to_string())
        };
        for m in 0..(m_count - 1).max(0) {
            for n in 0..(n_count - 1).max(0) {
                let face = [at(m, n)?, at(m, n + 1)?, at(m + 1, n + 1)?, at(m + 1, n)?];
                self.draw_face(&face, p)?;
            }
        }
        Ok(())
    }

    fn draw_hatch_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        if int(a, "solid_fill", 1) == 0 {
            return Ok(());
        }
        let ext = vattr(a, "extrusion", z_axis());
        let elevation = vattr(a, "elevation", Vec3::new()).z;
        let mut loops = vec![];
        for bp in spec["paths"].as_array().into_iter().flatten() {
            if text(bp, "type", "") != "polyline" {
                continue;
            }
            let verts: Vec<(f64, f64, f64)> = bp["vertices"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|v| (v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0), v[2].as_f64().unwrap_or(0.0)))
                .collect();
            let closed = bp["closed"].as_bool().unwrap_or(true);
            let path = extents::hatch_polyline_path(&verts, closed, ext, elevation)?;
            for mut sub in path.sub_paths() {
                if sub.len() > 0 {
                    sub.close();
                    loops.push(to_path2d(&sub));
                }
            }
        }
        if loops.is_empty() {
            return Ok(());
        }
        self.p_filled_paths(loops, p)
    }

    fn draw_insert(&mut self, spec: &Value, p: &Props) -> R<()> {
        self.states.push(p.clone());
        let r = self.draw_insert_inner(spec, p);
        self.states.pop();
        r
    }

    fn draw_insert_inner(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        let rows = if num(a, "row_spacing", 0.0) != 0.0 { num(a, "row_count", 1.0) } else { 1.0 };
        let cols = if num(a, "column_spacing", 0.0) != 0.0 { num(a, "column_count", 1.0) } else { 1.0 };
        let blocks = self.blocks.clone();
        if rows * cols > 1.0 {
            let ents = explode_entities("explode_block_ref", spec, &blocks)?;
            return self.draw_entities(&ents, false, false);
        }
        let ents = explode_entities("virtual_block_ref", spec, &blocks)?;
        let clip = spec.get("clip").filter(|c| c["enabled"].as_bool() == Some(true));
        let Some(clip) = clip else {
            return self.draw_entities(&ents, false, false);
        };
        let inner: Vec<P2> = clip["inner"].as_array().into_iter().flatten().map(p2_of).collect();
        let shape = if clip["inverted"].as_bool() == Some(true) {
            let outer: Vec<P2> = clip["outer"].as_array().into_iter().flatten().map(p2_of).collect();
            ClippingShape::inverted(&inner, bbox_of(&outer))
        } else {
            let verts: Vec<P2> = clip["vertices"].as_array().into_iter().flatten().map(p2_of).collect();
            ClippingShape::best(&verts)
        }
        .map_err(shape_err)?;
        self.portal.push(shape, None);
        self.draw_entities(&ents, false, false)?;
        if self.xclipframe != 0 {
            let verts: Vec<Vec3> = inner.iter().map(|q| v3_of_p2(*q)).collect();
            self.p_path(to_path2d(&path_from_vertices(&verts, true)), p)?;
        }
        self.portal.pop();
        Ok(())
    }
}
