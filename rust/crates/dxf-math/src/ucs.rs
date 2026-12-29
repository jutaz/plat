//! Port of `ezdxf.math.ucs.UCS` / `OCS` (vector-only parts).

use crate::constructions::GeoError;
use crate::mat4::Matrix44;
use crate::ocs::Ocs;
use crate::vec3::Vec3;

fn unit(v: Vec3) -> Result<Vec3, GeoError> {
    if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
        return Err(GeoError::Value);
    }
    if v.magnitude() == 0.0 {
        return Err(GeoError::Value);
    }
    Ok(v.normalize(1.0))
}

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn v3(a: [f64; 3]) -> Vec3 {
    Vec3::from_xyz(a[0], a[1], a[2])
}

pub fn checked_ocs(extrusion: Vec3) -> Result<Ocs, GeoError> {
    if !extrusion.x.is_finite() || !extrusion.y.is_finite() || !extrusion.z.is_finite() {
        return Err(GeoError::Value);
    }
    if extrusion.magnitude() == 0.0 {
        return Err(GeoError::Value);
    }
    Ok(Ocs::new(extrusion))
}

/// Mirrors `Matrix44.axis_rotate` of the Cython oracle.
#[cfg_attr(not(target_os = "windows"), link(name = "m"))]
extern "C" {
    fn cos(x: f64) -> f64;
    fn sin(x: f64) -> f64;
}
fn cos_libm(x: f64) -> f64 { let f: unsafe extern "C" fn(f64)->f64 = cos; unsafe { f(std::hint::black_box(x)) } }
fn sin_libm(x: f64) -> f64 { let f: unsafe extern "C" fn(f64)->f64 = sin; unsafe { f(std::hint::black_box(x)) } }

pub fn axis_rotate(axis: Vec3, angle: f64) -> Result<Matrix44, GeoError> {
    let (cos_a, sin_a) = (cos_libm(angle), sin_libm(angle));
    let omc = 1.0 - cos_a;
    if !axis.x.is_finite() || !axis.y.is_finite() || !axis.z.is_finite() {
        return Err(GeoError::Value);
    }
    if axis.magnitude() == 0.0 {
        return Err(GeoError::ZeroDivision);
    }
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

#[derive(Debug, Clone, Copy)]
pub struct Ucs {
    pub matrix: Matrix44,
}

impl Ucs {
    pub fn new(origin: Vec3, ux: Option<Vec3>, uy: Option<Vec3>, uz: Option<Vec3>) -> Result<Ucs, GeoError> {
        let (x, y, z) = match (ux, uy, uz) {
            (None, None, _) => (Vec3::from_xyz(1.0, 0.0, 0.0), Vec3::from_xyz(0.0, 1.0, 0.0), Vec3::from_xyz(0.0, 0.0, 1.0)),
            (None, Some(uy), uz) => {
                // Oracle: Vec3(None) raises TypeError.
                let uz = uz.ok_or(GeoError::Value)?;
                let y = unit(uy)?;
                let z = unit(uz)?;
                (unit(y.cross(z))?, y, z)
            }
            (Some(ux), None, uz) => {
                // Oracle: Vec3(None) raises TypeError.
                let uz = uz.ok_or(GeoError::Value)?;
                let x = unit(ux)?;
                let z = unit(uz)?;
                (x, unit(z.cross(x))?, z)
            }
            (Some(ux), Some(uy), None) => {
                let x = unit(ux)?;
                let y = unit(uy)?;
                (x, y, unit(x.cross(y))?)
            }
            (Some(ux), Some(uy), Some(uz)) => (unit(ux)?, unit(uy)?, unit(uz)?),
        };
        Ok(Ucs { matrix: Matrix44::ucs(arr(x), arr(y), arr(z), arr(origin)) })
    }

    pub fn ux(&self) -> Vec3 {
        v3(self.matrix.ux())
    }

    pub fn uy(&self) -> Vec3 {
        v3(self.matrix.uy())
    }

    pub fn uz(&self) -> Vec3 {
        v3(self.matrix.uz())
    }

    pub fn origin(&self) -> Vec3 {
        let m = self.matrix.as_array();
        Vec3::from_xyz(m[12], m[13], m[14])
    }

    pub fn to_wcs(&self, p: Vec3) -> Vec3 {
        tf(&self.matrix, p)
    }

    pub fn direction_to_wcs(&self, p: Vec3) -> Vec3 {
        v3(self.matrix.transform_direction(p.x, p.y, p.z))
    }

    pub fn direction_from_wcs(&self, p: Vec3) -> Vec3 {
        v3(self.matrix.ucs_direction_from_wcs(p.x, p.y, p.z))
    }

    pub fn from_wcs(&self, p: Vec3) -> Vec3 {
        self.direction_from_wcs(p.sub(self.origin()))
    }

    pub fn to_ocs(&self, p: Vec3) -> Result<Vec3, GeoError> {
        Ok(checked_ocs(self.uz())?.from_wcs(self.to_wcs(p)))
    }

    pub fn direction_to_ocs(&self, d: Vec3) -> Result<Vec3, GeoError> {
        Ok(checked_ocs(self.uz())?.from_wcs(self.direction_to_wcs(d)))
    }

    pub fn to_ocs_angle_deg(&self, angle: f64) -> Result<f64, GeoError> {
        Ok(self.direction_to_ocs(Vec3::from_deg_angle(angle, 1.0))?.angle_deg())
    }

    pub fn to_ocs_angle_rad(&self, angle: f64) -> Result<f64, GeoError> {
        Ok(self.direction_to_ocs(Vec3::from_angle(angle, 1.0))?.angle())
    }

    fn rebuilt(&self, ux: Vec3, uy: Vec3, uz: Vec3) -> Result<Ucs, GeoError> {
        Ucs::new(self.origin(), Some(ux), Some(uy), Some(uz))
    }

    pub fn rotate(&self, axis: Vec3, angle: f64) -> Result<Ucs, GeoError> {
        if !axis.x.is_finite() || !axis.y.is_finite() || !axis.z.is_finite() || axis.magnitude() == 0.0 {
            return Err(GeoError::Value);
        }
        let t = axis_rotate(axis, angle)?;
        self.rebuilt(tf(&t, self.ux()), tf(&t, self.uy()), tf(&t, self.uz()))
    }

    pub fn rotate_local_x(&self, angle: f64) -> Result<Ucs, GeoError> {
        let t = axis_rotate(self.ux(), angle)?;
        self.rebuilt(self.ux(), tf(&t, self.uy()), tf(&t, self.uz()))
    }

    pub fn rotate_local_y(&self, angle: f64) -> Result<Ucs, GeoError> {
        let t = axis_rotate(self.uy(), angle)?;
        self.rebuilt(tf(&t, self.ux()), self.uy(), tf(&t, self.uz()))
    }

    pub fn rotate_local_z(&self, angle: f64) -> Result<Ucs, GeoError> {
        let t = axis_rotate(self.uz(), angle)?;
        self.rebuilt(tf(&t, self.ux()), tf(&t, self.uy()), self.uz())
    }

    pub fn shift(&self, delta: Vec3) -> Ucs {
        let o = self.origin().add(delta);
        Ucs { matrix: Matrix44::ucs(arr(self.ux()), arr(self.uy()), arr(self.uz()), arr(o)) }
    }
}
