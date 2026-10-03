//! Node.js binding over `dxf_facade::Facade`.
//!
//! `DxfDocument` owns the facade behind `Arc<Mutex<_>>`; `DxfLayout` and
//! `DxfEntity` are cheap proxies (document ref + layout name / handle) that
//! share it, so edits through any of them are visible everywhere.
//!
//! Errors: a `FacadeError` becomes a JS `Error` whose `message` is
//! `"<kind>: <message>"`, where `kind` is the Python exception-type name the
//! oracle raises (`KeyError`, `DXFValueError`, ...). Match with `/^KeyError:/`.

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

    /// Remove from the owning layout; later reads throw `AttributeError`.
    #[napi]
    pub fn delete(&self) -> napi::Result<()> {
        lock(&self.inner)?.delete_entity(&self.handle).map_err(to_napi)
    }
}
