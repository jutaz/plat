//! Remaining `ezdxf.math.curvetools` functions.

use crate::bbox::BBox;
use crate::linalg::cubic_equation;
use crate::Vec3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CurveError {
    ZeroDivision,
    Value,
    Type(&'static str),
    Overflow,
}

impl CurveError {
    pub fn name(&self) -> &'static str {
        match self {
            CurveError::ZeroDivision => "ZeroDivisionError",
            CurveError::Value => "ValueError",
            CurveError::Type(_) => "TypeError",
            CurveError::Overflow => "OverflowError",
        }
    }
}

fn err_value() -> CurveError { CurveError::Value }
fn err_type(msg: &'static str) -> CurveError { CurveError::Type(msg) }

fn as_float(v: f64, _name: &str) -> Result<f64, CurveError> {
    // NaN/inf are f64 values here; Python as_float rejects bool but accepts float nan/inf.
    // Caller passes f64 already.
    if !v.is_finite() { return Err(err_value()); }
    Ok(v)
}

fn as_tolerance(v: f64, _name: &str) -> Result<f64, CurveError> {
    if !v.is_finite() || v < 0.0 { return Err(err_value()); }
    Ok(v)
}

fn check_finite_vec(v: Vec3, _name: &str) -> Result<Vec3, CurveError> {
    if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() { return Err(err_value()); }
    Ok(v)
}

fn validate_points(points: &[Vec3], _name: &str) -> Result<Vec<Vec3>, CurveError> {
    let mut out = Vec::with_capacity(points.len());
    for &p in points {
        out.push(check_finite_vec(p, _name)?);
    }
    Ok(out)
}

fn validate_control_point_count(points: &[Vec3], expected: &[usize], name: &str) -> Result<(), CurveError> {
    if expected.is_empty() { return Ok(()); }
    if expected.contains(&points.len()) { return Ok(()); }
    let _ = name;
    Err(err_value())
}

fn validate_curve(points: &[Vec3], expected: &[usize], name: &str) -> Result<Vec<Vec3>, CurveError> {
    let pts = validate_points(points, name)?;
    validate_control_point_count(&pts, expected, name)?;
    Ok(pts)
}

fn lerp_point(p: Vec3, q: Vec3, t: f64) -> Vec3 {
    if t == 0.0 { return p; }
    if t == 1.0 { return q; }
    p + (q - p) * t
}

fn evaluate_bezier(control_points: &[Vec3], t: f64) -> Vec3 {
    if t == 0.0 { return control_points[0]; }
    if t == 1.0 { return *control_points.last().unwrap(); }
    let origin = control_points[0];
    let mut work: Vec<Vec3> = control_points.iter().map(|p| *p - origin).collect();
    let degree = work.len() - 1;
    for level in 0..degree {
        for index in 0..(degree - level) {
            let start = work[index];
            let end = work[index + 1];
            work[index] = start + (end - start) * t;
        }
    }
    origin + work[0]
}

fn interpolate_control_point(start: Vec3, control: Vec3, fraction: f64) -> Vec3 {
    start + (control - start) * fraction
}

fn quadratic_to_cubic_points(points: &[Vec3]) -> [Vec3; 4] {
    let (start, control, end) = (points[0], points[1], points[2]);
    let fraction = 2.0 / 3.0;
    let control_1 = interpolate_control_point(start, control, fraction);
    let control_2 = interpolate_control_point(end, control, fraction);
    [start, control_1, control_2, end]
}

pub fn quadratic_to_cubic_bezier(curve: &[Vec3]) -> Result<[Vec3; 4], CurveError> {
    let points = validate_curve(curve, &[3], "curve")?;
    let result = quadratic_to_cubic_points(&points);
    // validate result
    validate_curve(&result, &[4], "result")?;
    Ok(result)
}

fn points_close_in_absolute_difference(a: Vec3, b: Vec3, tolerance: f64) -> bool {
    (a.x - b.x).abs() <= tolerance
        && (a.y - b.y).abs() <= tolerance
        && (a.z - b.z).abs() <= tolerance
}

fn unit_tangent(start: Vec3, end: Vec3) -> Option<Vec3> {
    let delta = end - start;
    if delta == Vec3::new() { return None; }
    let m = delta.magnitude();
    if m == 0.0 { return None; }
    Some(delta * (1.0 / m))
}

pub fn have_bezier_curves_g1_continuity(b1: &[Vec3], b2: &[Vec3], g1_tol: f64) -> Result<bool, CurveError> {
    let tolerance = as_tolerance(g1_tol, "g1_tol")?;
    let b1_points = validate_curve(b1, &[3, 4], "b1")?;
    let b2_points = validate_curve(b2, &[3, 4], "b2")?;
    if !points_close_in_absolute_difference(*b1_points.last().unwrap(), b2_points[0], 1e-12_f64) {
        return Ok(false);
    }
    let te = match unit_tangent(b1_points[b1_points.len() - 2], *b1_points.last().unwrap()) {
        Some(v) => v,
        None => return Ok(false),
    };
    let ts = match unit_tangent(b2_points[0], b2_points[1]) {
        Some(v) => v,
        None => return Ok(false),
    };
    let dot = te.dot(ts);
    Ok(py_isclose(dot, 1.0, 0.0, tolerance))
}

fn py_isclose(a: f64, b: f64, rel_tol: f64, abs_tol: f64) -> bool {
    if a == b { return true; }
    if !a.is_finite() || !b.is_finite() { return false; }
    let diff = (a - b).abs();
    diff <= abs_tol || diff <= rel_tol * a.abs().max(b.abs())
}

pub fn reverse_bezier_curves(curves: &[Vec<Vec3>]) -> Result<Vec<Vec<Vec3>>, CurveError> {
    let mut validated: Vec<Vec<Vec3>> = Vec::with_capacity(curves.len());
    for (index, curve) in curves.iter().enumerate() {
        let points = validate_curve(curve, &[3, 4], "curves")?;
        let _ = index;
        let mut rev = points.clone();
        rev.reverse();
        // validate reversed
        validate_curve(&rev, &[points.len()], "curves.reverse()")?;
        validated.push(rev);
    }
    validated.reverse();
    Ok(validated)
}

pub fn split_bezier(points: &[Vec3], t: f64) -> Result<(Vec<Vec3>, Vec<Vec3>), CurveError> {
    let t_value = if !t.is_finite() { return Err(err_value()); } else { t };
    if t_value < 0.0 || t_value > 1.0 { return Err(err_value()); }
    if points.len() < 2 { return Err(err_value()); }
    let pts = validate_points(points, "control_points")?;
    let degree = pts.len() - 1;
    let mut work = pts.clone();
    let mut left = vec![work[0]];
    let mut right = vec![work[degree]];
    for level in 1..=degree {
        let last = degree - level;
        for index in 0..=last {
            work[index] = lerp_point(work[index], work[index + 1], t_value);
        }
        left.push(work[0]);
        right.push(work[last]);
    }
    // right was collected in reverse order in our loop? Python: right = [work[degree]]; then append work[last] each level => gives [end, ..., mid] - wait
    // Python:
    // right = [work[degree]]
    // for level in range(1, degree+1): ... right.append(work[last])
    // so right is [P3, Q2, R1, S] for cubic - that's reversed order of right curve. Yes.
    Ok((left, right))
}

pub fn quadratic_bezier_from_3p(p1: Vec3, p2: Vec3, p3: Vec3) -> Result<[Vec3; 3], CurveError> {
    let s = check_finite_vec(p1, "p1")?;
    let b = check_finite_vec(p2, "p2")?;
    let e = check_finite_vec(p3, "p3")?;
    let vector_s = s - b;
    let vector_e = e - b;
    let distance_s = vector_s.magnitude();
    let distance_e = vector_e.magnitude();
    let control = if distance_s == 0.0 || distance_e == 0.0 {
        b
    } else {
        let unit_s = vector_s * (1.0 / distance_s);
        let unit_e = vector_e * (1.0 / distance_e);
        // Python: control = b - (unit_s * distance_e + unit_e * distance_s) * 0.5
        b - (unit_s * distance_e + unit_e * distance_s) * 0.5
    };
    let result = [s, control, e];
    validate_curve(&result, &[3], "result")?;
    Ok(result)
}

pub fn cubic_bezier_from_3p(p1: Vec3, p2: Vec3, p3: Vec3) -> Result<[Vec3; 4], CurveError> {
    let quadratic = quadratic_bezier_from_3p(p1, p2, p3)?;
    quadratic_to_cubic_bezier(&quadratic)
}

fn adjacent_differences(values: &[f64]) -> Vec<f64> {
    (0..values.len()-1).map(|i| values[i+1] - values[i]).collect()
}

fn cubic_derivative_coefficients(values: &[f64]) -> (f64,f64,f64) {
    let d = adjacent_differences(values);
    (d[0] - 2.0*d[1] + d[2], 2.0*(d[1]-d[0]), d[0])
}

fn quadratic_derivative_coefficients(values: &[f64]) -> (f64,f64) {
    let d = adjacent_differences(values);
    (d[1]-d[0], d[0])
}

fn valid_unit_interval_roots(roots: impl IntoIterator<Item=f64>) -> Vec<f64> {
    roots.into_iter().filter(|r| *r > 0.0 && *r < 1.0).collect()
}

fn linear_roots(a: f64, b: f64, abs_tol: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs());
    if scale == 0.0 { return vec![]; }
    let (a, b) = (a/scale, b/scale);
    if a.abs() < abs_tol || a == 0.0 { return vec![]; }
    valid_unit_interval_roots([-b/a])
}

fn quadratic_roots(a: f64, b: f64, c: f64, abs_tol: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs()).max(c.abs());
    if scale == 0.0 { return vec![]; }
    let (a,b,c) = (a/scale,b/scale,c/scale);
    if a.abs() < abs_tol || a == 0.0 {
        if b.abs() < abs_tol || b == 0.0 { return vec![]; }
        return valid_unit_interval_roots([-c/b]);
    }
    let mut discriminant = b*b - 4.0*a*c;
    if discriminant < 0.0 {
        let roundoff = 8.0 * 2.220446049250313e-16 * (b*b).abs().max((4.0*a*c).abs());
        if discriminant >= -roundoff { discriminant = 0.0; } else { return vec![]; }
    }
    let sqrt_discriminant = discriminant.sqrt();
    if sqrt_discriminant == 0.0 {
        return valid_unit_interval_roots([-b/(2.0*a)]);
    }
    let q = -0.5 * (b + sqrt_discriminant.copysign(b));
    valid_unit_interval_roots([q/a, c/q])
}

fn bbox_from_roots(control_points: &[Vec3], roots: impl IntoIterator<Item=f64>) -> BBox {
    let mut pts: Vec<[f64;3]> = vec![[control_points[0].x,control_points[0].y,control_points[0].z], [control_points.last().unwrap().x, control_points.last().unwrap().y, control_points.last().unwrap().z]];
    for t in roots {
        let p = evaluate_bezier(control_points, t);
        pts.push([p.x,p.y,p.z]);
    }
    BBox::new(3, &pts)
}

pub fn cubic_bezier_bbox_points(control_points: &[Vec3], abs_tol: f64) -> Result<BBox, CurveError> {
    let tol = as_tolerance(abs_tol, "abs_tol")?;
    let cp = validate_curve(control_points, &[4], "curve")?;
    let mut roots: Vec<f64> = vec![];
    for axis in 0..3 {
        let values: Vec<f64> = cp.iter().map(|p| match axis { 0=>p.x, 1=>p.y, _=>p.z }).collect();
        let (a,b,c) = cubic_derivative_coefficients(&values);
        roots.extend(quadratic_roots(a,b,c,tol));
    }
    Ok(bbox_from_roots(&cp, roots))
}

pub fn quadratic_bezier_bbox_points(control_points: &[Vec3], abs_tol: f64) -> Result<BBox, CurveError> {
    let tol = as_tolerance(abs_tol, "abs_tol")?;
    let cp = validate_curve(control_points, &[3], "curve")?;
    let mut roots: Vec<f64> = vec![];
    for axis in 0..3 {
        let values: Vec<f64> = cp.iter().map(|p| match axis { 0=>p.x, 1=>p.y, _=>p.z }).collect();
        let (a,b) = quadratic_derivative_coefficients(&values);
        roots.extend(linear_roots(a,b,tol));
    }
    Ok(bbox_from_roots(&cp, roots))
}

fn bezier4poly(a: f64, b: f64, c: f64, d: f64) -> [f64; 4] {
    let a3 = a * 3.0;
    let b3 = b * 3.0;
    let c3 = c * 3.0;
    [-a + b3 - c3 + d, a3 - b * 6.0 + c3, -a3 + b3, a]
}

fn intersection_roots(coefficients: &[f64; 4]) -> Result<Vec<f64>, CurveError> {
    let roots = cubic_equation(coefficients[0], coefficients[1], coefficients[2], coefficients[3]).map_err(
        |e| match e {
            crate::constructions::GeoError::ZeroDivision => CurveError::ZeroDivision,
            crate::constructions::GeoError::Overflow => CurveError::Overflow,
            _ => CurveError::Value,
        },
    )?;
    let coefficient_scale = crate::constructions::fsum(&[
        coefficients[0].abs(),
        coefficients[1].abs(),
        coefficients[2].abs(),
        coefficients[3].abs(),
    ])
    .map_err(|e| match e {
        crate::constructions::GeoError::Overflow => CurveError::Overflow,
        _ => CurveError::Value,
    })?;
    let residual_tol = 64.0 * 2.220446049250313e-16 * coefficient_scale;
    let has_start = coefficients[3].abs() <= residual_tol;
    let has_end = crate::constructions::fsum(coefficients)
        .map_err(|e| match e {
            crate::constructions::GeoError::Overflow => CurveError::Overflow,
            _ => CurveError::Value,
        })?
        .abs()
        <= residual_tol;
    let snap_tol = 64.0 * 2.220446049250313e-16;
    let mut result: Vec<f64> = vec![];
    let mut has_start_root = false;
    let mut has_end_root = false;
    for root in roots {
        let mut r = root;
        if r < 0.0 {
            if has_start && r >= -snap_tol { r = 0.0; } else { continue; }
        } else if r > 1.0 {
            if has_end && r <= 1.0 + snap_tol { r = 1.0; } else { continue; }
        } else if has_start && r <= snap_tol {
            r = 0.0;
        } else if has_end && r >= 1.0 - snap_tol {
            r = 1.0;
        }
        result.push(r);
        if r == 0.0 { has_start_root = true; }
        if r == 1.0 { has_end_root = true; }
    }
    if has_start && !has_start_root { result.push(0.0); }
    if has_end && !has_end_root { result.push(1.0); }
    result.sort_by(|a,b| a.partial_cmp(b).unwrap());
    Ok(result)
}

fn intersection_params_2d(p0x: f64, p0y: f64, p1x: f64, p1y: f64, cp: &[[f64;2]]) -> Result<Vec<f64>, CurveError> {
    if p0x == p1x && p0y == p1y { return Err(err_value()); }
    let rayx = p1x - p0x;
    let rayy = p1y - p0y;
    let c: [[f64;2];4] = [
        [cp[0][0]-p0x, cp[0][1]-p0y],
        [cp[1][0]-p0x, cp[1][1]-p0y],
        [cp[2][0]-p0x, cp[2][1]-p0y],
        [cp[3][0]-p0x, cp[3][1]-p0y],
    ];
    let bx = bezier4poly(c[0][0], c[1][0], c[2][0], c[3][0]);
    let by = bezier4poly(c[0][1], c[1][1], c[2][1], c[3][1]);
    let coefficients = [rayy*bx[0]-rayx*by[0], rayy*bx[1]-rayx*by[1], rayy*bx[2]-rayx*by[2], rayy*bx[3]-rayx*by[3]];
    if coefficients.iter().all(|v| *v == 0.0) { return Ok(vec![0.0]); }
    intersection_roots(&coefficients)
}

pub fn intersection_params_ray_cubic_bezier(p0: (f64,f64), p1: (f64,f64), cp: &[[f64;2]]) -> Result<Vec<f64>, CurveError> {
    if !p0.0.is_finite() || !p0.1.is_finite() || !p1.0.is_finite() || !p1.1.is_finite() { return Err(err_value()); }
    for p in cp { if !p[0].is_finite() || !p[1].is_finite() { return Err(err_value()); } }
    if cp.len() != 4 { return Err(err_value()); }
    intersection_params_2d(p0.0,p0.1,p1.0,p1.1,cp)
}

pub fn intersection_ray_cubic_bezier_2d(p0: (f64,f64), p1: (f64,f64), cp: &[[f64;2]]) -> Result<Vec<[f64;2]>, CurveError> {
    let params = intersection_params_ray_cubic_bezier(p0,p1,cp)?;
    // evaluate in 2D
    let eval = |t: f64| -> [f64;2] {
        if t == 0.0 { return cp[0]; }
        if t == 1.0 { return cp[3]; }
        let mut work = [cp[0], cp[1], cp[2], cp[3]];
        let origin = work[0];
        for i in 0..4 { work[i] = [work[i][0]-origin[0], work[i][1]-origin[1]]; }
        for level in 0..3 {
            for index in 0..(3-level) {
                let s = work[index]; let e = work[index+1];
                work[index] = [s[0] + (e[0]-s[0])*t, s[1] + (e[1]-s[1])*t];
            }
        }
        [origin[0]+work[0][0], origin[1]+work[0][1]]
    };
    Ok(params.into_iter().map(|t| eval(t)).collect())
}
