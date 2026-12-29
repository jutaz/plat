//! VIEWPORT content of `drawing/frontend.py` / `pipeline.py`: `draw_viewport`,
//! `enter_viewport`, `exit_viewport` and `filter_vp_entities`.
//!
//! Scene extras: `msp_entities` (modelspace entity specs drawn through each viewport)
//! and `use_bbox_cache` (the oracle's `Frontend(bbox_cache=Cache())`; absent = pass
//! through all entities). Viewport spec extras: `vp_layers` (the resolved layer table
//! of `RenderContext.from_viewport(vp)`, same format as `scene.layers`), `clip_path`
//! (`make_path(vp)` for extended clipping paths, else the clipping rectangle),
//! `paper_layout` / `plot_paper_units` (`vp.get_layout()`), `no_doc` (`vp.doc is None`).

use super::*;
use dxf_math::geom_more::{fast_2d_transform, inverse};

const VP_MIN_SCALE: f64 = 0.0001;
const VP_DEGENERATE_HEIGHT: f64 = 1e-12;
const PAPER_UNITS_INCHES: i64 = 0;
const DEFAULT_PAPER_UNITS: i64 = 1;
const SAGITTA_INCHES: f64 = 1.0 / 254.0;
const SAGITTA_DEFAULT: f64 = 0.1;
const FLATTEN_SEGMENTS: i64 = 4;

pub(super) struct VpState {
    msp_entities: Vec<Value>,
    use_bbox_cache: bool,
    pub(super) scale: f64,
}

impl VpState {
    pub(super) fn from_scene(scene: &Value) -> Self {
        VpState {
            msp_entities: scene["msp_entities"].as_array().cloned().unwrap_or_default(),
            use_bbox_cache: scene["use_bbox_cache"].as_bool().unwrap_or(false),
            scale: 1.0,
        }
    }
}

pub(super) fn parse_layers(v: &Value) -> HashMap<String, Layer> {
    let mut layers = HashMap::new();
    for (key, l) in v.as_object().into_iter().flatten() {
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
    layers
}

fn vp_scale(a: &Value) -> f64 {
    let msp_height = num(a, "view_height", 1.0);
    if msp_height.abs() < VP_DEGENERATE_HEIGHT {
        return 0.0;
    }
    num(a, "height", 1.0) / msp_height
}

fn vp_matrix(a: &Value) -> Matrix44 {
    let scale = vp_scale(a);
    let angle = num(a, "view_twist_angle", 0.0);
    let msp = vattr(a, "view_center_point", Vec3::new());
    let c = vattr(a, "center", Vec3::new());
    let (off_x, off_y) = (c.x - msp.x * scale, c.y - msp.y * scale);
    let base = vattr(a, "view_target_point", Vec3::new());
    let mut m = Matrix44::translate(-base.x, -base.y, -base.z).mul(Matrix44::scale(scale, None, None));
    if angle != 0.0 {
        m = m.mul(Matrix44::z_rotate(angle.to_radians()));
    }
    m.mul(Matrix44::translate(off_x, off_y, 0.0))
}

/// `Viewport.get_modelspace_limits()`; `ValueError` for invalid width/height.
fn vp_limits(a: &Value) -> R<[f64; 4]> {
    let c = vattr(a, "center", Vec3::new());
    let (width, height) = (num(a, "width", 1.0), num(a, "height", 1.0));
    if num(a, "view_twist_angle", 0.0) != 0.0 {
        let inv = inverse(&vp_matrix(a)).map_err(|_| "ZeroDivisionError".to_string())?;
        let (w2, h2) = (width / 2.0, height / 2.0);
        let frame = [(-w2 + c.x, -h2 + c.y), (w2 + c.x, -h2 + c.y), (w2 + c.x, h2 + c.y), (-w2 + c.x, h2 + c.y)];
        let pts = fast_2d_transform(&inv, &frame);
        let min_x = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        let max_x = pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        let max_y = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
        return Ok([min_x, min_y, max_x, max_y]);
    }
    let vc = vattr(a, "view_center_point", Vec3::new());
    let vt = vattr(a, "view_target_point", Vec3::new());
    let (mx, my) = (vc.x + vt.x, vc.y + vt.y);
    let msp_height = num(a, "view_height", 1.0);
    let ratio = if height == 0.0 { 0.0 } else { width / height };
    if ratio == 0.0 {
        return Err("ValueError".to_string());
    }
    let w2 = msp_height * ratio * 0.5;
    let h2 = msp_height * 0.5;
    Ok([mx - w2, my - h2, mx + w2, my + h2])
}

fn clipping_rect_path(a: &Value) -> R<Path> {
    let c = vattr(a, "center", Vec3::new());
    let (w2, h2) = (num(a, "width", 1.0) / 2.0, num(a, "height", 1.0) / 2.0);
    let corners = [
        Vec3::from_xyz(c.x - w2, c.y - h2, 0.0),
        Vec3::from_xyz(c.x + w2, c.y - h2, 0.0),
        Vec3::from_xyz(c.x + w2, c.y + h2, 0.0),
        Vec3::from_xyz(c.x - w2, c.y + h2, 0.0),
    ];
    path_from_vertices(&corners, true).map_err(|e| e.to_string())
}

impl<'a> Frontend<'a> {
    /// `Frontend.draw_viewport`.
    pub(super) fn draw_viewport(&mut self, vp: &Value) -> R<()> {
        if int(&vp["attribs"], "status", 0) < 1 {
            return Ok(());
        }
        if !super::content::is_top_view(vp) {
            return Ok(()); // "Cannot render non top-view viewports"
        }
        self.pipeline_draw_viewport(vp)
    }

    fn pipeline_draw_viewport(&mut self, vp: &Value) -> R<()> {
        if vp["no_doc"].as_bool() == Some(true) {
            return Ok(());
        }
        let a = &vp["attribs"];
        let limits = match vp_limits(a) {
            Ok(l) => l,
            Err(e) if e == "ValueError" => return Ok(()),
            Err(e) => return Err(e),
        };
        if !self.enter_viewport(vp)? {
            return Ok(());
        }
        let saved = if vp["vp_layers"].is_object() {
            Some(std::mem::replace(&mut self.layers, parse_layers(&vp["vp_layers"])))
        } else {
            None
        };
        let result = self.filter_vp_entities(limits).and_then(|ents| self.draw_entities(&ents, true, false));
        if let Some(layers) = saved {
            self.layers = layers;
        }
        result?;
        self.exit_viewport();
        Ok(())
    }

    fn enter_viewport(&mut self, vp: &Value) -> R<bool> {
        let a = &vp["attribs"];
        self.vp.scale = vp_scale(a);
        let m = vp_matrix(a);
        let path = match vp.get("clip_path").filter(|c| !c.is_null()) {
            Some(j) => path_from_json(j).map_err(|e| e.to_string())?,
            None => clipping_rect_path(a)?,
        };
        if path.len() == 0 {
            return Ok(false);
        }
        let mut vertices = path.control_vertices();
        if path.has_curves() && vp["paper_layout"].as_bool() == Some(true) {
            let units = int(vp, "plot_paper_units", DEFAULT_PAPER_UNITS);
            let max_sagitta = if units == PAPER_UNITS_INCHES { SAGITTA_INCHES } else { SAGITTA_DEFAULT };
            vertices = path.flattening(max_sagitta, FLATTEN_SEGMENTS).map_err(|e| e.to_string())?;
        }
        let verts: Vec<P2> = vertices.into_iter().map(xy).collect();
        let shape = ClippingShape::best(&verts).map_err(shape_err)?;
        self.portal.push(shape, Some(m));
        Ok(true)
    }

    fn exit_viewport(&mut self) {
        self.portal.pop();
        self.vp.scale = 1.0;
    }

    /// `1 / max(current_vp_scale, 0.0001)`: linetype patterns look equal in all viewports.
    pub(super) fn vp_ltype_scale(&self) -> f64 {
        1.0 / self.vp.scale.max(VP_MIN_SCALE)
    }

    /// `filter_vp_entities(msp, limits, bbox_cache)`.
    fn filter_vp_entities(&self, limits: [f64; 4]) -> R<Vec<Value>> {
        if !self.vp.use_bbox_cache {
            return Ok(self.vp.msp_entities.clone());
        }
        let [min_x, min_y, max_x, max_y] = limits;
        let mut out = vec![];
        for e in &self.vp.msp_entities {
            let r = extents::run(&json!({"id": 0, "ty": "extents", "fast": true, "entities": [e], "blocks": self.blocks}));
            let v = &r["value"];
            if let Some(err) = v.get("error") {
                return Err(err.as_str().unwrap_or("Error").to_string());
            }
            let b = &v["ok"];
            if b.is_null() {
                out.push(e.clone());
                continue;
            }
            let (lo, hi) = (&b[0], &b[1]);
            let f = |v: &Value| v.as_f64().unwrap_or(0.0);
            if min_x >= f(&hi[0]) || max_x <= f(&lo[0]) || min_y >= f(&hi[1]) || max_y <= f(&lo[1]) {
                continue;
            }
            out.push(e.clone());
        }
        Ok(out)
    }
}
