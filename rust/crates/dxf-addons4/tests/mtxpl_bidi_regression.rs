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
