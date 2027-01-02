//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use dxf_math::Vec3;
use dxf_math::Matrix44;
use dxf_math::ucs::Ucs;
use dxf_render::{forms, hatching, menger};
use dxf_render::mesh::{self, Face, Kind, MeshBuilder};
use serde_json::{json, Value};
use std::fs;

type R = Result<Value, &'static str>;

fn f(v: &Value) -> f64 {
    if let Some(x) = v.as_f64() {
        return x;
    }
    match v.as_str() {
        Some("nan") => f64::NAN,
        Some("inf") => f64::INFINITY,
        Some("-inf") => f64::NEG_INFINITY,
        _ => panic!("number"),
    }
}

fn i(v: &Value) -> i64 {
    v.as_i64().expect("int")
}

fn opt_f(v: &Value) -> Option<f64> {
    if v.is_null() {
        None
    } else {
        Some(f(v))
    }
}

fn pv(v: &Value) -> Vec3 {
    let a = v.as_array().expect("vec");
    Vec3::from_xyz(f(&a[0]), f(&a[1]), f(&a[2]))
}

fn pvs(v: &Value) -> Vec<Vec3> {
    v.as_array().expect("vecs").iter().map(pv).collect()
}

fn jf(x: f64) -> Value {
    if x.is_nan() {
        return json!("nan");
    }
    if x.is_infinite() {
        return if x.is_sign_positive() { json!("inf") } else { json!("-inf") };
    }
    json!(x)
}

fn jv(v: &Vec3) -> Value {
    json!([jf(v.x), jf(v.y), jf(v.z)])
}

fn jvs(vs: &[Vec3]) -> Value {
    Value::Array(vs.iter().map(jv).collect())
}

fn jmesh(m: &MeshBuilder) -> Value {
    json!({"vertices": jvs(&m.vertices), "faces": m.faces})
}

fn jdefs(d: &[(Vec3, f64)]) -> Value {
    Value::Array(d.iter().map(|(l, n)| json!([jv(l), jf(*n)])).collect())
}

fn jprofiles(ps: &[Vec<Vec3>]) -> Value {
    Value::Array(ps.iter().map(|p| jvs(p)).collect())
}

fn pprofiles(v: &Value) -> Vec<Vec<Vec3>> {
    v.as_array().expect("profiles").iter().map(pvs).collect()
}

fn pframe(v: &Value) -> Result<Ucs, &'static str> {
    let a = v.as_array().expect("frame");
    Ucs::new(pv(&a[3]), Some(pv(&a[0])), Some(pv(&a[1])), Some(pv(&a[2]))).map_err(gerr)
}

fn jframe(u: &Ucs) -> Value {
    json!([jv(&u.ux()), jv(&u.uy()), jv(&u.uz()), jv(&u.origin())])
}

fn gerr(e: dxf_math::constructions::GeoError) -> &'static str {
    e.name()
}

fn b(v: &Value) -> bool {
    if let Some(x) = v.as_bool() { return x; }
    if let Some(x) = v.as_i64() { return x != 0; }
    if let Some(x) = v.as_f64() { return x != 0.0; }
    panic!("bool")
}

fn wrap(r: R) -> Value {
    match r {
        Ok(v) => v,
        Err(e) => json!({"error": e}),
    }
}

fn idx(v: &Value) -> Vec<usize> {
    v.as_array().expect("idx").iter().map(|x| x.as_u64().expect("index") as usize).collect()
}

fn faces_of(v: &Value) -> Vec<Face> {
    v.as_array().expect("faces").iter().map(idx).collect()
}

fn edge_stats_json(faces: &[Face]) -> Value {
    let st = mesh::get_edge_stats(faces);
    Value::Array(st.iter().map(|(k, v)| json!([k.0, k.1, v.0, v.1])).collect())
}

fn mesh_json(m: &MeshBuilder) -> Value {
    json!({"vertices": jvs(&m.vertices), "faces": m.faces})
}

fn matrix(v: &Value) -> Matrix44 {
    let vals: Vec<f64> = v.as_array().expect("m").iter().map(f).collect();
    Matrix44::from_slice(&vals).expect("16 values")
}

fn kind_of(s: &str) -> Kind {
    match s {
        "merger" => Kind::Merger,
        "average" => Kind::Average,
        _ => Kind::Plain,
    }
}

fn fod_json(m: &MeshBuilder, reference: usize, want_out: bool) -> R {
    let fod = mesh::FaceOrientationDetector::new(m, reference)?;
    let mut d = json!({
        "count": [fod.count().0, fod.count().1],
        "manifold": fod.is_manifold,
        "uniform": fod.has_uniform_face_normals(),
        "reachable": fod.all_reachable(),
        "closed": fod.is_closed_surface(),
        "forward": fod.forward,
        "backward": fod.backward,
    });
    if want_out {
        d["outwards"] = json!(fod.is_reference_face_pointing_outwards(m)?);
    }
    Ok(d)
}

fn diag_json(m: &MeshBuilder) -> R {
    let stats = mesh::get_edge_stats(&m.faces);
    Ok(json!({
        "n_vertices": m.vertices.len(),
        "n_faces": m.faces.len(),
        "n_edges": stats.len(),
        "euler": m.vertices.len() as i64 - stats.len() as i64 + m.faces.len() as i64,
        "balance_broken": mesh::edge_balance_broken(&stats),
        "manifold": mesh::is_manifold(&stats),
        "closed": mesh::is_closed_surface(&stats),
        "total_edges": stats.values().map(|e| e.0).sum::<i64>(),
        "edges": stats.keys().map(|e| json!([e.0, e.1])).collect::<Vec<_>>(),
        "stats": edge_stats_json(&m.faces),
        "estimate": mesh::estimate_face_normals_direction(&m.vertices, &m.faces),
        "nonplanar": mesh::has_non_planar_faces(m)?,
        "volume": mesh::volume(m)?,
        "area": mesh::surface_area(m)?,
        "centroid": jv(&mesh::centroid(m)),
        "normals": jvs(&m.face_normals()?),
    }))
}

fn tess_json(fs: Vec<Vec<Vec3>>) -> Value {
    Value::Array(fs.iter().map(|f| jvs(f)).collect())
}

fn script(ops: &[Value]) -> R {
    let mut m: Option<MeshBuilder> = None;
    let mut out: Vec<Value> = vec![];
    for op in ops {
        let op = op.as_array().expect("op");
        let name = op[0].as_str().expect("op name");
        let a = &op[1..];
        macro_rules! cur {
            () => {
                m.as_mut().expect("mesh")
            };
        }
        match name {
            "new" => m = Some(MeshBuilder::new(kind_of(a[0].as_str().unwrap()), i(&a[1]) as usize)),
            "cube" => m = Some(mesh::cube(a[0].as_bool().unwrap())),
            "set" => m = Some(MeshBuilder::from_parts(pvs(&a[0]), faces_of(&a[1]))),
            "add_face" => cur!().add_face(&pvs(&a[0])),
            "add_vertices" => out.push(json!(cur!().add_vertices(&pvs(&a[0])))),
            "add_mesh" => {
                let vs = if a[0].is_null() { None } else { Some(pvs(&a[0])) };
                cur!().add_mesh(vs.as_deref(), &faces_of(&a[1]))?;
            }
            "add_other" => {
                let mut other = mesh::cube(a[0].as_bool().unwrap());
                if !a[1].is_null() {
                    other.translate(pv(&a[1]));
                }
                cur!().add_mesh(Some(&other.vertices), &other.faces)?;
            }
            "from_builder" => {
                let k = kind_of(a[0].as_str().unwrap());
                let src = cur!().clone();
                m = Some(if k == Kind::Plain { src.copy_plain() } else { MeshBuilder::rebuilt(k, i(&a[1]) as usize, &src)? });
            }
            "transform" => cur!().transform(&matrix(&a[0])),
            "translate" => cur!().translate(pv(&a[0])),
            "scale" => {
                let s = pv(&a[0]);
                cur!().scale(s.x, s.y, s.z)
            }
            "scale_uniform" => cur!().scale_uniform(f(&a[0])),
            "rotate_x" => cur!().rotate_x(f(&a[0])),
            "rotate_y" => cur!().rotate_y(f(&a[0])),
            "rotate_z" => cur!().rotate_z(f(&a[0])),
            "rotate_axis" => cur!().rotate_axis(pv(&a[0]), f(&a[1]))?,
            "flip" => cur!().flip_normals(),
            "normalize_faces" => cur!().normalize_faces(),
            "optimize" => m = Some(cur!().optimize_vertices(i(&a[0]) as usize)?),
            "subdivide" => m = Some(cur!().subdivide(i(&a[0]), a[1].as_bool().unwrap())?),
            "merge_coplanar" => m = Some(cur!().merge_coplanar_faces(i(&a[0]))?),
            "mesh_tessellation" => m = Some(cur!().mesh_tessellation(i(&a[0]) as usize)?),
            "unify_ref" => m = Some(mesh::unify_face_normals_by_reference(cur!(), i(&a[0]) as usize, a[1].as_bool().unwrap())?),
            "unify_majority" => m = Some(mesh::unify_face_normals_by_majority(cur!())?),
            "normalize_mesh" => m = Some(mesh::normalize_mesh(cur!())?),
            "emit" => out.push(mesh_json(cur!())),
            "separate" => out.push(Value::Array(mesh::separate_meshes(cur!())?.iter().map(mesh_json).collect())),
            "separate_pick" => {
                let mut parts = mesh::separate_meshes(cur!())?;
                m = Some(parts.swap_remove(i(&a[0]) as usize));
            }
            "bbox" => out.push(match cur!().bbox() {
                Some((lo, hi)) => json!([jv(&lo), jv(&hi)]),
                None => Value::Null,
            }),
            "face_vertices" => out.push(jvs(&cur!().get_face_vertices(i(&a[0]) as usize)?)),
            "face_normal" => out.push(jv(&cur!().get_face_normal(i(&a[0]) as usize)?)),
            "face_normals" => out.push(jvs(&cur!().face_normals()?)),
            "tessellation" => out.push(tess_json(cur!().tessellation(i(&a[0]) as usize)?)),
            "subdivide_ngons" => out.push(tess_json(cur!().subdivide_ngons(i(&a[0]) as usize)?)),
            "index" => out.push(json!(cur!().index(pv(&a[0]))?)),
            "ledger_len" => out.push(json!(cur!().ledger_len())),
            "diag" => out.push(diag_json(cur!())?),
            "fod" => out.push(fod_json(cur!(), i(&a[0]) as usize, a[1].as_bool().unwrap())?),
            "has_nonplanar" => out.push(json!(mesh::has_non_planar_faces(cur!())?)),
            "after_transform" => out.push(json!(mesh::face_normals_after_transformation(&matrix(&a[0]))?)),
            other => panic!("unknown op {other}"),
        }
    }
    Ok(Value::Array(out))
}

fn run(c: &Value) -> Value {
    let fn_ = c["fn"].as_str().expect("fn");
    let a = c["args"].as_array().expect("args");
    wrap(run_inner(fn_, a))
}

fn run_inner(fn_: &str, a: &[Value]) -> R {
    match fn_ {
        "circle" => forms::circle(i(&a[0]), f(&a[1]), f(&a[2]), a[3].as_bool().unwrap()).map(|v| jvs(&v)),
        "ellipse" => forms::ellipse(i(&a[0]), f(&a[1]), f(&a[2]), f(&a[3]), f(&a[4]), f(&a[5])).map(|v| jvs(&v)),
        "euler_spiral" => forms::euler_spiral(i(&a[0]), f(&a[1]), f(&a[2]), f(&a[3])).map(|v| jvs(&v)),
        "square" => Ok(jvs(&forms::square(f(&a[0]), a[1].as_bool().unwrap()))),
        "box" => Ok(jvs(&forms::boxf(f(&a[0]), f(&a[1]), a[2].as_bool().unwrap()))),
        "open_arrow" => forms::open_arrow(f(&a[0]), f(&a[1])).map(|v| jvs(&v)),
        "arrow2" => forms::arrow2(f(&a[0]), f(&a[1]), f(&a[2])).map(|v| jvs(&v)),
        "ngon" => forms::ngon(i(&a[0]), opt_f(&a[1]), opt_f(&a[2]), f(&a[3]), f(&a[4]), a[5].as_bool().unwrap())
            .map(|v| jvs(&v)),
        "star" => forms::star(i(&a[0]), f(&a[1]), f(&a[2]), f(&a[3]), f(&a[4]), a[5].as_bool().unwrap())
            .map(|v| jvs(&v)),
        "gear" => forms::gear(i(&a[0]), f(&a[1]), f(&a[2]), f(&a[3]), f(&a[4]), f(&a[5]), a[6].as_bool().unwrap())
            .map(|v| jvs(&v)),
        "turtle" => {
            let st = a[1].as_array().unwrap();
            forms::turtle(a[0].as_str().unwrap(), (f(&st[0]), f(&st[1])), f(&a[2]))
                .map(|v| Value::Array(v.iter().map(|p| json!([jf(p.0), jf(p.1)])).collect()))
        }
        "translate" => Ok(jvs(&forms::translate(&pvs(&a[0]), pv(&a[1])))),
        "rotate" => Ok(jvs(&forms::rotate(&pvs(&a[0]), f(&a[1]), a[2].as_bool().unwrap()))),
        "scale" => Ok(jvs(&forms::scale(&pvs(&a[0]), pv(&a[1])))),
        "close_polygon" => forms::close_polygon(&pvs(&a[0]), f(&a[1]), f(&a[2])).map(|v| jvs(&v)),
        "helix" => forms::helix(f(&a[0]), f(&a[1]), f(&a[2]), i(&a[3]), a[4].as_bool().unwrap()).map(|v| jvs(&v)),
        "script" => script(a[0].as_array().expect("ops")),
        "merge_connected_paths" => mesh::merge_connected_paths(&idx(&a[0]), &idx(&a[1])).map(|v| json!(v)),
        "merge_full_patch" => Ok(json!(mesh::merge_full_patch(&idx(&a[0]), &idx(&a[1])))),
        "remove_colinear" => mesh::remove_colinear_face_vertices(&pvs(&a[0])).map(|v| jvs(&v)),
        "edge_stats" => Ok(edge_stats_json(&faces_of(&a[0]))),
        "all_edges" => Ok(json!(mesh::all_edges(&faces_of(&a[0])).iter().map(|e| [e.0, e.1]).collect::<Vec<_>>())),
        "open_faces" => Ok(json!(mesh::open_faces(&faces_of(&a[0])))),
        "normalize_faces" => Ok(json!(mesh::normalize_faces(&faces_of(&a[0]), a[1].as_bool().unwrap()))),
        "volume6" => Ok(json!(mesh::volume6(pv(&a[0]), pv(&a[1]), pv(&a[2])))),
        "area_3d" => mesh::area_3d(&pvs(&a[0])).map(|v| json!(v)),
        "estimate" => Ok(json!(mesh::estimate_face_normals_direction(&pvs(&a[0]), &faces_of(&a[1])))),
        "away" => mesh::have_away_pointing_normals(&pvs(&a[0]), &pvs(&a[1])).map(|v| json!(v)),
        "cube" => Ok(jmesh(&forms::cube(b(&a[0])))),
        "extrude" => forms::extrude(&pvs(&a[0]), &pvs(&a[1]), b(&a[2]), b(&a[3])).map(|m| jmesh(&m)),
        "partial_path_factors" => forms::partial_path_factors(&pvs(&a[0])).map(|v| Value::Array(v.iter().map(|x| jf(*x)).collect())),
        "divide_path" => forms::divide_path_into_steps(&pvs(&a[0]), f(&a[1])).map(|v| jvs(&v)),
        "extrude_twist_scale" => forms::extrude_twist_scale(
            &pvs(&a[0]), &pvs(&a[1]), f(&a[2]), f(&a[3]), f(&a[4]), b(&a[5]), b(&a[6]), b(&a[7]),
        )
        .map(|m| jmesh(&m)),
        "cylinder" => forms::cylinder(i(&a[0]), f(&a[1]), opt_f(&a[2]), pv(&a[3]), b(&a[4])).map(|m| jmesh(&m)),
        "cone" => forms::cone(i(&a[0]), f(&a[1]), pv(&a[2]), b(&a[3])).map(|m| jmesh(&m)),
        "cylinder_2p" => forms::cylinder_2p(i(&a[0]), f(&a[1]), pv(&a[2]), pv(&a[3]), b(&a[4])).map(|m| jmesh(&m)),
        "cone_2p" => forms::cone_2p(i(&a[0]), f(&a[1]), pv(&a[2]), pv(&a[3]), b(&a[4])).map(|m| jmesh(&m)),
        "from_profiles_linear" => {
            forms::from_profiles_linear(&pprofiles(&a[0]), b(&a[1]), b(&a[2]), b(&a[3])).map(|m| jmesh(&m))
        }
        "spline_interpolation" => {
            forms::spline_interpolation(&pvs(&a[0]), i(&a[1]), a[2].as_str().unwrap(), i(&a[3])).map(|v| jvs(&v))
        }
        "spline_interpolated_profiles" => {
            forms::spline_interpolated_profiles(&pprofiles(&a[0]), i(&a[1])).map(|p| jprofiles(&p))
        }
        "from_profiles_spline" => {
            forms::from_profiles_spline(&pprofiles(&a[0]), i(&a[1]), b(&a[2]), b(&a[3]), b(&a[4])).map(|m| jmesh(&m))
        }
        "rotation_form" => forms::rotation_form(i(&a[0]), &pvs(&a[1]), f(&a[2]), pv(&a[3]), b(&a[4])).map(|m| jmesh(&m)),
        "sphere" => forms::sphere(i(&a[0]), i(&a[1]), f(&a[2]), b(&a[3])).map(|m| jmesh(&m)),
        "torus" => forms::torus(i(&a[0]), i(&a[1]), f(&a[2]), f(&a[3]), f(&a[4]), f(&a[5]), b(&a[6])).map(|m| jmesh(&m)),
        "reference_frame_z" => forms::reference_frame_z(pv(&a[0]), pv(&a[1])).map(|u| jframe(&u)).map_err(gerr),
        "reference_frame_ext" => {
            let frame = pframe(&a[0])?;
            forms::reference_frame_ext(&frame, pv(&a[1])).map(|u| jframe(&u)).map_err(gerr)
        }
        "make_next_reference_frame" => {
            let frame = pframe(&a[0])?;
            forms::make_next_reference_frame(&frame, pv(&a[1]), pv(&a[2])).map(|u| jframe(&u)).map_err(gerr)
        }
        "intersection_profiles" => forms::intersection_profiles(&pprofiles(&a[0]), &pprofiles(&a[1])).map(|p| jprofiles(&p)),
        "sweep_profile" => forms::sweep_profile(&pvs(&a[0]), &pvs(&a[1])).map(|p| jprofiles(&p)),
        "debug_sweep_profiles" => forms::debug_sweep_profiles(&pvs(&a[0]), &pvs(&a[1]), b(&a[2])).map(|p| jprofiles(&p)),
        "sweep" => forms::sweep(&pvs(&a[0]), &pvs(&a[1]), b(&a[2]), b(&a[3]), b(&a[4])).map(|m| jmesh(&m)),
        "menger" => (|| {
            let defs = menger::menger_sponge(pv(&a[0]), f(&a[1]), i(&a[2]), i(&a[3]))?;
            let cubes = menger::menger_cubes(&defs)?;
            Ok(json!({
                "defs": jdefs(&defs),
                "vertices": menger::menger_vertices(&defs).iter().map(|v| jvs(v)).collect::<Vec<_>>(),
                "cubes": cubes.iter().map(jmesh).collect::<Vec<_>>(),
                "mesh": jmesh(&menger::menger_mesh(&defs)?),
            }))
        })(),
        "sierpinski" => (|| {
            let sides = i(&a[3]);
            let defs = menger::sierpinski_pyramid(pv(&a[0]), f(&a[1]), i(&a[2]), sides)?;
            let pyramids = menger::sierpinski_pyramids(&defs, sides)?;
            Ok(json!({
                "defs": jdefs(&defs),
                "vertices": menger::sierpinski_vertices(&defs, sides)?.iter().map(|v| jvs(v)).collect::<Vec<_>>(),
                "faces": menger::sierpinski_faces(sides)?,
                "pyramids": pyramids.iter().map(jmesh).collect::<Vec<_>>(),
                "mesh": jmesh(&menger::sierpinski_mesh(&defs, sides)?),
            }))
        })(),
        "connection_faces" => forms::connection_faces(&pvs(&a[0]), &pvs(&a[1]), b(&a[2]))
            .map(|fs| Value::Array(fs.iter().map(|f| jvs(f)).collect())),
        name if name.starts_with("mesh_") => mesh_dispatch(name, a),
        name if name.starts_with("hatch_")
            || matches!(name, "signed_distance" | "intersect_line" | "intersect_cubic_bezier_curve" | "intersect_polygon" | "intersect_path" | "pattern_render" | "pattern_render_full" | "pattern_render_offset" | "pattern_baselines")
            => hatch_dispatch(name, a),
        other => panic!("unknown fn {other}"),
    }
}

fn p2(v: &Value) -> dxf_math::vec2::Vec2 {
    let a = v.as_array().expect("vec2");
    dxf_math::vec2::Vec2::from_xy(f(&a[0]), f(&a[1]))
}

fn fs_of(v: &Value) -> Vec<f64> {
    v.as_array().expect("floats").iter().map(f).collect()
}

fn j2(v: dxf_math::vec2::Vec2) -> Value {
    json!([jf(v.x), jf(v.y)])
}

fn baseline_of(v: &Value) -> Result<hatching::HatchBaseLine, &'static str> {
    let a = v.as_array().expect("baseline");
    hatching::HatchBaseLine::new(p2(&a[0]), p2(&a[1]), p2(&a[2]), &fs_of(&a[3]), f(&a[4])).map_err(|e| e.name())
}

fn jlines(ls: &[hatching::Line]) -> Value {
    Value::Array(ls.iter().map(|l| json!([j2(l.start), j2(l.end), jf(l.distance)])).collect())
}

fn jsegs(ls: &[hatching::Seg]) -> Value {
    Value::Array(ls.iter().map(|(s, e)| json!([j2(*s), j2(*e)])).collect())
}

fn jip(ip: &hatching::Intersection) -> Value {
    json!([ip.kind as i32, j2(ip.p0), j2(ip.p1)])
}

fn jip_legacy(ip: &hatching::Intersection) -> Value {
    if ip.kind == hatching::IntersectionType::None {
        json!([ip.kind as i32, Value::Null])
    } else {
        json!([ip.kind as i32, j2(ip.p0)])
    }
}

fn hpath_of(v: &Value) -> hatching::HPath {
    let a = v.as_array().expect("path");
    let cmds = a[1]
        .as_array()
        .expect("cmds")
        .iter()
        .map(|c| {
            let c = c.as_array().expect("cmd");
            match c[0].as_str().unwrap() {
                "move" => hatching::PathCmd::Move(pv(&c[1])),
                "line" => hatching::PathCmd::Line(pv(&c[1])),
                "c3" => hatching::PathCmd::Curve3 { end: pv(&c[1]), ctrl: pv(&c[2]) },
                _ => hatching::PathCmd::Curve4 { end: pv(&c[1]), ctrl1: pv(&c[2]), ctrl2: pv(&c[3]) },
            }
        })
        .collect();
    hatching::HPath { start: pv(&a[0]), cmds }
}


fn hatch_dispatch(name: &str, a: &[Value]) -> R {
    use hatching as h;
    match name {
        "hatch_baseline" => {
            let b = baseline_of(&a[0])?;
            Ok(json!([jf(b.normal_distance), j2(b.direction)]))
        }
        "hatch_intersect_line" => {
            let b = baseline_of(&a[0])?;
            let hl = b.hatch_line(f(&a[1]));
            let (pa, pb) = (p2(&a[2]), p2(&a[3]));
            let (da, db) = match (opt_f(&a[4]), opt_f(&a[5])) {
                (Some(x), Some(y)) => (x, y),
                _ => (b.signed_distance(pa), b.signed_distance(pb)),
            };
            Ok(jip_legacy(&hl.intersect_line(pa, pb, da, db)))
        }
        "hatch_intersect_bezier" => {
            let b = baseline_of(&a[0])?;
            let cp: Vec<Vec3> = pvs(&a[2]);
            let cp: [Vec3; 4] = [cp[0], cp[1], cp[2], cp[3]];
            Ok(Value::Array(match b.hatch_line(f(&a[1])).intersect_cubic_bezier_curve(&cp) {
                Ok(v) => v.iter().map(jip_legacy).collect(),
                Err(e) => return Ok(json!({"error": e.name()})),
            }))
        }
        "hatch_polygons" => {
            let b = baseline_of(&a[0])?;
            let polys: Vec<Vec<_>> = a[1].as_array().unwrap().iter().map(|p| p.as_array().unwrap().iter().map(p2).collect()).collect();
            let max_i = if a.len() > 2 && !a[2].is_null() { a[2].as_i64().or_else(|| a[2].as_f64().map(|v| v as i64)).unwrap_or(i64::MAX) } else { i64::MAX };
            let term_after = if a.len() > 3 && !a[3].is_null() { a[3].as_i64().or_else(|| a[3].as_f64().map(|v| v as i64)) } else { None };
            let mut term_count = term_after;
            let mut term_fn = || -> bool {
                match term_count.as_mut() {
                    None => false,
                    Some(n) => { if *n <= 0 { return true; } *n -= 1; false }
                }
            };
            let mut term_opt: Option<&mut dyn FnMut() -> bool> = if term_after.is_some() { Some(&mut term_fn) } else { None };
            let mut lines: Vec<h::Line> = Vec::new();
            match h::hatch_polygons(&b, &polys, term_opt, max_i, &mut lines) {
                Ok(_rem) => {
                    if a.len() <= 2 { Ok(jlines(&lines)) } else { Ok(json!({"out": jlines(&lines)})) }
                }
                Err(e) => {
                    if a.len() <= 2 { Ok(json!({"error": e.name()})) } else { Ok(json!({"out": jlines(&lines), "error": e.name()})) }
                }
            }
        }
        "hatch_paths" => {
            let b = baseline_of(&a[0])?;
            let paths: Vec<_> = a[1].as_array().unwrap().iter().map(hpath_of).collect();
            let max_i = if a.len() > 2 && !a[2].is_null() { a[2].as_i64().or_else(|| a[2].as_f64().map(|v| v as i64)).unwrap_or(i64::MAX) } else { i64::MAX };
            let term_after = if a.len() > 3 && !a[3].is_null() { a[3].as_i64().or_else(|| a[3].as_f64().map(|v| v as i64)) } else { None };
            let mut term_count = term_after;
            let mut term_fn = || -> bool {
                match term_count.as_mut() {
                    None => false,
                    Some(n) => { if *n <= 0 { return true; } *n -= 1; false }
                }
            };
            let mut term_opt: Option<&mut dyn FnMut() -> bool> = if term_after.is_some() { Some(&mut term_fn) } else { None };
            let mut lines: Vec<h::Line> = Vec::new();
            match h::hatch_paths(&b, &paths, term_opt, max_i, &mut lines) {
                Ok(_rem) => {
                    if a.len() <= 2 { Ok(jlines(&lines)) } else { Ok(json!({"out": jlines(&lines)})) }
                }
                Err(e) => {
                    if a.len() <= 2 { Ok(json!({"error": e.name()})) } else { Ok(json!({"out": jlines(&lines), "error": e.name()})) }
                }
            }
        }
        "hatch_render" => {
            let b = baseline_of(&a[0])?;
            let r = b.pattern_renderer(f(&a[1])).map_err(|e| e.name())?;
            let segs = r.render(p2(&a[2]), p2(&a[3])).map_err(|e| e.name())?;
            Ok(json!([jf(r.pattern_length), jsegs(&segs)]))
        }
        "hatch_render_full" => {
            let b = baseline_of(&a[0])?;
            let r = b.pattern_renderer(f(&a[1])).map_err(|e| e.name())?;
            let mut out = Vec::new();
            r.render_full_pattern(f(&a[2]), &mut out);
            Ok(jsegs(&out))
        }
        "hatch_render_o2o" => {
            let b = baseline_of(&a[0])?;
            let r = b.pattern_renderer(f(&a[1])).map_err(|e| e.name())?;
            let mut out = Vec::new();
            r.render_offset_to_offset(f(&a[2]), f(&a[3]), f(&a[4]), &mut out);
            Ok(jsegs(&out))
        }
        "signed_distance" => {
            let b = baseline_of(&a[0])?;
            Ok(jf(b.signed_distance(p2(&a[1]))))
        }
        "hatch_line_distances" => {
            let dists = fs_of(&a[0]);
            let nd = f(&a[1]);
            match hatching::hatch_line_distances(&dists, nd) {
                Ok(out) => Ok(Value::Array(out.into_iter().map(|v| json!(v)).collect())),
                Err(e) => Ok(json!({"error": e.name()})),
            }
        }
        "intersect_line" => {
            let b = baseline_of(&a[0])?;
            let hl = b.hatch_line(f(&a[1]));
            let (pa, pb) = (p2(&a[2]), p2(&a[3]));
            let (da, db) = match (opt_f(&a[4]), opt_f(&a[5])) {
                (Some(x), Some(y)) => (x, y),
                _ => (b.signed_distance(pa), b.signed_distance(pb)),
            };
            Ok(jip(&hl.intersect_line(pa, pb, da, db)))
        }
        "intersect_cubic_bezier_curve" => {
            let b = baseline_of(&a[0])?;
            let cp: Vec<Vec3> = pvs(&a[2]);
            let cp: [Vec3; 4] = [cp[0], cp[1], cp[2], cp[3]];
            Ok(Value::Array(match b.hatch_line(f(&a[1])).intersect_cubic_bezier_curve(&cp) {
                Ok(v) => v.iter().map(jip).collect(),
                Err(e) => return Ok(json!({"error": e.name()})),
            }))
        }
        "intersect_polygon" => {
            let b = baseline_of(&a[0])?;
            let poly: Vec<_> = a[1].as_array().unwrap().iter().map(p2).collect();
            let (items, r) = hatching::intersect_polygon(&b, &poly);
            let out: Vec<Value> = items.into_iter().map(|(ip, d)| json!([jip(&ip), jf(d)])).collect();
            match r {
                Ok(()) => Ok(json!({"out": out})),
                Err(e) => Ok(json!({"out": out, "error": e.name()})),
            }
        }
        "intersect_path" => {
            let b = baseline_of(&a[0])?;
            let path = hpath_of(&a[1]);
            let (items, r) = hatching::intersect_path(&b, &path);
            let out: Vec<Value> = items.into_iter().map(|(ip, d)| json!([jip(&ip), jf(d)])).collect();
            match r {
                Ok(()) => Ok(json!({"out": out})),
                Err(e) => Ok(json!({"out": out, "error": e.name()})),
            }
        }
        "pattern_render" => {
            let b = baseline_of(&a[0])?;
            let r = b.pattern_renderer(f(&a[1])).map_err(|e| e.name())?;
            let segs = r.render(p2(&a[2]), p2(&a[3])).map_err(|e| e.name())?;
            Ok(json!([jf(r.pattern_length), jsegs(&segs)]))
        }
        "pattern_render_offset" => {
            let b = baseline_of(&a[0])?;
            let r = b.pattern_renderer(f(&a[1])).map_err(|e| e.name())?;
            let mut out = Vec::new();
            r.render_offset_to_offset(f(&a[2]), f(&a[3]), f(&a[4]), &mut out);
            Ok(jsegs(&out))
        }
        "pattern_render_full" => {
            let b = baseline_of(&a[0])?;
            let r = b.pattern_renderer(f(&a[1])).map_err(|e| e.name())?;
            let mut out = Vec::new();
            r.render_full_pattern(f(&a[2]), &mut out);
            Ok(jsegs(&out))
        }
        "hatch_pattern_lines" => {
            // [baselines, paths, max_intersections?, terminate_after?]
            let baselines: Vec<h::HatchBaseLine> = a[0].as_array().unwrap().iter().map(|v| baseline_of(v)).collect::<Result<_,_>>()?;
            let paths: Vec<_> = a[1].as_array().unwrap().iter().map(hpath_of).collect();
            let max_i = if a.len() > 2 && !a[2].is_null() { a[2].as_i64().or_else(|| a[2].as_f64().map(|v| v as i64)).unwrap_or(i64::MAX) } else { i64::MAX };
            let term_after = if a.len() > 3 && !a[3].is_null() { a[3].as_i64().or_else(|| a[3].as_f64().map(|v| v as i64)) } else { None };
            let mut term_count = term_after;
            let mut term_fn = || -> bool {
                match term_count.as_mut() {
                    None => false,
                    Some(n) => { if *n <= 0 { return true; } *n -= 1; false }
                }
            };
            let mut term_opt: Option<&mut dyn FnMut() -> bool> = if term_after.is_some() { Some(&mut term_fn) } else { None };
            let mut out: Vec<h::Seg> = Vec::new();
            match h::hatch_pattern_lines_into(&baselines, &paths, term_opt, max_i, &mut out) {
                Ok(()) => Ok(json!({"out": jsegs(&out)})),
                Err(e) => Ok(json!({"out": jsegs(&out), "error": e.name()})),
            }
        }
        "pattern_baselines" => {
            let d = &a[0];
            let lines: Vec<h::PatternLine> = d["pattern_lines"].as_array().unwrap().iter().map(|l| {
                let l = l.as_array().unwrap();
                h::PatternLine { angle: f(&l[0]), base_point: p2(&l[1]), offset: p2(&l[2]), dash_length_items: fs_of(&l[3]) }
            }).collect();
            let min_d = f(&d["min_hatch_line_distance"]);
            let jiggle = d["jiggle_origin"].as_bool().unwrap_or(false);
            let handle = d.get("handle").and_then(|v| if v.is_null() { None } else { v.as_str() });
            let (bls, res) = h::pattern_baselines_from_entity_partial(&lines, min_d, jiggle, handle);
            let out: Vec<Value> = bls.iter().map(|b| json!({
                "origin": j2(b.origin),
                "direction": j2(b.direction),
                "offset": j2(b.offset),
                "normal_distance": jf(b.normal_distance),
                "line_pattern": b.line_pattern.iter().map(|x| jf(*x)).collect::<Vec<_>>(),
            })).collect();
            match res {
                Ok(()) => Ok(json!({"out": out})),
                Err(e) => Ok(json!({"out": out, "error": e.name()})),
            }
        }
        "hatch_entity" => {
            if a.len() == 1 && a[0].is_object() {
                let d = &a[0];
                let lines: Vec<h::PatternLine> = d
                    .get("pattern_lines")
                    .and_then(|v| v.as_array())
                    .unwrap_or(&vec![])
                    .iter()
                    .map(|l| {
                        let l = l.as_array().unwrap();
                        h::PatternLine {
                            angle: f(&l[0]),
                            base_point: p2(&l[1]),
                            offset: p2(&l[2]),
                            dash_length_items: fs_of(&l[3]),
                        }
                    })
                    .collect();
                let elevation = f(d.get("elevation_z").unwrap_or(&json!(0.0)));
                let extrusion = pv(d.get("extrusion").unwrap_or(&json!([0.0, 0.0, 1.0])));
                let solid = d
                    .get("solid_fill")
                    .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|x| x as i64)))
                    .unwrap_or(0)
                    != 0;
                let has_pattern = d.get("has_pattern").and_then(|v| v.as_bool()).unwrap_or(true);
                let offset = d
                    .get("offset_vector")
                    .map(|ov| {
                        let p = p2(ov);
                        dxf_math::vec2::Vec2::from_xy(p.x, p.y)
                    });
                let entity_kind = match d.get("entity_type").and_then(|v| v.as_str()) {
                    Some("MPOLYGON") => h::HatchEntityKind::MPolygon,
                    _ => h::HatchEntityKind::Hatch,
                };
                let mut boundary_paths: Vec<h::BoundaryPathSpec> = Vec::new();
                for bp in d.get("boundary_paths").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
                    let kind = bp.get("kind").and_then(|v| v.as_str()).unwrap_or("poly");
                    if kind == "poly" {
                        let pts: Vec<Vec3> = bp
                            .get("points")
                            .and_then(|v| v.as_array())
                            .unwrap_or(&vec![])
                            .iter()
                            .map(|p| {
                                let a = p.as_array().unwrap();
                                Vec3::from_xyz(f(&a[0]), f(&a[1]), 0.0)
                            })
                            .collect();
                        boundary_paths.push(h::BoundaryPathSpec::Polyline {
                            points: pts,
                            closed: bp.get("closed").and_then(|v| v.as_bool()).unwrap_or(true),
                        });
                    } else if kind == "edge" {
                        let mut edges: Vec<h::EdgeSpec> = Vec::new();
                        for e in bp.get("edges").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
                            let ea = e.as_array().unwrap();
                            let et = ea[0].as_str().unwrap_or("");
                            match et {
                                "line" => {
                                    let s = {
                                        let a = ea[1].as_array().unwrap();
                                        dxf_math::vec2::Vec2::from_xy(f(&a[0]), f(&a[1]))
                                    };
                                    let en = {
                                        let a = ea[2].as_array().unwrap();
                                        dxf_math::vec2::Vec2::from_xy(f(&a[0]), f(&a[1]))
                                    };
                                    edges.push(h::EdgeSpec::Line { start: s, end: en });
                                }
                                "arc" => {
                                    let ca = ea[1].as_array().unwrap();
                                    edges.push(h::EdgeSpec::Arc {
                                        center: dxf_math::vec2::Vec2::from_xy(f(&ca[0]), f(&ca[1])),
                                        radius: f(&ea[2]),
                                        start_deg: f(&ea[3]),
                                        end_deg: f(&ea[4]),
                                        ccw: ea.get(5).and_then(|v| v.as_bool()).unwrap_or(true),
                                    });
                                }
                                "ellipse" => {
                                    let ca = ea[1].as_array().unwrap();
                                    let ma = ea[2].as_array().unwrap();
                                    edges.push(h::EdgeSpec::Ellipse {
                                        center: dxf_math::vec2::Vec2::from_xy(f(&ca[0]), f(&ca[1])),
                                        major_axis: dxf_math::vec2::Vec2::from_xy(f(&ma[0]), f(&ma[1])),
                                        ratio: f(&ea[3]),
                                        start_deg: f(&ea[4]),
                                        end_deg: f(&ea[5]),
                                        ccw: ea.get(6).and_then(|v| v.as_bool()).unwrap_or(true),
                                    });
                                }
                                "spline" => {
                                    let cps: Vec<Vec3> = ea
                                        .get(1)
                                        .and_then(|v| v.as_array())
                                        .map(|arr| {
                                            arr.iter()
                                                .map(|p| {
                                                    let a = p.as_array().unwrap();
                                                    Vec3::from_xyz(f(&a[0]), f(&a[1]), 0.0)
                                                })
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    let degree =
                                        ea.get(2).and_then(|v| v.as_i64()).unwrap_or(3) as usize;
                                    let knots: Vec<f64> = ea
                                        .get(3)
                                        .and_then(|v| v.as_array())
                                        .map(|arr| arr.iter().map(|v| f(v)).collect())
                                        .unwrap_or_default();
                                    let weights = ea.get(4).and_then(|v| {
                                        if v.is_null() {
                                            None
                                        } else {
                                            v.as_array()
                                                .map(|arr| arr.iter().map(|x| f(x)).collect())
                                        }
                                    });
                                    let fit_points: Vec<Vec3> = ea
                                        .get(5)
                                        .and_then(|v| v.as_array())
                                        .map(|arr| {
                                            arr.iter()
                                                .map(|p| {
                                                    let a = p.as_array().unwrap();
                                                    Vec3::from_xyz(f(&a[0]), f(&a[1]), 0.0)
                                                })
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    let tangent = |idx: usize| -> Option<dxf_math::vec2::Vec2> {
                                        ea.get(idx).and_then(|v| {
                                            if v.is_null() {
                                                None
                                            } else {
                                                v.as_array().map(|a| {
                                                    dxf_math::vec2::Vec2::from_xy(
                                                        f(&a[0]),
                                                        f(&a[1]),
                                                    )
                                                })
                                            }
                                        })
                                    };
                                    edges.push(h::EdgeSpec::Spline {
                                        control_points: cps,
                                        degree,
                                        knots,
                                        weights,
                                        fit_points,
                                        start_tangent: tangent(6),
                                        end_tangent: tangent(7),
                                    });
                                }
                                _ => {}
                            }
                        }
                        boundary_paths.push(h::BoundaryPathSpec::EdgePath { edges });
                    }
                }
                let jiggle_origin = d.get("jiggle_origin").and_then(|v| v.as_bool()).unwrap_or(false);
                let handle = d.get("handle").and_then(|v| if v.is_null() { None } else { v.as_str() });
                let max_intersections = d.get("max_intersections").and_then(|v| v.as_i64()).unwrap_or(i64::MAX);
                let outcome = h::hatch_entity(&h::HatchEntitySpec {
                    pattern_lines: &lines,
                    elevation,
                    extrusion,
                    solid_fill: solid,
                    has_pattern,
                    jiggle_origin,
                    handle,
                    entity_kind,
                    offset,
                    boundary_paths: &boundary_paths,
                    max_intersections,
                });
                let out_json = || {
                    Value::Array(
                        outcome
                            .segments
                            .iter()
                            .map(|(s, e)| json!([jv(s), jv(e)]))
                            .collect(),
                    )
                };
                match outcome.failure {
                    None => Ok(json!({"out": out_json()})),
                    Some(f) => match f.phase {
                        h::HatchPhase::Construction => Ok(json!({"error": f.error.name()})),
                        h::HatchPhase::Iteration => {
                            Ok(json!({"out": out_json(), "error": f.error.name()}))
                        }
                    },
                }
            } else {
                // old format [pattern_lines, polyline vertices, elevation, extrusion]
                let lines: Vec<h::PatternLine> = a[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|l| {
                        let l = l.as_array().unwrap();
                        h::PatternLine { angle: f(&l[0]), base_point: p2(&l[1]), offset: p2(&l[2]), dash_length_items: fs_of(&l[3]) }
                    })
                    .collect();
                let verts: Vec<Vec3> = a[1].as_array().unwrap().iter().map(|p| { let p = p2(p); Vec3::from_xyz(p.x, p.y, 0.0) }).collect();
                let mut cmds: Vec<h::PathCmd> = verts.iter().skip(1).map(|p| h::PathCmd::Line(*p)).collect();
                if !verts.is_empty() && !h::isclose3_pub(verts[0], *verts.last().unwrap()) {
                    cmds.push(h::PathCmd::Line(verts[0]));
                }
                let path = h::HPath { start: verts[0], cmds };
                let bl = h::pattern_baselines(&lines, h::MIN_HATCH_LINE_DISTANCE, dxf_math::vec2::Vec2::new()).map_err(|e| e.name())?;
                let ocs = dxf_math::ocs::Ocs::new(pv(&a[3]));
                let out = h::hatch_entity_lines_simple(&bl, &[path], &ocs, f(&a[2])).map_err(|e| e.name())?;
                Ok(Value::Array(out.iter().map(|(s, e)| json!([jv(s), jv(e)])).collect()))
            }
        }
        other => panic!("unknown fn {other}"),
    }
}

fn mesh_dispatch(name: &str, a: &[Value]) -> R {
    if name == "mesh_from_polyface" {
        // [kind, precision, source]
        let src = &a[2];
        let source = match src[0].as_str().unwrap() {
            "polyface" => mesh::PolySource::Polyface(
                pvs(&src[1]),
                src[2].as_array().unwrap().iter().map(|r| r.as_array().unwrap().iter().map(i).collect()).collect(),
            ),
            "polymesh" => mesh::PolySource::Polymesh(i(&src[1]) as usize, i(&src[2]) as usize, pvs(&src[3])),
            _ => mesh::PolySource::Other,
        };
        return mesh::MeshBuilder::from_polyface(kind_of(a[0].as_str().unwrap()), i(&a[1]) as usize, &source)
            .map(|m| mesh_json(&m));
    }
    // [vertices, faces, matrix|null, ucs|null, ...]
    let m = MeshBuilder::from_parts(pvs(&a[0]), faces_of(&a[1]));
    let mat = if a[2].is_null() { None } else { Some(matrix(&a[2])) };
    let ucs = if a[3].is_null() { None } else { Some(pframe(&a[3])?) };
    match name {
        "mesh_render_mesh" => {
            let (v, f) = m.render_mesh(mat.as_ref(), ucs.as_ref());
            Ok(json!({"vertices": jvs(&v), "faces": f}))
        }
        "mesh_render_polyface" => {
            let (v, f) = m.render_polyface(mat.as_ref(), ucs.as_ref())?;
            Ok(json!({"vertices": jvs(&v), "faces": f}))
        }
        "mesh_render_3dfaces" => m
            .render_3dfaces(mat.as_ref(), ucs.as_ref())
            .map(|fs| Value::Array(fs.iter().map(|f| jvs(f)).collect())),
        "mesh_render_normals" => m
            .render_normals(f(&a[4]), b(&a[5]))
            .map(|ls| Value::Array(ls.iter().map(|(s, e)| json!([jv(s), jv(e)])).collect())),
        other => panic!("unknown fn {other}"),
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

#[cfg(test)]
mod tests {
    use super::*;

    // Canonical wire replays from
    // .scratch/hatch-entity-triage-20270102-986c2e90c/replay/wire/, preserving
    // the real bridge encoding "nan", "inf" and "-inf".

    #[test]
    fn nonfinite_hatch_entity_replay_fit_nan_fails_in_iteration_with_empty_out() {
        let case_id = "fresh:invalid_fit_nan_numeric";
        let payload = r#"{"cases":[{"id":"fresh:invalid_fit_nan_numeric","fn":"hatch_entity","args":[{"handle":"F1","solid_fill":0,"elevation_z":0.0,"extrusion":[0,0,1],"pattern_lines":[[0.0,[0.0,0.0],[0.0,2.0],[0.4,-0.4]]],"boundary_paths":[{"kind":"edge","edges":[["spline",[],3,[],null,[[0.25,-0.5],[1.0,"nan"],[2.5,0.75],[3.25,-0.125]]]]}],"jiggle_origin":false}]}]}"#;
        let doc: Value =
            serde_json::from_str(payload).expect("canonical replay must be strict JSON");
        let cases = doc["cases"].as_array().expect("cases");
        assert_eq!(cases.len(), 1, "{case_id}");
        assert_eq!(cases[0]["id"].as_str(), Some(case_id));
        let value = run(&cases[0]);
        assert_eq!(
            value,
            json!({"out": [], "error": "ValueError"}),
            "{case_id}"
        );
    }

    #[test]
    fn nonfinite_hatch_entity_replay_fit_inf_fails_in_iteration_with_empty_out() {
        let case_id = "fresh:invalid_fit_inf_numeric";
        let payload = r#"{"cases":[{"id":"fresh:invalid_fit_inf_numeric","fn":"hatch_entity","args":[{"handle":"F1","solid_fill":0,"elevation_z":0.0,"extrusion":[0,0,1],"pattern_lines":[[0.0,[0.0,0.0],[0.0,2.0],[0.4,-0.4]]],"boundary_paths":[{"kind":"edge","edges":[["spline",[],3,[],null,[[0.25,-0.5],[1.0,"inf"],[2.5,0.75],[3.25,-0.125]]]]}],"jiggle_origin":false}]}]}"#;
        let doc: Value =
            serde_json::from_str(payload).expect("canonical replay must be strict JSON");
        let cases = doc["cases"].as_array().expect("cases");
        assert_eq!(cases.len(), 1, "{case_id}");
        assert_eq!(cases[0]["id"].as_str(), Some(case_id));
        let value = run(&cases[0]);
        assert_eq!(
            value,
            json!({"out": [], "error": "ValueError"}),
            "{case_id}"
        );
    }

    #[test]
    fn nonfinite_hatch_entity_replay_fit_ninf_fails_in_iteration_with_empty_out() {
        let case_id = "fresh:invalid_fit_ninf_numeric";
        let payload = r#"{"cases":[{"id":"fresh:invalid_fit_ninf_numeric","fn":"hatch_entity","args":[{"handle":"F1","solid_fill":0,"elevation_z":0.0,"extrusion":[0,0,1],"pattern_lines":[[0.0,[0.0,0.0],[0.0,2.0],[0.4,-0.4]]],"boundary_paths":[{"kind":"edge","edges":[["spline",[],3,[],null,[[0.25,-0.5],[1.0,"-inf"],[2.5,0.75],[3.25,-0.125]]]]}],"jiggle_origin":false}]}]}"#;
        let doc: Value =
            serde_json::from_str(payload).expect("canonical replay must be strict JSON");
        let cases = doc["cases"].as_array().expect("cases");
        assert_eq!(cases.len(), 1, "{case_id}");
        assert_eq!(cases[0]["id"].as_str(), Some(case_id));
        let value = run(&cases[0]);
        assert_eq!(
            value,
            json!({"out": [], "error": "ValueError"}),
            "{case_id}"
        );
    }

    #[test]
    fn nonfinite_hatch_entity_replay_cp_knot_nan_fails_in_iteration_with_empty_out() {
        let case_id = "fresh:invalid_cp_knot_nan_numeric";
        let payload = r#"{"cases":[{"id":"fresh:invalid_cp_knot_nan_numeric","fn":"hatch_entity","args":[{"handle":"F1","solid_fill":0,"elevation_z":0.0,"extrusion":[0,0,1],"pattern_lines":[[0.0,[0.0,0.0],[0.0,2.0],[0.4,-0.4]]],"boundary_paths":[{"kind":"edge","edges":[["spline",[[-1.5,0.0],[0.0,2.5],[2.0,2.0],[3.5,-0.5]],3,[0.0,0.0,0.0,"nan",1.0,1.0,1.0,1.0],null,null]]}],"jiggle_origin":false}]}]}"#;
        let doc: Value =
            serde_json::from_str(payload).expect("canonical replay must be strict JSON");
        let cases = doc["cases"].as_array().expect("cases");
        assert_eq!(cases.len(), 1, "{case_id}");
        assert_eq!(cases[0]["id"].as_str(), Some(case_id));
        let value = run(&cases[0]);
        assert_eq!(
            value,
            json!({"out": [], "error": "ValueError"}),
            "{case_id}"
        );
    }

    #[test]
    fn nonfinite_hatch_entity_replay_cp_inf_fails_in_iteration_with_empty_out() {
        let case_id = "fresh:invalid_cp_inf_numeric";
        let payload = r#"{"cases":[{"id":"fresh:invalid_cp_inf_numeric","fn":"hatch_entity","args":[{"handle":"F1","solid_fill":0,"elevation_z":0.0,"extrusion":[0,0,1],"pattern_lines":[[0.0,[0.0,0.0],[0.0,2.0],[0.4,-0.4]]],"boundary_paths":[{"kind":"edge","edges":[["spline",[["inf",2.0],[1.0,1.5],[2.5,0.5],[3.0,-0.5]],3,[0.0,0.0,0.0,0.0,1.0,1.0,1.0,1.0],null,null]]}],"jiggle_origin":false}]}]}"#;
        let doc: Value =
            serde_json::from_str(payload).expect("canonical replay must be strict JSON");
        let cases = doc["cases"].as_array().expect("cases");
        assert_eq!(cases.len(), 1, "{case_id}");
        assert_eq!(cases[0]["id"].as_str(), Some(case_id));
        let value = run(&cases[0]);
        assert_eq!(
            value,
            json!({"out": [], "error": "ValueError"}),
            "{case_id}"
        );
    }
}
