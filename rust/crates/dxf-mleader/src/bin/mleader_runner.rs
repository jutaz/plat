//! Fixture runner for the MLEADER context tree (upstream test_236_multileader).
//!
//! Case: `{"id", "kind", "text"?, "version", "set"?, "ops"}`; the result is
//! `{"attrs", "text", ...}` or `{"error": <PythonExcName>}`.
//!
//! Usage: mleader_runner <input.json> <output.json>

use dxf_codec::text::{compile_text, CompiledItem};
use dxf_doc::mleader::{build, extract_context, BlockData, Break, Context, LeaderData, LeaderLine, MTextData, Node};
use dxf_math::ocs::WcsTransform;
use dxf_math::Matrix44;
use dxf_mleader as ml;
use serde_json::{json, Map, Value};
use std::fs;

type Res<T> = Result<T, String>;

fn f(v: &Value) -> Res<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

fn vec3(v: &Value) -> Res<[f64; 3]> {
    let arr = v.as_array().ok_or("TypeError")?;
    Ok([f(&arr[0])?, f(&arr[1])?, f(&arr[2])?])
}

fn int(v: &Value) -> Res<i64> {
    v.as_i64().ok_or_else(|| "TypeError".to_string())
}

fn string(v: &Value) -> Res<String> {
    v.as_str().map(str::to_string).ok_or_else(|| "TypeError".to_string())
}

fn floats(v: &Value) -> Res<Vec<f64>> {
    v.as_array().ok_or("TypeError")?.iter().map(f).collect()
}

fn matrix(v: &Value) -> Res<Matrix44> {
    Matrix44::from_slice(&floats(v)?).map_err(|_| "ValueError".to_string())
}

fn set_line(line: &mut LeaderLine, set: &Map<String, Value>) -> Res<()> {
    for (key, value) in set {
        match key.as_str() {
            "vertices" => line.vertices = value.as_array().ok_or("TypeError")?.iter().map(vec3).collect::<Res<_>>()?,
            "breaks" => {
                line.breaks = value
                    .as_array()
                    .ok_or("TypeError")?
                    .iter()
                    .map(|b| if b.is_array() { vec3(b).map(Break::Vertex) } else { int(b).map(Break::Index) })
                    .collect::<Res<_>>()?
            }
            "index" => line.index = int(value)?,
            "color" => line.color = int(value)?,
            _ => return Err(format!("unknown leader_line field {key}")),
        }
    }
    Ok(())
}

fn blank_line() -> LeaderLine {
    LeaderLine { vertices: Vec::new(), breaks: Vec::new(), index: 0, color: -1056964608 }
}

fn set_leader(leader: &mut LeaderData, set: &Map<String, Value>) -> Res<()> {
    for (key, value) in set {
        match key.as_str() {
            "lines" => {
                for item in value.as_array().ok_or("TypeError")? {
                    let mut line = blank_line();
                    set_line(&mut line, item.as_object().ok_or("TypeError")?)?;
                    leader.lines.push(line);
                }
            }
            "has_last_leader_line" => leader.has_last_leader_line = int(value)?,
            "has_dogleg_vector" => leader.has_dogleg_vector = int(value)?,
            "last_leader_point" => leader.last_leader_point = vec3(value)?,
            "dogleg_vector" => leader.dogleg_vector = vec3(value)?,
            "dogleg_length" => leader.dogleg_length = f(value)?,
            "index" => leader.index = int(value)?,
            "attachment_direction" => leader.attachment_direction = int(value)?,
            "breaks" => leader.breaks = value.as_array().ok_or("TypeError")?.iter().map(vec3).collect::<Res<_>>()?,
            _ => return Err(format!("unknown leader field {key}")),
        }
    }
    Ok(())
}

fn set_mtext(mtext: &mut MTextData, set: &Map<String, Value>) -> Res<()> {
    for (key, value) in set {
        match key.as_str() {
            "default_content" => mtext.default_content = string(value)?,
            "extrusion" => mtext.extrusion = vec3(value)?,
            "insert" => mtext.insert = vec3(value)?,
            "text_direction" => mtext.text_direction = vec3(value)?,
            "rotation" => mtext.rotation = f(value)?,
            "width" => mtext.width = f(value)?,
            "defined_height" => mtext.defined_height = f(value)?,
            "column_width" => mtext.column_width = f(value)?,
            "column_gutter_width" => mtext.column_gutter_width = f(value)?,
            "column_sizes" => mtext.column_sizes = floats(value)?,
            _ => return Err(format!("unknown mtext field {key}")),
        }
    }
    Ok(())
}

fn set_block(block: &mut BlockData, set: &Map<String, Value>) -> Res<()> {
    for (key, value) in set {
        match key.as_str() {
            "extrusion" => block.extrusion = vec3(value)?,
            "insert" => block.insert = vec3(value)?,
            "scale" => block.scale = vec3(value)?,
            "rotation" => block.rotation = Some(f(value)?),
            "matrix44" => ml::set_block_matrix44(block, &matrix(value)?),
            _ => return Err(format!("unknown block field {key}")),
        }
    }
    Ok(())
}

fn set_context(ctx: &mut Context, set: &Map<String, Value>) -> Res<()> {
    for (key, value) in set {
        match key.as_str() {
            "mtext" => {
                let mut mtext = MTextData::default();
                set_mtext(&mut mtext, value.as_object().ok_or("TypeError")?)?;
                ctx.mtext = Some(mtext);
            }
            "block" => {
                let mut block = BlockData::default();
                set_block(&mut block, value.as_object().ok_or("TypeError")?)?;
                ctx.block = Some(block);
            }
            "leaders" => {
                for item in value.as_array().ok_or("TypeError")? {
                    let mut leader = LeaderData::default();
                    set_leader(&mut leader, item.as_object().ok_or("TypeError")?)?;
                    ctx.leaders.push(leader);
                }
            }
            "base_point" => ctx.base_point = vec3(value)?,
            "char_height" => ctx.char_height = f(value)?,
            "arrow_head_size" => ctx.arrow_head_size = f(value)?,
            "landing_gap_size" => ctx.landing_gap_size = f(value)?,
            "scale" => ctx.scale = f(value)?,
            "left_attachment" => ctx.left_attachment = int(value)?,
            "right_attachment" => ctx.right_attachment = int(value)?,
            "top_attachment" => ctx.top_attachment = int(value)?,
            "bottom_attachment" => ctx.bottom_attachment = int(value)?,
            "text_align_type" => ctx.text_align_type = int(value)?,
            "attachment_type" => ctx.attachment_type = int(value)?,
            "plane_origin" => ctx.plane_origin = vec3(value)?,
            "plane_x_axis" => ctx.plane_x_axis = vec3(value)?,
            "plane_y_axis" => ctx.plane_y_axis = vec3(value)?,
            "plane_normal_reversed" => ctx.plane_normal_reversed = int(value)?,
            _ => return Err(format!("unknown context field {key}")),
        }
    }
    Ok(())
}

fn dump_line(line: &LeaderLine) -> Value {
    let breaks: Vec<Value> = line
        .breaks
        .iter()
        .map(|b| match b {
            Break::Index(i) => json!(i),
            Break::Vertex(p) => json!(p),
        })
        .collect();
    json!({"vertices": line.vertices, "breaks": breaks, "index": line.index, "color": line.color})
}

fn dump_leader(leader: &LeaderData) -> Value {
    json!({
        "lines": leader.lines.iter().map(dump_line).collect::<Vec<_>>(),
        "has_last_leader_line": leader.has_last_leader_line,
        "has_dogleg_vector": leader.has_dogleg_vector,
        "last_leader_point": leader.last_leader_point,
        "dogleg_vector": leader.dogleg_vector,
        "dogleg_length": leader.dogleg_length,
        "index": leader.index,
        "attachment_direction": leader.attachment_direction,
        "breaks": leader.breaks,
    })
}

fn dump_mtext(m: &MTextData) -> Value {
    json!({
        "default_content": m.default_content, "extrusion": m.extrusion, "style_handle": m.style_handle,
        "insert": m.insert, "text_direction": m.text_direction, "rotation": m.rotation, "width": m.width,
        "defined_height": m.defined_height, "line_spacing_factor": m.line_spacing_factor,
        "line_spacing_style": m.line_spacing_style, "color": m.color, "alignment": m.alignment,
        "flow_direction": m.flow_direction, "bg_color": m.bg_color, "bg_scale_factor": m.bg_scale_factor,
        "bg_transparency": m.bg_transparency, "use_window_bg_color": m.use_window_bg_color,
        "has_bg_fill": m.has_bg_fill, "column_type": m.column_type, "use_auto_height": m.use_auto_height,
        "column_width": m.column_width, "column_gutter_width": m.column_gutter_width,
        "column_flow_reversed": m.column_flow_reversed, "column_sizes": m.column_sizes,
        "use_word_break": m.use_word_break,
    })
}

fn dump_block(b: &BlockData) -> Value {
    json!({
        "block_record_handle": b.block_record_handle, "extrusion": b.extrusion, "insert": b.insert,
        "scale": b.scale, "rotation": b.rotation.unwrap_or(0.0), "color": b.color, "_matrix": b.matrix,
        "matrix44": ml::block_matrix44(b).as_array(),
    })
}

fn dump_context(c: &Context) -> Res<Value> {
    Ok(json!({
        "leaders": c.leaders.iter().map(dump_leader).collect::<Vec<_>>(),
        "scale": c.scale, "base_point": c.base_point, "char_height": c.char_height,
        "arrow_head_size": c.arrow_head_size, "landing_gap_size": c.landing_gap_size,
        "left_attachment": c.left_attachment, "right_attachment": c.right_attachment,
        "text_align_type": c.text_align_type, "attachment_type": c.attachment_type,
        "mtext": c.mtext.as_ref().map(dump_mtext), "block": c.block.as_ref().map(dump_block),
        "plane_origin": c.plane_origin, "plane_x_axis": c.plane_x_axis, "plane_y_axis": c.plane_y_axis,
        "plane_normal_reversed": c.plane_normal_reversed, "top_attachment": c.top_attachment,
        "bottom_attachment": c.bottom_attachment,
        "plane_z_axis": ml::plane_z_axis(c).map_err(str::to_string)?,
    }))
}

fn nodes_of(items: &[CompiledItem]) -> Vec<Node> {
    items.iter().cloned().map(Node::Item).collect()
}

fn structure(items: &[CompiledItem], stop: i32) -> Res<Vec<Node>> {
    let mut pos = 0;
    build(items, &mut pos, stop).ok_or_else(|| "StopIteration".to_string())
}

fn err_name(e: impl std::fmt::Display) -> String {
    e.to_string()
}

enum Subject {
    Context(Context),
    MText(MTextData),
    Block(BlockData),
    Leader(LeaderData),
    Line(LeaderLine),
}

fn subject_of(case: &Value) -> Res<Subject> {
    let kind = case["kind"].as_str().ok_or("TypeError")?;
    let set = case.get("set").and_then(Value::as_object).cloned().unwrap_or_default();
    if let Some(text) = case.get("text").and_then(Value::as_str) {
        let mut items = compile_text(text).map_err(err_name)?;
        return match kind {
            "context" => {
                let data = extract_context(&mut items);
                let nodes = structure(&data, 301)?;
                Ok(Subject::Context(Context::load(&nodes).map_err(err_name)?))
            }
            "leader" => Ok(Subject::Leader(LeaderData::load(&structure(&items, 303)?).map_err(err_name)?)),
            "leader_line" => Ok(Subject::Line(LeaderLine::load(&nodes_of(&items)).map_err(err_name)?)),
            _ => Err(format!("unknown kind {kind}")),
        };
    }
    match kind {
        "context" => {
            let mut ctx = Context::default();
            set_context(&mut ctx, &set)?;
            Ok(Subject::Context(ctx))
        }
        "mtext" => {
            let mut m = MTextData::default();
            set_mtext(&mut m, &set)?;
            Ok(Subject::MText(m))
        }
        "block" => {
            let mut b = BlockData::default();
            set_block(&mut b, &set)?;
            Ok(Subject::Block(b))
        }
        "leader" => {
            let mut l = LeaderData::default();
            set_leader(&mut l, &set)?;
            Ok(Subject::Leader(l))
        }
        "leader_line" => {
            let mut l = blank_line();
            set_line(&mut l, &set)?;
            Ok(Subject::Line(l))
        }
        _ => Err(format!("unknown kind {kind}")),
    }
}

fn apply(subject: &mut Subject, op: &Value) -> Res<()> {
    let name = op["op"].as_str().ok_or("TypeError")?;
    match name {
        "transform" => {
            let m = matrix(&op["m"])?;
            let wcs = WcsTransform::new(&m).map_err(|e| e.name().to_string())?;
            match subject {
                Subject::Context(c) => ml::transform_context(c, &wcs),
                Subject::MText(x) => ml::transform_mtext(x, &wcs),
                Subject::Block(x) => ml::transform_block(x, &wcs),
                Subject::Leader(x) => ml::transform_leader(x, &wcs),
                Subject::Line(x) => {
                    ml::transform_leader_line(x, &wcs);
                    Ok(())
                }
            }
            .map_err(str::to_string)
        }
        "set_scale" => match subject {
            Subject::Context(c) => ml::set_scale(c, f(&op["value"])?).map_err(str::to_string),
            _ => Err("AttributeError".to_string()),
        },
        "conversion" => {
            let factor = f(&op["factor"])?;
            match subject {
                Subject::MText(x) => ml::mtext_apply_conversion_factor(x, factor),
                Subject::Block(x) => ml::block_apply_conversion_factor(x, factor),
                _ => return Err("AttributeError".to_string()),
            }
            Ok(())
        }
        _ => Err(format!("unknown op {name}")),
    }
}

fn run_case(case: &Value) -> Res<Value> {
    let mut subject = subject_of(case)?;
    for op in case["ops"].as_array().cloned().unwrap_or_default() {
        apply(&mut subject, &op)?;
    }
    let version = case["version"].as_str().unwrap_or("AC1027");
    let mut out = String::new();
    let attrs = match &subject {
        Subject::Context(c) => {
            c.write(version, &mut out);
            dump_context(c)?
        }
        Subject::MText(m) => {
            m.write(&mut out);
            dump_mtext(m)
        }
        Subject::Block(b) => {
            b.write(&mut out);
            dump_block(b)
        }
        Subject::Leader(l) => {
            l.write(version, &mut out);
            dump_leader(l)
        }
        Subject::Line(l) => {
            l.write(&mut out);
            dump_line(l)
        }
    };
    Ok(json!({"attrs": attrs, "text": out}))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("input")).expect("json");
    let results: Vec<Value> = input["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| {
            let value = run_case(case).unwrap_or_else(|e| json!({"error": e}));
            json!({"id": case["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).expect("output");
}
