//! Content drawing of `drawing/frontend.py` for ATTRIB/ATTDEF (+ INSERT attribs),
//! WIPEOUT, IMAGE (without a loaded raster image), MPOLYGON and VIEWPORT ordering.
//!
//! Scene extras: `config.image_policy` ("DISPLAY" default), `default_font` (the
//! font file the oracle's `font_manager.get_font_face("")` resolves to) and per
//! entity spec: IMAGE/WIPEOUT `boundary_path` + `image_def_filename`, MPOLYGON
//! `gradient`, ATTRIB `virtual_mtext` (`BaseAttrib.virtual_mtext_entity()`) and
//! INSERT `attrib_handles` / `attrib_virtual_mtext`.

use super::*;

const IMAGE_SHOW_IMAGE: i64 = 1;
const IMAGE_CAP_HEIGHT: f64 = 20.0;
const IMAGE_NO_FILENAME: &str = "<no filename>";
const IMAGE_FILENAME_WIDTH_RATIO: f64 = 0.75;
const VIEWPORT_ACTIVE: i64 = 1;
const SOLID_PATTERN_NAME: &str = "SOLID";
const VIEWPORT_NO_VIEW_DIRECTION: f64 = 0.0;

pub(super) struct ContentCfg {
    image_policy: String,
    default_font: Option<String>,
}

impl ContentCfg {
    pub(super) fn from_scene(scene: &Value) -> Self {
        ContentCfg {
            image_policy: text(&scene["config"], "image_policy", "DISPLAY").to_string(),
            default_font: scene["default_font"].as_str().map(String::from),
        }
    }
}

fn close(a: P2, b: P2) -> bool {
    v3_of_p2(a).isclose(v3_of_p2(b), 1e-9, 1e-12)
}

/// `ImageBase.pixel_boundary_path()`.
fn pixel_boundary_path(spec: &Value) -> R<Vec<P2>> {
    let mut path: Vec<P2> = spec["boundary_path"].as_array().into_iter().flatten().map(p2_of).collect();
    if path.len() == 2 {
        let (p0, p1) = (path[0], path[1]);
        path = vec![p0, (p1.0, p0.1), p1, (p0.0, p1.1)];
    }
    let first = *path.first().ok_or("IndexError")?;
    if !close(first, path[path.len() - 1]) {
        path.push(first);
    }
    Ok(path)
}

/// `ImageBase.boundary_path_wcs()`.
fn boundary_path_wcs(spec: &Value) -> R<Vec<Vec3>> {
    let a = &spec["attribs"];
    let u = vattr(a, "u_pixel", Vec3::new());
    let v = vattr(a, "v_pixel", Vec3::new());
    let origin = vattr(a, "insert", Vec3::new()).add(u.mul(0.5).sub(v.mul(0.5)));
    let height = a["image_size"].get(1).and_then(Value::as_f64).unwrap_or(1.0);
    Ok(pixel_boundary_path(spec)?.into_iter().map(|p| origin.add(u.mul(p.0)).add(v.mul(height - p.1))).collect())
}

fn viewport_status(spec: &Value) -> i64 {
    int(&spec["attribs"], "status", 0)
}

fn is_top_view(spec: &Value) -> bool {
    let d = vattr(&spec["attribs"], "view_direction_vector", z_axis());
    let mag = d.magnitude();
    let dir = if mag == VIEWPORT_NO_VIEW_DIRECTION { z_axis() } else { d.mul(1.0 / mag) };
    dir.isclose(z_axis(), 1e-9, 1e-12)
}

impl<'a> Frontend<'a> {
    /// `Frontend.resolve_aci_color` (`RenderContext.resolve_aci_color`).
    fn resolve_aci_color(&self, aci: i64, layer: &str) -> String {
        match aci {
            BYLAYER => {
                let lp = self.layer_of(&layer.to_lowercase());
                if lp.aci7 {
                    self.fg.clone()
                } else {
                    lp.color.clone()
                }
            }
            BYBLOCK => self.block_props().map_or_else(|| self.fg.clone(), |b| b.color.clone()),
            7 => self.fg.clone(),
            1..=255 => {
                let c = aci2rgb(aci).unwrap_or([0, 0, 0]);
                rgb_to_hex([c[0] as i64, c[1] as i64, c[2] as i64])
            }
            _ => self.fg.clone(),
        }
    }

    pub(super) fn font_from_file(&mut self, file: &str) -> R<Font> {
        let face = self.font_manager.resolve_font_face(file, "tsl").map_err(|_| NOT_PORTED.to_string())?;
        match self.font_manager.make_font(&face.filename, 1.0, 1.0).map_err(String::from)? {
            Font::TrueType(_) => Err(NOT_PORTED.to_string()),
            f => Ok(f),
        }
    }

    /// `pipeline.default_font_face`: only a stroke font handed over by the scene is
    /// supported, the oracle's default is a TrueType font.
    fn default_font(&mut self) -> R<Font> {
        let file = self.content.default_font.clone().ok_or_else(|| NOT_PORTED.to_string())?;
        self.font_from_file(&file)
    }

    pub(super) fn draw_attrib_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        if num(&spec["attribs"], "height", 2.5) < MIN_CAP_HEIGHT {
            return Ok(());
        }
        match spec.get("virtual_mtext").filter(|m| !m.is_null()) {
            Some(mtext) => self.draw_mtext_entity(mtext, p),
            None => self.draw_text_entity(spec, p),
        }
    }

    /// `draw_entities(insert.attribs)`, drawn after the block content (#1321).
    pub(super) fn draw_insert_attribs(&mut self, spec: &Value) -> R<()> {
        let handles = spec["attrib_handles"].as_array();
        let mtexts = spec["attrib_virtual_mtext"].as_array();
        for (i, attribs) in spec["attrib_entities"].as_array().into_iter().flatten().enumerate() {
            let mut attrib = json!({"type": "ATTRIB", "attribs": attribs});
            if let Some(m) = mtexts.and_then(|m| m.get(i)).filter(|m| !m.is_null()) {
                attrib["virtual_mtext"] = m.clone();
            }
            let handle = handles.and_then(|h| h.get(i)).and_then(Value::as_str);
            if let Some(h) = handle {
                attrib["handle"] = json!(h);
            }
            self.draw_entities(std::slice::from_ref(&attrib), handle.is_some(), false)?;
        }
        Ok(())
    }

    pub(super) fn draw_wipeout_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let points: Vec<P2> = boundary_path_wcs(spec)?.into_iter().map(xy).collect();
        let mut props = p.clone();
        props.color = self.bg.clone();
        self.p_polygon(points, &props)
    }

    pub(super) fn draw_image_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let policy = self.content.image_policy.clone();
        match policy.as_str() {
            "DISPLAY" | "RECT" | "MISSING" => {}
            "PROXY" | "IGNORE" => return Ok(()),
            _ => return Err("ValueError".to_string()),
        }
        let a = &spec["attribs"];
        let rect_only = policy == "RECT" || int(a, "flags", 3) & IMAGE_SHOW_IMAGE == 0;
        // `ctx.document_dir` is None for documents without a filename: never loaded
        if !rect_only {
            self.draw_image_filename(spec, p)?;
        }
        let points: Vec<P2> = boundary_path_wcs(spec)?.into_iter().map(xy).collect();
        let lines: Vec<(P2, P2)> = points.iter().copied().zip(points.iter().copied().skip(1)).collect();
        self.p_solid_lines(lines, p);
        Ok(())
    }

    fn draw_image_filename(&mut self, spec: &Value, p: &Props) -> R<()> {
        let filename = text(spec, "image_def_filename", "");
        let label = if filename.trim_matches(py_isspace).is_empty() { IMAGE_NO_FILENAME } else { filename };
        let font = self.default_font()?;
        let text_width = font_width(&font, label, IMAGE_CAP_HEIGHT)?;
        if text_width == 0.0 {
            return Err("ZeroDivisionError".to_string());
        }
        let a = &spec["attribs"];
        let (size_x, size_y) = (a["image_size"][0].as_f64().unwrap_or(1.0), a["image_size"][1].as_f64().unwrap_or(1.0));
        let desired_width = size_x * IMAGE_FILENAME_WIDTH_RATIO;
        let scale = desired_width / text_width;
        let translate = Matrix44::translate((size_x - desired_width) / 2.0, (size_y - IMAGE_CAP_HEIGHT * scale) / 2.0, 0.0);
        let u = vattr(a, "u_pixel", Vec3::new());
        let v = vattr(a, "v_pixel", Vec3::new());
        let insert = vattr(a, "insert", Vec3::new());
        let wcs = Matrix44::from_rows([
            [u.x, u.y, u.z, 0.0],
            [v.x, v.y, v.z, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [insert.x, insert.y, insert.z, 1.0],
        ]);
        let m = Matrix44::scale(scale, None, None).mul(translate).mul(wcs);
        self.pipeline_draw_text(label, &m, p, IMAGE_CAP_HEIGHT, &font, false)
    }

    pub(super) fn draw_mpolygon_entity(&mut self, spec: &Value, p: &Props) -> R<()> {
        let a = &spec["attribs"];
        let ocs = Ocs::new(vattr(a, "extrusion", z_axis()));
        let elevation = vattr(a, "elevation", Vec3::new()).z;
        let offset = vattr(a, "offset_vector", Vec3::new());
        let mut loops: Vec<Path> = vec![];
        for boundary in &hatch_boundaries(spec)? {
            let path = from_hatch_boundary_path(boundary, Some(&ocs), elevation, offset).map_err(|e| e.to_string())?;
            for mut sub in path.sub_paths() {
                if sub.len() > 0 {
                    sub.close();
                    loops.push(sub);
                }
            }
        }
        let mut props = p.clone();
        let line_color = p.color.clone();
        let pattern_name = text(a, "pattern_name", "").to_uppercase();
        if int(a, "solid_fill", 0) != 0 {
            let gradient = spec.get("gradient").filter(|g| !g.is_null());
            props.color = match gradient.filter(|g| int(g, "number_of_colors", 0) > 0) {
                Some(g) => {
                    let c = &g["color1"];
                    rgb_to_hex([c[0].as_i64().unwrap_or(0), c[1].as_i64().unwrap_or(0), c[2].as_i64().unwrap_or(0)])
                }
                None => self.resolve_aci_color(int(a, "fill_color", BYLAYER), &p.layer),
            };
            self.mpolygon_solid_fill(&loops, &props)?;
        } else if !pattern_name.is_empty() && pattern_name != SOLID_PATTERN_NAME {
            let lines = pattern_lines(spec);
            if !lines.is_empty() {
                let hpaths: Vec<HPath> = loops.iter().map(to_hpath).collect();
                if self.draw_pattern_lines(a, &lines, &hpaths, &props)?.is_none() {
                    self.mpolygon_solid_fill(&loops, &props)?;
                }
                // the oracle clears the pattern of the shared properties object
                props.lt_pattern = vec![];
            }
        }
        props.color = line_color;
        for l in &loops {
            self.p_path(to_path2d(l), &props)?;
        }
        Ok(())
    }

    fn mpolygon_solid_fill(&mut self, loops: &[Path], props: &Props) -> R<()> {
        if loops.is_empty() {
            return Ok(());
        }
        self.p_filled_paths(loops.iter().map(to_path2d).collect(), props)
    }

    /// `_draw_viewports`: sort by status, drop invisible and the active viewport.
    pub(super) fn draw_viewports(&mut self, mut viewports: Vec<&Value>) -> R<()> {
        viewports.sort_by_key(|vp| viewport_status(vp));
        viewports.retain(|vp| viewport_status(vp) > 0);
        if viewports.first().is_some_and(|vp| viewport_status(vp) == VIEWPORT_ACTIVE) {
            viewports.remove(0);
        }
        for vp in viewports {
            if !is_top_view(vp) {
                continue; // "Cannot render non top-view viewports"
            }
            return Err(NOT_PORTED.to_string());
        }
        Ok(())
    }
}
