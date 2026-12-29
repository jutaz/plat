//! Port of `ezdxf.math.ucs.UCS` / `OCS` (vector-only parts).

use crate::constructions::GeoError;
use crate::mat4::Matrix44;
use crate::ocs::Ocs;
use crate::vec3::Vec3;

fn is_finite_vec(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn checked_vec(v: Vec3) -> Result<Vec3, GeoError> {
    if !is_finite_vec(v) {
        return Err(GeoError::Value);
    }
    Ok(v)
}

fn checked_non_null_vec(v: Vec3) -> Result<Vec3, GeoError> {
    let v = checked_vec(v)?;
    if v.x == 0.0 && v.y == 0.0 && v.z == 0.0 {
        return Err(GeoError::Value);
    }
    Ok(v)
}

fn unit(v: Vec3) -> Result<Vec3, GeoError> {
    let v = checked_non_null_vec(v)?;
    Ok(v.normalize(1.0))
}

fn derived_axis(first: Vec3, second: Vec3) -> Result<Vec3, GeoError> {
    let axis = first.cross(second);
    if axis.magnitude() == 0.0 {
        return Err(GeoError::Value);
    }
    unit(axis)
}

fn cross_axis(axis: Vec3, direction: Vec3) -> Result<Vec3, GeoError> {
    let cross = unit(axis)?.cross(unit(direction)?);
    if cross.magnitude() == 0.0 {
        return Err(GeoError::Value);
    }
    unit(cross)
}

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn v3(a: [f64; 3]) -> Vec3 {
    Vec3::from_xyz(a[0], a[1], a[2])
}

pub fn checked_ocs(extrusion: Vec3) -> Result<Ocs, GeoError> {
    Ocs::try_new(extrusion)
}

/// Mirrors `Matrix44.axis_rotate` of the Cython oracle.
pub fn axis_rotate(axis: Vec3, angle: f64) -> Result<Matrix44, GeoError> {
    let axis = checked_non_null_vec(axis)?;
    if !angle.is_finite() {
        // Matrix44.axis_rotate in Python takes angle as float; NaN/inf angle
        // is allowed by as_float? angle validation happens in UCS.rotate.
        // But axis_rotate itself is also called directly by runner.
        // Python Matrix44.axis_rotate doesn't validate angle finiteness;
        // it computes cos/sin. Keep consistent by allowing.
    }
    let (cos_a, sin_a) = (angle.cos(), angle.sin());
    let omc = 1.0 - cos_a;
    let a = axis.normalize(1.0);
    let (x, y, z) = (a.x, a.y, a.z);
    Ok(Matrix44::from_rows([
        [x * x * omc + cos_a, y * x * omc + z * sin_a, x * z * omc - y * sin_a, 0.0],
        [x * y * omc - z * sin_a, y * y * omc + cos_a, y * z * omc + x * sin_a, 0.0],
        [x * z * omc + y * sin_a, y * z * omc - x * sin_a, z * z * omc + cos_a, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]))
}

fn tf(m: &Matrix44, v: Vec3) -> Vec3 {
    v3(m.transform(v.x, v.y, v.z))
}

fn checked_angle(angle: f64) -> Result<f64, GeoError> {
    if !angle.is_finite() {
        return Err(GeoError::Value);
    }
    Ok(angle)
}

#[derive(Debug, Clone, Copy)]
pub struct Ucs {
    pub matrix: Matrix44,
}

impl Ucs {
    pub fn new(origin: Vec3, ux: Option<Vec3>, uy: Option<Vec3>, uz: Option<Vec3>) -> Result<Ucs, GeoError> {
        let origin = checked_vec(origin)?;
        let ux_v = ux.map(checked_non_null_vec).transpose()?;
        let uy_v = uy.map(checked_non_null_vec).transpose()?;
        let uz_v = uz.map(checked_non_null_vec).transpose()?;
        let (x, y, z) = match (ux_v, uy_v, uz_v) {
            (None, None, None) => (
                Vec3::from_xyz(1.0, 0.0, 0.0),
                Vec3::from_xyz(0.0, 1.0, 0.0),
                Vec3::from_xyz(0.0, 0.0, 1.0),
            ),
            (Some(_), None, None) | (None, Some(_), None) | (None, None, Some(_)) => {
                return Err(GeoError::Value);
            }
            (None, Some(uy), Some(uz)) => {
                let uy = unit(uy)?;
                let uz = unit(uz)?;
                (derived_axis(uy, uz)?, uy, uz)
            }
            (Some(ux), None, Some(uz)) => {
                let ux = unit(ux)?;
                let uz = unit(uz)?;
                (ux, derived_axis(uz, ux)?, uz)
            }
            (Some(ux), Some(uy), None) => {
                let ux = unit(ux)?;
                let uy = unit(uy)?;
                (ux, uy, derived_axis(ux, uy)?)
            }
            (Some(ux), Some(uy), Some(uz)) => (unit(ux)?, unit(uy)?, unit(uz)?),
        };
        Ok(Ucs { matrix: Matrix44::ucs(arr(x), arr(y), arr(z), arr(origin)) })
    }

    pub fn ux(&self) -> Vec3 { v3(self.matrix.ux()) }
    pub fn uy(&self) -> Vec3 { v3(self.matrix.uy()) }
    pub fn uz(&self) -> Vec3 { v3(self.matrix.uz()) }

    pub fn origin(&self) -> Vec3 {
        let m = self.matrix.as_array();
        Vec3::from_xyz(m[12], m[13], m[14])
    }

    pub fn set_origin(&mut self, origin: Vec3) -> Result<(), GeoError> {
        let o = checked_vec(origin)?;
        let m = self.matrix.as_array();
        self.matrix = Matrix44::ucs(arr(self.ux()), arr(self.uy()), arr(self.uz()), arr(o));
        let _ = m;
        Ok(())
    }

    pub fn copy(&self) -> Ucs {
        Ucs { matrix: self.matrix }
    }

    pub fn to_wcs(&self, p: Vec3) -> Result<Vec3, GeoError> {
        let p = checked_vec(p)?;
        Ok(tf(&self.matrix, p))
    }

    pub fn points_to_wcs(&self, points: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
        let pts: Vec<Vec3> = points.iter().map(|p| checked_vec(*p)).collect::<Result<_, _>>()?;
        Ok(pts.into_iter().map(|p| tf(&self.matrix, p)).collect())
    }

    pub fn direction_to_wcs(&self, p: Vec3) -> Result<Vec3, GeoError> {
        let p = checked_vec(p)?;
        Ok(v3(self.matrix.transform_direction(p.x, p.y, p.z)))
    }

    pub fn from_wcs(&self, p: Vec3) -> Result<Vec3, GeoError> {
        let p = checked_vec(p)?;
        self.direction_from_wcs(p.sub(self.origin()))
    }

    pub fn points_from_wcs(&self, points: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
        let pts: Vec<Vec3> = points.iter().map(|p| checked_vec(*p)).collect::<Result<_, _>>()?;
        let origin = self.origin();
        pts.into_iter().map(|p| self.direction_from_wcs(p.sub(origin))).collect()
    }

    pub fn direction_from_wcs(&self, p: Vec3) -> Result<Vec3, GeoError> {
        let p = checked_vec(p)?;
        Ok(v3(self.matrix.ucs_direction_from_wcs(p.x, p.y, p.z)))
    }

    pub fn to_ocs(&self, p: Vec3) -> Result<Vec3, GeoError> {
        let wpoint = self.to_wcs(p)?;
        Ok(Ocs::try_new(self.uz())?.from_wcs(wpoint))
    }

    pub fn points_to_ocs(&self, points: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
        let pts: Vec<Vec3> = points.iter().map(|p| checked_vec(*p)).collect::<Result<_, _>>()?;
        let ocs = Ocs::try_new(self.uz())?;
        let ocs_inverse = ocs.matrix.transpose();
        let combined = self.matrix.mul(ocs_inverse);
        Ok(pts.into_iter().map(|p| {
            let t = combined.transform(p.x, p.y, p.z);
            Vec3::from_xyz(t[0], t[1], t[2])
        }).collect())
    }

    pub fn to_ocs_angle_deg(&self, angle: f64) -> Result<f64, GeoError> {
        let angle = checked_angle(angle)?;
        let direction = self.ucs_direction_to_ocs_direction(Vec3::from_deg_angle(angle, 1.0))?;
        Ok(direction.angle_deg())
    }

    pub fn to_ocs_angle_rad(&self, angle: f64) -> Result<f64, GeoError> {
        let angle = checked_angle(angle)?;
        let direction = self.ucs_direction_to_ocs_direction(Vec3::from_angle(angle, 1.0))?;
        Ok(direction.angle())
    }

    pub fn ucs_direction_to_ocs_direction(&self, direction: Vec3) -> Result<Vec3, GeoError> {
        let direction = checked_vec(direction)?;
        let wcs = v3(self.matrix.transform_direction(direction.x, direction.y, direction.z));
        Ok(Ocs::try_new(self.uz())?.from_wcs(wcs))
    }

    pub fn direction_to_ocs(&self, d: Vec3) -> Result<Vec3, GeoError> {
        self.ucs_direction_to_ocs_direction(d)
    }

    fn rebuilt(&self, ux: Vec3, uy: Vec3, uz: Vec3) -> Result<Ucs, GeoError> {
        Ucs::new(self.origin(), Some(ux), Some(uy), Some(uz))
    }

    pub fn rotate(&self, axis: Vec3, angle: f64) -> Result<Ucs, GeoError> {
        let axis = checked_non_null_vec(axis)?;
        let angle = checked_angle(angle)?;
        let t = axis_rotate(axis, angle)?;
        let ux = tf(&t, self.ux());
        let uy = tf(&t, self.uy());
        let uz = tf(&t, self.uz());
        self.rebuilt(ux, uy, uz)
    }

    pub fn rotate_local_x(&self, angle: f64) -> Result<Ucs, GeoError> {
        let angle = checked_angle(angle)?;
        let axis = checked_non_null_vec(self.ux())?;
        let t = axis_rotate(axis, angle)?;
        let uy = tf(&t, self.uy());
        let uz = tf(&t, self.uz());
        self.rebuilt(self.ux(), uy, uz)
    }

    pub fn rotate_local_y(&self, angle: f64) -> Result<Ucs, GeoError> {
        let angle = checked_angle(angle)?;
        let axis = checked_non_null_vec(self.uy())?;
        let t = axis_rotate(axis, angle)?;
        let ux = tf(&t, self.ux());
        let uz = tf(&t, self.uz());
        self.rebuilt(ux, self.uy(), uz)
    }

    pub fn rotate_local_z(&self, angle: f64) -> Result<Ucs, GeoError> {
        let angle = checked_angle(angle)?;
        let axis = checked_non_null_vec(self.uz())?;
        let t = axis_rotate(axis, angle)?;
        let ux = tf(&t, self.ux());
        let uy = tf(&t, self.uy());
        self.rebuilt(ux, uy, self.uz())
    }

    pub fn shift(&mut self, delta: Vec3) -> Result<(), GeoError> {
        let delta = checked_vec(delta)?;
        let origin = self.origin().add(delta);
        self.set_origin(origin)
    }

    pub fn moveto(&mut self, location: Vec3) -> Result<(), GeoError> {
        self.set_origin(location)
    }

    pub fn transform(&mut self, m: &Matrix44) -> Result<(), GeoError> {
        if !m.is_finite() {
            return Err(GeoError::Value);
        }
        let new_matrix = self.matrix.mul(*m);
        if !new_matrix.is_finite() {
            return Err(GeoError::Value);
        }
        self.matrix = new_matrix;
        Ok(())
    }

    pub fn is_cartesian(&self) -> Result<bool, GeoError> {
        crate::geom_more::is_cartesian(&self.matrix).map_err(|e| match e {
            crate::construct2d::MathError::ZeroDivision => GeoError::ZeroDivision,
            crate::construct2d::MathError::Value => GeoError::Value,
            crate::construct2d::MathError::Assertion => GeoError::Assertion,
        })
    }

    fn ucs_from_axis_and_point(origin: Vec3, axis: Vec3, point: Vec3) -> Result<(Vec3, Vec3, Vec3), GeoError> {
        let origin = checked_vec(origin)?;
        let axis = checked_non_null_vec(axis)?;
        let point = checked_vec(point)?;
        let direction = checked_vec(point.sub(origin))?;
        if direction.magnitude() == 0.0 {
            return Err(GeoError::Value);
        }
        Ok((origin, axis, direction))
    }

    pub fn from_x_axis_and_point_in_xy(origin: Vec3, axis: Vec3, point: Vec3) -> Result<Ucs, GeoError> {
        let (origin, x_axis, direction) = Self::ucs_from_axis_and_point(origin, axis, point)?;
        let z_axis = cross_axis(x_axis, direction)?;
        Ucs::new(origin, Some(x_axis), None, Some(z_axis))
    }

    pub fn from_x_axis_and_point_in_xz(origin: Vec3, axis: Vec3, point: Vec3) -> Result<Ucs, GeoError> {
        let (origin, x_axis, direction) = Self::ucs_from_axis_and_point(origin, axis, point)?;
        let y_axis = cross_axis(direction, x_axis)?;
        Ucs::new(origin, Some(x_axis), Some(y_axis), None)
    }

    pub fn from_y_axis_and_point_in_xy(origin: Vec3, axis: Vec3, point: Vec3) -> Result<Ucs, GeoError> {
        let (origin, y_axis, direction) = Self::ucs_from_axis_and_point(origin, axis, point)?;
        let z_axis = cross_axis(direction, y_axis)?;
        Ucs::new(origin, None, Some(y_axis), Some(z_axis))
    }

    pub fn from_y_axis_and_point_in_yz(origin: Vec3, axis: Vec3, point: Vec3) -> Result<Ucs, GeoError> {
        let (origin, y_axis, direction) = Self::ucs_from_axis_and_point(origin, axis, point)?;
        let x_axis = cross_axis(y_axis, direction)?;
        Ucs::new(origin, Some(x_axis), Some(y_axis), None)
    }

    pub fn from_z_axis_and_point_in_xz(origin: Vec3, axis: Vec3, point: Vec3) -> Result<Ucs, GeoError> {
        let (origin, z_axis, direction) = Self::ucs_from_axis_and_point(origin, axis, point)?;
        let y_axis = cross_axis(z_axis, direction)?;
        Ucs::new(origin, None, Some(y_axis), Some(z_axis))
    }

    pub fn from_z_axis_and_point_in_yz(origin: Vec3, axis: Vec3, point: Vec3) -> Result<Ucs, GeoError> {
        let (origin, z_axis, direction) = Self::ucs_from_axis_and_point(origin, axis, point)?;
        let x_axis = cross_axis(direction, z_axis)?;
        Ucs::new(origin, Some(x_axis), None, Some(z_axis))
    }
}

// Moved from misc_more.rs (one copy).
pub fn ucs_points_to_wcs(u: &Ucs, pts: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
    u.points_to_wcs(pts)
}

pub fn ucs_points_from_wcs(u: &Ucs, pts: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
    u.points_from_wcs(pts)
}

pub fn ucs_points_to_ocs(u: &Ucs, pts: &[Vec3]) -> Result<Vec<Vec3>, GeoError> {
    u.points_to_ocs(pts)
}

pub fn ucs_moveto(u: &Ucs, origin: Vec3) -> Result<Ucs, GeoError> {
    let mut c = u.copy();
    c.moveto(origin)?;
    Ok(c)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PassThroughUcs;

impl PassThroughUcs {
    pub fn new() -> Self { PassThroughUcs }
    pub fn origin(&self) -> Vec3 { Vec3::from_xyz(0.0, 0.0, 0.0) }
    pub fn ux(&self) -> Vec3 { Vec3::from_xyz(1.0, 0.0, 0.0) }
    pub fn uy(&self) -> Vec3 { Vec3::from_xyz(0.0, 1.0, 0.0) }
    pub fn uz(&self) -> Vec3 { Vec3::from_xyz(0.0, 0.0, 1.0) }
    pub fn is_cartesian(&self) -> bool { true }
    pub fn to_wcs(&self, point: Vec3) -> Vec3 { point }
    pub fn from_wcs(&self, point: Vec3) -> Vec3 { point }
    pub fn to_ocs(&self, point: Vec3) -> Vec3 { point }
    pub fn points_to_wcs(&self, points: &[Vec3]) -> Vec<Vec3> { points.to_vec() }
    pub fn points_from_wcs(&self, points: &[Vec3]) -> Vec<Vec3> { points.to_vec() }
    pub fn points_to_ocs(&self, points: &[Vec3]) -> Vec<Vec3> { points.to_vec() }
    pub fn direction_to_wcs(&self, v: Vec3) -> Vec3 { v }
    pub fn direction_from_wcs(&self, v: Vec3) -> Vec3 { v }
    pub fn ucs_direction_to_ocs_direction(&self, v: Vec3) -> Vec3 { v }
    pub fn to_ocs_angle_deg(&self, angle: f64) -> f64 { angle }
    pub fn to_ocs_angle_rad(&self, angle: f64) -> f64 { angle }
    pub fn shift(&mut self, _delta: Vec3) -> Result<(), GeoError> { Err(GeoError::NotImplemented) }
    pub fn moveto(&mut self, _location: Vec3) -> Result<(), GeoError> { Err(GeoError::NotImplemented) }
    pub fn transform(&mut self, _m: &Matrix44) -> Result<(), GeoError> { Err(GeoError::NotImplemented) }
    pub fn set_origin(&mut self, _v: Vec3) -> Result<(), GeoError> { Err(GeoError::NotImplemented) }
}
