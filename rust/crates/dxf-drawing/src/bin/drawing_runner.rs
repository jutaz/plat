//! Fixture runner for `dxf-drawing`. Cases: `{"id", "fn", "args"}`; errors are
//! `{"error": <PythonExcName>}`.

use dxf_backends::json::build_path;
use dxf_drawing::backend::{BackendInterface, BackendProps, ImageData};
use dxf_drawing::gfxproxy::{DxfGraphicProxy, VirtualSupport, WrappedEntity};
use dxf_drawing::pagelayout::{from_dxf_layout, PlotSettings};
use dxf_drawing::recorder::{Kind, Override, Player, Recorder};
use dxf_drawing::viewports::select_viewports;
use dxf_math::Matrix44;
use dxf_shapes::clipping_portal::pts;
use dxf_shapes::npshapes::{Path2d, Points2d, ShapeError, P2};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn p2(v: &Value) -> P2 {
    (f(&v[0]), f(&v[1]))
}

fn pts_of(v: &Value) -> Vec<P2> {
    v.as_array().unwrap().iter().map(p2).collect()
}

fn j2(p: P2) -> Value {
    json!([p.0, p.1])
}

fn j2s(v: &[P2]) -> Value {
    Value::Array(v.iter().map(|p| j2(*p)).collect())
}

fn props(v: &Value) -> BackendProps {
    BackendProps {
        color: v[0].as_str().unwrap().to_string(),
        lineweight: f(&v[1]),
        layer: v[2].as_str().unwrap().to_string(),
        pen: v[3].as_i64().unwrap(),
        handle: v[4].as_str().unwrap().to_string(),
    }
}

fn jprops(p: &BackendProps) -> Value {
    json!([p.color, p.lineweight, p.layer, p.pen, p.handle])
}

fn path_of(v: &Value) -> Result<Path2d, &'static str> {
    if let Some(vs) = v.get("from_vertices") {
        let verts = pts_of(vs);
        let close = v["close"].as_bool().unwrap();
        let first_last = || {
            let (a, b) = (verts[0], verts[verts.len() - 1]);
            dxf_shapes::npshapes::v2_isclose(a, b)
        };
        return Path2d::from_vertices(&verts, first_last, close).map_err(|e| e.name());
    }
    let ops: Vec<(char, Vec<P2>)> = v["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|op| {
            let a = op.as_array().unwrap();
            (a[0].as_str().unwrap().chars().next().unwrap(), a[1..].iter().map(p2).collect())
        })
        .collect();
    Ok(build_path(p2(&v["start"]), &ops))
}

fn jpath(p: &Path2d) -> Value {
    json!({"v": j2s(&p.v), "c": p.c})
}

fn matrix_of(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(f).collect()
}

#[derive(Default)]
struct Collector {
    out: Vec<Value>,
}

impl BackendInterface for Collector {
    fn configure(&mut self, _config: &Value) {}
    fn set_background(&mut self, color: &str) {
        self.out.push(json!(["bgcolor", color]));
    }
    fn draw_point(&mut self, pos: P2, p: &BackendProps) {
        self.out.push(json!(["point", j2(pos), jprops(p)]));
    }
    fn draw_line(&mut self, s: P2, e: P2, p: &BackendProps) {
        self.out.push(json!(["line", j2(s), j2(e), jprops(p)]));
    }
    fn draw_solid_lines(&mut self, lines: &[(P2, P2)], p: &BackendProps) {
        let l: Vec<Value> = lines.iter().map(|(a, b)| json!([j2(*a), j2(*b)])).collect();
        self.out.push(json!(["solid_lines", l, jprops(p)]));
    }
    fn draw_path(&mut self, path: &Path2d, p: &BackendProps) {
        self.out.push(json!(["path", jpath(path), jprops(p)]));
    }
    fn draw_filled_paths(&mut self, paths: &[Path2d], p: &BackendProps) {
        let l: Vec<Value> = paths.iter().map(jpath).collect();
        self.out.push(json!(["filled_path", l, jprops(p)]));
    }
    fn draw_filled_polygon(&mut self, points: &Points2d, p: &BackendProps) {
        self.out.push(json!(["filled_polygon", j2s(&points.v), jprops(p)]));
    }
    fn draw_image(&mut self, image: &ImageData, p: &BackendProps) {
        self.out.push(json!([
            "image",
            [image.width, image.height],
            image.transform.as_array(),
            j2s(&image.pixel_boundary_path.borrow().v),
            jprops(p)
        ]));
    }
    fn finalize(&mut self) {}
}

type P2Pair = (P2, P2);

fn kind_name(k: &Kind) -> &'static str {
    match k {
        Kind::Points(_) => "PointsRecord",
        Kind::SolidLines(_) => "SolidLinesRecord",
        Kind::Path(_) => "PathRecord",
        Kind::FilledPaths(_) => "FilledPathsRecord",
        Kind::Image { .. } => "ImageRecord",
    }
}

fn dump_records(player: &Player) -> Value {
    let recs = player.records.borrow();
    Value::Array(
        recs.iter()
            .map(|r| {
                let r = r.borrow();
                let data = match &r.kind {
                    Kind::Points(p) | Kind::SolidLines(p) => j2s(&p.v),
                    Kind::Path(p) => jpath(p),
                    Kind::FilledPaths(ps) => Value::Array(ps.iter().map(|p| jpath(&p.borrow())).collect()),
                    Kind::Image { boundary, image } => json!([j2s(&boundary.v), image.transform.as_array()]),
                };
                json!([kind_name(&r.kind), data, r.handle])
            })
            .collect(),
    )
}

fn jbbox(b: dxf_math::bbox::BBox) -> Value {
    if b.has_data() {
        json!([true, [b.min[0], b.min[1]], [b.max[0], b.max[1]]])
    } else {
        json!([false])
    }
}

fn shape_err(e: ShapeError) -> &'static str {
    e.name()
}

type Snapshot = (Vec<dxf_drawing::recorder::RecordRef>, Vec<dxf_drawing::recorder::PathRef>);

fn script(ops: &[Value]) -> Value {
    let mut rec = Recorder::new();
    let mut player: Option<Player> = None;
    let mut snap: Snapshot = (vec![], vec![]);
    let mut out: Vec<Value> = vec![];
    for op in ops {
        let o = op.as_array().unwrap();
        let name = o[0].as_str().unwrap();
        let r: Result<Value, &'static str> = (|| {
            match name {
                "background" => {
                    rec.set_background(o[1].as_str().unwrap());
                    Ok(Value::Null)
                }
                "point" => {
                    rec.draw_point(p2(&o[1]), &props(&o[2]));
                    Ok(Value::Null)
                }
                "line" => {
                    rec.draw_line(p2(&o[1]), p2(&o[2]), &props(&o[3]));
                    Ok(Value::Null)
                }
                "solid_lines" => {
                    let l: Vec<P2Pair> = o[1].as_array().unwrap().iter().map(|x| (p2(&x[0]), p2(&x[1]))).collect();
                    rec.draw_solid_lines(&l, &props(&o[2]));
                    Ok(Value::Null)
                }
                "path" => {
                    rec.draw_path(&path_of(&o[1])?, &props(&o[2]));
                    Ok(Value::Null)
                }
                "polygon" => {
                    rec.draw_filled_polygon(&Points2d { v: pts_of(&o[1]) }, &props(&o[2]));
                    Ok(Value::Null)
                }
                "filled_paths" => {
                    let ps: Result<Vec<Path2d>, _> = o[1].as_array().unwrap().iter().map(path_of).collect();
                    rec.draw_filled_paths(&ps?, &props(&o[2]));
                    Ok(Value::Null)
                }
                "image" => {
                    let m = Matrix44::from_slice(&matrix_of(&o[3])).map_err(|_| "ValueError")?;
                    let img = ImageData {
                        width: o[1].as_u64().unwrap() as usize,
                        height: o[2].as_u64().unwrap() as usize,
                        transform: m,
                        pixel_boundary_path: pts(pts_of(&o[4])).map_err(|e| e.name())?,
                        use_clipping_boundary: false,
                        remove_outside: true,
                    };
                    rec.draw_image(&img, &props(&o[5]));
                    Ok(Value::Null)
                }
                "player" => {
                    let p = rec.player();
                    player = Some(if o[1] == "copy" { p.copy() } else { p });
                    Ok(json!(player.as_ref().unwrap().has_shared_recordings))
                }
                "snapshot" => {
                    let p = player.as_ref().unwrap();
                    let recs = p.records.borrow().clone();
                    let mut paths = vec![];
                    for r in &recs {
                        if let Kind::FilledPaths(ps) = &r.borrow().kind {
                            paths.extend(ps.iter().cloned());
                        }
                    }
                    snap = (recs, paths);
                    Ok(Value::Null)
                }
                "ident" => {
                    let p = player.as_ref().unwrap();
                    let recs = p.records.borrow();
                    let v: Vec<Value> = recs
                        .iter()
                        .map(|r| {
                            let same = snap.0.iter().any(|s| Rc::ptr_eq(s, r));
                            let paths: Vec<bool> = match &r.borrow().kind {
                                Kind::FilledPaths(ps) => {
                                    ps.iter().map(|q| snap.1.iter().any(|s: &Rc<RefCell<Path2d>>| Rc::ptr_eq(s, q))).collect()
                                }
                                _ => vec![],
                            };
                            json!([same, paths])
                        })
                        .collect();
                    Ok(Value::Array(v))
                }
                "crop" => {
                    let p = player.as_mut().unwrap();
                    p.crop_rect(p2(&o[1]), p2(&o[2]), f(&o[3])).map_err(shape_err)?;
                    Ok(json!(p.records.borrow().len()))
                }
                "transform" => {
                    let p = player.as_mut().unwrap();
                    p.transform(&matrix_of(&o[1])).map_err(shape_err)?;
                    Ok(Value::Null)
                }
                "bbox" => Ok(jbbox(player.as_mut().unwrap().bbox().map_err(shape_err)?)),
                "records" => Ok(dump_records(player.as_ref().unwrap())),
                "replay" => {
                    let p = player.as_ref().unwrap();
                    let mut c = Collector::default();
                    let spec = &o[1];
                    if spec.is_null() {
                        p.replay(&mut c, None);
                    } else {
                        let new_props = spec.get("props").filter(|v| !v.is_null()).map(props);
                        let hide = spec.get("hide_layer").and_then(Value::as_str).map(str::to_string);
                        let over = move |bp: &BackendProps| Override {
                            is_visible: hide.as_deref() != Some(bp.layer.as_str()),
                            properties: new_props.clone().unwrap_or_else(|| bp.clone()),
                        };
                        p.replay(&mut c, Some(&over));
                    }
                    Ok(Value::Array(c.out))
                }
                other => panic!("op {other}"),
            }
        })();
        match r {
            Ok(v) => out.push(v),
            Err(e) => {
                out.push(json!({"error": e}));
                break;
            }
        }
    }
    Value::Array(out)
}

fn run(c: &Value) -> Value {
    let a = c["args"].as_array().unwrap();
    match c["fn"].as_str().unwrap() {
        "script" => script(a[0].as_array().unwrap()),
        "proxy" => {
            let support = match a[0].as_str().unwrap() {
                "method" => VirtualSupport::Method,
                "protocol" => VirtualSupport::Protocol,
                _ => VirtualSupport::None,
            };
            let ents = WrappedEntity {
                dxftype: a[1].as_str().unwrap().to_string(),
                layer: a[2].as_str().map(str::to_string),
                support,
                virtual_entities: a[4].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect(),
            };
            let mut p = DxfGraphicProxy::new(ents);
            let before = p.layer.clone();
            if let Some(l) = a[3].as_str() {
                p.set_layer(l);
            }
            let copy_err = p.copy().err().unwrap_or("");
            json!([p.dxftype(), before, p.layer, p.entity.layer, copy_err, p.virtual_entities()])
        }
        "viewports" => {
            let status: Vec<Option<i64>> = a[0].as_array().unwrap().iter().map(Value::as_i64).collect();
            json!(select_viewports(&status))
        }
        "page_from_layout" => {
            let d = PlotSettings::default();
            let g = |k: &str, dv: f64| a[0].get(k).and_then(Value::as_f64).unwrap_or(dv);
            let s = PlotSettings {
                paper_width: g("paper_width", d.paper_width),
                paper_height: g("paper_height", d.paper_height),
                top_margin: g("top_margin", d.top_margin),
                right_margin: g("right_margin", d.right_margin),
                bottom_margin: g("bottom_margin", d.bottom_margin),
                left_margin: g("left_margin", d.left_margin),
                plot_rotation: a[0].get("plot_rotation").and_then(Value::as_i64).unwrap_or(0),
            };
            let p = from_dxf_layout(&s);
            json!([p.width, p.height, p.units, [p.margins.top, p.margins.right, p.margins.bottom, p.margins.left], p.max_width, p.max_height])
        }
        other => panic!("fn {other}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).unwrap()).unwrap();
    let results: Vec<Value> = input["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| json!({"id": c["id"], "value": run(c)}))
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).unwrap();
}
