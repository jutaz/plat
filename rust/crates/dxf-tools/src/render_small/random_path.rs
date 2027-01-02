//! Port of `random_2d_path` / `random_3d_path` (`ezdxf.render.curves`),
//! driven by a seeded CPython-compatible MT19937.

use dxf_math::perlin::snoise2;
use dxf_math::pyrandom::Mt19937;

pub struct PyRandom(Mt19937);

impl PyRandom {
    pub fn seed(seed: u128) -> Self {
        let bits = 128 - seed.leading_zeros();
        PyRandom(Mt19937::seed_int(seed, bits))
    }

    /// `random.random()`: 53-bit float from two 32-bit words.
    pub fn random(&mut self) -> f64 {
        let a = (self.0.genrand_u32() >> 5) as f64;
        let b = (self.0.genrand_u32() >> 6) as f64;
        (a * 67108864.0 + b) * (1.0 / 9007199254740992.0)
    }
}

fn rnd(rng: &mut PyRandom, max_value: f64) -> f64 {
    max_value / 2.0 - rng.random() * max_value
}

fn rnd_perlin(max_value: f64, x: f64, y: f64) -> Result<f64, &'static str> {
    Ok(max_value / 2.0 - snoise2(x, y)? * max_value)
}

pub fn random_2d_path(
    rng: &mut PyRandom,
    steps: i64,
    max_step_size: f64,
    max_heading: f64,
    retarget: i64,
) -> Result<Vec<(f64, f64)>, &'static str> {
    if steps > 0 && retarget == 0 {
        return Err("ZeroDivisionError");
    }
    let max_ = max_step_size * steps as f64;
    let mut walker = (0.0, 0.0);
    let mut target = {
        let x = rnd(rng, max_);
        (x, rnd(rng, max_))
    };
    let mut out = vec![];
    for i in 0..steps {
        if i % retarget == 0 {
            let x = rnd(rng, max_);
            let y = rnd(rng, max_);
            target = (target.0 + x, target.1 + y);
        }
        let angle = (target.1 - walker.1).atan2(target.0 - walker.0);
        let heading = angle + rnd_perlin(max_heading, walker.0, walker.1)?;
        let length = max_step_size * rng.random();
        walker = (walker.0 + heading.cos() * length, walker.1 + heading.sin() * length);
        out.push(walker);
    }
    Ok(out)
}

pub fn random_3d_path(
    rng: &mut PyRandom,
    steps: i64,
    max_step_size: f64,
    max_heading: f64,
    max_pitch: f64,
    retarget: i64,
) -> Result<Vec<(f64, f64, f64)>, &'static str> {
    if steps > 0 && retarget == 0 {
        return Err("ZeroDivisionError");
    }
    let max_ = max_step_size * steps as f64;
    let next_target = |rng: &mut PyRandom| {
        let x = rnd(rng, max_);
        let y = rnd(rng, max_);
        (x, y, rnd(rng, max_))
    };
    let mut walker = (0.0, 0.0, 0.0);
    let mut target = next_target(rng);
    let mut out = vec![];
    for i in 0..steps {
        if i % retarget == 0 {
            let t = next_target(rng);
            target = (target.0 + t.0, target.1 + t.1, target.2 + t.2);
        }
        let angle = (target.1 - walker.1).atan2(target.0 - walker.0);
        let length = max_step_size * rng.random();
        let heading = angle + rnd_perlin(max_heading, walker.0, walker.1)?;
        let step = (heading.cos() * length, heading.sin() * length, 0.0);
        let pitch = rnd_perlin(max_pitch, walker.0, walker.1)?;
        let (sin_a, cos_a) = pitch.sin_cos();
        // x_rotate: m5=cos, m6=sin, m9=-sin, m10=cos, rest identity.
        let (x, y, z) = step;
        let tx = x * 1.0 + y * 0.0 + z * 0.0 + 0.0;
        let ty = x * 0.0 + y * cos_a + z * -sin_a + 0.0;
        let tz = x * 0.0 + y * sin_a + z * cos_a + 0.0;
        walker = (walker.0 + tx, walker.1 + ty, walker.2 + tz);
        out.push(walker);
    }
    Ok(out)
}
