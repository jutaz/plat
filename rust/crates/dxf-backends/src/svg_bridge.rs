//! JSON bridge for the drawing.svg parity cases.
use serde_json::{json, Value};

use crate::json_bridge::{f, lines, p2, path, paths, pts};
use crate::plotter_backend::{alpha_to_opacity, Config, Policy};
use crate::pynum::PyErr;
use crate::recorder::{OutSettings, RecProps, Recorder};
use dxf_addons::layout::{Margins, Page, Settings as LayoutSettings};
use crate::svg::{
    make_multi_line_str, make_path_str, make_polyline_str, make_view_box, map_lineweight_to_stroke_width,
    scale_page_to_view_box, El, Props, Settings, StrokeWidth, Styles, SvgBackend, SvgRenderBackend,
};

fn props(v: &Value) -> Props {
    Props { color: v[0].as_str().unwrap().to_string(), lineweight: f(&v[1]) }
}

pub(crate) fn out_settings(spec: &Value) -> OutSettings {
    let s = &spec["settings"];
    OutSettings {
        layout: LayoutSettings {
            content_rotation: s["rotation"].as_i64().unwrap(),
            fit_page: s["fit_page"].as_bool().unwrap(),
            scale: f(&s["scale"]),
            page_alignment: s["alignment"].as_i64().unwrap(),
            output_coordinate_space: f(&s["ocs"]),
        },
        crop_at_margins: s["crop"].as_bool().unwrap(),
        max_stroke_width: f(&s["max_sw"]),
        min_stroke_width: f(&s["min_sw"]),
        fixed_stroke_width: f(&s["fixed_sw"]),
    }
}

pub(crate) fn layout_page(spec: &Value) -> Page {
    let p = &spec["page"];
    let m = &p[3];
    Page {
        width: f(&p[0]),
        height: f(&p[1]),
        units: p[2].as_i64().unwrap(),
        margins: Margins { top: f(&m[0]), right: f(&m[1]), bottom: f(&m[2]), left: f(&m[3]) },
        max_width: f(&p[4]),
        max_height: f(&p[5]),
    }
}

pub(crate) fn render_box(spec: &Value) -> Option<((f64, f64), (f64, f64))> {
    let b = spec.get("render_box")?;
    if b.is_null() {
        return None;
    }
    Some((p2(&b[0]), p2(&b[1])))
}

/// Records one drawing op on a `Recorder`; `false` if `name` is not a draw op.
pub(crate) fn record_op(r: &mut Recorder, a: &[Value]) -> bool {
    let rp = |v: &Value| RecProps {
        color: v[0].as_str().unwrap().to_string(),
        lineweight: f(&v[1]),
        layer: v[2].as_str().unwrap().to_string(),
        pen: v[3].as_i64().unwrap(),
    };
    match a[0].as_str().unwrap() {
        "point" => r.draw_point(p2(&a[1]), &rp(&a[2])),
        "line" => r.draw_line(p2(&a[1]), p2(&a[2]), &rp(&a[3])),
        "solid_lines" => r.draw_solid_lines(&lines(&a[1]), &rp(&a[2])),
        "path" => r.draw_path(&path(&a[1]), &rp(&a[2])),
        "filled_paths" => r.draw_filled_paths(&paths(&a[1]), &rp(&a[2])),
        "polygon" => r.draw_filled_polygon(&pts(&a[1]), &rp(&a[2])),
        "image" => r.draw_image(&pts(&a[1]), &rp(&a[2])),
        _ => return false,
    }
    true
}

fn backend_script(spec: &Value, ops: &[Value]) -> Result<Value, PyErr> {
    let mut b = SvgBackend::default();
    let page = layout_page(spec);
    let settings = out_settings(spec);
    let mut out = vec![];
    for op in ops {
        let a = op.as_array().unwrap();
        if record_op(&mut b.recorder, a) {
            continue;
        }
        match a[0].as_str().unwrap() {
            "xml" => out.push(json!(b.get_xml_root_element(&page, &settings, render_box(spec))?.to_xml())),
            "string" => out.push(json!(b.get_string(
                &page,
                &settings,
                render_box(spec),
                a[1].as_bool().unwrap()
            )?)),
            other => panic!("unknown svg backend op {other}"),
        }
    }
    Ok(Value::Array(out))
}

fn resultj<T>(r: Result<T, PyErr>, ok: impl Fn(T) -> Value) -> Value {
    match r {
        Ok(v) => ok(v),
        Err(e) => json!({"error": e}),
    }
}

fn script(spec: &Value, ops: &[Value]) -> Result<Value, PyErr> {
    let page = &spec["page"];
    let st = &spec["settings"];
    let settings = Settings {
        output_coordinate_space: f(&st[0]),
        max_stroke_width: f(&st[1]),
        min_stroke_width: f(&st[2]),
        fixed_stroke_width: f(&st[3]),
    };
    let mut b = SvgRenderBackend::new(f(&page[0]), f(&page[1]), page[2].as_i64().unwrap(), settings)?;
    let mut out = vec![];
    for op in ops {
        let a = op.as_array().unwrap();
        match a[0].as_str().unwrap() {
            "configure" => {
                let c = &a[1];
                let policy = match c[0].as_str().unwrap() {
                    "ABSOLUTE" => Policy::Absolute,
                    "RELATIVE" => Policy::Relative,
                    _ => Policy::RelativeFixed,
                };
                b.configure(&Config { policy, min_lineweight: c[1].as_f64(), lineweight_scaling: f(&c[2]) });
            }
            "point" => b.draw_point(p2(&a[1]), &props(&a[2]))?,
            "line" => b.draw_line(p2(&a[1]), p2(&a[2]), &props(&a[3]))?,
            "solid_lines" => b.draw_solid_lines(&lines(&a[1]), &props(&a[2]))?,
            "path" => b.draw_path(&path(&a[1]), &props(&a[2]))?,
            "filled_paths" => b.draw_filled_paths(&paths(&a[1]), &props(&a[2]))?,
            "polygon" => b.draw_filled_polygon(&pts(&a[1]), &props(&a[2])),
            "background" => b.set_background(a[1].as_str().unwrap()),
            "stroke_width" => out.push(json!(b.resolve_stroke_width(f(&a[1]))?)),
            "xml" => out.push(json!(b.get_xml_root_element().to_xml())),
            other => panic!("unknown svg op {other}"),
        }
    }
    Ok(Value::Array(out))
}

fn styles(ops: &[Value]) -> Value {
    let mut defs = El::new("defs");
    let mut s = Styles::default();
    let mut out = vec![];
    for op in ops {
        let a = op.as_array().unwrap();
        match a[0].as_str().unwrap() {
            "get_class" => {
                let k = &a[1];
                let sw = match k["stroke_width"].as_i64() {
                    Some(i) => StrokeWidth::Int(i),
                    None => StrokeWidth::Str(k["stroke_width"].as_str().unwrap_or("none").to_string()),
                };
                let opacity = |key: &str| k[key].as_f64().unwrap_or(1.0);
                out.push(json!(s.get_class(
                    &mut defs,
                    k["stroke"].as_str().unwrap_or("none"),
                    &sw,
                    opacity("stroke_opacity"),
                    k["fill"].as_str().unwrap_or("none"),
                    opacity("fill_opacity"),
                )));
            }
            "len" => out.push(json!(defs.children.len())),
            "child" => match defs.children.get(a[1].as_u64().unwrap() as usize) {
                Some(c) => out.push(json!(c.to_xml())),
                None => return json!({"error": "IndexError"}),
            },
            "xml" => out.push(json!(defs.to_xml())),
            other => panic!("unknown styles op {other}"),
        }
    }
    Value::Array(out)
}

pub fn run(fname: &str, a: &[Value]) -> Option<Value> {
    Some(match fname {
        "svg_script" => resultj(script(&a[0], &a[1..]), |v| v),
        "svg_backend" => resultj(backend_script(&a[0], &a[1..]), |v| v),
        "svg_styles" => styles(a),
        "svg_polyline" => json!(make_polyline_str(&pts(&a[0]), a[1].as_bool().unwrap())),
        "svg_multi" => resultj(make_multi_line_str(&lines(&a[0])), |s| json!(s)),
        "svg_path_str" => resultj(make_path_str(&path(&a[0]), a[1].as_bool().unwrap()), |s| json!(s)),
        "svg_alpha" => json!(alpha_to_opacity(a[0].as_str().unwrap())),
        "svg_map_lw" => resultj(
            map_lineweight_to_stroke_width(f(&a[0]), a[1].as_i64().unwrap(), a[2].as_i64().unwrap(), f(&a[3]), f(&a[4])),
            |v| json!(v as i64),
        ),
        "svg_view_box" => resultj(make_view_box(f(&a[0]), f(&a[1]), f(&a[2])), |(w, h)| json!([w as i64, h as i64])),
        "svg_scale_view_box" => resultj(scale_page_to_view_box(f(&a[0]), f(&a[1]), f(&a[2])), |v| json!(v)),
        _ => return None,
    })
}
