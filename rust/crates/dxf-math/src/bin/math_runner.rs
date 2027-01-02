//! Fixture runner for the pure functions of `ezdxf.math` beyond Vec2/Vec3.
//!
//! Usage: math_runner <input.json> <output.json>
//!
//! Cases: `{"id", "fn", "args": [...]}`; errors are Python exception names.

use dxf_math::bezier::{self, Bezier};
use dxf_math::bulge::{self, Point};
use dxf_math::construct2d::{self as c2, MathError};
use dxf_math::construct as c1;
use dxf_math::construct3d as c3;
use dxf_math::constructions::{self as cc, Arc, BBox, Circle, GeoError, Line, Ray};
use dxf_math::bbox::{self, BBox as Box3};
use dxf_math::misc_more;
use dxf_math::ucs::{self, Ucs};
use dxf_math::Vec3;
use serde_json::{json, Value};
use std::fs;

fn point(v: &Value) -> Point {
    let a = v.as_array().expect("point");
    (num(&a[0]), num(&a[1]))
}

fn num(v: &Value) -> f64 {
    if let Some(s) = v.as_str() {
        match s {
            "inf" => return f64::INFINITY,
            "-inf" => return f64::NEG_INFINITY,
            "nan" => return f64::NAN,
            _ => {}
        }
    }
    v.as_f64().expect("number")
}

fn pt(p: Point) -> Value {
    json!([jf(p.0), jf(p.1)])
}

fn vec3(v: &Value) -> Vec3 {
    let a = v.as_array().expect("vec3");
    // Oracle `Vec3()` accepts 2D points (pads z=0).
    if a.len() == 2 {
        Vec3::from_xyz(num(&a[0]), num(&a[1]), 0.0)
    } else {
        Vec3::from_xyz(num(&a[0]), num(&a[1]), num(&a[2]))
    }
}

fn vecs(v: &Value) -> Vec<Vec3> {
    v.as_array().expect("vecs").iter().map(vec3).collect()
}

fn v3j(p: Vec3) -> Value {
    json!([jf(p.x), jf(p.y), jf(p.z)])
}

fn poly_list(v: Vec<Vec<(f64, f64)>>) -> Value {
    json!(v.into_iter().map(|part| part.into_iter().map(pt).collect::<Vec<_>>()).collect::<Vec<_>>())
}

fn geo(r: Result<Value, GeoError>) -> Value {
    r.unwrap_or_else(|e| json!({"error": e.name()}))
}

fn opt_f(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn ray_of(spec: &Value) -> Result<Ray, GeoError> {
    let p2 = if spec["p2"].is_null() { None } else { Some(point(&spec["p2"])) };
    Ray::new(point(&spec["p1"]), p2, opt_f(&spec["angle"]))
}

fn ray_json(r: &Ray) -> Value {
    json!({
        "location": pt(r.location), "direction": pt(r.direction), "angle": r.angle(),
        "slope": r.slope, "is_vertical": r.is_vertical, "is_horizontal": r.is_horizontal,
    })
}

fn pts(v: Vec<Point>) -> Value {
    Value::Array(v.into_iter().map(pt).collect())
}

fn run_ray(a: &[Value]) -> Value {
    geo((|| {
        let r = ray_of(&a[0])?;
        Ok(match a[1].as_str().expect("op") {
            "props" => ray_json(&r),
            "intersect" => pt(r.intersect(&ray_of(&a[2])?)?),
            "is_parallel" => json!(r.is_parallel(&ray_of(&a[2])?)),
            "orthogonal" => ray_json(&r.orthogonal(point(&a[2]))?),
            "bisectrix" => ray_json(&r.bisectrix(&ray_of(&a[2])?)?),
            "yof" => json!(r.yof(num(&a[2]))?),
            "xof" => json!(r.xof(num(&a[2]))?),
            op => panic!("ray op {op}"),
        })
    })())
}

fn line_of(v: &Value) -> Line {
    Line { start: point(&v[0]), end: point(&v[1]) }
}

fn run_line(a: &[Value]) -> Value {
    geo((|| {
        let l = line_of(&a[0]);
        Ok(match a[1].as_str().expect("op") {
            "sorted_points" => {
                let (s, e) = l.sorted_points();
                json!([pt(s), pt(e)])
            }
            "ray" => ray_json(&l.ray()?),
            "length" => json!(l.length()),
            "midpoint" => pt(l.midpoint()),
            "is_vertical" => json!(l.is_vertical()),
            "is_horizontal" => json!(l.is_horizontal()),
            "inside_bounding_box" => json!(l.inside_bounding_box(point(&a[2]))),
            "intersect" => l.intersect(&line_of(&a[2]), cc::DEFAULT_TOL).map_or(Value::Null, pt),
            "is_point_left_of_line" => checked(l.is_point_left_of_line(point(&a[2]), flag(a.get(3), false)).map(|v| json!(v))),
            op => panic!("line op {op}"),
        })
    })())
}

fn circle_of(v: &Value) -> Result<Circle, GeoError> {
    Circle::new(point(&v[0]), num(&v[1]))
}

fn run_circle(a: &[Value]) -> Value {
    geo((|| {
        if a[0].as_str() == Some("from_3p") {
            let c = Circle::from_3p(point(&a[1]), point(&a[2]), point(&a[3]))?;
            return Ok(json!([pt(c.center), c.radius]));
        }
        let c = circle_of(&a[0])?;
        Ok(match a[1].as_str().expect("op") {
            "bounding_box" => {
                let (lo, hi) = c.bounding_box();
                json!([pt(lo), pt(hi)])
            }
            "point_at" => pt(c.point_at(num(&a[2]))),
            "flattening" => pts(c.flattening(num(&a[2]))),
            "inside" => json!(c.inside(point(&a[2]))),
            "tangent" => ray_json(&c.tangent(num(&a[2]))?),
            "intersect_ray" => pts(c.intersect_ray(&ray_of(&a[2])?, cc::DEFAULT_TOL)?),
            "intersect_line" => pts(c.intersect_line(&line_of(&a[2]), cc::DEFAULT_TOL)?),
            "intersect_circle" => pts(c.intersect_circle(&circle_of(&a[2])?, cc::DEFAULT_TOL)),
            op => panic!("circle op {op}"),
        })
    })())
}

fn box_of(v: &Value) -> BBox {
    BBox::new(point(&v[0]), num(&v[1]), num(&v[2]), num(&v[3]))
}

/// `["box", spec, ops, query, arg]`: build, mutate, query.
fn run_box(a: &[Value]) -> Value {
    let mut b = if a[0].as_str() == Some("from_points") { BBox::from_points(point(&a[1][0]), point(&a[1][1])) } else { box_of(&a[1]) };
    for op in a[2].as_array().expect("ops") {
        let o = op.as_array().expect("op");
        let x = num(&o[1]);
        let y = o.get(2).map_or(0.0, num);
        b.apply(o[0].as_str().expect("name"), x, y);
    }
    match a[3].as_str().expect("query") {
        "state" => json!([pt(b.center), b.width, b.height, b.angle, b.incircle_radius(), b.circumcircle_radius()]),
        "corners" => pts(b.corners().to_vec()),
        "bounding_box" => {
            let (lo, hi) = b.bounding_box();
            json!([pt(lo), pt(hi)])
        }
        "is_inside" => json!(b.is_inside(point(&a[4]))),
        "is_overlapping" => json!(b.is_overlapping(&box_of(&a[4]))),
        "is_any_corner_inside" => json!(b.is_any_corner_inside(&box_of(&a[4]))),
        "intersect" => pts(b.intersect(&line_of(&a[4]))),
        q => panic!("box query {q}"),
    }
}

fn arc_json(a: &Arc) -> Value {
    json!([pt(a.center), a.radius, a.start_angle, a.end_angle])
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().expect("nums").iter().map(num).collect()
}

fn jf(x: f64) -> Value {
    if x.is_nan() {
        json!("nan")
    } else if x.is_infinite() {
        if x.is_sign_positive() { json!("inf") } else { json!("-inf") }
    } else {
        json!(x)
    }
}
fn jvec(v: Vec<f64>) -> Value {
    Value::Array(v.into_iter().map(jf).collect())
}
fn jmat(m: Vec<Vec<f64>>) -> Value {
    Value::Array(m.into_iter().map(|r| Value::Array(r.into_iter().map(jf).collect())).collect())
}

/// `["arc", spec, ops, query, arg]` or `["arc_from", kind, ...]`.
fn run_arc(a: &[Value]) -> Value {
    geo((|| {
        if a[0].as_str() == Some("from_2p_angle") {
            return Ok(arc_json(&Arc::from_2p_angle(point(&a[1]), point(&a[2]), num(&a[3]), flag(a.get(4), true))?));
        }
        if a[0].as_str() == Some("from_2p_radius") {
            return Ok(arc_json(&Arc::from_2p_radius(point(&a[1]), point(&a[2]), num(&a[3]), flag(a.get(4), true), flag(a.get(5), true))?));
        }
        if a[0].as_str() == Some("from_3p") {
            return Ok(arc_json(&Arc::from_3p(point(&a[1]), point(&a[2]), point(&a[3]), flag(a.get(4), true))?));
        }
        let mut arc = Arc::new(point(&a[0][0]), num(&a[0][1]), num(&a[0][2]), num(&a[0][3]), flag(a[0].get(4), true));
        for op in a[1].as_array().expect("ops") {
            let o = op.as_array().expect("op");
            match o[0].as_str().expect("name") {
                "translate" => arc.center = (arc.center.0 + num(&o[1]), arc.center.1 + num(&o[2])),
                "scale_uniform" => arc.radius *= num(&o[1]),
                "rotate_z" => {
                    arc.start_angle += num(&o[1]);
                    arc.end_angle += num(&o[1]);
                }
                n => panic!("arc op {n}"),
            }
        }
        Ok(match a[2].as_str().expect("query") {
            "props" => json!([
                arc_json(&arc), pt(arc.start_point()), pt(arc.end_point()), arc.is_passing_zero(),
                arc.angle_span(), arc.start_angle_rad(), arc.end_angle_rad()
            ]),
            "bounding_box" => {
                let (lo, hi) = arc.bounding_box();
                json!([pt(lo), pt(hi)])
            }
            "main_axis_points" => pts(arc.main_axis_points()),
            "angles" => json!(arc.angles(a[3].as_i64().expect("num"))?),
            "vertices" => pts(arc.vertices(&nums(&a[3]))),
            "tangents" => pts(arc.tangents(&nums(&a[3]))),
            "flattening" => pts(arc.flattening(num(&a[3]))),
            "intersect_ray" => pts(arc.intersect_ray(&ray_of(&a[3])?, cc::DEFAULT_TOL)?),
            "intersect_line" => pts(arc.intersect_line(&line_of(&a[3]), cc::DEFAULT_TOL)?),
            "intersect_circle" => pts(arc.intersect_circle(&circle_of(&a[3])?, cc::DEFAULT_TOL)?),
            "in_range" => json!(arc.in_range(point(&a[3]))),
            "intersect_arc" => {
                let o = &a[3];
                let other = Arc::new(point(&o[0]), num(&o[1]), num(&o[2]), num(&o[3]), true);
                pts(arc.intersect_arc(&other, cc::DEFAULT_TOL)?)
            }
            q => panic!("arc query {q}"),
        })
    })())
}

fn run_bezier(a: &[Value], count: usize) -> Value {
    geo((|| {
        let b = Bezier::new(&vecs(&a[0]), count)?;
        let curve = |b: &Bezier| Value::Array(b.control_points().into_iter().map(v3j).collect());
        Ok(match a[1].as_str().expect("op") {
            "control_points" => curve(&b),
            "point" => v3j(b.point(num(&a[2]))?),
            "tangent" => v3j(b.tangent(num(&a[2]))?),
            "approximate" => Value::Array(b.approximate(a[2].as_i64().expect("n"))?.into_iter().map(v3j).collect()),
            "length" => jf(b.approximated_length(a[2].as_i64().expect("n"))?),
            "flattening" => Value::Array(
                b.flattening(num(&a[2]), a[3].as_i64().expect("segments"))?.into_iter().map(v3j).collect(),
            ),
            "reverse" => curve(&b.reverse()?),
            "transform" => {
                let m = dxf_math::Matrix44::from_slice(&nums(&a[2])).map_err(|_| GeoError::Value)?;
                curve(&b.transform(&m)?)
            }
            op => panic!("bezier op {op}"),
        })
    })())
}

fn opt_v3(v: &Value) -> Option<Vec3> {
    if v.is_null() { None } else { Some(vec3(v)) }
}

fn run_ocs(a: &[Value]) -> Value {
    geo((|| {
        let o = ucs::checked_ocs(vec3(&a[0]))?;
        Ok(match a[1].as_str().expect("op") {
            "axes" => json!([v3j(o.ux()), v3j(o.uy()), v3j(o.uz()), o.transform]),
            "from_wcs" => v3j(o.from_wcs_checked(vec3(&a[2]))?),
            "to_wcs" => v3j(o.to_wcs_checked(vec3(&a[2]))?),
            "points_from_wcs" => Value::Array(o.points_from_wcs(&vecs(&a[2]))?.into_iter().map(v3j).collect()),
            "points_to_wcs" => Value::Array(o.points_to_wcs(&vecs(&a[2]))?.into_iter().map(v3j).collect()),
            op => panic!("ocs op {op}"),
        })
    })())
}

/// `[spec, ops, query, arg]`; spec `[origin, ux, uy, uz]`, ops `[name, arg]`.
fn run_ucs(a: &[Value]) -> Value {
    geo((|| {
        let s = &a[0];
        let mut u = Ucs::new(vec3(&s[0]), opt_v3(&s[1]), opt_v3(&s[2]), opt_v3(&s[3]))?;
        for op in a[1].as_array().expect("ops") {
            let o = op.as_array().expect("op");
            match o[0].as_str().expect("name") {
                "rotate" => u = u.rotate(vec3(&o[1]), num(&o[2]))?,
                "rotate_local_x" => u = u.rotate_local_x(num(&o[1]))?,
                "rotate_local_y" => u = u.rotate_local_y(num(&o[1]))?,
                "rotate_local_z" => u = u.rotate_local_z(num(&o[1]))?,
                "shift" => u.shift(vec3(&o[1]))?,
                "moveto" => u.moveto(vec3(&o[1]))?,
                n => panic!("ucs op {n}"),
            };
        }
        Ok(match a[2].as_str().expect("query") {
            "axes" => json!([v3j(u.origin()), v3j(u.ux()), v3j(u.uy()), v3j(u.uz())]),
            "to_wcs" => v3j(u.to_wcs(vec3(&a[3]))?),
            "from_wcs" => v3j(u.from_wcs(vec3(&a[3]))?),
            "direction_to_wcs" => v3j(u.direction_to_wcs(vec3(&a[3]))?),
            "direction_from_wcs" => v3j(u.direction_from_wcs(vec3(&a[3]))?),
            "to_ocs" => v3j(u.to_ocs(vec3(&a[3]))?),
            "direction_to_ocs" => v3j(u.direction_to_ocs(vec3(&a[3]))?),
            "to_ocs_angle_deg" => jf(u.to_ocs_angle_deg(num(&a[3]))?),
            "to_ocs_angle_rad" => jf(u.to_ocs_angle_rad(num(&a[3]))?),
            "points_to_wcs" => Value::Array(ucs::ucs_points_to_wcs(&u, &vecs(&a[3]))?.into_iter().map(v3j).collect()),
            "points_from_wcs" => Value::Array(ucs::ucs_points_from_wcs(&u, &vecs(&a[3]))?.into_iter().map(v3j).collect()),
            "points_to_ocs" => Value::Array(ucs::ucs_points_to_ocs(&u, &vecs(&a[3]))?.into_iter().map(v3j).collect()),
            q => panic!("ucs query {q}"),
        })
    })())
}

fn p3(v: &Value) -> bbox::P {
    let a = v.as_array().expect("p3");
    let z = if a.len() >= 3 { num(&a[2]) } else { 0.0 };
    [num(&a[0]), num(&a[1]), z]
}

fn p3s(v: &Value) -> Vec<bbox::P> {
    v.as_array().expect("p3s").iter().map(p3).collect()
}

fn p3j(p: bbox::P, dim: usize) -> Value {
    Value::Array(p[..dim].iter().map(|x| json!(x)).collect())
}

fn box_from(v: &Value) -> Box3 {
    let dim = v[0].as_u64().expect("dim") as usize;
    if v[1].is_null() {
        return Box3::empty(dim);
    }
    Box3::new(dim, &p3s(&v[1]))
}

fn box_out(b: &Box3) -> Value {
    if !b.has_data() {
        return Value::Null;
    }
    json!([p3j(b.min, b.dim), p3j(b.max, b.dim)])
}

/// `[box, ops, query, arg]`; box `[dim, vertices|null]`, ops `[name, arg]`.
fn run_bbox(a: &[Value]) -> Value {
    geo((|| {
        let mut b = box_from(&a[0]);
        let dim = b.dim;
        for op in a[1].as_array().expect("ops") {
            let o = op.as_array().expect("op");
            match o[0].as_str().expect("name") {
                "extend" => b.extend(&p3s(&o[1]))?,
                "grow" => b.grow(num(&o[1]))?,
                n => panic!("bbox op {n}"),
            }
        }
        Ok(match a[2].as_str().expect("query") {
            "state" => json!([
                box_out(&b), b.has_data(), b.is_empty(),
                if b.has_data() { p3j(b.size(), dim) } else { Value::Null },
                if b.has_data() { p3j(b.center(), dim) } else { Value::Null }
            ]),
            "inside" => json!(b.inside(p3(&a[3]))?),
            "any_inside" => json!(b.any_inside(&p3s(&a[3]))?),
            "all_inside" => json!(b.all_inside(&p3s(&a[3]))?),
            "has_intersection" => json!(b.has_intersection(&box_from(&a[3]))),
            "has_overlap" => json!(b.has_overlap(&box_from(&a[3]))),
            "contains" => json!(b.contains(&box_from(&a[3]))),
            "intersection" => box_out(&b.intersection(&box_from(&a[3]))),
            "union" => box_out(&b.union(&box_from(&a[3]))),
            "rect_vertices" => Value::Array(b.rect_vertices()?.into_iter().map(|p| p3j(p, 2)).collect()),
            "cube_vertices" => if b.dim != 3 {
                json!({"error": "AttributeError"})
            } else {
                Value::Array(b.cube_vertices()?.into_iter().map(|p| p3j(p, 3)).collect())
            },
            q => panic!("bbox query {q}"),
        })
    })())
}

fn plane_of(v: &Value) -> Result<c3::Plane, c2::MathError> {
    c3::Plane::new(vec3(&v[0]), num(&v[1]))
}

fn plane_out(p: c3::Plane) -> Value {
    json!([v3j(p.normal()), p.distance_from_origin()])
}

fn opt_v3j(o: Option<Vec3>) -> Value {
    o.map_or(Value::Null, v3j)
}

/// `[spec, query, arg]`; spec `[normal[3], distance]`.
fn run_plane(a: &[Value]) -> Value {
    checked((|| {
        let p = plane_of(&a[0])?;
        Ok(match a[1].as_str().expect("query") {
            "spec" => plane_out(p),
            "vector" => v3j(p.vector()),
            "eq" => json!(p.eq_plane(&plane_of(&a[2])?)),
            "signed_distance_to" => json!(p.signed_distance_to(vec3(&a[2]))?),
            "distance_to" => json!(p.distance_to(vec3(&a[2]))?),
            "is_coplanar_vertex" => json!(p.is_coplanar_vertex(vec3(&a[2][0]), num(&a[2][1]))?),
            "is_coplanar_plane" => json!(p.is_coplanar_plane(&plane_of(&a[2][0])?, num(&a[2][1]))?),
            "vertex_location_state" => json!(p.vertex_location_state(vec3(&a[2][0]), num(&a[2][1]))?.as_i64()),
            "intersect_line" => opt_v3j(p.intersect_line(vec3(&a[2][0]), vec3(&a[2][1]), flag(a[2].get(2), true), num(&a[2][3]))?),
            "intersect_ray" => opt_v3j(p.intersect_ray(vec3(&a[2][0]), vec3(&a[2][1]))?),
            q => panic!("plane query {q}"),
        })
    })())
}

fn ellipse_of(v: &Value) -> Result<dxf_math::ellipse::EllipseGeom, GeoError> {
    dxf_math::ellipse::EllipseGeom::new(
        vec3(&v[0]), vec3(&v[1]), vec3(&v[2]), num(&v[3]), num(&v[4]), num(&v[5]), flag(v.get(6), true),
    )
}

fn ellipse_out(e: &dxf_math::ellipse::EllipseGeom) -> Value {
    json!([v3j(e.center), v3j(e.major_axis), v3j(e.extrusion), e.ratio, e.start_param, e.end_param])
}

/// `[spec, ops, query, arg]`; spec `[center, major, extrusion, ratio, start, end, ccw?]`.
fn run_ellipse(a: &[Value]) -> Value {
    geo((|| {
        let mut e = ellipse_of(&a[0])?;
        for op in a[1].as_array().expect("ops") {
            let o = op.as_array().expect("op");
            match o[0].as_str().expect("name") {
                "swap_axis" => e.swap_axis()?,
                "transform" => {
                    let m = dxf_math::Matrix44::from_slice(&nums(&o[1])).map_err(|_| GeoError::Value)?;
                    e.transform(&m)?;
                }
                n => panic!("ellipse op {n}"),
            }
        }
        Ok(match a[2].as_str().expect("query") {
            "props" => json!([ellipse_out(&e), v3j(e.minor_axis), e.param_span()]),
            "start_point" => v3j(e.start_point()?),
            "end_point" => v3j(e.end_point()?),
            "dxfattribs" => {
                let d = e.dxfattribs()?;
                json!({"center": v3j(d.center), "major_axis": v3j(d.major_axis), "extrusion": v3j(d.extrusion),
                    "ratio": d.ratio, "start_param": d.start_param, "end_param": d.end_param})
            }
            "main_axis_points" => Value::Array(e.main_axis_points()?.into_iter().map(v3j).collect()),
            "params" => json!(e.params(a[3].as_i64().expect("num"))?),
            "vertices" => Value::Array(e.vertices(&nums(&a[3]))?.into_iter().map(v3j).collect()),
            "tangents" => Value::Array(e.tangents(&nums(&a[3]))?.into_iter().map(v3j).collect()),
            "params_from_vertices" => json!(e.params_from_vertices(&vecs(&a[3]))?),
            "flattening" => Value::Array(e.flattening(num(&a[3][0]), a[3][1].as_i64().expect("segments"))?.into_iter().map(v3j).collect()),
            "to_ocs" => ellipse_out(&e.to_ocs()?),
            q => panic!("ellipse query {q}"),
        })
    })())
}

/// `[extrusion, matrix16, query, arg]`. Uses the exact `from_extrusion`
/// constructor (raw extrusion, oracle error behavior).
fn run_ocstransform(a: &[Value]) -> Value {
    geo((|| {
        let m = dxf_math::Matrix44::from_slice(&nums(&a[1])).map_err(|_| GeoError::Value)?;
        let t = dxf_math::OcsTransform::from_extrusion(vec3(&a[0]), &m)?;
        Ok(match a[2].as_str().expect("query") {
            "props" => json!([v3j(t.old_ocs.uz()), v3j(t.new_ocs.uz()), t.scale_uniform]),
            "transform_length" => json!(t.transform_length(vec3(&a[3][0]), num(&a[3][1]))),
            "transform_width" => json!(t.transform_width(num(&a[3]))),
            "transform_thickness" => json!(t.transform_thickness(num(&a[3]))),
            "transform_vertex" => v3j(t.transform_vertex(vec3(&a[3]))),
            "transform_2d_vertex" => {
                let v = t.transform_2d_vertex(vec3(&a[3][0]), num(&a[3][1]));
                json!([v.x, v.y])
            }
            "transform_direction" => v3j(t.transform_direction(vec3(&a[3]))),
            "transform_angle" => json!(t.transform_angle(num(&a[3]))),
            "transform_deg_angle" => json!(t.transform_deg_angle(num(&a[3]))),
            "transform_ccw_arc_angles" => {
                let (s, e) = t.transform_ccw_arc_angles(num(&a[3][0]), num(&a[3][1]));
                json!([s, e])
            }
            "transform_ccw_arc_angles_deg" => {
                let (s, e) = t.transform_ccw_arc_angles_deg(num(&a[3][0]), num(&a[3][1]));
                json!([s, e])
            }
            "transform_scale_vector" => v3j(t.transform_scale_vector(vec3(&a[3]))?),
            q => panic!("ocstransform query {q}"),
        })
    })())
}

fn mats(v: &Value) -> Vec<Vec<f64>> {
    v.as_array().expect("matrix").iter().map(|r| nums(r)).collect()
}

/// Mirrors the oracle-side `banded_matrix()` + `compact` setup: detect
/// bands, build the compact form. Returns `(compact, m1, m2)`.
fn banded_setup(a: &[Vec<f64>]) -> Result<(Vec<Vec<f64>>, i64, i64), GeoError> {
    let (m1, m2) = dxf_math::linalg::detect_banded_matrix(a, true);
    let cm = dxf_math::linalg::compact_banded_matrix(a, m1, m2)?;
    Ok((cm, m1, m2))
}

fn spec_bspline(v: &Value) -> Result<dxf_math::bspline::BSpline, GeoError> {
    let weights = if v[3].is_null() { None } else { Some(nums(&v[3])) };
    let knots = if v[2].is_null() { None } else { Some(nums(&v[2])) };
    dxf_math::bspline::BSpline::new(vecs(&v[0]), v[1].as_i64().expect("order"), knots, weights)
}

fn points(v: &Value) -> Vec<Point> {
    v.as_array().expect("points").iter().map(point).collect()
}

fn checked(r: Result<Value, MathError>) -> Value {
    r.unwrap_or_else(|e| json!({"error": match e {
        MathError::ZeroDivision => "ZeroDivisionError",
        MathError::Value => "ValueError",
        MathError::Assertion => "AssertionError",
        MathError::Intersection => "IntersectionError",
    }}))
}

fn flag(v: Option<&Value>, default: bool) -> bool {
    v.and_then(Value::as_bool).unwrap_or(default)
}

fn run(case: &Value) -> Value {
    let name = case["fn"].as_str().expect("fn");
    let a = case["args"].as_array().expect("args");
    match name {
        "bulge_radius" => checked(bulge::bulge_radius(point(&a[0]), point(&a[1]), num(&a[2])).map(|v| json!(v))),
        "bulge_center" => checked(bulge::bulge_center(point(&a[0]), point(&a[1]), num(&a[2])).map(pt)),
        "bulge_3_points" => checked(bulge::bulge_3_points(point(&a[0]), point(&a[1]), point(&a[2])).map(|v| json!(v))),
        "arc_to_bulge" => checked(
            bulge::arc_to_bulge(point(&a[0]), num(&a[1]), num(&a[2]), num(&a[3])).map(|(s, e, b)| json!([pt(s), pt(e), b])),
        ),
        "bulge_to_arc" => checked(
            bulge::bulge_to_arc(point(&a[0]), point(&a[1]), num(&a[2])).map(|(c, s, e, r)| json!([pt(c), s, e, r])),
        ),
        "bulge_from_radius_and_chord" => json!(bulge::bulge_from_radius_and_chord(num(&a[0]), num(&a[1]))),
        "bulge_from_arc_angle" => json!(bulge::bulge_from_arc_angle(num(&a[0]))),
        "xround" => json!(c2::xround(num(&a[0]), num(&a[1]))),
        "sign" => json!(c2::sign(num(&a[0]))),
        "decdeg2dms" => {
            let (d, m, s) = c2::decdeg2dms(num(&a[0]));
            json!([d, m, s])
        }
        "ellipse_param_span" => json!(c2::ellipse_param_span(num(&a[0]), num(&a[1]))),
        "arc_angle_span_deg" => jf(dxf_math::ocs::arc_angle_span_deg(num(&a[0]), num(&a[1]))),
        "arc_angle_span_rad" => jf(dxf_math::ocs::arc_angle_span_rad(num(&a[0]), num(&a[1]))),
        "enclosing_angles" => json!(c2::enclosing_angles(num(&a[0]), num(&a[1]), num(&a[2]), flag(a.get(3), true), a.get(4).map_or(c2::TOLERANCE, num))),
        "is_point_on_line_2d" => json!(c2::is_point_on_line_2d(point(&a[0]), point(&a[1]), point(&a[2]), flag(a.get(3), true), a.get(4).map_or(c2::TOLERANCE, num))),
                "point_to_line_relation" => checked(c2::point_to_line_relation(point(&a[0]), point(&a[1]), point(&a[2]), a.get(3).map_or(c2::TOLERANCE, num)).map(|v| json!(v))),
                "is_point_left_of_line" => checked(c2::is_point_left_of_line(point(&a[0]), point(&a[1]), point(&a[2]), flag(a.get(3), false)).map(|v| json!(v))),
        "distance_point_line_2d" => checked(c2::distance_point_line_2d(point(&a[0]), point(&a[1]), point(&a[2])).map(|v| json!(v))),
        "circle_radius_3p" => checked(c2::circle_radius_3p(vec3(&a[0]), vec3(&a[1]), vec3(&a[2])).map(|v| json!(v))),
        "area" => json!(c2::area(&points(&a[0]))),
        "is_convex_polygon_2d" => checked(c2::is_convex_polygon_2d(&points(&a[0]), flag(a.get(1), false), a.get(2).map_or(1e-6, num)).map(|v| json!(v))),
        "convex_hull_2d" => checked(c2::convex_hull_2d(&points(&a[0])).map(|h| Value::Array(h.into_iter().map(pt).collect()))),
        "closest_point" => {
            let pts: Vec<Vec3> = a[1].as_array().expect("points").iter().map(vec3).collect();
            match c2::closest_point(vec3(&a[0]), &pts) {
                Some(p) => json!([p.x, p.y, p.z]),
                None => Value::Null,
            }
        }
        "has_clockwise_orientation" => checked(c1::has_clockwise_orientation(&points(&a[0])).map(|v| json!(v))),
        "intersection_line_line_2d" => {
            let l1 = points(&a[0]);
            let l2 = points(&a[1]);
            match c1::intersection_line_line_2d([l1[0], l1[1]], [l2[0], l2[1]], flag(a.get(2), true), a.get(3).map_or(c1::DEFAULT_TOL, num)) {
                Some(p) => pt(p),
                None => Value::Null,
            }
        }
        "intersection_ray_ray_3d" => {
            let r1: Vec<Vec3> = a[0].as_array().expect("ray").iter().map(vec3).collect();
            let r2: Vec<Vec3> = a[1].as_array().expect("ray").iter().map(vec3).collect();
            checked(
                c1::intersection_ray_ray_3d([r1[0], r1[1]], [r2[0], r2[1]], a.get(2).map_or(c1::DEFAULT_TOL, num))
                    .map(|v| Value::Array(v.into_iter().map(v3j).collect())),
            )
        }
        "is_point_in_polygon_2d" => checked(c1::is_point_in_polygon_2d(point(&a[0]), &points(&a[1]), a.get(2).map_or(c1::DEFAULT_TOL, num)).map(|v| json!(v))),
        "gps_to_world_mercator" => checked(c1::gps_to_world_mercator(num(&a[0]), num(&a[1])).map(|p| json!([p.0, p.1]))),
        "world_mercator_to_gps" => checked(c1::world_mercator_to_gps(num(&a[0]), num(&a[1]), a.get(2).map_or(1e-6, num)).map(|p| json!([p.0, p.1]))),
        "is_planar_face" => checked(c3::is_planar_face(&vecs(&a[0]), a.get(1).map_or(1e-9, num)).map(|v| json!(v))),
        "normal_vector_3p" => checked(c3::normal_vector_3p(vec3(&a[0]), vec3(&a[1]), vec3(&a[2])).map(v3j)),
        "safe_normal_vector" => checked(c3::safe_normal_vector(&vecs(&a[0])).map(v3j)),
        "best_fit_normal" => checked(c3::best_fit_normal(&vecs(&a[0])).map(v3j)),
        "distance_point_line_3d" => checked(c3::distance_point_line_3d(vec3(&a[0]), vec3(&a[1]), vec3(&a[2])).map(|v| json!(v))),
        "intersection_line_line_3d" => {
            let l1 = vecs(&a[0]);
            let l2 = vecs(&a[1]);
            checked(
                c3::intersection_line_line_3d(&l1, &l2, flag(a.get(2), true), 1e-10)
                    .map(|o| o.map_or(Value::Null, v3j)),
            )
        }
        "linear_vertex_spacing" => checked(c3::linear_vertex_spacing(vec3(&a[0]), vec3(&a[1]), a[2].as_i64().expect("count")).map(|v| Value::Array(v.into_iter().map(v3j).collect()))),
        "spherical_envelope" => checked(c3::spherical_envelope(&vecs(&a[0])).map(|(c, r)| json!([v3j(c), r]))),
        "inscribe_circle_tangent_length" => {
            checked(c3::inscribe_circle_tangent_length(vec3(&a[0]), vec3(&a[1]), num(&a[2])).map(|v| json!(v)))
        }
        "bending_angle" => checked(c3::bending_angle(vec3(&a[0]), vec3(&a[1]), a.get(2).map_or(Vec3::from_xyz(0.0, 0.0, 1.0), vec3)).map(|v| json!(v))),
        "is_axes_aligned_rectangle_2d" => json!(c3::is_axes_aligned_rectangle_2d(&points(&a[0]))),
        "ray" => run_ray(a),
        "line" => run_line(a),
        "circle" => run_circle(a),
        "box" => run_box(a),
        "bbox" => run_bbox(a),
        "clip_convex" => geo((|| {
            // Args: [vertices, ccw_check, abs_tol, query, arg].
            let c = dxf_math::clipping::ConvexClip::new(
                points(&a[0]), flag(a.get(1), true), a.get(2).map_or(c2::TOLERANCE, num),
            )?;
            let mg = GeoError::from;
            Ok(match a[3].as_str().expect("query") {
                "clip_line" => json!(c.clip_line(point(&a[4][0]), point(&a[4][1])).map_err(mg)?
                    .into_iter().map(|(s, e)| json!([pt(s), pt(e)])).collect::<Vec<_>>()),
                "clip_polyline" => json!(c.clip_polyline(&points(&a[4])).map_err(mg)?
                    .into_iter().map(|part| part.into_iter().map(pt).collect::<Vec<_>>()).collect::<Vec<_>>()),
                "clip_polygon" => json!(c.clip_polygon(&points(&a[4])).map_err(mg)?
                    .into_iter().map(|part| part.into_iter().map(pt).collect::<Vec<_>>()).collect::<Vec<_>>()),
                "is_inside" => json!(c.is_inside(point(&a[4])).map_err(mg)?),
                q => panic!("clip_convex query {q}"),
            })
        })()),
        "clip_rect" => geo((|| {
            // Args: [lo, hi, abs_tol, query, arg].
            let tol = a.get(2).map_or(c2::TOLERANCE, num);
            let c = dxf_math::clipping::ClippingRect2d::new(point(&a[0]), point(&a[1]), tol)?;
            let mg = GeoError::from;
            Ok(match a[3].as_str().expect("query") {
                "clip_line" => json!(c.clip_line(point(&a[4][0]), point(&a[4][1])).map_err(mg)?
                    .into_iter().map(|(s, e)| json!([pt(s), pt(e)])).collect::<Vec<_>>()),
                "clip_polyline" => json!(c.clip_polyline(&points(&a[4])).map_err(mg)?
                    .into_iter().map(|part| part.into_iter().map(pt).collect::<Vec<_>>()).collect::<Vec<_>>()),
                "clip_polygon" => json!(c.clip_polygon(&points(&a[4])).map_err(mg)?
                    .into_iter().map(|part| part.into_iter().map(pt).collect::<Vec<_>>()).collect::<Vec<_>>()),
                "is_inside" => json!(c.is_inside(point(&a[4])).map_err(mg)?),
                q => panic!("clip_rect query {q}"),
            })
        })()),
        "clip_concave" => geo((|| {
            // Args: [vertices, abs_tol, query, arg].
            let c = dxf_math::clipping::ConcaveClip::new(
                points(&a[0]), a.get(1).map_or(c2::TOLERANCE, num),
            )?;
            let mg = GeoError::from;
            Ok(match a[2].as_str().expect("query") {
                "clip_line" => json!(c.clip_line(point(&a[3][0]), point(&a[3][1])).map_err(mg)?
                    .into_iter().map(|(s, e)| json!([pt(s), pt(e)])).collect::<Vec<_>>()),
                "clip_polyline" => json!(c.clip_polyline(&points(&a[3])).map_err(mg)?
                    .into_iter().map(|part| part.into_iter().map(pt).collect::<Vec<_>>()).collect::<Vec<_>>()),
                "is_inside" => json!(c.is_inside(point(&a[3])).map_err(mg)?),
                q => panic!("clip_concave query {q}"),
            })
        })()),
        "clip_cohen" => {
            let cs = dxf_math::clipping::CohenSutherland {
                x_min: num(&a[0][0]), y_min: num(&a[0][1]),
                x_max: num(&a[1][0]), y_max: num(&a[1][1]),
            };
            json!(cs.clip_line(point(&a[2][0]), point(&a[2][1]))
                .into_iter().map(|(s, e)| json!([pt(s), pt(e)])).collect::<Vec<_>>())
        }
        "greiner_hormann" => {
            // Args: [p1, p2, op, abs_tol]; result order matches the oracle
            // walk order (tests compare structure, not vertex order).
            let p1 = points(&a[0]);
            let p2 = points(&a[1]);
            let tol = a.get(3).map_or(c2::TOLERANCE, num);
            let out = match a[2].as_str().expect("op") {
                "union" => dxf_math::clipping::greiner_hormann_union(&p1, &p2, tol),
                "intersection" => dxf_math::clipping::greiner_hormann_intersection(&p1, &p2, tol),
                "difference" => dxf_math::clipping::greiner_hormann_difference(&p1, &p2, tol),
                q => panic!("greiner_hormann op {q}"),
            };
            checked(out.map(|v| json!(v.into_iter().map(|part| part.into_iter().map(pt).collect::<Vec<_>>()).collect::<Vec<_>>())))
        }
        "gh_line_intersection" => {
            let r = dxf_math::clipping::gh_line_intersection(
                point(&a[0]), point(&a[1]), point(&a[2]), point(&a[3]), a.get(4).map_or(c2::TOLERANCE, num),
            );
            match r {
                None => Value::Null,
                Some((p, us, uc)) => json!([pt(p), us, uc]),
            }
        }
        "clip_helpers" => {
            let r: Result<Value, GeoError> = (|| {
                Ok(match a[0].as_str().expect("op") {
                    "intersections" => json!(dxf_math::clipping::polygon_line_intersections(
                        &points(&a[1]), (point(&a[2][0]), point(&a[2][1])), num(&a[3]),
                    ).into_iter().map(pt).collect::<Vec<_>>()),
                    "collinear" => json!(dxf_math::clipping::has_collinear_edge(
                        &points(&a[1]), point(&a[2][0]), point(&a[2][1]),
                    )?),
                    "closest" => {
                        let (i, j) = dxf_math::clipping::find_closest_vertices(&points(&a[1]), &points(&a[2]));
                        json!([i, j])
                    }
                    "inverted" => {
                        let b = &a[2];
                        json!(dxf_math::clipping::make_inverted_polygon(
                            &points(&a[1]), point(&b[0]), point(&b[1]), num(&a[3]),
                        )?.into_iter().map(pt).collect::<Vec<_>>())
                    }
                    q => panic!("clip_helpers op {q}"),
                })
            })();
            r.unwrap_or_else(|e| json!({"error": e.name()}))
        }
        "clip_concave_polygon" => geo((|| {
            let c = dxf_math::clipping::ConcaveClip::new(points(&a[0]), num(&a[1]))?;
            Ok(poly_list(c.clip_polygon(&points(&a[2]))?))
        })()),
        "clip_arbitrary" => geo(
            dxf_math::greiner::clip_arbitrary_polygons(&points(&a[0]), &points(&a[1])).map(poly_list),
        ),
        "clip_inverted" => geo((|| {
            // Args: [inner, outer_points, abs_tol, query, arg].
            let outer = points(&a[1]);
            let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
            for p in &outer {
                lo = (lo.0.min(p.0), lo.1.min(p.1));
                hi = (hi.0.max(p.0), hi.1.max(p.1));
            }
            let c = dxf_math::clipping::InvertedClippingPolygon2d::new(points(&a[0]), (lo, hi), num(&a[2]))?;
            Ok(match a[3].as_str().expect("query") {
                "polygon" => poly_list(c.clip_polygon(&points(&a[4]))?),
                "clip_line" => json!(c.clip_line(point(&a[4][0]), point(&a[4][1])).map_err(GeoError::from)?
                    .into_iter().map(|(s, e)| json!([pt(s), pt(e)])).collect::<Vec<_>>()),
                "clip_polyline" => poly_list(c.clip_polyline(&points(&a[4])).map_err(GeoError::from)?),
                "is_inside" => json!(c.is_inside(point(&a[4])).map_err(GeoError::from)?),
                q => panic!("clip_inverted query {q}"),
            })
        })()),
        "polyline" => geo((|| {
            // Args: [[vertices, close, rel_tol], query, arg].
            let spec = &a[0];
            let p = dxf_math::polyline::Polyline::new(
                vecs(&spec[0]), flag(spec.get(1), false), spec.get(2).map_or(1e-9, num),
            )?;
            Ok(match a[1].as_str().expect("query") {
                "props" => json!([
                    p.len(), p.length(), p.is_closed(),
                    Value::Array(p.all_vertices().into_iter().map(v3j).collect()),
                ]),
                "data" => {
                    let (d, prev, v) = p.data(a[2].as_i64().expect("index"))?;
                    json!([d, prev, v3j(v)])
                }
                "index_at" => json!(p.index_at_public(num(&a[2]))?),
                "vertex_at" => v3j(p.vertex_at(num(&a[2]))?),
                "divide" => Value::Array(p.divide(a[2].as_i64().expect("n"))?.into_iter().map(v3j).collect()),
                "divide_by_length" => Value::Array(
                    p.divide_by_length(num(&a[2][0]), flag(a[2].get(1), false))?.into_iter().map(v3j).collect(),
                ),
                q => panic!("polyline query {q}"),
            })
        })()),
        "approx_param" => geo((|| {
            // Args: [points, max_t, segments, query, arg].
            let t = dxf_math::polyline::ApproxParamT::new(vecs(&a[0]), num(&a[1]), a[2].as_i64().expect("segments"))?;
            Ok(match a[3].as_str().expect("query") {
                "props" => json!([t.max_t_val(), t.step_val(), t.poly_len(), t.poly_count()]),
                "param_t" => json!(t.param_t(num(&a[4]))?),
                "distance" => json!(t.distance(num(&a[4]))?),
                q => panic!("approx_param query {q}"),
            })
        })()),
        "bezier_approx" => geo((|| {
            // Args: [kind, defpoints, segments, max_t, query, arg];
            // Bezier3P/4P point sampling through the ported Bezier.
            let count = if a[0].as_str() == Some("bezier3p") { 3 } else { 4 };
            let b = dxf_math::bezier::Bezier::new(&vecs(&a[1]), count)?;
            // Oracle: ApproxParamT samples `curve.point(t)` itself (100
            // points over [0, max_t] via np.linspace, endpoint-pinned);
            // replicate linspace exactly (i*step can differ by 1 ulp).
            let max_t = num(&a[3]);
            let step = max_t / 100.0;
            let mut pts: Vec<Vec3> = (0..100).map(|i| b.point(i as f64 * step)).collect::<Result<Vec<_>, _>>()?;
            pts.push(b.point(max_t)?);
            let t = dxf_math::polyline::ApproxParamT::new(pts, max_t, 100)?;
            Ok(match a[4].as_str().expect("query") {
                "props" => json!([t.max_t_val(), t.step_val(), t.poly_len(), t.poly_count()]),
                "param_t" => json!(t.param_t(num(&a[5]))?),
                "distance" => json!(t.distance(num(&a[5]))?),
                q => panic!("bezier_approx query {q}"),
            })
        })()),
        "bspline_approx" => geo((|| {
            // Args: [spec, query, arg]; the tool samples the curve through
            // its own `point()` (like ApproxParamT does) — 100 points over
            // [0, max_t] via np.linspace replica (i*step, pinned end).
            let s = &a[0];
            let weights = if s[3].is_null() { None } else { Some(nums(&s[3])) };
            let knots = if s[2].is_null() { None } else { Some(nums(&s[2])) };
            let b = dxf_math::bspline::BSpline::new(vecs(&s[0]), s[1].as_i64().expect("order"), knots, weights)?;
            let max_t = b.max_t()?;
            let step = max_t / 100.0;
            let mut pts: Vec<Vec3> = (0..100)
                .map(|i| b.point(i as f64 * step))
                .collect::<Result<Vec<_>, _>>()?;
            pts.push(b.point(max_t)?);
            let t = dxf_math::polyline::ApproxParamT::new(pts, max_t, 100)?;
            Ok(match a[1].as_str().expect("query") {
                "props" => json!([t.max_t_val(), t.step_val(), t.poly_len(), t.poly_count()]),
                "param_t" => json!(t.param_t(num(&a[2]))?),
                "distance" => json!(t.distance(num(&a[2]))?),
                q => panic!("bspline_approx query {q}"),
            })
        })()),
        "intersect2d" => geo((|| {
            let p1: Vec<(f64, f64)> = a[0].as_array().expect("p1").iter().map(|v| (num(&v[0]), num(&v[1]))).collect();
            let p2: Vec<(f64, f64)> = a[1].as_array().expect("p2").iter().map(|v| (num(&v[0]), num(&v[1]))).collect();
            let (rel_tol, abs_tol) = if a.len() >= 4 {
                (num(&a[2]), num(&a[3]))
            } else if a.len() == 3 {
                (1e-9, num(&a[2]))
            } else {
                (1e-9, 1e-12)
            };
            let r = dxf_math::polyline::intersect_polylines_2d(&p1, &p2, rel_tol, abs_tol)?;
            Ok(json!(r.into_iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>()))
        })()),
        "intersect3d" => geo((|| {
            let p1 = vecs(&a[0]);
            let p2 = vecs(&a[1]);
            let (rel_tol, abs_tol) = if a.len() >= 4 {
                (num(&a[2]), num(&a[3]))
            } else if a.len() == 3 {
                (1e-9, num(&a[2]))
            } else {
                (1e-9, 1e-12)
            };
            let r = dxf_math::polyline::intersect_polylines_3d(&p1, &p2, rel_tol, abs_tol)?;
            Ok(json!(r.into_iter().map(v3j).collect::<Vec<_>>()))
        })()),
        "bspline_tools" => geo((|| {
            // Args vary per op; solved geometry is never compared exactly.
            Ok(match a[0].as_str().expect("op") {
                "degree_elevation" => {
                    // Oracle: `spline.degree_elevation(t)` returns the SAME
                    // object for t < 1 (identity by reference, not portable;
                    // compare by value) else the A5.9 result.
                    let s = &a[1];
                    let spec = spec_bspline(s)?;
                    let t = a[2].as_i64().expect("t");
                    if t < 1 {
                        json!([
                            Value::Array(spec.control_points().into_iter().map(v3j).collect()),
                            spec.order(), spec.knot_list(), spec.weight_list(),
                        ])
                    } else {
                        let (cps, order, knots, weights) = dxf_math::bspline::degree_elevation(
                            &spec.control_points(), spec.order(), &spec.knot_list(),
                            &spec.weight_list(), t,
                        )?;
                        json!([
                            Value::Array(cps.into_iter().map(v3j).collect()),
                            order, knots,
                            Value::Array(weights.into_iter().map(|w| json!(w)).collect()),
                        ])
                    }
                }
                "to_hg" => {
                    let s = &a[1];
                    let weights = if s[3].is_null() { None } else { Some(nums(&s[3])) };
                    json!(dxf_math::bspline::to_homogeneous(&vecs(&s[0]), &weights.unwrap_or_default())
                        .into_iter().map(|h| json!(h)).collect::<Vec<_>>())
                }
                "from_hg" => {
                    let (cps, w) = dxf_math::bspline::from_homogeneous(
                        &a[1].as_array().expect("hg").iter().map(|r| {
                            let q = nums(r);
                            [q[0], q[1], q[2], q[3]]
                        }).collect::<Vec<_>>(),
                    )?;
                    json!([
                        Value::Array(cps.into_iter().map(v3j).collect()),
                        w,
                    ])
                }
                "point_inversion" => {
                    let s = spec_bspline(&a[1])?;
                    json!(dxf_math::bspline::point_inversion(
                        &s, vec3(&a[2]), num(&a[3]), a[4].as_i64().expect("max_iter"), a[5].as_i64().expect("init"),
                    )?)
                }
                "measure" => {
                    let s = spec_bspline(&a[1])?;
                    let m = dxf_math::bspline::Measurement::new(&s, a[2].as_i64().expect("segments"))?;
                    Ok::<Value, GeoError>(match a[3].as_str().expect("query") {
                        "length" => json!(m.length()),
                        "distance" => json!(m.distance(num(&a[4]))),
                        "param_at" => json!(m.param_at(num(&a[4]))),
                        "divide" => json!(m.divide(a[4].as_i64().expect("n"))?),
                        "extents" => {
                            let (lo, hi) = m.extents();
                            json!([v3j(lo), v3j(hi)])
                        }
                        q => panic!("measure query {q}"),
                    })?
                }
                "split" => {
                    let s = spec_bspline(&a[1])?;
                    let (s1, s2) = dxf_math::bspline::split_bspline(
                        &s.control_points(), s.order(), &s.knot_list(), &s.weight_list(), num(&a[2]),
                    )?;
                    json!([
                        [Value::Array(s1.control_points().into_iter().map(v3j).collect()), s1.order(), s1.knot_list(), s1.weight_list()],
                        [Value::Array(s2.control_points().into_iter().map(v3j).collect()), s2.order(), s2.knot_list(), s2.weight_list()],
                    ])
                }
                q => panic!("bspline_tools op {q}"),
            })
        })()),
        "interp" => geo((|| {
            // Args: [fit, degree, tangents|null, method, query, arg].
            // Structural queries are exact; solved geometry is
            // approximate (Gauss vs LAPACK ~1e-12) — see test docs.
            let fit = vecs(&a[0]);
            let degree = a[1].as_i64().expect("degree");
            let tan = if a[2].is_null() { None } else { Some(vecs(&a[2])) };
            let method = a[3].as_str().expect("method");
            Ok(match a[4].as_str().expect("query") {
                "global" => {
                    // Oracle: `global_bspline_interpolation` returns the
                    // BSpline (construction validates like BSpline::new).
                    // The test compares structure exactly and solved
                    // points loosely (Gauss vs LAPACK ~1e-12).
                    // Shape: [count, order, knots, cps] (list, like the
                    // sub-solver queries return [cps, knots]).
                    let s = dxf_math::bspline::global_bspline_interpolation(&fit, degree, tan, method)?;
                    json!([
                        s.count(), s.order(), s.knot_list(),
                        Value::Array(s.control_points().into_iter().map(v3j).collect()),
                    ])
                }
                "unconstrained" => {
                    let t = dxf_math::parametrize::create_t_vector(&fit, method)?;
                    let km = if degree % 2 != 0 { "natural" } else { "average" };
                    let (cps, knots) = dxf_math::bspline::unconstrained_global_bspline_interpolation(&fit, degree, &t, km)?;
                    json!([Value::Array(cps.into_iter().map(v3j).collect()), knots])
                }
                "end_tangents" => {
                    let t = dxf_math::parametrize::create_t_vector(&fit, method)?;
                    let tan = tan.ok_or(GeoError::Value)?;
                    if tan.len() != 2 {
                        return Err(GeoError::Value);
                    }
                    let km = if degree % 2 != 0 { "natural" } else { "average" };
                    let (cps, knots) = dxf_math::bspline::global_bspline_interpolation_end_tangents(
                        &fit, tan[0], tan[1], degree, &t, km,
                    )?;
                    json!([Value::Array(cps.into_iter().map(v3j).collect()), knots])
                }
                "first_derivs" => {
                    let t = dxf_math::parametrize::create_t_vector(&fit, method)?;
                    let tan = tan.ok_or(GeoError::Value)?;
                    let (cps, knots) = dxf_math::bspline::global_bspline_interpolation_first_derivatives(
                        &fit, &tan, degree, &t,
                    )?;
                    json!([Value::Array(cps.into_iter().map(v3j).collect()), knots])
                }
                "cad" => {
                    let (cps, knots) = dxf_math::bspline::cad_fit_point_interpolation(&fit)?;
                    json!([Value::Array(cps.into_iter().map(v3j).collect()), knots])
                }
                q => panic!("interp query {q}"),
            })
        })()),
        "local_cubic" => geo((|| {
            // Args: [fit, method, tangents|null]; tangents entries may be
            // null only when the whole list is null.
            let fit = vecs(&a[0]);
            let t = if a[2].is_null() {
                None
            } else {
                Some(vecs(&a[2]))
            };
            let s = dxf_math::bspline::local_cubic_interpolation(
                &fit,
                a[1].as_str().expect("method"),
                t,
            )?;
            Ok(json!([
                Value::Array(s.control_points().into_iter().map(v3j).collect()),
                s.knot_list(),
            ]))
        })()),
        "tvector" => geo((|| {
            let method = a[0].as_str().expect("method");
            if method == "uniform_n" {
                return Ok(jvec(dxf_math::parametrize::uniform_t_vector(a[1].as_i64().expect("n"))?));
            }
            let pts = vecs(&a[1]);
            Ok(match method {
                "uniform" => jvec(dxf_math::parametrize::uniform_t_vector(pts.len() as i64)?),
                "distance" => jvec(dxf_math::parametrize::distance_t_vector(&pts)?),
                "centripetal" => jvec(dxf_math::parametrize::centripetal_t_vector(&pts)?),
                "arc" => jvec(dxf_math::parametrize::arc_t_vector(&pts)?),
                "chord_length" => jf(dxf_math::parametrize::chord_length(&pts)?),
                "arc_distances" => jvec(dxf_math::parametrize::arc_distances(&pts)?),
                "linear_distances" => jvec(dxf_math::parametrize::linear_distances(&pts)?),
                "create" => jvec(dxf_math::parametrize::create_t_vector(&pts, a[2].as_str().expect("kind"))?),
                q => panic!("tvector query {q}"),
            })
        })()),
        "tangents" => geo((|| {
            let pts = vecs(&a[1]);
            Ok(match a[0].as_str().expect("method") {
                "estimate" => Value::Array(
                    dxf_math::parametrize::estimate_tangents(&pts, a[2].as_str().expect("kind"), flag(a.get(3), true))?
                        .into_iter().map(v3j).collect(),
                ),
                "t3" => Value::Array(
                    dxf_math::parametrize::tangents_3_point(&pts, a[2].as_str().expect("kind"), flag(a.get(3), true))?
                        .into_iter().map(v3j).collect(),
                ),
                "t5" => Value::Array(
                    dxf_math::parametrize::tangents_5_point(&pts, flag(a.get(2), true))?.into_iter().map(v3j).collect(),
                ),
                "diff" => Value::Array(
                    dxf_math::parametrize::finite_differences(&pts, flag(a.get(2), true))?.into_iter().map(v3j).collect(),
                ),
                "endmag" => {
                    let (s, e) = dxf_math::parametrize::estimate_end_tangent_magnitude(&pts, a[2].as_str().expect("kind"))?;
                    json!([jf(s), jf(e)])
                }
                "cardinal" => Value::Array(
                    dxf_math::parametrize::cardinal_interpolation(&pts, num(&a[2]))?
                        .into_iter().map(v3j).collect(),
                ),
                q => panic!("tangents query {q}"),
            })
        })()),
        "knotgen" => geo((|| {
            let t = nums(&a[2]);
            Ok(match a[0].as_str().expect("method") {
                "from_param" => json!(dxf_math::bspline::knots_from_parametrization(
                    a[1].as_i64().expect("n"), a[3].as_i64().expect("p"), &t,
                    a[4].as_str().expect("kind"), flag(a.get(5), false),
                )?),
                "avg" => json!(dxf_math::bspline::averaged_knots_unconstrained(
                    a[1].as_i64().expect("n"), a[3].as_i64().expect("p"), &t,
                )?),
                "avg_c" => json!(dxf_math::bspline::averaged_knots_constrained(
                    a[1].as_i64().expect("n"), a[3].as_i64().expect("p"), &t,
                )?),
                "nat" => json!(dxf_math::bspline::natural_knots_unconstrained(
                    a[1].as_i64().expect("n"), a[3].as_i64().expect("p"), &t,
                )?),
                "nat_c" => json!(dxf_math::bspline::natural_knots_constrained(
                    a[1].as_i64().expect("n"), a[3].as_i64().expect("p"), &t,
                )?),
                "double" => json!(dxf_math::bspline::double_knots(
                    a[1].as_i64().expect("n"), a[3].as_i64().expect("p"), &t,
                )?),
                q => panic!("knotgen query {q}"),
            })
        })()),
        "linalg_gauss_vector" => geo(
            dxf_math::linalg::gauss_vector_solver(&mats(&a[0]), &nums(&a[1])).map(jvec),
        ),
        "linalg_gauss_matrix" => geo(
            dxf_math::linalg::gauss_matrix_solver(&mats(&a[0]), &mats(&a[1])).map(|m| jmat(m)),
        ),
        "linalg_gauss_jordan" => geo((|| {
            let (ra, rb) = dxf_math::linalg::gauss_jordan_solver(&mats(&a[0]), &mats(&a[1]))?;
            Ok(json!([jmat(ra), jmat(rb)]))
        })()),
        "linalg_gauss_jordan_inverse" => geo(
            dxf_math::linalg::gauss_jordan_inverse(&mats(&a[0])).map(jmat),
        ),
        "linalg_lu" => geo((|| {
            let lu = dxf_math::linalg::Lu::new(&mats(&a[0]))?;
            Ok(match a[1].as_str().expect("op") {
                "matrix" => jmat(lu.matrix),
                "index" => json!(lu.index),
                "nrows" => json!(lu.nrows()),
                "solve_vector" => jvec(lu.solve_vector(&nums(&a[2]))?),
                "solve_matrix" => jmat(lu.solve_matrix(&mats(&a[2]))?),
                "inverse" => jmat(lu.inverse()?),
                "determinant" => jf(lu.determinant()),
                q => panic!("lu op {q}"),
            })
        })()),
        "linalg_tridiag_vector" => geo(
            dxf_math::linalg::tridiagonal_vector_solver(&nums(&a[0]), &nums(&a[1]), &nums(&a[2]), &nums(&a[3]))
                .map(jvec),
        ),
        "linalg_tridiag_matrix" => geo(
            dxf_math::linalg::tridiagonal_matrix_solver(&nums(&a[0]), &nums(&a[1]), &nums(&a[2]), &mats(&a[3]))
                .map(jmat),
        ),
        "linalg_detect_banded" => json!(dxf_math::linalg::detect_banded_matrix(&mats(&a[0]), flag(a.get(1), true))),
        "linalg_compact_banded" => geo(
            dxf_math::linalg::compact_banded_matrix(&mats(&a[0]), a[1].as_i64().expect("m1"), a[2].as_i64().expect("m2"))
                .map(jmat),
        ),
        "linalg_banded_lu" => geo((|| {
            // Args: [square, m1, m2]; mirrors the oracle-side setup
            // (banded_matrix + BandedMatrixLU).
            let (cm, m1, m2) = banded_setup(&mats(&a[0]))?;
            let (upper, lower, index) =
                dxf_math::linalg::lu_decompose_band(&cm, m1, m2)?;
            Ok(json!([jmat(upper), jmat(lower), index]))
        })()),
        "linalg_banded_solve" => geo((|| {
            // Args: [square, bvec]; the LU triple is rebuilt from the
            // square matrix (mirrors the oracle-side setup).
            let (cm, m1, m2) = banded_setup(&mats(&a[0]))?;
            let (upper, lower, index) =
                dxf_math::linalg::lu_decompose_band(&cm, m1, m2)?;
            dxf_math::linalg::solve_banded_vector(&nums(&a[1]), &upper, &lower, &index, m1, m2)
                .map(jvec)
        })()),
        "linalg_quadratic" => match dxf_math::linalg::quadratic_equation(
            num(&a[0]), num(&a[1]), num(&a[2]), a.get(3).map_or(1e-12, num),
        ) {
            Ok(v) => jvec(v),
            Err(e) => json!({"error": e.name()}),
        },
        "linalg_cubic" => match dxf_math::linalg::cubic_equation(num(&a[0]), num(&a[1]), num(&a[2]), num(&a[3])) {
            Ok(v) => jvec(v),
            Err(e) => json!({"error": e.name()}),
        },
        "linalg_binom" => match dxf_math::linalg::binomial_coefficient(
            a[0].as_i64().expect("k"), a[1].as_i64().expect("i"),
        ) {
            Ok(v) => jf(v),
            Err(e) => json!({"error": e.name()}),
        },
        "bspline_open" => geo((|| {
            let s = dxf_math::bspline::open_uniform_bspline(
                vecs(&a[0]),
                a[1].as_i64().expect("order"),
                if a[2].is_null() { None } else { Some(nums(&a[2])) },
            )?;
            Ok(match a.get(3).and_then(|v| v.as_str()) {
                Some("approximate") => Value::Array(
                    s.approximate(a[4].as_i64().expect("n"))?.into_iter().map(v3j).collect(),
                ),
                _ => json!([
                    Value::Array(s.control_points().into_iter().map(v3j).collect()),
                    s.order(),
                    s.knot_list(),
                    s.weight_list(),
                ]),
            })
        })()),
        "bspline_open_derivs" => geo((|| {
            let s = dxf_math::bspline::open_uniform_bspline(
                vecs(&a[0]),
                a[1].as_i64().expect("order"),
                if a[2].is_null() { None } else { Some(nums(&a[2])) },
            )?;
            let params = s.params(a[4].as_i64().expect("n"))?;
            let e = dxf_math::bspline::Evaluator::new(
                dxf_math::bspline::Basis::new(
                    s.knot_list(),
                    s.order(),
                    s.count(),
                    {
                        let w = s.weight_list();
                        if w.is_empty() {
                            None
                        } else {
                            Some(w)
                        }
                    },
                )?,
                s.control_points(),
            );
            Ok(Value::Array(
                params
                    .into_iter()
                    .map(|t| {
                        Value::Array(
                            e.derivative(t, 2).unwrap_or_default().into_iter().map(v3j).collect(),
                        )
                    })
                    .collect(),
            ))
        })()),
        "bspline_closed" => geo(
            dxf_math::bspline::closed_uniform_bspline(
                vecs(&a[0]), a[1].as_i64().expect("order"),
                if a[2].is_null() { None } else { Some(nums(&a[2])) },
            )
            .map(|s| json!([
                Value::Array(s.control_points().into_iter().map(v3j).collect()),
                s.order(), s.knot_list(), s.weight_list(),
            ])),
        ),
        "nurbs_arc" => geo(
            dxf_math::bspline::nurbs_arc_parameters(num(&a[0]), num(&a[1]), a[2].as_i64().expect("segments")).map(
                |(cps, w, k)| json!([Value::Array(cps.into_iter().map(v3j).collect()), w, k]),
            ),
        ),
        "rbspline_arc" => geo(
            dxf_math::bspline::rational_bspline_from_arc(
                vec3(&a[0]), num(&a[1]), num(&a[2]), num(&a[3]), a[4].as_i64().expect("segments"),
            )
            .map(|s| json!([
                Value::Array(s.control_points().into_iter().map(v3j).collect()),
                s.order(), s.knot_list(), s.weight_list(),
            ])),
        ),
        "rbspline_ellipse" => geo((|| {
            // Spec: [center, major, extrusion, ratio, start, end, segments].
            let e = dxf_math::ellipse::EllipseGeom::new(
                vec3(&a[0]), vec3(&a[1]), vec3(&a[2]), num(&a[3]), num(&a[4]), num(&a[5]), true,
            )?;
            let s = dxf_math::bspline::rational_bspline_from_ellipse(
                e.center, e.major_axis, e.minor_axis, e.start_param, e.end_param,
                a[6].as_i64().expect("segments"),
            )?;
            Ok(json!([
                Value::Array(s.control_points().into_iter().map(v3j).collect()),
                s.order(), s.knot_list(), s.weight_list(),
            ]))
        })()),
        "normalize_knots" => geo(
            dxf_math::bspline::normalize_knots(&nums(&a[0])).map(|v| json!(v)),
        ),
        "round_knots" => json!(dxf_math::bspline::round_knots(&nums(&a[0]), num(&a[1]))),
        "subdivide_params" => geo(
            dxf_math::bspline::subdivide_params(&nums(&a[0])).map(|v| json!(v)),
        ),
        "bspline" => geo((|| {
            fn spec_of(v: &Value) -> Result<dxf_math::bspline::BSpline, GeoError> {
                let weights = if v[3].is_null() { None } else { Some(nums(&v[3])) };
                let knots = if v[2].is_null() { None } else { Some(nums(&v[2])) };
                dxf_math::bspline::BSpline::new(vecs(&v[0]), v[1].as_i64().expect("order"), knots, weights)
            }
            fn spec_out(s: &dxf_math::bspline::BSpline) -> Value {
                json!([
                    Value::Array(s.control_points().into_iter().map(v3j).collect()),
                    s.order(),
                    s.knot_list(),
                    s.weight_list(),
                ])
            }
            let s = &a[0];
            let mut b = spec_of(s)?;
            for op in a[1].as_array().expect("ops") {
                let o = op.as_array().expect("op");
                b = match o[0].as_str().expect("name") {
                    "reverse" => b.reverse()?,
                    "transform" => {
                        let m = dxf_math::Matrix44::from_slice(&nums(&o[1])).map_err(|_| GeoError::Value)?;
                        b.transform(&m)?
                    }
                    "insert_knot" => b.insert_knot(num(&o[1]))?,
                    "knot_refinement" => b.knot_refinement(&nums(&o[1]))?,
                    n => panic!("bspline op {n}"),
                };
            }
            Ok(match a[2].as_str().expect("query") {
                "props" => json!([
                    b.count(), b.order(), b.degree(), b.max_t()?, b.is_clamped(), b.is_rational(),
                    b.knot_list(), b.weight_list(),
                    Value::Array(b.control_points().into_iter().map(v3j).collect()),
                ]),
                "point" => v3j(b.point(num(&a[3]))?),
                "derivative" => Value::Array(
                    b.derivative(num(&a[3][0]), a[3][1].as_i64().expect("n"))?.into_iter().map(v3j).collect(),
                ),
                "approximate" => Value::Array(
                    b.approximate(a[3].as_i64().expect("n"))?.into_iter().map(v3j).collect(),
                ),
                "params" => json!(b.params(a[3].as_i64().expect("n"))?),
                "flattening" => Value::Array(
                    b.flattening(num(&a[3][0]), a[3][1].as_i64().expect("segments"))?.into_iter().map(v3j).collect(),
                ),
                "as_spec" => spec_out(&b),
                q => panic!("bspline query {q}"),
            })
        })()),
        "knots_required" => geo(dxf_math::bspline::required_knot_values(a[0].as_i64().expect("count"), a[1].as_i64().expect("order")).map(|v| json!(v))),
        "knots_uniform" => geo(dxf_math::bspline::uniform_knot_vector(
            a[0].as_i64().expect("count"), a[1].as_i64().expect("order"), flag(a.get(2), false),
        ).map(|v| json!(v))),
        "knots_open" => geo(dxf_math::bspline::open_uniform_knot_vector(
            a[0].as_i64().expect("count"), a[1].as_i64().expect("order"), flag(a.get(2), false),
        ).map(|v| json!(v))),
        "bbasis" => geo(
            dxf_math::bspline::bspline_basis(num(&a[0]), a[1].as_i64().expect("index"), a[2].as_i64().expect("degree"), &nums(&a[3]))
                .map(|v| json!(v)),
        ),
        "bbasis_vector" => geo(
            dxf_math::bspline::bspline_basis_vector(
                num(&a[0]), a[1].as_i64().expect("count"), a[2].as_i64().expect("degree"), &nums(&a[3]),
            )
            .map(|v| json!(v)),
        ),
        "basis" => geo((|| {
            let s = &a[0];
            let weights = if s[3].is_null() { None } else { Some(nums(&s[3])) };
            let b = dxf_math::bspline::Basis::new(
                nums(&s[0]), s[1].as_i64().expect("order"), s[2].as_i64().expect("count"), weights,
            )?;
            // Degenerate twin objects (order<2/count<2, rejected by the
            // Cython constructor): the whole query errors like the
            // pure-Python twin instead of answering piecemeal.
            if a[1].as_str() == Some("props") {
                let max_t = match b.max_t() {
                    Ok(v) => v,
                    Err(e) => return Ok(json!({"error": e.name()})),
                };
                return Ok(json!([b.degree(), b.order(), max_t, b.knots(), b.weights(), b.is_rational()]));
            }
            Ok(match a[1].as_str().expect("query") {
                "find_span" => json!(b.find_span(num(&a[2]))?),
                "basis_funcs" => json!(b.basis_funcs(a[2].as_i64().expect("span"), num(&a[3]))?),
                "basis_vector" => json!(b.basis_vector(num(&a[2]))?),
                "derivatives" => json!(b.basis_funcs_derivatives(a[2].as_i64().expect("span"), num(&a[3]), a[4].as_i64().expect("n"))?),
                "span_weighting" => json!(b.span_weighting(&nums(&a[2]), a[3].as_i64().expect("span"))?),
                q => panic!("basis query {q}"),
            })
        })()),
        "evals" => geo((|| {
            let s = &a[0];
            let weights = if s[3].is_null() { None } else { Some(nums(&s[3])) };
            let b = dxf_math::bspline::Basis::new(
                nums(&s[0]), s[1].as_i64().expect("order"), s[2].as_i64().expect("count"), weights,
            )?;
            let e = dxf_math::bspline::Evaluator::new(b, vecs(&a[1]));
            Ok(match a[2].as_str().expect("query") {
                "point" => v3j(e.point(num(&a[3]))?),
                "derivative" => Value::Array(
                    e.derivative(num(&a[3][0]), a[3][1].as_i64().expect("n"))?.into_iter().map(v3j).collect(),
                ),
                q => panic!("evals query {q}"),
            })
        })()),
        "bspline_more" => geo((|| {
            use dxf_math::bspline::BSpline;
            let spec = |v: &Value| -> Result<BSpline, GeoError> {
                let weights = if v[3].is_null() { None } else { Some(nums(&v[3])) };
                let knots = if v[2].is_null() { None } else { Some(nums(&v[2])) };
                BSpline::new(vecs(&v[0]), v[1].as_i64().expect("order"), knots, weights)
            };
            let out = |s: BSpline| json!([
                s.count(), s.order(), s.knot_list(),
                Value::Array(s.control_points().into_iter().map(v3j).collect()),
            ]);
            let curves = |cs: Vec<Vec<dxf_math::Vec3>>| {
                Value::Array(cs.into_iter().map(|c| Value::Array(c.into_iter().map(v3j).collect())).collect())
            };
            let b = &a[1];
            Ok(match a[0].as_str().expect("kind") {
                "from_fit" => out(dxf_math::bspline::global_bspline_interpolation(&vecs(&b[0]), b[1].as_i64().expect("degree"), None, b[2].as_str().expect("method"))?),
                "ellipse_approx" => out(BSpline::ellipse_approximation(&ellipse_of(&b[0])?, b[1].as_i64().expect("num"))?),
                "arc_approx" => {
                    let arc = Arc::new(point(&b[0]), num(&b[1]), num(&b[2]), num(&b[3]), true);
                    out(BSpline::arc_approximation(&arc, b[4].as_i64().expect("num"))?)
                }
                "cad_cv" => {
                    let t = if b[1].is_null() { None } else { Some(vecs(&b[1])) };
                    out(dxf_math::bspline::fit_points_to_cad_cv(&vecs(&b[0]), t.as_deref())?)
                }
                "cubic_bezier" => out(dxf_math::bspline::fit_points_to_cubic_bezier(&vecs(&b[0]))?),
                "required_fit" => json!(dxf_math::bspline::required_fit_points(b[0].as_i64().expect("order"), flag(b.get(1), true))),
                "required_cp" => json!(dxf_math::bspline::required_control_points(b[0].as_i64().expect("order"))),
                "decomposition" => curves(spec(&b[0])?.bezier_decomposition()?),
                "bezier_approx" => {
                    let segs = if b[2].is_null() { None } else { b[2].as_i64() };
                    let cs = spec(&b[0])?.cubic_bezier_approximation(b[1].as_i64().expect("level"), segs)?;
                    curves(cs.iter().map(|c| c.control_points()).collect())
                }
                "approx_params" => json!(spec(&b[0])?.approximation_params(b[1].as_i64().expect("level"))?),
                "points" => Value::Array(spec(&b[0])?.points(&nums(&b[1]))?.into_iter().map(v3j).collect()),
                "derivatives" => curves(spec(&b[0])?.derivatives(&nums(&b[1]), b[2].as_i64().expect("n"))?),
                q => panic!("bspline_more kind {q}"),
            })
        })()),
        "perlin2" => match dxf_math::perlin::snoise2(num(&a[0]), num(&a[1])) {
            Ok(v) => json!(v),
            Err(e) => json!({"error": e}),
        },
        "perlin3" => match dxf_math::perlin::snoise3(num(&a[0]), num(&a[1]), num(&a[2])) {
            Ok(v) => json!(v),
            Err(e) => json!({"error": e}),
        },
        "perlin_table" => {
            let table: Vec<i64> = a[0]
                .as_array()
                .expect("table")
                .iter()
                .map(|v| v.as_i64().expect("table integer"))
                .collect();
            match dxf_math::perlin::Noise::from_table(&table) {
                Ok(n) => match a[1].as_str().expect("dim") {
                    "2" => match n.noise2(num(&a[2]), num(&a[3])) {
                        Ok(v) => json!(v),
                        Err(e) => json!({"error": e}),
                    },
                    _ => match n.noise3(num(&a[2]), num(&a[3]), num(&a[4])) {
                        Ok(v) => json!(v),
                        Err(e) => json!({"error": e}),
                    },
                },
                Err(e) => json!({"error": e}),
            }
        }
        "perlin_both" => json!({"error": "ValueError"}),
        "perlin_random" => {
            let seed = a[0].as_u64().expect("seed") as u128;
            let bits = 128 - seed.leading_zeros();
            let mut rng = dxf_math::pyrandom::Mt19937::seed_int(seed, bits);
            let Some(period) = a[1].as_i64() else {
                return json!({"transport_error": "period not in signed 64-bit range"});
            };
            match dxf_math::perlin::Noise::randomized(period, &mut rng) {
                Ok(n) => match a[2].as_str().expect("dim") {
                    "2" => match n.noise2(num(&a[3]), num(&a[4])) {
                        Ok(v) => json!(v),
                        Err(e) => json!({"error": e}),
                    },
                    _ => match n.noise3(num(&a[3]), num(&a[4]), num(&a[5])) {
                        Ok(v) => json!(v),
                        Err(e) => json!({"error": e}),
                    },
                },
                Err(e) => json!({"error": e}),
            }
        }
        "tnoise3" => {
            let table: Vec<i64> = a[0]
                .as_array()
                .expect("table")
                .iter()
                .map(|v| v.as_i64().expect("table integer"))
                .collect();
            match dxf_math::perlin::Noise::from_table(&table) {
                Ok(n) => match n.tnoise3(num(&a[1]), num(&a[2]), num(&a[3]), a[4].as_i64().expect("repeat"), a[5].as_i64().expect("base")) {
                    Ok(v) => json!(v),
                    Err(e) => json!({"error": e}),
                },
                Err(e) => json!({"error": e}),
            }
        }
        "wcs" => geo((|| {
            let m = dxf_math::Matrix44::from_slice(&nums(&a[0])).map_err(|_| GeoError::Value)?;
            let t = dxf_math::ocs::WcsTransform::new(&m)?;
            Ok(match a[1].as_str().expect("query") {
                "props" => json!([t.has_uniform_xy_scaling, t.has_uniform_xyz_scaling, t.uniform_scale]),
                "transform_length" => json!(t.transform_length(num(&a[2][0]), a[2][1].as_str().expect("axis"))?),
                q => panic!("wcs query {q}"),
            })
        })()),
        "insert_transform" => {
            let s = &a[0];
            let e = dxf_math::ocs::InsertSystem {
                insert: vec3(&s[0]),
                scale: [num(&s[1][0]), num(&s[1][1]), num(&s[1][2])],
                rotation: num(&s[2]),
                extrusion: vec3(&s[3]),
            };
            let m = dxf_math::Matrix44::from_slice(&nums(&a[1])).map_err(|_| GeoError::Value);
            let m = match m {
                Ok(m) => m,
                Err(_) => return json!({"error": "ValueError"}),
            };
            let tol = a.get(2).map_or(1e-9, num);
            match e.transform(&m, tol) {
                Ok(o) => json!([[o.insert.x, o.insert.y, o.insert.z], o.scale, o.rotation, v3j(o.extrusion)]),
                Err(e) => json!({"error": e.name()}),
            }
        },
        "beziern" => geo((|| {
            // Oracle accepts 2D points (Vec3 pads z=0).
            let v3any = |v: &Value| {
                let a = v.as_array().expect("pt");
                if a.len() == 2 {
                    Vec3::from_xyz(num(&a[0]), num(&a[1]), 0.0)
                } else {
                    vec3(v)
                }
            };
            let cps: Vec<Vec3> = a[0].as_array().expect("cps").iter().map(v3any).collect();
            let b = dxf_math::gbezier::BezierN::new(cps);
            let curve = |b: &dxf_math::gbezier::BezierN| Value::Array(b.control_points().into_iter().map(v3j).collect());
            Ok(match a[1].as_str().expect("op") {
                "control_points" => curve(&b),
                "point" => v3j(b.point(num(&a[2]))?),
                "derivative" => {
                    let (p, d1, d2) = b.derivative(num(&a[2]))?;
                    json!([v3j(p), v3j(d1), v3j(d2)])
                }
                "approximate" => Value::Array(b.approximate(a[2].as_i64().expect("n"))?.into_iter().map(v3j).collect()),
                "params" => json!(b.params(a[2].as_i64().expect("n"))),
                "flattening" => Value::Array(
                    b.flattening(num(&a[2]), a[3].as_i64().expect("segments"))?.into_iter().map(v3j).collect(),
                ),
                "reverse" => curve(&b.reverse()),
                "transform" => {
                    let m = dxf_math::Matrix44::from_slice(&nums(&a[2])).map_err(|_| GeoError::Value)?;
                    curve(&b.transform(&m))
                }
                op => panic!("beziern op {op}"),
            })
        })()),
        "euler" => geo((|| {
            let e = dxf_math::euler::EulerSpiral::new(num(&a[0]))?;
            Ok(match a[1].as_str().expect("query") {
                "radius" => {
                    let r = e.radius(num(&a[2]))?;
                    if r.is_infinite() { json!("__INFINITY__") } else { json!(r) }
                },
                "tangent" => v3j(e.tangent(num(&a[2]))?),
                "distance" => json!(e.distance(num(&a[2]))?),
                "point" => v3j(e.point(num(&a[2]))?),
                "approximate" => Value::Array(
                    e.approximate(num(&a[2][0]), a[2][1].as_i64().expect("segments"))?.into_iter().map(v3j).collect(),
                ),
                "circle_center" => v3j(e.circle_center(num(&a[2]))?),
                "bspline" => {
                    // Solved points diverge Gauss-vs-LAPACK ~1e-12 on
                    // well-conditioned systems; ill-conditioned shapes
                    // (cond > 1e9) are excluded in the test, not here.
                    let s = dxf_math::euler::euler_bspline(
                        num(&a[0]), num(&a[2][0]), a[2][1].as_i64().expect("segments"),
                        a[2][2].as_i64().expect("degree"), a[2][3].as_str().expect("method"),
                    )?;
                    json!([
                        s.count(), s.order(), s.knot_list(),
                        Value::Array(s.control_points().into_iter().map(v3j).collect()),
                    ])
                }
                q => panic!("euler query {q}"),
            })
        })()),
        "ocstransform" => run_ocstransform(a),
        "barycentric" => checked((|| {
            let bc = c3::BarycentricCoordinates::new(vec3(&a[0]), vec3(&a[1]), vec3(&a[2]))?;
            Ok(match a[3].as_str().expect("query") {
                "from_cartesian" => v3j(bc.from_cartesian(vec3(&a[4]))?),
                "to_cartesian" => v3j(bc.to_cartesian(vec3(&a[4]))?),
                q => panic!("barycentric query {q}"),
            })
        })()),
        "ellipse" => run_ellipse(a),
        "ellipse_from_arc" => geo(
            dxf_math::ellipse::EllipseGeom::from_arc(
                vec3(&a[0]), num(&a[1]), vec3(&a[2]), num(&a[3]), num(&a[4]), flag(a.get(5), true),
            )
            .map(|e| ellipse_out(&e)),
        ),
        "ellipse_angle_to_param" => geo(dxf_math::ellipse::angle_to_param(num(&a[0]), num(&a[1])).map(|v| json!(v))),
        "ellipse_param_to_angle" => json!(dxf_math::ellipse::param_to_angle(num(&a[0]), num(&a[1]))),
        "ellipse_mid_param" => json!(dxf_math::ellipse::mid_param(num(&a[0]), num(&a[1]))),
        "ellipse_minor_axis" => geo(dxf_math::ellipse::ellipse_minor_axis(vec3(&a[0]), vec3(&a[1]), num(&a[2])).map(v3j)),
        "ellipse_rytz" => geo(
            dxf_math::ellipse::rytz(vec3(&a[0]), vec3(&a[1])).map(|(maj, min, r)| json!([v3j(maj), v3j(min), r])),
        ),
        "plane" => run_plane(a),
        "plane_from_3p" => checked(c3::Plane::from_3p(vec3(&a[0]), vec3(&a[1]), vec3(&a[2])).map(plane_out)),
        "plane_from_vector" => checked(c3::Plane::from_vector(vec3(&a[0])).map(plane_out)),
        "split_polygon_by_plane" => checked((|| {
            let pl = plane_of(&a[1])?;
            c3::split_polygon_by_plane(&vecs(&a[0]), &pl, flag(a.get(2), true), a.get(3).map_or(c3::PLANE_EPSILON, num)).map(
                |(f, b)| {
                    json!([
                        Value::Array(f.into_iter().map(v3j).collect()),
                        Value::Array(b.into_iter().map(v3j).collect())
                    ])
                },
            )
        })()),
        "intersection_line_polygon_3d" => checked(
            c3::intersection_line_polygon_3d(
                vec3(&a[0]),
                vec3(&a[1]),
                &vecs(&a[2]),
                flag(a.get(3), true),
                flag(a.get(4), true),
                a.get(5).map_or(c3::PLANE_EPSILON, num),
            )
            .map(opt_v3j),
        ),
        "intersection_ray_polygon_3d" => checked(
            c3::intersection_ray_polygon_3d(vec3(&a[0]), vec3(&a[1]), &vecs(&a[2]), flag(a.get(3), true), a.get(4).map_or(c3::PLANE_EPSILON, num))
                .map(opt_v3j),
        ),
        "ocs" => run_ocs(a),
        "ucs" => run_ucs(a),
        "construct3d_upstream" => run_construct3d_upstream(a),
        "ucs_upstream" => run_ucs_upstream(a),
        "bezier3p" => run_bezier(a, 3),
        "bezier4p" => run_bezier(a, 4),
        "cubic_bezier_arc_parameters" => geo(
            bezier::cubic_bezier_arc_parameters(num(&a[0]), num(&a[1]), a[2].as_i64().expect("segments")).map(|v| {
                Value::Array(v.into_iter().map(|q| Value::Array(q.into_iter().map(v3j).collect())).collect())
            }),
        ),
        "cubic_bezier_from_arc" => geo(
            bezier::cubic_bezier_from_arc(vec3(&a[0]), num(&a[1]), num(&a[2]), num(&a[3]), a[4].as_i64().expect("segments")).map(|v| {
                Value::Array(v.iter().map(|b| Value::Array(b.control_points().into_iter().map(v3j).collect())).collect())
            }),
        ),
        "arc" => run_arc(a),
        "face_normal" => checked((|| {
            // Args: [faces, index, abs_tol, query].
            let faces: Vec<Vec<Vec3>> = a[0]
                .as_array()
                .expect("faces")
                .iter()
                .map(|f| vecs(f))
                .collect();
            let face = &faces[a[1].as_i64().expect("index") as usize];
            let tol = num(&a[2]);
            Ok(match a[3].as_str().expect("query") {
                "count" => json!(c3::front_faces_intersect_face_normal(&faces, face, tol)?),
                "outwards" => json!(c3::is_face_normal_pointing_outwards(&faces, face, tol)?),
                q => panic!("face_normal query {q}"),
            })
        })()),
        "earcut" => checked((|| {
            // Args: [exterior, holes, op]. 2D returns coordinate
            // triples in output order; 3D goes through the OCS.
            let ext2: Vec<(f64, f64)> =
                a[0].as_array().expect("ext").iter().map(|v| (num(&v[0]), num(&v[1]))).collect();
            let holes2: Vec<Vec<(f64, f64)>> = a[1]
                .as_array()
                .expect("holes")
                .iter()
                .map(|h| h.as_array().expect("hole").iter().map(|v| (num(&v[0]), num(&v[1]))).collect())
                .collect();
            Ok(match a[2].as_str().expect("op") {
                "triangles" => Value::Array(
                    dxf_math::earcut::earcut_2d(&ext2, &holes2)?
                        .into_iter()
                        .map(|t| json!([[t[0].0, t[0].1], [t[1].0, t[1].1], [t[2].0, t[2].1]]))
                        .collect(),
                ),
                "triangles3d" => Value::Array(
                    dxf_math::earcut::earcut_3d(&vecs(&a[0]), &a[1].as_array().expect("holes").iter().map(|h| vecs(h)).collect::<Vec<_>>())?
                        .into_iter()
                        .map(|t| json!([v3j(t[0]), v3j(t[1]), v3j(t[2])]))
                        .collect(),
                ),
                q => panic!("earcut op {q}"),
            })
        })()),
        "dbscan" => geo((|| {
            // Args: [points, radius, min_points, max_node_size].
            let clusters = dxf_math::clustering::dbscan(
                vecs(&a[0]),
                num(&a[1]),
                a[2].as_i64().expect("min_points") as usize,
                a[3].as_i64().expect("max_node_size") as usize,
            )?;
            Ok(Value::Array(
                clusters
                    .into_iter()
                    .map(|c| Value::Array(c.into_iter().map(v3j).collect()))
                    .collect(),
            ))
        })()),
        "kmeans" => geo((|| {
            // Args: [points, k, max_iter, seed, query]. The seed mirrors
            // `random.seed(seed)` (non-negative int) on the oracle side.
            let seed = a[3].as_u64().expect("seed") as u128;
            let bits = if seed == 0 { 0 } else { 128 - seed.leading_zeros() };
            let clusters = dxf_math::clustering::k_means(
                vecs(&a[0]),
                a[1].as_i64().expect("k") as usize,
                a[2].as_i64().expect("max_iter") as usize,
                seed,
                bits,
            )?;
            Ok(match a[4].as_str().expect("query") {
                "clusters" => Value::Array(
                    clusters
                        .into_iter()
                        .map(|c| Value::Array(c.into_iter().map(v3j).collect()))
                        .collect(),
                ),
                "avg_radius" => json!(dxf_math::clustering::average_cluster_radius(&clusters)),
                "avg_intra" => {
                    json!(dxf_math::clustering::average_intra_cluster_distance(&clusters))
                }
                q => panic!("kmeans query {q}"),
            })
        })()),
        "rtree" => geo((|| {
            // Args: [points, max_node_size, query, arg]. Coordinates cross
            // the bridge (never identity); 2D points pad z=0 like the
            // oracle BoundingBox.
            use dxf_math::rtree::{box_split, Node, RTree};
            fn shape(n: &Node) -> Value {
                match n {
                    Node::Leaf(l) => json!(l.points.len()),
                    Node::Inner(i) => {
                        Value::Array(i.children.iter().map(shape).collect())
                    }
                }
            }
            let mns = a[1].as_i64().expect("max_node_size") as usize;
            let query = a[2].as_str().expect("query");
            if query == "box_split" {
                // Shape of the split over the raw input order.
                return Ok(Value::Array(
                    box_split(vecs(&a[0]), mns).iter().map(shape).collect(),
                ));
            }
            let is_2d = a[0].as_array().map(|arr| arr.iter().all(|v| v.as_array().map(|a| a.len() == 2).unwrap_or(false))).unwrap_or(false);
            let t = RTree::new_with_dim(vecs(&a[0]), mns, is_2d)?;
            Ok(match query {
                "len" => json!(t.len()),
                "iter" => Value::Array(t.iter_points().into_iter().map(v3j).collect()),
                "contains" => json!(t.contains(vec3(&a[3]))?),
                "nearest" => {
                    let (p, d) = t.nearest_neighbor(vec3(&a[3]))?;
                    json!([v3j(p), d])
                }
                "sphere" => Value::Array(
                    t.points_in_sphere(vec3(&a[3][0]), num(&a[3][1]))?
                        .into_iter().map(v3j).collect(),
                ),
                "bbox" => {
                    let lo = vec3(&a[3][0]);
                    let hi = vec3(&a[3][1]);
                    let b = dxf_math::bbox::BBox::new(
                        3, &[[lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z]],
                    );
                    Value::Array(t.points_in_bbox(&b).into_iter().map(v3j).collect())
                }
                "avg_leaf_size" => json!(t.avg_leaf_size(1.0)),
                "avg_envelope_radius" => json!(t.avg_spherical_envelope_radius(1.0)),
                "avg_nn" => json!(t.avg_nn_distance(1.0)),
                "collect_leafs" => {
                    let mut leafs = vec![];
                    t.root().collect_leafs(&mut leafs);
                    let mut sizes: Vec<usize> =
                        leafs.iter().map(|l| l.points.len()).collect();
                    sizes.sort_unstable();
                    json!(sizes)
                }
                q => panic!("rtree query {q}"),
            })
        })()),
        "offset_vertices_2d" => geo(cc::offset_vertices_2d(&points(&a[0]), num(&a[1]), flag(a.get(2), false)).map(pts)),
        "m7_curve" => run_m7_curve(a),
        other => panic!("unknown fn {other}"),
    }
}

fn run_m7_curve(a: &[Value]) -> Value {
    use dxf_math::bezier_more as bm;
    use dxf_math::geom_more as gm;
    let curve_err = |e: bm::CurveError| json!({"error": e.name()});
    let arr = |v: &[Vec3]| Value::Array(v.iter().map(|p| v3j(*p)).collect());
    let arr2 = |v: &[[f64;2]]| Value::Array(v.iter().map(|p| json!([jf(p[0]), jf(p[1])])).collect());
    let v2 = |v: &Value| -> (f64,f64) { let a=v.as_array().unwrap(); (num(&a[0]), num(&a[1])) };
    let cp2 = |v: &Value| -> Vec<[f64;2]> { v.as_array().unwrap().iter().map(|p| { let a=p.as_array().unwrap(); [num(&a[0]), num(&a[1])] }).collect() };
    match a[0].as_str().expect("op") {
        "quadratic_to_cubic" => match bm::quadratic_to_cubic_bezier(&vecs(&a[1])) {
            Ok(r) => arr(&r),
            Err(e) => curve_err(e),
        },
        "g1" => match bm::have_bezier_curves_g1_continuity(&vecs(&a[1]), &vecs(&a[2]), num(&a[3])) {
            Ok(v) => json!(v),
            Err(e) => curve_err(e),
        },
        "split" => {
            let is2d = a[1].as_array().and_then(|v| v.first()).and_then(|p| p.as_array()).map(|p| p.len()==2).unwrap_or(false);
            match bm::split_bezier(&vecs(&a[1]), num(&a[2])) {
                Ok((l, r)) => if is2d {
                    let arr2 = |v: &[Vec3]| Value::Array(v.iter().map(|p| json!([jf(p.x), jf(p.y)])).collect());
                    json!([arr2(&l), arr2(&r)])
                } else {
                    json!([arr(&l), arr(&r)])
                },
                Err(e) => curve_err(e),
            }
        },
        "quad_3p" => match bm::quadratic_bezier_from_3p(vec3(&a[1]), vec3(&a[2]), vec3(&a[3])) {
            Ok(c) => arr(&c),
            Err(e) => curve_err(e),
        },
        "cubic_3p" => match bm::cubic_bezier_from_3p(vec3(&a[1]), vec3(&a[2]), vec3(&a[3])) {
            Ok(c) => arr(&c),
            Err(e) => curve_err(e),
        },
        "ray_cubic_params" => {
            let p = cp2(&a[3]);
            match bm::intersection_params_ray_cubic_bezier(v2(&a[1]), v2(&a[2]), &p) {
                Ok(v) => json!(v.iter().map(|x| jf(*x)).collect::<Vec<_>>()),
                Err(e) => curve_err(e),
            }
        }
        "ray_cubic" => {
            let p = cp2(&a[3]);
            match bm::intersection_ray_cubic_bezier_2d(v2(&a[1]), v2(&a[2]), &p) {
                Ok(v) => arr2(&v),
                Err(e) => curve_err(e),
            }
        }
        "reverse_bezier_curves" => {
            let curves: Vec<Vec<Vec3>> = a[1].as_array().unwrap().iter().map(|c| vecs(c)).collect();
            match bm::reverse_bezier_curves(&curves) {
                Ok(cs) => Value::Array(cs.iter().map(|c| arr(c)).collect()),
                Err(e) => curve_err(e),
            }
        }
        "cubic_bezier_bbox" => match bm::cubic_bezier_bbox_points(&vecs(&a[1]), num(&a[2])) {
            Ok(b) => json!([[jf(b.min[0]),jf(b.min[1]),jf(b.min[2])],[jf(b.max[0]),jf(b.max[1]),jf(b.max[2])]]),
            Err(e) => curve_err(e),
        },
        "quadratic_bezier_bbox" => match bm::quadratic_bezier_bbox_points(&vecs(&a[1]), num(&a[2])) {
            Ok(b) => json!([[jf(b.min[0]),jf(b.min[1]),jf(b.min[2])],[jf(b.max[0]),jf(b.max[1]),jf(b.max[2])]]),
            Err(e) => curve_err(e),
        },
        "interpolation" => match dxf_math::parametrize::cubic_bezier_curves(&vecs(&a[1])) {
            Ok(cs) => Value::Array(cs.iter().map(|c| arr(&c.control_points())).collect()),
            Err(_) => json!({"error": "ValueError"}),
        },
        "interpolation_tangents" => match dxf_math::parametrize::bezier_tangents(&vecs(&a[1]), a[2].as_bool().unwrap_or(true)) {
            Ok(ts) => Value::Array(ts.into_iter().map(v3j).collect()),
            Err(e) => json!({"error": e.name()}),
        },
        "to_bspline" => {
            let curves: Result<Vec<Bezier>, _> = a[1]
                .as_array()
                .expect("curves")
                .iter()
                .map(|c| Bezier::new(&vecs(c), vecs(c).len()))
                .collect();
            match curves.map_err(|_| "ValueError").and_then(|c| dxf_math::bspline::bezier_to_bspline(&c).map_err(|_| "ValueError")) {
                Ok(s) => json!([arr(&s.control_points()), s.order(), s.knot_list()]),
                Err(n) => json!({"error": n}),
            }
        }
        "ccw3d" => checked(gm::is_vertex_order_ccw_3d(&vecs(&a[1]), vec3(&a[2])).map(|b| json!(b))),
        "ccw3d_rot" => {
            let m = if a[1].as_str() == Some("x") { gm::x_rotate(num(&a[2])) } else { gm::y_rotate(num(&a[2])) };
            let vs: Vec<Vec3> = vecs(&a[3])
                .iter()
                .map(|v| {
                    let [x, y, z] = m.transform(v.x, v.y, v.z);
                    Vec3::from_xyz(x, y, z)
                })
                .collect();
            checked(gm::is_vertex_order_ccw_3d(&vs, vec3(&a[4])).map(|b| json!(b)))
        }
        "subdivide_face" => checked(
            gm::subdivide_face(&vecs(&a[1]), flag(a.get(2), true))
                .map(|fs| Value::Array(fs.iter().map(|f| arr(f)).collect())),
        ),
        "arc_chord_length" => json!(dxf_math::ocs::arc_chord_length(num(&a[1]), num(&a[2]))),
        "norm_deg" => json!(gm::normalize_deg_angle(num(&a[1]))),
        "norm_rad" => json!(gm::normalize_rad_angle(num(&a[1]))),
        "mat" => run_m7_mat(&a[1..]),
        "vec2" => run_m7_vec2(&a[1..]),
        "vec3" => run_m7_vec3(&a[1..]),
        "ucs_ctor" => run_m7_ucs(&a[1..]),
        op => panic!("m7_curve op {op}"),
    }
}

fn mat_in(v: &Value) -> dxf_math::Matrix44 {
    dxf_math::Matrix44::from_slice(&nums(v)).expect("16 values")
}

fn mat_out(m: dxf_math::Matrix44) -> Value {
    json!(m.as_array())
}

fn run_m7_mat(a: &[Value]) -> Value {
    use dxf_math::geom_more as gm;
    match a[0].as_str().expect("op") {
        "x_rotate" => mat_out(gm::x_rotate(num(&a[1]))),
        "y_rotate" => mat_out(gm::y_rotate(num(&a[1]))),
        "shear_xy" => mat_out(gm::shear_xy(num(&a[1]), num(&a[2]))),
        "axis_rotate" => geo(ucs::axis_rotate(vec3(&a[1]), num(&a[2])).map(mat_out)),
        "from_2d" => checked(gm::from_2d_transformation(&nums(&a[1])).map(mat_out)),
        "transpose" => mat_out(gm::transpose(&mat_in(&a[1]))),
        "determinant" => json!(gm::determinant(&mat_in(&a[1]))),
        "inverse" => checked(gm::inverse(&mat_in(&a[1])).map(mat_out)),
        "is_cartesian" => checked(gm::is_cartesian(&mat_in(&a[1])).map(|b| json!(b))),
        "is_orthogonal" => checked(gm::is_orthogonal(&mat_in(&a[1])).map(|b| json!(b))),
        "has_2d" => json!(gm::has_matrix_2d_stretching(&mat_in(&a[1]))),
        "has_3d" => json!(gm::has_matrix_3d_stretching(&mat_in(&a[1]))),
        "fast_2d" => json!(gm::fast_2d_transform(&mat_in(&a[1]), &points(&a[2]))
            .into_iter()
            .map(pt)
            .collect::<Vec<_>>()),
        "chain" => mat_out(dxf_math::Matrix44::chain(
            &a[1].as_array().expect("ms").iter().map(mat_in).collect::<Vec<_>>(),
        )),
        op => panic!("m7 mat op {op}"),
    }
}

/// `[kind, "getitem"|"lt"|"eq"|"ctor", ...]` shared by Vec2 (n=2) and Vec3 (n=3).
fn m7_vec_common(op: &str, a: &[Value], n: usize) -> Option<Value> {
    let comps = |v: &Value| -> Vec<f64> { nums(v) };
    match op {
        "ctor" => {
            let args = a[1].as_array().expect("ctor args");
            if n == 3 {
                match dxf_math::Vec3::from_call(args) {
                    Ok(v) => Some(json!([v.x, v.y, v.z])),
                    Err(e) => Some(json!({"error": e.to_string()})),
                }
            } else {
                match dxf_math::Vec2::from_call(args) {
                    Ok(v) => Some(json!([v.x, v.y])),
                    Err(e) => Some(json!({"error": e.to_string()})),
                }
            }
        }
        "getitem" => {
            let vval = &a[1];
            let Some(i) = a[2].as_i64() else {
                return Some(json!({"error": "TypeError"}));
            };
            if n == 3 {
                match dxf_math::Vec3::from_call(std::slice::from_ref(vval)) {
                    Err(e) => Some(json!({"error": e.to_string()})),
                    Ok(v) => match v.get(i) { Ok(x)=>Some(json!(x)), Err(e)=>Some(json!({"error": e.to_string()})) },
                }
            } else {
                match dxf_math::Vec2::from_call(std::slice::from_ref(vval)) {
                    Err(e) => Some(json!({"error": e.to_string()})),
                    Ok(v) => match v.get(i) { Ok(x)=>Some(json!(x)), Err(e)=>Some(json!({"error": e.to_string()})) },
                }
            }
        }
        "lt" => {
            if n == 3 {
                let v1 = match dxf_math::Vec3::from_call(std::slice::from_ref(&a[1])) { Ok(v)=>v, Err(e)=>return Some(json!({"error": e.to_string()})) };
                let v2 = match dxf_math::Vec3::from_call(std::slice::from_ref(&a[2])) { Ok(v)=>v, Err(e)=>return Some(json!({"error": e.to_string()})) };
                Some(json!(v1.lt(v2)))
            } else {
                let v1 = match dxf_math::Vec2::from_call(std::slice::from_ref(&a[1])) { Ok(v)=>v, Err(e)=>return Some(json!({"error": e.to_string()})) };
                let v2 = match dxf_math::Vec2::from_call(std::slice::from_ref(&a[2])) { Ok(v)=>v, Err(e)=>return Some(json!({"error": e.to_string()})) };
                Some(json!(v1.lt(v2)))
            }
        }
        "eq" => Some(json!(comps(&a[1])[..n] == comps(&a[2])[..n])),
        _ => None,
    }
}

fn run_m7_vec2(a: &[Value]) -> Value {
    use dxf_math::geom_more as gm;
    if let Some(r) = m7_vec_common(a[0].as_str().expect("op"), a, 2) {
        return r;
    }
    let p = a.get(1).filter(|v| v.is_array()).map_or((0.0, 0.0), point);
    match a[0].as_str().expect("op") {
        "angle" => json!(gm::v2_angle(p)),
        "angle_deg" => json!(gm::v2_angle_deg(p)),
        "from_angle" => pt(gm::v2_from_angle(num(&a[1]), num(&a[2]))),
        "from_deg_angle" => pt(gm::v2_from_deg_angle(num(&a[1]), num(&a[2]))),
        "det" => json!(gm::v2_det(p, point(&a[2]))),
        "angle_between" => checked(gm::v2_angle_between(p, point(&a[2])).map(|v| json!(v))),
        "orthogonal" => pt(gm::v2_orthogonal(p, flag(a.get(2), true))),
        "rotate" => pt(gm::v2_rotate(p, num(&a[2]))),
        "rotate_deg" => pt(gm::v2_rotate_deg(p, num(&a[2]))),
        "lerp" => pt(gm::v2_lerp(p, point(&a[2]), num(&a[3]))),
        "project" => checked(gm::v2_project(p, point(&a[2])).map(pt)),
        "normalize" => checked(gm::v2_normalize(p, num(&a[2])).map(pt)),
        "truediv" => checked(gm::v2_truediv(p, num(&a[2])).map(pt)),
        "magnitude" => json!(dxf_math::Vec2::from_xy(p.0, p.1).magnitude()),
        "is_close" => {
            let o = point(&a[2]);
            let close = |x: f64, y: f64| {
                let d = (y - x).abs();
                d <= (1e-9 * y).abs() || d <= (1e-9 * x).abs() || d <= 1e-12
            };
            json!(close(p.0, o.0) && close(p.1, o.1))
        }
        op => panic!("m7 vec2 op {op}"),
    }
}

fn run_m7_vec3(a: &[Value]) -> Value {
    use dxf_math::geom_more as gm;
    if let Some(r) = m7_vec_common(a[0].as_str().expect("op"), a, 3) {
        return r;
    }
    let v = if a[1].is_array() && a[0].as_str() != Some("sum") { vec3(&a[1]) } else { Vec3::from_xyz(0.0, 0.0, 0.0) };
    match a[0].as_str().expect("op") {
        "orthogonal" => v3j(gm::v3_orthogonal(v, flag(a.get(2), true))),
        "rotate" => v3j(gm::v3_rotate(v, num(&a[2]))),
        "rotate_deg" => v3j(gm::v3_rotate(v, num(&a[2]) * (std::f64::consts::PI / 180.0))),
        "spatial_angle_deg" => checked(dxf_math::misc_more::v3_spatial_angle_deg(v).map(|x| json!(x))),
        "spatial_angle" => checked(gm::v3_spatial_angle(v).map(|x| json!(x))),
        "angle_between" => checked(gm::v3_angle_between(v, vec3(&a[2])).map(|x| json!(x))),
        "angle_about" => checked(gm::v3_angle_about(v, vec3(&a[2]), vec3(&a[3])).map(|x| json!(x))),
        "angle" => json!(v.angle()),
        "angle_deg" => json!(v.y.atan2(v.x) * (180.0 / std::f64::consts::PI)),
        "magnitude" => json!(v.magnitude()),
        "lerp" => v3j(v.lerp(vec3(&a[2]), num(&a[3]))),
        "truediv" => checked(gm::v3_truediv(v, num(&a[2])).map(|r| v3j(r))),
        "sum" => v3j(vecs(&a[1]).into_iter().fold(Vec3::from_xyz(0.0, 0.0, 0.0), |s, p| s.add(p))),
        op => panic!("m7 vec3 op {op}"),
    }
}

fn run_m7_ucs(a: &[Value]) -> Value {
    // [ctor, origin, axis, point, query, arg]
    geo((|| {
        let (o, ax, p) = (vec3(&a[1]), vec3(&a[2]), vec3(&a[3]));
        let u = match a[0].as_str().expect("ctor") {
            "x_xy" => Ucs::from_x_axis_and_point_in_xy(o, ax, p)?,
            "x_xz" => Ucs::from_x_axis_and_point_in_xz(o, ax, p)?,
            "y_xy" => Ucs::from_y_axis_and_point_in_xy(o, ax, p)?,
            "y_yz" => Ucs::from_y_axis_and_point_in_yz(o, ax, p)?,
            "z_xz" => Ucs::from_z_axis_and_point_in_xz(o, ax, p)?,
            "z_yz" => Ucs::from_z_axis_and_point_in_yz(o, ax, p)?,
            c => panic!("ucs ctor {c}"),
        };
        Ok(match a[4].as_str().expect("query") {
            "axes" => json!([v3j(u.origin()), v3j(u.ux()), v3j(u.uy()), v3j(u.uz())]),
            "is_cartesian" => json!(u.is_cartesian()?),
            "to_ocs_angle_deg" => jf(u.to_ocs_angle_deg(num(&a[5]))?),
            "direction_to_ocs" => v3j(u.direction_to_ocs(vec3(&a[5]))?),
            q => panic!("ucs ctor query {q}"),
        })
    })())
}


fn run_construct3d_upstream(a: &[Value]) -> Value {
    let op = a[0].as_str().expect("op");
    let err = |e: MathError| json!({"error": match e {
        MathError::ZeroDivision => "ZeroDivisionError",
        MathError::Value => "ValueError",
        MathError::Assertion => "AssertionError",
        MathError::Intersection => "IntersectionError",
    }});
    match op {
        "is_planar_face" => c3::is_planar_face(&vecs(&a[1]), num(&a[2])).map(|v| json!(v)).unwrap_or_else(err),
        "subdivide_face" => c3::subdivide_face(&vecs(&a[1]), flag(a.get(2), true))
            .map(|faces| json!(faces.into_iter().map(|f| f.into_iter().map(v3j).collect::<Vec<_>>()).collect::<Vec<_>>()))
            .unwrap_or_else(err),
        "subdivide_ngons" => {
            let faces: Vec<Vec<Vec3>> = a[1].as_array().expect("faces").iter().map(|f| vecs(f)).collect();
            c3::subdivide_ngons(&faces, a[2].as_i64().expect("max"))
                .map(|out| json!(out.into_iter().map(|f| f.into_iter().map(v3j).collect::<Vec<_>>()).collect::<Vec<_>>()))
                .unwrap_or_else(err)
        }
        "normal_vector_3p" => c3::normal_vector_3p(vec3(&a[1]), vec3(&a[2]), vec3(&a[3])).map(v3j).unwrap_or_else(err),
        "safe_normal_vector" => c3::safe_normal_vector(&vecs(&a[1])).map(v3j).unwrap_or_else(err),
        "best_fit_normal" => c3::best_fit_normal(&vecs(&a[1])).map(v3j).unwrap_or_else(err),
        "distance_point_line_3d" => c3::distance_point_line_3d(vec3(&a[1]), vec3(&a[2]), vec3(&a[3])).map(jf).unwrap_or_else(err),
        "intersection_line_line_3d" => {
            let l1 = vecs(&a[1]); let l2 = vecs(&a[2]);
            c3::intersection_line_line_3d(&l1, &l2, flag(a.get(3), true), num(&a[4]))
                .map(|r| r.map(v3j).unwrap_or(Value::Null)).unwrap_or_else(err)
        }
        "basic_transformation" => c3::basic_transformation(vec3(&a[1]), vec3(&a[2]), num(&a[3]))
            .map(|m| { let a = m.as_array(); json!(a.iter().map(|x| jf(*x)).collect::<Vec<_>>()) }).unwrap_or_else(err),
        "plane_new" => c3::Plane::new(vec3(&a[1]), num(&a[2]))
            .map(|p| json!({"normal": v3j(p.normal()), "distance": jf(p.distance_from_origin())})).unwrap_or_else(err),
        "plane_from_3p" => c3::Plane::from_3p(vec3(&a[1]), vec3(&a[2]), vec3(&a[3]))
            .map(|p| json!({"normal": v3j(p.normal()), "distance": jf(p.distance_from_origin())})).unwrap_or_else(err),
        "plane_from_vector" => c3::Plane::from_vector(vec3(&a[1]))
            .map(|p| json!({"normal": v3j(p.normal()), "distance": jf(p.distance_from_origin())})).unwrap_or_else(err),
        "plane_copy" => c3::Plane::new(vec3(&a[1]), num(&a[2])).and_then(|p| p.copy())
            .map(|p| json!({"normal": v3j(p.normal()), "distance": jf(p.distance_from_origin())})).unwrap_or_else(err),
        "plane_eq" => (|| {
            let p1 = c3::Plane::new(vec3(&a[1]), num(&a[2]))?;
            let p2 = c3::Plane::new(vec3(&a[3]), num(&a[4]))?;
            Ok(json!(p1.vector() == p2.vector()))
        })().unwrap_or_else(err),
        "plane_props" => c3::Plane::new(vec3(&a[1]), num(&a[2]))
            .map(|p| json!({"normal": v3j(p.normal()), "distance": jf(p.distance_from_origin()), "vector": v3j(p.vector())})).unwrap_or_else(err),
        "plane_signed_distance_to" => c3::Plane::new(vec3(&a[1]), num(&a[2])).and_then(|p| p.signed_distance_to(vec3(&a[3]))).map(jf).unwrap_or_else(err),
        "plane_distance_to" => c3::Plane::new(vec3(&a[1]), num(&a[2])).and_then(|p| p.distance_to(vec3(&a[3]))).map(jf).unwrap_or_else(err),
        "plane_is_coplanar_vertex" => c3::Plane::new(vec3(&a[1]), num(&a[2])).and_then(|p| p.is_coplanar_vertex(vec3(&a[3]), num(&a[4]))).map(|v| json!(v)).unwrap_or_else(err),
        "plane_is_coplanar_plane" => (|| {
            let p1 = c3::Plane::new(vec3(&a[1]), num(&a[2]))?;
            let p2 = c3::Plane::new(vec3(&a[3]), num(&a[4]))?;
            p1.is_coplanar_plane(&p2, num(&a[5])).map(|v| json!(v))
        })().unwrap_or_else(err),
        "plane_intersect_line" => c3::Plane::new(vec3(&a[1]), num(&a[2]))
            .and_then(|p| p.intersect_line(vec3(&a[3]), vec3(&a[4]), flag(a.get(5), true), num(&a[6])))
            .map(|r| r.map(v3j).unwrap_or(Value::Null)).unwrap_or_else(err),
        "plane_intersect_ray" => c3::Plane::new(vec3(&a[1]), num(&a[2]))
            .and_then(|p| p.intersect_ray(vec3(&a[3]), vec3(&a[4])))
            .map(|r| r.map(v3j).unwrap_or(Value::Null)).unwrap_or_else(err),
        "plane_vertex_location_state" => c3::Plane::new(vec3(&a[1]), num(&a[2]))
            .and_then(|p| p.vertex_location_state(vec3(&a[3]), num(&a[4])))
            .map(|s| json!(s.as_i64())).unwrap_or_else(err),
        "split_polygon_by_plane" => (|| {
            let pl = c3::Plane::new(vec3(&a[2]), num(&a[3]))?;
            c3::split_polygon_by_plane(&vecs(&a[1]), &pl, flag(a.get(4), true), num(&a[5]))
                .map(|(front, back)| json!({"front": front.into_iter().map(v3j).collect::<Vec<_>>(), "back": back.into_iter().map(v3j).collect::<Vec<_>>()}))
        })().unwrap_or_else(err),
        "intersection_line_polygon_3d" => c3::intersection_line_polygon_3d(vec3(&a[1]), vec3(&a[2]), &vecs(&a[3]), flag(a.get(4), true), flag(a.get(5), true), num(&a[6]))
            .map(|r| r.map(v3j).unwrap_or(Value::Null)).unwrap_or_else(err),
        "intersection_ray_polygon_3d" => c3::intersection_ray_polygon_3d(vec3(&a[1]), vec3(&a[2]), &vecs(&a[3]), flag(a.get(4), true), num(&a[5]))
            .map(|r| r.map(v3j).unwrap_or(Value::Null)).unwrap_or_else(err),
        "barycentric_from_cartesian" => c3::BarycentricCoordinates::new(vec3(&a[1]), vec3(&a[2]), vec3(&a[3]))
            .and_then(|b| b.from_cartesian(vec3(&a[4]))).map(v3j).unwrap_or_else(err),
        "barycentric_to_cartesian" => c3::BarycentricCoordinates::new(vec3(&a[1]), vec3(&a[2]), vec3(&a[3]))
            .and_then(|b| b.to_cartesian(vec3(&a[4]))).map(v3j).unwrap_or_else(err),
        "linear_vertex_spacing" => c3::linear_vertex_spacing(vec3(&a[1]), vec3(&a[2]), a[3].as_i64().expect("count"))
            .map(|v| Value::Array(v.into_iter().map(v3j).collect())).unwrap_or_else(err),
        "has_matrix_3d_stretching" => {
            let m = dxf_math::Matrix44::from_slice(&nums(&a[1])).map_err(|_| MathError::Value);
            m.and_then(|m| c3::has_matrix_3d_stretching(&m)).map(|v| json!(v)).unwrap_or_else(err)
        }
        "spherical_envelope" => c3::spherical_envelope(&vecs(&a[1]))
            .map(|(c, r)| json!({"center": v3j(c), "radius": jf(r)})).unwrap_or_else(err),
        "inscribe_circle_tangent_length" => c3::inscribe_circle_tangent_length(vec3(&a[1]), vec3(&a[2]), num(&a[3])).map(jf).unwrap_or_else(err),
        "bending_angle" => c3::bending_angle(vec3(&a[1]), vec3(&a[2]), vec3(&a[3])).map(jf).unwrap_or_else(err),
        "bending_angle_default" => c3::bending_angle(vec3(&a[1]), vec3(&a[2]), Vec3::from_xyz(0.0, 0.0, 1.0)).map(jf).unwrap_or_else(err),
        "any_vertex_inside_face" => c3::any_vertex_inside_face(&vecs(&a[1])).map(v3j).unwrap_or_else(err),
        "front_faces_intersect_face_normal" => {
            let faces: Vec<Vec<Vec3>> = a[1].as_array().expect("faces").iter().map(|f| vecs(f)).collect();
            c3::front_faces_intersect_face_normal(&faces, &vecs(&a[2]), num(&a[3])).map(|v| json!(v)).unwrap_or_else(err)
        }
        "is_face_normal_pointing_outwards" => {
            let faces: Vec<Vec<Vec3>> = a[1].as_array().expect("faces").iter().map(|f| vecs(f)).collect();
            c3::is_face_normal_pointing_outwards(&faces, &vecs(&a[2]), num(&a[3])).map(|v| json!(v)).unwrap_or_else(err)
        }
        "is_vertex_order_ccw_3d" => c3::is_vertex_order_ccw_3d(&vecs(&a[1]), vec3(&a[2])).map(|v| json!(v)).unwrap_or_else(err),
        other => panic!("construct3d_upstream op {other}"),
    }
}

fn run_ucs_upstream(a: &[Value]) -> Value {
    let op = a[0].as_str().expect("op");
    geo((|| {
        Ok(match op {
            "ocs_axes" => {
                let o = ucs::checked_ocs(vec3(&a[1]))?;
                json!([v3j(o.ux()), v3j(o.uy()), v3j(o.uz()), o.transform])
            }
            "ocs_from_wcs" => v3j(ucs::checked_ocs(vec3(&a[1]))?.from_wcs_checked(vec3(&a[2]))?),
            "ocs_to_wcs" => v3j(ucs::checked_ocs(vec3(&a[1]))?.to_wcs_checked(vec3(&a[2]))?),
            "ocs_points_from_wcs" => Value::Array(ucs::checked_ocs(vec3(&a[1]))?.points_from_wcs(&vecs(&a[2]))?.into_iter().map(v3j).collect()),
            "ocs_points_to_wcs" => Value::Array(ucs::checked_ocs(vec3(&a[1]))?.points_to_wcs(&vecs(&a[2]))?.into_iter().map(v3j).collect()),
            "ucs" => {
                let spec = &a[1];
                let mut u = Ucs::new(vec3(&spec[0]), opt_v3(&spec[1]), opt_v3(&spec[2]), opt_v3(&spec[3]))?;
                for opv in a[2].as_array().expect("ops") {
                    let o = opv.as_array().expect("op");
                    match o[0].as_str().expect("name") {
                        "rotate" => u = u.rotate(vec3(&o[1]), num(&o[2]))?,
                        "rotate_local_x" => u = u.rotate_local_x(num(&o[1]))?,
                        "rotate_local_y" => u = u.rotate_local_y(num(&o[1]))?,
                        "rotate_local_z" => u = u.rotate_local_z(num(&o[1]))?,
                        "shift" => u.shift(vec3(&o[1]))?,
                        "moveto" => u.moveto(vec3(&o[1]))?,
                        n => panic!("ucs op {n}"),
                    };
                }
                let query = a[3].as_str().expect("query");
                let arg = a.get(4);
                match query {
                    "axes" => json!([v3j(u.origin()), v3j(u.ux()), v3j(u.uy()), v3j(u.uz())]),
                    "copy_axes" => {
                        let c = u.copy();
                        json!([v3j(c.origin()), v3j(c.ux()), v3j(c.uy()), v3j(c.uz()), true, true])
                    }
                    "is_cartesian" => json!(u.is_cartesian()?),
                    "to_wcs" => v3j(u.to_wcs(vec3(arg.expect("arg")))?),
                    "from_wcs" => v3j(u.from_wcs(vec3(arg.expect("arg")))?),
                    "direction_to_wcs" => v3j(u.direction_to_wcs(vec3(arg.expect("arg")))?),
                    "direction_from_wcs" => v3j(u.direction_from_wcs(vec3(arg.expect("arg")))?),
                    "to_ocs" => v3j(u.to_ocs(vec3(arg.expect("arg")))?),
                    "direction_to_ocs" => v3j(u.direction_to_ocs(vec3(arg.expect("arg")))?),
                    "to_ocs_angle_deg" => jf(u.to_ocs_angle_deg(num(arg.expect("arg")))?),
                    "to_ocs_angle_rad" => jf(u.to_ocs_angle_rad(num(arg.expect("arg")))?),
                    "points_to_wcs" => Value::Array(u.points_to_wcs(&vecs(arg.expect("arg")))?.into_iter().map(v3j).collect()),
                    "points_from_wcs" => Value::Array(u.points_from_wcs(&vecs(arg.expect("arg")))?.into_iter().map(v3j).collect()),
                    "points_to_ocs" => Value::Array(u.points_to_ocs(&vecs(arg.expect("arg")))?.into_iter().map(v3j).collect()),
                    q => panic!("ucs query {q}"),
                }
            }
            "ucs_transform" => {
                let spec = &a[1];
                let mut u = Ucs::new(vec3(&spec[0]), opt_v3(&spec[1]), opt_v3(&spec[2]), opt_v3(&spec[3]))?;
                let m = mat_in(&a[2]);
                u.transform(&m)?;
                json!([v3j(u.origin()), v3j(u.ux()), v3j(u.uy()), v3j(u.uz())])
            }
            "ucs_from" => {
                let ctor = a[1].as_str().expect("ctor");
                let (o, ax, p) = (vec3(&a[2]), vec3(&a[3]), vec3(&a[4]));
                let u = match ctor {
                    "from_x_axis_and_point_in_xy" => Ucs::from_x_axis_and_point_in_xy(o, ax, p)?,
                    "from_x_axis_and_point_in_xz" => Ucs::from_x_axis_and_point_in_xz(o, ax, p)?,
                    "from_y_axis_and_point_in_xy" => Ucs::from_y_axis_and_point_in_xy(o, ax, p)?,
                    "from_y_axis_and_point_in_yz" => Ucs::from_y_axis_and_point_in_yz(o, ax, p)?,
                    "from_z_axis_and_point_in_xz" => Ucs::from_z_axis_and_point_in_xz(o, ax, p)?,
                    "from_z_axis_and_point_in_yz" => Ucs::from_z_axis_and_point_in_yz(o, ax, p)?,
                    c => panic!("ucs from ctor {c}"),
                };
                let query = a[5].as_str().expect("query");
                match query {
                    "axes" => json!([v3j(u.origin()), v3j(u.ux()), v3j(u.uy()), v3j(u.uz())]),
                    "is_cartesian" => json!(u.is_cartesian()?),
                    "to_wcs" => v3j(u.to_wcs(vec3(a.get(6).expect("arg")))?),
                    "to_ocs" => v3j(u.to_ocs(vec3(a.get(6).expect("arg")))?),
                    q => panic!("ucs from query {q}"),
                }
            }
            "passthrough" => {
                let q = a[1].as_str().expect("query");
                let mut u = ucs::PassThroughUcs::new();
                match q {
                    "axes" => json!([v3j(u.origin()), v3j(u.ux()), v3j(u.uy()), v3j(u.uz())]),
                    "origin" => v3j(u.origin()),
                    "is_cartesian" => json!(u.is_cartesian()),
                    "to_wcs" => v3j(u.to_wcs(vec3(&a[2]))),
                    "from_wcs" => v3j(u.from_wcs(vec3(&a[2]))),
                    "to_ocs" => v3j(u.to_ocs(vec3(&a[2]))),
                    "direction_to_wcs" => v3j(u.direction_to_wcs(vec3(&a[2]))),
                    "direction_from_wcs" => v3j(u.direction_from_wcs(vec3(&a[2]))),
                    "ucs_direction_to_ocs_direction" => v3j(u.ucs_direction_to_ocs_direction(vec3(&a[2]))),
                    "points_to_wcs" => Value::Array(u.points_to_wcs(&vecs(&a[2])).into_iter().map(v3j).collect()),
                    "points_from_wcs" => Value::Array(u.points_from_wcs(&vecs(&a[2])).into_iter().map(v3j).collect()),
                    "points_to_ocs" => Value::Array(u.points_to_ocs(&vecs(&a[2])).into_iter().map(v3j).collect()),
                    "to_ocs_angle_deg" => jf(u.to_ocs_angle_deg(num(&a[2]))),
                    "to_ocs_angle_rad" => jf(u.to_ocs_angle_rad(num(&a[2]))),
                    "shift" => { u.shift(vec3(&a[2]))?; json!(true) }
                    "moveto" => { u.moveto(vec3(&a[2]))?; json!(true) }
                    "transform" => { u.transform(&mat_in(&a[2]))?; json!(true) }
                    "origin_set" => { u.set_origin(vec3(&a[2]))?; json!(true) }
                    q => panic!("passthrough query {q}"),
                }
            }
            other => panic!("ucs_upstream op {other}"),
        })
    })())
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: math_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(|c| json!({"id": c["id"], "value": run(c)})).collect();
    let mut out = serde_json::to_string_pretty(&json!({"results": results})).expect("serialize");
    out = out.replace("\"__INFINITY__\"", "Infinity");
    fs::write(&args[2], out).expect("write output");
}
