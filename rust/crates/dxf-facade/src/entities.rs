//! `add_*` builders. Each takes a layout name ("Model", a paper-space layout,
//! or a block name) plus params, and returns the new entity handle.
use super::{FacadeError, Res};
use super::core::Facade;
use dxf_doc::entitydb::Id;
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::pyval::{PyErr, PyVal};
use serde_json::json;

const DXF2000: &str = "AC1015";
const CLOSED_FLAG: i64 = 1;
const DEFAULT_LAYER: &str = "0";

/// Attributes every graphical entity takes.
#[derive(Debug, Clone)]
pub struct CommonAttribs {
    pub layer: String,
    pub color: Option<i64>,
    pub linetype: Option<String>,
}

impl Default for CommonAttribs {
    fn default() -> Self {
        Self { layer: DEFAULT_LAYER.to_string(), color: None, linetype: None }
    }
}

#[derive(Debug, Clone)]
pub struct LineParams {
    pub common: CommonAttribs,
    pub start: [f64; 3],
    pub end: [f64; 3],
}

#[derive(Debug, Clone)]
pub struct PointParams {
    pub common: CommonAttribs,
    pub pos: [f64; 3],
}

#[derive(Debug, Clone)]
pub struct CircleParams {
    pub common: CommonAttribs,
    pub center: [f64; 3],
    pub radius: f64,
}

/// Angles in degrees, counter-clockwise from `start_angle` to `end_angle`.
#[derive(Debug, Clone)]
pub struct ArcParams {
    pub common: CommonAttribs,
    pub center: [f64; 3],
    pub radius: f64,
    pub start_angle: f64,
    pub end_angle: f64,
}

#[derive(Debug, Clone)]
pub struct EllipseParams {
    pub common: CommonAttribs,
    pub center: [f64; 3],
    pub major_axis: [f64; 3],
    pub ratio: f64,
}

#[derive(Debug, Clone)]
pub struct TextParams {
    pub common: CommonAttribs,
    pub pos: [f64; 3],
    pub height: f64,
    pub text: String,
    pub halign: i64,
    pub valign: i64,
    pub rotation: f64,
    pub style: String,
}

#[derive(Debug, Clone)]
pub struct MTextParams {
    pub common: CommonAttribs,
    pub pos: [f64; 3],
    pub char_height: f64,
    pub text: String,
    pub attachment_point: i64,
    pub style: String,
    pub width: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct LwPolylineParams {
    pub common: CommonAttribs,
    pub points: Vec<[f64; 2]>,
    pub closed: bool,
    pub elevation: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct SplineParams {
    pub common: CommonAttribs,
    pub fit_points: Vec<[f64; 3]>,
    pub degree: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct InsertParams {
    pub common: CommonAttribs,
    pub block: String,
    pub pos: [f64; 3],
    pub xscale: f64,
    pub yscale: f64,
    pub zscale: f64,
    pub rotation: f64,
}

/// Shared by SOLID, TRACE and 3DFACE.
#[derive(Debug, Clone)]
pub struct QuadParams {
    pub common: CommonAttribs,
    pub vertices: [[f64; 3]; 4],
}

pub type SolidParams = QuadParams;
pub type TraceParams = QuadParams;
pub type Face3dParams = QuadParams;

fn err(e: PyErr) -> FacadeError {
    let kind = e.to_string();
    FacadeError::new(&kind, format!("{kind} raised by the document layer"))
}

fn floats(values: &[f64]) -> PyVal {
    PyVal::List(values.iter().map(|v| PyVal::Float(*v)).collect())
}

fn common_attribs(common: &CommonAttribs) -> Attribs {
    let mut attribs: Attribs = vec![("layer".to_string(), PyVal::Str(common.layer.clone()))];
    if let Some(color) = common.color {
        attribs.push(("color".to_string(), PyVal::Int(color)));
    }
    if let Some(linetype) = &common.linetype {
        attribs.push(("linetype".to_string(), PyVal::Str(linetype.clone())));
    }
    attribs
}

fn set(attribs: &mut Attribs, key: &str, value: PyVal) {
    attribs.retain(|(k, _)| k != key);
    attribs.push((key.to_string(), value));
}

impl Facade {
    /// `layouts.get(name)` first (Model, paper space), then the block layouts.
    /// Unknown names raise `KeyError` like `Layouts.get`.
    fn layout_record(&self, name: &str) -> Res<Id> {
        if let Ok(layout) = self.doc.layouts_get(name) {
            return Ok(layout.block_record);
        }
        let block = self.doc.blocks.get(&self.doc.tables, &PyVal::Str(name.to_string())).ok().flatten();
        block.ok_or_else(|| FacadeError::new("KeyError", format!("layout or block '{name}' does not exist")))
    }

    fn require_r2000(&self, dxftype: &str) -> Res<()> {
        if self.doc.version.as_str() < DXF2000 {
            return Err(FacadeError::new("DXFVersionError", format!("{dxftype} requires DXF R2000")));
        }
        Ok(())
    }

    fn handle(&self, id: Id) -> Res<String> {
        self.doc.tables.db.handle_of(id).map_err(err)?.ok_or_else(|| FacadeError::new("DXFStructureError", "entity has no handle"))
    }

    fn add_op(&mut self, layout: &str, op: &str, args: Args, attribs: Attribs) -> Res<String> {
        let record = self.layout_record(layout)?;
        let version = self.doc.version.clone();
        let id = factories::add(&mut self.doc.tables.db, &version, record, op, &args, &attribs).map_err(err)?;
        self.handle(id)
    }

    fn new_op(&mut self, layout: &str, dxftype: &str, attribs: Attribs) -> Res<(Id, String)> {
        let record = self.layout_record(layout)?;
        let id = factories::new_entity(&mut self.doc.tables.db, record, dxftype, &attribs).map_err(err)?;
        Ok((id, self.handle(id)?))
    }

    pub fn add_line(&mut self, layout: &str, p: LineParams) -> Res<String> {
        let args = Args { positional: vec![floats(&p.start), floats(&p.end)], ..Args::default() };
        self.add_op(layout, "add_line", args, common_attribs(&p.common))
    }

    pub fn add_point(&mut self, layout: &str, p: PointParams) -> Res<String> {
        let args = Args { positional: vec![floats(&p.pos)], ..Args::default() };
        self.add_op(layout, "add_point", args, common_attribs(&p.common))
    }

    pub fn add_circle(&mut self, layout: &str, p: CircleParams) -> Res<String> {
        let args = Args { positional: vec![floats(&p.center), PyVal::Float(p.radius)], ..Args::default() };
        self.add_op(layout, "add_circle", args, common_attribs(&p.common))
    }

    pub fn add_arc(&mut self, layout: &str, p: ArcParams) -> Res<String> {
        let args = Args {
            positional: vec![floats(&p.center), PyVal::Float(p.radius), PyVal::Float(p.start_angle), PyVal::Float(p.end_angle)],
            ..Args::default()
        };
        self.add_op(layout, "add_arc", args, common_attribs(&p.common))
    }

    /// `DXFVersionError` below R2000, `DXFValueError` for `|ratio| > 1` or a null major axis.
    pub fn add_ellipse(&mut self, layout: &str, p: EllipseParams) -> Res<String> {
        let args = Args { positional: vec![floats(&p.center), floats(&p.major_axis), PyVal::Float(p.ratio)], ..Args::default() };
        self.add_op(layout, "add_ellipse", args, common_attribs(&p.common))
    }

    pub fn add_text(&mut self, layout: &str, p: TextParams) -> Res<String> {
        let mut attribs = common_attribs(&p.common);
        set(&mut attribs, "insert", floats(&p.pos));
        set(&mut attribs, "halign", PyVal::Int(p.halign));
        set(&mut attribs, "valign", PyVal::Int(p.valign));
        if !p.style.is_empty() {
            set(&mut attribs, "style", PyVal::Str(p.style.clone()));
        }
        let args = Args {
            positional: vec![PyVal::Str(p.text.clone())],
            height: Some(PyVal::Float(p.height)),
            rotation: Some(PyVal::Float(p.rotation)),
            ..Args::default()
        };
        self.add_op(layout, "add_text", args, attribs)
    }

    pub fn add_mtext(&mut self, layout: &str, p: MTextParams) -> Res<String> {
        let record = self.layout_record(layout)?;
        let style = if p.style.is_empty() { "Standard" } else { p.style.as_str() };
        let id = dxf_doc::factories_more::add_mtext(&mut self.doc, record, &p.text, style).map_err(err)?;
        let mut values = vec![
            ("insert", json!(p.pos)),
            ("char_height", json!(p.char_height)),
            ("attachment_point", json!(p.attachment_point)),
            ("layer", json!(p.common.layer)),
        ];
        if let Some(width) = p.width {
            values.push(("width", json!(width)));
        }
        if let Some(color) = p.common.color {
            values.push(("color", json!(color)));
        }
        if let Some(linetype) = &p.common.linetype {
            values.push(("linetype", json!(linetype)));
        }
        for (key, value) in values {
            self.doc.tables.db.set_ns(id, key, value).map_err(err)?;
        }
        self.handle(id)
    }

    pub fn add_lwpolyline(&mut self, layout: &str, p: LwPolylineParams) -> Res<String> {
        self.require_r2000("LWPOLYLINE")?;
        let mut attribs = common_attribs(&p.common);
        if let Some(elevation) = p.elevation {
            set(&mut attribs, "elevation", PyVal::Float(elevation));
        }
        let (id, handle) = self.new_op(layout, "LWPOLYLINE", attribs)?;
        let db = &mut self.doc.tables.db;
        db.alive_mut(id).map_err(err)?.extra.lw = p.points.iter().map(|[x, y]| [*x, *y, 0.0, 0.0, 0.0]).collect();
        db.set_ns(id, "flags", json!(if p.closed { CLOSED_FLAG } else { 0 })).map_err(err)?;
        Ok(handle)
    }

    /// Spline through fit points (`add_spline`), the control data is left to the CAD application.
    pub fn add_spline(&mut self, layout: &str, p: SplineParams) -> Res<String> {
        self.require_r2000("SPLINE")?;
        let mut attribs = common_attribs(&p.common);
        set(&mut attribs, "degree", PyVal::Int(p.degree.unwrap_or(3)));
        let (id, handle) = self.new_op(layout, "SPLINE", attribs)?;
        let record = self.doc.tables.db.alive_mut(id).map_err(err)?;
        record.extra.spline.get_or_insert_with(Default::default).fit_points = p.fit_points.clone();
        Ok(handle)
    }

    pub fn add_insert(&mut self, layout: &str, p: InsertParams) -> Res<String> {
        let mut attribs = common_attribs(&p.common);
        for (key, value, default) in [("xscale", p.xscale, 1.0), ("yscale", p.yscale, 1.0), ("zscale", p.zscale, 1.0), ("rotation", p.rotation, 0.0)] {
            if value != default {
                set(&mut attribs, key, PyVal::Float(value));
            }
        }
        let args = Args { positional: vec![PyVal::Str(p.block.clone()), floats(&p.pos)], ..Args::default() };
        self.add_op(layout, "add_blockref", args, attribs)
    }

    fn add_quad(&mut self, layout: &str, op: &str, p: QuadParams) -> Res<String> {
        let points = PyVal::List(p.vertices.iter().map(|v| floats(v)).collect());
        let args = Args { positional: vec![points], ..Args::default() };
        self.add_op(layout, op, args, common_attribs(&p.common))
    }

    pub fn add_solid(&mut self, layout: &str, p: SolidParams) -> Res<String> {
        self.add_quad(layout, "add_solid", p)
    }

    pub fn add_trace(&mut self, layout: &str, p: TraceParams) -> Res<String> {
        self.add_quad(layout, "add_trace", p)
    }

    pub fn add_face3d(&mut self, layout: &str, p: Face3dParams) -> Res<String> {
        self.add_quad(layout, "add_3dface", p)
    }

    /// `doc.blocks.new(name, base_point)`; returns the block name, usable as `layout`.
    pub fn add_block(&mut self, name: &str, base_point: [f64; 3]) -> Res<String> {
        let doc = &mut self.doc;
        let base = PyVal::Tuple(base_point.iter().map(|v| PyVal::Float(*v)).collect());
        doc.blocks.new_block(&mut doc.tables, &PyVal::Str(name.to_string()), &base, Vec::new()).map_err(err)?;
        Ok(name.to_string())
    }

    /// `doc.new_layout(name)` (`DXFValueError` for an existing or invalid name); returns the layout name.
    pub fn add_layout(&mut self, name: &str) -> Res<String> {
        let layout = self.doc.new_layout(name).map_err(err)?;
        Ok(layout.name)
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use dxf_doc::drawing::Drawing;
    use serde_json::Value;

    fn facade() -> Facade {
        Facade { doc: Drawing::new("R2000").unwrap() }
    }

    fn attr(f: &Facade, handle: &str, key: &str) -> Value {
        let db = &f.doc.tables.db;
        let id = db.get(handle).expect("handle in db");
        db.alive(id).unwrap().entity.ns.attr(key).unwrap()
    }

    fn dxftype(f: &Facade, handle: &str) -> String {
        let db = &f.doc.tables.db;
        db.records[db.get(handle).unwrap()].entity.dxftype.clone()
    }

    fn in_layout(f: &Facade, layout: &str, handle: &str) -> bool {
        let record = f.layout_record(layout).unwrap();
        let id = f.doc.tables.db.get(handle).unwrap();
        dxf_doc::layout_core::entities(&f.doc.tables.db, record).contains(&id)
    }

    fn common() -> CommonAttribs {
        CommonAttribs { layer: "0".into(), color: Some(3), linetype: None }
    }

    fn quad() -> QuadParams {
        QuadParams { common: common(), vertices: [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]] }
    }

    #[test]
    fn line_point_circle_arc() {
        let mut f = facade();
        let h = f.add_line("Model", LineParams { common: common(), start: [0.0; 3], end: [1.0, 2.0, 3.0] }).unwrap();
        assert_eq!(dxftype(&f, &h), "LINE");
        assert_eq!(attr(&f, &h, "end"), json!([1.0, 2.0, 3.0]));
        assert_eq!(attr(&f, &h, "color"), json!(3));
        assert!(in_layout(&f, "Model", &h));

        let h = f.add_point("model", PointParams { common: common(), pos: [4.0, 5.0, 0.0] }).unwrap();
        assert_eq!(attr(&f, &h, "location"), json!([4.0, 5.0, 0.0]));

        let h = f.add_circle("Model", CircleParams { common: common(), center: [1.0; 3], radius: 2.5 }).unwrap();
        assert_eq!(attr(&f, &h, "radius"), json!(2.5));

        let h = f
            .add_arc("Model", ArcParams { common: common(), center: [0.0; 3], radius: 1.0, start_angle: 10.0, end_angle: 90.0 })
            .unwrap();
        assert_eq!(attr(&f, &h, "start_angle"), json!(10.0));
        assert_eq!(attr(&f, &h, "end_angle"), json!(90.0));
    }

    #[test]
    fn ellipse_and_errors() {
        let mut f = facade();
        let ok = EllipseParams { common: common(), center: [0.0; 3], major_axis: [2.0, 0.0, 0.0], ratio: 0.5 };
        let h = f.add_ellipse("Model", ok.clone()).unwrap();
        assert_eq!(attr(&f, &h, "ratio"), json!(0.5));
        let e = f.add_ellipse("Model", EllipseParams { ratio: 1.5, ..ok.clone() }).unwrap_err();
        assert_eq!(e.kind, "DXFValueError");
        let e = f.add_ellipse("Model", EllipseParams { major_axis: [0.0; 3], ..ok }).unwrap_err();
        assert_eq!(e.kind, "DXFValueError");
    }

    #[test]
    fn text_and_mtext() {
        let mut f = facade();
        let t = TextParams {
            common: common(),
            pos: [1.0, 2.0, 0.0],
            height: 2.5,
            text: "hello".into(),
            halign: 0,
            valign: 0,
            rotation: 30.0,
            style: "Standard".into(),
        };
        let h = f.add_text("Model", t).unwrap();
        assert_eq!(attr(&f, &h, "text"), json!("hello"));
        assert_eq!(attr(&f, &h, "height"), json!(2.5));
        assert_eq!(attr(&f, &h, "rotation"), json!(30.0));
        assert_eq!(attr(&f, &h, "insert"), json!([1.0, 2.0, 0.0]));

        let m = MTextParams {
            common: common(),
            pos: [3.0, 4.0, 0.0],
            char_height: 1.5,
            text: "multi".into(),
            attachment_point: 5,
            style: "Standard".into(),
            width: Some(20.0),
        };
        let h = f.add_mtext("Model", m).unwrap();
        assert_eq!(dxftype(&f, &h), "MTEXT");
        assert_eq!(attr(&f, &h, "char_height"), json!(1.5));
        assert_eq!(attr(&f, &h, "attachment_point"), json!(5));
        assert_eq!(attr(&f, &h, "width"), json!(20.0));
    }

    #[test]
    fn lwpolyline_spline_insert() {
        let mut f = facade();
        let h = f
            .add_lwpolyline("Model", LwPolylineParams { common: common(), points: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], closed: true, elevation: Some(2.0) })
            .unwrap();
        assert_eq!(attr(&f, &h, "flags"), json!(1));
        assert_eq!(attr(&f, &h, "elevation"), json!(2.0));
        let id = f.doc.tables.db.get(&h).unwrap();
        assert_eq!(f.doc.tables.db.records[id].extra.lw.len(), 3);

        let h = f
            .add_spline("Model", SplineParams { common: common(), fit_points: vec![[0.0; 3], [1.0, 1.0, 0.0], [2.0, 0.0, 0.0]], degree: None })
            .unwrap();
        assert_eq!(attr(&f, &h, "degree"), json!(3));
        let id = f.doc.tables.db.get(&h).unwrap();
        assert_eq!(f.doc.tables.db.records[id].extra.spline.as_ref().unwrap().fit_points.len(), 3);

        f.add_block("B", [0.0; 3]).unwrap();
        let h = f
            .add_insert("Model", InsertParams { common: common(), block: "B".into(), pos: [5.0, 5.0, 0.0], xscale: 2.0, yscale: 1.0, zscale: 1.0, rotation: 45.0 })
            .unwrap();
        assert_eq!(attr(&f, &h, "name"), json!("B"));
        assert_eq!(attr(&f, &h, "xscale"), json!(2.0));
        assert_eq!(attr(&f, &h, "rotation"), json!(45.0));
    }

    #[test]
    fn quads() {
        let mut f = facade();
        for (h, ty) in [
            (f.add_solid("Model", quad()).unwrap(), "SOLID"),
            (f.add_trace("Model", quad()).unwrap(), "TRACE"),
            (f.add_face3d("Model", quad()).unwrap(), "3DFACE"),
        ] {
            assert_eq!(dxftype(&f, &h), ty);
            assert_eq!(attr(&f, &h, "vtx2"), json!([1.0, 1.0, 0.0]));
            assert_eq!(attr(&f, &h, "vtx3"), json!([0.0, 1.0, 0.0]));
        }
    }

    #[test]
    fn blocks_and_layouts() {
        let mut f = facade();
        assert_eq!(f.add_block("MyBlock", [1.0, 2.0, 0.0]).unwrap(), "MyBlock");
        let h = f.add_line("MyBlock", LineParams { common: common(), start: [0.0; 3], end: [1.0; 3] }).unwrap();
        assert!(in_layout(&f, "MyBlock", &h));
        assert_eq!(f.add_block("MyBlock", [0.0; 3]).unwrap_err().kind, "DXFTableEntryError");

        assert_eq!(f.add_layout("Sheet1").unwrap(), "Sheet1");
        let h = f.add_point("Sheet1", PointParams { common: common(), pos: [0.0; 3] }).unwrap();
        assert!(in_layout(&f, "Sheet1", &h));
        assert!(!in_layout(&f, "Model", &h));
        assert_eq!(f.add_layout("Sheet1").unwrap_err().kind, "DXFValueError");
    }

    #[test]
    fn unknown_layout() {
        let mut f = facade();
        let e = f.add_line("Nope", LineParams { common: common(), start: [0.0; 3], end: [1.0; 3] }).unwrap_err();
        assert_eq!(e.kind, "KeyError");
    }

    #[test]
    fn old_version_rejected() {
        let mut f = Facade { doc: Drawing::new("R12").unwrap() };
        let e = f
            .add_lwpolyline("Model", LwPolylineParams { common: common(), points: vec![], closed: false, elevation: None })
            .unwrap_err();
        assert_eq!(e.kind, "DXFVersionError");
    }
}
