//! Port of `LineTypeRenderer`; numerics follow the Python `_LineTypeRenderer`
//! (`ezdxf.render._linetypes`).

use dxf_math::Vec3;

const ABS_TOL: f64 = 1e-12;
const REL_TOL: f64 = 1e-9;
const MAX_DASH_PIECES: f64 = 100_000.0;

pub type Segment = (Vec3, Vec3);

pub struct LineTypeRenderer {
    dashes: Vec<f64>,
    pub is_solid: bool,
    dash_count: usize,
    cycle_length: f64,
    is_dash: bool,
    current_dash: usize,
    current_dash_length: f64,
}

impl LineTypeRenderer {
    pub fn new(dashes: &[f64]) -> Result<Self, &'static str> {
        let pattern = normalize_dashes(dashes)?;
        let dash_count = pattern.len();
        let mut cycle_length = 0.0;
        for dash in &pattern {
            cycle_length += *dash;
        }
        let mut r = LineTypeRenderer {
            dashes: pattern,
            is_solid: true,
            dash_count,
            cycle_length,
            is_dash: false,
            current_dash: 0,
            current_dash_length: 0.0,
        };
        if r.dash_count > 1 {
            r.is_solid = false;
            r.current_dash_length = r.dashes[0];
            r.is_dash = true;
        }
        Ok(r)
    }

    pub fn line_segment(&mut self, start: Vec3, end: Vec3) -> Result<Vec<Segment>, &'static str> {
        validate_finite(start)?;
        validate_finite(end)?;
        if self.is_solid || start.isclose(end, REL_TOL, ABS_TOL) {
            return Ok(vec![(start, end)]);
        }

        let segment_vec = end.sub(start);
        let segment_length = segment_vec.magnitude();
        if !segment_length.is_finite() {
            return Err("ValueError");
        }
        if segment_length == 0.0 {
            return Ok(vec![(start, end)]);
        }
        validate_piece_count(segment_length, self.cycle_length, self.dash_count)?;

        let segment_dir = segment_vec.mul(1.0 / segment_length);
        let mut out = Vec::new();
        let mut s = start;
        for (is_dash, dash_length) in self.render_dashes(segment_length)? {
            let e = s.add(segment_dir.mul(dash_length));
            if is_dash {
                out.push((s, e));
            }
            s = e;
        }
        Ok(out)
    }

    pub fn line_segments(&mut self, vertices: &[Vec3]) -> Result<Vec<Segment>, &'static str> {
        let mut out = Vec::new();
        let mut last: Option<Vec3> = None;
        for vertex in vertices {
            if let Some(prev) = last {
                let segs = self.line_segment(prev, *vertex)?;
                out.extend(segs);
            }
            last = Some(*vertex);
        }
        Ok(out)
    }

    fn render_dashes(&mut self, length: f64) -> Result<Vec<(bool, f64)>, &'static str> {
        if !length.is_finite() || length < 0.0 {
            return Err("ValueError");
        }
        let mut out = Vec::new();
        let mut remaining = length;
        while remaining > 0.0 {
            let dash_length = self.current_dash_length;
            if remaining <= dash_length {
                self.current_dash_length -= remaining;
                let is_dash = self.is_dash;
                if self.current_dash_length < ABS_TOL {
                    self.cycle_dashes();
                }
                out.push((is_dash, remaining));
                remaining = 0.0;
            } else {
                self.current_dash_length = 0.0;
                let is_dash = self.is_dash;
                self.cycle_dashes();
                let piece = dash_length;
                remaining -= dash_length;
                out.push((is_dash, piece));
            }
        }
        Ok(out)
    }

    fn cycle_dashes(&mut self) {
        if self.dash_count == 0 {
            return;
        }
        self.current_dash += 1;
        if self.current_dash >= self.dash_count {
            self.current_dash = 0;
        }
        self.current_dash_length = self.dashes[self.current_dash];
        self.is_dash = !self.is_dash;
    }
}

fn normalize_dashes(dashes: &[f64]) -> Result<Vec<f64>, &'static str> {
    let mut normalized: Vec<f64> = Vec::with_capacity(dashes.len());
    for value in dashes {
        let mut dash = *value;
        if !dash.is_finite() {
            return Err("ValueError");
        }
        if dash < 0.0 {
            return Err("ValueError");
        }
        if dash < ABS_TOL {
            dash = 0.0;
        }
        normalized.push(dash);
    }

    if normalized.len() > 1 {
        if normalized.len() % 2 != 0 {
            normalized.push(0.0);
        }
        let mut has_non_zero = false;
        for dash in &normalized {
            if *dash != 0.0 {
                has_non_zero = true;
                break;
            }
        }
        if !has_non_zero {
            return Err("ValueError");
        }
    }
    Ok(normalized)
}

fn validate_finite(vector: Vec3) -> Result<(), &'static str> {
    if !vector.x.is_finite() || !vector.y.is_finite() || !vector.z.is_finite() {
        return Err("ValueError");
    }
    Ok(())
}

fn validate_piece_count(
    segment_length: f64,
    cycle_length: f64,
    dash_count: usize,
) -> Result<(), &'static str> {
    let estimated_pieces = if !cycle_length.is_finite() {
        2.0 * dash_count as f64
    } else if cycle_length <= 0.0 {
        return Err("ValueError");
    } else {
        (segment_length / cycle_length + 2.0) * dash_count as f64
    };
    if estimated_pieces > MAX_DASH_PIECES {
        return Err("ValueError");
    }
    Ok(())
}
