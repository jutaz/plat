//! `construct3d` leftovers: `is_vertex_order_ccw_3d` and `subdivide_face`.

use crate::construct2d::MathError;
use crate::Vec3;

pub fn is_vertex_order_ccw_3d(vertices: &[Vec3], normal: Vec3) -> Result<bool, MathError> {
    if vertices.len() < 3 {
        return Err(MathError::Value);
    }
    if normal.magnitude() == 0.0 {
        return Err(MathError::Value);
    }
    let abs_axis = [normal.x.abs(), normal.y.abs(), normal.z.abs()];
    let mut dom = 0;
    for i in 1..3 {
        if abs_axis[i] > abs_axis[dom] {
            dom = i;
        }
    }
    // project
    let i0 = match dom { 0 => 1, 1 => 2, _ => 0 };
    let i1 = match dom { 0 => 2, 1 => 0, _ => 1 };
    let get = |v: &Vec3, idx: usize| match idx { 0 => v.x, 1 => v.y, _ => v.z };
    let origin0 = get(&vertices[0], i0);
    let origin1 = get(&vertices[0], i1);
    let mut x1 = 0.0;
    let mut y1 = 0.0;
    let mut area2 = 0.0;
    for v in &vertices[1..] {
        let x2 = get(v, i0) - origin0;
        let y2 = get(v, i1) - origin1;
        area2 += x1 * y2 - y1 * x2;
        x1 = x2;
        y1 = y2;
    }
    let ccw = area2 > 0.0;
    let dom_axis = get(&normal, dom);
    Ok(if ccw { dom_axis > 0.0 } else { dom_axis < 0.0 })
}

pub fn subdivide_face(face: &[Vec3], quads: bool) -> Result<Vec<Vec<Vec3>>, MathError> {
    if face.len() < 3 {
        return Err(MathError::Value);
    }
    let n = face.len();
    let mut sum = Vec3::from_xyz(0.0, 0.0, 0.0);
    for v in face {
        sum = sum.add(*v);
    }
    let mid = sum.div(n as f64);
    let sub: Vec<Vec3> = (0..n).map(|i| face[i].lerp(face[(i + 1) % n], 0.5)).collect();
    let mut out = Vec::new();
    for (i, v) in face.iter().enumerate() {
        let prev = sub[(i + n - 1) % n];
        if quads {
            out.push(vec![*v, sub[i], mid, prev]);
        } else {
            out.push(vec![prev, *v, mid]);
            out.push(vec![*v, sub[i], mid]);
        }
    }
    Ok(out)
}

// --- Matrix44 leftovers (Cython `ezdxf.acc.matrix44` semantics) -------------

use crate::Matrix44;

fn mat(m: [f64; 16]) -> Matrix44 {
    Matrix44::from_slice(&m).expect("16 values")
}

pub fn x_rotate(angle: f64) -> Matrix44 {
    let mut m = Matrix44::identity().as_array();
    let (s, c) = (angle.sin(), angle.cos());
    m[5] = c;
    m[6] = s;
    m[9] = -s;
    m[10] = c;
    mat(m)
}

pub fn y_rotate(angle: f64) -> Matrix44 {
    let mut m = Matrix44::identity().as_array();
    let (s, c) = (angle.sin(), angle.cos());
    m[0] = c;
    m[2] = -s;
    m[8] = s;
    m[10] = c;
    mat(m)
}

pub fn shear_xy(angle_x: f64, angle_y: f64) -> Matrix44 {
    let mut m = Matrix44::identity().as_array();
    m[1] = angle_y.tan();
    m[4] = angle_x.tan();
    mat(m)
}

pub fn from_2d_transformation(c: &[f64]) -> Result<Matrix44, MathError> {
    if c.len() != 6 {
        return Err(MathError::Value);
    }
    let mut m = Matrix44::identity().as_array();
    m[0] = c[0];
    m[1] = c[1];
    m[4] = c[2];
    m[5] = c[3];
    m[12] = c[4];
    m[13] = c[5];
    Ok(mat(m))
}

pub fn transpose(m: &Matrix44) -> Matrix44 {
    let mut a = m.as_array();
    for (i, j) in [(1, 4), (2, 8), (3, 12), (6, 9), (7, 13), (11, 14)] {
        a.swap(i, j);
    }
    mat(a)
}

pub fn determinant(m: &Matrix44) -> f64 {
    let m = m.as_array();
    m[0] * m[5] * m[10] * m[15] - m[0] * m[5] * m[11] * m[14] + m[0] * m[6] * m[11] * m[13]
        - m[0] * m[6] * m[9] * m[15] + m[0] * m[7] * m[9] * m[14] - m[0] * m[7] * m[10] * m[13]
        - m[1] * m[6] * m[11] * m[12] + m[1] * m[6] * m[8] * m[15] - m[1] * m[7] * m[8] * m[14]
        + m[1] * m[7] * m[10] * m[12] - m[1] * m[4] * m[10] * m[15] + m[1] * m[4] * m[11] * m[14]
        + m[2] * m[7] * m[8] * m[13] - m[2] * m[7] * m[9] * m[12] + m[2] * m[4] * m[9] * m[15]
        - m[2] * m[4] * m[11] * m[13] + m[2] * m[5] * m[11] * m[12] - m[2] * m[5] * m[8] * m[15]
        - m[3] * m[4] * m[9] * m[14] + m[3] * m[4] * m[10] * m[13] - m[3] * m[5] * m[10] * m[12]
        + m[3] * m[5] * m[8] * m[14] - m[3] * m[6] * m[8] * m[13] + m[3] * m[6] * m[9] * m[12]
}

pub fn inverse(src: &Matrix44) -> Result<Matrix44, MathError> {
    let det = determinant(src);
    if det == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    let f = 1.0 / det;
    let m = src.as_array();
    let mut r = [0.0; 16];
    r[0] = (m[6] * m[11] * m[13] - m[7] * m[10] * m[13] + m[7] * m[9] * m[14] - m[5] * m[11] * m[14] - m[6] * m[9] * m[15] + m[5] * m[10] * m[15]) * f;
    r[1] = (m[3] * m[10] * m[13] - m[2] * m[11] * m[13] - m[3] * m[9] * m[14] + m[1] * m[11] * m[14] + m[2] * m[9] * m[15] - m[1] * m[10] * m[15]) * f;
    r[2] = (m[2] * m[7] * m[13] - m[3] * m[6] * m[13] + m[3] * m[5] * m[14] - m[1] * m[7] * m[14] - m[2] * m[5] * m[15] + m[1] * m[6] * m[15]) * f;
    r[3] = (m[3] * m[6] * m[9] - m[2] * m[7] * m[9] - m[3] * m[5] * m[10] + m[1] * m[7] * m[10] + m[2] * m[5] * m[11] - m[1] * m[6] * m[11]) * f;
    r[4] = (m[7] * m[10] * m[12] - m[6] * m[11] * m[12] - m[7] * m[8] * m[14] + m[4] * m[11] * m[14] + m[6] * m[8] * m[15] - m[4] * m[10] * m[15]) * f;
    r[5] = (m[2] * m[11] * m[12] - m[3] * m[10] * m[12] + m[3] * m[8] * m[14] - m[0] * m[11] * m[14] - m[2] * m[8] * m[15] + m[0] * m[10] * m[15]) * f;
    r[6] = (m[3] * m[6] * m[12] - m[2] * m[7] * m[12] - m[3] * m[4] * m[14] + m[0] * m[7] * m[14] + m[2] * m[4] * m[15] - m[0] * m[6] * m[15]) * f;
    r[7] = (m[2] * m[7] * m[8] - m[3] * m[6] * m[8] + m[3] * m[4] * m[10] - m[0] * m[7] * m[10] - m[2] * m[4] * m[11] + m[0] * m[6] * m[11]) * f;
    r[8] = (m[5] * m[11] * m[12] - m[7] * m[9] * m[12] + m[7] * m[8] * m[13] - m[4] * m[11] * m[13] - m[5] * m[8] * m[15] + m[4] * m[9] * m[15]) * f;
    r[9] = (m[3] * m[9] * m[12] - m[1] * m[11] * m[12] - m[3] * m[8] * m[13] + m[0] * m[11] * m[13] + m[1] * m[8] * m[15] - m[0] * m[9] * m[15]) * f;
    r[10] = (m[1] * m[7] * m[12] - m[3] * m[5] * m[12] + m[3] * m[4] * m[13] - m[0] * m[7] * m[13] - m[1] * m[4] * m[15] + m[0] * m[5] * m[15]) * f;
    r[11] = (m[3] * m[5] * m[8] - m[1] * m[7] * m[8] - m[3] * m[4] * m[9] + m[0] * m[7] * m[9] + m[1] * m[4] * m[11] - m[0] * m[5] * m[11]) * f;
    r[12] = (m[6] * m[9] * m[12] - m[5] * m[10] * m[12] - m[6] * m[8] * m[13] + m[4] * m[10] * m[13] + m[5] * m[8] * m[14] - m[4] * m[9] * m[14]) * f;
    r[13] = (m[1] * m[10] * m[12] - m[2] * m[9] * m[12] + m[2] * m[8] * m[13] - m[0] * m[10] * m[13] - m[1] * m[8] * m[14] + m[0] * m[9] * m[14]) * f;
    r[14] = (m[2] * m[5] * m[12] - m[1] * m[6] * m[12] - m[2] * m[4] * m[13] + m[0] * m[6] * m[13] + m[1] * m[4] * m[14] - m[0] * m[5] * m[14]) * f;
    r[15] = (m[1] * m[6] * m[8] - m[2] * m[5] * m[8] + m[2] * m[4] * m[9] - m[0] * m[6] * m[9] - m[1] * m[4] * m[10] + m[0] * m[5] * m[10]) * f;
    Ok(mat(r))
}

/// Cython `is_cartesian`: normalized axes, ux perpendicular to uy/uz.
pub fn is_cartesian(m: &Matrix44) -> Result<bool, MathError> {
    if v3(m.ux()).magnitude() == 0.0 || v3(m.uy()).magnitude() == 0.0 || v3(m.uz()).magnitude() == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    let ux = v3(m.ux()).normalize(1.0);
    let uy = v3(m.uy()).normalize(1.0);
    let uz = v3(m.uz()).normalize(1.0);
    if (ux.dot(uy)).abs() >= 1e-9
        || (ux.dot(uz)).abs() >= 1e-9
        || (uy.dot(uz)).abs() >= 1e-9
    {
        return Ok(false);
    }
    let x_axis = uy.cross(uz).normalize(1.0);
    Ok(x_axis.isclose(ux, 1e-9, 1e-12))
}

/// Cython `is_orthogonal`: strict `< 1e-9`, zero rows raise ZeroDivisionError.
pub fn is_orthogonal(m: &Matrix44) -> Result<bool, MathError> {
    let unit = |a: [f64; 3]| {
        let v = v3(a);
        if v.magnitude() == 0.0 {
            Err(MathError::ZeroDivision)
        } else {
            Ok(v.normalize(1.0))
        }
    };
    let (ux, uy, uz) = (unit(m.ux())?, unit(m.uy())?, unit(m.uz())?);
    Ok(ux.dot(uy).abs() < 1e-9 && ux.dot(uz).abs() < 1e-9 && uy.dot(uz).abs() < 1e-9)
}

fn v3(a: [f64; 3]) -> Vec3 {
    Vec3::from_xyz(a[0], a[1], a[2])
}

/// `math.isclose(a, b)` with Python defaults (rel 1e-9, abs 0).
fn isclose_default(a: f64, b: f64) -> bool {
    crate::ocs::py_isclose(a, b, 0.0)
}

pub fn has_matrix_2d_stretching(m: &Matrix44) -> bool {
    let ux = v3(m.transform_direction(1.0, 0.0, 0.0)).magnitude_square();
    let uy = v3(m.transform_direction(0.0, 1.0, 0.0)).magnitude_square();
    !isclose_default(ux, uy)
}

pub fn has_matrix_3d_stretching(m: &Matrix44) -> bool {
    let ux = v3(m.transform_direction(1.0, 0.0, 0.0)).magnitude_square();
    let uy = v3(m.transform_direction(0.0, 1.0, 0.0)).magnitude_square();
    let uz = v3(m.transform_direction(0.0, 0.0, 1.0)).magnitude_square();
    !isclose_default(ux, uy) || !isclose_default(ux, uz)
}

pub fn fast_2d_transform(m: &Matrix44, pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let a = m.as_array();
    pts.iter()
        .map(|&(x, y)| (x * a[0] + y * a[4] + a[12], x * a[1] + y * a[5] + a[13]))
        .collect()
}

// --- Vec2 / Vec3 leftovers (Cython `ezdxf.acc.vector` semantics) ------------

pub type P2 = (f64, f64);

const RAD2DEG: f64 = 180.0 / std::f64::consts::PI;
const DEG2RAD: f64 = std::f64::consts::PI / 180.0;

pub fn normalize_rad_angle(a: f64) -> f64 {
    let r = a % std::f64::consts::TAU;
    if r < 0.0 { r + std::f64::consts::TAU } else { r }
}

pub fn normalize_deg_angle(a: f64) -> f64 {
    let r = a % 360.0;
    if r < 0.0 { r + 360.0 } else { r }
}

fn v2_hypot(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() { return x + y; }
    let ax = x.abs();
    let ay = y.abs();
    let mut m = if ax > ay { ax } else { ay };
    if m == 0.0 { return 0.0; }
    if m.is_infinite() { return m; }
    let x = x / m;
    let y = y / m;
    m * (x * x + y * y).sqrt()
}

fn v3_hypot(x: f64, y: f64, z: f64) -> f64 {
    if x.is_nan() || y.is_nan() || z.is_nan() { return x + y + z; }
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

pub fn v2_angle(a: P2) -> f64 {
    a.1.atan2(a.0)
}

pub fn v2_angle_deg(a: P2) -> f64 {
    a.1.atan2(a.0) * RAD2DEG
}

pub fn v2_from_angle(angle: f64, length: f64) -> P2 {
    (angle.cos() * length, angle.sin() * length)
}

pub fn v2_from_deg_angle(angle: f64, length: f64) -> P2 {
    v2_from_angle(angle * DEG2RAD, length)
}

pub fn v2_det(a: P2, b: P2) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

pub fn v2_normalize(a: P2, length: f64) -> Result<P2, MathError> {
    let h = v2_hypot(a.0,a.1);
    if h == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    let f = length / h;
    Ok((a.0 * f, a.1 * f))
}

pub fn v2_angle_between(a: P2, b: P2) -> Result<f64, MathError> {
    let (na, nb) = (v2_normalize(a, 1.0)?, v2_normalize(b, 1.0)?);
    Ok((na.0 * nb.0 + na.1 * nb.1).clamp(-1.0, 1.0).acos())
}

pub fn v2_orthogonal(a: P2, ccw: bool) -> P2 {
    if ccw { (-a.1, a.0) } else { (a.1, -a.0) }
}

pub fn v2_rotate(a: P2, angle: f64) -> P2 {
    v2_from_angle(a.1.atan2(a.0) + angle, v2_hypot(a.0, a.1))
}

pub fn v2_rotate_deg(a: P2, angle: f64) -> P2 {
    v2_rotate(a, angle * DEG2RAD)
}

pub fn v2_lerp(a: P2, b: P2, f: f64) -> P2 {
    (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
}

pub fn v2_project(a: P2, b: P2) -> Result<P2, MathError> {
    let uv = v2_normalize(a, 1.0)?;
    let d = uv.0 * b.0 + uv.1 * b.1;
    Ok((uv.0 * d, uv.1 * d))
}

pub fn v2_truediv(a: P2, f: f64) -> Result<P2, MathError> {
    if f == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    Ok((a.0 / f, a.1 / f))
}

pub fn v3_orthogonal(a: Vec3, ccw: bool) -> Vec3 {
    if ccw {
        Vec3::from_xyz(-a.y, a.x, a.z)
    } else {
        Vec3::from_xyz(a.y, -a.x, a.z)
    }
}

pub fn v3_rotate(a: Vec3, angle: f64) -> Vec3 {
    let r = Vec3::from_angle(a.y.atan2(a.x) + angle, v2_hypot(a.x, a.y));
    Vec3::from_xyz(r.x, r.y, a.z)
}

pub fn v3_unit(a: Vec3) -> Result<Vec3, MathError> {
    if a.magnitude() == 0.0 {
        Err(MathError::ZeroDivision)
    } else {
        Ok(a.normalize(1.0))
    }
}

pub fn v3_spatial_angle(a: Vec3) -> Result<f64, MathError> {
    Ok(Vec3::from_xyz(1.0, 0.0, 0.0).dot(v3_unit(a)?).clamp(-1.0,1.0).acos())
}

pub fn v3_angle_between(a: Vec3, b: Vec3) -> Result<f64, MathError> {
    Ok(v3_unit(a)?.dot(v3_unit(b)?).clamp(-1.0, 1.0).acos())
}

pub fn v3_angle_about(a: Vec3, base: Vec3, target: Vec3) -> Result<f64, MathError> {
    let x_axis = v3_unit(base.sub(a.project_checked(base)?))?;
    let y_axis = v3_unit(a.cross(x_axis))?;
    Ok(normalize_rad_angle(y_axis.dot(target).atan2(x_axis.dot(target))))
}

trait ProjectChecked {
    fn project_checked(self, other: Vec3) -> Result<Vec3, MathError>;
}

impl ProjectChecked for Vec3 {
    fn project_checked(self, other: Vec3) -> Result<Vec3, MathError> {
        let uv = v3_unit(self)?;
        Ok(uv.mul(uv.dot(other)))
    }
}

pub fn v3_normalize(a: Vec3, length: f64) -> Result<Vec3, MathError> {
    if a.magnitude() == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    Ok(a.mul(length / a.magnitude()))
}

pub fn v3_project(a: Vec3, b: Vec3) -> Result<Vec3, MathError> {
    let uv = v3_normalize(a, 1.0)?;
    Ok(uv.mul(uv.dot(b)))
}

pub fn v3_truediv(a: Vec3, f: f64) -> Result<Vec3, MathError> {
    if f == 0.0 {
        return Err(MathError::ZeroDivision);
    }
    Ok(Vec3 {
        x: a.x / f,
        y: a.y / f,
        z: a.z / f,
    })
}
