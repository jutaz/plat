//! Port of the layout-free part of `ezdxf.revcloud`: `points()`.

pub const REQUIRED_BULGE: f64 = 0.520567050552;

type V = (f64, f64);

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
        let length = diff.0.hypot(diff.1);
        if length <= segment_length {
            continue;
        }
        let count = (length / segment_length).ceil() as i64;
        let seg = length / count as f64;
        let factor = seg / diff.0.hypot(diff.1);
        let offset = (diff.0 * factor, diff.1 * factor);
        for _ in 0..count - 1 {
            s = (s.0 + offset.0, s.1 + offset.1);
            out.push([s.0, s.1, start_width, end_width, bulge]);
        }
    }
    Ok(out)
}
