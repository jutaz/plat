//! Port of the layout-free part of `ezdxf.revcloud`: `points()`.

pub const REQUIRED_BULGE: f64 = 0.520_567_050_552;

type V = (f64, f64);

/// Stable 2D hypot matching `ezdxf.math._vector._hypot2`.
fn hypot2(x: f64, y: f64) -> f64 {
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

fn isclose(a: f64, b: f64) -> bool {
    let diff = (b - a).abs();
    diff <= (1e-9 * b).abs() || diff <= (1e-9 * a).abs() || diff <= 1e-12
}

fn to_vec2_list(vertices: &[V]) -> Result<Vec<V>, &'static str> {
    let mut v = vertices.to_vec();
    if v.len() < 3 {
        return Err("ValueError");
    }
    if !(isclose(v[0].0, v[v.len() - 1].0) && isclose(v[0].1, v[v.len() - 1].1)) {
        v.push(v[0]);
    }
    if v.len() < 4 {
        return Err("ValueError");
    }
    Ok(v)
}

pub fn points(
    vertices: &[V],
    segment_length: f64,
    bulge: f64,
    start_width: f64,
    end_width: f64,
) -> Result<Vec<[f64; 5]>, &'static str> {
    if segment_length < 1e-6 {
        return Err("ValueError");
    }
    let v = to_vec2_list(vertices)?;
    let mut out = Vec::new();
    for w in v.windows(2) {
        let (mut s, e) = (w[0], w[1]);
        out.push([s.0, s.1, start_width, end_width, bulge]);
        let diff = (e.0 - s.0, e.1 - s.1);
        let length = hypot2(diff.0, diff.1);
        if length <= segment_length {
            continue;
        }
        let count_f = (length / segment_length).ceil();
        if !count_f.is_finite() {
            return Err(if count_f.is_nan() {
                "ValueError"
            } else {
                "OverflowError"
            });
        }
        let count = count_f as i64;
        let seg = length / count as f64;
        let factor = seg / hypot2(diff.0, diff.1);
        let offset = (diff.0 * factor, diff.1 * factor);
        for _ in 0..count - 1 {
            s = (s.0 + offset.0, s.1 + offset.1);
            out.push([s.0, s.1, start_width, end_width, bulge]);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_uses_stable_hypot_like_python() {
        // revcloud_points:47 from misc_tools parity (first divergence was at index 31
        // when using f64::hypot instead of ezdxf's stable _hypot2).
        let pts = vec![
            (40.526_572_906_080_83, 35.084_720_759_660_24),
            (11.729_524_881_462_837, 16.208_188_047_428_067),
            (41.751_448_314_665_45, 7.770_270_359_739_541),
            (34.703_501_064_513_22, -18.349_999_194_843_203),
            (46.925_344_227_498_13, -16.061_570_348_335_927),
        ];
        let out =
            points(&pts, 2.398_328_325_224_466_7, REQUIRED_BULGE, 0.0, 0.0).unwrap();
        assert_eq!(out.len(), 69);
        // Python/ezdxf value (stable hypot), not f64::hypot rounding.
        assert_eq!(out[31][0], 40.576_790_439_640_08);
        assert_eq!(out[31][1], 3.416_892_100_642_417_8);
    }

    #[test]
    fn points_rejects_invalid_inputs() {
        assert!(points(&[], 0.1, REQUIRED_BULGE, 0.0, 0.0).is_err());
        assert!(points(&[(0.0, 0.0), (1.0, 0.0), (0.0, 0.0)], 0.1, REQUIRED_BULGE, 0.0, 0.0).is_err());
        assert!(points(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)], 0.0, REQUIRED_BULGE, 0.0, 0.0).is_err());
    }
}
