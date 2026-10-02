//! Fixture runner for `dxf_drawing::frontend`. Cases: `{"id", "scene", "entities"}`;
//! value `{"records", "depth"}` or `{"error": <PythonExcName>}`.

use dxf_drawing::backend::{BackendInterface, BackendProps, ImageData};
use dxf_drawing::frontend::Frontend;
use dxf_drawing::gfxproxy::DxfGraphicProxy;
use dxf_shapes::npshapes::{Path2d, Points2d, P2};
use serde_json::{json, Value};
use std::fs;

fn j2(p: P2) -> Value {
    json!([p.0, p.1])
}

fn j2s(v: &[P2]) -> Value {
    Value::Array(v.iter().map(|p| j2(*p)).collect())
}

fn jprops(p: &BackendProps) -> Value {
    json!([p.color, p.lineweight, p.layer, p.pen, p.handle])
}

fn jpath(p: &Path2d) -> Value {
    json!({"v": j2s(&p.v), "c": p.c})
}

/// `path_backend` mirrors a `PathBackend` (native paths) vs. `BasicBackend`
/// (paths flattened into lines/polygons).
struct Collector {
    out: Vec<Value>,
    path_backend: bool,
}

const FLATTEN_DISTANCE: f64 = dxf_drawing::frontend::MAX_FLATTENING_DISTANCE;
const FLATTEN_SEGMENTS: i64 = 4;

impl BackendInterface for Collector {
    fn configure(&mut self, _config: &Value) {}
    fn set_background(&mut self, color: &str) {
        self.out.push(json!(["bgcolor", color]));
    }
    fn draw_point(&mut self, pos: P2, p: &BackendProps) {
        self.out.push(json!(["point", j2(pos), jprops(p)]));
    }
    fn draw_line(&mut self, s: P2, e: P2, p: &BackendProps) {
        self.out.push(json!(["line", j2(s), j2(e), jprops(p)]));
    }
    fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &BackendProps) {
        let l: Vec<Value> = lines.iter().map(|(a, b)| json!([j2(*a), j2(*b)])).collect();
        self.out.push(json!(["solid_lines", l, jprops(p)]));
    }
    fn draw_path(&mut self, path: &Path2d, p: &BackendProps) {
        if self.path_backend {
            self.out.push(json!(["path", jpath(path), jprops(p)]));
            return;
        }
        if path.len() == 0 {
            return;
        }
        let v = path.flattening(FLATTEN_DISTANCE, FLATTEN_SEGMENTS).unwrap_or_default();
        for w in v.windows(2) {
            self.draw_line(w[0], w[1], p);
        }
    }
    fn draw_filled_paths(&mut self, paths: &[Path2d], p: &BackendProps) {
        if self.path_backend {
            let l: Vec<Value> = paths.iter().map(jpath).collect();
            self.out.push(json!(["filled_path", l, jprops(p)]));
            return;
        }
        for path in paths {
            let v = path.flattening(FLATTEN_DISTANCE, FLATTEN_SEGMENTS).unwrap_or_default();
            self.draw_filled_polygon(&Points2d { v }, p);
        }
    }
    fn draw_filled_polygon(&mut self, points: &Points2d, p: &BackendProps) {
        self.out.push(json!(["filled_polygon", j2s(&points.v), jprops(p)]));
    }
    fn draw_image(&mut self, _image: &ImageData, _p: &BackendProps) {}
    fn finalize(&mut self) {}
}

fn run_proxy_case(case: &Value) -> Value {
    let hex = case["data"].as_str().unwrap_or("");
    let data: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or(0)).collect();
    let version = case["dxfversion"].as_str().unwrap_or("AC1015");
    match DxfGraphicProxy::virtual_entities_from_proxy_graphic(&data, version) {
        Ok(v) => json!({"entities": v}),
        Err(e) => json!({"error": e}),
    }
}

fn run_case(case: &Value) -> Value {
    if case["fn"] == "proxy_virtual" {
        return run_proxy_case(case);
    }
    let scene = &case["scene"];
    let mut c = Collector { out: vec![], path_backend: scene["path_backend"].as_bool().unwrap_or(false) };
    let ents = case["entities"].as_array().cloned().unwrap_or_default();
    let (res, depth, counts) = {
        let mut fe = Frontend::new(scene, &mut c);
        let res = if scene["layout"].as_bool().unwrap_or(true) {
            fe.draw_layout(&ents)
        } else {
            fe.draw_entities(&ents, true, true)
        };
        (res, fe.stack_depth(), fe.clip_counts())
    };
    match res {
        Ok(()) if scene["count_clips"].as_bool() == Some(true) => {
            json!({"records": c.out, "depth": depth, "pushes": counts.0, "pops": counts.1})
        }
        Ok(()) => json!({"records": c.out, "depth": depth}),
        Err(e) => json!({"error": e}),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).unwrap()).unwrap();
    let results: Vec<Value> = input["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| json!({"id": c["id"], "value": run_case(c)}))
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).unwrap();
}
