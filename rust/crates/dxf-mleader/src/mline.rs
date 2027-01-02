//! MLINE geometry of `src/ezdxf/entities/mline.py`: `extend`,
//! `generate_geometry`, `_update_parametrization`, `set_justification`,
//! `set_scale_factor`, `close` and `transform`.

use dxf_codec::pynum::py_float_repr;
use dxf_math::ucs::Ucs;
use dxf_math::{Matrix44, Vec3};

pub type Fail = &'static str;

pub const TOP: i64 = 0;
pub const BOTTOM: i64 = 2;
const CLOSED: i64 = 2;
const SUPPRESS_START_CAPS: i64 = 4;
const SUPPRESS_END_CAPS: i64 = 8;
const ZERO_DIVISION: Fail = "ZeroDivisionError";
const DXF_VALUE_ERROR: Fail = "DXFValueError";
const DXF_STRUCTURE_ERROR: Fail = "DXFStructureError";

#[derive(Debug, Clone)]
pub struct Vertex {
    pub location: Vec3,
    pub line_direction: Vec3,
    pub miter_direction: Vec3,
    pub line_params: Vec<Vec<f64>>,
    pub fill_params: Vec<Vec<f64>>,
}

impl Vertex {
    /// `MLineVertex.new(start, line_direction, miter_direction, line_params, fill_params)`.
    pub fn new(
        location: Vec3,
        line_direction: Vec3,
        miter_direction: Vec3,
        line_params: Vec<Vec<f64>>,
        fill_params: Vec<Vec<f64>>,
    ) -> Result<Vertex, Fail> {
        if line_params.len() != fill_params.len() {
            return Err(DXF_VALUE_ERROR);
        }
        Ok(Vertex { location, line_direction, miter_direction, line_params, fill_params })
    }

    fn transform(&mut self, m: &Matrix44) {
        self.location = tf(m, self.location);
        self.line_direction = td(m, self.line_direction);
        self.miter_direction = td(m, self.miter_direction);
    }

    /// `MLineVertex.export_dxf`.
    pub fn export(&self) -> String {
        let mut out = String::new();
        let mut vertex = |code: i32, v: Vec3| {
            for (i, value) in [v.x, v.y, v.z].iter().enumerate() {
                out.push_str(&format!("{:>3}\n{}\n", code + 10 * i as i32, py_float_repr(*value)));
            }
        };
        vertex(11, self.location);
        vertex(12, self.line_direction);
        vertex(13, self.miter_direction);
        for (line, fill) in self.line_params.iter().zip(&self.fill_params) {
            out.push_str(&format!("{:>3}\n{}\n", 74, line.len()));
            for p in line {
                out.push_str(&format!("{:>3}\n{}\n", 41, py_float_repr(*p)));
            }
            out.push_str(&format!("{:>3}\n{}\n", 75, fill.len()));
            for p in fill {
                out.push_str(&format!("{:>3}\n{}\n", 42, py_float_repr(*p)));
            }
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct Style {
    pub offsets: Vec<f64>,
    pub start_angle: f64,
    pub end_angle: f64,
}

#[derive(Debug, Clone)]
pub struct MLine {
    pub vertices: Vec<Vertex>,
    pub extrusion: Vec3,
    pub scale_factor: f64,
    pub justification: i64,
    pub flags: i64,
    pub style: Style,
}

fn tf(m: &Matrix44, v: Vec3) -> Vec3 {
    let r = m.transform(v.x, v.y, v.z);
    Vec3::from_xyz(r[0], r[1], r[2])
}

fn td(m: &Matrix44, v: Vec3) -> Vec3 {
    let r = m.transform_direction(v.x, v.y, v.z);
    Vec3::from_xyz(r[0], r[1], r[2])
}

fn normalize(v: Vec3) -> Result<Vec3, Fail> {
    if v.magnitude() == 0.0 {
        return Err(ZERO_DIVISION);
    }
    Ok(v.normalize(1.0))
}

fn orthogonal(v: Vec3) -> Vec3 {
    Vec3::from_xyz(-v.y, v.x, v.z)
}

/// `Vec3.rotate_deg`: rotation around the z-axis, z unchanged.
fn rotate_deg(v: Vec3, angle: f64) -> Vec3 {
    let flat = Vec3::from_xyz(v.x, v.y, 0.0);
    let r = Vec3::from_angle(flat.angle() + angle.to_radians(), flat.magnitude());
    Vec3::from_xyz(r.x, r.y, v.z)
}

/// `Vec3.angle_between`.
fn angle_between(a: Vec3, b: Vec3) -> Result<f64, Fail> {
    let cos = normalize(a)?.dot(normalize(b)?).clamp(-1.0, 1.0);
    Ok(cos.acos())
}

/// `math.isclose(a, b, rel_tol=1e-9, abs_tol)`.
fn isclose(a: f64, b: f64, abs_tol: f64) -> bool {
    a == b || (a - b).abs() <= (1e-9 * a.abs().max(b.abs())).max(abs_tol)
}

fn miter(d1: Vec3, d2: Vec3) -> Result<Vec3, Fail> {
    Ok(orthogonal(normalize(d1.add(d2).mul(0.5))?))
}

impl MLine {
    pub fn is_closed(&self) -> bool {
        self.flags & CLOSED != 0
    }

    pub fn get_locations(&self) -> Vec<Vec3> {
        self.vertices.iter().map(|v| v.location).collect()
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
    }

    pub fn start_caps(&self) -> bool {
        self.flags & SUPPRESS_START_CAPS == 0
    }

    pub fn set_start_caps(&mut self, value: bool) {
        self.flags = if value { self.flags & !SUPPRESS_START_CAPS } else { self.flags | SUPPRESS_START_CAPS };
    }

    pub fn end_caps(&self) -> bool {
        self.flags & SUPPRESS_END_CAPS == 0
    }

    pub fn set_end_caps(&mut self, value: bool) {
        self.flags = if value { self.flags & !SUPPRESS_END_CAPS } else { self.flags | SUPPRESS_END_CAPS };
    }

    /// `MLine.set_style` for a bound MLINE: a changed element count resets
    /// the parametrization.
    pub fn set_style(&mut self, style: Style) -> Result<(), Fail> {
        let reset = self.style.offsets.len() != style.offsets.len();
        self.style = style;
        if reset {
            return self.update_geometry();
        }
        Ok(())
    }

    pub fn start_location(&self) -> Vec3 {
        self.vertices.first().map_or(Vec3::from_xyz(0.0, 0.0, 0.0), |v| v.location)
    }

    fn update_geometry(&mut self) -> Result<(), Fail> {
        let locations = self.vertices.iter().map(|v| v.location).collect();
        self.generate_geometry(locations)
    }

    pub fn extend(&mut self, vertices: Vec<Vec3>) -> Result<(), Fail> {
        if vertices.is_empty() {
            return Ok(());
        }
        let mut all: Vec<Vec3> = self.vertices.iter().map(|v| v.location).collect();
        all.extend(vertices);
        self.generate_geometry(all)
    }

    pub fn set_justification(&mut self, value: i64) -> Result<(), Fail> {
        if self.justification == value {
            return Ok(());
        }
        // `validator.is_in_integer_range(0, 3)` + `fixer=RETURN_DEFAULT`.
        self.justification = if (0..3).contains(&value) { value } else { 0 };
        self.update_geometry()
    }

    pub fn set_scale_factor(&mut self, value: f64) -> Result<(), Fail> {
        if isclose(self.scale_factor, value, 0.0) {
            return Ok(());
        }
        // `validator.is_not_zero` + `fixer=RETURN_DEFAULT`.
        self.scale_factor = if value == 0.0 { 1.0 } else { value };
        self.update_geometry()
    }

    pub fn close(&mut self, state: bool) -> Result<(), Fail> {
        if state == self.is_closed() {
            return Ok(());
        }
        self.flags = if state { self.flags | CLOSED } else { self.flags & !CLOSED };
        self.update_geometry()
    }

    pub fn generate_geometry(&mut self, vertices: Vec<Vec3>) -> Result<(), Fail> {
        let mut filtered: Vec<Vec3> = Vec::new();
        for v in vertices {
            match filtered.last() {
                Some(prev) if v.isclose(*prev, 1e-9, 1e-6) => {}
                _ => filtered.push(v),
            }
        }
        let mut vertices = filtered;
        if vertices.is_empty() {
            self.vertices.clear();
            return Ok(());
        }
        if vertices.len() == 1 {
            self.vertices = vec![Vertex::new(
                vertices[0],
                Vec3::from_xyz(1.0, 0.0, 0.0),
                Vec3::from_xyz(0.0, 1.0, 0.0),
                Vec::new(),
                Vec::new(),
            )?];
            return Ok(());
        }
        if self.style.offsets.is_empty() {
            return Err(DXF_STRUCTURE_ERROR);
        }
        let z_axis = self.extrusion;
        let y_axis = z_axis.cross(vertices[1].sub(vertices[0]));
        let ucs = Ucs::new(vertices[0], None, Some(y_axis), Some(z_axis)).map_err(|_| ZERO_DIVISION)?;
        vertices = vertices
            .iter()
            .map(|v| {
                let p = ucs.from_wcs(*v).map_err(|e| e.name())?;
                Ok(Vec3::from_xyz(p.x, p.y, 0.0))
            })
            .collect::<Result<Vec<_>, &str>>()?;

        let mut line_directions: Vec<Vec3> = Vec::new();
        for pair in vertices.windows(2) {
            line_directions.push(normalize(pair[1].sub(pair[0]))?);
        }
        let closing_miter;
        let mut miter_directions: Vec<Vec3>;
        if self.is_closed() {
            line_directions.push(normalize(vertices[0].sub(*vertices.last().expect("vertices")))?);
            let closing = miter(line_directions[0], *line_directions.last().expect("directions"))?;
            closing_miter = Some(closing);
            miter_directions = vec![closing];
        } else {
            closing_miter = None;
            line_directions.push(*line_directions.last().expect("directions"));
            miter_directions = vec![rotate_deg(line_directions[0], self.style.start_angle)];
        }
        for pair in line_directions.windows(2) {
            miter_directions.push(miter(pair[0], pair[1])?);
        }
        match closing_miter {
            None => {
                miter_directions.pop();
                miter_directions.push(rotate_deg(*line_directions.last().expect("directions"), self.style.end_angle));
            }
            Some(closing) => miter_directions.push(closing),
        }
        let mut new_vertices = Vec::new();
        for ((v, d), m) in vertices.iter().zip(&line_directions).zip(&miter_directions) {
            new_vertices.push(Vertex::new(*v, *d, *m, Vec::new(), Vec::new())?);
        }
        self.vertices = new_vertices;
        self.update_parametrization()?;
        let matrix = ucs.matrix;
        for v in &mut self.vertices {
            v.transform(&matrix);
        }
        Ok(())
    }

    fn update_parametrization(&mut self) -> Result<(), Fail> {
        let scale = self.scale_factor;
        let offsets = &self.style.offsets;
        let min_offset = offsets.iter().copied().fold(f64::INFINITY, f64::min);
        let max_offset = offsets.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let shift = match self.justification {
            TOP => -max_offset,
            BOTTOM => -min_offset,
            _ => 0.0,
        };
        for vertex in &mut self.vertices {
            let angle = angle_between(vertex.line_direction, vertex.miter_direction)?;
            let sin = angle.sin();
            let stretch = if sin == 0.0 { 1.0 } else { scale / sin };
            vertex.line_params = offsets.iter().map(|o| vec![(o + shift) * stretch, 0.0]).collect();
            vertex.fill_params = offsets.iter().map(|_| Vec::new()).collect();
        }
        Ok(())
    }

    pub fn transform(&mut self, m: &Matrix44) -> Result<(), Fail> {
        for v in &mut self.vertices {
            v.transform(m);
        }
        let ocs = dxf_math::ocs::OcsTransform::from_extrusion(self.extrusion, m).map_err(|e| match e {
            dxf_math::constructions::GeoError::ZeroDivision => "ZeroDivisionError",
            dxf_math::constructions::GeoError::Value => "ValueError",
            dxf_math::constructions::GeoError::DxfValue => "DXFValueError",
            dxf_math::constructions::GeoError::Type => "TypeError",
            dxf_math::constructions::GeoError::Index => "IndexError",
            dxf_math::constructions::GeoError::Assertion => "AssertionError",
            dxf_math::constructions::GeoError::Transform => "TransformError",
            dxf_math::constructions::GeoError::ParallelRays => "ArithmeticError",
            dxf_math::constructions::GeoError::Recursion => "RecursionError",
            dxf_math::constructions::GeoError::Intersection => "IntersectionError",
            dxf_math::constructions::GeoError::Unsupported => "Unsupported",
            dxf_math::constructions::GeoError::Overflow => "ArithmeticError",
            dxf_math::constructions::GeoError::Arithmetic => "ArithmeticError",
            dxf_math::constructions::GeoError::NotImplemented => "NotImplementedError",
        })?;
        self.extrusion = ocs.new_extrusion();
        if ocs.scale_uniform {
            self.scale_factor *= ocs.transform_length(Vec3::from_xyz(1.0, 0.0, 0.0), 1.0);
        }
        if self.scale_factor == 0.0 {
            self.scale_factor = 1.0;
        }
        self.update_geometry()
    }
}
