use dxf_math::Vec2;

pub fn v2(x: f64, y: f64) -> Vec2 {
    Vec2::from_xy(x, y)
}

/// Cython `Vec2.isclose` defaults (rel 1e-9, abs 1e-12).
pub fn v2_isclose(a: Vec2, b: Vec2) -> bool {
    fn close(a: f64, b: f64) -> bool {
        let diff = (b - a).abs();
        diff <= (1e-9 * b).abs() || diff <= (1e-9 * a).abs() || diff <= 1e-12
    }
    close(a.x, b.x) && close(a.y, b.y)
}

const RAD2DEG: f64 = 180.0 / std::f64::consts::PI;
const DEG2RAD: f64 = std::f64::consts::PI / 180.0;

pub fn angle_deg(v: Vec2) -> f64 {
    v.y.atan2(v.x) * RAD2DEG
}

pub fn from_deg_angle(angle: f64, length: f64) -> Vec2 {
    let a = angle * DEG2RAD;
    v2(a.cos() * length, a.sin() * length)
}

#[derive(Debug, Clone)]
pub struct Page {
    pub size_x: i64,
    pub size_y: i64,
    pub p1: Vec2,
    pub p2: Vec2,
    pub user_scaling: bool,
    pub user_scale_x: f64,
    pub user_scale_y: f64,
    pub user_origin: Vec2,
}

fn math_isclose_1(a: f64) -> bool {
    // math.isclose(a, 1.0) with rel_tol 1e-9
    (a - 1.0).abs() <= 1e-9 * 1.0f64.max(a.abs()).max(0.0) || a == 1.0
}

impl Page {
    pub fn new(size_x: i64, size_y: i64) -> Page {
        Page {
            size_x,
            size_y,
            p1: v2(0.0, 0.0),
            p2: v2(size_x as f64, size_y as f64),
            user_scaling: false,
            user_scale_x: 1.0,
            user_scale_y: 1.0,
            user_origin: v2(0.0, 0.0),
        }
    }

    pub fn set_scaling_points(&mut self, p1: Vec2, p2: Vec2) {
        self.reset_scaling();
        self.p1 = p1;
        self.p2 = p2;
    }

    pub fn apply_scaling_factors(&mut self, sx: f64, sy: f64) {
        self.set_ucs(self.user_origin, self.user_scale_x * sx, self.user_scale_y * sy);
    }

    pub fn set_scaling_points_relative_1(&mut self, xp1: f64, yp1: f64) {
        let size = self.p2.sub(self.p1);
        let p1 = v2(self.size_x as f64 * xp1, self.size_y as f64 * yp1);
        self.set_scaling_points(p1, p1.add(size));
    }

    pub fn set_scaling_points_relative_2(&mut self, xp1: f64, yp1: f64, xp2: f64, yp2: f64) {
        let p1 = v2(self.size_x as f64 * xp1, self.size_y as f64 * yp1);
        let p2 = v2(self.size_x as f64 * xp2, self.size_y as f64 * yp2);
        self.set_scaling_points(p1, p2);
    }

    pub fn reset_scaling(&mut self) {
        self.p1 = v2(0.0, 0.0);
        self.p2 = v2(self.size_x as f64, self.size_y as f64);
        self.set_ucs(v2(0.0, 0.0), 1.0, 1.0);
    }

    pub fn set_isotropic_scaling(&mut self, x_min: f64, x_max: f64, y_min: f64, y_max: f64, left: f64, bottom: f64) {
        let size = self.p2.sub(self.p1);
        let delta_x = x_max - x_min;
        let delta_y = y_max - y_min;
        let mut scale_x = 1.0;
        if delta_x.abs() > 1e-9 {
            scale_x = size.x / delta_x;
        }
        let mut scale_y = 1.0;
        if delta_y.abs() > 1e-9 {
            scale_y = size.y / delta_y;
        }
        let scale = if scale_y.abs() < scale_x.abs() { scale_y.abs() } else { scale_x.abs() };
        let scale_x = scale.copysign(scale_x);
        let scale_y = scale.copysign(scale_y);
        let offset_x = (size.x - delta_x * scale_x) * left;
        let offset_y = (size.y - delta_y * scale_y) * bottom;
        let origin_x = self.p1.x + offset_x - x_min * scale_x;
        let origin_y = self.p1.y + offset_y - y_min * scale_y;
        self.set_ucs(v2(origin_x, origin_y), scale_x, scale_y);
    }

    pub fn set_anisotropic_scaling(&mut self, x_min: f64, x_max: f64, y_min: f64, y_max: f64) {
        let size = self.p2.sub(self.p1);
        let delta_x = x_max - x_min;
        let delta_y = y_max - y_min;
        let mut scale_x = 1.0;
        if delta_x.abs() > 1e-9 {
            scale_x = size.x / delta_x;
        }
        let mut scale_y = 1.0;
        if delta_y.abs() > 1e-9 {
            scale_y = size.y / delta_y;
        }
        let origin_x = self.p1.x - x_min * scale_x;
        let origin_y = self.p1.y - y_min * scale_y;
        self.set_ucs(v2(origin_x, origin_y), scale_x, scale_y);
    }

    pub fn set_ucs(&mut self, origin: Vec2, sx: f64, sy: f64) {
        self.user_origin = origin;
        self.user_scale_x = sx;
        self.user_scale_y = sy;
        if self.user_scale_x.abs() < 1e-6 {
            self.user_scale_x = 1.0;
        }
        if self.user_scale_y.abs() < 1e-6 {
            self.user_scale_y = 1.0;
        }
        self.user_scaling = !(crate::pynum::math_isclose(self.user_scale_x, 1.0)
            && crate::pynum::math_isclose(self.user_scale_y, 1.0));
        let _ = math_isclose_1;
    }

    pub fn page_point(&self, x: f64, y: f64) -> Vec2 {
        self.page_vector(x, y).add(self.user_origin)
    }

    pub fn page_vector(&self, x: f64, y: f64) -> Vec2 {
        if self.user_scaling {
            return v2(self.user_scale_x * x, self.user_scale_y * y);
        }
        v2(x, y)
    }

    pub fn page_points(&self, points: &[Vec2]) -> Vec<Vec2> {
        points.iter().map(|p| self.page_point(p.x, p.y)).collect()
    }

    pub fn scale_length(&self, length: f64) -> (f64, f64) {
        (length * self.user_scale_x, length * self.user_scale_y)
    }
}
