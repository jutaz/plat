//! ezdxf.path core (Path, commands, shapes, nesting, tools; no entity conversion)

use dxf_math::bbox::BBox;
use dxf_math::bezier::Bezier;
use dxf_math::construct::has_clockwise_orientation;
use dxf_math::construct2d::MathError;
use dxf_math::constructions::GeoError;
use dxf_math::{Matrix44, Ocs, Vec3};
use serde_json::{json, Value};

pub mod nesting;
pub mod shapes;
pub mod spline;
pub mod tools;
pub mod bevel;
pub mod entity_convert;

/// Python exception class name, as compared across the bridge.
pub type PyErr = &'static str;

pub const LINE_TO: u8 = 1;
pub const CURVE3_TO: u8 = 2;
pub const CURVE4_TO: u8 = 3;
pub const MOVE_TO: u8 = 4;

pub fn geo_err(e: GeoError) -> PyErr {
    e.name()
}

pub(crate) fn math_err(e: MathError) -> PyErr {
    match e {
        MathError::ZeroDivision => "ZeroDivisionError",
        MathError::Value => "ValueError",
        MathError::Intersection => "IntersectionError",
        MathError::Assertion => "AssertionError",
    }
}

fn cmd_size(cmd: u8) -> usize {
    match cmd {
        CURVE3_TO => 2,
        CURVE4_TO => 3,
        _ => 1,
    }
}

pub fn make_vertex_index(commands: &[u8]) -> Vec<usize> {
    let mut start = 1;
    let mut out = Vec::with_capacity(commands.len());
    for &c in commands {
        out.push(start);
        start += cmd_size(c);
    }
    out
}

/// One path element: `pts` holds the vertices in storage order (ctrl..., end).
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub cmd: u8,
    pub pts: Vec<Vec3>,
}

impl Element {
    pub fn end(&self) -> Vec3 {
        *self.pts.last().unwrap()
    }
}

#[derive(Debug, Clone)]
pub struct Path {
    vertices: Vec<Vec3>,
    start_index: Vec<usize>,
    commands: Vec<u8>,
    has_sub_paths: bool,
    user_data: Option<Value>,
}

impl Default for Path {
    fn default() -> Self {
        Path::new_unchecked(Vec3::new())
    }
}

fn check_finite(v: Vec3) -> Result<Vec3, PyErr> {
    if v.x.is_finite() && v.y.is_finite() && v.z.is_finite() { Ok(v) } else { Err("ValueError") }
}

impl Path {
    fn new_unchecked(start: Vec3) -> Path {
        Path { vertices: vec![start], start_index: vec![], commands: vec![], has_sub_paths: false, user_data: None }
    }

    pub fn new(start: Vec3) -> Path {
        Path::new_unchecked(start)
    }

    pub fn try_new(start: Vec3) -> Result<Path, PyErr> {
        Ok(Path::new_unchecked(check_finite(start)?))
    }

    pub fn from_vertices_and_commands(vertices: Vec<Vec3>, commands: Vec<u8>) -> Path {
        if vertices.is_empty() {
            return Path::default();
        }
        let start_index = make_vertex_index(&commands);
        let has_sub_paths = commands.contains(&MOVE_TO);
        Path { vertices, start_index, commands, has_sub_paths, user_data: None }
    }

    pub fn transform(&self, m: &Matrix44) -> Path {
        let mut p = self.clone();
        p.vertices = self
            .vertices
            .iter()
            .map(|v| {
                let r = m.transform(v.x, v.y, v.z);
                Vec3::from_xyz(r[0], r[1], r[2])
            })
            .collect();
        p
    }

    pub fn transform_checked(&self, m: &Matrix44) -> Result<Path, PyErr> {
        if !m.is_finite() {
            return Err("ValueError");
        }
        Ok(self.transform(m))
    }

    /// `Path.user_data`: copied by value here (JSON data cannot alias).
    pub fn user_data(&self) -> Option<&Value> {
        self.user_data.as_ref()
    }

    pub fn set_user_data(&mut self, data: Option<Value>) {
        self.user_data = data;
    }

    pub fn bbox(&self) -> BBox {
        let pts: Vec<[f64; 3]> = self.control_vertices().iter().map(|v| [v.x, v.y, v.z]).collect();
        BBox::new(3, &pts)
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn element(&self, i: usize) -> Element {
        let cmd = self.commands[i];
        let idx = self.start_index[i];
        let n = cmd_size(cmd);
        Element { cmd, pts: self.vertices[idx..idx + n].to_vec() }
    }

    pub fn elements(&self) -> Vec<Element> {
        (0..self.len()).map(|i| self.element(i)).collect()
    }

    pub fn start(&self) -> Vec3 {
        self.vertices[0]
    }

    pub fn set_start(&mut self, location: Vec3) -> Result<(), PyErr> {
        if !self.commands.is_empty() {
            return Err("ValueError");
        }
        self.vertices[0] = check_finite(location)?;
        Ok(())
    }

    pub fn end(&self) -> Vec3 {
        *self.vertices.last().unwrap()
    }

    pub fn control_vertices(&self) -> Vec<Vec3> {
        if self.commands.is_empty() {
            return vec![];
        }
        self.vertices.clone()
    }

    pub fn command_codes(&self) -> Vec<u8> {
        self.commands.clone()
    }

    pub fn is_closed(&self) -> bool {
        self.vertices.len() > 1 && self.vertices[0].distance(*self.vertices.last().unwrap()) <= 1e-12
    }

    pub fn has_lines(&self) -> bool {
        self.commands.contains(&LINE_TO)
    }

    pub fn has_curves(&self) -> bool {
        self.commands.contains(&CURVE3_TO) || self.commands.contains(&CURVE4_TO)
    }

    pub fn has_sub_paths(&self) -> bool {
        self.has_sub_paths
    }

    pub fn has_clockwise_orientation(&self) -> Result<bool, PyErr> {
        if self.has_sub_paths {
            return Err("TypeError");
        }
        let v: Vec<(f64, f64)> = self.vertices.iter().map(|p| (p.x, p.y)).collect();
        has_clockwise_orientation(&v).map_err(math_err)
    }

    pub fn append_element(&mut self, e: &Element) -> Result<(), PyErr> {
        match e.cmd {
            LINE_TO => self.line_to(e.pts[0])?,
            MOVE_TO => self.move_to(e.pts[0])?,
            CURVE3_TO => self.curve3_to(e.pts[1], e.pts[0])?,
            CURVE4_TO => self.curve4_to(e.pts[2], e.pts[0], e.pts[1])?,
            _ => return Err("ValueError"),
        }
        Ok(())
    }

    pub fn line_to(&mut self, location: Vec3) -> Result<(), PyErr> {
        let location = check_finite(location)?;
        self.commands.push(LINE_TO);
        self.start_index.push(self.vertices.len());
        self.vertices.push(location);
        Ok(())
    }

    pub fn move_to(&mut self, location: Vec3) -> Result<(), PyErr> {
        let location = check_finite(location)?;
        if self.commands.is_empty() {
            self.vertices[0] = location;
            return Ok(());
        }
        self.has_sub_paths = true;
        if *self.commands.last().unwrap() == MOVE_TO {
            self.commands.pop();
            self.vertices.pop();
            self.start_index.pop();
        }
        self.commands.push(MOVE_TO);
        self.start_index.push(self.vertices.len());
        self.vertices.push(location);
        Ok(())
    }

    pub fn curve3_to(&mut self, location: Vec3, ctrl: Vec3) -> Result<(), PyErr> {
        let location = check_finite(location)?;
        let ctrl = check_finite(ctrl)?;
        self.commands.push(CURVE3_TO);
        self.start_index.push(self.vertices.len());
        self.vertices.push(ctrl);
        self.vertices.push(location);
        Ok(())
    }

    pub fn curve4_to(&mut self, location: Vec3, ctrl1: Vec3, ctrl2: Vec3) -> Result<(), PyErr> {
        let location = check_finite(location)?;
        let ctrl1 = check_finite(ctrl1)?;
        let ctrl2 = check_finite(ctrl2)?;
        self.commands.push(CURVE4_TO);
        self.start_index.push(self.vertices.len());
        self.vertices.push(ctrl1);
        self.vertices.push(ctrl2);
        self.vertices.push(location);
        Ok(())
    }

    pub fn close(&mut self) {
        if !self.is_closed() {
            let _ = self.line_to(self.start());
        }
    }

    pub fn close_sub_path(&mut self) {
        if !self.has_sub_paths {
            self.close();
            return;
        }
        let start_point = self.start_of_last_sub_path().expect("internal error: required MOVE_TO command not found");
        if self.end().distance(start_point) > 1e-12 {
            let _ = self.line_to(start_point);
        }
    }

    fn start_of_last_sub_path(&self) -> Option<Vec3> {
        let mut index = self.commands.len() as isize - 1;
        while index > 0 {
            if self.commands[index as usize] == MOVE_TO {
                return Some(self.vertices[self.start_index[index as usize]]);
            }
            index -= 1;
        }
        None
    }

    pub fn reversed(&self) -> Path {
        let mut p = self.clone();
        if p.commands.is_empty() {
            return p;
        }
        if *p.commands.last().unwrap() == MOVE_TO {
            p.commands.pop();
            p.vertices.pop();
            p.start_index.pop();
            p.has_sub_paths = p.commands.contains(&MOVE_TO);
        }
        p.commands.reverse();
        p.vertices.reverse();
        p.start_index = make_vertex_index(&p.commands);
        p
    }

    pub fn clockwise(&self) -> Result<Path, PyErr> {
        Ok(if self.has_clockwise_orientation()? { self.clone() } else { self.reversed() })
    }

    pub fn counter_clockwise(&self) -> Result<Path, PyErr> {
        Ok(if self.has_clockwise_orientation()? { self.reversed() } else { self.clone() })
    }

    pub fn approximate(&self, segments: i64) -> Result<Vec<Vec3>, PyErr> {
        if segments < 1 || segments > 1_000_000 {
            return Err("ValueError");
        }
        self.approx(|b| b.approximate(segments))
    }

    pub fn flattening(&self, distance: f64, segments: i64) -> Result<Vec<Vec3>, PyErr> {
        if !distance.is_finite() || distance <= 0.0 {
            return Err("ValueError");
        }
        if segments < 1 || segments > 1_000_000 {
            return Err("ValueError");
        }
        self.approx(|b| b.flattening(distance, segments))
    }

    fn approx(&self, curve: impl Fn(&Bezier) -> Result<Vec<Vec3>, GeoError>) -> Result<Vec<Vec3>, PyErr> {
        if self.commands.is_empty() {
            return Ok(vec![]);
        }
        let mut start = self.vertices[0];
        let mut out = vec![start];
        for (&si, &cmd) in self.start_index.iter().zip(&self.commands) {
            let end;
            match cmd {
                LINE_TO | MOVE_TO => {
                    end = self.vertices[si];
                    out.push(end);
                }
                CURVE3_TO | CURVE4_TO => {
                    let n = cmd_size(cmd);
                    end = self.vertices[si + n - 1];
                    let mut cps = vec![Vec3::new()];
                    for k in 0..(n - 1) {
                        cps.push(self.vertices[si + k] - start);
                    }
                    cps.push(end - start);
                    let b = Bezier::new(&cps, n + 1).map_err(geo_err)?;
                    let pts = curve(&b).map_err(geo_err)?;
                    let mut prev: Option<Vec3> = None;
                    for p in pts.into_iter().skip(1) {
                        if let Some(q) = prev {
                            out.push(q + start);
                        }
                        prev = Some(p);
                    }
                    if prev.is_some() {
                        out.push(end);
                    }
                }
                _ => return Err("ValueError"),
            }
            start = end;
        }
        Ok(out)
    }

    pub fn to_wcs(&mut self, ocs: &Ocs, elevation: f64) -> Result<(), PyErr> {
        if !elevation.is_finite() {
            return Err("ValueError");
        }
        self.vertices = self.vertices.iter().map(|v| ocs.to_wcs(Vec3::from_xyz(v.x, v.y, elevation))).collect();
        Ok(())
    }

    pub fn sub_paths(&self) -> Vec<Path> {
        let mut out = vec![];
        let mut path = Path::new_unchecked(self.start());
        path.user_data = self.user_data.clone();
        for e in self.elements() {
            if e.cmd == MOVE_TO {
                out.push(path);
                path = Path::new_unchecked(e.end());
                path.user_data = self.user_data.clone();
            } else {
                path.commands.push(e.cmd);
                path.start_index.push(path.vertices.len());
                path.vertices.extend_from_slice(&e.pts);
            }
        }
        out.push(path);
        out
    }

    pub fn extend_multi_path(&mut self, path: &Path) -> Result<(), PyErr> {
        if path.len() == 0 {
            return Ok(());
        }
        self.move_to(path.start())?;
        for e in path.elements() {
            self.append_element(&e)?;
        }
        Ok(())
    }

    pub fn append_path(&mut self, path: &Path) -> Result<(), PyErr> {
        if path.len() == 0 {
            return Ok(());
        }
        if !self.commands.is_empty() {
            if self.end().distance(path.start()) > 1e-12 {
                self.line_to(path.start())?;
            }
        } else {
            self.vertices[0] = path.start();
        }
        for e in path.elements() {
            self.append_element(&e)?;
        }
        Ok(())
    }
}

// ---- JSON bridge: {start:[x,y,z], commands:[[type, end, ctrl...]]} ----

pub fn vec_to_json(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn f64_from_json(v: &Value) -> f64 {
    if let Some(x) = v.as_f64() {
        return x;
    }
    if let Some(s) = v.as_str() {
        return match s {
            "nan" => f64::NAN,
            "inf" => f64::INFINITY,
            "-inf" => f64::NEG_INFINITY,
            _ => f64::NAN,
        };
    }
    // explicit null is not a number; missing z is handled by vec_from_json
    f64::NAN
}

pub fn vec_from_json(v: &Value) -> Vec3 {
    let a = v.as_array().expect("vec");
    let x = f64_from_json(a.get(0).unwrap_or(&Value::Null));
    let y = f64_from_json(a.get(1).unwrap_or(&Value::Null));
    let z = match a.get(2) {
        None => 0.0,
        Some(v) => f64_from_json(v),
    };
    Vec3::from_xyz(x, y, z)
}

pub fn path_to_json(p: &Path) -> Value {
    let cmds: Vec<Value> = p
        .elements()
        .iter()
        .map(|e| {
            let mut c = vec![json!(e.cmd), vec_to_json(e.end())];
            match e.cmd {
                CURVE3_TO => c.push(vec_to_json(e.pts[0])),
                CURVE4_TO => {
                    c.push(vec_to_json(e.pts[0]));
                    c.push(vec_to_json(e.pts[1]));
                }
                _ => {}
            }
            Value::Array(c)
        })
        .collect();
    let mut out = json!({"start": vec_to_json(p.start()), "commands": cmds});
    if let Some(data) = p.user_data() {
        out["user_data"] = data.clone();
    }
    out
}

pub fn path_from_json(d: &Value) -> Result<Path, PyErr> {
    let mut p = Path::try_new(vec_from_json(&d["start"]))?;
    for c in d.get("commands").and_then(|v| v.as_array()).ok_or("TypeError")? {
        let ca = c.as_array().ok_or("TypeError")?;
        let cmd = ca.get(0).and_then(|v| v.as_u64()).ok_or("TypeError")? as u8;
        let v = |i: usize| -> Result<Vec3, PyErr> { Ok(vec_from_json(ca.get(i).ok_or("ValueError")?)) };
        match cmd {
            LINE_TO => p.line_to(v(1)?)?,
            MOVE_TO => p.move_to(v(1)?)?,
            CURVE3_TO => p.curve3_to(v(1)?, v(2)?)?,
            CURVE4_TO => p.curve4_to(v(1)?, v(2)?, v(3)?)?,
            _ => return Err("ValueError"),
        }
    }
    if let Some(data) = d.get("user_data") {
        p.set_user_data(Some(data.clone()));
    }
    Ok(p)
}
