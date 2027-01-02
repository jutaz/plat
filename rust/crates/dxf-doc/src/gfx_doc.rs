//! Document level remainder of `tests/test_02_dxf_graphics`: `add_mesh`,
//! `MESH.edit_data`, `add_open_spline`/`add_rational_spline`, `add_helix`,
//! `add_leader` + `LEADER.virtual_entities` and the embedded MTEXT of
//! ATTRIB/ATTDEF (`set_mtext`, `discard_mtext`, `virtual_mtext_entity`,
//! `transform`).

use crate::drawing::Drawing;
use crate::entities::def_of;
use crate::entitydb::{self, ns_err, Embedded, Id, Res};
use crate::factories::{self, Attribs};
use crate::pyval::{PyErr, PyVal};
use crate::tables::{put, py_err, to_json, BLOCK_RECORD, DIMSTYLE, LTYPE};
use crate::{docops, layout_core, world};
use dxf_entity::gfx_misc::{self, SplineKind};
use dxf_entity::graphic::SplineData as GSpline;
use dxf_entity::ns::Namespace;
use dxf_math::{Matrix44, Ocs, Vec3};
use dxf_tools::render_small::arrows::{self, ArrowEntity};
use serde_json::{json, Value};

const DXF2000: &str = "AC1015";
const SPLINE_RATIONAL: i64 = 4;
const ATTRIB_TYPE_SINGLE_LINE: i64 = 1;
const ATTRIB_TYPE_MULTI_LINE: i64 = 2;
const ATTDEF_TYPE_MULTI_LINE: i64 = 4;
const BYBLOCK: i64 = 0;
const DSTYLE_LDRBLK_CODE: i64 = 341;
const HELIX_G1_TOL: f64 = 1e-4;
const GRAPHIC_PROPERTIES: [&str; 8] = ["layer", "linetype", "color", "lineweight", "ltscale", "true_color", "color_name", "transparency"];
const EMBEDDED_KEYS: [&str; 20] = [
    "insert", "char_height", "width", "defined_height", "attachment_point", "flow_direction", "style", "extrusion",
    "text_direction", "rect_width", "rect_height", "rotation", "line_spacing_style", "line_spacing_factor",
    "box_fill_scale", "bg_fill", "bg_fill_color", "bg_fill_true_color", "bg_fill_color_name", "bg_fill_transparency",
];
/// `MAP_MTEXT_ALIGN_TO_FLAGS`: attachment point -> (halign, valign)
const ALIGN_FLAGS: [(i64, i64); 9] = [(0, 3), (1, 3), (2, 3), (0, 2), (1, 2), (2, 2), (0, 1), (1, 1), (2, 1)];

fn require_r2000(doc: &Drawing) -> Res<()> {
    if doc.version.as_str() < DXF2000 {
        return Err(PyErr::Named("DXFVersionError"));
    }
    Ok(())
}

fn pyvals(attribs: &[(String, Value)]) -> Res<Attribs> {
    attribs.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect()
}

fn vec_of(v: &Value) -> Vec3 {
    let c: Vec<f64> = v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default();
    Vec3::from_xyz(c.first().copied().unwrap_or(0.0), c.get(1).copied().unwrap_or(0.0), c.get(2).copied().unwrap_or(0.0))
}

fn xyz(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn point_list(values: &[Value]) -> Vec<Vec3> {
    values.iter().map(vec_of).collect()
}

// ------------------------------------------------------------------ MESH

pub fn add_mesh(doc: &mut Drawing, layout: Id, attribs: &[(String, Value)]) -> Res<Id> {
    require_r2000(doc)?;
    factories::new_entity(&mut doc.tables.db, layout, "MESH", &pyvals(attribs)?)
}

pub fn new_entity(doc: &mut Drawing, layout: Id, dxftype: &str, attribs: &[(String, Value)]) -> Res<Id> {
    factories::new_entity(&mut doc.tables.db, layout, dxftype, &pyvals(attribs)?)
}

fn mesh_err(name: &str) -> PyErr {
    match name {
        "DXFIndexError" => PyErr::Named("DXFIndexError"),
        other => py_err(other),
    }
}

/// `with mesh.edit_data() as data: ...`
pub fn mesh_edit(doc: &mut Drawing, id: Id, actions: &[Value]) -> Res<()> {
    let record = doc.tables.db.alive_mut(id)?;
    let cur = record.extra.mesh.clone().unwrap_or_default();
    let mut data = dxf_entity::graphic::MeshData {
        vertices: cur.vertices,
        faces: cur.faces,
        edges: cur.edges.chunks_exact(2).map(|c| (c[0], c[1])).collect(),
        creases: cur.creases.iter().map(|c| f64::from(*c)).collect(),
    };
    let result = gfx_misc::mesh_edit(&mut data, actions);
    record.extra.mesh = Some(entitydb::MeshData {
        vertices: data.vertices,
        faces: data.faces,
        edges: data.edges.iter().flat_map(|(a, b)| [*a, *b]).collect(),
        creases: data.creases.iter().map(|c| *c as f32).collect(),
    });
    result.map_err(mesh_err)
}

// ---------------------------------------------------------------- SPLINE

fn to_g(d: &entitydb::SplineData) -> GSpline {
    let pts = |v: &[[f64; 3]]| v.iter().map(|p| Vec3::from_xyz(p[0], p[1], p[2])).collect();
    GSpline { control_points: pts(&d.control_points), fit_points: pts(&d.fit_points), knots: d.knots.clone(), weights: d.weights.clone() }
}

fn from_g(d: &GSpline) -> entitydb::SplineData {
    let pts = |v: &[Vec3]| v.iter().map(|p| [p.x, p.y, p.z]).collect();
    entitydb::SplineData { control_points: pts(&d.control_points), fit_points: pts(&d.fit_points), knots: d.knots.clone(), weights: d.weights.clone() }
}

/// `add_open_spline` (no `weights`) / `add_rational_spline`.
pub fn add_open_spline(
    doc: &mut Drawing,
    layout: Id,
    points: &[Value],
    weights: Option<&[f64]>,
    degree: i64,
    knots: Option<&[f64]>,
    attribs: &[(String, Value)],
) -> Res<Id> {
    require_r2000(doc)?;
    let mut a = pyvals(attribs)?;
    put(&mut a, "degree", PyVal::Int(3));
    let id = factories::new_entity(&mut doc.tables.db, layout, "SPLINE", &a)?;
    let points = point_list(points);
    let record = doc.tables.db.alive_mut(id)?;
    let mut data = record.extra.spline.as_ref().map(to_g).unwrap_or_default();
    let result = match weights {
        Some(w) => gfx_misc::spline_set_rational(&mut record.entity.ns, &mut data, SplineKind::Open, &points, w, degree),
        None => gfx_misc::spline_set(&mut record.entity.ns, &mut data, SplineKind::Open, &points, degree),
    };
    if result.is_ok() {
        if let Some(k) = knots {
            data.knots = k.to_vec();
        }
    }
    record.extra.spline = Some(from_g(&data));
    result.map_err(|e| py_err(&e))?;
    Ok(id)
}

/// `add_helix`
pub fn add_helix(doc: &mut Drawing, layout: Id, radius: f64, pitch: f64, turns: f64, ccw: bool, attribs: &[(String, Value)]) -> Res<Id> {
    require_r2000(doc)?;
    let id = factories::new_entity(&mut doc.tables.db, layout, "HELIX", &pyvals(attribs)?)?;
    let db = &mut doc.tables.db;
    db.set_ns(id, "axis_base_point", json!([0.0, 0.0, 0.0]))?;
    db.set_ns(id, "radius", json!(radius))?;
    db.set_ns(id, "start_point", json!([radius, 0.0, 0.0]))?;
    db.set_ns(id, "axis_vector", json!([0.0, 0.0, if pitch > 0.0 { 1.0 } else { -1.0 }]))?;
    db.set_ns(id, "turns", json!(turns))?;
    db.set_ns(id, "turn_height", json!(pitch))?;
    db.set_ns(id, "handedness", json!(i64::from(ccw)))?;
    db.set_ns(id, "constrain", json!(1))?;
    let path = dxf_path::shapes::helix(radius, pitch, turns, ccw, 4).map_err(py_err)?;
    let parts = dxf_path::entity_convert::to_bsplines_and_vertices(&path, HELIX_G1_TOL).map_err(py_err)?;
    let Some(first) = parts.into_iter().next() else { return Ok(id) };
    let dxf_path::entity_convert::PathParts::Spline(s) = first else { return Err(PyErr::AttributeError) };
    let weights = s.weight_list();
    db.alive_mut(id)?.extra.spline = Some(entitydb::SplineData {
        control_points: s.control_points().iter().map(|p| [p.x, p.y, p.z]).collect(),
        fit_points: Vec::new(),
        knots: s.knot_list(),
        weights: weights.clone(),
    });
    db.set_ns(id, "degree", json!(s.degree()))?;
    let flags = db.alive(id)?.entity.ns.get("flags", json!(0)).map_err(ns_err)?.as_i64().unwrap_or(0);
    let flags = if weights.is_empty() { flags & !SPLINE_RATIONAL } else { flags | SPLINE_RATIONAL };
    db.set_ns(id, "flags", json!(flags))?;
    Ok(id)
}

// ---------------------------------------------------------------- LEADER

/// `layout.add_leader(vertices, dimstyle, override=..., dxfattribs=...)` for the
/// supported override `dimldrblk`. Arrows needing a created block are not ported.
pub fn add_leader(
    doc: &mut Drawing,
    layout: Id,
    vertices: &[Value],
    dimstyle: &str,
    attribs: &[(String, Value)],
    overrides: &[(String, Value)],
) -> Res<Id> {
    require_r2000(doc)?;
    let mut a = pyvals(attribs)?;
    let style = if doc.tables.has(DIMSTYLE, &PyVal::Str(dimstyle.to_string()))? { dimstyle } else { "Standard" };
    put(&mut a, "dimstyle", PyVal::Str(style.to_string()));
    if !a.iter().any(|(k, _)| k == "annotation_type") {
        a.push(("annotation_type".to_string(), PyVal::Int(3)));
    }
    let id = factories::new_entity(&mut doc.tables.db, layout, "LEADER", &a)?;
    doc.tables.db.alive_mut(id)?.extra.vertices = point_list(vertices).iter().map(|v| vec![v.x, v.y, v.z]).collect();
    for (key, value) in overrides {
        if key != "dimldrblk" {
            continue;
        }
        let name = PyVal::from_json(value)?.py_str();
        // `doc.acquire_arrow(name)`, then `dim_style_attr_names_to_handles`
        let block_name = if arrows::contains(&name) {
            doc.arrow_create_block(&name)?
        } else if doc.tables.has(BLOCK_RECORD, &PyVal::Str(name.clone()))? {
            name
        } else {
            return Err(PyErr::DxfValueError);
        };
        let handle = if block_name == "_CLOSEDFILLED" {
            "0".to_string()
        } else {
            let record = doc.tables.get(BLOCK_RECORD, &PyVal::Str(block_name))?[0];
            doc.tables.db.handle_of(record)?.ok_or(PyErr::Unsupported)?
        };
        let tags = json!([["tag", 1000, "DSTYLE"], ["tag", 1002, "{"], ["tag", 1070, DSTYLE_LDRBLK_CODE], ["tag", 1005, handle], ["tag", 1002, "}"]]);
        docops::set_xdata(doc, id, "ACAD", &tags)?;
    }
    Ok(id)
}

fn virt(dxftype: &str, mut attribs: Vec<(String, Value)>) -> Value {
    attribs.sort_by(|a, b| a.0.cmp(&b.0));
    json!({"type": dxftype, "attribs": attribs.into_iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()})
}

fn with(base: &[(String, Value)], extra: Vec<(&str, Value)>) -> Vec<(String, Value)> {
    let mut out = base.to_vec();
    for (k, v) in extra {
        out.retain(|(key, _)| key != k);
        out.push((k.to_string(), v));
    }
    out
}

fn check_linetype(doc: &Drawing, base: &[(String, Value)]) -> Res<()> {
    let name = base.iter().find(|(k, _)| k == "linetype").and_then(|(_, v)| v.as_str()).unwrap_or("BYLAYER");
    if doc.tables.has(LTYPE, &PyVal::Str(name.to_string()))? {
        return Ok(());
    }
    Err(PyErr::Named("DXFInvalidLineType"))
}

/// The `dimldrblk` override of the ACAD:DSTYLE XDATA, `""` is the default arrow.
fn arrow_override(doc: &Drawing, id: Id) -> Res<String> {
    let db = &doc.tables.db;
    let Ok(tags) = db.alive(id)?.entity.get_xdata("ACAD") else { return Ok(String::new()) };
    let code = |t: &Value| t.get(1).and_then(Value::as_i64);
    for pair in tags.windows(2) {
        let is_code = code(&pair[0]) == Some(1070) && pair[0].get(2).and_then(Value::as_i64) == Some(DSTYLE_LDRBLK_CODE);
        if !is_code || code(&pair[1]) != Some(1005) {
            continue;
        }
        let handle = pair[1].get(2).and_then(Value::as_str).unwrap_or("0");
        if handle == "0" {
            return Ok(String::new());
        }
        let record = db.get(handle).ok_or(PyErr::DxfKeyError)?;
        let name = db.alive(record)?.entity.ns.attr("name").map_err(ns_err)?;
        return Ok(arrows::arrow_name(name.as_str().unwrap_or("")));
    }
    Ok(String::new())
}

fn arrow_view(entity: &ArrowEntity, base: &[(String, Value)]) -> Res<Value> {
    let p = |p: (f64, f64)| json!([p.0, p.1, 0.0]);
    Ok(match entity {
        ArrowEntity::Line { start, end } => virt("LINE", with(base, vec![("start", p(*start)), ("end", p(*end))])),
        ArrowEntity::Solid { vtx } => virt(
            "SOLID",
            with(base, vec![("vtx0", p(vtx[0])), ("vtx1", p(vtx[1])), ("vtx2", p(vtx[2])), ("vtx3", p(vtx[3]))]),
        ),
        ArrowEntity::Circle { center, radius } => virt("CIRCLE", with(base, vec![("center", p(*center)), ("radius", json!(radius))])),
        ArrowEntity::Arc { center, radius, start_angle, end_angle } => virt(
            "ARC",
            with(base, vec![("center", p(*center)), ("radius", json!(radius)), ("start_angle", json!(start_angle)), ("end_angle", json!(end_angle))]),
        ),
        ArrowEntity::LwPolyline { points, closed, const_width } => {
            let mut extra = vec![("flags", json!(i64::from(*closed)))];
            if let Some(width) = const_width {
                extra.push(("const_width", json!(width)));
            }
            let mut view = virt("LWPOLYLINE", with(base, extra));
            view["lwpoints"] = json!(points.iter().map(|p| json!([p.0, p.1, 0.0, 0.0, p.2])).collect::<Vec<_>>());
            view
        }
    })
}

/// Canonical entity dump `{type, attribs, ...}` of a block entity for `explode::run`.
fn explode_dump(db: &entitydb::EntityDb, id: Id) -> Res<Value> {
    let record = db.alive(id)?;
    let dxftype = record.entity.dxftype.as_str();
    let attribs: serde_json::Map<String, Value> = record.entity.ns.ordered_items().into_iter().collect();
    let mut dump = json!({"type": dxftype, "attribs": attribs});
    match dxftype {
        "LINE" | "CIRCLE" | "ARC" | "SOLID" | "TRACE" | "3DFACE" | "POINT" | "TEXT" | "ELLIPSE" => {}
        "LWPOLYLINE" => dump["points"] = json!(record.extra.lw),
        "MTEXT" => dump["text"] = json!(record.extra.text.clone().unwrap_or_default()),
        _ => return Err(PyErr::Unsupported),
    }
    Ok(dump)
}

/// `Insert.virtual_entities()` of the arrow block `name` inserted with `insert_attribs`.
fn insert_virtual_entities(doc: &Drawing, block_record: Id, name: &str, insert_attribs: Vec<(String, Value)>) -> Res<Vec<Value>> {
    let db = &doc.tables.db;
    let block = db.alive(block_record)?.extra.block.ok_or(PyErr::AssertionError)?;
    let base_point = db.alive(block)?.entity.ns.attr("base_point").map_err(ns_err)?;
    let mut entities = Vec::new();
    for id in layout_core::entities(db, block_record) {
        entities.push(explode_dump(db, id)?);
    }
    let mut attribs: serde_json::Map<String, Value> = insert_attribs.into_iter().collect();
    attribs.insert("name".into(), json!(name));
    let case = json!({
        "id": 0, "ty": "virtual_block_ref",
        "insert": {"type": "INSERT", "attribs": attribs},
        "blocks": {name: {"base_point": base_point, "entities": entities}},
    });
    let result = dxf_entity::explode::run(&case);
    if let Some(error) = result["value"]["error"].as_str() {
        return Err(py_err(error));
    }
    Ok(result["value"]["ok"]["entities"].as_array().cloned().unwrap_or_default())
}

fn exploded_view(entity: &Value) -> Value {
    let attribs: Vec<(String, Value)> = entity["attribs"]
        .as_object()
        .map(|o| o.iter().filter(|(k, _)| *k != "handle" && *k != "owner").map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    let dxftype = entity["type"].as_str().unwrap_or("");
    let mut view = virt(dxftype, attribs);
    if dxftype == "LWPOLYLINE" {
        view["lwpoints"] = entity["points"].clone();
    }
    view
}

/// `LEADER.virtual_entities()` as `{type, attribs, spline?}` views.
pub fn leader_virtual(doc: &Drawing, id: Id) -> Res<Value> {
    let db = &doc.tables.db;
    let record = db.alive(id)?;
    let mut vertices: Vec<Vec3> = record.extra.vertices.iter().map(|v| Vec3::from_xyz(v[0], v[1], v.get(2).copied().unwrap_or(0.0))).collect();
    if vertices.len() < 2 {
        return Err(PyErr::ValueError);
    }
    let ns = &record.entity.ns;
    let num = |key: &str, default: f64| ns.attr(key).ok().and_then(|v| v.as_f64()).unwrap_or(default);
    let int = |key: &str, default: i64| ns.attr(key).ok().and_then(|v| v.as_i64()).unwrap_or(default);
    let measurement = doc.header.get_item("$MEASUREMENT").ok().and_then(|v| to_json(&v).ok()).and_then(|v| v.as_i64()).unwrap_or(0);
    let metric = measurement != 0;
    let dimtad = 1;
    let dimgap = if metric { 0.625 } else { 0.0625 };
    let dimscale = 1.0;

    let text_width = num("text_width", 1.0);
    let mut hook = ns.attr("horizontal_direction").map(|v| vec_of(&v)).unwrap_or(Vec3::from_xyz(1.0, 0.0, 0.0));
    if int("annotation_type", 0) == 0 && int("has_hookline", 1) != 0 {
        if int("hookline_direction", 1) == 1 {
            hook = hook.neg();
        }
        if dimtad != 0 && text_width > 0.0 {
            let last = vertices[vertices.len() - 1];
            vertices.push(last.add(hook.mul(dimgap * dimscale + text_width)));
        }
    }

    let mut base: Vec<(String, Value)> = GRAPHIC_PROPERTIES
        .iter()
        .filter(|k| ns.hasattr(k))
        .filter_map(|k| ns.attr(k).ok().map(|v| (k.to_string(), v)))
        .collect();
    let mut color = ns.attr("color").ok().filter(|v| !v.is_null()).unwrap_or(json!(256));
    if color.as_i64() == Some(BYBLOCK) {
        color = json!(int("block_color", 0));
    }
    let linetype = ns.attr("linetype").ok().filter(|v| !v.is_null()).unwrap_or(json!("BYLAYER"));
    let lineweight = ns.attr("lineweight").ok().filter(|v| !v.is_null()).unwrap_or(json!(-1));
    base = with(&base, vec![("color", color), ("linetype", linetype), ("lineweight", lineweight)]);

    let mut out = Vec::new();
    if int("path_type", 0) == 1 {
        let start = vertices[1].sub(vertices[0]);
        let end = vertices[vertices.len() - 1].sub(vertices[vertices.len() - 2]);
        let spline = dxf_math::bspline::fit_points_to_cad_cv(&vertices, Some(&[start, end])).map_err(|_| PyErr::ValueError)?;
        let weights = spline.weight_list();
        let mut view = virt(
            "SPLINE",
            vec![
                ("layer".to_string(), json!("0")),
                ("degree".to_string(), json!(spline.degree())),
                ("flags".to_string(), json!(if weights.is_empty() { 0 } else { SPLINE_RATIONAL })),
            ],
        );
        view["spline"] = json!({
            "control": spline.control_points().iter().map(|p| xyz(*p)).collect::<Vec<_>>(),
            "knots": spline.knot_list(),
            "weights": weights,
        });
        out.push(view);
    } else {
        let mut prev = vertices[0];
        for vertex in &vertices[1..] {
            check_linetype(doc, &base)?;
            out.push(virt("LINE", with(&base, vec![("start", xyz(prev)), ("end", xyz(*vertex))])));
            prev = *vertex;
        }
    }

    if int("has_arrowhead", 1) == 0 {
        return Ok(Value::Array(out));
    }
    let name = arrow_override(doc, id)?;
    let size = if metric { 2.5 } else { 0.1875 } * dimscale;
    let rotation = vertices[0].sub(vertices[1]).angle_deg();
    let user_block = !name.is_empty() && doc.tables.has(BLOCK_RECORD, &PyVal::Str(name.clone()))?;
    if user_block {
        let record = doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.clone()))?[0];
        let rotation_value = json!(rotation);
        let scale = json!(size);
        let insert_attribs = with(
            &base,
            vec![
                ("insert", xyz(vertices[0])),
                ("rotation", rotation_value),
                ("xscale", scale.clone()),
                ("yscale", scale.clone()),
                ("zscale", scale),
            ],
        );
        check_linetype(doc, &base)?;
        for entity in insert_virtual_entities(doc, record, &name, insert_attribs)? {
            out.push(exploded_view(&entity));
        }
        return Ok(Value::Array(out));
    }
    check_linetype(doc, &base)?;
    for entity in arrows::virtual_entities(&name, (vertices[0].x, vertices[0].y), size, rotation) {
        out.push(arrow_view(&entity, &base)?);
    }
    Ok(Value::Array(out))
}

// ------------------------------------------------------- ATTRIB / ATTDEF

fn mtext_of(doc: &mut Drawing, attribs: &[(String, Value)], text: &str) -> Res<Id> {
    let id = factories::new_virtual(&mut doc.tables.db, "MTEXT", &pyvals(attribs)?)?;
    doc.tables.db.alive_mut(id)?.extra.text = Some(text.to_string());
    Ok(id)
}

/// `attrib.set_mtext(MText.new(dxfattribs=attribs, text=text), graphic_properties)`
pub fn set_mtext(doc: &mut Drawing, id: Id, text: &str, attribs: &[(String, Value)], graphic: bool) -> Res<()> {
    let mtext = mtext_of(doc, attribs, text)?;
    apply_mtext(doc, id, mtext, graphic)
}

fn apply_mtext(doc: &mut Drawing, id: Id, mtext: Id, graphic: bool) -> Res<()> {
    let db = &mut doc.tables.db;
    let source = db.alive(mtext)?;
    let items = source.entity.ns.ordered_items();
    let content = source.extra.text.clone().unwrap_or_default();
    let ns = &source.entity.ns;
    let get = |key: &str| ns.attr(key).ok().filter(|v| !v.is_null());
    let insert = get("insert").map(|v| vec_of(&v)).unwrap_or(Vec3::from_xyz(0.0, 0.0, 0.0));
    let z_axis = Vec3::from_xyz(0.0, 0.0, 1.0);
    let extrusion = get("extrusion").map(|v| vec_of(&v)).unwrap_or(z_axis);
    let direction = if ns.hasattr("text_direction") {
        vec_of(&ns.attr("text_direction").map_err(ns_err)?)
    } else if ns.hasattr("rotation") {
        let rotation = ns.attr("rotation").map_err(ns_err)?.as_f64().unwrap_or(0.0);
        Ocs::new(extrusion).to_wcs(Vec3::from_deg_angle(rotation, 1.0))
    } else {
        Vec3::from_xyz(1.0, 0.0, 0.0)
    };
    let attachment = get("attachment_point").and_then(|v| v.as_i64()).unwrap_or(1);
    let style = get("style").unwrap_or(json!("Standard"));
    let height = get("char_height").unwrap_or(json!(2.5));
    let props: Vec<(String, Value)> = if graphic {
        GRAPHIC_PROPERTIES.iter().filter(|k| ns.hasattr(k)).filter_map(|k| ns.attr(k).ok().map(|v| (k.to_string(), v))).collect()
    } else {
        Vec::new()
    };

    let host = db.alive_mut(id)?;
    if host.extra.embedded.is_none() {
        let schema = def_of("MTEXT").ok_or(PyErr::Unsupported)?.schema.clone();
        host.extra.embedded = Some(Embedded { ns: Namespace::new(schema), text: String::new() });
    }
    let embedded = host.extra.embedded.as_mut().ok_or(PyErr::TypeError)?;
    embedded.text = content.clone();
    for (key, value) in &items {
        if EMBEDDED_KEYS.contains(&key.as_str()) {
            embedded.ns.set(key, value.clone()).map_err(ns_err)?;
        }
    }

    let lines = dxf_tools::texthelp::fast_plain_mtext(&content, true);
    if let Some(first) = lines.first() {
        db.set_ns(id, "text", json!(first))?;
    }
    let normalized_extrusion = extrusion.normalize(1.0);
    let (location, rotation) = if extrusion.isclose(z_axis, 1e-9, 1e-12) {
        (insert, direction.angle_deg())
    } else {
        let ocs = Ocs::new(extrusion);
        (ocs.from_wcs(insert), ocs.from_wcs(direction).angle_deg())
    };
    db.set_ns(id, "insert", xyz(location))?;
    db.set_ns(id, "rotation", json!(rotation))?;
    db.set_ns(id, "extrusion", xyz(normalized_extrusion))?;
    db.set_ns(id, "align_point", xyz(location))?;
    let (halign, valign) = ALIGN_FLAGS.get((attachment - 1).max(-1) as usize).copied().unwrap_or((0, 3));
    db.set_ns(id, "halign", json!(halign))?;
    db.set_ns(id, "valign", json!(valign))?;
    let attribute_type = if db.alive(id)?.entity.dxftype == "ATTRIB" { ATTRIB_TYPE_MULTI_LINE } else { ATTDEF_TYPE_MULTI_LINE };
    db.set_ns(id, "attribute_type", json!(attribute_type))?;
    db.set_ns(id, "style", style)?;
    db.set_ns(id, "height", height)?;
    let host_ns = &mut db.alive_mut(id)?.entity.ns;
    for key in ["width", "oblique", "text_generation_flag"] {
        host_ns.discard(key);
    }
    for (key, value) in props {
        db.set_ns(id, &key, value)?;
    }
    Ok(())
}

pub fn discard_mtext(doc: &mut Drawing, id: Id) -> Res<()> {
    doc.tables.db.alive_mut(id)?.extra.embedded = None;
    doc.tables.db.set_ns(id, "attribute_type", json!(ATTRIB_TYPE_SINGLE_LINE))
}

/// `BaseAttrib.virtual_mtext_entity()` (with the graphic properties of the host).
pub fn virtual_mtext(doc: &mut Drawing, id: Id, with_host: bool) -> Res<Id> {
    let db = &doc.tables.db;
    let record = db.alive(id)?;
    let embedded = record.extra.embedded.as_ref().ok_or(PyErr::TypeError)?;
    let mut items = embedded.ns.ordered_items();
    let text = embedded.text.clone();
    if with_host {
        let ns = &record.entity.ns;
        for key in GRAPHIC_PROPERTIES.iter().filter(|k| ns.hasattr(k)) {
            items.push((key.to_string(), ns.attr(key).map_err(ns_err)?));
        }
    }
    let mtext = factories::new_virtual(&mut doc.tables.db, "MTEXT", &Vec::new())?;
    for (key, value) in items {
        doc.tables.db.set_ns(mtext, &key, value)?;
    }
    doc.tables.db.alive_mut(mtext)?.extra.text = Some(text);
    Ok(mtext)
}

pub fn virtual_mtext_view(doc: &mut Drawing, id: Id) -> Res<Value> {
    let mtext = virtual_mtext(doc, id, true)?;
    world::entity_view(&doc.tables, mtext)
}

pub fn plain_mtext(doc: &Drawing, id: Id) -> Res<String> {
    match &doc.tables.db.alive(id)?.extra.embedded {
        Some(embedded) => Ok(dxf_tools::texthelp::fast_plain_mtext(&embedded.text, false).join("\n")),
        None => Ok(String::new()),
    }
}

/// `BaseAttrib.transform(m)`
pub fn transform(doc: &mut Drawing, id: Id, m: &Matrix44) -> Res<()> {
    if doc.tables.db.alive(id)?.extra.embedded.is_none() {
        return crate::blockref::transform_attrib(&mut doc.tables.db, id, m);
    }
    let mtext = virtual_mtext(doc, id, false)?;
    let record = doc.tables.db.alive(mtext)?;
    let attribs: serde_json::Map<String, Value> = record.entity.ns.ordered_items().into_iter().filter(|(k, _)| k != "handle" && k != "owner").collect();
    let mut entity = json!({"type": "MTEXT", "attribs": attribs, "text": record.extra.text.clone().unwrap_or_default()});
    dxf_entity::explode::transform_entity(&mut entity, m).map_err(|e| py_err(&e))?;
    let moved: Vec<(String, Value)> = entity["attribs"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    let text = entity["text"].as_str().unwrap_or("").to_string();
    let transformed = mtext_of(doc, &moved, &text)?;
    apply_mtext(doc, id, transformed, false)
}

#[cfg(test)]
mod attdef_extrusion_tests {
    use super::*;
    use crate::tables::BLOCK_RECORD;

    fn attdef_doc() -> (Drawing, Id) {
        let mut doc = Drawing::new("R2018").unwrap();
        let layout = doc.tables.get(BLOCK_RECORD, &PyVal::Str("*Model_Space".to_string())).unwrap()[0];
        let id = crate::factories_more::add_attdef(&mut doc, layout, "T").unwrap();
        (doc, id)
    }

    fn attr(doc: &Drawing, id: Id, key: &str) -> Value {
        doc.tables.db.alive(id).unwrap().entity.ns.attr(key).unwrap_or(Value::Null)
    }

    fn mtext_attribs(pairs: &[(&str, Value)]) -> Vec<(String, Value)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn set_host(doc: &mut Drawing, id: Id, pairs: &[(&str, Value)]) {
        for (key, value) in pairs {
            doc.tables.db.set_ns(id, key, value.clone()).unwrap();
        }
    }

    #[test]
    fn set_mtext_assigns_explicit_default_z_host_extrusion() {
        let (mut doc, id) = attdef_doc();
        set_mtext(
            &mut doc,
            id,
            "a\\Pb",
            &mtext_attribs(&[("insert", json!([1.0, 2.0, 3.0]))]),
            true,
        )
        .unwrap();
        let ns = &doc.tables.db.alive(id).unwrap().entity.ns;
        assert!(ns.hasattr("extrusion"));
        assert_eq!(attr(&doc, id, "extrusion"), json!([0.0, 0.0, 1.0]));
        assert_eq!(attr(&doc, id, "insert"), json!([1.0, 2.0, 3.0]));
        assert_eq!(attr(&doc, id, "align_point"), json!([1.0, 2.0, 3.0]));
        assert_eq!(attr(&doc, id, "rotation"), json!(0.0));
        assert_eq!(attr(&doc, id, "halign"), json!(0));
        assert_eq!(attr(&doc, id, "valign"), json!(3));
        assert_eq!(attr(&doc, id, "attribute_type"), json!(4));
        assert_eq!(attr(&doc, id, "text"), json!("a"));

        let (mut doc, id) = attdef_doc();
        set_mtext(
            &mut doc,
            id,
            "a\\Pb",
            &mtext_attribs(&[("extrusion", json!([0.0, 0.0, 0.0])), ("insert", json!([1.0, 2.0, 3.0]))]),
            true,
        )
        .unwrap();
        assert_eq!(attr(&doc, id, "extrusion"), json!([0.0, 0.0, 1.0]));
    }

    #[test]
    fn set_mtext_overwrites_existing_non_z_host_extrusion_with_default_z() {
        let (mut doc, id) = attdef_doc();
        set_host(
            &mut doc,
            id,
            &[
                ("extrusion", json!([0.0, 1.0, 0.0])),
                ("insert", json!([1.25, -2.5, 3.75])),
                ("rotation", json!(45.0)),
                ("halign", json!(1)),
                ("valign", json!(2)),
                ("text", json!("host")),
            ],
        );
        set_mtext(
            &mut doc,
            id,
            "sem\\Pline",
            &mtext_attribs(&[
                ("insert", json!([4.5, 5.5, 6.5])),
                ("rotation", json!(30.0)),
                ("attachment_point", json!(5)),
            ]),
            true,
        )
        .unwrap();
        assert_eq!(attr(&doc, id, "extrusion"), json!([0.0, 0.0, 1.0]));
        assert_eq!(attr(&doc, id, "insert"), json!([4.5, 5.5, 6.5]));
        assert_eq!(attr(&doc, id, "align_point"), json!([4.5, 5.5, 6.5]));
        assert_eq!(attr(&doc, id, "rotation"), json!(29.999999999999996));
        assert_eq!(attr(&doc, id, "halign"), json!(1));
        assert_eq!(attr(&doc, id, "valign"), json!(2));
    }

    #[test]
    fn set_mtext_normalizes_nonunit_and_preserves_ocs_geometry() {
        let (mut doc, id) = attdef_doc();
        set_mtext(
            &mut doc,
            id,
            "sem\\Pline",
            &mtext_attribs(&[
                ("extrusion", json!([0.0, 0.0, 2.0])),
                ("insert", json!([1.0, 2.0, 3.0])),
                ("text_direction", json!([2.0, 0.0, 0.0])),
            ]),
            true,
        )
        .unwrap();
        assert_eq!(attr(&doc, id, "extrusion"), json!([0.0, 0.0, 1.0]));
        assert_eq!(attr(&doc, id, "insert"), json!([1.0, 2.0, 3.0]));
        assert_eq!(attr(&doc, id, "rotation"), json!(0.0));

        let (mut doc, id) = attdef_doc();
        set_mtext(
            &mut doc,
            id,
            "sem\\Pline",
            &mtext_attribs(&[
                ("extrusion", json!([0.0, 2.0, 0.0])),
                ("insert", json!([1.0, 2.0, 3.0])),
                ("text_direction", json!([1.0, 0.0, 0.0])),
            ]),
            true,
        )
        .unwrap();
        assert_eq!(attr(&doc, id, "extrusion"), json!([0.0, 1.0, 0.0]));
        assert_eq!(attr(&doc, id, "insert"), json!([-1.0, 3.0, 2.0]));
        assert_eq!(attr(&doc, id, "align_point"), json!([-1.0, 3.0, 2.0]));
        assert_eq!(attr(&doc, id, "rotation"), json!(180.0));

        let (mut doc, id) = attdef_doc();
        set_mtext(
            &mut doc,
            id,
            "sem\\Pline",
            &mtext_attribs(&[
                ("extrusion", json!([0.0, 2.0, 0.0])),
                ("insert", json!([1.0, 2.0, 3.0])),
                ("rotation", json!(30.0)),
                ("attachment_point", json!(5)),
            ]),
            true,
        )
        .unwrap();
        assert_eq!(attr(&doc, id, "extrusion"), json!([0.0, 1.0, 0.0]));
        assert_eq!(attr(&doc, id, "insert"), json!([-1.0, 3.0, 2.0]));
        assert_eq!(attr(&doc, id, "rotation"), json!(29.999999999999996));
        assert_eq!(attr(&doc, id, "halign"), json!(1));
        assert_eq!(attr(&doc, id, "valign"), json!(2));

        let (mut doc, id) = attdef_doc();
        set_mtext(
            &mut doc,
            id,
            "sem\\Pline",
            &mtext_attribs(&[
                ("extrusion", json!([0.0, 1.0, 0.0])),
                ("insert", json!([1.0, 2.0, 3.0])),
                ("rotation", json!(0.0)),
            ]),
            true,
        )
        .unwrap();
        assert_eq!(attr(&doc, id, "extrusion"), json!([0.0, 1.0, 0.0]));
        assert_eq!(attr(&doc, id, "insert"), json!([-1.0, 3.0, 2.0]));
        assert_eq!(attr(&doc, id, "rotation"), json!(0.0));
    }

    #[test]
    fn set_mtext_error_ordering_leaves_host_unchanged() {
        for attribs in [
            vec![("insert".to_string(), json!([1.5, 2.5, 0.0])), ("style".to_string(), json!("BAD/STYLE"))],
            vec![("insert".to_string(), json!([1.5, 2.5, 0.0])), ("layer".to_string(), json!("BAD/LAYER"))],
        ] {
            let (mut doc, id) = attdef_doc();
            let before = doc.tables.db.alive(id).unwrap().entity.ns.ordered_items();
            let err = set_mtext(&mut doc, id, "sem", &attribs, true).unwrap_err();
            assert_eq!(err, PyErr::DxfValueError);
            let ns = &doc.tables.db.alive(id).unwrap().entity.ns;
            assert_eq!(ns.ordered_items(), before);
            assert!(!ns.hasattr("extrusion"));
        }
    }

    #[test]
    fn set_mtext_inserts_rotation_before_extrusion() {
        fn check(attribs: &[(&str, Value)], extrusion: Value, insert: Value, rotation: Value) {
            let (mut doc, id) = attdef_doc();
            let ns = &mut doc.tables.db.alive_mut(id).unwrap().entity.ns;
            ns.discard("rotation");
            ns.discard("extrusion");
            let before: Vec<String> = doc.tables.db.alive(id).unwrap().entity.ns.ordered_items().into_iter().map(|(k, _)| k).collect();
            assert!(!before.contains(&"rotation".to_string()));
            assert!(!before.contains(&"extrusion".to_string()));
            set_mtext(&mut doc, id, "sem\\Pline", &mtext_attribs(attribs), true).unwrap();
            let ns = &doc.tables.db.alive(id).unwrap().entity.ns;
            let after: Vec<String> = ns.ordered_items().into_iter().map(|(k, _)| k).collect();
            let rotation_index = after.iter().position(|k| k == "rotation").unwrap();
            let extrusion_index = after.iter().position(|k| k == "extrusion").unwrap();
            assert!(rotation_index < extrusion_index, "rotation must precede extrusion: {after:?}");
            let retained: Vec<String> = after.into_iter().filter(|k| before.contains(k)).collect();
            assert_eq!(retained, before);
            assert_eq!(attr(&doc, id, "extrusion"), extrusion);
            assert_eq!(attr(&doc, id, "insert"), insert);
            assert_eq!(attr(&doc, id, "rotation"), rotation);
        }
        check(
            &[("insert", json!([1.0, 2.0, 3.0]))],
            json!([0.0, 0.0, 1.0]),
            json!([1.0, 2.0, 3.0]),
            json!(0.0),
        );
        check(
            &[
                ("extrusion", json!([0.0, 2.0, 0.0])),
                ("insert", json!([1.0, 2.0, 3.0])),
                ("text_direction", json!([1.0, 0.0, 0.0])),
            ],
            json!([0.0, 1.0, 0.0]),
            json!([-1.0, 3.0, 2.0]),
            json!(180.0),
        );
        for extrusion in [json!([0.0, 0.0, 1.0]), json!([0.0, 2.0, 0.0])] {
            let (mut doc, id) = attdef_doc();
            let before = doc.tables.db.alive(id).unwrap().entity.ns.ordered_items();
            let attribs = mtext_attribs(&[
                ("extrusion", extrusion),
                ("insert", json!([1.5, 2.5, 0.0])),
                ("layer", json!("BAD/LAYER")),
            ]);
            let err = set_mtext(&mut doc, id, "sem", &attribs, true).unwrap_err();
            assert_eq!(err, PyErr::DxfValueError);
            let ns = &doc.tables.db.alive(id).unwrap().entity.ns;
            assert_eq!(ns.ordered_items(), before);
            assert!(!ns.hasattr("extrusion"));
        }
    }
}
