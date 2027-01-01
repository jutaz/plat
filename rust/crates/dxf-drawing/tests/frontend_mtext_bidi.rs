use dxf_drawing::backend::{BackendInterface, BackendProps, ImageData};
use dxf_drawing::frontend::Frontend;
use dxf_shapes::npshapes::{Path2d, Points2d, P2};
use serde_json::{json, Value};
use std::fs;

fn j2(p: P2) -> Value { json!([p.0, p.1]) }
fn j2s(v: &[P2]) -> Value { Value::Array(v.iter().map(|p| j2(*p)).collect()) }
fn jprops(p: &BackendProps) -> Value { json!([p.color, p.lineweight, p.layer, p.pen, p.handle]) }
fn jpath(p: &Path2d) -> Value { json!({"v": j2s(&p.v), "c": p.c}) }

struct Collector { out: Vec<Value>, path_backend: bool }
const FLATTEN_DISTANCE: f64 = dxf_drawing::frontend::MAX_FLATTENING_DISTANCE;
const FLATTEN_SEGMENTS: i64 = 4;

impl BackendInterface for Collector {
    fn configure(&mut self, _config: &Value) {}
    fn set_background(&mut self, color: &str) { self.out.push(json!(["bgcolor", color])); }
    fn draw_point(&mut self, pos: P2, p: &BackendProps) { self.out.push(json!(["point", j2(pos), jprops(p)])); }
    fn draw_line(&mut self, s: P2, e: P2, p: &BackendProps) { self.out.push(json!(["line", j2(s), j2(e), jprops(p)])); }
    fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &BackendProps) {
        let l: Vec<Value> = lines.iter().map(|(a, b)| json!([j2(*a), j2(*b)])).collect();
        self.out.push(json!(["solid_lines", l, jprops(p)]));
    }
    fn draw_path(&mut self, path: &Path2d, p: &BackendProps) {
        if self.path_backend { self.out.push(json!(["path", jpath(path), jprops(p)])); return; }
        if path.len() == 0 { return; }
        let v = path.flattening(FLATTEN_DISTANCE, FLATTEN_SEGMENTS).unwrap_or_default();
        for w in v.windows(2) { self.draw_line(w[0], w[1], p); }
    }
    fn draw_filled_paths(&mut self, paths: &[Path2d], p: &BackendProps) {
        if self.path_backend { let l: Vec<Value> = paths.iter().map(jpath).collect(); self.out.push(json!(["filled_path", l, jprops(p)])); return; }
        for path in paths {
            let v = path.flattening(FLATTEN_DISTANCE, FLATTEN_SEGMENTS).unwrap_or_default();
            self.draw_filled_polygon(&Points2d { v }, p);
        }
    }
    fn draw_filled_polygon(&mut self, points: &Points2d, p: &BackendProps) { self.out.push(json!(["filled_polygon", j2s(&points.v), jprops(p)])); }
    fn draw_image(&mut self, _image: &ImageData, _p: &BackendProps) {}
    fn finalize(&mut self) {}
}

fn run_case(case: &Value) -> Value {
    let scene = &case["scene"];
    let mut c = Collector { out: vec![], path_backend: scene["path_backend"].as_bool().unwrap_or(false) };
    let ents = case["entities"].as_array().cloned().unwrap_or_default();
    let (res, depth) = {
        let mut fe = Frontend::new(scene, &mut c);
        let res = if scene["layout"].as_bool().unwrap_or(true) { fe.draw_layout(&ents) } else { fe.draw_entities(&ents, true, true) };
        (res, fe.stack_depth())
    };
    match res {
        Ok(()) => json!({"records": c.out, "depth": depth}),
        Err(e) => json!({"error": e}),
    }
}

fn norm_line(rec: &Value) -> Value {
    // drop z=0.0 from python oracle points for comparison
    if let Some(arr) = rec.as_array() {
        if arr.first().and_then(|v| v.as_str()) == Some("line") && arr.len() >= 4 {
            let mut out = arr.clone();
            for idx in 1..=2 {
                if let Some(pt) = out[idx].as_array() {
                    if pt.len() == 3 && pt[2].as_f64() == Some(0.0) {
                        out[idx] = json!([pt[0], pt[1]]);
                    }
                }
            }
            return Value::Array(out);
        }
    }
    rec.clone()
}

fn load_json(path: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

#[test]
fn valid_control_rtl_underline_placement_matches_python_oracle() {
    // Case from .scratch/item205_bidi_audit (valid_control:basic)
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let case = load_json(root.join(".scratch/item205_bidi_audit/valid_control__basic.case.json").to_str().unwrap());
    let expected = load_json(root.join(".scratch/item205_bidi_audit/valid_control__basic.python.json").to_str().unwrap());
    let got = run_case(&case);
    assert!(got.get("error").is_none(), "frontend error: {}", got);
    let got_recs = got["records"].as_array().unwrap();
    let exp_recs = expected["records"].as_array().unwrap();
    let got_norm: Vec<Value> = got_recs.iter().map(norm_line).collect();
    let exp_norm: Vec<Value> = exp_recs.iter().map(norm_line).collect();
    assert_eq!(got_norm.len(), exp_norm.len(), "record count");
    for (i, (g, e)) in got_norm.iter().zip(exp_norm.iter()).enumerate() {
        assert_eq!(g, e, "record {i} differs");
    }
}
