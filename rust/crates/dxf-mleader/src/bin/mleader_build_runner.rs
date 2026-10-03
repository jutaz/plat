//! Fixture runner for the MULTILEADER builders and `RenderEngine.add_mtext_content`
//! (upstream test_713 / test_714).
//!
//! Case: `{"id", "kind": "mtext"|"block", "style", "text_styles", "ops", "font_files"?}`; the
//! result is a dump of the context content or `{"error": <PythonExcName>}`.
//!
//! Usage: mleader_build_runner <input.json> <output.json>

use dxf_mleader::builder::{make_mtext, set_connection_types, BlockDef, Builder, Color, Res, Style, StyleFont};
use serde_json::{json, Value};
use std::fs;

fn f(v: &Value) -> Res<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

fn i(v: &Value) -> Res<i64> {
    v.as_i64().ok_or_else(|| "TypeError".to_string())
}

fn s(v: &Value) -> Res<String> {
    v.as_str().map(str::to_string).ok_or_else(|| "TypeError".to_string())
}

fn style_of(v: &Value) -> Res<Style> {
    let vec3 = |v: &Value| -> Res<[f64; 3]> {
        let a = v.as_array().ok_or("TypeError")?;
        Ok([f(&a[0])?, f(&a[1])?, f(&a[2])?])
    };
    Ok(Style {
        char_height: f(&v["char_height"])?,
        landing_gap_size: f(&v["landing_gap_size"])?,
        default_text_content: s(&v["default_text_content"])?,
        text_style_handle: s(&v["text_style_handle"])?,
        text_color: i(&v["text_color"])?,
        text_left_attachment_type: i(&v["text_left_attachment_type"])?,
        text_right_attachment_type: i(&v["text_right_attachment_type"])?,
        text_top_attachment_type: i(&v["text_top_attachment_type"])?,
        text_bottom_attachment_type: i(&v["text_bottom_attachment_type"])?,
        scale: f(&v["scale"])?,
        dogleg_length: f(&v["dogleg_length"])?,
        block_scale_vector: vec3(&v["block_scale_vector"])?,
        block_rotation: f(&v["block_rotation"])?,
        block_color: i(&v["block_color"])?,
        block_connection_type: i(&v["block_connection_type"])?,
        block_record_handle: v["block_record_handle"].as_str().map(str::to_string),
    })
}

fn color_of(v: &Value) -> Res<Option<Color>> {
    if v.is_null() {
        return Ok(None);
    }
    if let Some(a) = v.as_array() {
        let (r, g, b) = (i(&a[0])?, i(&a[1])?, i(&a[2])?);
        return Ok(Some(Color::Rgb((r << 16) | (g << 8) | b)));
    }
    Ok(Some(Color::Aci(i(v)?)))
}

fn run_case(case: &Value) -> Res<Value> {
    let mut b = Builder::new(style_of(&case["style"])?, case["kind"] == "mtext")?;
    let styles: Vec<(String, String)> = case["text_styles"]
        .as_array()
        .ok_or("TypeError")?
        .iter()
        .map(|p| Ok((s(&p[0])?, s(&p[1])?)))
        .collect::<Res<_>>()?;
    b.style_fonts = case["style_fonts"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|p| {
                    Ok(StyleFont { handle: s(&p[0])?, name: s(&p[1])?, font: s(&p[2])?, height: f(&p[3])?, width: f(&p[4])? })
                })
                .collect::<Res<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    b.font_files = case["font_files"]
        .as_array()
        .map(|a| a.iter().map(s).collect::<Res<Vec<_>>>())
        .transpose()?
        .unwrap_or_default();
    b.blocks = case["blocks"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|d| {
                    let bp = d["base_point"].as_array().ok_or("TypeError")?;
                    Ok(BlockDef {
                        name: s(&d["name"])?,
                        handle: s(&d["handle"])?,
                        base_point: [f(&bp[0])?, f(&bp[1])?, f(&bp[2])?],
                        entities: d["entities"].as_array().cloned().unwrap_or_default(),
                    })
                })
                .collect::<Res<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    let mut entity = Value::Null;
    for op in case["ops"].as_array().cloned().unwrap_or_default() {
        match op["op"].as_str().ok_or("TypeError")? {
            "set_content" => {
                let style_handle = match op["style_name"].as_str().filter(|n| !n.is_empty()) {
                    Some(name) => Some(
                        styles
                            .iter()
                            .find(|(_, n)| n.eq_ignore_ascii_case(name))
                            .map(|(h, _)| h.clone())
                            .ok_or("DXFTableEntryError")?,
                    ),
                    None => None,
                };
                b.set_content(
                    &s(&op["content"])?,
                    color_of(&op["color"])?,
                    op["char_height"].as_f64().unwrap_or(0.0),
                    op["alignment"].as_i64().unwrap_or(1),
                    style_handle,
                )?
            }
            "set_block_content" => {
                let name = s(&op["name"])?;
                b.set_block_content(&name, color_of(&op["color"])?, op["scale"].as_f64().unwrap_or(1.0), op["alignment"].as_i64().unwrap_or(0))?
            }
            "scaling" => b.set_overall_scaling(f(&op["value"])?)?,
            "connection_types" => set_connection_types(
                &mut b,
                i(&op["left"])?,
                i(&op["right"])?,
                i(&op["top"])?,
                i(&op["bottom"])?,
            ),
            "build" => b.build((f(&op["insert"][0])?, f(&op["insert"][1])?), op["rotation"].as_f64().unwrap_or(0.0))?,
            "add_mtext_content" => entity = make_mtext(&b, &styles)?,
            other => return Err(format!("unknown op {other}")),
        }
    }
    let c = &b.ctx;
    Ok(json!({
        "content_type": b.content_type, "scale": c.scale, "char_height": c.char_height,
        "landing_gap_size": c.landing_gap_size, "base_point": c.base_point,
        "left_attachment": c.left_attachment, "right_attachment": c.right_attachment,
        "top_attachment": c.top_attachment, "bottom_attachment": c.bottom_attachment,
        "leaders": c.leaders.len(), "dogleg_length": b.dogleg_length,
        "mtext": c.mtext.as_ref().map(|m| json!({
            "default_content": m.default_content, "style_handle": m.style_handle,
            "color": m.color, "alignment": m.alignment, "insert": m.insert,
            "text_direction": m.text_direction, "extrusion": m.extrusion,
            "rotation": m.rotation, "width": m.width,
        })),
        "block": c.block.as_ref().map(|k| json!({
            "block_record_handle": k.block_record_handle, "scale": k.scale,
            "rotation": k.rotation.unwrap_or(0.0), "color": k.color,
            "insert": k.insert, "extrusion": k.extrusion,
        })),
        "entity": entity,
    }))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("input")).expect("json");
    let results: Vec<Value> = input["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| json!({"id": case["id"], "value": run_case(case).unwrap_or_else(|e| json!({"error": e}))}))
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).expect("output");
}
