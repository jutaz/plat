use dxf_drawing::backend::{BackendInterface, BackendProps, ImageData};
use dxf_drawing::frontend::Frontend;
use dxf_shapes::npshapes::{Path2d, Points2d, P2};
use serde_json::{json, Value};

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

fn load_json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn valid_control_rtl_underline_placement_matches_python_oracle() {
    // Case and Python oracle embedded from valid_control:basic (item205 bidi audit).
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut case = load_json(CASE_JSON);
    case["scene"]["font_dirs"] = json!([root.join("fonts/strokefonts").to_string_lossy().to_string()]);
    let expected = load_json(EXPECTED_JSON);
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


const CASE_JSON: &str = r##"{"id": "valid_control:basic", "scene": {"layout": true, "path_backend": false, "config": {"pdmode": 0, "pdsize": 0.0, "show_defpoints": false}, "layers": {"0": {"color": "#ffffff", "pen": 7, "lineweight": 0.25, "visible": true, "linetype_name": "CONTINUOUS", "linetype_pattern": [], "aci7": true}, "defpoints": {"color": "#ffffff", "pen": 7, "lineweight": 0.25, "visible": true, "linetype_name": "CONTINUOUS", "linetype_pattern": [], "aci7": true}}, "patterns": {"BYBLOCK": [], "BYLAYER": [], "CONTINUOUS": [], "CENTER": [3.175, 0.635, 0.635, 0.635], "CENTERX2": [6.35, 0.635, 1.27, 0.635], "CENTER2": [1.587, 0.318, 0.318, 0.318], "DASHED": [1.27, 0.254], "DASHEDX2": [2.54, 0.508], "DASHED2": [0.635, 0.127], "PHANTOM": [3.175, 0.635, 0.635, 0.635, 0.635, 0.635], "PHANTOMX2": [6.35, 0.635, 1.27, 0.635, 1.27, 0.635], "PHANTOM2": [1.587, 0.318, 0.318, 0.318, 0.318, 0.318], "DASHDOT": [2.54, 0.508, 0.0, 0.508], "DASHDOTX2": [5.08, 0.508, 0.0, 0.508], "DASHDOT2": [1.27, 0.254, 0.0, 0.254], "DOT": [0.0, 0.508], "DOTX2": [0.0, 1.016], "DOT2": [0.0, 0.254], "DIVIDE": [2.54, 0.508, 0.0, 0.508, 0.0, 0.508], "DIVIDEX2": [5.08, 0.508, 0.0, 0.508, 0.0, 0.508], "DIVIDE2": [1.27, 0.254, 0.0, 0.254, 0.0, 0.254]}, "ltscale": 1.0, "fg": "#ffffff", "bg": "#212830", "xclipframe": 1, "blocks": {}, "overrides": [], "exclude": [], "font_dirs": ["fonts/strokefonts"], "styles": {"ISO": {"font": "iso3098.lff", "width": 1.0, "oblique": 0.0}, "WIDE": {"font": "iso3098.lff", "width": 0.8, "oblique": 0.0}}}, "entities": [{"type": "MTEXT", "text": "שלום \\Lעולם\\l סוף", "attribs": {"insert": [0.0, 0.0, 0.0], "char_height": 2.5, "width": 50.0, "defined_height": 0.0, "attachment_point": 1, "style": "WIDE", "line_spacing_factor": 1.0, "line_spacing_style": 1, "rotation": 0.0, "extrusion": [0.0, 0.0, 1.0], "layer": "0", "color": 256, "bg_fill": 0, "box_fill_scale": 1.5}, "handle": "8C"}]}"##;

const EXPECTED_JSON: &str = r##"{"records": [["bgcolor", "#212830"], ["line", [0.5005714285714286, -2.142857142857143, 0.0], [1.8559999999999999, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [1.8559999999999999, -2.142857142857143, 0.0], [1.8559999999999999, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [1.8559999999999999, 0.35714285714285676, 0.0], [0.5005714285714286, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [0.5005714285714286, 0.35714285714285676, 0.0], [0.5005714285714286, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [0.5005714285714286, -2.142857142857143, 0.0], [1.6434285714285715, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [2.3565714285714288, -2.142857142857143, 0.0], [3.7119999999999997, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [3.7119999999999997, -2.142857142857143, 0.0], [3.7119999999999997, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [3.7119999999999997, 0.35714285714285676, 0.0], [2.3565714285714288, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [2.3565714285714288, 0.35714285714285676, 0.0], [2.3565714285714288, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [2.3565714285714288, -2.142857142857143, 0.0], [3.499428571428571, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [4.212571428571429, -2.142857142857143, 0.0], [5.568, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [5.568, -2.142857142857143, 0.0], [5.568, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [5.568, 0.35714285714285676, 0.0], [4.212571428571429, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [4.212571428571429, 0.35714285714285676, 0.0], [4.212571428571429, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [4.212571428571429, -2.142857142857143, 0.0], [5.355428571428572, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [7.611428571428571, -2.142857142857143, 0.0], [8.966857142857142, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [8.966857142857142, -2.142857142857143, 0.0], [8.966857142857142, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [8.966857142857142, 0.35714285714285676, 0.0], [7.611428571428571, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [7.611428571428571, 0.35714285714285676, 0.0], [7.611428571428571, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [7.611428571428571, -2.142857142857143, 0.0], [8.754285714285714, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [9.46742857142857, -2.142857142857143, 0.0], [10.822857142857142, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [10.822857142857142, -2.142857142857143, 0.0], [10.822857142857142, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [10.822857142857142, 0.35714285714285676, 0.0], [9.46742857142857, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [9.46742857142857, 0.35714285714285676, 0.0], [9.46742857142857, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [9.46742857142857, -2.142857142857143, 0.0], [10.610285714285713, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [11.323428571428572, -2.142857142857143, 0.0], [12.678857142857142, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [12.678857142857142, -2.142857142857143, 0.0], [12.678857142857142, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [12.678857142857142, 0.35714285714285676, 0.0], [11.323428571428572, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [11.323428571428572, 0.35714285714285676, 0.0], [11.323428571428572, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [11.323428571428572, -2.142857142857143, 0.0], [12.466285714285714, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [13.17942857142857, -2.142857142857143, 0.0], [14.534857142857142, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [14.534857142857142, -2.142857142857143, 0.0], [14.534857142857142, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [14.534857142857142, 0.35714285714285676, 0.0], [13.17942857142857, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [13.17942857142857, 0.35714285714285676, 0.0], [13.17942857142857, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [13.17942857142857, -2.142857142857143, 0.0], [14.322285714285712, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [16.578285714285716, -2.142857142857143, 0.0], [17.933714285714288, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [17.933714285714288, -2.142857142857143, 0.0], [17.933714285714288, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [17.933714285714288, 0.35714285714285676, 0.0], [16.578285714285716, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [16.578285714285716, 0.35714285714285676, 0.0], [16.578285714285716, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [16.578285714285716, -2.142857142857143, 0.0], [17.72114285714286, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [18.434285714285714, -2.142857142857143, 0.0], [19.789714285714286, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [19.789714285714286, -2.142857142857143, 0.0], [19.789714285714286, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [19.789714285714286, 0.35714285714285676, 0.0], [18.434285714285714, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [18.434285714285714, 0.35714285714285676, 0.0], [18.434285714285714, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [18.434285714285714, -2.142857142857143, 0.0], [19.577142857142857, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [20.290285714285716, -2.142857142857143, 0.0], [21.645714285714284, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [21.645714285714284, -2.142857142857143, 0.0], [21.645714285714284, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [21.645714285714284, 0.35714285714285676, 0.0], [20.290285714285716, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [20.290285714285716, 0.35714285714285676, 0.0], [20.290285714285716, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [20.290285714285716, -2.142857142857143, 0.0], [21.433142857142858, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [22.146285714285714, -2.142857142857143, 0.0], [23.501714285714286, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [23.501714285714286, -2.142857142857143, 0.0], [23.501714285714286, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [23.501714285714286, 0.35714285714285676, 0.0], [22.146285714285714, 0.35714285714285676, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [22.146285714285714, 0.35714285714285676, 0.0], [22.146285714285714, -2.142857142857143, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [22.146285714285714, -2.142857142857143, 0.0], [23.289142857142856, -1.4285714285714286, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]], ["line", [5.568, -3.0, 0.0], [14.534857142857142, -3.0, 0.0], ["#ffffff", 0.25, "0", 7, "8C"]]], "depth": 0}"##;
