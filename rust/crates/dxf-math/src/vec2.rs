//! Minimal Vec2 PoC mirroring `src/ezdxf/math/_vector.py` (`class Vec2`).
//!
//! Notes on oracle semantics:
//! - `Vec2(seq)` takes the first two components, extras ignored; sequences
//!   shorter than 2 raise `TypeError`, a bare scalar raises `TypeError`.
//! - `vec3` property returns `(x, y, 0)`.
//! - indexing accepts only 0 and 1, anything else raises `IndexError`.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

/// Python exception type name the matching failure would raise.
/// The JSON bridge compares these names, see `tests/test_rust_backend/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vec2Error {
    IndexError,
    TypeError,
}

impl std::fmt::Display for Vec2Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IndexError => write!(f, "IndexError"),
            Self::TypeError => write!(f, "TypeError"),
        }
    }
}

impl std::error::Error for Vec2Error {}

impl Vec2 {
    pub fn new() -> Self {
        Self { x: 0.0, y: 0.0 }
    }

    pub fn from_xy(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Mirrors `Vec2(tuple)`: first two components win, extras ignored.
    fn value_to_f64(v: &serde_json::Value) -> Result<f64, Vec2Error> {
        match v.as_f64() {
            Some(n) => Ok(n),
            None => Err(Vec2Error::TypeError),
        }
    }

    pub fn from_call(args: &[serde_json::Value]) -> Result<Self, Vec2Error> {
        if args.is_empty() {
            return Ok(Self::new());
        }
        let items: Vec<serde_json::Value> = if args.len() == 1 {
            match args[0].as_array() {
                Some(seq) => seq.clone(),
                None => return Err(Vec2Error::TypeError),
            }
        } else {
            args.to_vec()
        };
        if items.len() < 2 || items.len() > 3 {
            return Err(Vec2Error::TypeError);
        }
        let x = Self::value_to_f64(&items[0])?;
        let y = Self::value_to_f64(&items[1])?;
        Ok(Self { x, y })
    }

    pub fn lt(self, other: Self) -> bool {
        if self.x != other.x {
            self.x < other.x
        } else {
            self.y < other.y
        }
    }

    pub fn from_seq(seq: &[f64]) -> Result<Self, Vec2Error> {
        if seq.len() < 2 {
            return Err(Vec2Error::TypeError);
        }
        Ok(Self {
            x: seq[0],
            y: seq[1],
        })
    }

    /// Mirrors `is_null` (abs <= 1e-12 per axis).
    pub fn is_null(self) -> bool {
        self.x.abs() <= 1e-12 && self.y.abs() <= 1e-12
    }

    pub fn as_tuple(self) -> (f64, f64) {
        (self.x, self.y)
    }

    pub fn get(self, index: i64) -> Result<f64, Vec2Error> {
        match index {
            0 => Ok(self.x),
            1 => Ok(self.y),
            _ => Err(Vec2Error::IndexError),
        }
    }

    pub fn add(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }

    pub fn sub(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }

    pub fn mul(self, scalar: f64) -> Self {
        Self {
            x: self.x * scalar,
            y: self.y * scalar,
        }
    }

    pub fn div(self, scalar: f64) -> Self {
        Self {
            x: self.x / scalar,
            y: self.y / scalar,
        }
    }

    pub fn neg(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
        }
    }

    pub fn magnitude(self) -> f64 {
        // scaled hypot matching Python v2_hypot
        if self.x.is_nan() || self.y.is_nan() {
            return self.x + self.y;
        }
        let ax = self.x.abs();
        let ay = self.y.abs();
        let mut m = if ax > ay { ax } else { ay };
        if m == 0.0 {
            return 0.0;
        }
        if m.is_infinite() {
            return m;
        }
        let x = self.x / m;
        let y = self.y / m;
        m * (x * x + y * y).sqrt()
    }

    pub fn isclose(self, other: Self, rel_tol: f64, abs_tol: f64) -> bool {
        fn close(a: f64, b: f64, rel_tol: f64, abs_tol: f64) -> bool {
            // Same order as `isclose` in acc/vector.pyx: infinity is only close to itself.
            if a == b {
                return true;
            }
            if !a.is_finite() || !b.is_finite() {
                return false;
            }
            let diff = (b - a).abs();
            diff <= (rel_tol * b).abs() || diff <= (rel_tol * a).abs() || diff <= abs_tol
        }
        close(self.x, other.x, rel_tol, abs_tol) && close(self.y, other.y, rel_tol, abs_tol)
    }

    pub fn normalize(self, length: f64) -> Result<Self, crate::constructions::GeoError> {
        let x = self.x;
        let y = self.y;
        if x == 0.0 && y == 0.0 {
            return Err(crate::constructions::GeoError::ZeroDivision);
        }
        let ratio = length / self.magnitude();
        Ok(Self {
            x: x * ratio,
            y: y * ratio,
        })
    }

    pub fn orthogonal(self, ccw: bool) -> Self {
        if ccw {
            Self { x: -self.y, y: self.x }
        } else {
            Self { x: self.y, y: -self.x }
        }
    }

    pub fn lerp(self, other: Self, factor: f64) -> Self {
        Self {
            x: self.x + (other.x - self.x) * factor,
            y: self.y + (other.y - self.y) * factor,
        }
    }

    pub fn angle_between(self, other: Self) -> Result<f64, crate::constructions::GeoError> {
        let a = self.normalize(1.0)?;
        let b = other.normalize(1.0)?;
        let cos_theta = a.x * b.x + a.y * b.y;
        let cos_theta = if cos_theta < -1.0 {
            -1.0
        } else if cos_theta > 1.0 {
            1.0
        } else {
            cos_theta
        };
        Ok(cos_theta.acos())
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }
}

impl Default for Vec2 {
    fn default() -> Self {
        Self::new()
    }
}

impl std::ops::Add for Vec2 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        self.add(rhs)
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        self.sub(rhs)
    }
}

impl std::ops::Mul<f64> for Vec2 {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self {
        self.mul(rhs)
    }
}

impl std::ops::Div<f64> for Vec2 {
    type Output = Self;
    fn div(self, rhs: f64) -> Self {
        self.div(rhs)
    }
}

impl std::ops::Neg for Vec2 {
    type Output = Self;
    fn neg(self) -> Self {
        self.neg()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Mirrors tests/test_06_math/test_603_vec2.py (PoC subset).
    #[test]
    fn default_constructor() {
        assert_eq!(Vec2::new().as_tuple(), (0.0, 0.0));
    }

    #[test]
    fn init_seq_two() {
        assert_eq!(Vec2::from_seq(&[2.0, 3.0]).unwrap().as_tuple(), (2.0, 3.0));
    }

    #[test]
    fn init_seq_ignores_extras() {
        assert_eq!(Vec2::from_seq(&[1.0, 2.0, 3.0]).unwrap().as_tuple(), (1.0, 2.0));
    }

    #[test]
    fn short_seq_is_type_error() {
        assert_eq!(Vec2::from_seq(&[]), Err(Vec2Error::TypeError));
        assert_eq!(Vec2::from_seq(&[1.0]), Err(Vec2Error::TypeError));
    }

    #[test]
    fn getitem() {
        let v = Vec2::from_xy(1.0, 2.0);
        assert_eq!(v.get(0), Ok(1.0));
        assert_eq!(v.get(1), Ok(2.0));
        assert_eq!(v.get(2), Err(Vec2Error::IndexError));
        assert_eq!(v.get(-1), Err(Vec2Error::IndexError));
    }

    #[test]
    fn bool_semantics() {
        assert!(!Vec2::from_xy(1.0, 2.0).is_null());
        assert!(Vec2::new().is_null());
    }

    #[test]
    fn add_sub() {
        assert_eq!(
            (Vec2::from_xy(2.0, 3.0) - Vec2::from_xy(7.0, 7.0)).as_tuple(),
            (-5.0, -4.0)
        );
        // __rsub__ mirror: other - self
        assert_eq!(
            (Vec2::from_xy(7.0, 7.0) - Vec2::from_xy(2.0, 3.0)).as_tuple(),
            (5.0, 4.0)
        );
    }

    #[test]
    fn scalar_ops() {
        let v = Vec2::from_xy(1.0, 2.0);
        assert_eq!((v * 3.0).as_tuple(), (3.0, 6.0));
        assert_eq!((Vec2::from_xy(3.0, 6.0) / 3.0).as_tuple(), (1.0, 2.0));
        assert_eq!((-v).as_tuple(), (-1.0, -2.0));
    }
}
