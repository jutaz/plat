//! Port of `ezdxf.addons.meshex` (STL/OFF/OBJ/PLY/OpenSCAD/IFC4 loaders + exporters).

use crate::pyutil::*;
use dxf_backends::pynum::py_repr;
use dxf_math::construct3d::normal_vector_3p;
use dxf_math::Vec3;
use dxf_render::mesh::{open_faces, round_vec, Face, Kind, MeshBuilder};
use dxf_tools::version::VERSION_STRING;

pub const PARSING_ERROR: Err = "ParsingError";
const INDEX_ERROR: Err = "IndexError";
const VALUE_ERROR: Err = "ValueError";
const STRUCT_ERROR: Err = "error";
const OVERFLOW_ERROR: Err = "OverflowError";

fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::from_xyz(x, y, z)
}

/// `MeshTransformer.from_builder(merger)`: plain copy of vertices and faces.
fn finish(m: MeshBuilder) -> MeshBuilder {
    m.copy_plain()
}

pub fn stl_loads(content: &str) -> Result<MeshBuilder, Err> {
    let mut mesh = MeshBuilder::new(Kind::Merger, 6);
    let mut face: Vec<Vec3> = vec![];
    for line in content.split('\n') {
        let line = line.trim();
        if line.starts_with("vertex") {
            let d = py_split(line);
            let get = |i: usize| -> Option<f64> { d.get(i).and_then(|s| float(s)) };
            match (get(1), get(2), get(3)) {
                (Some(x), Some(y), Some(z)) => face.push(v3(x, y, z)),
                _ => return Err(PARSING_ERROR),
            }
        } else if line.starts_with("endloop") {
            if face.len() == 3 {
                mesh.add_face(&face);
            }
            face.clear()
        }
    }
    Ok(finish(mesh))
}

pub fn stl_loadb(buf: &[u8]) -> Result<MeshBuilder, Err> {
    let mut index = 80;
    if buf.len() < index + 4 {
        return Err(PARSING_ERROR);
    }
    let n_faces = u32::from_le_bytes(buf[index..index + 4].try_into().unwrap());
    index += 4;
    let mut mesh = MeshBuilder::new(Kind::Merger, 6);
    for _ in 0..n_faces {
        if buf.len() < index + 50 {
            return Err(PARSING_ERROR);
        }
        let base = index;
        index += 50;
        let g = |k: usize| -> f64 {
            let o = base + 4 * k;
            f32::from_le_bytes(buf[o..o + 4].try_into().unwrap()) as f64
        };
        let v1 = v3(g(3), g(4), g(5));
        let v2 = v3(g(6), g(7), g(8));
        let v3_ = v3(g(9), g(10), g(11));
        mesh.add_face(&[v1, v2, v3_]);
    }
    Ok(finish(mesh))
}

pub fn off_loads(content: &str) -> Result<MeshBuilder, Err> {
    let mut mesh = MeshBuilder::plain();
    let mut lines: Vec<String> = vec![];
    for line in content.split('\n') {
        let line = strip_chars(line, &[' ', '\n', '\r']);
        if line.starts_with('#') || line == "OFF" || line.is_empty() {
            continue;
        }
        lines.push(line.to_string());
    }
    if lines.is_empty() {
        return Err(PARSING_ERROR);
    }
    if lines[0].starts_with("OFF") {
        lines[0] = lines[0].chars().skip(4).collect();
    }
    let n = py_split(&lines[0]);
    let n0 = n.first().ok_or(INDEX_ERROR)?;
    let n_vertices = int(n0).ok_or(PARSING_ERROR);
    let n1 = n.get(1);
    // int(n[0]) raises before n[1] is evaluated; n[1] IndexError precedes int(n[1]).
    let n_vertices = n_vertices?;
    let n1 = n1.ok_or(INDEX_ERROR)?;
    let n_faces = int(n1).ok_or(PARSING_ERROR)?;

    if (lines.len() as i64) < n_vertices + n_faces {
        return Err(PARSING_ERROR);
    }
    let (a, b) = slice_bounds(lines.len(), 1, n_vertices + 1);
    for vertex in &lines[a..b] {
        let v = py_split(vertex);
        let g = |i: usize| v.get(i).and_then(|s| float(s));
        match (g(0), g(1), g(2)) {
            (Some(x), Some(y), Some(z)) => mesh.vertices.push(v3(x, y, z)),
            _ => return Err(PARSING_ERROR),
        }
    }
    let start = n_vertices + 1;
    let (a, b) = slice_bounds(lines.len(), start, start + n_faces);
    for face in &lines[a..b] {
        let f = py_split(face);
        let f0 = f.first().ok_or(INDEX_ERROR)?;
        let vertex_count = int(f0).ok_or(PARSING_ERROR)?;
        let mut idx: Vec<usize> = vec![];
        for k in 0..vertex_count.max(0) {
            let s = f.get(1 + k as usize).ok_or(PARSING_ERROR)?;
            let i = int(s).ok_or(PARSING_ERROR)?;
            // indices are stored unvalidated; negative values cannot be represented
            idx.push(i as usize);
        }
        mesh.faces.push(idx);
    }
    Ok(finish(mesh))
}

pub fn obj_loads(content: &str) -> Result<Vec<MeshBuilder>, Err> {
    let mut vertices: Vec<Vec3> = vec![v3(0.0, 0.0, 0.0)];
    let mut meshes: Vec<MeshBuilder> = vec![];
    let mut mesh = MeshBuilder::new(Kind::Merger, 6);
    for line in content.split('\n') {
        let line = strip_chars(line, &[' ', '\r']);
        let tokens = py_split(line);
        let tag = tokens.first().copied().unwrap_or("");
        if tag == "v" {
            let rest: String = line.chars().skip(2).collect();
            let v = py_split(&rest);
            let g = |i: usize| v.get(i).and_then(|s| float(s));
            match (g(0), g(1), g(2)) {
                (Some(x), Some(y), Some(z)) => vertices.push(v3(x, y, z)),
                _ => return Err(PARSING_ERROR),
            }
        } else if tag == "f" {
            let rest: String = line.chars().skip(2).collect();
            let mut face = vec![];
            for tok in py_split(&rest) {
                let first = tok.split('/').next().unwrap();
                let i = int(first).ok_or(PARSING_ERROR)?;
                face.push(i);
            }
            let mut fv = vec![];
            for i in face {
                let j = py_index(vertices.len(), i).ok_or(PARSING_ERROR)?;
                fv.push(vertices[j]);
            }
            mesh.add_face(&fv);
        } else if tag == "g" && !mesh.vertices.is_empty() {
            meshes.push(finish(mesh));
            mesh = MeshBuilder::new(Kind::Merger, 6);
        }
    }
    if !mesh.vertices.is_empty() {
        meshes.push(finish(mesh));
    }
    Ok(meshes)
}

fn rep(v: f64) -> String {
    py_repr(v)
}

pub fn stl_dumps(mesh: &MeshBuilder) -> Result<String, Err> {
    let mut lines = vec![format!("solid STL generated by ezdxf {VERSION_STRING}")];
    for face in mesh.tessellation(3)? {
        if face.len() < 3 {
            continue;
        }
        let Ok(n) = normal_vector_3p(face[0], face[1], face[2]) else {
            continue;
        };
        let n = round_vec(n, 8);
        lines.push(format!("  facet normal {} {} {}", rep(n.x), rep(n.y), rep(n.z)));
        lines.push("    outer loop".into());
        for v in &face {
            lines.push(format!("      vertex {} {} {}", rep(v.x), rep(v.y), rep(v.z)));
        }
        lines.push("    endloop".into());
        lines.push("  endfacet".into());
    }
    lines.push("endsolid\n".into());
    Ok(lines.join("\n"))
}

fn pack_f32(out: &mut Vec<u8>, v: f64) -> Result<(), Err> {
    let f = v as f32;
    if f.is_infinite() && v.is_finite() {
        return Err(OVERFLOW_ERROR);
    }
    out.extend_from_slice(&f.to_le_bytes());
    Ok(())
}

pub fn stl_dumpb(mesh: &MeshBuilder) -> Result<Vec<u8>, Err> {
    let mut sig = b"STL generated ezdxf".to_vec();
    sig.resize(80, b' ');
    let mut body: Vec<u8> = vec![];
    let mut count: u32 = 0;
    for face in mesh.tessellation(3)? {
        if face.len() < 3 {
            return Err(INDEX_ERROR);
        }
        let Ok(n) = normal_vector_3p(face[0], face[1], face[2]) else {
            continue;
        };
        count += 1;
        let mut values = vec![n.x, n.y, n.z];
        for v in &face {
            values.extend_from_slice(&[v.x, v.y, v.z]);
        }
        if values.len() != 12 {
            return Err(STRUCT_ERROR);
        }
        for v in values {
            pack_f32(&mut body, v)?;
        }
        body.extend_from_slice(&0u16.to_le_bytes());
    }
    let mut out = sig;
    out.extend_from_slice(&count.to_le_bytes());
    out.extend(body);
    Ok(out)
}

fn finish_lines(mut lines: Vec<String>) -> String {
    let last = lines.len() - 1;
    lines[last].push('\n');
    lines.join("\n")
}

pub fn off_dumps(mesh: &MeshBuilder) -> String {
    let mut lines = vec!["OFF".to_string(), format!("{} {} 0", mesh.vertices.len(), mesh.faces.len())];
    for v in &mesh.vertices {
        let v = round_vec(*v, 6);
        lines.push(format!("{} {} {}", rep(v.x), rep(v.y), rep(v.z)));
    }
    for face in mesh.open_faces() {
        let idx: Vec<String> = face.iter().map(|i| i.to_string()).collect();
        lines.push(format!("{} {}", face.len(), idx.join(" ")));
    }
    finish_lines(lines)
}

pub fn obj_dumps(mesh: &MeshBuilder) -> String {
    let mut lines = vec![format!("# OBJ generated by ezdxf {VERSION_STRING}")];
    for v in &mesh.vertices {
        let v = round_vec(*v, 6);
        lines.push(format!("v {} {} {}", rep(v.x), rep(v.y), rep(v.z)));
    }
    for face in mesh.open_faces() {
        let idx: Vec<String> = face.iter().map(|i| (i + 1).to_string()).collect();
        lines.push(format!("f {}", idx.join(" ")));
    }
    finish_lines(lines)
}

pub fn scad_dumps(mesh: &MeshBuilder) -> String {
    let mut lines = vec!["polyhedron(points = [".to_string()];
    for v in &mesh.vertices {
        let v = round_vec(*v, 6);
        lines.push(format!("  [{}, {}, {}],", rep(v.x), rep(v.y), rep(v.z)));
    }
    lines.push("], faces = [".into());
    for face in mesh.open_faces() {
        let idx: Vec<String> = face.iter().map(|i| i.to_string()).collect();
        lines.push(format!("  [{}],", idx.join(", ")));
    }
    lines.push("], convexity = 10);\n".into());
    lines.join("\n")
}

pub fn ply_dumpb(mesh: &MeshBuilder) -> Result<Vec<u8>, Err> {
    let big = mesh.faces.iter().any(|f| f.len() > 255);
    let face_hdr: &[u8] = if big {
        b"property list int int vertex_index"
    } else {
        b"property list uchar int vertex_index"
    };
    let parts: Vec<Vec<u8>> = vec![
        b"ply".to_vec(),
        b"format binary_little_endian 1.0".to_vec(),
        format!("comment generated by ezdxf {VERSION_STRING}").into_bytes(),
        format!("element vertex {}", mesh.vertices.len()).into_bytes(),
        b"property float x".to_vec(),
        b"property float y".to_vec(),
        b"property float z".to_vec(),
        format!("element face {}", mesh.faces.len()).into_bytes(),
        face_hdr.to_vec(),
        b"end_header\n".to_vec(),
    ];
    let mut out = parts.join(&b'\n');
    for v in &mesh.vertices {
        pack_f32(&mut out, v.x)?;
        pack_f32(&mut out, v.y)?;
        pack_f32(&mut out, v.z)?;
    }
    for face in mesh.open_faces() {
        if big {
            out.extend_from_slice(&(face.len() as i32).to_le_bytes());
        } else {
            out.push(face.len() as u8);
        }
        for i in face {
            if i > i32::MAX as usize {
                return Err(STRUCT_ERROR);
            }
            out.extend_from_slice(&(i as i32).to_le_bytes());
        }
    }
    Ok(out)
}

pub fn guid_compress(g: &str) -> Result<String, Err> {
    const CHARS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
    let cs: Vec<char> = g.chars().collect();
    let mut bs: Vec<i64> = vec![];
    for chunk in cs.chunks(2) {
        let s: String = chunk.iter().collect();
        if !s.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(VALUE_ERROR);
        }
        bs.push(i64::from_str_radix(&s, 16).map_err(|_| VALUE_ERROR)?);
    }
    if bs.len() < 16 {
        return Err(INDEX_ERROR);
    }
    let b64 = |v: i64, size: u32| -> String {
        (0..size).map(|i| CHARS[((v / 64i64.pow(i)) % 64) as usize] as char).rev().collect()
    };
    let mut out = b64(bs[0], 2);
    for i in (1..16).step_by(3) {
        out.push_str(&b64((bs[i] << 16) + (bs[i + 1] << 8) + bs[i + 2], 4));
    }
    Ok(out)
}

pub fn ifc_guid() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mix = |mut z: u64| -> u64 {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let c = COUNTER.fetch_add(0x1234_5679, Ordering::Relaxed);
    let hex = format!("{:016x}{:016x}", mix(nanos ^ c), mix(c));
    guid_compress(&hex).expect("32 hex digits")
}

#[derive(Default, Clone)]
pub struct Records {
    pub records: Vec<String>,
}

impl Records {
    pub fn last_num(&self) -> i64 {
        self.records.len() as i64
    }
    pub fn prev_num(&self) -> i64 {
        self.last_num() - 1
    }
    pub fn next_num(&self) -> i64 {
        self.last_num() + 1
    }
    pub fn add(&mut self, record: &str, num: i64) -> Result<String, Err> {
        if !record.ends_with(");") {
            return Err("AssertionError");
        }
        self.records.push(record.to_string());
        if num != 0 && num != self.records.len() as i64 {
            return Err(VALUE_ERROR);
        }
        Ok(format!("#{}", self.records.len()))
    }
    pub fn add_dummy(&mut self) {
        self.records.push(String::new());
    }
    pub fn get(&self, num: i64) -> Result<String, Err> {
        let i = py_index(self.records.len(), num - 1).ok_or(INDEX_ERROR)?;
        Ok(self.records[i].clone())
    }
    pub fn update_all(&mut self, tag: &str, record_num: &str) {
        for r in &mut self.records {
            if r.contains(tag) {
                *r = r.replace(tag, record_num);
            }
        }
    }
    pub fn update_record(&mut self, index: i64, tag: &str, record_num: &str) -> Result<(), Err> {
        let i = py_index(self.records.len(), index).ok_or(INDEX_ERROR)?;
        self.records[i] = self.records[i].replace(tag, record_num);
        Ok(())
    }
    pub fn dumps(&self) -> String {
        self.records
            .iter()
            .enumerate()
            .filter(|(_, d)| !d.is_empty())
            .map(|(n, d)| format!("#{}= {}", n + 1, d))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IfcEntityType {
    PolygonFaceSet,
    ClosedShell,
    OpenShell,
}

fn vec_str(v: Vec3) -> String {
    format!("({}, {}, {})", rep(v.x), rep(v.y), rep(v.z))
}

fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", sod / 3600, sod % 3600 / 60, sod % 60)
}

fn ifc_string(s: &str) -> String {
    // Encoding of strings in STEP files, see ISO 10303-21.
    let s = s.replace('\\', "\\\\").replace('\'', "''");
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let cp = c as u32;
        let printable_ascii = (' '..='~').contains(&c);
        let supplementary = (0x10000..=0x10ffff).contains(&cp);
        if printable_ascii {
            out.push(c);
            i += 1;
            continue;
        }
        // collect a run of non-printable-ascii (excluding supplementary handled separately)
        // Python pattern: [^ -~\U00010000-\U0010ffff]+|[\U00010000-\U0010ffff]+
        if supplementary {
            let mut run = String::new();
            while i < chars.len() {
                let cp2 = chars[i] as u32;
                if (0x10000..=0x10ffff).contains(&cp2) {
                    run.push(chars[i]);
                    i += 1;
                } else {
                    break;
                }
            }
            let mut bytes: Vec<u8> = vec![];
            for ch in run.chars() {
                bytes.extend_from_slice(&(ch as u32).to_be_bytes());
            }
            out.push_str("\\X4\\");
            for b in bytes {
                out.push_str(&format!("{b:02X}"));
            }
            out.push_str("\\X0\\");
        } else {
            let mut run = String::new();
            while i < chars.len() {
                let c2 = chars[i];
                let cp2 = c2 as u32;
                let printable = (' '..='~').contains(&c2);
                let supp = (0x10000..=0x10ffff).contains(&cp2);
                if !printable && !supp {
                    run.push(c2);
                    i += 1;
                } else {
                    break;
                }
            }
            let mut bytes: Vec<u8> = vec![];
            for ch in run.encode_utf16() {
                bytes.extend_from_slice(&ch.to_be_bytes());
            }
            out.push_str("\\X2\\");
            for b in bytes {
                out.push_str(&format!("{b:02X}"));
            }
            out.push_str("\\X0\\");
        }
    }
    out
}

pub fn ifc4_dumps(mesh: &MeshBuilder, kind_: IfcEntityType, layer: &str, color: [f64; 3]) -> Result<String, Err> {
    if mesh.vertices.is_empty() {
        return Ok(String::new());
    }
    let (extmin, _) = mesh.bbox().ok_or(VALUE_ERROR)?;
    let mut emin = v3(0.0, 0.0, 0.0);
    let mut mesh = mesh.clone();
    if extmin.x < 0.0 || extmin.y < 0.0 || extmin.z < 0.0 {
        emin = extmin;
        mesh.translate(v3(-emin.x, -emin.y, -emin.z));
    }
    let date = now_iso();
    let header = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [CoordinationView_V2.0]'),'2;1');\nFILE_NAME('undefined.ifc','{date}',('Undefined'),('Undefined'),'ezdxf {VERSION_STRING}','ezdxf {VERSION_STRING}','Undefined');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\nDATA;\n"
    );

    let mut r = Records::default();
    let kind = match kind_ {
        IfcEntityType::PolygonFaceSet | IfcEntityType::OpenShell => "SurfaceModel",
        IfcEntityType::ClosedShell => "Brep",
    };
    r.add(&format!("IFCPROJECT('{}',#2,'MeshExport',$,$,$,$,(#7),#13);", ifc_guid()), 1)?;
    r.add("IFCOWNERHISTORY(#3,#6,$,$,$,$,$,0);", 2)?;
    r.add("IFCPERSONANDORGANIZATION(#4,#5,$);", 3)?;
    r.add("IFCPERSON($,$,'Undefined',$,$,$,$,$);", 4)?;
    r.add("IFCORGANIZATION($,'Undefined',$,$,$);", 5)?;
    r.add(&format!("IFCAPPLICATION(#5,'{VERSION_STRING}','ezdxf','ezdxf');"), 6)?;
    r.add("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.000000000000000E-05,#8,#12);", 7)?;
    r.add("IFCAXIS2PLACEMENT3D(#9,#10,#11);", 8)?;
    r.add("IFCCARTESIANPOINT((0.,0.,0.));", 9)?;
    r.add("IFCDIRECTION((0.,0.,1.));", 10)?;
    r.add("IFCDIRECTION((1.,0.,0.));", 11)?;
    r.add("IFCDIRECTION((1.,0.));", 12)?;
    r.add("IFCUNITASSIGNMENT((#14,#15,#16,#17,#18,#19));", 13)?;
    r.add("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", 14)?;
    r.add("IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.);", 15)?;
    r.add("IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.);", 16)?;
    r.add("IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);", 17)?;
    r.add("IFCSIUNIT(*,.TIMEUNIT.,$,.SECOND.);", 18)?;
    r.add("IFCSIUNIT(*,.MASSUNIT.,$,.GRAM.);", 19)?;
    r.add("IFCLOCALPLACEMENT($,#8);", 20)?;
    let building = r.add(&format!("IFCBUILDING('{}',#2,'MeshExport',$,$, #20,$,$,.ELEMENT.,$,$,$);", ifc_guid()), 21)?;
    r.add_dummy();
    let proxy = r.add(&format!("IFCBUILDINGELEMENTPROXY('{}',#2,$,$,$,#24,#29,$,$);", ifc_guid()), 23)?;
    r.add("IFCLOCALPLACEMENT(#25,#26);", 24)?;
    r.add("IFCLOCALPLACEMENT(#20,#8);", 25)?;
    r.add("IFCAXIS2PLACEMENT3D(#27,#10,#28);", 26)?;
    r.add(&format!("IFCCARTESIANPOINT(({},{},{}));", rep(emin.x), rep(emin.y), rep(emin.z)), 27)?;
    r.add("IFCDIRECTION((1.,0.,0.));", 28)?;
    r.add("IFCPRODUCTDEFINITIONSHAPE($,$,(#30));", 29)?;
    let shape = r.add(&format!("IFCSHAPEREPRESENTATION(#31,'Body','{kind}',($ENTITY$));"), 30)?;
    r.add("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#7,$,.MODEL_VIEW.,$);", 31)?;

    let entity = match kind_ {
        IfcEntityType::PolygonFaceSet => {
            let entity = r.add(&format!("IFCPOLYGONALFACESET(#{},$,($FACES$), $);", r.next_num() + 1), 0)?;
            let entity_num = r.last_num();
            let vertices: Vec<String> = mesh.vertices.iter().map(|v| vec_str(*v)).collect();
            r.add(&format!("IFCCARTESIANPOINTLIST3D(({}));", vertices.join(",")), 0)?;
            let mut face_records = vec![];
            for face in mesh.open_faces() {
                let idx: Vec<String> = face.iter().map(|i| (i + 1).to_string()).collect();
                face_records.push(r.add(&format!("IFCINDEXEDPOLYGONALFACE(({}));", idx.join(",")), 0)?);
            }
            r.update_record(entity_num - 1, "$FACES$", &face_records.join(","))?;
            entity
        }
        IfcEntityType::ClosedShell | IfcEntityType::OpenShell => {
            let entity = if kind_ == IfcEntityType::ClosedShell {
                let e = r.add(&format!("IFCFACETEDBREP(#{});", r.next_num() + 1), 0)?;
                r.add("IFCCLOSEDSHELL(($FACES$));", 0)?;
                e
            } else {
                let e = r.add(&format!("IFCSHELLBASEDSURFACEMODEL((#{}));", r.next_num() + 1), 0)?;
                r.add("IFCOPENSHELL(($FACES$));", 0)?;
                e
            };
            let shell_num = r.last_num();
            let first_vertex = r.next_num();
            for v in &mesh.vertices {
                r.add(&format!("IFCCARTESIANPOINT({});", vec_str(*v)), 0)?;
            }
            let mut face_records = vec![];
            for face in mesh.open_faces() {
                let vs: Vec<String> = face.iter().map(|i| format!("#{}", first_vertex + *i as i64)).collect();
                r.add(&format!("IFCPOLYLOOP(({}));", vs.join(",")), 0)?;
                r.add(&format!("IFCFACEOUTERBOUND(#{},.T.);", r.prev_num() + 1), 0)?;
                face_records.push(r.add(&format!("IFCFACE((#{}));", r.prev_num() + 1), 0)?);
            }
            r.update_record(shell_num - 1, "$FACES$", &face_records.join(","))?;
            entity
        }
    };
    let color_str = format!("IFCCOLOURRGB($,{:.3},{:.3},{:.3});", color[0], color[1], color[2]);
    r.add(&color_str, 0)?;
    r.add(&format!("IFCSURFACESTYLESHADING(#{},0.);", r.prev_num() + 1), 0)?;
    r.add(&format!("IFCSURFACESTYLE($,.POSITIVE.,(#{}));", r.prev_num() + 1), 0)?;
    r.add(&format!("IFCPRESENTATIONSTYLEASSIGNMENT((#{}));", r.prev_num() + 1), 0)?;
    r.add(&format!("IFCSTYLEDITEM($ENTITY$,(#{}),$);", r.prev_num() + 1), 0)?;
    r.add(
        &format!("IFCPRESENTATIONLAYERWITHSTYLE('{}',$,({shape}),$,.T.,.F.,.F.,(#{}));", ifc_string(layer), r.next_num() + 1),
        0,
    )?;
    r.add(&format!("IFCSURFACESTYLE($,.POSITIVE.,(#{}));", r.next_num() + 1), 0)?;
    r.add(&format!("IFCSURFACESTYLESHADING(#{},0.);", r.next_num() + 1), 0)?;
    r.add(&color_str, 0)?;
    r.add(&format!("IFCRELCONTAINEDINSPATIALSTRUCTURE('{}',#2,$,$,({proxy}),{building});", ifc_guid()), 0)?;
    r.add(&format!("IFCRELAGGREGATES('{}',#2,$,$,#1,({building}));", ifc_guid()), 0)?;
    r.update_all("$ENTITY$", &entity);
    Ok(header + &r.dumps() + "\nENDSEC;\nEND-ISO-10303-21;\n")
}

pub fn faces_of(m: &MeshBuilder) -> Vec<Face> {
    open_faces(&m.faces)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stl_loadb_short_header_returns_parsing_error() {
        assert_eq!(stl_loadb(&[]).unwrap_err(), PARSING_ERROR);
        assert_eq!(stl_loadb(&[0u8; 60]).unwrap_err(), PARSING_ERROR);
        assert_eq!(stl_loadb(&[0u8; 83]).unwrap_err(), PARSING_ERROR);
    }
}
