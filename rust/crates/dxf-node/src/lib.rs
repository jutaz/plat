//! Node.js binding over `dxf_facade::Facade`.
//!
//! `DxfDocument` owns the facade behind `Arc<Mutex<_>>`; `DxfLayout` and
//! `DxfEntity` are cheap proxies (document ref + layout name / handle) that
//! share it, so edits through any of them are visible everywhere.
//!
//! Errors: a `FacadeError` becomes a JS `Error` whose `message` is
//! `"<kind>: <message>"`, where `kind` is the Python exception-type name the
//! oracle raises (`KeyError`, `DXFValueError`, ...). Match with `/^KeyError:/`.

use dxf_facade::dim_entities::{
    AlignedDimParams, Angular2LParams, Curved3PParams, CurvedCraParams, DimOptions, LinearDimParams, OrdinateDimParams,
    RadialDimParams,
};
use dxf_facade::hatch_entities::{HatchEdge, HatchFill, HatchGradient, HatchParams, HatchPath};
use dxf_facade::mleader_entities::{MLeaderContent, MLeaderParams};
use dxf_facade::entities::{
    ArcParams, CircleParams, CommonAttribs, EllipseParams, Face3dParams, InsertParams, LineParams,
    LwPolylineParams, MTextParams, PointParams, QuadParams, SolidParams, SplineParams, TextParams,
    TraceParams,
};
use dxf_facade::core::Facade;
use dxf_facade::{EntityView, FacadeError};
use napi::bindgen_prelude::Uint8Array;
use napi_derive::napi;
use serde_json::Value;
use std::sync::{Arc, Mutex, MutexGuard};

const DEFAULT_VERSION: &str = "R2018";
const DEFAULT_LAYER: &str = "0";
const DEFAULT_STYLE: &str = "Standard";
const DEFAULT_TEXT_HEIGHT: f64 = 2.5;
const DEFAULT_MTEXT_ATTACHMENT: i64 = 1;
const QUAD_VERTICES: usize = 4;

type Shared = Arc<Mutex<Facade>>;

fn to_napi(e: FacadeError) -> napi::Error {
    napi::Error::from_reason(format!("{}: {}", e.kind, e.message))
}

fn value_error(message: String) -> napi::Error {
    napi::Error::from_reason(format!("ValueError: {message}"))
}


fn point(name: &str, v: &[f64]) -> napi::Result<[f64; 3]> {
    match v {
        [x, y] => Ok([*x, *y, 0.0]),
        [x, y, z] => Ok([*x, *y, *z]),
        _ => Err(value_error(format!("{name} needs 2 or 3 numbers"))),
    }
}

fn points(name: &str, v: &[Vec<f64>]) -> napi::Result<Vec<[f64; 3]>> {
    v.iter().map(|p| point(name, p)).collect()
}

fn quad(name: &str, v: &[Vec<f64>]) -> napi::Result<[[f64; 3]; 4]> {
    let pts = points(name, v)?;
    <[[f64; 3]; QUAD_VERTICES]>::try_from(pts).map_err(|_| value_error(format!("{name} needs exactly 4 points")))
}

fn lock(shared: &Shared) -> napi::Result<MutexGuard<'_, Facade>> {
    shared
        .lock()
        .map_err(|_| napi::Error::from_reason("Error: document lock poisoned"))
}

/// Attributes every graphical entity accepts.
#[napi(object)]
#[derive(Default)]
pub struct EntityAttribs {
    /// Layer name; defaults to `"0"`.
    pub layer: Option<String>,
    /// ACI colour index (0 = BYBLOCK, 256 = BYLAYER).
    pub color: Option<i64>,
    pub linetype: Option<String>,
}

fn common(a: Option<EntityAttribs>) -> CommonAttribs {
    let a = a.unwrap_or_default();
    CommonAttribs { layer: a.layer.unwrap_or_else(|| DEFAULT_LAYER.to_string()), color: a.color, linetype: a.linetype }
}

fn common_of(layer: Option<String>, color: Option<i64>, linetype: Option<String>) -> CommonAttribs {
    common(Some(EntityAttribs { layer, color, linetype }))
}

#[napi(object)]
pub struct EllipseOptions {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    /// Minor/major axis ratio, 0 < ratio <= 1. Defaults to 1.
    pub ratio: Option<f64>,
}

#[napi(object)]
pub struct TextOptions {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    /// Defaults to 2.5.
    pub height: Option<f64>,
    pub halign: Option<i64>,
    pub valign: Option<i64>,
    /// Degrees.
    pub rotation: Option<f64>,
    /// Text style name; defaults to `"Standard"`.
    pub style: Option<String>,
}

#[napi(object)]
pub struct MTextOptions {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    /// Defaults to 2.5.
    pub char_height: Option<f64>,
    /// 1..9 (1 = top left); defaults to 1.
    pub attachment_point: Option<i64>,
    pub style: Option<String>,
    /// Reference rectangle width.
    pub width: Option<f64>,
}

#[napi(object)]
pub struct LwPolylineOptions {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    pub closed: Option<bool>,
    pub elevation: Option<f64>,
}

#[napi(object)]
pub struct SplineOptions {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    /// Defaults to 3.
    pub degree: Option<i64>,
}

#[napi(object)]
pub struct InsertOptions {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    /// Scale factors default to 1, rotation (degrees) to 0.
    pub xscale: Option<f64>,
    pub yscale: Option<f64>,
    pub zscale: Option<f64>,
    pub rotation: Option<f64>,
}

/// Options shared by every dimension builder.
#[napi(object)]
#[derive(Default)]
pub struct DimOpts {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    /// Unknown names silently fall back to `"Standard"`; default depends on the builder.
    pub dimstyle: Option<String>,
    /// `"<>"` (measurement, default), `" "` (none) or literal text.
    pub text: Option<String>,
    /// Degrees.
    pub text_rotation: Option<f64>,
    /// User defined text midpoint.
    pub location: Option<Vec<f64>>,
    /// `DimStyleOverride` attributes, e.g. `{ dimtxt: 0.5 }`.
    #[napi(ts_type = "Record<string, any>")]
    pub override_attribs: Option<Value>,
}

/// `addLinearDim` options: `angle` (degrees, default 0) plus the shared ones.
#[napi(object)]
#[derive(Default)]
pub struct LinearDimOptions {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    pub dimstyle: Option<String>,
    pub text: Option<String>,
    pub text_rotation: Option<f64>,
    pub location: Option<Vec<f64>>,
    #[napi(ts_type = "Record<string, any>")]
    pub override_attribs: Option<Value>,
    pub angle: Option<f64>,
}

/// Radius / diameter dimension: give `mpoint`, or `radius` + `angle` (degrees), or `location` + `radius`.
#[napi(object)]
#[derive(Default)]
pub struct RadialDimOptions {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    pub dimstyle: Option<String>,
    pub text: Option<String>,
    pub text_rotation: Option<f64>,
    pub location: Option<Vec<f64>>,
    #[napi(ts_type = "Record<string, any>")]
    pub override_attribs: Option<Value>,
    pub mpoint: Option<Vec<f64>>,
    pub radius: Option<f64>,
    pub angle: Option<f64>,
}

#[napi(object)]
#[derive(Default)]
pub struct OrdinateDimOptions {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    pub dimstyle: Option<String>,
    pub text: Option<String>,
    pub text_rotation: Option<f64>,
    pub location: Option<Vec<f64>>,
    #[napi(ts_type = "Record<string, any>")]
    pub override_attribs: Option<Value>,
    /// Origin of the ordinate coordinate system; default `[0, 0, 0]`.
    pub origin: Option<Vec<f64>>,
    /// Degrees.
    pub rotation: Option<f64>,
}

fn dim_opts(
    (layer, color, linetype): (Option<String>, Option<i64>, Option<String>),
    dimstyle: Option<String>,
    text: Option<String>,
    text_rotation: Option<f64>,
    location: Option<Vec<f64>>,
    override_attribs: Option<Value>,
) -> napi::Result<DimOptions> {
    let mut o = DimOptions { common: common_of(layer, color, linetype), dimstyle, text_rotation, ..DimOptions::default() };
    if let Some(t) = text {
        o.text = t;
    }
    if let Some(l) = location {
        o.location = Some(point("location", &l)?);
    }
    match override_attribs {
        None | Some(Value::Null) => {}
        Some(Value::Object(map)) => o.override_attribs = map.into_iter().collect(),
        Some(_) => return Err(value_error("overrideAttribs must be an object".to_string())),
    }
    Ok(o)
}

impl DimOpts {
    fn build(self) -> napi::Result<DimOptions> {
        dim_opts((self.layer, self.color, self.linetype), self.dimstyle, self.text, self.text_rotation, self.location, self.override_attribs)
    }
}

/// Solid, pattern or gradient fill; `kind` is `"solid"` (default), `"pattern"` or `"gradient"`.
#[napi(object)]
pub struct HatchFillOptions {
    #[napi(ts_type = "'solid' | 'pattern' | 'gradient'")]
    pub kind: Option<String>,
    /// Pattern name (default `"ANSI31"`) or gradient type (default `"LINEAR"`).
    pub name: Option<String>,
    /// Pattern angle, degrees.
    pub angle: Option<f64>,
    /// Pattern scale, default 1.
    pub scale: Option<f64>,
    /// Gradient RGB triples.
    pub color1: Option<Vec<i64>>,
    pub color2: Option<Vec<i64>>,
    /// Gradient rotation, degrees.
    pub rotation: Option<f64>,
    pub centered: Option<f64>,
    pub one_color: Option<i64>,
    pub tint: Option<f64>,
}

/// Boundary edge; `kind` is `"line"`, `"arc"`, `"ellipse"` or `"spline"`. Angles in degrees.
#[napi(object)]
pub struct HatchEdgeOptions {
    #[napi(ts_type = "'line' | 'arc' | 'ellipse' | 'spline'")]
    pub kind: String,
    /// line
    pub start: Option<Vec<f64>>,
    pub end: Option<Vec<f64>>,
    /// arc / ellipse
    pub center: Option<Vec<f64>>,
    pub radius: Option<f64>,
    pub major: Option<Vec<f64>>,
    pub ratio: Option<f64>,
    pub start_angle: Option<f64>,
    pub end_angle: Option<f64>,
    pub counter_clockwise: Option<bool>,
    /// spline
    pub fit_points: Option<Vec<Vec<f64>>>,
    pub control_points: Option<Vec<Vec<f64>>>,
    pub knots: Option<Vec<f64>>,
    pub degree: Option<i64>,
}

/// Boundary path; `kind` is `"polyline"` (`points`, `bulges`, `closed`) or `"edge"` (`edges`).
#[napi(object)]
pub struct HatchPathOptions {
    #[napi(ts_type = "'polyline' | 'edge'")]
    pub kind: String,
    pub points: Option<Vec<Vec<f64>>>,
    pub bulges: Option<Vec<f64>>,
    pub closed: Option<bool>,
    /// Path type flags; default 1 (external).
    pub flags: Option<i64>,
    pub edges: Option<Vec<HatchEdgeOptions>>,
}

#[napi(object)]
#[derive(Default)]
pub struct HatchOptions {
    pub layer: Option<String>,
    /// Fill / pattern ACI; default 7.
    pub color: Option<i64>,
    pub linetype: Option<String>,
    pub elevation: Option<f64>,
    pub fill: Option<HatchFillOptions>,
    pub paths: Option<Vec<HatchPathOptions>>,
}

/// MULTILEADER content; `kind` is `"mtext"` (default), `"block"` or `"none"`.
#[napi(object)]
pub struct MLeaderContentOptions {
    #[napi(ts_type = "'mtext' | 'block' | 'none'")]
    pub kind: Option<String>,
    /// mtext
    pub text: Option<String>,
    pub color: Option<i64>,
    /// Unscaled; 0 / omitted = style value.
    pub char_height: Option<f64>,
    /// Text style name; omitted = style value.
    pub style: Option<String>,
    /// block: block name, `scale` (default 1), `alignment` 0 = extents center (default), 1 = insertion point.
    pub name: Option<String>,
    pub scale: Option<f64>,
    pub alignment: Option<i64>,
}

#[napi(object)]
#[derive(Default)]
pub struct MLeaderOptions {
    pub layer: Option<String>,
    pub color: Option<i64>,
    pub linetype: Option<String>,
    /// MLEADERSTYLE name; default `"Standard"`.
    pub style: Option<String>,
    pub content: Option<MLeaderContentOptions>,
    /// Horizontal connection type 0-8 / -1; default 1.
    pub connection: Option<i64>,
    pub scale: Option<f64>,
    /// 0 = no dogleg.
    pub dogleg_length: Option<f64>,
    pub landing_gap: Option<f64>,
    /// Font files for text measuring (default: bundled DejaVu).
    pub font_files: Option<Vec<String>>,
}

fn point2(name: &str, v: &[f64]) -> napi::Result<[f64; 2]> {
    match v {
        [x, y] | [x, y, _] => Ok([*x, *y]),
        _ => Err(value_error(format!("{name} needs 2 or 3 numbers"))),
    }
}

fn points2(name: &str, v: &[Vec<f64>]) -> napi::Result<Vec<[f64; 2]>> {
    v.iter().map(|p| point2(name, p)).collect()
}

fn required<T>(v: Option<T>, what: &str) -> napi::Result<T> {
    v.ok_or_else(|| value_error(format!("{what} is required")))
}

fn rgb(name: &str, v: Option<Vec<i64>>, default: [i64; 3]) -> napi::Result<[i64; 3]> {
    match v {
        None => Ok(default),
        Some(v) => <[i64; 3]>::try_from(v).map_err(|_| value_error(format!("{name} needs 3 numbers"))),
    }
}

fn hatch_fill(f: Option<HatchFillOptions>) -> napi::Result<HatchFill> {
    let Some(f) = f else { return Ok(HatchFill::Solid) };
    match f.kind.as_deref().unwrap_or("solid") {
        "solid" => Ok(HatchFill::Solid),
        "pattern" => Ok(HatchFill::Pattern {
            name: f.name.unwrap_or_else(|| DEFAULT_PATTERN.to_string()),
            angle: f.angle.unwrap_or(0.0),
            scale: f.scale.unwrap_or(1.0),
        }),
        "gradient" => {
            let d = HatchGradient::default();
            Ok(HatchFill::Gradient(HatchGradient {
                color1: rgb("color1", f.color1, d.color1)?,
                color2: rgb("color2", f.color2, d.color2)?,
                rotation: f.rotation.unwrap_or(d.rotation),
                centered: f.centered.unwrap_or(d.centered),
                one_color: f.one_color.unwrap_or(d.one_color),
                tint: f.tint.unwrap_or(d.tint),
                name: f.name.unwrap_or(d.name),
            }))
        }
        other => Err(value_error(format!("unknown fill kind '{other}'"))),
    }
}

fn hatch_edge(e: HatchEdgeOptions) -> napi::Result<HatchEdge> {
    let (start, end) = (e.start_angle.unwrap_or(0.0), e.end_angle.unwrap_or(FULL_CIRCLE_DEG));
    match e.kind.as_str() {
        "line" => Ok(HatchEdge::Line {
            start: point2("start", &required(e.start, "edge.start")?)?,
            end: point2("end", &required(e.end, "edge.end")?)?,
        }),
        "arc" => Ok(HatchEdge::Arc {
            center: point2("center", &required(e.center, "edge.center")?)?,
            radius: required(e.radius, "edge.radius")?,
            start,
            end,
            counter_clockwise: e.counter_clockwise,
        }),
        "ellipse" => Ok(HatchEdge::Ellipse {
            center: point2("center", &required(e.center, "edge.center")?)?,
            major: point2("major", &required(e.major, "edge.major")?)?,
            ratio: e.ratio.unwrap_or(1.0),
            start,
            end,
            counter_clockwise: e.counter_clockwise,
        }),
        "spline" => Ok(HatchEdge::Spline {
            fit_points: e.fit_points.map(|p| points2("fitPoints", &p)).transpose()?,
            control_points: e.control_points.map(|p| points2("controlPoints", &p)).transpose()?,
            knots: e.knots,
            degree: e.degree,
        }),
        other => Err(value_error(format!("unknown edge kind '{other}'"))),
    }
}

fn hatch_path(p: HatchPathOptions) -> napi::Result<HatchPath> {
    match p.kind.as_str() {
        "polyline" => Ok(HatchPath::Polyline {
            points: points2("points", &required(p.points, "path.points")?)?,
            bulges: p.bulges,
            closed: p.closed.unwrap_or(true),
            flags: p.flags,
        }),
        "edge" => Ok(HatchPath::Edge {
            edges: required(p.edges, "path.edges")?.into_iter().map(hatch_edge).collect::<napi::Result<_>>()?,
            flags: p.flags,
        }),
        other => Err(value_error(format!("unknown path kind '{other}'"))),
    }
}

fn mleader_content(c: Option<MLeaderContentOptions>) -> napi::Result<MLeaderContent> {
    let Some(c) = c else { return Ok(MLeaderContent::None) };
    match c.kind.as_deref().unwrap_or("mtext") {
        "mtext" => Ok(MLeaderContent::MText {
            text: required(c.text, "content.text")?,
            color: c.color,
            char_height: c.char_height.unwrap_or(0.0),
            style: c.style,
        }),
        "block" => Ok(MLeaderContent::Block {
            name: required(c.name, "content.name")?,
            color: c.color,
            scale: c.scale.unwrap_or(1.0),
            alignment: c.alignment.unwrap_or(0),
        }),
        "none" => Ok(MLeaderContent::None),
        other => Err(value_error(format!("unknown content kind '{other}'"))),
    }
}

const DEFAULT_PATTERN: &str = "ANSI31";
const FULL_CIRCLE_DEG: f64 = 360.0;

/// Axis-aligned bounding box in WCS. An empty layout yields `Infinity` corners.
#[napi(object)]
pub struct BBox {
    pub min: Vec<f64>,
    pub max: Vec<f64>,
}

/// An opened or new DXF document. Cheap to clone-by-reference via proxies.
#[napi]
pub struct DxfDocument {
    inner: Shared,
}

/// Parse DXF text (UTF-8 bytes) into a document.
#[napi]
pub fn load_dxf(bytes: Uint8Array) -> napi::Result<DxfDocument> {
    let facade = Facade::load(&bytes).map_err(to_napi)?;
    Ok(DxfDocument { inner: Arc::new(Mutex::new(facade)) })
}

/// `ezdxf.new(version)`; version like `"R2018"` or `"AC1032"` (default `"R2018"`).
#[napi]
pub fn new_dxf(version: Option<String>) -> napi::Result<DxfDocument> {
    let facade = Facade::new(version.as_deref().unwrap_or(DEFAULT_VERSION)).map_err(to_napi)?;
    Ok(DxfDocument { inner: Arc::new(Mutex::new(facade)) })
}

fn entities_of(shared: &Shared, views: Vec<EntityView>) -> Vec<DxfEntity> {
    views.into_iter().map(|v| DxfEntity { inner: shared.clone(), handle: v.handle }).collect()
}

fn bbox(b: dxf_facade::BBox) -> BBox {
    BBox { min: b.min.to_vec(), max: b.max.to_vec() }
}

#[napi]
impl DxfDocument {
    /// Serialise to DXF text.
    #[napi]
    pub fn write_string(&self) -> napi::Result<String> {
        lock(&self.inner)?.write_string().map_err(to_napi)
    }

    /// Layout names (original case, insertion order), e.g. `["Model", "Layout1"]`.
    #[napi]
    pub fn layouts(&self) -> napi::Result<Vec<String>> {
        lock(&self.inner)?.layouts().map_err(to_napi)
    }

    /// Proxy for a layout (or block) by name; throws `KeyError` if unknown.
    #[napi]
    pub fn layout(&self, name: String) -> napi::Result<DxfLayout> {
        lock(&self.inner)?.entities(&name).map_err(to_napi)?;
        Ok(DxfLayout { inner: self.inner.clone(), name })
    }

    /// Shortcut for `layout("Model")`.
    #[napi]
    pub fn modelspace(&self) -> DxfLayout {
        DxfLayout { inner: self.inner.clone(), name: "Model".to_string() }
    }

    /// Entity proxy by handle; throws `KeyError` if unknown.
    #[napi]
    pub fn entity(&self, handle: String) -> napi::Result<DxfEntity> {
        let view = lock(&self.inner)?.entity(&handle).map_err(to_napi)?;
        Ok(DxfEntity { inner: self.inner.clone(), handle: view.handle })
    }

    /// Entity query (`EntityQuery` selector syntax) over a layout (default modelspace).
    #[napi]
    pub fn query(&self, selector: String, layout: Option<String>) -> napi::Result<Vec<DxfEntity>> {
        let views = lock(&self.inner)?.query(&selector, layout.as_deref()).map_err(to_napi)?;
        Ok(entities_of(&self.inner, views))
    }

    /// Precise bounding box of a layout (default modelspace).
    #[napi]
    pub fn extents(&self, layout: Option<String>) -> napi::Result<BBox> {
        lock(&self.inner)?.extents(layout.as_deref()).map(bbox).map_err(to_napi)
    }

    /// Header variable, e.g. `header("$ACADVER")`.
    #[napi(ts_return_type = "any")]
    pub fn header(&self, name: String) -> napi::Result<Value> {
        lock(&self.inner)?.header(&name).map_err(to_napi)
    }

    #[napi(ts_args_type = "name: string, value: any")]
    pub fn set_header(&self, name: String, value: Value) -> napi::Result<()> {
        lock(&self.inner)?.set_header(&name, value).map_err(to_napi)
    }

    /// `doc.blocks.new(name, base_point)`; returns a proxy for the block.
    #[napi]
    pub fn add_block(&self, name: String, base_point: Option<Vec<f64>>) -> napi::Result<DxfLayout> {
        let base = match base_point {
            Some(p) => point("basePoint", &p)?,
            None => [0.0; 3],
        };
        let name = lock(&self.inner)?.add_block(&name, base).map_err(to_napi)?;
        Ok(DxfLayout { inner: self.inner.clone(), name })
    }

    /// `doc.new_layout(name)` (paper space); throws `DXFValueError` for an existing name.
    #[napi]
    pub fn add_layout(&self, name: String) -> napi::Result<DxfLayout> {
        let name = lock(&self.inner)?.add_layout(&name).map_err(to_napi)?;
        Ok(DxfLayout { inner: self.inner.clone(), name })
    }

    // ---- tables -------------------------------------------------------

    #[napi]
    pub fn layer_names(&self) -> napi::Result<Vec<String>> {
        lock(&self.inner)?.layer_names().map_err(to_napi)
    }

    /// `attribs`: `color`, `linetype`, `lineweight`, `plot`, `true_color` + raw DXF attribs.
    #[napi(ts_args_type = "name: string, attribs?: Record<string, any>")]
    pub fn add_layer(&self, name: String, attribs: Option<Value>) -> napi::Result<()> {
        lock(&self.inner)?.add_layer(&name, attribs.unwrap_or(Value::Null)).map_err(to_napi)
    }

    /// Layer entry as an attribute object; throws `DXFTableEntryError` if missing.
    #[napi(ts_return_type = "Record<string, any>")]
    pub fn layer(&self, name: String) -> napi::Result<Value> {
        lock(&self.inner)?.layer(&name).map_err(to_napi)
    }

    #[napi(ts_args_type = "name: string, key: string, value: any")]
    pub fn set_layer_attrib(&self, name: String, key: String, value: Value) -> napi::Result<()> {
        lock(&self.inner)?.set_layer_attrib(&name, &key, value).map_err(to_napi)
    }

    #[napi]
    pub fn linetype_names(&self) -> napi::Result<Vec<String>> {
        lock(&self.inner)?.linetype_names().map_err(to_napi)
    }

    /// `attribs`: `pattern` (float array or complex-linetype string), `description`, `length`.
    #[napi(ts_args_type = "name: string, attribs?: Record<string, any>")]
    pub fn add_linetype(&self, name: String, attribs: Option<Value>) -> napi::Result<()> {
        lock(&self.inner)?.add_linetype(&name, attribs.unwrap_or(Value::Null)).map_err(to_napi)
    }

    #[napi(ts_return_type = "Record<string, any>")]
    pub fn linetype(&self, name: String) -> napi::Result<Value> {
        lock(&self.inner)?.linetype(&name).map_err(to_napi)
    }

    #[napi(ts_args_type = "name: string, key: string, value: any")]
    pub fn set_linetype_attrib(&self, name: String, key: String, value: Value) -> napi::Result<()> {
        lock(&self.inner)?.set_linetype_attrib(&name, &key, value).map_err(to_napi)
    }

    #[napi]
    pub fn style_names(&self) -> napi::Result<Vec<String>> {
        lock(&self.inner)?.style_names().map_err(to_napi)
    }

    /// `attribs.font` is required (`TypeError` otherwise).
    #[napi(ts_args_type = "name: string, attribs: Record<string, any>")]
    pub fn add_style(&self, name: String, attribs: Value) -> napi::Result<()> {
        lock(&self.inner)?.add_style(&name, attribs).map_err(to_napi)
    }

    #[napi(ts_return_type = "Record<string, any>")]
    pub fn style(&self, name: String) -> napi::Result<Value> {
        lock(&self.inner)?.style(&name).map_err(to_napi)
    }

    #[napi(ts_args_type = "name: string, key: string, value: any")]
    pub fn set_style_attrib(&self, name: String, key: String, value: Value) -> napi::Result<()> {
        lock(&self.inner)?.set_style_attrib(&name, &key, value).map_err(to_napi)
    }

    /// Generic lookup in any table (LAYER, LTYPE, STYLE, APPID, DIMSTYLE, UCS, VIEW, VPORT, BLOCK_RECORD).
    #[napi(ts_return_type = "Record<string, any>")]
    pub fn table_entry(&self, table: String, name: String) -> napi::Result<Value> {
        lock(&self.inner)?.get_table_entry(&table, &name).map_err(to_napi)
    }
}

fn curved_3p(base: Vec<f64>, center: Vec<f64>, p1: Vec<f64>, p2: Vec<f64>, options: Option<DimOpts>) -> napi::Result<Curved3PParams> {
    Ok(Curved3PParams {
        opts: options.unwrap_or_default().build()?,
        base: point("base", &base)?,
        center: point("center", &center)?,
        p1: point("p1", &p1)?,
        p2: point("p2", &p2)?,
    })
}

fn curved_cra(center: Vec<f64>, radius: f64, start_angle: f64, end_angle: f64, distance: f64, options: Option<DimOpts>) -> napi::Result<CurvedCraParams> {
    Ok(CurvedCraParams { opts: options.unwrap_or_default().build()?, center: point("center", &center)?, radius, start_angle, end_angle, distance })
}

fn radial(center: Vec<f64>, options: Option<RadialDimOptions>) -> napi::Result<RadialDimParams> {
    let o = options.unwrap_or_default();
    let opts = dim_opts((o.layer, o.color, o.linetype), o.dimstyle, o.text, o.text_rotation, o.location, o.override_attribs)?;
    let mpoint = o.mpoint.map(|m| point("mpoint", &m)).transpose()?;
    Ok(RadialDimParams { opts, center: point("center", &center)?, mpoint, radius: o.radius, angle: o.angle })
}

/// Modelspace, a paper-space layout or a block, addressed by name.
#[napi]
pub struct DxfLayout {
    inner: Shared,
    name: String,
}

#[napi]
impl DxfLayout {
    #[napi(getter)]
    pub fn name(&self) -> String {
        self.name.clone()
    }

    /// Entities in layout order.
    #[napi]
    pub fn entities(&self) -> napi::Result<Vec<DxfEntity>> {
        let views = lock(&self.inner)?.entities(&self.name).map_err(to_napi)?;
        Ok(entities_of(&self.inner, views))
    }

    #[napi]
    pub fn query(&self, selector: String) -> napi::Result<Vec<DxfEntity>> {
        let views = lock(&self.inner)?.query(&selector, Some(&self.name)).map_err(to_napi)?;
        Ok(entities_of(&self.inner, views))
    }

    #[napi]
    pub fn extents(&self) -> napi::Result<BBox> {
        lock(&self.inner)?.extents(Some(&self.name)).map(bbox).map_err(to_napi)
    }

    fn entity(&self, handle: String) -> DxfEntity {
        DxfEntity { inner: self.inner.clone(), handle }
    }

    /// Points are `[x, y]` or `[x, y, z]`. All `add*` methods return the new entity proxy.
    #[napi]
    pub fn add_line(&self, start: Vec<f64>, end: Vec<f64>, attribs: Option<EntityAttribs>) -> napi::Result<DxfEntity> {
        let p = LineParams { common: common(attribs), start: point("start", &start)?, end: point("end", &end)? };
        let h = lock(&self.inner)?.add_line(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    #[napi]
    pub fn add_point(&self, pos: Vec<f64>, attribs: Option<EntityAttribs>) -> napi::Result<DxfEntity> {
        let p = PointParams { common: common(attribs), pos: point("pos", &pos)? };
        let h = lock(&self.inner)?.add_point(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    #[napi]
    pub fn add_circle(&self, center: Vec<f64>, radius: f64, attribs: Option<EntityAttribs>) -> napi::Result<DxfEntity> {
        let p = CircleParams { common: common(attribs), center: point("center", &center)?, radius };
        let h = lock(&self.inner)?.add_circle(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    /// Angles in degrees, counter-clockwise.
    #[napi]
    pub fn add_arc(
        &self,
        center: Vec<f64>,
        radius: f64,
        start_angle: f64,
        end_angle: f64,
        attribs: Option<EntityAttribs>,
    ) -> napi::Result<DxfEntity> {
        let p = ArcParams { common: common(attribs), center: point("center", &center)?, radius, start_angle, end_angle };
        let h = lock(&self.inner)?.add_arc(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    /// `DXFVersionError` below R2000; `DXFValueError` for `|ratio| > 1` or a null major axis.
    #[napi]
    pub fn add_ellipse(&self, center: Vec<f64>, major_axis: Vec<f64>, options: Option<EllipseOptions>) -> napi::Result<DxfEntity> {
        let (layer, color, linetype, ratio) = match options {
            Some(o) => (o.layer, o.color, o.linetype, o.ratio),
            None => (None, None, None, None),
        };
        let p = EllipseParams {
            common: common_of(layer, color, linetype),
            center: point("center", &center)?,
            major_axis: point("majorAxis", &major_axis)?,
            ratio: ratio.unwrap_or(1.0),
        };
        let h = lock(&self.inner)?.add_ellipse(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    #[napi]
    pub fn add_text(&self, text: String, pos: Vec<f64>, options: Option<TextOptions>) -> napi::Result<DxfEntity> {
        let o = options.unwrap_or(TextOptions {
            layer: None,
            color: None,
            linetype: None,
            height: None,
            halign: None,
            valign: None,
            rotation: None,
            style: None,
        });
        let p = TextParams {
            common: common_of(o.layer, o.color, o.linetype),
            pos: point("pos", &pos)?,
            height: o.height.unwrap_or(DEFAULT_TEXT_HEIGHT),
            text,
            halign: o.halign.unwrap_or(0),
            valign: o.valign.unwrap_or(0),
            rotation: o.rotation.unwrap_or(0.0),
            style: o.style.unwrap_or_else(|| DEFAULT_STYLE.to_string()),
        };
        let h = lock(&self.inner)?.add_text(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    #[napi]
    pub fn add_mtext(&self, text: String, pos: Vec<f64>, options: Option<MTextOptions>) -> napi::Result<DxfEntity> {
        let o = options.unwrap_or(MTextOptions {
            layer: None,
            color: None,
            linetype: None,
            char_height: None,
            attachment_point: None,
            style: None,
            width: None,
        });
        let p = MTextParams {
            common: common_of(o.layer, o.color, o.linetype),
            pos: point("pos", &pos)?,
            char_height: o.char_height.unwrap_or(DEFAULT_TEXT_HEIGHT),
            text,
            attachment_point: o.attachment_point.unwrap_or(DEFAULT_MTEXT_ATTACHMENT),
            style: o.style.unwrap_or_else(|| DEFAULT_STYLE.to_string()),
            width: o.width,
        };
        let h = lock(&self.inner)?.add_mtext(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    /// Vertices are `[x, y]` (a third number is ignored).
    #[napi]
    pub fn add_lw_polyline(&self, points: Vec<Vec<f64>>, options: Option<LwPolylineOptions>) -> napi::Result<DxfEntity> {
        let o = options.unwrap_or(LwPolylineOptions { layer: None, color: None, linetype: None, closed: None, elevation: None });
        let xy = points
            .iter()
            .map(|p| match p.as_slice() {
                [x, y] | [x, y, _] => Ok([*x, *y]),
                _ => Err(value_error("points need 2 or 3 numbers each".to_string())),
            })
            .collect::<napi::Result<Vec<_>>>()?;
        let p = LwPolylineParams {
            common: common_of(o.layer, o.color, o.linetype),
            points: xy,
            closed: o.closed.unwrap_or(false),
            elevation: o.elevation,
        };
        let h = lock(&self.inner)?.add_lwpolyline(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    /// Spline through fit points.
    #[napi]
    pub fn add_spline(&self, fit_points: Vec<Vec<f64>>, options: Option<SplineOptions>) -> napi::Result<DxfEntity> {
        let o = options.unwrap_or(SplineOptions { layer: None, color: None, linetype: None, degree: None });
        let p = SplineParams {
            common: common_of(o.layer, o.color, o.linetype),
            fit_points: points("fitPoints", &fit_points)?,
            degree: o.degree,
        };
        let h = lock(&self.inner)?.add_spline(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    /// Block reference to block `block`.
    #[napi]
    pub fn add_insert(&self, block: String, pos: Vec<f64>, options: Option<InsertOptions>) -> napi::Result<DxfEntity> {
        let o = options.unwrap_or(InsertOptions {
            layer: None,
            color: None,
            linetype: None,
            xscale: None,
            yscale: None,
            zscale: None,
            rotation: None,
        });
        let p = InsertParams {
            common: common_of(o.layer, o.color, o.linetype),
            block,
            pos: point("pos", &pos)?,
            xscale: o.xscale.unwrap_or(1.0),
            yscale: o.yscale.unwrap_or(1.0),
            zscale: o.zscale.unwrap_or(1.0),
            rotation: o.rotation.unwrap_or(0.0),
        };
        let h = lock(&self.inner)?.add_insert(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    /// Exactly 4 vertices.
    #[napi]
    pub fn add_solid(&self, vertices: Vec<Vec<f64>>, attribs: Option<EntityAttribs>) -> napi::Result<DxfEntity> {
        let p: SolidParams = QuadParams { common: common(attribs), vertices: quad("vertices", &vertices)? };
        let h = lock(&self.inner)?.add_solid(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    #[napi]
    pub fn add_trace(&self, vertices: Vec<Vec<f64>>, attribs: Option<EntityAttribs>) -> napi::Result<DxfEntity> {
        let p: TraceParams = QuadParams { common: common(attribs), vertices: quad("vertices", &vertices)? };
        let h = lock(&self.inner)?.add_trace(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    #[napi(js_name = "add3dFace")]
    pub fn add_face3d(&self, vertices: Vec<Vec<f64>>, attribs: Option<EntityAttribs>) -> napi::Result<DxfEntity> {
        let p: Face3dParams = QuadParams { common: common(attribs), vertices: quad("vertices", &vertices)? };
        let h = lock(&self.inner)?.add_face3d(&self.name, p).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    // ---- dimensions / hatch / multileader -------------------------------

    fn add_with<F>(&self, build: F) -> napi::Result<DxfEntity>
    where
        F: FnOnce(&mut Facade, &str) -> Result<String, FacadeError>,
    {
        let h = build(&mut *lock(&self.inner)?, &self.name).map_err(to_napi)?;
        Ok(self.entity(h))
    }

    /// Horizontal/vertical/rotated dimension (`options.angle`, degrees). Returns the DIMENSION.
    #[napi]
    pub fn add_linear_dim(&self, base: Vec<f64>, p1: Vec<f64>, p2: Vec<f64>, options: Option<LinearDimOptions>) -> napi::Result<DxfEntity> {
        let o = options.unwrap_or_default();
        let opts = dim_opts((o.layer, o.color, o.linetype), o.dimstyle, o.text, o.text_rotation, o.location, o.override_attribs)?;
        let p = LinearDimParams { opts, base: point("base", &base)?, p1: point("p1", &p1)?, p2: point("p2", &p2)?, angle: o.angle.unwrap_or(0.0) };
        self.add_with(|f, l| f.add_linear_dim(l, p))
    }

    /// Dimension line parallel to `p1`-`p2` at `distance`.
    #[napi]
    pub fn add_aligned_dim(&self, p1: Vec<f64>, p2: Vec<f64>, distance: f64, options: Option<DimOpts>) -> napi::Result<DxfEntity> {
        let opts = options.unwrap_or_default().build()?;
        let p = AlignedDimParams { opts, p1: point("p1", &p1)?, p2: point("p2", &p2)?, distance };
        self.add_with(|f, l| f.add_aligned_dim(l, p))
    }

    /// Angle between two lines, each `[[x,y],[x,y]]`.
    #[napi(js_name = "addAngularDim2L")]
    pub fn add_angular_dim_2l(&self, base: Vec<f64>, line1: Vec<Vec<f64>>, line2: Vec<Vec<f64>>, options: Option<DimOpts>) -> napi::Result<DxfEntity> {
        let line = |name: &str, l: &[Vec<f64>]| -> napi::Result<([f64; 3], [f64; 3])> {
            match l {
                [a, b] => Ok((point(name, a)?, point(name, b)?)),
                _ => Err(value_error(format!("{name} needs exactly 2 points"))),
            }
        };
        let opts = options.unwrap_or_default().build()?;
        let p = Angular2LParams { opts, base: point("base", &base)?, line1: line("line1", &line1)?, line2: line("line2", &line2)? };
        self.add_with(|f, l| f.add_angular_dim_2l(l, p))
    }

    #[napi(js_name = "addAngularDim3P")]
    pub fn add_angular_dim_3p(&self, base: Vec<f64>, center: Vec<f64>, p1: Vec<f64>, p2: Vec<f64>, options: Option<DimOpts>) -> napi::Result<DxfEntity> {
        let p = curved_3p(base, center, p1, p2, options)?;
        self.add_with(|f, l| f.add_angular_dim_3p(l, p))
    }

    /// Center, radius and angles (degrees); `distance` is the dimension line offset from the arc.
    #[napi]
    pub fn add_angular_dim_cra(&self, center: Vec<f64>, radius: f64, start_angle: f64, end_angle: f64, distance: f64, options: Option<DimOpts>) -> napi::Result<DxfEntity> {
        let p = curved_cra(center, radius, start_angle, end_angle, distance, options)?;
        self.add_with(|f, l| f.add_angular_dim_cra(l, p))
    }

    #[napi(js_name = "addArcDim3P")]
    pub fn add_arc_dim_3p(&self, base: Vec<f64>, center: Vec<f64>, p1: Vec<f64>, p2: Vec<f64>, options: Option<DimOpts>) -> napi::Result<DxfEntity> {
        let p = curved_3p(base, center, p1, p2, options)?;
        self.add_with(|f, l| f.add_arc_dim_3p(l, p))
    }

    #[napi]
    pub fn add_arc_dim_cra(&self, center: Vec<f64>, radius: f64, start_angle: f64, end_angle: f64, distance: f64, options: Option<DimOpts>) -> napi::Result<DxfEntity> {
        let p = curved_cra(center, radius, start_angle, end_angle, distance, options)?;
        self.add_with(|f, l| f.add_arc_dim_cra(l, p))
    }

    /// Throws `ValueError` unless `mpoint`, `radius` + `angle`, or `location` + `radius` is given.
    #[napi]
    pub fn add_radius_dim(&self, center: Vec<f64>, options: Option<RadialDimOptions>) -> napi::Result<DxfEntity> {
        let p = radial(center, options)?;
        self.add_with(|f, l| f.add_radius_dim(l, p))
    }

    #[napi]
    pub fn add_diameter_dim(&self, center: Vec<f64>, options: Option<RadialDimOptions>) -> napi::Result<DxfEntity> {
        let p = radial(center, options)?;
        self.add_with(|f, l| f.add_diameter_dim(l, p))
    }

    /// Diameter dimension through two points on opposite sides of the circle.
    #[napi(js_name = "addDiameterDim2P")]
    pub fn add_diameter_dim_2p(&self, p1: Vec<f64>, p2: Vec<f64>, options: Option<DimOpts>) -> napi::Result<DxfEntity> {
        let opts = options.unwrap_or_default().build()?;
        let (p1, p2) = (point("p1", &p1)?, point("p2", &p2)?);
        self.add_with(|f, l| f.add_diameter_dim_2p(l, p1, p2, opts))
    }

    /// `dtype` 1 = x-type, 0 = y-type (`DXFValueError` otherwise).
    #[napi]
    pub fn add_ordinate_dim(&self, feature_location: Vec<f64>, offset: Vec<f64>, dtype: i64, options: Option<OrdinateDimOptions>) -> napi::Result<DxfEntity> {
        let o = options.unwrap_or_default();
        let opts = dim_opts((o.layer, o.color, o.linetype), o.dimstyle, o.text, o.text_rotation, o.location, o.override_attribs)?;
        let origin = match o.origin {
            Some(v) => point("origin", &v)?,
            None => [0.0; 3],
        };
        let p = OrdinateDimParams {
            opts,
            feature_location: point("featureLocation", &feature_location)?,
            offset: point("offset", &offset)?,
            dtype,
            origin,
            rotation: o.rotation.unwrap_or(0.0),
        };
        self.add_with(|f, l| f.add_ordinate_dim(l, p))
    }

    /// Solid by default; `fill` selects pattern/gradient, `paths` the boundary. Requires R2000+.
    #[napi]
    pub fn add_hatch(&self, options: Option<HatchOptions>) -> napi::Result<DxfEntity> {
        let o = options.unwrap_or_default();
        let paths = o.paths.unwrap_or_default().into_iter().map(hatch_path).collect::<napi::Result<Vec<_>>>()?;
        let p = HatchParams { common: common_of(o.layer, o.color, o.linetype), elevation: o.elevation, fill: hatch_fill(o.fill)?, paths };
        self.add_with(|f, l| f.add_hatch(l, p))
    }

    /// `leaderPoints`: first = arrow target, last = end of the leader (dogleg start); at least 2.
    #[napi]
    pub fn add_multileader(&self, leader_points: Vec<Vec<f64>>, options: Option<MLeaderOptions>) -> napi::Result<DxfEntity> {
        let o = options.unwrap_or_default();
        let p = MLeaderParams {
            common: common_of(o.layer, o.color, o.linetype),
            style: o.style.unwrap_or_else(|| DEFAULT_STYLE.to_string()),
            leader_points: points("leaderPoints", &leader_points)?,
            content: mleader_content(o.content)?,
            connection: o.connection,
            scale: o.scale,
            dogleg_length: o.dogleg_length,
            landing_gap: o.landing_gap,
            font_files: o.font_files.unwrap_or_default(),
        };
        self.add_with(|f, l| f.add_multileader(l, p))
    }
}

/// One entity, addressed by handle. Reads are live; `attribs` is a fresh snapshot.
#[napi]
pub struct DxfEntity {
    inner: Shared,
    handle: String,
}

#[napi]
impl DxfEntity {
    #[napi(getter)]
    pub fn handle(&self) -> String {
        self.handle.clone()
    }

    /// DXF type name (`"LINE"`, `"LWPOLYLINE"`, ...). Throws `AttributeError` once deleted.
    #[napi(getter)]
    pub fn dxftype(&self) -> napi::Result<String> {
        Ok(lock(&self.inner)?.entity(&self.handle).map_err(to_napi)?.dxftype)
    }

    /// Full DXF attributes (3D points as `[x, y, z]`); LWPOLYLINE adds `points`, MTEXT adds `text`.
    #[napi(getter, ts_return_type = "Record<string, any>")]
    pub fn attribs(&self) -> napi::Result<Value> {
        Ok(lock(&self.inner)?.entity(&self.handle).map_err(to_napi)?.attribs)
    }

    /// `entity.set_dxf_attrib(name, value)`; throws `DXFAttributeError` / `ValueError` on misuse.
    #[napi(ts_args_type = "name: string, value: any")]
    pub fn set_attrib(&self, name: String, value: Value) -> napi::Result<()> {
        lock(&self.inner)?.set_attrib(&self.handle, &name, value).map_err(to_napi)
    }

    fn with<T>(&self, f: impl FnOnce(&mut Facade, &str) -> Result<T, FacadeError>) -> napi::Result<T> {
        f(&mut *lock(&self.inner)?, &self.handle).map_err(to_napi)
    }

    /// Layer name.
    #[napi(getter)]
    pub fn layer(&self) -> napi::Result<String> {
        self.with(|f, h| f.entity_layer(h))
    }

    #[napi(setter)]
    pub fn set_layer(&self, layer: String) -> napi::Result<()> {
        self.with(|f, h| f.set_layer(h, &layer))
    }

    /// ACI colour index: 0 = BYBLOCK, 256 = BYLAYER (default). Invalid values throw `DXFValueError`.
    #[napi(getter)]
    pub fn color(&self) -> napi::Result<i32> {
        self.with(|f, h| f.color(h))
    }

    #[napi(setter)]
    pub fn set_color(&self, color: i32) -> napi::Result<()> {
        self.with(|f, h| f.set_color(h, color))
    }

    /// Default `"BYLAYER"`.
    #[napi(getter)]
    pub fn linetype(&self) -> napi::Result<String> {
        self.with(|f, h| f.entity_linetype(h))
    }

    #[napi(setter)]
    pub fn set_linetype(&self, linetype: String) -> napi::Result<()> {
        self.with(|f, h| f.set_linetype(h, &linetype))
    }

    /// 24-bit RGB as `0xRRGGBB`; `null` when unset. Assign `null` to clear.
    #[napi(getter)]
    pub fn true_color(&self) -> napi::Result<Option<i64>> {
        let text = self.with(|f, h| f.true_color(h))?;
        Ok(text.and_then(|t| i64::from_str_radix(t.trim_start_matches("0x"), 16).ok()))
    }

    #[napi(setter)]
    pub fn set_true_color(&self, rgb: Option<i64>) -> napi::Result<()> {
        match rgb {
            Some(v) => self.with(|f, h| f.set_true_color(h, &v.to_string())),
            None => self.with(|f, h| f.clear_true_color(h)),
        }
    }

    /// 1/100 mm; -1 = BYLAYER (default), -2 = BYBLOCK, -3 = default. Invalid weights snap to the nearest valid one.
    #[napi(getter)]
    pub fn lineweight(&self) -> napi::Result<i32> {
        self.with(|f, h| f.lineweight(h))
    }

    #[napi(setter)]
    pub fn set_lineweight(&self, lineweight: i32) -> napi::Result<()> {
        self.with(|f, h| f.set_lineweight(h, lineweight))
    }

    /// Default 1; non-positive values throw `DXFValueError`.
    #[napi(getter)]
    pub fn linetype_scale(&self) -> napi::Result<f64> {
        self.with(|f, h| f.linetype_scale(h))
    }

    #[napi(setter)]
    pub fn set_linetype_scale(&self, scale: f64) -> napi::Result<()> {
        self.with(|f, h| f.set_linetype_scale(h, scale))
    }

    /// 0.0 (opaque, also when unset) .. 1.0 (fully transparent).
    #[napi(getter)]
    pub fn transparency(&self) -> napi::Result<f64> {
        self.with(|f, h| f.transparency(h))
    }

    #[napi(setter)]
    pub fn set_transparency(&self, transparency: f64) -> napi::Result<()> {
        self.with(|f, h| f.set_transparency(h, transparency))
    }

    /// Entity-level only (`invisible == 0`); layer state is not consulted.
    #[napi(getter)]
    pub fn is_visible(&self) -> napi::Result<bool> {
        self.with(|f, h| f.is_visible(h))
    }

    #[napi(setter)]
    pub fn set_is_visible(&self, visible: bool) -> napi::Result<()> {
        self.with(|f, h| f.set_visible(h, visible))
    }

    /// Remove from the owning layout; later reads throw `AttributeError`.
    #[napi]
    pub fn delete(&self) -> napi::Result<()> {
        lock(&self.inner)?.delete_entity(&self.handle).map_err(to_napi)
    }
}
