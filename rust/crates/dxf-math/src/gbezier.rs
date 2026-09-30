//! Port of `ezdxf.math.bezier.Bezier` (generic degree, 3D points).
//!
//! `t ** n` goes through C `pow` like the oracle (see `euler::c_pow`).

use crate::constructions::GeoError;
use crate::euler::c_pow;
use crate::mat4::Matrix44;
use crate::vec3::Vec3;

fn binom(n: usize, k: usize) -> u128 {
    // Exact iterative binomial coefficient.
    let (mut r, k) = (1u128, k.min(n - k));
    for i in 1..=k {
        r = r * (n - k + i) as u128 / i as u128;
    }
    r
}

fn bernstein(n: usize, i: usize, t: f64) -> f64 {
    // Oracle special cases are value-identical to plain C pow
    // (`pow(0, 0) == 1.0`), so only the evaluation path matters.
    let ni = binom(n, i) as f64;
    ni * c_pow(t, i as i64) * c_pow(1.0 - t, (n - i) as i64)
}

fn check_t(t: f64) -> Result<(), GeoError> {
    if t < 0.0 || t > 1.0 {
        return Err(GeoError::Value);
    }
    Ok(())
}

fn snap(t: f64) -> f64 {
    if (1.0 - t) < 5e-6 {
        1.0
    } else {
        t
    }
}

/// Generic Bezier curve of any degree over 3D control points.
#[derive(Debug, Clone)]
pub struct BezierN {
    cps: Vec<Vec3>,
}

impl BezierN {
    pub fn new(cps: Vec<Vec3>) -> BezierN {
        BezierN { cps }
    }

    pub fn control_points(&self) -> Vec<Vec3> {
        self.cps.clone()
    }

    pub fn params(&self, segments: i64) -> Vec<f64> {
        // Oracle: np.linspace(0, 1, segments + 1), endpoint-pinned.
        crate::constructions::linspace(0.0, 1.0, segments + 1)
    }

    pub fn point(&self, t: f64) -> Result<Vec3, GeoError> {
        check_t(t)?;
        let t = snap(t);
        let n = self.cps.len();
        let mut p = Vec3::new();
        for (i, cp) in self.cps.iter().enumerate() {
            p = p.add(cp.mul(bernstein(n - 1, i, t)));
        }
        Ok(p)
    }

    pub fn approximate(&self, segments: i64) -> Result<Vec<Vec3>, GeoError> {
        self.params(segments).into_iter().map(|t| self.point(t)).collect()
    }

    pub fn derivative(&self, t: f64) -> Result<(Vec3, Vec3, Vec3), GeoError> {
        check_t(t)?;
        let t = snap(t);
        let n = self.cps.len();
        let n0 = n as f64 - 1.0;
        let get = |i: usize| self.cps.get(i).copied().ok_or(GeoError::Index);
        let (mut p, mut d1, mut d2) = (Vec3::new(), Vec3::new(), Vec3::new());
        let t2 = t * t;
        let n0_1 = n0 - 1.0;
        if t == 0.0 {
            d1 = get(1)?.sub(get(0)?).mul(n0);
            d2 = get(0)?.sub(get(1)?.mul(2.0)).add(get(2)?).mul(n0 * n0_1);
        }
        for i in 0..n {
            let basis = bernstein(n - 1, i, t);
            p = p.add(get(i)?.mul(basis));
            if 0.0 < t && t < 1.0 {
                let ot = 1.0 - t;
                let int_ = i as f64 - n0 * t;
                d1 = d1.add(get(i)?.mul(int_ / (t * ot) * basis));
                d2 = d2.add(get(i)?.mul(
                    (int_ * int_ - n0 * t2 - i as f64 * (1.0 - 2.0 * t)) / (t2 * ot * ot) * basis,
                ));
            }
            if t == 1.0 {
                // Oracle: negative indices wrap like Python sequences, but
                // only within `-len` (e.g. `pts[-2]` of 1 point raises).
                if n == 0 {
                    return Err(GeoError::Index);
                }
                let at = |j: isize| {
                    if j < 0 {
                        if j >= -(n as isize) {
                            Ok((n as isize + j) as usize)
                        } else {
                            Err(GeoError::Index)
                        }
                    } else if (j as usize) < n {
                        Ok(j as usize)
                    } else {
                        Err(GeoError::Index)
                    }
                };
                let n0 = n as isize - 1;
                d1 = get(at(n0)?)?.sub(get(at(n0 - 1)?)?).mul(n as f64 - 1.0);
                d2 = get(at(n0)?)?
                    .sub(get(at(n0 - 1)?)?.mul(2.0))
                    .add(get(at(n0 - 2)?)?)
                    .mul((n as f64 - 1.0) * (n as f64 - 2.0));
            }
        }
        Ok((p, d1, d2))
    }

    fn curve_point(&self, t: f64) -> Vec3 {
        // Infallible fast path for flattening (t always in range there).
        let n = self.cps.len();
        let mut p = Vec3::new();
        for (i, cp) in self.cps.iter().enumerate() {
            p = p.add(cp.mul(bernstein(n - 1, i, snap(t))));
        }
        p
    }

    fn subdiv(&self, out: &mut Vec<Vec3>, distance: f64, s: Vec3, e: Vec3, st: f64, et: f64) {
        let mt = (st + et) * 0.5;
        let mid = self.curve_point(mt);
        if s.lerp(e, 0.5).distance(mid) < distance {
            out.push(e);
        } else {
            self.subdiv(out, distance, s, mid, st, mt);
            self.subdiv(out, distance, mid, e, mt, et);
        }
    }

    pub fn flattening(&self, distance: f64, segments: i64) -> Result<Vec<Vec3>, GeoError> {
        if segments == 0 {
            return Err(GeoError::ZeroDivision);
        }
        if self.cps.is_empty() {
            return Err(GeoError::Index);
        }
        let dt = 1.0 / segments as f64;
        let mut t0 = 0.0;
        let mut start = self.cps[0];
        let mut out = vec![start];
        while t0 < 1.0 {
            let mut t1 = t0 + dt;
            let end;
            if crate::ocs::py_isclose(t1, 1.0, 0.0) {
                end = *self.cps.last().unwrap();
                t1 = 1.0;
            } else {
                end = self.curve_point(t1);
            }
            self.subdiv(&mut out, distance, start, end, t0, t1);
            t0 = t1;
            start = end;
        }
        Ok(out)
    }

    pub fn reverse(&self) -> BezierN {
        BezierN { cps: self.cps.iter().rev().copied().collect() }
    }

    pub fn transform(&self, m: &Matrix44) -> BezierN {
        BezierN {
            cps: self
                .cps
                .iter()
                .map(|p| {
                    let r = m.transform(p.x, p.y, p.z);
                    Vec3::from_xyz(r[0], r[1], r[2])
                })
                .collect(),
        }
    }
}
