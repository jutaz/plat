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
}

impl std::fmt::Display for DecomposeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidArgCount => write!(f, "TypeError: invalid argument count"),
            Self::InvalidSequenceLength => write!(f, "TypeError: invalid sequence length"),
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

    pub fn is_null(self) -> bool {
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

    pub fn div(self, scalar: f64) -> Self {
        Self {
            x: self.x / scalar,
            y: self.y / scalar,
            z: self.z / scalar,
        }
    }

    pub fn neg(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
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
}
