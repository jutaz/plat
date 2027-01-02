use std::env;
use std::fs;
use std::os::raw::{c_char, c_void};
use std::sync::OnceLock;

use dxf_math::bezier_more::{
    intersection_params_ray_cubic_bezier, intersection_ray_cubic_bezier_2d,
};
use dxf_math::bspline::BSpline;
use dxf_math::linalg::cubic_equation;
use dxf_math::vec2::Vec2;
use dxf_math::Vec3;
use dxf_render::hatching::{
    hatch_entity, BoundaryPathSpec, EdgeSpec, HatchEntityKind, HatchEntityOutcome,
    HatchEntitySpec, PatternLine,
};

const SCHEMA: &str = "item272-weighted-spline-trace-v1";
const UPSTREAM_COMMIT: &str = "5e3dc6c95cc0c010243dc56c20975f461d65e858";
const FIXTURE_TEXT: &str = include_str!("control_fixture.json");
const PATTERN_ANGLE: f64 = 0.0;
const BASE_POINT: [f64; 2] = [0.0, 0.0];
const OFFSET: [f64; 2] = [0.0, 0.5];
const DASH_LENGTH_ITEMS: [f64; 2] = [0.2, -0.2];
const CONTROL_POINTS: [[f64; 3]; 4] = [
    [-0.2, 0.1, 0.0],
    [0.4, 1.3, 0.0],
    [1.7, 0.6, 0.0],
    [2.9, -0.2, 0.0],
];
const DEGREE: usize = 3;
const KNOTS: [f64; 8] = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
const WEIGHTS: [f64; 4] = [1.0, 2.0, 1.0, 1.5];
const TANGENT_START: [f64; 2] = [1.019554, 0.35059];
const TANGENT_END: [f64; 2] = [0.717523, -0.398619];

extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

#[derive(Clone)]
enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(&'static str, Json)>),
}

fn jstr(value: impl Into<String>) -> Json {
    Json::Str(value.into())
}

fn jarr(values: Vec<Json>) -> Json {
    Json::Arr(values)
}

fn jobs(fields: Vec<(&'static str, Json)>) -> Json {
    Json::Obj(fields)
}

fn write_escaped(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

fn write_json(value: &Json, out: &mut String, level: usize) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
        Json::Int(v) => out.push_str(&v.to_string()),
        Json::Str(v) => write_escaped(out, v),
        Json::Arr(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (index, item) in items.iter().enumerate() {
                write_indent(out, level + 1);
                write_json(item, out, level + 1);
                if index + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            write_indent(out, level);
            out.push(']');
        }
        Json::Obj(fields) => {
            if fields.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            for (index, (key, val)) in fields.iter().enumerate() {
                write_indent(out, level + 1);
                write_escaped(out, key);
                out.push_str(": ");
                write_json(val, out, level + 1);
                if index + 1 < fields.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            write_indent(out, level);
            out.push('}');
        }
    }
}

fn bit(value: f64) -> String {
    format!("{:016x}", value.to_bits())
}

fn jbit(value: f64) -> Json {
    jstr(bit(value))
}

fn jopt(value: Option<f64>) -> Json {
    match value {
        Some(v) => jbit(v),
        None => Json::Null,
    }
}

fn v2bits(point: Vec2) -> Json {
    jarr(vec![jbit(point.x), jbit(point.y)])
}

fn v3bits(point: Vec3) -> Json {
    jarr(vec![jbit(point.x), jbit(point.y), jbit(point.z)])
}

fn bits_array(values: &[f64]) -> Json {
    jarr(values.iter().map(|v| jbit(*v)).collect())
}

fn maps_path_for(addr: usize) -> Option<String> {
    let maps = fs::read_to_string("/proc/self/maps").ok()?;
    for line in maps.lines() {
        let range = line.split_whitespace().next()?;
        let mut bounds = range.split('-');
        let start = usize::from_str_radix(bounds.next()?, 16).ok()?;
        let end = usize::from_str_radix(bounds.next()?, 16).ok()?;
        if addr >= start && addr < end {
            return Some(
                line.split_whitespace()
                    .nth(5)
                    .unwrap_or("")
                    .to_string(),
            );
        }
    }
    None
}

fn system_cbrt_addr() -> Option<usize> {
    static PTR: OnceLock<usize> = OnceLock::new();
    let value = *PTR.get_or_init(|| unsafe {
        let ptr =
            dlsym(std::ptr::null_mut(), b"cbrt\0".as_ptr() as *const c_char);
        ptr as usize
    });
    if value == 0 {
        None
    } else {
        Some(value)
    }
}

fn cbrt_ffi(value: f64) -> f64 {
    if value == 0.0 {
        return value;
    }
    if let Some(addr) = system_cbrt_addr() {
        let f: extern "C" fn(f64) -> f64 = unsafe { std::mem::transmute(addr) };
        return f(value);
    }
    value.cbrt()
}

fn control_points() -> Vec<Vec3> {
    CONTROL_POINTS
        .iter()
        .map(|p| Vec3::from_xyz(p[0], p[1], p[2]))
        .collect()
}

fn run_hatch(
    start_tangent: Option<Vec2>,
    end_tangent: Option<Vec2>,
) -> HatchEntityOutcome {
    let pattern = vec![PatternLine {
        angle: PATTERN_ANGLE,
        base_point: Vec2::from_xy(BASE_POINT[0], BASE_POINT[1]),
        offset: Vec2::from_xy(OFFSET[0], OFFSET[1]),
        dash_length_items: DASH_LENGTH_ITEMS.to_vec(),
    }];
    let edge = EdgeSpec::Spline {
        control_points: control_points(),
        degree: DEGREE,
        knots: KNOTS.to_vec(),
        weights: Some(WEIGHTS.to_vec()),
        fit_points: vec![],
        start_tangent,
        end_tangent,
    };
    hatch_entity(&HatchEntitySpec {
        pattern_lines: &pattern,
        elevation: 0.0,
        extrusion: Vec3::from_xyz(0.0, 0.0, 1.0),
        solid_fill: false,
        has_pattern: true,
        jiggle_origin: false,
        handle: Some("H1"),
        entity_kind: HatchEntityKind::Hatch,
        offset: None,
        boundary_paths: &[BoundaryPathSpec::EdgePath { edges: vec![edge] }],
        max_intersections: i64::MAX,
    })
}

fn main() {
    let args: Vec<String> = env::args().collect();
    assert_eq!(
        args.len(),
        4,
        "usage: trace_rust VARIANT FIXTURE_JSON OUTPUT_JSON"
    );
    let variant = &args[1];
    assert!(
        variant == "control_none" || variant == "control_tangents",
        "unknown variant: {variant}"
    );
    let fixture_path = &args[2];
    let output_path = &args[3];
    let fixture_text = fs::read_to_string(fixture_path).expect("read fixture");
    assert_eq!(
        fixture_text, FIXTURE_TEXT,
        "fixture bytes differ from compiled fixture"
    );

    let start_tangent = if variant == "control_tangents" {
        Some(Vec2::from_xy(TANGENT_START[0], TANGENT_START[1]))
    } else {
        None
    };
    let end_tangent = if variant == "control_tangents" {
        Some(Vec2::from_xy(TANGENT_END[0], TANGENT_END[1]))
    } else {
        None
    };

    let inputs = jobs(vec![
        (
            "pattern_line",
            jobs(vec![
                ("angle", jbit(PATTERN_ANGLE)),
                (
                    "base_point",
                    jarr(vec![jbit(BASE_POINT[0]), jbit(BASE_POINT[1])]),
                ),
                (
                    "offset",
                    jarr(vec![jbit(OFFSET[0]), jbit(OFFSET[1])]),
                ),
                ("dash_length_items", bits_array(&DASH_LENGTH_ITEMS)),
            ]),
        ),
        (
            "spline",
            jobs(vec![
                (
                    "control_points",
                    jarr(control_points().iter().map(|p| v3bits(*p)).collect()),
                ),
                ("degree", Json::Int(DEGREE as i64)),
                ("knots", bits_array(&KNOTS)),
                ("weights", bits_array(&WEIGHTS)),
            ]),
        ),
        (
            "tangents",
            jobs(vec![
                (
                    "start",
                    match start_tangent {
                        Some(p) => v2bits(p),
                        None => Json::Null,
                    },
                ),
                (
                    "end",
                    match end_tangent {
                        Some(p) => v2bits(p),
                        None => Json::Null,
                    },
                ),
            ]),
        ),
        (
            "hatch",
            jobs(vec![
                ("handle", jstr("H1")),
                ("solid_fill", Json::Bool(false)),
                ("has_pattern", Json::Bool(true)),
                ("elevation", v3bits(Vec3::from_xyz(0.0, 0.0, 0.0))),
                ("extrusion", v3bits(Vec3::from_xyz(0.0, 0.0, 1.0))),
                ("jiggle_origin", Json::Bool(false)),
                ("entity_kind", jstr("Hatch")),
                ("max_intersections", jstr("9223372036854775807")),
            ]),
        ),
    ]);

    let outcome = run_hatch(start_tangent, end_tangent);
    let failure = match outcome.failure.as_ref() {
        Some(f) => jstr(format!("{:?}", f.error)),
        None => Json::Null,
    };
    let segments = jarr(
        outcome
            .segments
            .iter()
            .map(|(start, end)| jarr(vec![v3bits(*start), v3bits(*end)]))
            .collect(),
    );

    let bspline = BSpline::new(
        control_points(),
        (DEGREE as i64) + 1,
        Some(KNOTS.to_vec()),
        Some(WEIGHTS.to_vec()),
    )
    .expect("bspline");
    let point0 = bspline.point(0.0).expect("point0");
    let params = bspline.approximation_params(4).expect("params");
    let points = bspline.points(&params).expect("points");
    let curves = bspline
        .cubic_bezier_approximation(4, None)
        .expect("curves");
    let curve_bits = jarr(
        curves
            .iter()
            .map(|curve| {
                jarr(
                    curve
                        .control_points()
                        .iter()
                        .map(|p| v3bits(*p))
                        .collect(),
                )
            })
            .collect(),
    );

    let mut curve_hits: Vec<Json> = Vec::new();
    for (curve_index, curve) in curves.iter().enumerate() {
        let cpv = curve.control_points();
        if cpv.len() != 4 {
            continue;
        }
        let ys: Vec<f64> = cpv.iter().map(|p| p.y).collect();
        let miny = ys.iter().cloned().fold(f64::INFINITY, f64::min);
        let maxy = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        if !(miny <= 0.5 && maxy >= 0.5) {
            continue;
        }
        let p0 = (0.0_f64, 0.5_f64);
        let p1 = (1.0_f64, 0.5_f64);
        let ray = (p1.0 - p0.0, p1.1 - p0.1);
        let cp: [[f64; 2]; 4] = [
            [cpv[0].x, cpv[0].y],
            [cpv[1].x, cpv[1].y],
            [cpv[2].x, cpv[2].y],
            [cpv[3].x, cpv[3].y],
        ];
        let shifted: [[f64; 2]; 4] = [
            [cp[0][0] - p0.0, cp[0][1] - p0.1],
            [cp[1][0] - p0.0, cp[1][1] - p0.1],
            [cp[2][0] - p0.0, cp[2][1] - p0.1],
            [cp[3][0] - p0.0, cp[3][1] - p0.1],
        ];
        let b4 = |a: f64, b: f64, c: f64, d: f64| -> [f64; 4] {
            let a3 = a * 3.0;
            let b3 = b * 3.0;
            let c3 = c * 3.0;
            [-a + b3 - c3 + d, a3 - b * 6.0 + c3, -a3 + b3, a]
        };
        let bx = b4(shifted[0][0], shifted[1][0], shifted[2][0], shifted[3][0]);
        let by = b4(shifted[0][1], shifted[1][1], shifted[2][1], shifted[3][1]);
        let coeffs = [
            ray.1 * bx[0] - ray.0 * by[0],
            ray.1 * bx[1] - ray.0 * by[1],
            ray.1 * bx[2] - ray.0 * by[2],
            ray.1 * bx[3] - ray.0 * by[3],
        ];
        let cubic_roots =
            cubic_equation(coeffs[0], coeffs[1], coeffs[2], coeffs[3])
                .expect("cubic");
        let intersection_params =
            intersection_params_ray_cubic_bezier(p0, p1, &cp)
                .expect("intersection params");
        let intersection_points =
            intersection_ray_cubic_bezier_2d(p0, p1, &cp)
                .expect("intersection points");

        let (a, b, cc, dd) =
            (coeffs[0], coeffs[1], coeffs[2], coeffs[3]);
        let scale = a.abs().max(b.abs()).max(cc.abs()).max(dd.abs());
        let a_norm = a / scale;
        let b_norm = b / scale;
        let c_norm = cc / scale;
        let d_norm = dd / scale;
        let av = b_norm / a_norm;
        let bv = c_norm / a_norm;
        let cv = d_norm / a_norm;
        let aa = av * av;
        let a3 = av / 3.0;
        let q = (3.0 * bv - aa) / 9.0;
        let r = (9.0 * av * bv - 27.0 * cv - 2.0 * (aa * av)) / 54.0;
        let qqq = q * q * q;
        let disc = qqq + r * r;

        let mut branch = "trig";
        let mut d_sign = -1_i64;
        let mut sqrt_disc: Option<f64> = None;
        let mut arg_s: Option<f64> = None;
        let mut arg_t: Option<f64> = None;
        let mut s_value: Option<f64> = None;
        let mut t_value: Option<f64> = None;
        let mut root_formula: Option<f64> = None;
        let mut argument: Option<f64> = None;
        let mut theta: Option<f64> = None;
        let mut sqrtq2: Option<f64> = None;
        let mut root_trig: Option<Vec<f64>> = None;
        if disc > 0.0 {
            branch = "cbrt";
            d_sign = 1;
            let sq = disc.sqrt();
            let as_value = r + sq;
            let at_value = r - sq;
            let s = cbrt_ffi(as_value);
            let t = cbrt_ffi(at_value);
            sqrt_disc = Some(sq);
            arg_s = Some(as_value);
            arg_t = Some(at_value);
            s_value = Some(s);
            t_value = Some(t);
            root_formula = Some(-a3 + s + t);
        } else if disc == 0.0 {
            branch = "zero";
            d_sign = 0;
        } else {
            let arg = (r / (-qqq).sqrt()).max(-1.0).min(1.0);
            let th = arg.acos();
            let q2 = (-q).sqrt() * 2.0;
            let pi = std::f64::consts::PI;
            argument = Some(arg);
            theta = Some(th);
            sqrtq2 = Some(q2);
            root_trig = Some(vec![
                q2 * (th / 3.0).cos() - a3,
                q2 * ((th + 2.0 * pi) / 3.0).cos() - a3,
                q2 * ((th + 4.0 * pi) / 3.0).cos() - a3,
            ]);
        }
        let x_value = intersection_points.first().map(|p| p[0]);
        curve_hits.push(jobs(vec![
            ("curve_index", Json::Int(curve_index as i64)),
            ("distance", jbit(0.5)),
            ("p0", jarr(vec![jbit(p0.0), jbit(p0.1)])),
            ("p1", jarr(vec![jbit(p1.0), jbit(p1.1)])),
            ("ray", jarr(vec![jbit(ray.0), jbit(ray.1)])),
            ("bezier_x", bits_array(&bx)),
            ("bezier_y", bits_array(&by)),
            ("coeffs", bits_array(&coeffs)),
            ("scale", jbit(scale)),
            ("a_norm", jbit(a_norm)),
            ("b_norm", jbit(b_norm)),
            ("c_norm", jbit(c_norm)),
            ("d_norm", jbit(d_norm)),
            ("A", jbit(av)),
            ("B", jbit(bv)),
            ("C", jbit(cv)),
            ("AA", jbit(aa)),
            ("A3", jbit(a3)),
            ("Q", jbit(q)),
            ("R", jbit(r)),
            ("QQQ", jbit(qqq)),
            ("D", jbit(disc)),
            ("D_sign", Json::Int(d_sign)),
            ("branch", jstr(branch)),
            ("sqrtD", jopt(sqrt_disc)),
            ("arg_s", jopt(arg_s)),
            ("arg_t", jopt(arg_t)),
            ("S", jopt(s_value)),
            ("T", jopt(t_value)),
            ("root_formula", jopt(root_formula)),
            ("argument", jopt(argument)),
            ("theta", jopt(theta)),
            ("sqrtQ2", jopt(sqrtq2)),
            (
                "root_trig",
                match root_trig {
                    Some(values) => bits_array(&values),
                    None => Json::Null,
                },
            ),
            ("cubic_equation_roots", bits_array(&cubic_roots)),
            ("intersection_params", bits_array(&intersection_params)),
            (
                "intersection_points",
                jarr(
                    intersection_points
                        .iter()
                        .map(|p| jarr(vec![jbit(p[0]), jbit(p[1])]))
                        .collect(),
                ),
            ),
            ("x", jopt(x_value)),
        ]));
    }

    let (cbrt_present, cbrt_maps_path) = match system_cbrt_addr() {
        Some(addr) => (
            true,
            maps_path_for(addr).unwrap_or_else(|| "unknown".to_string()),
        ),
        None => (false, String::new()),
    };
    let meta = jobs(vec![
        ("fixture_bytes", Json::Int(fixture_text.len() as i64)),
        ("cbrt_dlsym_present", Json::Bool(cbrt_present)),
        ("cbrt_maps_path", jstr(cbrt_maps_path)),
        ("cbrt_symbol", jstr("cbrt")),
    ]);

    let output = jobs(vec![
        ("schema", jstr(SCHEMA)),
        ("side", jstr("rust")),
        ("variant", jstr(variant.as_str())),
        ("upstream_commit", jstr(UPSTREAM_COMMIT)),
        ("meta", meta),
        ("inputs", inputs),
        (
            "trace",
            jobs(vec![
                ("failure", failure),
                ("segments", segments),
                ("points0", v3bits(point0)),
                ("approximation_params", bits_array(&params)),
                (
                    "approximation_points",
                    jarr(points.iter().map(|p| v3bits(*p)).collect()),
                ),
                ("curves", curve_bits),
                ("curve_hits_y05", jarr(curve_hits)),
            ]),
        ),
    ]);
    let mut rendered = String::new();
    write_json(&output, &mut rendered, 0);
    rendered.push('\n');
    fs::write(output_path, rendered).expect("write output");
}
