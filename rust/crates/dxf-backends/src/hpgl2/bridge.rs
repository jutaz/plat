//! JSON bridge for the hpgl2 parity cases.
use dxf_math::bbox::BBox;
use dxf_math::Vec2;
use dxf_path::path_to_json;
use serde_json::{json, Value};

use super::interpreter::Interpreter;
use super::page::Page;
use super::plotter::{arc_angles, placement_matrix, sweeping_angle, Plotter, Record};
use super::properties::{Pen, Properties, Rgb};
use super::tokenizer::{fractional_bits, hpgl2_commands, pe_decode, pe_encode};
use crate::pynum::PyErr;

pub fn hex(v: &Value) -> Vec<u8> {
    let s = v.as_str().expect("hex");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

pub fn to_hex(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn vec2(v: &Value) -> Vec2 {
    Vec2::from_xy(f(&v[0]), f(&v[1]))
}

fn v2j(v: Vec2) -> Value {
    json!([v.x, v.y])
}

fn rgbj(c: Option<Rgb>) -> Value {
    match c {
        None => Value::Null,
        Some(Rgb(r, g, b)) => json!([r, g, b]),
    }
}

fn penj(p: &Pen) -> Value {
    json!([p.index, p.width, rgbj(p.color)])
}

fn resultj<T>(r: Result<T, PyErr>, ok: impl Fn(T) -> Value) -> Value {
    match r {
        Ok(v) => ok(v),
        Err(e) => json!({"error": e}),
    }
}

fn props_json(p: &Properties) -> Value {
    json!({
        "pen_index": p.pen_index,
        "pen_color": rgbj(p.pen_color),
        "pen_width": p.pen_width,
        "fill_type": p.fill_type as i64,
        "fill_method": p.fill_method,
        "hatch_angle": p.fill_hatch_line_angle,
        "hatch_spacing": p.fill_hatch_line_spacing,
        "shading": p.fill_shading_density,
        "max_pen_count": p.max_pen_count,
        "pen_table": p.pen_table.iter().map(|(k, pen)| json!([k, penj(pen)])).collect::<Vec<_>>(),
        "resolve_pen_color": rgbj(Some(p.resolve_pen_color())),
        "resolve_fill_color": resultj(p.resolve_fill_color(), |c| rgbj(Some(c))),
    })
}

fn page_json(p: &Page) -> Value {
    json!({
        "size": [p.size_x, p.size_y],
        "p1": v2j(p.p1),
        "p2": v2j(p.p2),
        "user_scaling": p.user_scaling,
        "scale": [p.user_scale_x, p.user_scale_y],
        "origin": v2j(p.user_origin),
    })
}

fn records_json(records: &[Record]) -> Value {
    Value::Array(
        records
            .iter()
            .map(|r| match r {
                Record::Polyline(pts) => json!(["P", pts.iter().map(|p| v2j(*p)).collect::<Vec<_>>()]),
                Record::Paths { filled, paths } => {
                    json!([if *filled { "F" } else { "O" }, paths.iter().map(path_to_json).collect::<Vec<_>>()])
                }
            })
            .collect(),
    )
}

fn plot_state(ip: &Interpreter) -> Value {
    let p: &Plotter = &ip.plotter;
    json!({
        "records": records_json(&p.output),
        "user_location": v2j(p.user_location),
        "page_location": v2j(p.page_location()),
        "pen_down": p.is_pen_down,
        "absolute": p.is_absolute_mode,
        "polygon_mode": p.is_polygon_mode,
        "merge_control": p.has_merge_control,
        "page": page_json(&p.page),
        "properties": props_json(&p.properties),
        "errors": ip.errors,
        "not_implemented": ip.not_implemented_commands.iter().collect::<Vec<_>>(),
    })
}

fn page_op(page: &mut Page, op: &[Value]) -> Result<Value, PyErr> {
    let name = op[0].as_str().unwrap();
    let a = |i: usize| f(&op[i]);
    match name {
        "set_ucs" => page.set_ucs(vec2(&op[1]), a(2), a(3)),
        "set_scaling_points" => page.set_scaling_points(vec2(&op[1]), vec2(&op[2])),
        "apply_scaling_factors" => page.apply_scaling_factors(a(1), a(2)),
        "rel1" => page.set_scaling_points_relative_1(a(1), a(2)),
        "rel2" => page.set_scaling_points_relative_2(a(1), a(2), a(3), a(4)),
        "reset" => page.reset_scaling(),
        "iso" => {
            let left = op.get(5 + 0).map(f);
            let _ = left;
            page.set_isotropic_scaling(a(1), a(2), a(3), a(4), op.get(5).map_or(0.5, f), op.get(6).map_or(0.5, f))
        }
        "aniso" => page.set_anisotropic_scaling(a(1), a(2), a(3), a(4)),
        "page_point" => return Ok(v2j(page.page_point(a(1), a(2)))),
        "page_vector" => return Ok(v2j(page.page_vector(a(1), a(2)))),
        "scale_length" => {
            let (x, y) = page.scale_length(a(1));
            return Ok(json!([x, y]));
        }
        _ => panic!("unknown page op {name}"),
    }
    Ok(page_json(page))
}

pub fn run(fname: &str, a: &[Value]) -> Option<Value> {
    Some(match fname {
        "hpgl_commands" => resultj(hpgl2_commands(&hex(&a[0])), |cmds| {
            Value::Array(
                cmds.iter()
                    .map(|c| json!([c.name, c.args.iter().map(|x| to_hex(x)).collect::<Vec<_>>()]))
                    .collect(),
            )
        }),
        "hpgl_plot" => {
            let r = hpgl2_commands(&hex(&a[0])).and_then(|cmds| {
                let mut ip = Interpreter::new(Plotter::new());
                ip.run(&cmds)?;
                Ok(ip)
            });
            resultj(r, |ip| plot_state(&ip))
        }
        "hpgl_page" => {
            let mut page = Page::new(a[0].as_i64().unwrap(), a[1].as_i64().unwrap());
            let mut out = vec![];
            for op in &a[2..] {
                match page_op(&mut page, op.as_array().unwrap()) {
                    Ok(v) => out.push(v),
                    Err(e) => return Some(json!({"error": e})),
                }
            }
            Value::Array(out)
        }
        "hpgl_arc_angles" => resultj(arc_angles(f(&a[0]), f(&a[1]), f(&a[2])), |v| json!(v)),
        "hpgl_sweeping_angle" => json!(sweeping_angle(f(&a[0]), f(&a[1]), f(&a[2]))),
        "hpgl_placement" => {
            let pts: Vec<[f64; 3]> = a[0].as_array().unwrap().iter().map(|p| [f(&p[0]), f(&p[1]), 0.0]).collect();
            let bbox = BBox::new(2, &pts);
            let r = placement_matrix(&bbox, f(&a[1]), f(&a[2]), f(&a[3]));
            resultj(r, |m| json!(m.as_array().to_vec()))
        }
        "hpgl_pe_encode" => resultj(pe_encode(f(&a[0]), a[1].as_i64().unwrap(), a[2].as_i64().unwrap()), |b| {
            json!(to_hex(&b))
        }),
        "hpgl_pe_decode" => resultj(
            pe_decode(&hex(&a[0]), a[1].as_i64().unwrap(), a[2].as_i64().unwrap(), a[3].as_u64().unwrap() as usize),
            |(v, i)| json!([v, i]),
        ),
        "hpgl_fractional_bits" => resultj(fractional_bits(f(&a[0])), |v| json!(v)),
        _ => return None,
    })
}
