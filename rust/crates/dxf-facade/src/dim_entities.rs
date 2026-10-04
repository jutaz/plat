//! DIMENSION builders: `add_*_dim` + `DimStyleOverride.render()` of the oracle
//! (`ezdxf/graphicsfactory.py`). The DIMENSION entity gets its anonymous
//! `*D<n>` geometry block from `dxf-dimrender`; the returned value is the
//! DIMENSION handle.
//!
//! Like the oracle, an unknown dimstyle silently falls back to "Standard".
//! Dropped: `add_multi_point_linear_dim` (multi-entity helper), the
//! `*_arc` variants (need a `ConstructionArc`; use the `*_cra` builders).
use super::core::Facade;
use super::entities::CommonAttribs;
use super::{FacadeError, Res};
use dxf_dimrender::doc_render::add_and_render;
use dxf_doc::layout_core;
use dxf_doc::pyval::PyErr;
use dxf_math::ocs::arc_angle_span_deg;
use dxf_math::Vec3;
use serde_json::{json, Value};

const DEFAULT_TEXT: &str = "<>";
const MSP_LAYOUT: &str = "Model";
const STYLE_EZDXF: &str = "EZDXF";
const STYLE_CURVED: &str = "EZ_CURVED";
const STYLE_RADIUS: &str = "EZ_RADIUS";

/// Options shared by every DIMENSION builder. `dimstyle: None` selects the
/// oracle default of the builder (EZDXF / EZ_CURVED / EZ_RADIUS).
#[derive(Debug, Clone)]
pub struct DimOptions {
    pub common: CommonAttribs,
    pub dimstyle: Option<String>,
    /// "<>" measurement, " " suppresses the text, anything else literal.
    pub text: String,
    pub text_rotation: Option<f64>,
    /// User defined text midpoint.
    pub location: Option<[f64; 3]>,
    /// `DimStyleOverride` attributes, e.g. `("dimtxt", json!(0.5))`.
    pub override_attribs: Vec<(String, Value)>,
}

impl Default for DimOptions {
    fn default() -> Self {
        Self {
            common: CommonAttribs::default(),
            dimstyle: None,
            text: DEFAULT_TEXT.to_string(),
            text_rotation: None,
            location: None,
            override_attribs: vec![],
        }
    }
}

/// Horizontal, vertical or rotated (`angle`, degrees) linear dimension.
#[derive(Debug, Clone)]
pub struct LinearDimParams {
    pub opts: DimOptions,
    pub base: [f64; 3],
    pub p1: [f64; 3],
    pub p2: [f64; 3],
    pub angle: f64,
}

/// Dimension line parallel to p1-p2 at `distance`. `opts.location` is ignored
/// (the oracle method has no such argument).
#[derive(Debug, Clone)]
pub struct AlignedDimParams {
    pub opts: DimOptions,
    pub p1: [f64; 3],
    pub p2: [f64; 3],
    pub distance: f64,
}

/// `add_angular_dim_2l`: two lines given by two points each.
#[derive(Debug, Clone)]
pub struct Angular2LParams {
    pub opts: DimOptions,
    pub base: [f64; 3],
    pub line1: ([f64; 3], [f64; 3]),
    pub line2: ([f64; 3], [f64; 3]),
}

/// `add_angular_dim_3p` / `add_arc_dim_3p`.
#[derive(Debug, Clone)]
pub struct Curved3PParams {
    pub opts: DimOptions,
    pub base: [f64; 3],
    pub center: [f64; 3],
    pub p1: [f64; 3],
    pub p2: [f64; 3],
}

/// `add_angular_dim_cra` / `add_arc_dim_cra`; angles in degrees.
#[derive(Debug, Clone)]
pub struct CurvedCraParams {
    pub opts: DimOptions,
    pub center: [f64; 3],
    pub radius: f64,
    pub start_angle: f64,
    pub end_angle: f64,
    pub distance: f64,
}

/// Radius / diameter dimension. Define it by `mpoint`, or by `radius` + `angle`
/// (degrees), or by `location` + `radius` (as the oracle).
#[derive(Debug, Clone)]
pub struct RadialDimParams {
    pub opts: DimOptions,
    pub center: [f64; 3],
    pub mpoint: Option<[f64; 3]>,
    pub radius: Option<f64>,
    pub angle: Option<f64>,
}

/// `add_ordinate_dim`: `dtype` 1 = x-type, 0 = y-type.
#[derive(Debug, Clone)]
pub struct OrdinateDimParams {
    pub opts: DimOptions,
    pub feature_location: [f64; 3],
    pub offset: [f64; 3],
    pub dtype: i64,
    pub origin: [f64; 3],
    pub rotation: f64,
}

fn v3(p: [f64; 3]) -> Vec3 {
    Vec3::from_xyz(p[0], p[1], p[2])
}

fn j3(p: Vec3) -> Value {
    json!([p.x, p.y, p.z])
}

fn err(e: PyErr) -> FacadeError {
    let kind = e.to_string();
    FacadeError::new(&kind, format!("{kind} raised by the dimension renderer"))
}

/// Base/p1/p2 of the `*_cra` builders.
fn cra_points(p: &CurvedCraParams) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let center = v3(p.center);
    let center_angle = p.start_angle + arc_angle_span_deg(p.start_angle, p.end_angle) / 2.0;
    let base = center.add(Vec3::from_deg_angle(center_angle, 1.0).mul(p.radius + p.distance));
    let p1 = center.add(Vec3::from_deg_angle(p.start_angle, 1.0).mul(p.radius));
    let p2 = center.add(Vec3::from_deg_angle(p.end_angle, 1.0).mul(p.radius));
    ([base.x, base.y, base.z], [p1.x, p1.y, p1.z], [p2.x, p2.y, p2.z])
}

impl Facade {
    fn add_dim(&mut self, layout: &str, method: &str, default_style: &str, opts: &DimOptions, mut args: Value) -> Res<String> {
        let target = self.record_of(layout)?;
        let obj = args.as_object_mut().expect("args is an object");
        obj.insert("dimstyle".into(), json!(opts.dimstyle.as_deref().unwrap_or(default_style)));
        obj.insert("text".into(), json!(opts.text));
        if let Some(r) = opts.text_rotation {
            obj.insert("text_rotation".into(), json!(r));
        }
        if let Some(l) = opts.location {
            obj.insert("location".into(), json!(l));
        }
        let over: Vec<Value> = opts.override_attribs.iter().map(|(k, v)| json!([k, v])).collect();
        obj.insert("override".into(), Value::Array(over));

        let mut attribs = vec![("layer".to_string(), json!(opts.common.layer))];
        if let Some(c) = opts.common.color {
            attribs.push(("color".to_string(), json!(c)));
        }
        if let Some(lt) = &opts.common.linetype {
            attribs.push(("linetype".to_string(), json!(lt)));
        }
        let id = add_and_render(&mut self.doc, method, &args, attribs).map_err(err)?;

        let msp = self.record_of(MSP_LAYOUT)?;
        if msp != target {
            layout_core::move_to_layout(&mut self.doc.tables.db, msp, id, target).map_err(err)?;
        }
        self.doc.tables.db.handle_of(id).map_err(err)?.ok_or_else(|| FacadeError::new("DXFStructureError", "entity has no handle"))
    }

    pub fn add_linear_dim(&mut self, layout: &str, p: LinearDimParams) -> Res<String> {
        let args = json!({"base": p.base, "p1": p.p1, "p2": p.p2, "angle": p.angle});
        self.add_dim(layout, "add_linear_dim", STYLE_EZDXF, &p.opts, args)
    }

    pub fn add_aligned_dim(&mut self, layout: &str, mut p: AlignedDimParams) -> Res<String> {
        p.opts.location = None;
        let args = json!({"p1": p.p1, "p2": p.p2, "distance": p.distance});
        self.add_dim(layout, "add_aligned_dim", STYLE_EZDXF, &p.opts, args)
    }

    pub fn add_angular_dim_2l(&mut self, layout: &str, p: Angular2LParams) -> Res<String> {
        let args = json!({"base": p.base, "line1": [p.line1.0, p.line1.1], "line2": [p.line2.0, p.line2.1]});
        self.add_dim(layout, "add_angular_dim_2l", STYLE_CURVED, &p.opts, args)
    }

    pub fn add_angular_dim_3p(&mut self, layout: &str, p: Curved3PParams) -> Res<String> {
        let args = json!({"base": p.base, "center": p.center, "p1": p.p1, "p2": p.p2});
        self.add_dim(layout, "add_angular_dim_3p", STYLE_CURVED, &p.opts, args)
    }

    pub fn add_angular_dim_cra(&mut self, layout: &str, p: CurvedCraParams) -> Res<String> {
        let (base, p1, p2) = cra_points(&p);
        let args = json!({"base": base, "center": p.center, "p1": p1, "p2": p2});
        self.add_dim(layout, "add_angular_dim_3p", STYLE_CURVED, &p.opts, args)
    }

    pub fn add_arc_dim_3p(&mut self, layout: &str, p: Curved3PParams) -> Res<String> {
        let args = json!({"base": p.base, "center": p.center, "p1": p.p1, "p2": p.p2});
        self.add_dim(layout, "add_arc_dim_3p", STYLE_CURVED, &p.opts, args)
    }

    pub fn add_arc_dim_cra(&mut self, layout: &str, p: CurvedCraParams) -> Res<String> {
        let (base, p1, p2) = cra_points(&p);
        let args = json!({"base": base, "center": p.center, "p1": p1, "p2": p2});
        self.add_dim(layout, "add_arc_dim_3p", STYLE_CURVED, &p.opts, args)
    }

    fn radial_args(p: &RadialDimParams) -> Value {
        json!({"center": p.center, "mpoint": p.mpoint, "radius": p.radius, "angle": p.angle})
    }

    pub fn add_radius_dim(&mut self, layout: &str, p: RadialDimParams) -> Res<String> {
        self.add_dim(layout, "add_radius_dim", STYLE_RADIUS, &p.opts, Self::radial_args(&p))
    }

    pub fn add_diameter_dim(&mut self, layout: &str, p: RadialDimParams) -> Res<String> {
        self.add_dim(layout, "add_diameter_dim", STYLE_RADIUS, &p.opts, Self::radial_args(&p))
    }

    /// `add_diameter_dim_2p`: two points on opposite sides of the circle.
    pub fn add_diameter_dim_2p(&mut self, layout: &str, p1: [f64; 3], p2: [f64; 3], opts: DimOptions) -> Res<String> {
        let center = v3(p1).lerp(v3(p2), 0.5);
        let args = json!({"center": j3(center), "mpoint": p1});
        self.add_dim(layout, "add_diameter_dim", STYLE_RADIUS, &opts, args)
    }

    pub fn add_ordinate_dim(&mut self, layout: &str, p: OrdinateDimParams) -> Res<String> {
        let args = json!({
            "feature_location": p.feature_location, "offset": p.offset, "dtype": p.dtype,
            "origin": p.origin, "rotation": p.rotation,
        });
        self.add_dim(layout, "add_ordinate_dim", STYLE_EZDXF, &p.opts, args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dxf_doc::layout_core::entities;

    // Oracle numbers: ezdxf 1.4.5b0 from this repo's src/, ezdxf.new("R2000", setup=True), add_*_dim(...).render().
    const EPS: f64 = 1e-9;

    fn facade() -> Facade {
        let mut f = Facade::new("R2000").unwrap();
        dxf_dimrender::setup::setup_drawing(&mut f.doc).unwrap();
        f
    }

    fn attr(f: &Facade, handle: &str, key: &str) -> Value {
        let db = &f.doc.tables.db;
        db.alive(db.get(handle).unwrap()).unwrap().entity.ns.attr(key).unwrap()
    }

    fn point(f: &Facade, handle: &str, key: &str) -> [f64; 3] {
        let v = attr(f, handle, key);
        let a = v.as_array().unwrap();
        [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap()]
    }

    fn close(a: [f64; 3], b: [f64; 3]) {
        for i in 0..3 {
            assert!((a[i] - b[i]).abs() < EPS, "{a:?} != {b:?}");
        }
    }

    fn block_types(f: &Facade, handle: &str) -> Vec<String> {
        let name = attr(f, handle, "geometry");
        let name = name.as_str().unwrap();
        assert!(name.starts_with("*D"), "{name}");
        let record = f.record_of(name).unwrap();
        let db = &f.doc.tables.db;
        entities(db, record).iter().map(|&i| db.records[i].entity.dxftype.clone()).collect()
    }

    fn opts() -> DimOptions {
        DimOptions::default()
    }

    #[test]
    fn linear_dim() {
        let mut f = facade();
        let h = f
            .add_linear_dim("Model", LinearDimParams { opts: opts(), base: [3.0, 2.0, 0.0], p1: [0.0, 0.0, 0.0], p2: [6.0, 0.0, 0.0], angle: 0.0 })
            .unwrap();
        assert_eq!(attr(&f, &h, "dimstyle"), json!("EZDXF"));
        assert_eq!(attr(&f, &h, "dimtype"), json!(32));
        close(point(&f, &h, "defpoint"), [0.0, 2.0, 0.0]);
        close(point(&f, &h, "defpoint2"), [0.0, 0.0, 0.0]);
        close(point(&f, &h, "defpoint3"), [6.0, 0.0, 0.0]);
        close(point(&f, &h, "text_midpoint"), [3.0, 2.225, 0.0]);
        assert_eq!(attr(&f, &h, "text"), json!("<>"));
        let types = block_types(&f, &h);
        assert!(types.contains(&"LINE".to_string()) && types.contains(&"MTEXT".to_string()), "{types:?}");
        assert_eq!(f.entities("Model").unwrap().iter().filter(|e| e.dxftype == "DIMENSION").count(), 1);
    }

    #[test]
    fn aligned_dim() {
        let mut f = facade();
        let h = f.add_aligned_dim("Model", AlignedDimParams { opts: opts(), p1: [0.0, 0.0, 0.0], p2: [3.0, 4.0, 0.0], distance: 1.0 }).unwrap();
        close(point(&f, &h, "defpoint"), [-0.8, 0.6, 0.0]);
        assert!((attr(&f, &h, "angle").as_f64().unwrap() - 53.13010235415598).abs() < EPS);
        close(point(&f, &h, "text_midpoint"), [0.52, 2.735, 0.0]);
        assert!(!block_types(&f, &h).is_empty());
    }

    #[test]
    fn angular_2l_and_3p_and_cra() {
        let mut f = facade();
        let h = f
            .add_angular_dim_2l(
                "Model",
                Angular2LParams { opts: opts(), base: [3.0, 3.0, 0.0], line1: ([0.0, 0.0, 0.0], [5.0, 0.0, 0.0]), line2: ([0.0, 0.0, 0.0], [0.0, 5.0, 0.0]) },
            )
            .unwrap();
        assert_eq!(attr(&f, &h, "dimtype"), json!(2 | 32));
        close(point(&f, &h, "defpoint"), [0.0, 5.0, 0.0]);
        close(point(&f, &h, "defpoint3"), [5.0, 0.0, 0.0]);
        close(point(&f, &h, "defpoint5"), [3.0, 3.0, 0.0]);
        close(point(&f, &h, "text_midpoint"), [-3.1590990257669733, -3.1590990257669724, 0.0]);
        assert!(!block_types(&f, &h).is_empty());

        let h3 = f
            .add_angular_dim_3p("Model", Curved3PParams { opts: opts(), base: [3.0, 3.0, 0.0], center: [0.0, 0.0, 0.0], p1: [5.0, 0.0, 0.0], p2: [0.0, 5.0, 0.0] })
            .unwrap();
        assert_eq!(attr(&f, &h3, "dimtype"), json!(5 | 32));
        close(point(&f, &h3, "defpoint4"), [0.0, 0.0, 0.0]);

        let hc = f
            .add_angular_dim_cra("Model", CurvedCraParams { opts: opts(), center: [0.0, 0.0, 0.0], radius: 5.0, start_angle: 0.0, end_angle: 90.0, distance: 2.0 })
            .unwrap();
        close(point(&f, &hc, "defpoint"), [4.949747468305833, 4.949747468305832, 0.0]);
        close(point(&f, &hc, "defpoint2"), [5.0, 0.0, 0.0]);
        close(point(&f, &hc, "defpoint3"), [0.0, 5.0, 0.0]);
    }

    #[test]
    fn arc_dim() {
        let mut f = facade();
        let h = f
            .add_arc_dim_cra("Model", CurvedCraParams { opts: opts(), center: [0.0, 0.0, 0.0], radius: 5.0, start_angle: 0.0, end_angle: 90.0, distance: 2.0 })
            .unwrap();
        let db = &f.doc.tables.db;
        assert_eq!(db.records[db.get(&h).unwrap()].entity.dxftype, "ARC_DIMENSION");
        assert_eq!(attr(&f, &h, "dimtype"), json!(8 | 32));
        assert!(!block_types(&f, &h).is_empty());
    }

    #[test]
    fn radius_and_diameter() {
        let mut f = facade();
        let rp = RadialDimParams { opts: opts(), center: [0.0, 0.0, 0.0], mpoint: Some([3.0, 4.0, 0.0]), radius: None, angle: None };
        let r = f.add_radius_dim("Model", rp.clone()).unwrap();
        assert_eq!(attr(&f, &r, "dimtype"), json!(4 | 32));
        assert_eq!(attr(&f, &r, "dimstyle"), json!("EZ_RADIUS"));
        close(point(&f, &r, "defpoint"), [0.0, 0.0, 0.0]);
        close(point(&f, &r, "defpoint4"), [3.0, 4.0, 0.0]);
        close(point(&f, &r, "text_midpoint"), [3.33, 4.815, 0.0]);
        assert!(!block_types(&f, &r).is_empty());

        let d = f.add_diameter_dim("Model", rp).unwrap();
        assert_eq!(attr(&f, &d, "dimtype"), json!(3 | 32));
        close(point(&f, &d, "defpoint"), [3.0, 4.0, 0.0]);
        close(point(&f, &d, "defpoint4"), [-3.0, -4.0, 0.0]);
        close(point(&f, &d, "text_midpoint"), [-3.765, -4.645, 0.0]);

        let d2 = f.add_diameter_dim_2p("Model", [0.0, 0.0, 0.0], [0.0, 4.0, 0.0], opts()).unwrap();
        close(point(&f, &d2, "defpoint"), [0.0, 0.0, 0.0]);
        close(point(&f, &d2, "defpoint4"), [0.0, 4.0, 0.0]);
    }

    #[test]
    fn ordinate_dims() {
        let mut f = facade();
        let mk = |dtype| OrdinateDimParams { opts: opts(), feature_location: [5.0, 3.0, 0.0], offset: [1.0, 2.0, 0.0], dtype, origin: [0.0, 0.0, 0.0], rotation: 0.0 };
        let x = f.add_ordinate_dim("Model", mk(1)).unwrap();
        assert_eq!(attr(&f, &x, "dimtype"), json!(6 | 32 | 64));
        close(point(&f, &x, "defpoint2"), [5.0, 3.0, 0.0]);
        close(point(&f, &x, "defpoint3"), [6.0, 5.0, 0.0]);
        close(point(&f, &x, "text_midpoint"), [5.775, 5.375, 0.0]);
        assert!(!block_types(&f, &x).is_empty());

        let y = f.add_ordinate_dim("Model", mk(0)).unwrap();
        assert_eq!(attr(&f, &y, "dimtype"), json!(6 | 32));

    }

    #[test]
    fn layer_text_override_and_layout() {
        let mut f = facade();
        let mut o = opts();
        o.common.layer = "DIMS".into();
        o.text = "x".into();
        o.dimstyle = Some("NoSuchStyle".into());
        let h = f
            .add_linear_dim("Model", LinearDimParams { opts: o, base: [0.0, 1.0, 0.0], p1: [0.0, 0.0, 0.0], p2: [2.0, 0.0, 0.0], angle: 0.0 })
            .unwrap();
        assert_eq!(attr(&f, &h, "layer"), json!("DIMS"));
        assert_eq!(attr(&f, &h, "text"), json!("x"));
        assert_eq!(attr(&f, &h, "dimstyle"), json!("Standard"));

        let layouts = f.layouts().unwrap();
        let paper = layouts.iter().find(|n| n.as_str() != "Model").unwrap().clone();
        let hp = f
            .add_linear_dim(&paper, LinearDimParams { opts: opts(), base: [0.0, 1.0, 0.0], p1: [0.0, 0.0, 0.0], p2: [2.0, 0.0, 0.0], angle: 0.0 })
            .unwrap();
        assert!(f.entities(&paper).unwrap().iter().any(|e| e.handle == hp));
        assert!(!f.entities("Model").unwrap().iter().any(|e| e.handle == hp));
    }

    #[test]
    fn errors() {
        let mut f = facade();
        let e = f
            .add_linear_dim("Nope", LinearDimParams { opts: opts(), base: [0.0; 3], p1: [0.0; 3], p2: [1.0, 0.0, 0.0], angle: 0.0 })
            .unwrap_err();
        assert_eq!(e.kind, "KeyError");

        let bad = OrdinateDimParams { opts: opts(), feature_location: [1.0, 1.0, 0.0], offset: [1.0, 1.0, 0.0], dtype: 2, origin: [0.0; 3], rotation: 0.0 };
        assert_eq!(f.add_ordinate_dim("Model", bad).unwrap_err().kind, "DXFValueError");

        let none = RadialDimParams { opts: opts(), center: [0.0; 3], mpoint: None, radius: None, angle: None };
        assert_eq!(f.add_radius_dim("Model", none.clone()).unwrap_err().kind, "ValueError");
        assert_eq!(f.add_diameter_dim("Model", none).unwrap_err().kind, "ValueError");
        // Oracle parity: ezdxf creates the DIMENSION before render() raises, so
        // the failed builds leave two orphan DIMENSIONs behind (verified: the
        // oracle's msp also grows 0 -> 1 on the same failure).
        let types: Vec<String> = f.entities("Model").unwrap().iter().map(|e| e.dxftype.clone()).collect();
        assert_eq!(types, vec!["DIMENSION".to_string(), "DIMENSION".to_string()]);
    }
}
