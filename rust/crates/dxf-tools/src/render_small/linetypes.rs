//! Port of `LineTypeRenderer`; numerics follow the Cython `_LineTypeRenderer`
//! (`ezdxf.acc.linetypes`), which is what the oracle runs.

use dxf_math::Vec3;

const ABS_TOL: f64 = 1e-12;
const REL_TOL: f64 = 1e-9;

pub type Segment = (Vec3, Vec3);

pub struct LineTypeRenderer {
    dashes: Vec<f64>,
    pub is_solid: bool,
    is_dash: bool,
    current_dash: usize,
    current_dash_length: f64,
}

impl LineTypeRenderer {
    pub fn new(dashes: &[f64]) -> Self {
        let mut r = LineTypeRenderer {
            dashes: dashes.to_vec(),
            is_solid: true,
            is_dash: false,
            current_dash: 0,
            current_dash_length: 0.0,
        };
        if dashes.len() > 1 {
            r.is_solid = false;
            r.current_dash_length = dashes[0];
            r.is_dash = true;
        }
        r
    }

    pub fn line_segment(&mut self, start: Vec3, end: Vec3) -> Vec<Segment> {
        if self.is_solid || start.isclose(end, REL_TOL, ABS_TOL) {
            return vec![(start, end)];
        }
        let segment_vec = end.sub(start);
        let segment_length = segment_vec.magnitude();
        let segment_dir = segment_vec.mul(1.0 / segment_length);
        let mut dashes = vec![];
        self.render_dashes(segment_length, &mut dashes);
        let mut s = start;
        let mut out = vec![];
        for d in dashes {
            let e = s.add(segment_dir.mul(d.abs()));
            if d > 0.0 {
                out.push((s, e));
            }
            s = e;
        }
        out
    }

    pub fn line_segments(&mut self, vertices: &[Vec3]) -> Vec<Segment> {
        let mut out = vec![];
        for w in vertices.windows(2) {
            out.extend(self.line_segment(w[0], w[1]));
        }
        out
    }

    fn render_dashes(&mut self, mut length: f64, dashes: &mut Vec<f64>) {
        if length <= self.current_dash_length {
            self.current_dash_length -= length;
            dashes.push(if self.is_dash { length } else { -length });
            if self.current_dash_length < ABS_TOL {
                self.cycle_dashes();
            }
            return;
        }
        while length > self.current_dash_length {
            length -= self.current_dash_length;
            let l = self.current_dash_length;
            self.render_dashes(l, dashes);
        }
        if length > 0.0 {
            self.render_dashes(length, dashes);
        }
    }

    fn cycle_dashes(&mut self) {
        self.current_dash = (self.current_dash + 1) % self.dashes.len();
        self.current_dash_length = self.dashes[self.current_dash];
        self.is_dash = !self.is_dash;
    }
}
