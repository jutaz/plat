//! JSON bridge for the drawing.hpgl2 (`_RenderBackend`) parity cases.
use serde_json::{json, Value};

use crate::hpgl2::bridge::{hex, to_hex};
use crate::json_bridge::{f, lines, p2, path, paths, pts};
use crate::svg_bridge::{layout_page, out_settings, record_op, render_box};
use crate::plotter_backend::{PlotterBackend, 
    alpha_to_opacity, compile_hpgl2, make_pc, map_lineweight_to_stroke_width, page_in_mm, path_encoder,
    pe_encode, polyline_encoder, resolve_pen_color, Config, Policy, Props, RenderBackend, Rgb, Settings,
};
use crate::pynum::PyErr;

fn props(v: &Value) -> Props {
    Props {
        color: v[0].as_str().unwrap().to_string(),
        lineweight: f(&v[1]),
        pen: v[2].as_i64().unwrap(),
    }
}

fn resultj<T>(r: Result<T, PyErr>, ok: impl Fn(T) -> Value) -> Value {
    match r {
        Ok(v) => ok(v),
        Err(e) => json!({"error": e}),
    }
}

fn script(spec: &Value, ops: &[Value]) -> Result<Value, PyErr> {
    let page = &spec["page"];
    let mm = page_in_mm(f(&page[0]), f(&page[1]), page[2].as_i64().unwrap())?;
    let st = &spec["settings"];
    let settings = Settings {
        max_stroke_width: f(&st[0]),
        min_stroke_width: f(&st[1]),
        fixed_stroke_width: f(&st[2]),
    };
    let mut b = RenderBackend::new(
        mm,
        settings,
        spec["curves"].as_bool().unwrap(),
        spec["decimals"].as_i64().unwrap(),
        spec["base"].as_i64().unwrap(),
    )?;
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
            "polygon" => b.draw_filled_polygon(&pts(&a[1]), &props(&a[2]))?,
            "pen_width" => out.push(json!(b.resolve_pen_width(f(&a[1]))?)),
            "bytes" => out.push(json!(to_hex(&b.get_bytes()))),
            other => panic!("unknown plotter op {other}"),
        }
    }
    Ok(Value::Array(out))
}

fn backend_script(spec: &Value, ops: &[Value]) -> Result<Value, PyErr> {
    let mut b = PlotterBackend::default();
    let page = layout_page(spec);
    let settings = out_settings(spec);
    let mut out = vec![];
    for op in ops {
        let a = op.as_array().unwrap();
        if record_op(&mut b.recorder, a) {
            continue;
        }
        let bytes = match a[0].as_str().unwrap() {
            "bytes" => b.get_bytes(
                &page,
                &settings,
                render_box(spec),
                a[1].as_bool().unwrap(),
                a[2].as_i64().unwrap(),
                a[3].as_i64().unwrap(),
            )?,
            "compatible" => b.compatible(&page, &settings)?,
            "low" => b.low_quality(&page, &settings)?,
            "normal" => b.normal_quality(&page, &settings)?,
            "high" => b.high_quality(&page, &settings)?,
            other => panic!("unknown plotter backend op {other}"),
        };
        out.push(json!(to_hex(&bytes)));
    }
    Ok(Value::Array(out))
}

pub fn run(fname: &str, a: &[Value]) -> Option<Value> {
    Some(match fname {
        "plt_backend" => resultj(backend_script(&a[0], &a[1..]), |v| v),
        "plt_script" => resultj(script(&a[0], &a[1..]), |v| v),
        "plt_pe_encode" => {
            resultj(pe_encode(f(&a[0]), a[1].as_i64().unwrap(), a[2].as_i64().unwrap()), |b| json!(to_hex(&b)))
        }
        "plt_polyline" => resultj(
            polyline_encoder(&pts(&a[0]), a[1].as_i64().unwrap(), a[2].as_i64().unwrap()),
            |b| json!(to_hex(&b)),
        ),
        "plt_path" => resultj(path_encoder(&path(&a[0]), a[1].as_i64()), |b| json!(to_hex(&b))),
        "plt_alpha" => json!(alpha_to_opacity(a[0].as_str().unwrap())),
        "plt_color" => resultj(resolve_pen_color(a[0].as_str().unwrap()), |Rgb(r, g, b)| json!([r, g, b])),
        "plt_pc" => json!(to_hex(&make_pc(a[0].as_i64().unwrap(), Rgb(f(&a[1][0]) as i64, f(&a[1][1]) as i64, f(&a[1][2]) as i64)))),
        "plt_map_lw" => resultj(
            map_lineweight_to_stroke_width(f(&a[0]), f(&a[1]), f(&a[2]), f(&a[3]), f(&a[4])),
            |v| json!(v),
        ),
        "plt_compile" => {
            let h: Vec<Vec<u8>> = a[0].as_array().unwrap().iter().map(hex).collect();
            let c: Vec<Vec<u8>> = a[1].as_array().unwrap().iter().map(hex).collect();
            json!(to_hex(&compile_hpgl2(&h, &c)))
        }
        "plt_page_mm" => resultj(page_in_mm(f(&a[0]), f(&a[1]), a[2].as_i64().unwrap()), |(w, h)| json!([w, h])),
        _ => return None,
    })
}
