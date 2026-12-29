use dxf_math::constructions::Circle;
use dxf_math::{Matrix44, Vec2, Vec3};
use dxf_path::Path;

use super::page::{angle_deg, from_deg_angle, v2, v2_isclose, Page};
use super::properties::{Properties, Rgb};
use crate::pynum::{math_isclose, py_fmod, py_round, PyErr};

#[derive(Debug, Clone)]
pub enum Record {
    Polyline(Vec<Vec2>),
    Paths { filled: bool, paths: Vec<Path> },
}

pub fn vec3(v: Vec2) -> Vec3 {
    Vec3::from_xyz(v.x, v.y, 0.0)
}

fn v3_isclose(a: Vec3, b: Vec3) -> bool {
    a.isclose(b, 1e-9, 1e-12)
}

#[derive(Debug, Clone)]
pub struct PolygonBuffer {
    pub path: Path,
    pub start_new_sub_polygon: bool,
}

impl PolygonBuffer {
    pub fn new() -> Self {
        PolygonBuffer { path: Path::default(), start_new_sub_polygon: false }
    }

    fn draw_polyline(&mut self, points: &[Vec2]) -> Result<(), PyErr> {
        if points.is_empty() {
            return Ok(());
        }
        let mut index = 0;
        if self.start_new_sub_polygon {
            self.start_new_sub_polygon = false;
            let count = points.len();
            while v3_isclose(self.path.end(), vec3(points[index])) {
                index += 1;
                if index == count {
                    return Ok(());
                }
            }
            self.path.move_to(vec3(points[index]))?;
        }
        for p in &points[index + 1..] {
            self.path.line_to(vec3(*p))?;
        }
        Ok(())
    }

    fn draw_paths(&mut self, paths: &[Path], filled: bool) -> Result<(), PyErr> {
        if filled {
            return Err("NotImplementedError");
        }
        for p in paths {
            if p.len() == 0 {
                continue;
            }
            if self.start_new_sub_polygon {
                self.start_new_sub_polygon = false;
                self.path.move_to(p.start())?;
            }
            self.path.append_path(p)?;
        }
        Ok(())
    }

    fn get_paths(&self) -> Vec<Path> {
        self.path.sub_paths()
    }

    fn close_path(&mut self) -> Result<(), PyErr> {
        if self.path.len() != 0 {
            self.path.close_sub_path()?;
            self.start_new_sub_polygon = true;
        }
        Ok(())
    }

    fn reset(&mut self, location: Vec2) -> Result<(), PyErr> {
        self.path = Path::new(vec3(location))?;
        self.start_new_sub_polygon = false;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Plotter {
    pub output: Vec<Record>,
    pub polygon_buffer: PolygonBuffer,
    pub backend_is_polygon: bool,
    pub page: Page,
    pub properties: Properties,
    pub is_pen_down: bool,
    pub is_absolute_mode: bool,
    pub is_polygon_mode: bool,
    pub has_merge_control: bool,
    pub user_location: Vec2,
    pen_state_stack: Vec<bool>,
}

impl Default for Plotter {
    fn default() -> Self {
        Plotter::new()
    }
}

impl Plotter {
    pub fn new() -> Plotter {
        Plotter {
            output: vec![],
            polygon_buffer: PolygonBuffer::new(),
            backend_is_polygon: false,
            page: Page::new(1189, 841),
            properties: Properties::new(),
            is_pen_down: false,
            is_absolute_mode: true,
            is_polygon_mode: false,
            has_merge_control: false,
            user_location: v2(0.0, 0.0),
            pen_state_stack: vec![],
        }
    }

    fn backend_polyline(&mut self, points: Vec<Vec2>) -> Result<(), PyErr> {
        if self.backend_is_polygon {
            self.polygon_buffer.draw_polyline(&points)?;
        } else {
            self.output.push(Record::Polyline(points));
        }
        Ok(())
    }

    fn backend_paths(&mut self, paths: Vec<Path>, filled: bool) -> Result<(), PyErr> {
        if self.backend_is_polygon {
            return self.polygon_buffer.draw_paths(&paths, filled);
        }
        self.output.push(Record::Paths { filled, paths });
        Ok(())
    }

    pub fn page_location(&self) -> Vec2 {
        self.page.page_point(self.user_location.x, self.user_location.y)
    }

    pub fn setup_page(&mut self, size_x: i64, size_y: i64) {
        self.page = Page::new(size_x, size_y);
    }

    pub fn set_point_factor(&mut self, origin: Vec2, sx: f64, sy: f64) {
        self.page.set_ucs(origin, sx, sy);
    }

    pub fn pen_up(&mut self) {
        self.is_pen_down = false;
    }

    pub fn pen_down(&mut self) {
        self.is_pen_down = true;
    }

    pub fn push_pen_state(&mut self) {
        self.pen_state_stack.push(self.is_pen_down);
    }

    pub fn pop_pen_state(&mut self) {
        if let Some(s) = self.pen_state_stack.pop() {
            self.is_pen_down = s;
        }
    }

    pub fn move_to(&mut self, location: Vec2) {
        if self.is_absolute_mode {
            self.move_to_abs(location);
        } else {
            self.move_to_rel(location);
        }
    }

    pub fn move_to_abs(&mut self, l: Vec2) {
        self.user_location = l;
    }

    pub fn move_to_rel(&mut self, l: Vec2) {
        self.user_location = self.user_location.add(l);
    }

    pub fn set_fill_type(&mut self, fill_type: i64, mut spacing: f64, angle: f64) {
        if fill_type == 3 || fill_type == 4 {
            let (a, b) = self.page.scale_length(spacing);
            spacing = if b > a { b } else { a };
        }
        self.properties.set_fill_type(fill_type, spacing, angle);
    }

    pub fn set_pen_color(&mut self, index: i64, c: Rgb) {
        self.properties.set_pen_color(index, c);
    }

    pub fn enter_polygon_mode(&mut self, status: i64) -> Result<(), PyErr> {
        self.is_polygon_mode = true;
        self.backend_is_polygon = true;
        if status == 0 {
            let loc = self.page_location();
            self.polygon_buffer.reset(loc)?;
        } else if status == 1 {
            self.polygon_buffer.close_path()?;
        }
        Ok(())
    }

    pub fn exit_polygon_mode(&mut self) -> Result<(), PyErr> {
        self.is_polygon_mode = false;
        self.polygon_buffer.close_path()?;
        self.backend_is_polygon = false;
        Ok(())
    }

    pub fn fill_polygon(&mut self, fill_method: i64) -> Result<(), PyErr> {
        self.properties.set_fill_method(fill_method)?;
        let paths = self.polygon_buffer.get_paths();
        self.backend_paths(paths, true)
    }

    pub fn edge_polygon(&mut self) -> Result<(), PyErr> {
        let paths = self.polygon_buffer.get_paths();
        self.backend_paths(paths, false)
    }

    pub fn plot_polyline(&mut self, points: &[Vec2]) -> Result<(), PyErr> {
        if points.is_empty() {
            return Ok(());
        }
        if self.is_absolute_mode {
            self.plot_abs_polyline(points)?;
        } else {
            self.plot_rel_polyline(points)?;
        }
        Ok(())
    }

    pub fn plot_abs_polyline(&mut self, points: &[Vec2]) -> Result<(), PyErr> {
        if points.is_empty() {
            return Ok(());
        }
        let current = self.page_location();
        self.move_to_abs(points[points.len() - 1]);
        if self.is_pen_down {
            let mut pts = self.page.page_points(points);
            pts.insert(0, current);
            self.backend_polyline(pts)?;
        }
        Ok(())
    }

    pub fn plot_rel_polyline(&mut self, points: &[Vec2]) -> Result<(), PyErr> {
        if points.is_empty() {
            return Ok(());
        }
        let mut cur = self.user_location;
        let mut abs = vec![];
        for p in points {
            cur = cur.add(*p);
            abs.push(cur);
        }
        self.plot_abs_polyline(&abs)
    }

    pub fn plot_abs_circle(&mut self, radius: f64, chord_angle: f64) -> Result<(), PyErr> {
        if self.is_pen_down {
            let center = self.user_location;
            let mut vertices = vec![];
            for a in arc_angles(0.0, 360.0, chord_angle)? {
                vertices.push(center.add(from_deg_angle(a, radius)));
            }
            self.backend_polyline(vertices)?;
        }
        Ok(())
    }

    pub fn plot_abs_arc(&mut self, center: Vec2, sweep_angle: f64, chord_angle: f64) -> Result<(), PyErr> {
        let start_point = self.user_location;
        let radius_vec = start_point.sub(center);
        let radius = radius_vec.x.hypot(radius_vec.y);
        let start_angle = angle_deg(radius_vec);
        let end_angle = start_angle + sweep_angle;
        let end_point = center.add(from_deg_angle(end_angle, radius));
        self.move_to_abs(end_point);
        if self.is_pen_down {
            let mut vertices = vec![];
            for a in arc_angles(start_angle, sweep_angle, chord_angle)? {
                vertices.push(center.add(from_deg_angle(a, radius)));
            }
            self.backend_polyline(vertices)?;
        }
        Ok(())
    }

    pub fn plot_rel_arc(&mut self, center_rel: Vec2, sweep: f64, chord: f64) -> Result<(), PyErr> {
        let c = center_rel.add(self.user_location);
        self.plot_abs_arc(c, sweep, chord)
    }

    pub fn plot_abs_arc_three_points(&mut self, inter: Vec2, end: Vec2, chord_angle: f64) -> Result<(), PyErr> {
        let start = self.user_location;
        let circle = Circle::from_3p((start.x, start.y), (inter.x, inter.y), (end.x, end.y)).map_err(|e| e.name())?;
        let center = v2(circle.center.0, circle.center.1);
        let start_angle = angle_deg(start.sub(center));
        let end_angle = angle_deg(end.sub(center));
        let inter_angle = angle_deg(inter.sub(center));
        let sweep = sweeping_angle(start_angle, inter_angle, end_angle);
        self.plot_abs_arc(center, sweep, chord_angle)
    }

    pub fn plot_rel_arc_three_points(&mut self, inter: Vec2, end: Vec2, chord_angle: f64) -> Result<(), PyErr> {
        let cur = self.user_location;
        self.plot_abs_arc_three_points(cur.add(inter), cur.add(end), chord_angle)
    }

    pub fn plot_abs_cubic_bezier(&mut self, ctrl1: Vec2, ctrl2: Vec2, end: Vec2) -> Result<(), PyErr> {
        let current = self.page_location();
        self.move_to_abs(end);
        if self.is_pen_down {
            let pts = self.page.page_points(&[ctrl1, ctrl2, end]);
            let mut p = Path::new(vec3(current))?;
            p.curve4_to(vec3(pts[2]), vec3(pts[0]), vec3(pts[1]))?;
            self.backend_paths(vec![p], false)?;
        }
        Ok(())
    }

    pub fn plot_rel_cubic_bezier(&mut self, c1: Vec2, c2: Vec2, end: Vec2) -> Result<(), PyErr> {
        let cur = self.user_location;
        self.plot_abs_cubic_bezier(cur.add(c1), cur.add(c2), cur.add(end))
    }
}

pub fn arc_angles(start: f64, sweep_angle: f64, chord_angle: f64) -> Result<Vec<f64>, PyErr> {
    // min(180.0, max(0.5, chord_angle))
    let m = if chord_angle > 0.5 { chord_angle } else { 0.5 };
    let chord_angle = if m < 180.0 { m } else { 180.0 };
    let count = py_round(sweep_angle / chord_angle)?.abs();
    if count == 0 {
        return Err("ZeroDivisionError");
    }
    let delta = sweep_angle / count as f64;
    Ok((0..=count).map(|i| start + delta * i as f64).collect())
}

pub fn sweeping_angle(start: f64, intermediate: f64, end: f64) -> f64 {
    let start = py_fmod(start, 360.0);
    let intermediate = py_fmod(intermediate, 360.0);
    let end = py_fmod(end, 360.0);
    let angle = end - start;
    let i_to_s = start - intermediate;
    let i_to_e = end - intermediate;
    if math_isclose(i_to_e.abs() + i_to_s.abs(), angle.abs()) {
        angle
    } else if angle < 0.0 {
        360.0 + angle
    } else {
        angle - 360.0
    }
}

pub fn placement_matrix(
    bbox: &dxf_math::bbox::BBox,
    mut sx: f64,
    mut sy: f64,
    rotation: f64,
) -> Result<Matrix44, PyErr> {
    if sx.abs() < 1e-9 {
        sx = 1.0;
    }
    if sy.abs() < 1e-9 {
        sy = 1.0;
    }
    let mut m = Matrix44::scale(sx, Some(sy), Some(1.0));
    if rotation != 0.0 {
        m = m.mul(Matrix44::z_rotate(rotation * (std::f64::consts::PI / 180.0)));
    }
    let verts = bbox.rect_vertices().map_err(|e| e.name())?;
    let a = m.as_array();
    let corners: Vec<[f64; 3]> = verts
        .iter()
        .map(|v| [v[0] * a[0] + v[1] * a[4] + a[12], v[0] * a[1] + v[1] * a[5] + a[13], 0.0])
        .collect();
    let b = dxf_math::bbox::BBox::new(2, &corners);
    let (tx, ty) = (b.min[0], b.min[1]);
    Ok(m.mul(Matrix44::translate(-tx, -ty, 0.0)))
}

pub fn isclose_v2(a: Vec2, b: Vec2) -> bool {
    v2_isclose(a, b)
}
