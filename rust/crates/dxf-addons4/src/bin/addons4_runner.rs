//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use dxf_addons4::browser;
use dxf_addons4::geo;
use dxf_addons4::meshex;
use dxf_addons4::mtext_surrogate::{Align, MTextSurrogate};
use dxf_addons4::openscad::{self, Auto, Operation, Script};
use dxf_math::{Matrix44, Vec3};
use dxf_render::mesh::{MeshBuilder};
use serde_json::{json, Value};
use std::fs;

type R = Result<Value, &'static str>;

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn pv(v: &Value) -> Vec3 {
    let a = v.as_array().expect("vec");
    Vec3::from_xyz(f(&a[0]), f(&a[1]), f(&a[2]))
}

fn jv(v: &Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn unhex(v: &Value) -> Vec<u8> {
    let s = v.as_str().expect("hex");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn mesh_of(v: &Value) -> MeshBuilder {
    let vertices = v["vertices"].as_array().expect("vertices").iter().map(pv).collect();
    let faces = v["faces"]
        .as_array()
        .expect("faces")
        .iter()
        .map(|f| f.as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect())
        .collect();
    MeshBuilder::from_parts(vertices, faces)
}

fn jmesh(m: &MeshBuilder) -> Value {
    json!({
        "vertices": m.vertices.iter().map(jv).collect::<Vec<_>>(),
        "faces": m.faces,
    })
}

fn pts2(v: &Value) -> Vec<(f64, f64)> {
    v.as_array().unwrap().iter().map(|p| (f(&p[0]), f(&p[1]))).collect()
}

fn mat(v: &Value) -> Matrix44 {
    let a: Vec<f64> = v.as_array().unwrap().iter().map(f).collect();
    Matrix44::from_slice(&a).unwrap()
}

fn script(ops: &Value) -> R {
    let mut s = Script::default();
    for op in ops.as_array().unwrap() {
        let o = op.as_array().unwrap();
        match o[0].as_str().unwrap() {
            "polyhedron" => s.add_polyhedron(&mesh_of(&o[1])),
            "polygon" => {
                let holes: Option<Vec<Vec<(f64, f64)>>> =
                    if o[2].is_null() { None } else { Some(o[2].as_array().unwrap().iter().map(pts2).collect()) };
                s.add_polygon(&pts2(&o[1]), holes.as_deref())?;
            }
            "multmatrix" => s.add_multmatrix(&mat(&o[1])),
            "translate" => s.add_translate(pv(&o[1])),
            "rotate" => s.add_rotate(f(&o[1]), f(&o[2]), f(&o[3])),
            "rotate_about_axis" => s.add_rotate_about_axis(f(&o[1]), pv(&o[2])),
            "scale" => s.add_scale(f(&o[1]), f(&o[2]), f(&o[3])),
            "resize" => {
                let auto = match &o[4] {
                    Value::Null => None,
                    Value::Bool(b) => Some(Auto::One(*b)),
                    a => {
                        let a = a.as_array().unwrap();
                        Some(Auto::Three([a[0].as_bool().unwrap(), a[1].as_bool().unwrap(), a[2].as_bool().unwrap()]))
                    }
                };
                s.add_resize(f(&o[1]), f(&o[2]), f(&o[3]), auto);
            }
            "mirror" => s.add_mirror(pv(&o[1]))?,
            "add" => s.add(o[1].as_str().unwrap().to_string()),
            other => panic!("unknown script op {other}"),
        }
    }
    Ok(json!(s.get_string()))
}

fn records(args: &[Value]) -> R {
    let mut r = meshex::Records::default();
    let mut out = vec![];
    for op in args[0].as_array().unwrap() {
        let o = op.as_array().unwrap();
        let res: R = match o[0].as_str().unwrap() {
            "add" => r.add(o[1].as_str().unwrap(), o[2].as_i64().unwrap()).map(|s| json!(s)),
            "add_dummy" => {
                r.add_dummy();
                Ok(Value::Null)
            }
            "get" => r.get(o[1].as_i64().unwrap()).map(|s| json!(s)),
            "update_all" => {
                r.update_all(o[1].as_str().unwrap(), o[2].as_str().unwrap());
                Ok(Value::Null)
            }
            "update_record" => r
                .update_record(o[1].as_i64().unwrap() - 1, o[2].as_str().unwrap(), o[3].as_str().unwrap())
                .map(|_| Value::Null),
            "nums" => Ok(json!([r.prev_num(), r.last_num(), r.next_num()])),
            "dumps" => Ok(json!(r.dumps())),
            other => panic!("unknown records op {other}"),
        };
        out.push(match res {
            Ok(v) => v,
            Err(e) => json!({"error": e}),
        });
    }
    Ok(Value::Array(out))
}

fn ifc_entity(v: &Value) -> meshex::IfcEntityType {
    match v.as_str().unwrap() {
        "POLY_FACE_SET" => meshex::IfcEntityType::PolygonFaceSet,
        "CLOSED_SHELL" => meshex::IfcEntityType::ClosedShell,
        _ => meshex::IfcEntityType::OpenShell,
    }
}

fn jattribs(a: &dxf_addons4::mtext_surrogate::TextAttribs) -> Value {
    json!({
        "text": a.text, "insert": jv(&a.insert), "align_point": jv(&a.align_point),
        "layer": a.layer, "color": a.color, "style": a.style, "height": a.height,
        "width": a.width, "text_generation_flag": a.text_generation_flag,
        "rotation": a.rotation, "oblique": a.oblique, "halign": a.halign, "valign": a.valign,
    })
}

/// args: [text, insert, kwargs, ops]; ops: ["render"] | ["get", name] | ["set", name, v] | ["contains", name]
fn surrogate(a: &[Value]) -> R {
    let k = &a[2];
    let kf = |n: &str, d: f64| k.get(n).map(f).unwrap_or(d);
    let ks = |n: &str, d: &str| k.get(n).and_then(Value::as_str).unwrap_or(d).to_string();
    let ki = |n: &str, d: i64| k.get(n).and_then(Value::as_i64).unwrap_or(d);
    let insert = {
        let p = a[1].as_array().unwrap();
        Vec3::from_xyz(f(&p[0]), f(&p[1]), p.get(2).map(f).unwrap_or(0.0))
    };
    let align = Align::from_int(ki("align", 1)).ok_or("AssertionError")?;
    let mut m = MTextSurrogate::new(
        a[0].as_str().unwrap(),
        insert,
        kf("line_spacing", 1.5),
        align,
        kf("char_height", 1.0),
        &ks("style", "STANDARD"),
        kf("oblique", 0.0),
        kf("rotation", 0.0),
        kf("width_factor", 1.0),
        ki("mirror", 0),
        &ks("layer", "0"),
        ki("color", 256),
    );
    let mut out = vec![];
    for op in a[3].as_array().unwrap() {
        let o = op.as_array().unwrap();
        let r: R = match o[0].as_str().unwrap() {
            "render" => Ok(Value::Array(m.render().iter().map(jattribs).collect())),
            "get" => m.get_attr(o[1].as_str().unwrap()),
            "set" => m.set_attr(o[1].as_str().unwrap(), &o[2]).map(|_| Value::Null),
            "contains" => Ok(json!(m.contains(o[1].as_str().unwrap()))),
            other => panic!("unknown op {other}"),
        };
        out.push(match r {
            Ok(v) => v,
            Err(e) => json!({"error": e}),
        });
    }
    Ok(Value::Array(out))
}

fn geo_case(a: &[Value]) -> R {
    let places = |v: &Value| v.as_i64().unwrap_or(6);
    match a[0].as_str().unwrap() {
        "parse" => geo::parse(&a[1]),
        "parse_polygon" => geo::parse_polygon(&a[1]),
        "is_coordinate_sequence" => geo::is_coordinate_sequence(&a[1]).map(|b| json!(b)),
        "rebuild" => geo::rebuild(&geo::parse(&a[1])?, places(&a[2])),
        "iter" => {
            let mut root = geo::parse(&a[1])?;
            let mut out = vec![];
            geo::walk(&mut root, &mut |e| {
                out.push(e.clone());
                Ok(())
            })?;
            Ok(Value::Array(out))
        }
        "filter" => {
            let mut root = a[1].clone();
            let pred: &dyn Fn(&Value) -> bool = &|m| m["type"] == "Point";
            geo::filter(&mut root, pred)?;
            Ok(root)
        }
        "transform" => {
            let mut root = geo::parse(&a[1])?;
            match a[2].as_str().unwrap() {
                "crs_to_wcs" => {
                    let m = mat(&a[3]);
                    geo::apply(&mut root, &geo::crs_to_wcs(&m))?;
                }
                "wcs_to_crs" => {
                    let m = mat(&a[3]);
                    geo::apply(&mut root, &geo::wcs_to_crs(&m))?;
                }
                "globe_to_map" => geo::apply(&mut root, &geo::wgs84_4326_to_3395)?,
                "map_to_globe" => geo::apply(&mut root, &|v| geo::wgs84_3395_to_4326(v, 1e-6))?,
                other => panic!("unknown transform {other}"),
            }
            Ok(root)
        }
        "iter_features" => {
            let root = geo::parse(&a[1])?;
            geo::iter_features(&root).map(|v| Value::Array(v.into_iter().map(|(f, g)| json!([f, g])).collect()))
        }
        "linear_ring" => {
            let pts = a[1].as_array().unwrap().iter().map(pv).collect();
            geo::linear_ring(pts, a[2].as_bool().unwrap()).map(|v| Value::Array(v.iter().map(jv).collect()))
        }
        "polygon_mapping" => {
            let pts = a[1].as_array().unwrap().iter().map(pv).collect();
            let holes = a[2].as_array().unwrap().iter().map(|h| h.as_array().unwrap().iter().map(pv).collect()).collect();
            geo::polygon_mapping(pts, holes)
        }
        "join" => geo::join_multi_single_type_mappings(a[1].as_array().unwrap()),
        "mapping" => geo::mapping(&a[1], f(&a[2]), a[3].as_bool().unwrap()),
        "collection" => geo::collection(a[1].as_array().unwrap(), f(&a[2]), a[3].as_bool().unwrap()),
        "proxy" => {
            let m = match a[1].as_array() {
                Some(l) => geo::collection(l, f(&a[2]), a[3].as_bool().unwrap())?,
                None => geo::mapping(&a[1], f(&a[2]), a[3].as_bool().unwrap())?,
            };
            geo::rebuild(&m, 6)
        }
        "dxf_entities" => {
            let root = geo::parse(&a[1])?;
            geo::to_dxf_entities(&root, a[2].as_i64().unwrap(), &a[3], a[4].as_bool().unwrap()).map(Value::Array)
        }
        "wgs84_4326_to_3395" => Ok(jv(&geo::wgs84_4326_to_3395(pv(&a[1])))),
        "wgs84_3395_to_4326" => Ok(jv(&geo::wgs84_3395_to_4326(pv(&a[1]), f(&a[2])))),
        "dms2dd" => Ok(json!(geo::dms2dd(f(&a[1]), f(&a[2]), f(&a[3])))),
        "dd2dms" => {
            let (d, m, s) = geo::dd2dms(f(&a[1]));
            Ok(json!([d, m, s]))
        }
        other => panic!("unknown geo op {other}"),
    }
}

fn run(c: &Value) -> Value {
    let a = c["args"].as_array().expect("args");
    let r: R = match c["fn"].as_str().expect("fn") {
        "stl_loads" => meshex::stl_loads(a[0].as_str().unwrap()).map(|m| jmesh(&m)),
        "stl_loadb" => meshex::stl_loadb(&unhex(&a[0])).map(|m| jmesh(&m)),
        "off_loads" => meshex::off_loads(a[0].as_str().unwrap()).map(|m| jmesh(&m)),
        "obj_loads" => meshex::obj_loads(a[0].as_str().unwrap()).map(|ms| Value::Array(ms.iter().map(jmesh).collect())),
        "stl_dumps" => meshex::stl_dumps(&mesh_of(&a[0])).map(|s| json!(s)),
        "stl_dumpb" => meshex::stl_dumpb(&mesh_of(&a[0])).map(|b| json!(hex(&b))),
        "off_dumps" => Ok(json!(meshex::off_dumps(&mesh_of(&a[0])))),
        "obj_dumps" => Ok(json!(meshex::obj_dumps(&mesh_of(&a[0])))),
        "scad_dumps" => Ok(json!(meshex::scad_dumps(&mesh_of(&a[0])))),
        "ply_dumpb" => meshex::ply_dumpb(&mesh_of(&a[0])).map(|b| json!(hex(&b))),
        "guid_compress" => meshex::guid_compress(a[0].as_str().unwrap()).map(|s| json!(s)),
        "ifc4_dumps" => {
            // the header date and the random GUIDs are normalised by the test
            let color = [f(&a[3][0]), f(&a[3][1]), f(&a[3][2])];
            meshex::ifc4_dumps(&mesh_of(&a[0]), ifc_entity(&a[1]), a[2].as_str().unwrap(), color).map(|s| json!(s))
        }
        "records" => records(a),
        "mtext_surrogate" => surrogate(a),
        "mtxpl_explode" => dxf_addons4::mtxpl::explode(&a[0]).map_err(|e| Box::leak(e.into_boxed_str()) as &'static str),
        "str_matrix44" => Ok(json!(openscad::str_matrix44(&mat(&a[0])))),
        "str_polygon" => {
            let holes: Option<Vec<Vec<(f64, f64)>>> =
                if a[1].is_null() { None } else { Some(a[1].as_array().unwrap().iter().map(pts2).collect()) };
            openscad::str_polygon(&pts2(&a[0]), holes.as_deref()).map(|s| json!(s))
        }
        "script" => script(&a[0]),
        "boolean_operation" => {
            let op = match a[0].as_str().unwrap() {
                "union" => Operation::Union,
                "difference" => Operation::Difference,
                _ => Operation::Intersection,
            };
            Ok(json!(openscad::boolean_operation(op, &mesh_of(&a[1]), &mesh_of(&a[2]))))
        }
        "geo" => geo_case(a),
        "compile_tags" => Ok(browser::compile_case(&a[0])),
        "structure" => browser::structure_case(&a[0], a[1].as_bool().unwrap()),
        "index" => browser::index_case(&a[0], a[1].as_bool().unwrap(), &a[2]),
        "row" => Ok(browser::row_case(&a[0], a[1].as_i64().unwrap(), a[2].as_i64().unwrap())),
        "history" => Ok(browser::history_case(&a[0])),
        "search" => Ok(browser::search_case(&a[0], &a[1])),
        "bookmarks" => Ok(browser::bookmarks_case(&a[0])),
        "reflink" => Ok(json!(browser::get_reference_link(a[0].as_str().unwrap()))),
        other => panic!("unknown fn {other}"),
    };
    match r {
        Ok(v) => v,
        Err(e) => json!({"error": e}),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(|c| json!({"id": c["id"], "value": run(c)})).collect();
    fs::write(&args[2], serde_json::to_string_pretty(&json!({"results": results})).expect("serialize")).expect("write output");
}
