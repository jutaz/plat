//! Minimal Vec3 PoC mirroring `src/ezdxf/math/_vector.py`.
//!
//! Covers only the constructor + arithmetic surface needed to prove the
//! Rust<->pytest parity harness. Extended API (dot, cross, normalize, ...)
//! follows the same recipe file by file.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecomposeError {
    InvalidArgCount,
    InvalidSequenceLength,
    IndexError,
    TypeError,
}

impl std::fmt::Display for DecomposeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidArgCount => write!(f, "TypeError"),
            Self::InvalidSequenceLength => write!(f, "TypeError"),
            Self::IndexError => write!(f, "IndexError"),
            Self::TypeError => write!(f, "TypeError"),
        }
    }
}

impl std::error::Error for DecomposeError {}

impl Vec3 {
    pub fn new() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    }

    pub fn from_xyz(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn from_xy(x: f64, y: f64) -> Self {
        Self { x, y, z: 0.0 }
    }

    /// Mirrors `Vec3.decompose((x, y[, z]))`.
    /// Convert a JSON value to f64, rejecting non-numbers (strings, etc.).
    fn value_to_f64(v: &serde_json::Value) -> Result<f64, DecomposeError> {
        match v.as_f64() {
            Some(n) => Ok(n),
            None => Err(DecomposeError::TypeError),
        }
    }

    /// Mirrors `Vec3(*args)` constructor rules from upstream `_vector.py`.
    pub fn from_call(args: &[serde_json::Value]) -> Result<Self, DecomposeError> {
        if args.is_empty() {
            return Ok(Self::new());
        }
        let items: Vec<serde_json::Value> = if args.len() == 1 {
            match args[0].as_array() {
                Some(seq) => seq.clone(),
                None => return Err(DecomposeError::TypeError),
            }
        } else {
            args.to_vec()
        };
        if items.len() < 2 || items.len() > 3 {
            return Err(DecomposeError::TypeError);
        }
        let x = Self::value_to_f64(&items[0])?;
        let y = Self::value_to_f64(&items[1])?;
        let z = if items.len() == 3 {
            Self::value_to_f64(&items[2])?
        } else {
            0.0
        };
        Ok(Self { x, y, z })
    }

    /// Mirrors `Vec3.__getitem__`.
    pub fn get(self, index: i64) -> Result<f64, DecomposeError> {
        match index {
            0 => Ok(self.x),
            1 => Ok(self.y),
            2 => Ok(self.z),
            _ => Err(DecomposeError::IndexError),
        }
    }

    /// Mirrors Cython `__lt__`: x, then y, then z.
    pub fn lt(self, other: Self) -> bool {
        if self.x != other.x {
            self.x < other.x
        } else if self.y != other.y {
            self.y < other.y
        } else {
            self.z < other.z
        }
    }

    pub fn from_seq(seq: &[f64]) -> Result<Self, DecomposeError> {
        match seq.len() {
            2 => Ok(Self {
                x: seq[0],
                y: seq[1],
                z: 0.0,
            }),
            3 => Ok(Self {
                x: seq[0],
                y: seq[1],
                z: seq[2],
            }),
            _ => Err(DecomposeError::InvalidSequenceLength),
        }
    }

    /// Mirrors `is_null` (abs <= 1e-12 per axis, the `__bool__` path).
    pub fn is_null(self) -> bool {
        self.x.abs() <= 1e-12 && self.y.abs() <= 1e-12 && self.z.abs() <= 1e-12
    }

    /// Exact zero check (structural, not the oracle `is_null`).
    pub fn is_exact_zero(self) -> bool {
        self.x == 0.0 && self.y == 0.0 && self.z == 0.0
    }

    pub fn as_tuple(self) -> (f64, f64, f64) {
        (self.x, self.y, self.z)
    }

    pub fn add(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
            z: self.z + other.z,
        }
    }

    pub fn sub(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
            z: self.z - other.z,
        }
    }

    pub fn mul(self, scalar: f64) -> Self {
        Self {
            x: self.x * scalar,
            y: self.y * scalar,
            z: self.z * scalar,
        }
    }

    /// Mirrors the Cython `__truediv__`: multiply by `1.0 / factor`.
    pub fn div(self, scalar: f64) -> Self {
        self.mul(1.0 / scalar)
    }

    /// True component-wise division, mirroring the pure-Python
    /// `Vec3.__truediv__` used by modules that import from `._vector`
    /// (e.g. `_bspline.py`). Differs by 1 ulp from [`Self::div`] when the
    /// division is not exact.
    pub fn div_exact(self, scalar: f64) -> Self {
        Self { x: self.x / scalar, y: self.y / scalar, z: self.z / scalar }
    }

    pub fn neg(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
    }

    /// Mirrors `magnitude_square` (exact, no sqrt).
    pub fn magnitude_square(self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }

    /// Mirrors `v3_magnitude` (scaled hypot, matching Python `_hypot3`).
    pub fn magnitude(self) -> f64 {
        if self.x.is_nan() || self.y.is_nan() || self.z.is_nan() {
            return self.x + self.y + self.z;
        }
        let ax = self.x.abs();
        let ay = self.y.abs();
        let az = self.z.abs();
        let mut m = if ax > ay { ax } else { ay };
        if az > m {
            m = az;
        }
        if m == 0.0 {
            return 0.0;
        }
        if m.is_infinite() {
            return m;
        }
        let x = self.x / m;
        let y = self.y / m;
        let z = self.z / m;
        m * (x * x + y * y + z * z).sqrt()
    }

    /// Mirrors `math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-12)` per axis.
    pub fn isclose(self, other: Self, rel_tol: f64, abs_tol: f64) -> bool {
        fn close(a: f64, b: f64, rel_tol: f64, abs_tol: f64) -> bool {
            let diff = (a - b).abs();
            diff <= (rel_tol * b.abs()).max(rel_tol * a.abs()).max(abs_tol)
        }
        close(self.x, other.x, rel_tol, abs_tol)
            && close(self.y, other.y, rel_tol, abs_tol)
            && close(self.z, other.z, rel_tol, abs_tol)
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Self) -> Self {
        Self {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }

    /// Mirrors `normalize(length=1.0)`: `length / magnitude`, so the zero
    /// vector divides by zero (Rust yields inf/nan, surfaced as an error
    /// on the bridge, matching Python's ZeroDivisionError).
    pub fn normalize(self, length: f64) -> Self {
        self.mul(length / self.magnitude())
    }

    /// Mirrors `Vec3.from_angle(angle, length)`.
    pub fn from_angle(angle: f64, length: f64) -> Self {
        Self {
            x: angle.cos() * length,
            y: angle.sin() * length,
            z: 0.0,
        }
    }

    /// Angle between the vector and the x-axis in the xy-plane (radians).
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }

    /// Angle in degrees.
    pub fn angle_deg(self) -> f64 {
        self.angle().to_degrees()
    }

    /// Mirrors `Vec3.from_deg_angle(angle, length)`.
    pub fn from_deg_angle(angle: f64, length: f64) -> Self {
        Self::from_angle(angle.to_radians(), length)
    }

    pub fn distance(self, other: Self) -> f64 {
        (other - self).magnitude()
    }

    /// Mirrors `lerp(other, factor)`: `(other - self) * factor + self`.
    pub fn lerp(self, other: Self, factor: f64) -> Self {
        self.add((other - self).mul(factor))
    }

    /// Mirrors `project(other)`: `uv * uv.dot(other)` with `uv` normalized.
    pub fn project(self, other: Self) -> Self {
        let uv = self.normalize(1.0);
        uv.mul(uv.dot(other))
    }
}

impl Default for Vec3 {
    fn default() -> Self {
        Self::new()
    }
}

impl std::ops::Add for Vec3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        self.add(rhs)
    }
}

impl std::ops::Sub for Vec3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        self.sub(rhs)
    }
}

impl std::ops::Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self {
        self.mul(rhs)
    }
}

impl std::ops::Div<f64> for Vec3 {
    type Output = Self;
    fn div(self, rhs: f64) -> Self {
        self.div(rhs)
    }
}

impl std::ops::Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        self.neg()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Mirrors tests/test_06_math/test_602_vec3.py (PoC subset).
    #[test]
    fn default_constructor() {
        assert_eq!(Vec3::new().as_tuple(), (0.0, 0.0, 0.0));
    }

    #[test]
    fn init_seq_two() {
        assert_eq!(Vec3::from_seq(&[2.0, 3.0]).unwrap().as_tuple(), (2.0, 3.0, 0.0));
    }

    #[test]
    fn init_seq_three() {
        assert_eq!(
            Vec3::from_seq(&[2.0, 3.0, 4.0]).unwrap().as_tuple(),
            (2.0, 3.0, 4.0)
        );
    }

    #[test]
    fn invalid_seq_len() {
        assert_eq!(
            Vec3::from_seq(&[0.0]),
            Err(DecomposeError::InvalidSequenceLength)
        );
        assert_eq!(
            Vec3::from_seq(&[1.0, 2.0, 3.0, 4.0]),
            Err(DecomposeError::InvalidSequenceLength)
        );
    }

    #[test]
    fn init_xy() {
        assert_eq!(Vec3::from_xy(1.0, 2.0).as_tuple(), (1.0, 2.0, 0.0));
    }

    #[test]
    fn init_xyz() {
        assert_eq!(Vec3::from_xyz(1.0, 2.0, 3.0).as_tuple(), (1.0, 2.0, 3.0));
    }

    #[test]
    fn bool_semantics() {
        assert!(Vec3::from_xyz(1.0, 2.0, 3.0).is_null() == false);
        assert!(Vec3::new().is_null());
        // Tolerance path mirrors abs <= 1e-12 per axis:
        assert!(Vec3::from_xyz(1e-13, 0.0, 0.0).is_null());
        assert!(!Vec3::from_xyz(1e-11, 0.0, 0.0).is_null());
    }

    #[test]
    fn add_sub() {
        let v = Vec3::from_xyz(1.0, 2.0, 3.0);
        assert_eq!((v + Vec3::from_xyz(1.0, 2.0, 3.0)).as_tuple(), (2.0, 4.0, 6.0));
        assert_eq!((v - Vec3::from_xyz(1.0, 2.0, 3.0)).as_tuple(), (0.0, 0.0, 0.0));
        // __rsub__ mirror: other - self
        assert_eq!(
            (Vec3::from_xyz(1.0, 2.0, 3.0) - v).as_tuple(),
            (0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn scalar_ops() {
        let v = Vec3::from_xyz(1.0, 2.0, 3.0);
        assert_eq!((v * 3.0).as_tuple(), (3.0, 6.0, 9.0));
        assert_eq!((Vec3::from_xyz(3.0, 6.0, 9.0) / 3.0).as_tuple(), (1.0, 2.0, 3.0));
        assert_eq!((-v).as_tuple(), (-1.0, -2.0, -3.0));
    }

    #[test]
    fn magnitude_and_dot_cross() {
        let v = Vec3::from_xyz(1.0, 2.0, 2.0);
        assert_eq!(v.magnitude_square(), 9.0);
        assert_eq!(v.magnitude(), 3.0);
        assert_eq!(v.dot(Vec3::from_xyz(4.0, 5.0, 6.0)), 26.0);
        assert_eq!(
            Vec3::from_xyz(1.0, 0.0, 0.0).cross(Vec3::from_xyz(0.0, 1.0, 0.0)).as_tuple(),
            (0.0, 0.0, 1.0)
        );
    }

    #[test]
    fn normalize_distance_lerp_project() {
        let n = Vec3::from_xyz(0.0, 3.0, 4.0).normalize(1.0);
        assert_eq!(n.as_tuple(), (0.0, 0.6000000000000001, 0.8));
        assert_eq!(
            Vec3::from_xyz(1.0, 2.0, 3.0).distance(Vec3::from_xyz(4.0, 6.0, 3.0)),
            5.0
        );
        assert_eq!(
            Vec3::new().lerp(Vec3::from_xyz(2.0, 4.0, 6.0), 0.5).as_tuple(),
            (1.0, 2.0, 3.0)
        );
        assert_eq!(
            Vec3::from_xyz(1.0, 0.0, 0.0).project(Vec3::from_xyz(3.0, 4.0, 0.0)).as_tuple(),
            (3.0, 0.0, 0.0)
        );
    }

    #[test]
    fn isclose_defaults() {
        assert!(Vec3::from_xyz(1.0, 2.0, 3.0).isclose(Vec3::from_xyz(1.0, 2.0, 3.0), 1e-9, 1e-12));
        assert!(!Vec3::from_xyz(1.0, 2.0, 3.0).isclose(Vec3::from_xyz(1.0, 2.0, 4.0), 1e-9, 1e-12));
    }
}
