//! Port of the pure-geometry parts of `ezdxf.render.forms`.

use crate::mesh::{me, Kind, MeshBuilder, ASSERTION_ERROR};
use dxf_math::constructions::py_sum;
use dxf_math::euler::EulerSpiral;
use dxf_math::ocs::arc_angle_span_rad;
use dxf_math::ucs::{axis_rotate, Ucs};
use dxf_math::{Matrix44, Vec3};
use std::f64::consts::{PI, TAU};

/// Python exception type name raised by the oracle.
pub type Err = &'static str;

pub const VALUE_ERROR: Err = "ValueError";
pub const ZERO_DIVISION: Err = "ZeroDivisionError";
pub const INDEX_ERROR: Err = "IndexError";

pub fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::from_xyz(x, y, z)
}

pub fn circle(count: i64, radius: f64, elevation: f64, close: bool) -> Result<Vec<Vec3>, Err> {
    if count == 0 {
        return Err(ZERO_DIVISION);
    }
    let delta = TAU / count as f64;
    let mut alpha: f64 = 0.0;
    let mut out = Vec::new();
    for _ in 0..count.max(0) {
        out.push(v3(alpha.cos() * radius, alpha.sin() * radius, elevation));
        alpha += delta;
    }
    if close {
        out.push(v3(radius, 0.0, elevation));
    }
    Ok(out)
}

pub fn ellipse(count: i64, rx: f64, ry: f64, start: f64, end: f64, elevation: f64) -> Result<Vec<Vec3>, Err> {
    if count == 1 {
        return Err(ZERO_DIVISION);
    }
    let delta = (end - start) / (count - 1) as f64;
    let mut out = Vec::new();
    for p in 0..count.max(0) {
        let alpha = start + p as f64 * delta;
        if alpha.is_infinite() {
            return Err(VALUE_ERROR);
        }
        out.push(v3(alpha.cos() * rx, alpha.sin() * ry, elevation));
    }
    Ok(out)
}

pub fn euler_spiral(count: i64, length: f64, curvature: f64, elevation: f64) -> Result<Vec<Vec3>, Err> {
    if count < 2 {
        return Err(VALUE_ERROR);
    }
    if !length.is_finite() || !elevation.is_finite() || !curvature.is_finite() {
        // match Python as_float / EulerSpiral validation errors
        if !length.is_finite() {
            return Err(VALUE_ERROR);
        }
        if !elevation.is_finite() {
            return Err(VALUE_ERROR);
        }
        return Err(VALUE_ERROR);
    }
    if length < 0.0 {
        return Err(VALUE_ERROR);
    }
    let spiral = EulerSpiral::new(curvature).map_err(geo)?;
    let pts = spiral.approximate(length, count - 1).map_err(geo)?;
    Ok(pts.into_iter().map(|v| v3(v.x, v.y, elevation)).collect())
}

pub fn square(size: f64, center: bool) -> Vec<Vec3> {
    if center {
        let a = size / 2.0;
        vec![v3(-a, -a, 0.0), v3(a, -a, 0.0), v3(a, a, 0.0), v3(-a, a, 0.0)]
    } else {
        vec![v3(0.0, 0.0, 0.0), v3(size, 0.0, 0.0), v3(size, size, 0.0), v3(0.0, size, 0.0)]
    }
}

pub fn boxf(sx: f64, sy: f64, center: bool) -> Vec<Vec3> {
    if center {
        let a = sx / 2.0;
        let b = sy / 2.0;
        vec![v3(-a, -b, 0.0), v3(a, -b, 0.0), v3(a, b, 0.0), v3(-a, b, 0.0)]
    } else {
        vec![v3(0.0, 0.0, 0.0), v3(sx, 0.0, 0.0), v3(sx, sy, 0.0), v3(0.0, sy, 0.0)]
    }
}

fn sin_deg(v: f64) -> Result<f64, Err> {
    let r = v.to_radians();
    if r.is_infinite() { return Err(VALUE_ERROR); }
    Ok(r.sin())
}
fn tan_deg(v: f64) -> Result<f64, Err> {
    let r = v.to_radians();
    if r.is_infinite() { return Err(VALUE_ERROR); }
    Ok(r.tan())
}

pub fn open_arrow(size: f64, angle: f64) -> Result<Vec<Vec3>, Err> {
    let h = sin_deg(angle / 2.0)? * size;
    Ok(vec![v3(-size, h, 0.0), v3(0.0, 0.0, 0.0), v3(-size, -h, 0.0)])
}

pub fn arrow2(size: f64, angle: f64, beta: f64) -> Result<Vec<Vec3>, Err> {
    let h = sin_deg(angle / 2.0)? * size;
    let back_step = tan_deg(beta)? * h;
    Ok(vec![v3(-size, h, 0.0), v3(0.0, 0.0, 0.0), v3(-size, -h, 0.0), v3(-size + back_step, 0.0, 0.0)])
}

pub fn ngon(
    count: i64,
    length: Option<f64>,
    radius: Option<f64>,
    rotation: f64,
    elevation: f64,
    close: bool,
) -> Result<Vec<Vec3>, Err> {
    if count < 3 {
        return Err(VALUE_ERROR);
    }

    let radius = if let Some(length) = length {
        if length <= 0.0 {
            return Err(VALUE_ERROR);
        }
        let denom = (PI / count as f64).sin();
        length / 2.0 / denom
    } else if let Some(r) = radius {
        if r <= 0.0 {
            return Err(VALUE_ERROR);
        }
        r
    } else {
        return Err(VALUE_ERROR);
    };
    let delta = TAU / count as f64;
    let mut angle = rotation;
    let mut out = Vec::new();
    for _ in 0..count {
        if angle.is_infinite() {
            return Err(VALUE_ERROR);
        }
        out.push(v3(radius * angle.cos(), radius * angle.sin(), elevation));
        angle += delta;
    }
    if close {
        out.push(out[0]);
    }
    Ok(out)
}

pub fn star(count: i64, r1: f64, r2: f64, rotation: f64, elevation: f64, close: bool) -> Result<Vec<Vec3>, Err> {
    if count < 3 || r1 <= 0.0 || r2 <= 0.0 {
        return Err(VALUE_ERROR);
    }
    let c1 = ngon(count, None, Some(r1), rotation, elevation, false)?;
    let c2 = ngon(count, None, Some(r2), PI / count as f64 + rotation, elevation, false)?;
    let mut out = Vec::new();
    for (a, b) in c1.iter().zip(c2.iter()) {
        out.push(*a);
        out.push(*b);
    }
    if close {
        out.push(out[0]);
    }
    Ok(out)
}

pub fn gear(
    count: i64,
    top_width: f64,
    bottom_width: f64,
    height: f64,
    outside_radius: f64,
    elevation: f64,
    close: bool,
) -> Result<Vec<Vec3>, Err> {
    if count < 3
        || outside_radius <= 0.0
        || top_width <= 0.0
        || bottom_width <= 0.0
        || height <= 0.0
        || height >= outside_radius
    {
        return Err(VALUE_ERROR);
    }
    let base_radius = outside_radius - height;
    let top_arg = top_width / 2.0 / outside_radius;
    let alpha_top = top_arg.asin();
    if alpha_top.is_nan() && !top_arg.is_nan() {
        return Err(VALUE_ERROR);
    }
    let bottom_arg = bottom_width / 2.0 / base_radius;
    let alpha_bottom = bottom_arg.asin();
    if alpha_bottom.is_nan() && !bottom_arg.is_nan() {
        return Err(VALUE_ERROR);
    }
    let alpha_difference = (alpha_bottom - alpha_top) / 2.0;
    let beta = (TAU - count as f64 * alpha_bottom) / count as f64;
    let mut angle = -alpha_top / 2.0;
    let mut state = 0;
    let mut out = Vec::new();
    for _ in 0..4 * count {
        let radius = if state == 0 || state == 1 { outside_radius } else { base_radius };
        out.push(v3(radius * angle.cos(), radius * angle.sin(), elevation));
        match state {
            0 => angle += alpha_top,
            1 => angle += alpha_difference,
            2 => angle += beta,
            _ => angle += alpha_difference,
        }
        state += 1;
        if state > 3 {
            state = 0;
        }
    }
    if close {
        out.push(out[0]);
    }
    Ok(out)
}

fn py_float(s: &str) -> Result<f64, Err> {
    dxf_codec::pynum::py_float_parse(s).ok_or(VALUE_ERROR)
}

pub fn turtle(commands: &str, start: (f64, f64), angle: f64) -> Result<Vec<(f64, f64)>, Err> {
    let mut angle = angle;
    let mut cursor = start;
    let mut out = vec![cursor];
    for cmd in commands.split(' ') {
        let cmd = cmd.trim();
        let first = cmd.chars().next().ok_or(INDEX_ERROR)?;
        let rest = &cmd[first.len_utf8()..];
        match first {
            'l' => angle += if rest.is_empty() { 90.0 } else { py_float(rest)? },
            'r' => angle -= if rest.is_empty() { 90.0 } else { py_float(rest)? },
            '@' => {
                let parts: Vec<&str> = rest.split(',').collect();
                if parts.len() != 2 {
                    return Err(VALUE_ERROR);
                }
                let x = py_float(parts[0])?;
                let y = py_float(parts[1])?;
                cursor = (cursor.0 + x, cursor.1 + y);
                out.push(cursor);
            }
            _ => {
                let length = py_float(cmd)?;
                let rad = angle * (PI / 180.0);
                cursor = (cursor.0 + rad.cos() * length, cursor.1 + rad.sin() * length);
                out.push(cursor);
            }
        }
    }
    Ok(out)
}

pub fn translate(vertices: &[Vec3], vec: Vec3) -> Vec<Vec3> {
    vertices.iter().map(|p| vec.add(*p)).collect()
}

fn v2_hypot(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return x + y;
    }
    let ax = x.abs();
    let ay = y.abs();
    let m = if ax > ay { ax } else { ay };
    if m == 0.0 {
        return 0.0;
    }
    if m.is_infinite() {
        return m;
    }
    let x = x / m;
    let y = y / m;
    m * (x * x + y * y).sqrt()
}

fn v3_hypot(x: f64, y: f64, z: f64) -> f64 {
    if x.is_nan() || y.is_nan() || z.is_nan() {
        return x + y + z;
    }
    let ax = x.abs();
    let ay = y.abs();
    let az = z.abs();
    let mut m = if ax > ay { ax } else { ay };
    if az > m { m = az; }
    if m == 0.0 { return 0.0; }
    if m.is_infinite() { return m; }
    let x = x / m;
    let y = y / m;
    let z = z / m;
    m * (x * x + y * y + z * z).sqrt()
}

fn v3_normalize(v: Vec3, length: f64) -> Vec3 {
    let m = v3_hypot(v.x, v.y, v.z);
    v3(v.x * (length / m), v.y * (length / m), v.z * (length / m))
}

fn axis_rotate_cy(axis: Vec3, angle: f64) -> Result<Matrix44, Err> {
    if axis.magnitude() == 0.0 {
        return Err(ZERO_DIVISION);
    }
    let (cos_a, sin_a) = (angle.cos(), angle.sin());
    let omc = 1.0 - cos_a;
    let a = v3_normalize(axis, 1.0);
    let (x, y, z) = (a.x, a.y, a.z);
    Ok(Matrix44::from_rows([
        [x * x * omc + cos_a, y * x * omc + z * sin_a, x * z * omc - y * sin_a, 0.0],
        [x * y * omc - z * sin_a, y * y * omc + cos_a, y * z * omc + x * sin_a, 0.0],
        [x * z * omc + y * sin_a, y * z * omc - x * sin_a, z * z * omc + cos_a, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]))
}

/// Cython `Vec3.rotate`.
pub fn vec_rotate(v: Vec3, angle: f64) -> Vec3 {
    let a = v.y.atan2(v.x) + angle;
    let m = v2_hypot(v.x, v.y);
    let r = Vec3::from_angle(a, m);
    v3(r.x, r.y, v.z)
}

pub fn rotate(vertices: &[Vec3], angle: f64, deg: bool) -> Vec<Vec3> {
    let angle = if deg { angle * (PI / 180.0) } else { angle };
    vertices.iter().map(|v| vec_rotate(*v, angle)).collect()
}

pub fn scale(vertices: &[Vec3], s: Vec3) -> Vec<Vec3> {
    vertices.iter().map(|v| v3(v.x * s.x, v.y * s.y, v.z * s.z)).collect()
}

pub fn close_polygon(vertices: &[Vec3], rel_tol: f64, abs_tol: f64) -> Result<Vec<Vec3>, Err> {
    let mut poly = vertices.to_vec();
    let first = *poly.first().ok_or(INDEX_ERROR)?;
    let last = *poly.last().ok_or(INDEX_ERROR)?;
    // Python indexes the vertices first, then isclose validates tolerances.
    if rel_tol < 0.0 || abs_tol < 0.0 {
        return Err(VALUE_ERROR);
    }
    if !first.isclose(last, rel_tol, abs_tol) {
        poly.push(first);
    }
    Ok(poly)
}

pub const OVERFLOW_ERROR: Err = "OverflowError";

pub fn helix(radius: f64, pitch: f64, turns: f64, resolution: i64, ccw: bool) -> Result<Vec<Vec3>, Err> {
    let mut step = 1.0 / resolution.max(1) as f64;
    if !ccw {
        step = -step;
    }
    let total_f = turns / step.abs();
    if total_f.is_nan() {
        return Err(VALUE_ERROR);
    }
    if total_f.is_infinite() {
        return Err(OVERFLOW_ERROR);
    }
    let total = total_f as i64;
    Ok((0..=total)
        .map(|i| {
            let t = step * i as f64;
            let angle = t * TAU;
            v3(angle.cos() * radius, angle.sin() * radius, t.abs() * pitch)
        })
        .collect())
}

// --- mesh forms ---------------------------------------------------------------

use dxf_math::constructions::GeoError;
use dxf_math::bspline;

fn merger() -> MeshBuilder {
    MeshBuilder::new(Kind::Merger, 6)
}

fn reversed(vs: &[Vec3]) -> Vec<Vec3> {
    vs.iter().rev().copied().collect()
}

fn drop_last(vs: &[Vec3]) -> &[Vec3] {
    if vs.is_empty() {
        vs
    } else {
        &vs[..vs.len() - 1]
    }
}

fn py_mod(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r != 0.0 && (r < 0.0) != (b < 0.0) {
        r + b
    } else {
        r
    }
}

/// `math.isclose(a, b)` with the default rel_tol 1e-9 and abs_tol 0.
fn py_isclose0(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    if a.is_infinite() || b.is_infinite() {
        return false;
    }
    let diff = (b - a).abs();
    diff <= 1e-9 * b.abs() || diff <= 1e-9 * a.abs()
}

fn geo(e: GeoError) -> Err {
    e.name()
}

pub fn cube(center: bool) -> MeshBuilder {
    crate::mesh::cube(center)
}

pub fn quad_connection_faces(start: &[Vec3], end: &[Vec3]) -> Result<Vec<Vec<Vec3>>, Err> {
    let (mut v0_prev, mut v1_prev) = (*start.first().ok_or(INDEX_ERROR)?, *end.first().ok_or(INDEX_ERROR)?);
    let mut out = Vec::new();
    for (v0, v1) in start[1..].iter().zip(end[1..].iter()) {
        out.push(vec![v0_prev, *v0, *v1, v1_prev]);
        v0_prev = *v0;
        v1_prev = *v1;
    }
    Ok(out)
}

pub fn tri_connection_faces(start: &[Vec3], end: &[Vec3]) -> Result<Vec<Vec<Vec3>>, Err> {
    let (mut v0_prev, mut v1_prev) = (*start.first().ok_or(INDEX_ERROR)?, *end.first().ok_or(INDEX_ERROR)?);
    let mut out = Vec::new();
    for (v0, v1) in start[1..].iter().zip(end[1..].iter()) {
        out.push(vec![*v1, v1_prev, v0_prev]);
        out.push(vec![v0_prev, *v0, *v1]);
        v0_prev = *v0;
        v1_prev = *v1;
    }
    Ok(out)
}

pub fn connection_faces(start: &[Vec3], end: &[Vec3], quad: bool) -> Result<Vec<Vec<Vec3>>, Err> {
    if start.len() != end.len() {
        return Err(ASSERTION_ERROR);
    }
    if quad {
        quad_connection_faces(start, end)
    } else {
        tri_connection_faces(start, end)
    }
}

fn face_generator(start: &[Vec3], end: &[Vec3], quads: bool) -> Result<Vec<Vec<Vec3>>, Err> {
    if quads {
        quad_connection_faces(start, end)
    } else {
        tri_connection_faces(start, end)
    }
}

fn close_poly(v: &[Vec3]) -> Result<Vec<Vec3>, Err> {
    close_polygon(v, 1e-9, 1e-12)
}

pub fn extrude(profile: &[Vec3], path: &[Vec3], close: bool, caps: bool) -> Result<MeshBuilder, Err> {
    let mut mesh = merger();
    let mut sweeping = profile.to_vec();
    if close {
        sweeping = close_poly(&sweeping)?;
    }
    if caps {
        mesh.add_face(&reversed(drop_last(&sweeping)));
    }
    let mut start_point = *path.first().ok_or(INDEX_ERROR)?;
    for target_point in &path[1..] {
        let translation = target_point.sub(start_point);
        let target_profile: Vec<Vec3> = sweeping.iter().map(|v| v.add(translation)).collect();
        for face in quad_connection_faces(&sweeping, &target_profile)? {
            mesh.add_face(&face);
        }
        sweeping = target_profile;
        start_point = *target_point;
    }
    if caps {
        mesh.add_face(drop_last(&sweeping));
    }
    Ok(mesh.copy_plain())
}

pub fn partial_path_factors(path: &[Vec3]) -> Result<Vec<f64>, Err> {
    let partial: Vec<f64> = path.windows(2).map(|w| w[0].distance(w[1])).collect();
    let total = py_sum(&partial);
    let mut factors = vec![0.0];
    let mut partial_sum = 0.0;
    for pl in &partial {
        partial_sum += pl;
        if total == 0.0 {
            return Err(ZERO_DIVISION);
        }
        factors.push(partial_sum / total);
    }
    Ok(factors)
}

pub fn divide_path_into_steps(path: &[Vec3], max_step: f64) -> Result<Vec<Vec3>, Err> {
    let mut new_path = vec![*path.first().ok_or(INDEX_ERROR)?];
    for w in path.windows(2) {
        let (mut v0, v1) = (w[0], w[1]);
        let seg = v1.sub(v0);
        let length = seg.magnitude();
        if length > max_step {
            if max_step == 0.0 {
                return Err(ZERO_DIVISION);
            }
            let parts_f = (length / max_step).ceil();
            if parts_f.is_nan() {
                return Err(VALUE_ERROR);
            }
            if !parts_f.is_finite() {
                return Err(OVERFLOW_ERROR);
            }
            let parts = parts_f as i64;
            if parts == 0 {
                return Err(ZERO_DIVISION);
            }
            let step = seg.mul(1.0 / parts as f64);
            for _ in 0..(parts - 1).max(0) {
                v0 = v0.add(step);
                new_path.push(v0);
            }
        }
        new_path.push(v1);
    }
    Ok(new_path)
}

#[allow(clippy::too_many_arguments)]
pub fn extrude_twist_scale(
    profile: &[Vec3],
    path: &[Vec3],
    twist: f64,
    scale: f64,
    step_size: f64,
    close: bool,
    caps: bool,
    quads: bool,
) -> Result<MeshBuilder, Err> {
    let mut mesh = merger();
    let mut sweeping = profile.to_vec();
    if close {
        sweeping = close_poly(&sweeping)?;
    }
    if caps {
        mesh.add_face(&reversed(drop_last(&sweeping)));
    }
    let mut extrusion = path.to_vec();
    if step_size != 0.0 {
        extrusion = divide_path_into_steps(&extrusion, step_size)?;
    }
    let factors = partial_path_factors(&extrusion)?;
    let start_point = *extrusion.first().ok_or(INDEX_ERROR)?;
    let mut prev = sweeping.clone();
    for (target, factor) in extrusion[1..].iter().zip(factors[1..].iter()) {
        let current_scale = 1.0 + (scale - 1.0) * factor;
        let current_rotation = twist * factor;
        if current_rotation.is_infinite() {
            return Err(VALUE_ERROR);
        }
        let t = target.sub(start_point);
        let sc = current_scale * current_rotation.cos();
        let ss = current_scale * current_rotation.sin();
        let m = Matrix44::from_rows([
            [sc, ss, 0.0, 0.0],
            [-ss, sc, 0.0, 0.0],
            [0.0, 0.0, current_scale, 0.0],
            [t.x, t.y, t.z, 1.0],
        ]);
        let target_profile = transform_all(&m, &sweeping);
        for face in face_generator(&prev, &target_profile, quads)? {
            mesh.add_face(&face);
        }
        prev = target_profile;
    }
    if caps {
        mesh.add_face(drop_last(&prev));
    }
    Ok(mesh.copy_plain())
}

fn transform_all(m: &Matrix44, vs: &[Vec3]) -> Vec<Vec3> {
    vs.iter()
        .map(|v| {
            let t = m.transform(v.x, v.y, v.z);
            v3(t[0], t[1], t[2])
        })
        .collect()
}

pub fn cone(count: i64, radius: f64, apex: Vec3, caps: bool) -> Result<MeshBuilder, Err> {
    let mut mesh = merger();
    let mut base_circle = circle(count, radius, 0.0, true)?;
    if apex.z < 0.0 {
        base_circle.reverse();
    }
    for w in base_circle.windows(2) {
        mesh.add_face(&[w[0], w[1], apex]);
    }
    if caps {
        mesh.add_face(&reversed(&base_circle));
    }
    Ok(mesh.copy_plain())
}

pub fn cylinder(count: i64, radius: f64, top_radius: Option<f64>, top_center: Vec3, caps: bool) -> Result<MeshBuilder, Err> {
    let top_radius = top_radius.unwrap_or(radius);
    if py_isclose0(top_radius, 0.0) {
        return cone(count, radius, top_center, caps);
    }
    let mut base_profile = circle(count, radius, 0.0, true)?;
    let mut top_profile = translate(&circle(count, top_radius, 0.0, true)?, top_center);
    if top_center.z < 0.0 {
        base_profile.reverse();
        top_profile.reverse();
    }
    from_profiles_linear(&[base_profile, top_profile], false, true, caps)
}

fn heading_ucs(origin: Vec3, heading: Vec3) -> Result<Ucs, Err> {
    let z = v3(0.0, 0.0, 1.0);
    let uy = z.cross(heading);
    if uy.magnitude() == 0.0 {
        return Ucs::new(origin, Some(v3(1.0, 0.0, 0.0)), None, Some(heading)).map_err(geo);
    }
    Ucs::new(origin, None, Some(uy), Some(heading)).map_err(geo)
}

pub fn cylinder_2p(count: i64, radius: f64, base_center: Vec3, top_center: Vec3, caps: bool) -> Result<MeshBuilder, Err> {
    let heading = top_center.sub(base_center);
    if heading.is_null() {
        return Err(VALUE_ERROR);
    }
    let mut mesh = cylinder(count, radius, None, v3(0.0, 0.0, heading.magnitude()), caps)?;
    let ucs = heading_ucs(base_center, heading)?;
    mesh.transform(&ucs.matrix);
    Ok(mesh)
}

pub fn cone_2p(count: i64, radius: f64, base_center: Vec3, apex: Vec3, caps: bool) -> Result<MeshBuilder, Err> {
    let heading = apex.sub(base_center);
    if heading.is_null() {
        return Err(VALUE_ERROR);
    }
    let mut mesh = cone(count, radius, v3(0.0, 0.0, heading.magnitude()), caps)?;
    let ucs = heading_ucs(base_center, heading)?;
    mesh.transform(&ucs.matrix);
    Ok(mesh)
}

pub fn from_profiles_linear(profiles: &[Vec<Vec3>], close: bool, quads: bool, caps: bool) -> Result<MeshBuilder, Err> {
    let mut mesh = merger();
    let profiles: Vec<Vec<Vec3>> = if close {
        profiles.iter().map(|p| close_poly(p)).collect::<Result<_, _>>()?
    } else {
        profiles.to_vec()
    };
    if caps {
        mesh.add_face(&reversed(profiles.first().ok_or(INDEX_ERROR)?));
    }
    for w in profiles.windows(2) {
        for face in face_generator(&w[0], &w[1], quads)? {
            mesh.add_face(&face);
        }
    }
    if caps {
        mesh.add_face(profiles.last().ok_or(INDEX_ERROR)?);
    }
    Ok(mesh.copy_plain())
}

pub fn spline_interpolation(vertices: &[Vec3], degree: i64, method: &str, subdivide: i64) -> Result<Vec<Vec3>, Err> {
    let spline = bspline::global_bspline_interpolation(vertices, degree, None, method).map_err(geo)?;
    spline.approximate((vertices.len() as i64 - 1) * subdivide).map_err(geo)
}

pub fn spline_interpolated_profiles(profiles: &[Vec<Vec3>], subdivide: i64) -> Result<Vec<Vec<Vec3>>, Err> {
    let first_len = profiles.first().map(|p| p.len());
    let uniform = first_len.is_some() && profiles.iter().all(|p| Some(p.len()) == first_len);
    if !uniform {
        return Err(VALUE_ERROR);
    }
    let vertex_count = first_len.unwrap();
    let mut edges = Vec::new();
    for index in 0..vertex_count {
        let ev: Vec<Vec3> = profiles.iter().map(|p| p[index]).collect();
        edges.push(spline_interpolation(&ev, 3, "chord", subdivide)?);
    }
    let profile_count = edges.first().ok_or(INDEX_ERROR)?.len();
    let mut out = Vec::new();
    for pi in 0..profile_count {
        let mut p = Vec::new();
        for e in &edges {
            p.push(*e.get(pi).ok_or(INDEX_ERROR)?);
        }
        out.push(p);
    }
    Ok(out)
}

pub fn from_profiles_spline(profiles: &[Vec<Vec3>], subdivide: i64, close: bool, quads: bool, caps: bool) -> Result<MeshBuilder, Err> {
    if profiles.len() <= 3 {
        return Err(VALUE_ERROR);
    }
    let interpolated = spline_interpolated_profiles(profiles, subdivide)?;
    from_profiles_linear(&interpolated, close, quads, caps)
}

pub fn rotation_form(count: i64, profile: &[Vec3], angle: f64, axis: Vec3, caps: bool) -> Result<MeshBuilder, Err> {
    if count < 3 {
        return Err(VALUE_ERROR);
    }
    let delta = angle / count as f64;
    let m = axis_rotate_cy(axis, delta)?;
    let mut profile = profile.to_vec();
    let mut profiles = vec![profile.clone()];
    for _ in 0..count {
        profile = transform_all(&m, &profile);
        profiles.push(profile.clone());
    }
    from_profiles_linear(&profiles, false, true, caps)
}

pub fn sphere(count: i64, stacks: i64, radius: f64, quads: bool) -> Result<MeshBuilder, Err> {
    let slices = count;
    let stacks_2 = stacks.div_euclid(2);
    if slices == 0 {
        return Err(ZERO_DIVISION);
    }
    let delta_theta = TAU / slices as f64;
    if stacks == 0 {
        return Err(ZERO_DIVISION);
    }
    let delta_phi = PI / stacks as f64;
    let mut mesh = merger();

    let radius_of_stack = |stack: f64| radius * (delta_phi * stack).cos();
    let vertex = |slice: f64, r: f64, z: f64| {
        let theta = delta_theta * slice;
        v3(theta.cos() * r, theta.sin() * r, z)
    };

    let mut cap_triangles = |mesh: &mut MeshBuilder, stack: i64, top: bool| {
        let z = (stack as f64 * delta_phi).sin() * radius;
        let cap_vertex = if top { v3(0.0, 0.0, radius) } else { v3(0.0, 0.0, -radius) };
        let r1 = radius_of_stack(stack as f64);
        for s in 0..slices.max(0) {
            let v1 = vertex(s as f64, r1, z);
            let v2 = vertex((s + 1) as f64, r1, z);
            if top {
                mesh.add_face(&[v1, v2, cap_vertex]);
            } else {
                mesh.add_face(&[cap_vertex, v2, v1]);
            }
        }
    };

    cap_triangles(&mut mesh, -stacks_2 + 1, false);

    for actual in (-stacks_2 + 1)..(stacks_2 - 1) {
        let next = actual + 1;
        let r1 = radius_of_stack(actual as f64);
        let r2 = radius_of_stack(next as f64);
        let z1 = (delta_phi * actual as f64).sin() * radius;
        let z2 = (delta_phi * next as f64).sin() * radius;
        for i in 0..slices.max(0) {
            let fi = i as f64;
            let v1 = vertex(fi, r1, z1);
            let v2 = vertex(fi + 1.0, r1, z1);
            let v3_ = vertex(fi + 1.0, r2, z2);
            let v4 = vertex(fi, r2, z2);
            if quads {
                mesh.add_face(&[v1, v2, v3_, v4]);
            } else {
                let half = actual as f64 + 0.5;
                let center = vertex(fi + 0.5, radius_of_stack(half), (delta_phi * half).sin() * radius);
                mesh.add_face(&[v1, v2, center]);
                mesh.add_face(&[v2, v3_, center]);
                mesh.add_face(&[v3_, v4, center]);
                mesh.add_face(&[v4, v1, center]);
            }
        }
    }

    cap_triangles(&mut mesh, stacks_2 - 1, true);
    Ok(mesh.copy_plain())
}

#[allow(clippy::too_many_arguments)]
pub fn torus(
    major_count: i64,
    minor_count: i64,
    major_radius: f64,
    minor_radius: f64,
    start_angle: f64,
    end_angle: f64,
    caps: bool,
) -> Result<MeshBuilder, Err> {
    if major_count < 1 || minor_count < 3 {
        return Err(VALUE_ERROR);
    }
    let major_radius = major_radius.abs();
    let minor_radius = minor_radius.abs();
    if major_radius < 1e-9 || minor_radius < 1e-9 || minor_radius >= major_radius {
        return Err(VALUE_ERROR);
    }
    let start_angle = py_mod(start_angle, TAU);
    let end_angle = if end_angle != TAU { py_mod(end_angle, TAU) } else { end_angle };
    let angle_span = arc_angle_span_rad(start_angle, end_angle);
    let closed_torus = py_isclose0(angle_span, TAU);
    let step_angle = angle_span / major_count as f64;
    let mut circle_profile: Vec<Vec3> = translate(&circle(minor_count, minor_radius, 0.0, true)?, v3(major_radius, 0.0, 0.0))
        .iter()
        .map(|v| v3(v.x, 0.0, v.y))
        .collect();
    circle_profile.reverse();
    if start_angle > 1e-9 {
        circle_profile = circle_profile.iter().map(|v| vec_rotate(*v, start_angle)).collect();
    }
    let mut mesh = merger();
    let mut start_profile = circle_profile.clone();
    let mut end_profile: Vec<Vec3> = circle_profile.iter().map(|v| vec_rotate(*v, step_angle)).collect();

    if !closed_torus && caps {
        mesh.add_face(&reversed(&start_profile));
    }
    for _ in 0..major_count {
        for face in quad_connection_faces(&start_profile, &end_profile)? {
            mesh.add_face(&face);
        }
        start_profile = end_profile.clone();
        end_profile = end_profile.iter().map(|v| vec_rotate(*v, step_angle)).collect();
    }
    if !closed_torus && caps {
        mesh.add_face(&start_profile);
    }
    Ok(mesh.copy_plain())
}

fn as_non_null_vec3(v: Vec3, _name: &str) -> Result<Vec3, GeoError> {
    if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
        return Err(GeoError::Value);
    }
    if v.magnitude() == 0.0 {
        return Err(GeoError::Value);
    }
    Ok(v)
}

fn as_vec3(v: Vec3, _name: &str) -> Result<Vec3, GeoError> {
    if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
        return Err(GeoError::Value);
    }
    Ok(v)
}

fn reference_frame_z_inner(heading_vec: Vec3, origin_vec: Vec3, uy: Vec3) -> Result<Ucs, GeoError> {
    Ucs::new(origin_vec, None, Some(uy), Some(heading_vec))
}

pub fn reference_frame_z(heading: Vec3, origin: Vec3) -> Result<Ucs, GeoError> {
    let heading_vec = as_non_null_vec3(heading, "heading")?;
    let origin_vec = as_vec3(origin, "origin")?;
    let uy = v3(0.0, 0.0, 1.0).cross(heading_vec);
    if uy.magnitude() == 0.0 {
        return Err(GeoError::Value);
    }
    reference_frame_z_inner(heading_vec, origin_vec, uy)
}

pub fn reference_frame_ext(frame: &Ucs, origin: Vec3) -> Result<Ucs, GeoError> {
    let z = v3(0.0, 0.0, 1.0);
    let uy = z.cross(frame.ux());
    if uy.magnitude() != 0.0 {
        return Ucs::new(origin, None, Some(uy), Some(z));
    }
    Ucs::new(origin, Some(frame.uy().cross(z)), None, Some(z))
}

pub fn make_next_reference_frame(frame: &Ucs, heading: Vec3, origin: Vec3) -> Result<Ucs, GeoError> {
    let heading_vec = as_non_null_vec3(heading, "heading")?.normalize(1.0);
    let origin_vec = as_vec3(origin, "origin")?;
    let mut expected_uy = frame.uy();
    let cos_bend = frame.uz().dot(heading_vec);
    if !py_isclose0(cos_bend, -1.0) {
        let factor = expected_uy.dot(heading_vec) / (1.0 + cos_bend);
        let adj = frame.uz().add(heading_vec).mul(factor);
        expected_uy = expected_uy.sub(adj);
    }
    let uy = v3(0.0, 0.0, 1.0).cross(heading_vec);
    if uy.magnitude() == 0.0 {
        return Ucs::new(origin_vec, None, Some(expected_uy), Some(heading_vec));
    }
    let mut next_frame = reference_frame_z_inner(heading_vec, origin_vec, uy)?;
    if next_frame.uy().dot(expected_uy) < 0.0 {
        next_frame = Ucs::new(origin_vec, None, Some(next_frame.uy().neg()), Some(next_frame.uz()))?;
    }
    Ok(next_frame)
}

fn sweep_start_end(profile: &[Vec3], path: &[Vec3]) -> Result<(Vec<Vec<Vec3>>, Vec<Vec<Vec3>>), Err> {
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    let mut frame = Ucs::new(v3(0.0, 0.0, 0.0), None, None, None).map_err(geo)?;
    for w in path.windows(2) {
        let (origin, target) = (w[0], w[1]);
        let heading = target.sub(origin);
        frame = make_next_reference_frame(&frame, heading, origin).map_err(geo)?;
        let sp: Vec<Vec3> = profile.iter().map(|v| frame.to_wcs(*v)).collect::<Result<_, _>>().map_err(geo)?;
        ends.push(sp.iter().map(|v| v.add(heading)).collect());
        starts.push(sp);
    }
    Ok((starts, ends))
}

fn intersect_rays(prev: &[(Vec3, Vec3)], next: &[(Vec3, Vec3)]) -> Result<Vec<Vec3>, Err> {
    let mut out = Vec::new();
    for (r1, r2) in prev.iter().zip(next.iter()) {
        let ip = dxf_math::construct::intersection_ray_ray_3d([r1.0, r1.1], [r2.0, r2.1], 1e-10).map_err(crate::mesh::me)?;
        match ip.len() {
            1 => out.push(ip[0]),
            2 => out.push(ip[0].lerp(ip[1], 0.5)),
            _ => out.push(r1.1.lerp(r2.0, 0.5)),
        }
    }
    Ok(out)
}

pub fn sweep_profile(profile: &[Vec3], path: &[Vec3]) -> Result<Vec<Vec<Vec3>>, Err> {
    let (starts, ends) = sweep_start_end(profile, path)?;
    intersection_profiles(&starts, &ends)
}

/// `forms._intersection_profiles`.
pub fn intersection_profiles(starts: &[Vec<Vec3>], ends: &[Vec<Vec3>]) -> Result<Vec<Vec<Vec3>>, Err> {
    let mut profiles = vec![starts.first().ok_or(INDEX_ERROR)?.clone()];
    let rays: Vec<Vec<(Vec3, Vec3)>> = starts
        .iter()
        .zip(ends.iter())
        .map(|(p0, p1)| p0.iter().copied().zip(p1.iter().copied()).collect())
        .collect();
    for w in rays.windows(2) {
        profiles.push(intersect_rays(&w[0], &w[1])?);
    }
    profiles.push(ends.last().ok_or(INDEX_ERROR)?.clone());
    Ok(profiles)
}

pub fn debug_sweep_profiles(profile: &[Vec3], path: &[Vec3], close: bool) -> Result<Vec<Vec<Vec3>>, Err> {
    let profile = if close { close_poly(profile)? } else { profile.to_vec() };
    let (starts, ends) = sweep_start_end(&profile, path)?;
    let mut out = Vec::new();
    for (s, e) in starts.into_iter().zip(ends) {
        out.push(s);
        out.push(e);
    }
    Ok(out)
}

pub fn sweep(profile: &[Vec3], path: &[Vec3], close: bool, quads: bool, caps: bool) -> Result<MeshBuilder, Err> {
    let profiles = sweep_profile(profile, path)?;
    from_profiles_linear(&profiles, close, quads, caps)
}

