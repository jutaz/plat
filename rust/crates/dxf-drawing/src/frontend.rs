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
use dxf_fonts::fonts::{plain_text, valid_text_height, Font, FontManager, Measurements, MIN_CAP_HEIGHT};
use dxf_math::ucs::axis_rotate;
use dxf_math::Matrix44;
use dxf_tools::texthelp::{fast_plain_mtext, has_inline_formatting_codes, replace_non_printable_characters};
use dxf_math::{Ocs, Vec3};
use dxf_doc::hatch::{Edge, Path as BPath, Spline as HatchSpline};
use dxf_doc::hatch_geom::from_hatch_boundary_path;
use dxf_math::vec2::Vec2;
use dxf_render::hatching::{self, HPath, PathCmd};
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

mod content;
mod mtext_complex;
mod viewport;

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

fn to_path2d(p: &Path) -> Result<Path2d, String> {
    let cv: Vec<P2> = p.control_vertices().iter().map(|v| (v.x, v.y)).collect();
    let st = p.start();
    let codes: Vec<i8> = p.command_codes().iter().map(|c| *c as i8).collect();
    Path2d::from_path_parts(&cv, (st.x, st.y), &codes).map_err(|e| e.name().to_string())
}

const BOUNDARY_PATH_EXTERNAL: i64 = 1;
const BOUNDARY_PATH_TEXTBOX: i64 = 8;
const BOUNDARY_PATH_OUTERMOST: i64 = 16;
const HATCH_STYLE_NESTED: i64 = 0;
const HATCH_STYLE_OUTERMOST: i64 = 1;
const DEFAULT_MAX_HATCH_SEGMENTS: i64 = 100_000;
const DEFAULT_HATCHING_TIMEOUT: f64 = 30.0;

fn hatch_config(cfg: &Value) -> (Option<i64>, Option<String>) {
    match cfg.get("max_hatch_segments") {
        None => (Some(DEFAULT_MAX_HATCH_SEGMENTS), None),
        Some(Value::Null) => (None, None),
        Some(Value::Number(n)) => match n.as_i64() {
            Some(v) if v >= 1 => (Some(v), None),
            _ => match n.as_u64() {
                Some(v) if v >= 1 => (Some(i64::MAX), None),
                _ => (Some(DEFAULT_MAX_HATCH_SEGMENTS), Some("ValueError".to_string())),
            },
        },
        Some(_) => (Some(DEFAULT_MAX_HATCH_SEGMENTS), Some("ValueError".to_string())),
    }
}

fn vec2_of(v: &Value) -> Vec2 {
    Vec2::from_xy(v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0))
}

fn p2_arr(v: &Value) -> [f64; 2] {
    [v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0)]
}

fn opt_p2_arr(v: &Value) -> Option<[f64; 2]> {
    if v.is_null() {
        None
    } else {
        Some(p2_arr(v))
    }
}

fn bpath_flags(b: &BPath) -> i64 {
    match b {
        BPath::Edges { flags, .. } | BPath::Polyline { flags, .. } => *flags,
    }
}

/// Boundary paths of a HATCH spec (`{"type": "polyline" | "edge", ...}`).
fn hatch_boundaries(spec: &Value) -> R<Vec<BPath>> {
    const DEFAULT_FLAGS: i64 = 1;
    const POLYLINE_FLAG: i64 = 2;
    let mut out = vec![];
    for bp in spec["paths"].as_array().into_iter().flatten() {
        if text(bp, "type", "") == "polyline" {
            let vertices = bp["vertices"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|v| [v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0), v[2].as_f64().unwrap_or(0.0)])
                .collect();
            let closed = bp["closed"].as_bool().unwrap_or(true);
            out.push(BPath::Polyline {
                flags: DEFAULT_FLAGS | POLYLINE_FLAG,
                is_closed: i64::from(closed),
                vertices,
                source: vec![],
            });
            continue;
        }
        let mut edges = vec![];
        for e in bp["edges"].as_array().into_iter().flatten() {
            let ccw = e["ccw"].as_bool().unwrap_or(true);
            edges.push(match text(e, "type", "") {
                "line" => Edge::Line { start: p2_arr(&e["start"]), end: p2_arr(&e["end"]) },
                "arc" => Edge::Arc {
                    center: p2_arr(&e["center"]),
                    radius: num(e, "radius", 0.0),
                    start_angle: num(e, "start_angle", 0.0),
                    end_angle: num(e, "end_angle", 0.0),
                    ccw,
                },
                "ellipse" => Edge::Ellipse {
                    center: p2_arr(&e["center"]),
                    major_axis: p2_arr(&e["major_axis"]),
                    ratio: num(e, "ratio", 1.0),
                    start_angle: num(e, "start_angle", 0.0),
                    end_angle: num(e, "end_angle", 0.0),
                    ccw,
                },
                _ => {
                    let pts = |k: &str| -> Vec<[f64; 2]> {
                        e[k].as_array().into_iter().flatten().map(p2_arr).collect()
                    };
                    let weights = floats(&e["weights"]);
                    Edge::Spline(HatchSpline {
                        degree: int(e, "degree", 3),
                        rational: i64::from(!weights.is_empty()),
                        periodic: 0,
                        knots: floats(&e["knot_values"]),
                        control_points: pts("control_points"),
                        fit_points: pts("fit_points"),
                        weights,
                        start_tangent: opt_p2_arr(&e["start_tangent"]),
                        end_tangent: opt_p2_arr(&e["end_tangent"]),
                    })
                }
            });
        }
        out.push(BPath::Edges { flags: DEFAULT_FLAGS, edges, source: vec![] });
    }
    Ok(out)
}

/// `BoundaryPaths.rendering_paths(hatch_style)`: EXTERNAL, OUTERMOST, then default paths.
fn rendering_paths(paths: &[BPath], hatch_style: i64) -> Vec<&BPath> {
    let kind = |flags: i64| {
        if flags & BOUNDARY_PATH_EXTERNAL != 0 {
            0
        } else if flags & BOUNDARY_PATH_OUTERMOST != 0 {
            1
        } else {
            2
        }
    };
    let ignore = match hatch_style {
        HATCH_STYLE_NESTED => 3,
        HATCH_STYLE_OUTERMOST => 2,
        _ => 1,
    };
    let mut order: Vec<(i32, usize)> = paths.iter().enumerate().map(|(i, p)| (kind(bpath_flags(p)), i)).collect();
    order.sort();
    order.into_iter().filter(|(k, _)| *k < ignore).map(|(_, i)| &paths[i]).collect()
}

fn pattern_lines(spec: &Value) -> Vec<hatching::PatternLine> {
    spec["pattern"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| hatching::PatternLine {
            angle: l[0].as_f64().unwrap_or(0.0),
            base_point: vec2_of(&l[1]),
            offset: vec2_of(&l[2]),
            dash_length_items: floats(&l[3]),
        })
        .collect()
}

fn to_hpath(p: &Path) -> HPath {
    let cmds = p
        .elements()
        .iter()
        .map(|e| match e.cmd {
            dxf_path::LINE_TO => PathCmd::Line(e.pts[0]),
            dxf_path::MOVE_TO => PathCmd::Move(e.pts[0]),
            dxf_path::CURVE3_TO => PathCmd::Curve3 { end: e.pts[1], ctrl: e.pts[0] },
            _ => PathCmd::Curve4 { end: e.pts[2], ctrl1: e.pts[0], ctrl2: e.pts[1] },
        })
        .collect();
    HPath { start: p.start(), cmds }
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
    Ok(path_from_json(&v["ok"]).map_err(|e| e.to_string())?)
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
    clip_counts: (usize, usize),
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
    hatch_max_segments: Option<i64>,
    hatch_min_line_distance: f64,
    hatch_timeout: f64,
    config_error: Option<String>,
    font_manager: FontManager,
    styles: HashMap<String, Value>,
    content: content::ContentCfg,
    vp: viewport::VpState,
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
        let mut font_manager = FontManager::new();
        if let Some(cache) = scene["font_cache"].as_str() {
            let _ = font_manager.loads(cache);
        }
        for dir in scene["font_dirs"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let _ = font_manager.scan_folder(std::path::Path::new(dir));
        }
        let styles = scene["styles"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.to_lowercase(), v.clone()))
            .collect();
        let (hatch_max_segments, config_error) = hatch_config(cfg);
        let hatch_min_line_distance =
            num(cfg, "min_hatch_line_distance", hatching::MIN_HATCH_LINE_DISTANCE);
        let hatch_timeout = num(cfg, "hatching_timeout", DEFAULT_HATCHING_TIMEOUT);
        Frontend {
            content: content::ContentCfg::from_scene(scene),
            vp: viewport::VpState::from_scene(scene),
            font_manager,
            styles,
            backend,
            portal: ClippingPortal::new(),
            clip_counts: (0, 0),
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
            hatch_max_segments,
            hatch_min_line_distance,
            hatch_timeout,
            config_error,
        }
    }

    fn check_config(&self) -> R<()> {
        match &self.config_error {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    /// `(push_clipping_shape, pop_clipping_shape)` call counts.
    pub fn clip_counts(&self) -> (usize, usize) {
        self.clip_counts
    }

    pub fn stack_depth(&self) -> usize {
        self.portal.stack_depth()
    }

    pub fn draw_layout(&mut self, entities: &[Value]) -> R<()> {
        self.check_config()?;
        let bg = self.bg.clone();
        self.backend.set_background(&bg);
        self.draw_entities(entities, true, true)?;
        self.backend.finalize();
        Ok(())
    }

    pub fn draw_entities(&mut self, entities: &[Value], top: bool, filter: bool) -> R<()> {
        self.check_config()?;
        let mut viewports = vec![];
        for e in entities {
            if filter && self.exclude.iter().any(|l| l == text(&e["attribs"], "layer", "0")) {
                continue;
            }
            if text(e, "type", "") == "VIEWPORT" {
                viewports.push(e);
                continue;
            }
            let mut props = self.resolve_all(e);
            self.exec_overrides(e, &mut props);
            if props.visible {
                self.draw_entity(e, &props, top)?;
            }
        }
        if !viewports.is_empty() {
            self.draw_viewports(viewports)?;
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
        let vp_scale = self.vp_ltype_scale();
        let min_dash = MIN_DASH_LENGTH * vp_scale;
        let mut pat: Vec<f64> = p.lt_pattern.iter().map(|e| (e * (p.lt_scale * vp_scale)).max(min_dash)).collect();
        if pat.len() % 2 == 1 {
            pat.pop();
        }
        pat
    }

    fn p_point(&mut self, pos: P2, p: &Props) -> R<()> {
        let mut pos = pos;
        if self.portal.is_active() {
            match self.portal.clip_point(pos) {
                Ok(Some(q)) => pos = q,
                Ok(None) => return Ok(()),
                Err(e) => return Err(shape_err(e)),
            }
        }
        let bp = self.bprops(p);
        self.backend.draw_point(pos, &bp);
        Ok(())
    }

    fn p_line(&mut self, s: P2, e: P2, p: &Props) -> R<()> {
        if self.portal.is_active() {
            for (a, b) in self.portal.clip_line(s, e).map_err(shape_err)? {
                self.l_line(a, b, p)?;
            }
            return Ok(());
        }
        self.l_line(s, e, p)?;
        Ok(())
    }

    fn l_line(&mut self, s: P2, e: P2, p: &Props) -> R<()> {
        let bp = self.bprops(p);
        if p.lt_pattern.len() < 2 {
            self.backend.draw_line(s, e, &bp);
            return Ok(());
        }
        let mut r = LineTypeRenderer::new(&self.pattern(p)).map_err(|e| e.to_owned())?;
        let segs: Vec<(P2, P2)> =
            r.line_segment(v3_of_p2(s), v3_of_p2(e)).map_err(|e| e.to_owned())?.into_iter().map(|(a, b)| (xy(a), xy(b))).collect();
        self.backend.draw_solid_lines(&segs, &bp);
        Ok(())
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
        let mut r = LineTypeRenderer::new(&self.pattern(p)).map_err(|e| e.to_owned())?;
        let verts: Vec<Vec3> = path
            .flattening(MAX_FLATTENING_DISTANCE, LINETYPE_PATH_SEGMENTS)
            .map_err(shape_err)?
            .into_iter()
            .map(v3_of_p2)
            .collect();
        let segs: Vec<(P2, P2)> = r.line_segments(&verts).map_err(|e| e.to_owned())?.into_iter().map(|(a, b)| (xy(a), xy(b))).collect();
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
            for part in self.portal.clip_polygon(&pts(points).map_err(shape_err)?).map_err(shape_err)? {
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
            "LINE" | "XLINE" | "RAY" => self.draw_line_entity(spec, p),
            "CIRCLE" | "ARC" | "ELLIPSE" | "SPLINE" => {
                let path = to_path2d(&make_path(spec)?)?;
                self.p_path(path, p)
            }
            "3DFACE" | "SOLID" | "TRACE" => self.draw_solid_entity(spec, p),
            "POLYLINE" | "LWPOLYLINE" => self.draw_polyline_entity(spec, p),
            "HATCH" => self.draw_hatch_entity(spec, p),
            "MESH" => self.draw_mesh_entity(spec, p),
            "TEXT" => self.draw_text_entity(spec, p),
            "MTEXT" => self.draw_mtext_entity(spec, p),
            "INSERT" => self.draw_insert(spec, p),
            "ATTRIB" | "ATTDEF" => self.draw_attrib_entity(spec, p),
            "WIPEOUT" => self.draw_wipeout_entity(spec, p),
            "IMAGE" => self.draw_image_entity(spec, p),
            "MPOLYGON" => self.draw_mpolygon_entity(spec, p),
            _ => Ok(()),
        }
    }

    fn draw_line_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        let start = vattr(a, "start", Vec3::new());
        match text(spec, "type", "") {
            "LINE" => self.p_line(xy(start), xy(vattr(a, "end", Vec3::new())), p)?,
            ty => {
                let delta = vattr(a, "unit_vector", Vec3::new()).mul(INFINITE_LINE_LENGTH);
                if ty == "XLINE" {
                    let h = delta.mul(0.5);
                    self.p_line(xy(start.sub(h)), xy(start.add(h)), p)?;
                } else {
                    self.p_line(xy(start), xy(start.add(delta)), p)?;
                }
            }
        }
        Ok(())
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
            self.p_point(xy(loc), p)?;
            return Ok(());
        }
        let ext = a.get("extrusion").and_then(v3);
        let prims =
            point::virtual_entities(loc, num(a, "angle", 0.0), ext, self.pdsize, pdmode).map_err(geo_err)?;
        for prim in prims {
            match prim {
                PointPrimitive::Line { start, end } => {
                    if start.isclose(end, 1e-9, 1e-12) {
                        self.p_point(xy(start), p)?;
                    } else {
                        self.p_line(xy(start), xy(end), p)?;
                    }
                }
                PointPrimitive::Circle { center, radius, extrusion } => {
                    let mut attribs = json!({"center": [center.x, center.y, center.z], "radius": radius});
                    if let Some(e) = extrusion {
                        attribs["extrusion"] = json!([e.x, e.y, e.z]);
                    }
                    let path = to_path2d(&make_path(&json!({"type": "CIRCLE", "attribs": attribs}))?)?;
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
                self.p_path(to_path2d(&path_from_vertices(&points, false).map_err(|e| e.to_string())?)?, p)?;
            } else {
                for i in 0..4 {
                    if visible[i] {
                        self.p_line(xy(points[i]), xy(points[i + 1]), p)?;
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
                    loc: dxf_math::Vec2::from_xy(r[0], r[1]),
                    start_width: cw.unwrap_or(r[2]),
                    end_width: cw.unwrap_or(r[3]),
                    bulge: r[4],
                    flags: 0,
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
                    loc: dxf_math::Vec2::from_xy(loc.x, loc.y),
                    start_width: sw.unwrap_or(dsw),
                    end_width: ew.unwrap_or(dew),
                    bulge: num(va, "bulge", 0.0),
                    flags: int(va, "flags", 0),
                });
            }
            (points, has_width, vattr(a, "elevation", Vec3::new()).z)
        };
        if !has_width {
            let path = to_path2d(&make_path(spec)?)?;
            if path.len() > 0 {
                self.p_path(path, p)?;
            }
            return Ok(());
        }
        let ocs = Ocs::new(vattr(a, "extrusion", z_axis()));
        let tb = TraceBuilder::from_points(points, flags & 1 != 0, CIRCLE_APPROXIMATION_COUNT / 2)
            .map_err(geo_err)?;
        for hairline in tb.hairlines() {
            let pts: Vec<Vec3> = hairline
                .iter()
                .map(|v| ocs.to_wcs(Vec3::from_xyz(v.x, v.y, elevation)))
                .collect();
            let path = path_from_vertices(&pts, false).map_err(|e| e.to_string())?;
            self.p_path(to_path2d(&path)?, p)?;
        }
        let polygons: Vec<Vec<P2>> = if ocs.transform {
            tb.polygons_wcs(&ocs, elevation)
                .map_err(geo_err)?
                .into_iter()
                .map(|g| g.into_iter().map(xy).collect())
                .collect()
        } else {
            tb.polygons()
                .map_err(geo_err)?
                .into_iter()
                .map(|g| g.into_iter().map(|v| (v.x, v.y)).collect())
                .collect()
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
        self.p_path(to_path2d(&path_from_vertices(face, true).map_err(|e| e.to_string())?)?, p)
    }

    /// `draw_mesh_entity`: `MeshBuilder.from_mesh` (plain builder: vertices kept,
    /// faces through `open_faces`) then one closed path per face.
    fn draw_mesh_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let verts: Vec<Vec3> = spec["vertices"].as_array().into_iter().flatten().map(|v| v3(v).unwrap_or_else(Vec3::new)).collect();
        let faces: Vec<Vec<usize>> = spec["faces"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| f.as_array().into_iter().flatten().map(|i| i.as_u64().unwrap_or(0) as usize).collect())
            .collect();
        let faces = dxf_render::mesh::open_faces(&faces);
        for face in faces {
            let pts: R<Vec<Vec3>> =
                face.iter().map(|&i| verts.get(i).copied().ok_or_else(|| "IndexError".to_string())).collect();
            self.draw_face(&pts?, p)?;
        }
        Ok(())
    }

    /// The style's font file resolved through the font manager (`shx_resolve_order`
    /// "tsl"); TrueType files go through the TTF reader (`Font::TrueType`). A style
    /// without a font file (extended font data) is reported as not ported.
    fn font_for(&mut self, spec: &Value) -> R<Font> {
        let key = text(&spec["attribs"], "style", "Standard").to_lowercase();
        let file = self.styles.get(&key).map(|s| text(s, "font", "").to_string()).unwrap_or_default();
        if file.is_empty() {
            return Err(NOT_PORTED.to_string());
        }
        let face = self.font_manager.resolve_font_face(&file, "tsl").map_err(|_| NOT_PORTED.to_string())?;
        self.font_manager.make_font(&face.filename, 1.0, 1.0).map_err(String::from)
    }

    fn draw_text_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        if num(a, "height", 2.5) < MIN_CAP_HEIGHT || is_spatial_text(vattr(a, "extrusion", z_axis())) {
            return Ok(());
        }
        let font = self.font_for(spec)?;
        self.draw_chunks(spec, &font, p)
    }

    fn draw_mtext_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        if is_spatial_text(vattr(a, "extrusion", z_axis())) {
            return Ok(());
        }
        let key = text(a, "style", "Standard").to_lowercase();
        let style = self.styles.get(&key).cloned().unwrap_or(Value::Null);
        let complex = spec.get("columns").map_or(false, |c| !c.is_null())
            || has_inline_formatting_codes(text(spec, "text", ""))
            || num(&style, "width", 1.0) != 1.0
            || num(&style, "oblique", 0.0) != 0.0;
        if complex {
            return self.draw_complex_mtext(spec, p);
        }
        let font = self.font_for(spec)?;
        self.draw_chunks(spec, &font, p)
    }

    fn draw_chunks(&mut self, spec: &Value, font: &Font, p: &Props) -> R<()> {
        let mtext = text(spec, "type", "") == "MTEXT";
        for (line, m, cap) in simplified_text_chunks(spec, font)? {
            self.pipeline_draw_text(&line, &m, p, cap, font, mtext)?;
        }
        Ok(())
    }

    /// `RenderPipeline2d.draw_text` for stroke fonts (one path per glyph).
    fn pipeline_draw_text(&mut self, line: &str, m: &Matrix44, p: &Props, cap: f64, font: &Font, mtext: bool) -> R<()> {
        if line.trim_matches(py_isspace).is_empty() {
            return Ok(());
        }
        let s = if mtext {
            replace_non_printable_characters(line, "\u{25af}").replace('\t', "        ")
        } else {
            replace_non_printable_characters(line, "?").replace('\t', "?")
        };
        let glyphs = match font {
            Font::Mono(f) => match f.text_glyph_paths(&s, cap, 1.0) {
                Ok(v) => v,
                Err("RuntimeError") | Err("ValueError") => return Ok(()),
                Err(e) => return Err(e.to_string()),
            },
            Font::Cached(c) | Font::TrueType(c) => match c.text_glyph_paths(&s, cap, 1.0) {
                Ok(v) => v,
                Err("RuntimeError") | Err("ValueError") => return Ok(()),
                Err(e) => return Err(e.to_string()),
            },
        };
        let mut paths = glyphs;
        for g in paths.iter_mut() {
            g.transform_inplace(&m.as_array()).map_err(shape_err)?;
        }
        // `is_stroke_font()`: outline (TrueType) fonts are drawn as one filled multi-path
        if matches!(font, Font::TrueType(_)) {
            return self.p_filled_paths(paths, p);
        }
        for g in paths {
            self.p_path(g, p)?;
        }
        Ok(())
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

    fn p_solid_lines(&mut self, lines: Vec<(P2, P2)>, p: &Props) -> R<()> {
        let lines = if self.portal.is_active() {
            let mut out = Vec::new();
            for (s, e) in lines {
                out.extend(self.portal.clip_line(s, e).map_err(shape_err)?);
            }
            out
        } else {
            lines
        };
        let bp = self.bprops(p);
        self.backend.draw_solid_lines(&lines, &bp);
        Ok(())
    }

    /// `Frontend.draw_hatch_pattern`: `None` when the pattern exceeds a limit or
    /// the baselines are too dense (the oracle falls through to the solid fill).
    fn draw_hatch_pattern(&mut self, spec: &Value, boundaries: &[BPath], p: &Props) -> R<Option<()>> {
        let a = &spec["attribs"];
        let lines = pattern_lines(spec);
        if lines.is_empty() {
            return Ok(Some(()));
        }
        let mut paths = vec![];
        for boundary in rendering_paths(boundaries, int(a, "hatch_style", 0)) {
            if bpath_flags(boundary) & BOUNDARY_PATH_TEXTBOX != 0 {
                continue;
            }
            let path = from_hatch_boundary_path(boundary, None, 0.0, Vec3::new()).map_err(|e| e.to_string())?;
            for mut sub in path.sub_paths() {
                if sub.len() > 0 {
                    sub.close().map_err(|e| e.to_string())?;
                    paths.push(to_hpath(&sub));
                }
            }
        }
        self.draw_pattern_lines(a, &lines, &paths, p)
    }

    pub(super) fn draw_pattern_lines(
        &mut self,
        a: &Value,
        lines: &[hatching::PatternLine],
        paths: &[HPath],
        p: &Props,
    ) -> R<Option<()>> {
        let ocs = Ocs::new(vattr(a, "extrusion", z_axis()));
        let elevation = vattr(a, "elevation", Vec3::new()).z;
        let max_segments = match self.hatch_max_segments {
            Some(limit) => limit,
            None => i64::MAX,
        };
        let max_intersections = match self.hatch_max_segments {
            Some(limit) => limit.saturating_mul(2),
            None => i64::MAX,
        };
        let t0 = std::time::Instant::now();
        let max_time = self.hatch_timeout;
        let (baselines, baselines_result) = hatching::pattern_baselines_from_entity_partial(
            lines,
            self.hatch_min_line_distance,
            true,
            Some(self.handle.as_str()),
        );
        let mut terminate = || t0.elapsed().as_secs_f64() > max_time;
        let mut segments: Vec<hatching::Seg> = Vec::new();
        let rendered = hatching::hatch_pattern_lines_into(
            &baselines,
            paths,
            Some(&mut terminate),
            max_intersections,
            &mut segments,
        );
        if segments.len() as i64 > max_segments {
            return Ok(None);
        }
        match rendered {
            Err(hatching::HatchError::DenseHatchingLinesError) => return Ok(None),
            Err(e) => return Err(e.name().to_string()),
            Ok(()) => {}
        }
        if let Err(e) = baselines_result {
            return match e {
                hatching::HatchError::DenseHatchingLinesError => Ok(None),
                other => Err(other.name().to_string()),
            };
        }
        let mut out: Vec<(P2, P2)> = Vec::with_capacity(segments.len());
        for (s, e) in segments {
            if ocs.transform {
                let ws = ocs.to_wcs(Vec3::from_xyz(s.x, s.y, elevation));
                let we = ocs.to_wcs(Vec3::from_xyz(e.x, e.y, elevation));
                out.push((xy(ws), xy(we)));
            } else {
                out.push(((s.x, s.y), (e.x, e.y)));
            }
        }
        let mut props = p.clone();
        props.lt_pattern = vec![];
        self.p_solid_lines(out, &props)?;
        Ok(Some(()))
    }

    fn draw_hatch_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        let boundaries = hatch_boundaries(spec)?;
        if int(a, "solid_fill", 1) == 0 && self.draw_hatch_pattern(spec, &boundaries, p)?.is_some() {
            return Ok(());
        }
        let ocs = Ocs::new(vattr(a, "extrusion", z_axis()));
        let elevation = vattr(a, "elevation", Vec3::new()).z;
        let mut loops = vec![];
        for boundary in rendering_paths(&boundaries, int(a, "hatch_style", 0)) {
            let path = from_hatch_boundary_path(boundary, Some(&ocs), elevation, Vec3::new()).map_err(|e| e.to_string())?;
            let textbox = path.user_data().is_some_and(|d| d["textbox"].as_bool() == Some(true));
            for mut sub in path.sub_paths() {
                if sub.len() > 0 {
                    sub.close().map_err(|e| e.to_string())?;
                    if !textbox {
                        loops.push(to_path2d(&sub)?);
                    }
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
        self.draw_insert_clipped(spec, p, &ents)?;
        self.draw_insert_attribs(spec)
    }

    fn draw_insert_clipped(&mut self, spec: &Value, p: &Props, ents: &[Value]) -> R<()> {
        let clip = spec.get("clip").filter(|c| c["enabled"].as_bool() == Some(true));
        let Some(clip) = clip else {
            return self.draw_entities(ents, false, false);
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
        self.clip_counts.0 += 1;
        self.draw_entities(ents, false, false)?;
        if self.xclipframe != 0 {
            let verts: Vec<Vec3> = inner.iter().map(|q| v3_of_p2(*q)).collect();
            self.p_path(to_path2d(&path_from_vertices(&verts, true).map_err(|e| e.to_string())?)?, p)?;
        }
        self.portal.pop();
        self.clip_counts.1 += 1;
        Ok(())
    }
}

// ---- text (`drawing/text.py`) ----

const NOT_PORTED: &str = "NotImplementedError";
const MIRROR_X: i64 = 2;
const MIRROR_Y: i64 = 4;
const DEFAULT_LINE_SPACING: f64 = 5.0 / 3.0;

#[derive(Clone, Copy, PartialEq)]
enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq)]
enum VAlign {
    Top,
    LowerCaseCenter,
    Baseline,
    Bottom,
    UpperCaseCenter,
}

#[derive(Clone, Copy, PartialEq)]
enum Placement {
    Left,
    Aligned,
    Fit,
    Other,
}

fn h_of(h: i64) -> HAlign {
    match h {
        1 => HAlign::Center,
        2 => HAlign::Right,
        _ => HAlign::Left,
    }
}

/// `get_align_enum()` mapped through `DXF_TEXT_ALIGNMENT_TO_ALIGNMENT`.
fn text_alignment(a: &Value) -> (HAlign, VAlign, Placement) {
    let halign = int(a, "halign", 0);
    let valign = if halign > 2 { 0 } else { int(a, "valign", 0) };
    match (halign, valign) {
        (0, 0) => (HAlign::Left, VAlign::Baseline, Placement::Left),
        (1, 0) => (HAlign::Center, VAlign::Baseline, Placement::Other),
        (2, 0) => (HAlign::Right, VAlign::Baseline, Placement::Other),
        (3, 0) => (HAlign::Center, VAlign::Baseline, Placement::Aligned),
        (4, 0) => (HAlign::Center, VAlign::LowerCaseCenter, Placement::Other),
        (5, 0) => (HAlign::Center, VAlign::Baseline, Placement::Fit),
        (h @ 0..=2, 1) => (h_of(h), VAlign::Bottom, Placement::Other),
        (h @ 0..=2, 2) => (h_of(h), VAlign::UpperCaseCenter, Placement::Other),
        (h @ 0..=2, 3) => (h_of(h), VAlign::Top, Placement::Other),
        _ => (HAlign::Left, VAlign::Baseline, Placement::Left),
    }
}

fn mtext_alignment(ap: i64) -> (HAlign, VAlign) {
    let h = h_of((ap - 1).rem_euclid(3));
    let v = match (ap - 1).div_euclid(3) {
        0 => VAlign::Top,
        1 => VAlign::LowerCaseCenter,
        _ => VAlign::Bottom,
    };
    (h, v)
}

fn is_spatial_text(ext: Vec3) -> bool {
    ext.x != 0.0 || ext.y != 0.0
}

fn py_isspace(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn sign(f: f64) -> f64 {
    if f < 0.0 {
        -1.0
    } else {
        1.0
    }
}

fn font_width(font: &Font, s: &str, cap: f64) -> R<f64> {
    match font {
        Font::Mono(m) => Ok(m.text_width_ex(s, cap, 1.0)),
        Font::Cached(c) | Font::TrueType(c) => c.text_width_ex(s, cap, 1.0).map_err(String::from),
    }
}

fn font_measurements(font: &Font) -> R<Measurements> {
    match font {
        Font::Mono(m) => Ok(m.measurements),
        Font::Cached(c) | Font::TrueType(c) => Ok(c.measurements),
    }
}

/// `ezdxf.tools.text.text_wrap`.
fn text_wrap(s: &str, box_width: Option<f64>, width: &mut dyn FnMut(&str) -> R<f64>) -> R<Vec<String>> {
    if s.is_empty() || s.chars().all(py_isspace) {
        return Ok(vec![]);
    }
    let mut tokens: Vec<String> = vec![];
    for (i, line) in s.split('\n').enumerate() {
        if i > 0 {
            tokens.push("\n".to_string());
        }
        let mut cur = String::new();
        let mut cur_space = false;
        for c in line.chars() {
            let sp = py_isspace(c);
            if !cur.is_empty() && sp != cur_space {
                tokens.push(std::mem::take(&mut cur));
            }
            cur_space = sp;
            cur.push(c);
        }
        if !cur.is_empty() {
            tokens.push(cur);
        }
    }
    let mut lines: Vec<String> = vec![];
    let mut current = String::new();
    let mut just_wrapped = false;
    for t in tokens {
        let on_first_line = lines.is_empty();
        if t == "\n" && just_wrapped {
            continue;
        }
        just_wrapped = false;
        if t == "\n" {
            lines.push(current.trim_end_matches(py_isspace).to_string());
            current.clear();
        } else if t.chars().all(py_isspace) {
            if !current.is_empty() || on_first_line {
                current.push_str(&t);
            }
        } else if box_width.is_some_and(|w| width(&format!("{current}{t}")).map(|x| x > w).unwrap_or(true)) {
            if width(&format!("{current}{t}")).is_err() {
                return Err(width(&format!("{current}{t}")).unwrap_err());
            }
            if current.is_empty() {
                current.push_str(&t);
            } else {
                lines.push(current.trim_end_matches(py_isspace).to_string());
                current = t;
                just_wrapped = true;
            }
        } else {
            current.push_str(&t);
        }
    }
    if !current.is_empty() && !current.chars().all(py_isspace) {
        lines.push(current.trim_end_matches(py_isspace).to_string());
    }
    Ok(lines)
}

/// `simplified_text_chunks` for TEXT and MTEXT: (line, transform, cap height).
fn simplified_text_chunks(spec: &Value, font: &Font) -> R<Vec<(String, Matrix44, f64)>> {
    let a = &spec["attribs"];
    let mtext = text(spec, "type", "") == "MTEXT";
    let ext = vattr(a, "extrusion", z_axis());
    let (halign, valign, placement) = if mtext {
        let (h, v) = mtext_alignment(int(a, "attachment_point", 1));
        (h, v, Placement::Other)
    } else {
        text_alignment(a)
    };
    let box_width = if mtext {
        let w = num(a, "width", 0.0);
        if w == 0.0 {
            None
        } else {
            Some(w)
        }
    } else {
        None
    };
    let cap = valid_text_height(num(a, if mtext { "char_height" } else { "height" }, 2.5));
    let lines: Vec<String> = if mtext {
        let plain = fast_plain_mtext(text(spec, "text", ""), false).join("\n");
        text_wrap(&plain, box_width, &mut |s| font_width(font, s, cap))?
    } else {
        // ATTDEF outside of an Insert renders the tag rather than the value
        let key = if text(spec, "type", "") == "ATTDEF" { "tag" } else { "text" };
        vec![plain_text(text(a, key, ""))]
    };
    let line_spacing = if mtext { cap * DEFAULT_LINE_SPACING * num(a, "line_spacing_factor", 1.0) } else { 0.0 };
    let mut widths = vec![];
    for l in &lines {
        widths.push(font_width(font, l, cap)?);
    }
    let fm = font_measurements(font)?.scale(cap);
    if widths.is_empty() {
        return Ok(vec![]);
    }
    let line_ys: Vec<f64> = (0..widths.len()).map(|i| -fm.baseline - (fm.cap_height + i as f64 * line_spacing)).collect();
    let bw = box_width.unwrap_or_else(|| widths.iter().cloned().fold(f64::MIN, f64::max));
    let last_baseline = line_ys[line_ys.len() - 1];
    let (anchor_x, line_xs): (f64, Vec<f64>) = match halign {
        HAlign::Left => (0.0, vec![0.0; widths.len()]),
        HAlign::Center => (bw / 2.0, widths.iter().map(|w| bw / 2.0 - w / 2.0).collect()),
        HAlign::Right => (bw, widths.iter().map(|w| bw - w).collect()),
    };
    let anchor_y = match valign {
        VAlign::Top => 0.0,
        VAlign::LowerCaseCenter => ((line_ys[0] + fm.x_height) + last_baseline) / 2.0,
        VAlign::UpperCaseCenter => ((line_ys[0] + fm.cap_height) + last_baseline) / 2.0,
        VAlign::Baseline => last_baseline,
        VAlign::Bottom => last_baseline - fm.descender_height,
    };
    let insert_attr = vattr(a, "insert", Vec3::new());
    let align_point = vattr(a, "align_point", insert_attr);
    let rotation_rad = if mtext {
        let deg = match a.get("text_direction").and_then(v3) {
            Some(d) => d.y.atan2(d.x).to_degrees(),
            None => num(a, "rotation", 0.0),
        };
        axis_rotate(z_axis(), deg.to_radians())
    } else {
        let rot = if placement == Placement::Aligned || placement == Placement::Fit {
            if !insert_attr.isclose(align_point, 1e-9, 1e-12) {
                align_point.sub(insert_attr).angle()
            } else {
                num(a, "rotation", 0.0).to_radians()
            }
        } else {
            num(a, "rotation", 0.0).to_radians()
        };
        axis_rotate(ext, rot)
    }
    .map_err(geo_err)?;
    let mut extra = Matrix44::identity();
    if mtext {
        let sy = sign(ext.z);
        if sy != 1.0 {
            extra = Matrix44::scale(1.0, Some(sy), None);
        }
    } else {
        let mut sx = num(a, "width", 1.0);
        let mut sy = 1.0;
        let lw = widths[0].abs();
        if (placement == Placement::Aligned || placement == Placement::Fit) && lw > 1e-9 {
            let factor = align_point.sub(insert_attr).magnitude() / lw;
            sx = factor;
            if placement == Placement::Aligned {
                sy = factor;
            }
        }
        let flag = int(a, "text_generation_flag", 0);
        if flag & MIRROR_X != 0 {
            sx *= -1.0;
        }
        if flag & MIRROR_Y != 0 {
            sy *= -1.0;
        }
        sx *= sign(ext.z);
        if sx != 1.0 || sy != 1.0 {
            extra = Matrix44::scale(sx, Some(sy), None);
        }
    }
    let insert = if mtext {
        insert_attr
    } else {
        let loc = match placement {
            Placement::Left => insert_attr,
            Placement::Aligned | Placement::Fit => insert_attr.lerp(align_point, 0.5),
            Placement::Other => align_point,
        };
        Ocs::new(ext).to_wcs(loc)
    };
    let whole = Matrix44::translate(-anchor_x, -anchor_y, 0.0)
        .mul(extra)
        .mul(rotation_rad)
        .mul(Matrix44::translate(insert.x, insert.y, insert.z));
    Ok(lines
        .into_iter()
        .zip(line_xs)
        .zip(line_ys)
        .map(|((l, x), y)| (l, Matrix44::translate(x, y, 0.0).mul(whole), cap))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{BackendProps, ImageData};
    use dxf_shapes::npshapes::{Path2d, Points2d};

    #[derive(Default)]
    struct Rec {
        solid_lines: Vec<Vec<(P2, P2)>>,
        filled_paths: usize,
    }

    impl BackendInterface for Rec {
        fn configure(&mut self, _config: &Value) {}
        fn set_background(&mut self, _color: &str) {}
        fn draw_point(&mut self, _pos: P2, _p: &BackendProps) {}
        fn draw_line(&mut self, _start: P2, _end: P2, _p: &BackendProps) {}
        fn draw_solid_lines(&mut self, lines: &[(P2, P2)], _p: &BackendProps) {
            self.solid_lines.push(lines.to_vec());
        }
        fn draw_path(&mut self, _path: &Path2d, _p: &BackendProps) {}
        fn draw_filled_paths(&mut self, _paths: &[Path2d], _p: &BackendProps) {
            self.filled_paths += 1;
        }
        fn draw_filled_polygon(&mut self, _points: &Points2d, _p: &BackendProps) {}
        fn draw_image(&mut self, _image: &ImageData, _p: &BackendProps) {}
        fn finalize(&mut self) {}
    }

    fn one_line_pattern() -> Value {
        json!([[0.0, [0.0, 0.0], [0.0, 1.0], [0.5, -0.5]]])
    }

    fn intersection_pattern() -> Value {
        json!([[0.0, [0.0, 0.0], [0.0, 1.0], [2.0, -2.0]]])
    }

    fn run_hatch(handle: &str, pattern: Value, max_segments: Option<Value>) -> (Rec, R<()>) {
        let mut cfg = json!({
            "pdmode": 0,
            "pdsize": 1.0,
            "show_defpoints": false,
        });
        if let Some(limit) = max_segments {
            cfg["max_hatch_segments"] = limit;
        }
        let scene = json!({
            "layout": true,
            "path_backend": true,
            "config": cfg,
            "layers": {
                "0": {
                    "color": "#ffffff",
                    "pen": 7,
                    "lineweight": 0.25,
                    "visible": true,
                    "linetype_name": "CONTINUOUS",
                    "linetype_pattern": [],
                    "aci7": false
                }
            },
            "patterns": {},
            "ltscale": 1.0,
            "fg": "#000000",
            "bg": "#ffffff",
            "xclipframe": 2,
            "blocks": {},
            "overrides": [],
            "exclude": []
        });
        let spec = json!({
            "type": "HATCH",
            "handle": handle,
            "attribs": {
                "solid_fill": 0,
                "pattern_name": "X",
                "hatch_style": 1,
                "color": 7,
                "layer": "0"
            },
            "paths": [{
                "type": "polyline",
                "vertices": [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]],
                "closed": true
            }],
            "pattern": pattern
        });
        let mut rec = Rec::default();
        let res = {
            let mut fe = Frontend::new(&scene, &mut rec);
            fe.draw_layout(&[spec])
        };
        (rec, res)
    }

    fn line_bits(rec: &Rec) -> Vec<[[u64; 2]; 2]> {
        rec.solid_lines
            .iter()
            .flat_map(|lines| lines.iter())
            .map(|(s, e)| {
                [
                    [s.0.to_bits(), s.1.to_bits()],
                    [e.0.to_bits(), e.1.to_bits()],
                ]
            })
            .collect()
    }

    // Expected values from unmodified upstream 5e3dc6c95 oracle outputs.
    const EXPECTED_FLAT_2F: &[[[u64; 2]; 2]] = &[
        [[0x3f474ea0fc4874d2, 0x3f452f140ee7dc02], [0x3fe005d3a83f121d, 0x3f452f140ee7dc02]],
        [[0x3ff002e9d41f890f, 0x3f452f140ee7dc02], [0x3ff802e9d41f890f, 0x3f452f140ee7dc02]],
        [[0x3f474ea0fc4874d2, 0x3ff002a5e281dcfc], [0x3fe005d3a83f121d, 0x3ff002a5e281dcfc]],
        [[0x3ff002e9d41f890f, 0x3ff002a5e281dcfc], [0x3ff802e9d41f890f, 0x3ff002a5e281dcfc]],
    ];
    const EXPECTED_FLAT_30: &[[[u64; 2]; 2]] = &[
        [[0x3f4c3a7bc47885e6, 0x3f3edb66394353e3], [0x3fe0070e9ef11e21, 0x3f3edb66394353e3]],
        [[0x3ff003874f788f11, 0x3f3edb66394353e3], [0x3ff803874f788f11, 0x3f3edb66394353e3]],
        [[0x3f4c3a7bc47885e6, 0x3ff001edb6639435], [0x3fe0070e9ef11e21, 0x3ff001edb6639435]],
        [[0x3ff003874f788f11, 0x3ff001edb6639435], [0x3ff803874f788f11, 0x3ff001edb6639435]],
    ];
    const EXPECTED_INTERSECTION_AT: &[[[u64; 2]; 2]] = &[
        [[0x3f474ea0fc4874d2, 0x3f452f140ee7dc02], [0x4000000000000000, 0x3f452f140ee7dc02]],
        [[0x3f474ea0fc4874d2, 0x3ff002a5e281dcfc], [0x4000000000000000, 0x3ff002a5e281dcfc]],
    ];

    #[test]
    fn draw_pattern_lines_seeded_handle_2f() {
        let (rec, res) = run_hatch("2F", one_line_pattern(), None);
        assert_eq!(res, Ok(()));
        assert_eq!(line_bits(&rec), EXPECTED_FLAT_2F);
        assert_eq!(rec.filled_paths, 0);
    }

    #[test]
    fn draw_pattern_lines_seeded_handle_30() {
        let (rec, res) = run_hatch("30", one_line_pattern(), None);
        assert_eq!(res, Ok(()));
        assert_eq!(line_bits(&rec), EXPECTED_FLAT_30);
        assert_eq!(rec.filled_paths, 0);
    }

    #[test]
    fn draw_pattern_lines_segment_limit_at() {
        let (rec, res) = run_hatch("2F", one_line_pattern(), Some(json!(4)));
        assert_eq!(res, Ok(()));
        assert_eq!(line_bits(&rec), EXPECTED_FLAT_2F);
        assert_eq!(rec.filled_paths, 0);
    }

    #[test]
    fn draw_pattern_lines_segment_limit_below() {
        let (rec, res) = run_hatch("2F", one_line_pattern(), Some(json!(3)));
        assert_eq!(res, Ok(()));
        assert!(rec.solid_lines.is_empty());
        assert_eq!(rec.filled_paths, 1);
    }

    #[test]
    fn draw_pattern_lines_intersection_limit_at() {
        let (rec, res) = run_hatch("2F", intersection_pattern(), Some(json!(2)));
        assert_eq!(res, Ok(()));
        assert_eq!(line_bits(&rec), EXPECTED_INTERSECTION_AT);
        assert_eq!(rec.filled_paths, 0);
    }

    #[test]
    fn draw_pattern_lines_intersection_limit_below() {
        let (rec, res) = run_hatch("2F", intersection_pattern(), Some(json!(1)));
        assert_eq!(res, Ok(()));
        assert!(rec.solid_lines.is_empty());
        assert_eq!(rec.filled_paths, 1);
    }

    #[test]
    fn draw_pattern_lines_dense_fallback() {
        let pattern = json!([
            [0.0, [0.0, 0.0], [0.0, 1.0], [0.5, -0.5]],
            [0.0, [0.0, 0.0], [0.0, 0.0], [0.5, -0.5]]
        ]);
        let (rec, res) = run_hatch("2F", pattern, None);
        assert_eq!(res, Ok(()));
        assert!(rec.solid_lines.is_empty());
        assert_eq!(rec.filled_paths, 1);
    }

    #[test]
    fn draw_pattern_lines_overflow_error() {
        let pattern = json!([[0.0, [0.0, 0.0], [0.0, 1.0], [1e308, 1e308]]]);
        let (rec, res) = run_hatch("2F", pattern, None);
        assert_eq!(res, Err("OverflowError".to_string()));
        assert!(rec.solid_lines.is_empty());
        assert_eq!(rec.filled_paths, 0);
    }
}
