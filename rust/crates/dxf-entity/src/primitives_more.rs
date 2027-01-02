//! `ezdxf.disassemble.make_primitive` for the entity types that were not covered
//! by `extents.rs`: TEXT/ATTRIB/ATTDEF (`TextLinePrimitive`), MTEXT
//! (`MTextPrimitive`, incl. static columns), MESH, HATCH (polyline boundary
//! paths) and IMAGE. Other types delegate to `extents::make_primitive`, which
//! includes the wide LWPOLYLINE/POLYLINE and polyface/polymesh mesh branches.
//! Text uses the monospace font only (TrueType metrics are system dependent).

use crate::extents::{bbox_of, box_json, hatch_polyline_path, make_primitive, parse_ent, prim_bbox, prim_is_empty, vec3, vecs_json, vertices};
use crate::textline::{text_wrap, unified_alignment, Stretch, TextLine, CENTER, MIDDLE, RIGHT, BOTTOM};
use dxf_fonts::fonts::{MonospaceFont, DESCENDER_FACTOR, X_HEIGHT_FACTOR};
use dxf_math::bbox::BBox;
use dxf_math::ucs::Ucs;
use dxf_math::{Ocs, Vec3};
use dxf_path::shapes::from_vertices;
use dxf_path::tools::{precise_bbox, to_multi_path};
use dxf_path::Path;
use dxf_textlayout::estimate::estimate_mtext_content_extents;
use dxf_tools::texthelp::{fast_plain_mtext, plain_text};
use serde_json::{json, Map, Value};

type R<T> = Result<T, String>;

const FLATTENING_DISTANCE: f64 = 0.01;
const FLATTENING_SEGMENTS: i64 = 4;
const HALIGN_ALIGNED: i64 = 3;
const HALIGN_MIDDLE: i64 = 4;
const HALIGN_FIT: i64 = 5;
const TEXT_BACKWARD: i64 = 2;
const TEXT_UPSIDE_DOWN: i64 = 4;
const MTEXT_LINE_SPACING: f64 = 1.67;
const Z_AXIS: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
const X_AXIS: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
const CLOSE_REL_TOL: f64 = 1e-9;
const CLOSE_ABS_TOL: f64 = 1e-12;
const COLUMN_BREAK: &str = "\\N";

struct Out {
    empty: bool,
    verts: Vec<Vec3>,
    bbox: BBox,
    bbox_fast: BBox,
    nfaces: Option<usize>,
}

fn from_path(path: Path) -> R<Out> {
    if path.len() == 0 {
        return Ok(Out { empty: false, verts: vec![], bbox: BBox::empty(3), bbox_fast: BBox::empty(3), nfaces: None });
    }
    let verts = path.flattening(FLATTENING_DISTANCE, FLATTENING_SEGMENTS).map_err(|e| e.to_string())?;
    Ok(Out {
        empty: false,
        verts,
        bbox: precise_bbox(&path).map_err(|e| e.to_string())?,
        bbox_fast: bbox_of(&path.control_vertices()),
        nfaces: None,
    })
}

fn from_mesh(verts: Vec<Vec3>, nfaces: Option<usize>) -> Out {
    let b = bbox_of(&verts);
    Out { empty: verts.is_empty(), verts, bbox: b, bbox_fast: b, nfaces }
}

struct Attribs<'a>(&'a Map<String, Value>);

impl Attribs<'_> {
    fn f(&self, k: &str, d: f64) -> f64 {
        self.0.get(k).and_then(Value::as_f64).unwrap_or(d)
    }

    fn i(&self, k: &str, d: i64) -> i64 {
        self.0.get(k).and_then(Value::as_i64).unwrap_or(d)
    }

    fn s(&self, k: &str) -> String {
        self.0.get(k).and_then(Value::as_str).unwrap_or("").to_string()
    }

    fn has(&self, k: &str) -> bool {
        self.0.contains_key(k)
    }

    fn opt_v(&self, k: &str) -> R<Option<Vec3>> {
        self.0.get(k).map(vec3).transpose()
    }

    fn v(&self, k: &str, d: Vec3) -> R<Vec3> {
        Ok(self.opt_v(k)?.unwrap_or(d))
    }
}

#[derive(PartialEq)]
enum Align {
    Left,
    Fit,
    Aligned,
    Other,
}

/// `Text.get_align_enum()`
fn text_align(halign: i64, valign: i64) -> Align {
    let valign = if halign > 2 { 0 } else { valign };
    match (halign, valign) {
        (0, 0) => Align::Left,
        (HALIGN_ALIGNED, 0) => Align::Aligned,
        (HALIGN_FIT, 0) => Align::Fit,
        (HALIGN_MIDDLE, 0) => Align::Other,
        (0..=2, 0..=3) => Align::Other,
        _ => Align::Left,
    }
}

fn text_prim(ty: &str, a: &Attribs) -> R<Out> {
    let raw = if ty == "ATTDEF" { a.s("tag") } else { a.s("text") };
    let content = plain_text(&raw);
    if content.is_empty() {
        return from_path(Path::default());
    }
    let font = MonospaceFont::new(a.f("height", 2.5), a.f("width", 1.0), 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR);
    let mut line = TextLine::new(&content, font);
    let halign = a.i("halign", 0);
    let valign = a.i("valign", 0);
    let insert = a.v("insert", Vec3::new())?;
    let align_point = a.v("align_point", insert)?;
    let alignment = text_align(halign, valign);
    let (p1, p2) = match alignment {
        Align::Left => (insert, insert),
        Align::Fit | Align::Aligned => (insert, align_point),
        Align::Other => (align_point, align_point),
    };
    let fit_or_aligned = alignment == Align::Fit || alignment == Align::Aligned;
    if halign > 2 {
        let mode = match alignment {
            Align::Fit => Stretch::Fit,
            Align::Aligned => Stretch::Aligned,
            _ => Stretch::None,
        };
        line.stretch(mode, p1, p2);
    }
    let (h, v) = unified_alignment(ty, halign, valign, 0).map_err(str::to_string)?;
    let flags = a.i("text_generation_flag", 0);
    let mirror_x = if flags & TEXT_BACKWARD != 0 { -1.0 } else { 1.0 };
    let mirror_y = if flags & TEXT_UPSIDE_DOWN != 0 { -1.0 } else { 1.0 };
    let angle = if fit_or_aligned && !p1.isclose(p2, CLOSE_REL_TOL, CLOSE_ABS_TOL) {
        p2.sub(p1).angle()
    } else {
        a.f("rotation", 0.0).to_radians()
    };
    let location = if fit_or_aligned { p1.lerp(p2, 0.5) } else { p1 };
    let corners = line.corner_vertices(location, h, v, angle, (mirror_x, mirror_y), a.f("oblique", 0.0).to_radians());
    let ocs = Ocs::new(a.v("extrusion", Z_AXIS)?);
    let wcs: Vec<Vec3> = corners.into_iter().map(|c| ocs.to_wcs(c)).collect();
    from_path(from_vertices(&wcs, true).map_err(|e| e.to_string())?)
}

fn estimate_column_extents(
    content: &str,
    count: i64,
    column_width: f64,
    char_height: f64,
    line_spacing_factor: f64,
) -> (f64, f64) {
    let mut content = content.to_string();
    if count > 1 {
        let parts: Vec<&str> = content.split(COLUMN_BREAK).collect();
        if parts.len() > 1 {
            let mut best = parts[0];
            for p in &parts[1..] {
                if p.chars().count() > best.chars().count() {
                    best = p;
                }
            }
            content = best.to_string();
        }
    }
    let font = MonospaceFont::new(char_height, 1.0, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR);
    estimate_mtext_content_extents(&content, &font, column_width, line_spacing_factor)
}

fn mtext_prim(spec: &Value, a: &Attribs) -> R<Out> {
    let text = spec.get("text").and_then(Value::as_str).unwrap_or("");
    let char_height = a.f("char_height", 2.5);
    let font = MonospaceFont::new(char_height, 1.0, 0.0, DESCENDER_FACTOR, X_HEIGHT_FACTOR);
    let columns = spec.get("columns").filter(|c| !c.is_null());
    let mut content: Vec<String> = vec![];
    if columns.is_none() {
        let box_width = a.f("width", 0.0);
        let plain = fast_plain_mtext(text, false).join("\n");
        content = text_wrap(&plain, Some(box_width), &|s| font.text_width(s));
        if content.is_empty() {
            return from_path(Path::default());
        }
    }

    let origin = a.v("insert", Vec3::new())?;
    let mut z_axis = a.v("extrusion", Z_AXIS)?;
    let mut x_axis = X_AXIS;
    if let Some(d) = a.opt_v("text_direction")? {
        x_axis = d;
    } else if a.has("rotation") {
        x_axis = Vec3::from_deg_angle(a.f("rotation", 0.0), 1.0);
        z_axis = Z_AXIS;
    }
    let ucs = Ucs::new(origin, Some(x_axis), None, Some(z_axis)).map_err(|e| e.name().to_string())?;

    let (mut rect_width, mut rect_height);
    if let Some(c) = columns {
        let count = c.get("count").and_then(Value::as_i64).unwrap_or(0);
        let width = c.get("width").and_then(Value::as_f64).unwrap_or(0.0);
        let gutter = c.get("gutter").and_then(Value::as_f64).unwrap_or(0.0);
        rect_width = if count > 0 { count as f64 * width + (count - 1) as f64 * gutter } else { 0.0 };
        rect_height = c.get("height").and_then(Value::as_f64).unwrap_or(0.0);
        if rect_width == 0.0 || rect_height == 0.0 {
            let (w, h) = estimate_column_extents(
                text,
                count,
                width,
                char_height,
                a.f("line_spacing_factor", 1.0),
            );
            if rect_width == 0.0 {
                rect_width = w;
            }
            if rect_height == 0.0 {
                rect_height = h;
            }
        }
    } else {
        let line_height = font.measurements.total_height();
        let cap_height = font.measurements.cap_height;
        let box_width = a.f("width", 0.0);
        let default_width = if box_width != 0.0 {
            box_width
        } else {
            let mut longest = content[0].as_str();
            for s in &content[1..] {
                if s.chars().count() > longest.chars().count() {
                    longest = s;
                }
            }
            font.text_width(if longest.is_empty() { " " } else { longest })
        };
        let line_spacing = cap_height * a.f("line_spacing_factor", 1.0) * MTEXT_LINE_SPACING;
        let spacing = line_spacing - line_height;
        let n = content.len() as f64;
        let default_height = line_height * n + spacing * (n - 1.0);
        rect_width = a.f("rect_width", default_width);
        rect_height = a.f("rect_height", default_height);
    }

    let (halign, valign) = unified_alignment("MTEXT", 0, 0, a.i("attachment_point", 1)).map_err(str::to_string)?;
    let shift_x = if halign == CENTER {
        -0.5
    } else if halign == RIGHT {
        -1.0
    } else {
        0.0
    };
    let shift_y = if valign == MIDDLE {
        0.5
    } else if valign == BOTTOM {
        1.0
    } else {
        0.0
    };
    let shift = Vec3::from_xyz(shift_x * rect_width, shift_y * rect_height, 0.0);
    let corners = [
        Vec3::from_xyz(0.0, 0.0, 0.0),
        Vec3::from_xyz(rect_width, 0.0, 0.0),
        Vec3::from_xyz(rect_width, -rect_height, 0.0),
        Vec3::from_xyz(0.0, -rect_height, 0.0),
    ];
    let wcs: Vec<Vec3> = corners.iter().map(|c| ucs.to_wcs(c.add(shift))).collect::<Result<_, _>>().map_err(|e| e.name().to_string())?;
    from_path(from_vertices(&wcs, true).map_err(|e| e.to_string())?)
}

fn mesh_prim(spec: &Value) -> R<Out> {
    let vs: Vec<Vec3> = spec
        .get("vertices")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(vec3).collect::<R<Vec<_>>>())
        .transpose()?
        .unwrap_or_default();
    let mut nfaces = 0;
    for f in spec.get("faces").and_then(Value::as_array).cloned().unwrap_or_default() {
        let idx: Vec<i64> = f.as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
        if idx.len() < 3 {
            continue;
        }
        let open = if idx[0] == idx[idx.len() - 1] { &idx[..idx.len() - 1] } else { &idx[..] };
        if open.iter().any(|i| *i < 0 || *i as usize >= vs.len()) {
            return Err("IndexError".into());
        }
        nfaces += 1;
    }
    Ok(from_mesh(vs, Some(nfaces)))
}

fn hatch_prim(spec: &Value, a: &Attribs) -> R<Out> {
    let ext = a.v("extrusion", Z_AXIS)?;
    let elevation = a.v("elevation", Vec3::new())?.z;
    let mut paths = vec![];
    for p in spec.get("paths").and_then(Value::as_array).cloned().unwrap_or_default() {
        let mut vs = vec![];
        for v in p.get("vertices").and_then(Value::as_array).cloned().unwrap_or_default() {
            let n: Vec<f64> = v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            vs.push((n[0], n[1], n.get(2).copied().unwrap_or(0.0)));
        }
        let closed = p.get("closed").and_then(Value::as_bool).unwrap_or(true);
        paths.push(hatch_polyline_path(&vs, closed, ext, elevation)?);
    }
    from_path(to_multi_path(&paths).map_err(|e| e.to_string())?)
}

fn isclose2(a: (f64, f64), b: (f64, f64)) -> bool {
    let close = |x: f64, y: f64| (x - y).abs() <= (CLOSE_REL_TOL * x.abs().max(y.abs())).max(CLOSE_ABS_TOL);
    close(a.0, b.0) && close(a.1, b.1)
}

fn image_prim(spec: &Value, a: &Attribs) -> R<Out> {
    let u = a.opt_v("u_pixel")?.ok_or("TypeError")?;
    let v = a.opt_v("v_pixel")?.ok_or("TypeError")?;
    let insert = a.opt_v("insert")?.ok_or("TypeError")?;

    let size = a.0.get("image_size").and_then(Value::as_array).cloned().unwrap_or_else(|| vec![json!(1.0), json!(1.0)]);
    let width = size.first().and_then(Value::as_f64).unwrap_or(0.0);
    let height = size.get(1).and_then(Value::as_f64).unwrap_or(0.0);
    let mut boundary: Vec<(f64, f64)> = vec![(-0.5, -0.5), (width - 0.5, height - 0.5)];
    if let Some(pts) = spec.get("boundary_path").and_then(Value::as_array) {
        let mut b: Vec<(f64, f64)> = pts
            .iter()
            .map(|p| {
                let n: Vec<f64> = p.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
                (n[0], n[1])
            })
            .collect();
        if !b.is_empty() {
            if b.len() > 2 && !isclose2(b[b.len() - 1], b[0]) {
                b.push(b[0]);
            }
            boundary = b;
        }
    }
    let mut path = boundary.clone();
    if path.len() == 2 {
        let (p0, p1) = (path[0], path[1]);
        path = vec![p0, (p1.0, p0.1), p1, (p0.0, p1.1)];
    }
    if !isclose2(path[0], path[path.len() - 1]) {
        path.push(path[0]);
    }

    let origin = insert.add(u.mul(0.5).sub(v.mul(0.5)));
    let wcs: Vec<Vec3> = path.iter().map(|p| origin.add(u.mul(p.0)).add(v.mul(height - p.1))).collect();
    from_path(from_vertices(&wcs, true).map_err(|e| e.to_string())?)
}

/// SPLINE without control points but with fit points: `Spline.construction_tool` uses
/// `fit_points_to_cad_cv` (degree 3, start/end tangents only if both are present).
fn spline_from_fit_points(spec: &Value) -> R<Option<Value>> {
    let has = |k: &str| spec.get(k).and_then(Value::as_array).map(|a| !a.is_empty()).unwrap_or(false);
    if spec.get("type").and_then(Value::as_str) != Some("SPLINE") || has("control_points") || !has("fit_points") {
        return Ok(None);
    }
    let pts = spec["fit_points"].as_array().unwrap().iter().map(crate::extents::vec3).collect::<R<Vec<_>>>()?;
    let attrs = spec.get("attribs").and_then(Value::as_object);
    let tangent = |k: &str| attrs.and_then(|a| a.get(k)).map(crate::extents::vec3).transpose();
    let tangents = match (tangent("start_tangent")?, tangent("end_tangent")?) {
        (Some(a), Some(b)) => Some([a, b]),
        _ => None,
    };
    let b = dxf_math::bspline::fit_points_to_cad_cv(&pts, tangents.as_ref().map(|t| &t[..]))
        .map_err(|e| e.name().to_string())?;
    let v = |p: Vec3| json!([p.x, p.y, p.z]);
    let mut out = spec.clone();
    out["control_points"] = Value::Array(b.control_points().into_iter().map(v).collect());
    out["knots"] = json!(b.knot_list());
    out["weights"] = json!(b.weight_list());
    out["attribs"] = json!({"degree": b.degree(), "knot_tolerance": 0.0});
    Ok(Some(out))
}

fn run_inner(case: &Value) -> R<Value> {
    let spec = case.get("entity").ok_or("TypeError")?;
    let converted = spline_from_fit_points(spec)?;
    let spec = converted.as_ref().unwrap_or(spec);
    let ty = spec.get("type").and_then(Value::as_str).ok_or("TypeError")?;
    let attribs = spec.get("attribs").and_then(Value::as_object).cloned().unwrap_or_default();
    let a = Attribs(&attribs);
    let out = match ty {
        "TEXT" | "ATTRIB" | "ATTDEF" => text_prim(ty, &a)?,
        "MTEXT" => mtext_prim(spec, &a)?,
        "MESH" => mesh_prim(spec)?,
        "HATCH" => hatch_prim(spec, &a)?,
        "IMAGE" => image_prim(spec, &a)?,
        _ => {
            let p = make_primitive(&parse_ent(spec)?)?;
            Out {
                empty: prim_is_empty(&p),
                verts: vertices(&p)?,
                bbox: prim_bbox(&p, false)?,
                bbox_fast: prim_bbox(&p, true)?,
                nfaces: None,
            }
        }
    };
    let mut v = json!({
        "empty": out.empty,
        "vertices": vecs_json(&out.verts),
        "bbox": box_json(&out.bbox),
        "bbox_fast": box_json(&out.bbox_fast),
    });
    if let Some(n) = out.nfaces {
        v["nfaces"] = json!(n);
    }
    Ok(v)
}

pub fn run(c: &Value) -> Value {
    let id = c.get("id").cloned().unwrap_or(Value::Null);
    let value = match run_inner(c) {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    };
    json!({"id": id, "value": value})
}

fn chain_walk(
    ents: Vec<crate::extents::Ent>,
    blocks: &crate::extents::Blocks,
    parent: Option<usize>,
    refs: &mut Vec<(String, Option<usize>)>,
    leaves: &mut Vec<Option<usize>>,
) -> R<()> {
    use crate::extents::Ent;
    for e in ents {
        let Ent::Insert(i) = &e else {
            leaves.push(parent);
            continue;
        };
        let id = refs.len();
        refs.push((i.name.clone(), parent));
        let inner = crate::extents::virtual_block_reference_entities(i, blocks)?;
        chain_walk(inner, blocks, Some(id), refs, leaves)?;
    }
    Ok(())
}

/// Source block reference links of recursively decomposed virtual entities
/// (test_416b TestSourceBlockReferences). Reference ids are renumbered by first
/// encounter while walking the leaf entities and their ancestor chains.
pub fn run_chain(c: &Value) -> Value {
    let id = c.get("id").cloned().unwrap_or(Value::Null);
    let inner = || -> R<Value> {
        let blocks = crate::extents::parse_blocks(c)?;
        let ents = c
            .get("entities")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(parse_ent).collect::<R<Vec<_>>>())
            .transpose()?
            .unwrap_or_default();
        let (mut refs, mut leaves) = (vec![], vec![]);
        chain_walk(ents, &blocks, None, &mut refs, &mut leaves)?;
        let mut order: Vec<usize> = vec![];
        let mut number = |old: usize, order: &mut Vec<usize>| -> usize {
            order.iter().position(|o| *o == old).unwrap_or_else(|| {
                order.push(old);
                order.len() - 1
            })
        };
        let mut leaf_ids = vec![];
        for l in &leaves {
            let mut cur = *l;
            let first = cur.map(|o| number(o, &mut order));
            while let Some(o) = cur {
                number(o, &mut order);
                cur = refs[o].1;
            }
            leaf_ids.push(first);
        }
        let table: Vec<Value> = order
            .iter()
            .map(|o| json!({"name": refs[*o].0, "parent": refs[*o].1.map(|p| order.iter().position(|x| *x == p))}))
            .collect();
        Ok(json!({"leaves": leaf_ids, "refs": table}))
    };
    let value = match inner() {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": e}),
    };
    json!({"id": id, "value": value})
}

#[cfg(test)]
mod column_spacing_tests {
    use super::run;
    use serde_json::json;

    #[test]
    fn mtext_column_extents_use_line_spacing_factor() {
        let case = json!({
            "id": "native-column-spacing",
            "fn": "prim_more",
            "entity": {
                "type": "MTEXT",
                "attribs": {
                    "char_height": 2.5,
                    "insert": [1.0, 2.0, 0.0],
                    "attachment_point": 1,
                    "line_spacing_factor": 2.0
                },
                "text": "aa\\Nbbbb\\Pcc",
                "columns": {"count": 2, "width": 5.0, "gutter": 1.0, "height": 0.0}
            }
        });
        let result = run(&case);
        let bbox = &result["value"]["ok"]["bbox"];
        let top = bbox[1][1].as_f64().unwrap();
        let bottom = bbox[0][1].as_f64().unwrap();
        assert_eq!(top.to_bits(), 0x4000_0000_0000_0000);
        assert_eq!(bottom.to_bits(), 0xc031_2b85_1eb8_51ec);
    }
}
