//! Regression: mtxpl explode must emit bidi-reordered TEXT entities for adjacent
//! Hebrew words and mixed-control MTEXT, matching upstream Python mtxpl order
//! and placement. Evidence: .scratch/item205-replay-8602/raw/ (original four IDs).

use dxf_addons4::mtxpl;
use serde_json::{json, Value};
use std::path::PathBuf;

fn repo_font() -> String {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo = manifest
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .expect("repo root");
    let font = repo.join("fonts/dejavu-fonts-ttf-2.37/ttf/DejaVuSansCondensed.ttf");
    assert!(font.exists(), "bundled DejaVuSansCondensed.ttf missing: {}", font.display());
    font.to_string_lossy().to_string()
}

fn spec(content: &str, font_path: &str) -> Value {
    json!({
        "content": content,
        "char_height": 1.0,
        "width": 20.0,
        "attachment_point": 1,
        "insert": [0.0, 0.0, 0.0],
        "font_face": {
            "family": "DejaVu Sans Condensed",
            "style": "Regular",
            "weight": 400
        },
        "style_width": 1.0,
        "style_oblique": 0.0,
        "ttf": {
            "word": "DejaVuSansCondensed.ttf",
            "style": "DejaVuSansCondensed.ttf",
            "paths": {
                "DejaVuSansCondensed.ttf": font_path
            }
        }
    })
}

fn emit(result: &Value) -> Vec<(String, [f64; 3], [f64; 3])> {
    let entities = result["entities"].as_array().expect("entities array");
    entities
        .iter()
        .map(|e| {
            assert_eq!(e["type"].as_str(), Some("TEXT"));
            let d = &e["dxf"];
            let text = d["text"].as_str().expect("text").to_string();
            let ins = d["insert"].as_array().expect("insert");
            let ap = d["align_point"].as_array().expect("align_point");
            let insert = [
                ins[0].as_f64().unwrap(),
                ins[1].as_f64().unwrap(),
                ins[2].as_f64().unwrap(),
            ];
            let align = [
                ap[0].as_f64().unwrap(),
                ap[1].as_f64().unwrap(),
                ap[2].as_f64().unwrap(),
            ];
            (text, insert, align)
        })
        .collect()
}

fn assert_close(actual: f64, expected: f64, label: &str) {
    let tol = 1e-9;
    assert!(
        (actual - expected).abs() <= tol,
        "{label}: actual {actual} != expected {expected} (tol {tol})"
    );
}

fn assert_case(content: &str, expected: &[(&str, [f64; 3])], font_path: &str) {
    let result = mtxpl::explode(&spec(content, font_path)).expect("explode ok");
    let got = emit(&result);
    assert_eq!(got.len(), expected.len(), "entity count for {content:?}");
    for (i, ((text, insert, align), (exp_text, exp_pos))) in got.iter().zip(expected.iter()).enumerate() {
        assert_eq!(text, exp_text, "text order mismatch at index {i} for {content:?}");
        for k in 0..3 {
            assert_close(insert[k], exp_pos[k], &format!("{content:?} idx{i} insert[{k}]"));
            assert_close(align[k], exp_pos[k], &format!("{content:?} idx{i} align_point[{k}]"));
        }
    }
}

#[test]
fn mtxpl_explode_bidi_order_and_placement_match_upstream_four_ids() {
    let font = repo_font();

    // control_mixed: separated RTL runs, no L2 visual reorder expected.
    assert_case(
        "שלום ABC עולם",
        &[
            ("שלום", [0.0, -1.0, 0.0]),
            ("ABC", [3.1225720026791692, -1.0, 0.0]),
            ("עולם", [6.066979236436705, -1.0, 0.0]),
        ],
        &font,
    );

    // adjacent_rtl_words: adjacent Hebrew words must reorder as a single RTL run.
    assert_case(
        "שלום עולם",
        &[
            ("עולם", [0.0, -1.0, 0.0]),
            ("שלום", [3.0207635632953784, -1.0, 0.0]),
        ],
        &font,
    );

    // mixed_adjacent_rtl: adjacent Hebrew words inside LTR text reorder within run.
    assert_case(
        "ABC שלום עולם DEF",
        &[
            ("ABC", [0.0, -1.0, 0.0]),
            ("עולם", [2.944407233757535, -1.0, 0.0]),
            ("שלום", [5.965170797052914, -1.0, 0.0]),
            ("DEF", [9.087742799732084, -1.0, 0.0]),
        ],
        &font,
    );

    // ltr_only: pure LTR, no reorder.
    assert_case(
        "ABC DEF",
        &[
            ("ABC", [0.0, -1.0, 0.0]),
            ("DEF", [2.944407233757535, -1.0, 0.0]),
        ],
        &font,
    );
}

fn mono_spec(content: &str) -> Value {
    json!({
        "content": content,
        "char_height": 1.0,
        "width": 20.0,
        "attachment_point": 1,
        "insert": [0.0, 0.0, 0.0],
        "font_face": {"family": "Test", "style": "Regular", "weight": 400},
        "style_width": 1.0,
        "style_oblique": 0.0
    })
}

#[test]
fn mtxpl_decorated_rtl_boundary_space_matches_python_oracle() {
    let result = mtxpl::explode(&mono_spec("\\Lשלום\\l \\Oאב\\o")).expect("explode ok");
    let expected: Value = serde_json::from_str(EXPECTED_DECORATED_GAP_JSON).unwrap();
    assert_eq!(result, expected, "decorated gap entities differ");
}

const EXPECTED_DECORATED_GAP_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"שלום","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"אב","insert":[5.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[5.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"LINE","dxf":{"layer":"0","color":256,"start":[0.0,-1.2,0.0],"end":[5.0,-1.2,0.0],"extrusion":[0.0,0.0,1.0]}},{"type":"LINE","dxf":{"layer":"0","color":256,"start":[5.0,0.2,0.0],"end":[7.0,0.2,0.0],"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

#[test]
fn mtxpl_control_only_rtl_run_matches_python_oracle() {
    let result = mtxpl::explode(&mono_spec("אב\u{200e}גדה")).expect("explode ok");
    let expected: Value = serde_json::from_str(EXPECTED_CONTROL_SEPARATOR_JSON).unwrap();
    assert_eq!(result, expected, "control separator entities differ");
}

const EXPECTED_CONTROL_SEPARATOR_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"אב","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"גדה","insert":[2.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[2.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

#[test]
fn mtxpl_cjk_split_break_glue_matches_python_oracle() {
    for (text, width, expected_json, label) in [
        ("日本語", 20.0, EXPECTED_CJK_SPLIT_JSON, "cjk_split"),
        ("日本語、。", 20.0, EXPECTED_CJK_PUNCT_KUTEN_JSON, "cjk_punct_kuten"),
        ("「日本語」", 20.0, EXPECTED_CJK_PUNCT_KAKKO_JSON, "cjk_punct_kakko"),
        ("日本語", 2.0, EXPECTED_CJK_SPLIT_W2_JSON, "cjk_split_w2"),
        ("שלום日本語", 2.0, EXPECTED_CJK_MIXED_RTL_W2_JSON, "cjk_mixed_rtl_w2"),
        ("שלום、日本語", 3.0, EXPECTED_CJK_MIXED_RTL_PUNCT_W3_JSON, "cjk_mixed_rtl_punct_w3"),
        ("日\u{200e}本\u{2067}語\u{2069}", 2.0, EXPECTED_CJK_CONTROLS_W2_JSON, "cjk_controls_w2"),
    ] {
        let mut spec = mono_spec(text);
        spec["width"] = json!(width);
        let result = mtxpl::explode(&spec).expect("explode ok");
        let expected: Value = serde_json::from_str(expected_json).unwrap();
        assert_eq!(result, expected, "{label} entities differ");
    }
}

const EXPECTED_CJK_SPLIT_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"日","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"本","insert":[1.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[1.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"語","insert":[2.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[2.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

const EXPECTED_CJK_PUNCT_KUTEN_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"日","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"本","insert":[1.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[1.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"語、。","insert":[2.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[2.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

const EXPECTED_CJK_PUNCT_KAKKO_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"「日","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"本","insert":[2.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[2.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"語」","insert":[3.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[3.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

const EXPECTED_CJK_SPLIT_W2_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"日","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"本","insert":[1.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[1.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"語","insert":[0.0,-2.667,0.0],"halign":0,"valign":0,"align_point":[0.0,-2.667,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

const EXPECTED_CJK_MIXED_RTL_W2_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"שלום","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"日","insert":[4.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[4.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"本","insert":[0.0,-2.667,0.0],"halign":0,"valign":0,"align_point":[0.0,-2.667,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"語","insert":[1.0,-2.667,0.0],"halign":0,"valign":0,"align_point":[1.0,-2.667,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

const EXPECTED_CJK_MIXED_RTL_PUNCT_W3_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"שלום","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"、","insert":[4.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[4.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"日","insert":[0.0,-2.667,0.0],"halign":0,"valign":0,"align_point":[0.0,-2.667,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"本","insert":[1.0,-2.667,0.0],"halign":0,"valign":0,"align_point":[1.0,-2.667,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"語","insert":[2.0,-2.667,0.0],"halign":0,"valign":0,"align_point":[2.0,-2.667,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

const EXPECTED_CJK_CONTROLS_W2_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"日","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"本","insert":[0.0,-2.667,0.0],"halign":0,"valign":0,"align_point":[0.0,-2.667,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"語","insert":[1.0,-2.667,0.0],"halign":0,"valign":0,"align_point":[1.0,-2.667,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;


#[test]
fn mtxpl_middle_control_only_rtl_paragraph_matches_python_oracle() {
    let mut spec = mono_spec("שלום\\P\u{2067}\u{2069}\\P日本語");
    spec["width"] = json!(50.0);
    let result = mtxpl::explode(&spec).expect("explode ok");
    let expected: Value = serde_json::from_str(EXPECTED_MIDDLE_CONTROL_PARA_JSON).unwrap();
    assert_eq!(result, expected, "middle control-only RTL paragraph entities differ");
}

const EXPECTED_MIDDLE_CONTROL_PARA_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"שלום","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"日","insert":[0.0,-4.334,0.0],"halign":0,"valign":0,"align_point":[0.0,-4.334,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"本","insert":[1.0,-4.334,0.0],"halign":0,"valign":0,"align_point":[1.0,-4.334,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"語","insert":[2.0,-4.334,0.0],"halign":0,"valign":0,"align_point":[2.0,-4.334,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

#[test]
fn mtxpl_constructed_nonpositive_char_height_uses_dxf_fixer() {
    // add_mtext(dxfattribs={"char_height": -5.0, "width": 0.0}) applies the
    // MText char_height validator/fixer (is_greater_zero + RETURN_DEFAULT 2.5).
    let mut spec = mono_spec("שלום");
    spec["char_height"] = json!(-5.0);
    spec["width"] = json!(0.0);
    let result = mtxpl::explode(&spec).expect("explode ok");
    let expected: Value = serde_json::from_str(EXPECTED_NONPOSITIVE_CHAR_HEIGHT_JSON).unwrap();
    assert_eq!(result, expected, "nonpositive char_height entities differ");

    // Positive heights are preserved (not valid_text_height coercion).
    let mut pos = mono_spec("אב");
    pos["char_height"] = json!(0.5);
    pos["width"] = json!(0.0);
    let pos_result = mtxpl::explode(&pos).expect("explode ok");
    let pos_expected: Value = serde_json::from_str(EXPECTED_HALF_CHAR_HEIGHT_JSON).unwrap();
    assert_eq!(pos_result, pos_expected, "positive char_height entities differ");
}

const EXPECTED_NONPOSITIVE_CHAR_HEIGHT_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":2.5,"style":"MtXpl_Test","text":"שלום","insert":[0.0,-2.5,0.0],"halign":0,"valign":0,"align_point":[0.0,-2.5,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

const EXPECTED_HALF_CHAR_HEIGHT_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":0.5,"style":"MtXpl_Test","text":"אב","insert":[0.0,-0.5,0.0],"halign":0,"valign":0,"align_point":[0.0,-0.5,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

#[test]
fn mtxpl_constructed_invalid_line_spacing_uses_dxf_fixer() {
    // add_mtext(dxfattribs={"line_spacing_factor": 0.0}) and {-1.0} apply the
    // MText line_spacing_factor validator/fixer (fit_into_float_range 0.25..4.0).
    for raw in [0.0, -1.0] {
        let mut spec = mono_spec("שלום\\Pאב");
        spec["line_spacing_factor"] = json!(raw);
        let result = mtxpl::explode(&spec).expect("explode ok");
        let expected: Value = serde_json::from_str(EXPECTED_INVALID_LINE_SPACING_JSON).unwrap();
        assert_eq!(result, expected, "line_spacing_factor {raw} entities differ");
    }

    // Positive in-range values are preserved (not blanket coercion).
    let mut pos = mono_spec("שלום\\Pאב");
    pos["line_spacing_factor"] = json!(0.5);
    let pos_result = mtxpl::explode(&pos).expect("explode ok");
    let pos_expected: Value = serde_json::from_str(EXPECTED_HALF_LINE_SPACING_JSON).unwrap();
    assert_eq!(pos_result, pos_expected, "positive line_spacing_factor entities differ");
}

const EXPECTED_INVALID_LINE_SPACING_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"שלום","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"אב","insert":[0.0,-1.41675,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.41675,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

const EXPECTED_HALF_LINE_SPACING_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"שלום","insert":[0.0,-1.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}},{"type":"TEXT","dxf":{"layer":"0","color":256,"height":1.0,"style":"MtXpl_Test","text":"אב","insert":[0.0,-1.8335,0.0],"halign":0,"valign":0,"align_point":[0.0,-1.8335,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

#[test]
fn mtxpl_inline_zero_height_uses_text_dxf_fixer() {
    // \H0; and \H0x; parse to cap_height 0; Python MTextExplode creates TEXT
    // through layout.add_text(..., dxfattribs={"height": 0}), whose Text height
    // validator/fixer (is_greater_zero + RETURN_DEFAULT 2.5) reads back 2.5.
    let expected_zero: Value = serde_json::from_str(EXPECTED_INLINE_ZERO_HEIGHT_JSON).unwrap();
    for content in ["\\H0;שלום", "\\H0x;שלום"] {
        let result = mtxpl::explode(&mono_spec(content)).expect("explode ok");
        assert_eq!(result, expected_zero, "inline {content:?} entities differ");
    }

    // The TEXT DXF default is 2.5, not the MText char_height.
    let mut ch4 = mono_spec("\\H0;שלום");
    ch4["char_height"] = json!(4.0);
    let result_ch4 = mtxpl::explode(&ch4).expect("explode ok");
    assert_eq!(result_ch4, expected_zero, "inline zero height with char_height 4 differs");

    // Positive inline heights are preserved (not blanket coercion).
    let expected_pos: Value = serde_json::from_str(EXPECTED_INLINE_POS_HEIGHT_JSON).unwrap();
    let result_pos = mtxpl::explode(&mono_spec("\\H2;שלום")).expect("explode ok");
    assert_eq!(result_pos, expected_pos, "positive inline height entities differ");
}

const EXPECTED_INLINE_ZERO_HEIGHT_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":2.5,"style":"MtXpl_Test","text":"שלום","insert":[0.0,0.0,0.0],"halign":0,"valign":0,"align_point":[0.0,0.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;

const EXPECTED_INLINE_POS_HEIGHT_JSON: &str = r##"{"entities":[{"type":"TEXT","dxf":{"layer":"0","color":256,"height":2.0,"style":"MtXpl_Test","text":"שלום","insert":[0.0,-2.0,0.0],"halign":0,"valign":0,"align_point":[0.0,-2.0,0.0],"width":1.0,"rotation":0.0,"extrusion":[0.0,0.0,1.0]}}],"styles":{"MtXpl_Test":["Test",false,false]}}"##;
