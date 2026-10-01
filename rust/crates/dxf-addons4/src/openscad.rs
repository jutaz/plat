//! Port of the pure text parts of `ezdxf.addons.openscad` (script builder).
//! Running the external OpenSCAD executable is not part of the port.

use crate::meshex::scad_dumps;
use crate::pyutil::Err;
use dxf_backends::pynum::{fmt_g, math_isclose, py_repr};
use dxf_math::{Matrix44, Vec3};
use dxf_render::mesh::MeshBuilder;

const ZERO_DIVISION: Err = "ZeroDivisionError";
const ABS_TOL: f64 = 1e-12;

#[derive(Clone, Copy)]
pub enum Operation {
    Union,
    Difference,
    Intersection,
}

impl Operation {
    pub fn name(self) -> &'static str {
        match self {
            Operation::Union => "union",
            Operation::Difference => "difference",
            Operation::Intersection => "intersection",
        }
    }
}

pub fn str_matrix44(m: &Matrix44) -> String {
    let a = m.as_array();
    let cols: Vec<String> = (0..4)
        .map(|c| {
            let items: Vec<String> = (0..4).map(|r| py_repr(a[r * 4 + c])).collect();
            format!("[{}]", items.join(", "))
        })
        .collect();
    format!("[{}]", cols.join(", "))
}

fn close(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    if a.is_infinite() || b.is_infinite() {
        return false;
    }
    let diff = (b - a).abs();
    diff <= (1e-9 * b).abs().max((1e-9 * a).abs()).max(ABS_TOL)
}

pub fn str_polygon(path: &[(f64, f64)], holes: Option<&[Vec<(f64, f64)>]>) -> Result<String, Err> {
    fn add_vertices(points: &mut Vec<String>, vertices: &[(f64, f64)]) -> Result<Vec<usize>, Err> {
        let mut index = points.len();
        let mut vlist = vertices.to_vec();
        let first = *vlist.first().ok_or("IndexError")?;
        let last = *vlist.last().unwrap();
        if !(close(first.0, last.0) && close(first.1, last.1)) {
            vlist.push(first);
        }
        let mut indices = vec![];
        for v in vlist {
            indices.push(index);
            points.push(format!("  [{}, {}],", fmt_g(v.0), fmt_g(v.1)));
            index += 1;
        }
        Ok(indices)
    }
    let _ = math_isclose;
    let mut points: Vec<String> = vec![];
    let mut paths = vec![add_vertices(&mut points, path)?];
    if let Some(holes) = holes {
        for hole in holes {
            paths.push(add_vertices(&mut points, hole)?);
        }
    }
    let mut lines = vec!["polygon(points = [".to_string()];
    lines.extend(points);
    lines.push("],".into());
    if holes.is_some() {
        lines.push("paths = [".into());
        for indices in &paths {
            let s: Vec<String> = indices.iter().map(|i| i.to_string()).collect();
            lines.push(format!("  [{}],", s.join(", ")));
        }
        lines.push("],".into());
    }
    lines.push("convexity = 10);".into());
    Ok(lines.join("\n"))
}

#[derive(Default)]
pub struct Script {
    pub data: Vec<String>,
}

pub enum Auto {
    One(bool),
    Three([bool; 3]),
}

fn b(v: bool) -> &'static str {
    if v {
        "true"
    } else {
        "false"
    }
}

impl Script {
    pub fn add(&mut self, s: String) {
        self.data.push(s);
    }
    pub fn add_polyhedron(&mut self, mesh: &MeshBuilder) {
        self.add(scad_dumps(mesh));
    }
    pub fn add_polygon(&mut self, path: &[(f64, f64)], holes: Option<&[Vec<(f64, f64)>]>) -> Result<(), Err> {
        let s = str_polygon(path, holes)?;
        self.add(s);
        Ok(())
    }
    pub fn add_multmatrix(&mut self, m: &Matrix44) {
        self.add(format!("multmatrix(m = {})", str_matrix44(m)));
    }
    pub fn add_translate(&mut self, v: Vec3) {
        self.add(format!("translate(v = [{}, {}, {}])", fmt_g(v.x), fmt_g(v.y), fmt_g(v.z)));
    }
    pub fn add_rotate(&mut self, ax: f64, ay: f64, az: f64) {
        self.add(format!("rotate(a = [{}, {}, {}])", fmt_g(ax), fmt_g(ay), fmt_g(az)));
    }
    pub fn add_rotate_about_axis(&mut self, a: f64, v: Vec3) {
        self.add(format!("rotate(a = {}, v = [{}, {}, {}])", fmt_g(a), fmt_g(v.x), fmt_g(v.y), fmt_g(v.z)));
    }
    pub fn add_scale(&mut self, sx: f64, sy: f64, sz: f64) {
        self.add(format!("scale(v = [{}, {}, {}])", fmt_g(sx), fmt_g(sy), fmt_g(sz)));
    }
    pub fn add_resize(&mut self, nx: f64, ny: f64, nz: f64, auto: Option<Auto>) {
        let main = format!("resize(newsize = [{}, {}, {}]", fmt_g(nx), fmt_g(ny), fmt_g(nz));
        let flags = match auto {
            None => {
                self.add(main + ")");
                return;
            }
            Some(Auto::One(a)) => b(a).to_string(),
            Some(Auto::Three(a)) => format!("[{}]", a.iter().map(|x| b(*x)).collect::<Vec<_>>().join(", ")),
        };
        self.add(main + &format!(", auto = {flags})"));
    }
    pub fn add_mirror(&mut self, v: Vec3) -> Result<(), Err> {
        if v.magnitude() == 0.0 {
            return Err(ZERO_DIVISION);
        }
        let n = v.normalize(1.0);
        self.add(format!("mirror(v = [{}, {}, {}])", fmt_g(n.x), fmt_g(n.y), fmt_g(n.z)));
        Ok(())
    }
    pub fn get_string(&self) -> String {
        self.data.join("\n")
    }
}

pub fn boolean_operation(op: Operation, m1: &MeshBuilder, m2: &MeshBuilder) -> String {
    let mut s = Script::default();
    s.add(format!("{}() {{", op.name()));
    s.add_polyhedron(m1);
    s.add_polyhedron(m2);
    s.add("}".into());
    s.get_string()
}
