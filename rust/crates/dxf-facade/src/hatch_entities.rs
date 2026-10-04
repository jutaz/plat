//! `add_hatch` builder: `layout.add_hatch(color, dxfattribs)` followed by the
//! `Hatch.set_*_fill` and `hatch.paths.add_*` calls, in one step.
//!
//! Error kinds (as raised by the oracle): R12 -> `DXFVersionError`
//! (`add_hatch`), gradient before R2004 -> `DXFVersionError`
//! (`set_gradient`), unknown gradient name / ellipse edge ratio > 1 -> `DXFValueError`
//! (`set_gradient`, `EdgePath.add_ellipse`). A failure after the HATCH was
//! created removes it again, so nothing is left behind in the layout.
use super::core::Facade;
use super::entities::CommonAttribs;
use super::{FacadeError, Res};
use dxf_doc::factories::Attribs;
use dxf_doc::hatch::{Gradient, SplineArgs};
use dxf_doc::hatch_doc::{self, PatternFill};
use dxf_doc::pyval::{PyErr, PyVal};

const DEFAULT_COLOR: i64 = 7;
const HATCH_STYLE_OUTER: i64 = 1;
const HATCH_TYPE_PREDEFINED: i64 = 1;

#[derive(Debug, Clone)]
pub struct HatchGradient {
    pub color1: [i64; 3],
    pub color2: [i64; 3],
    pub rotation: f64,
    pub centered: f64,
    pub one_color: i64,
    pub tint: f64,
    /// Gradient type, e.g. "LINEAR", "SPHERICAL".
    pub name: String,
}

impl Default for HatchGradient {
    fn default() -> Self {
        Self { color1: [0, 0, 0], color2: [255, 255, 255], rotation: 0.0, centered: 0.0, one_color: 0, tint: 0.0, name: "LINEAR".to_string() }
    }
}

/// Fill mode; `Solid` is what `add_hatch` produces by itself.
#[derive(Debug, Clone, Default)]
pub enum HatchFill {
    #[default]
    Solid,
    /// `set_pattern_fill(name, color, angle, scale)`; unknown names fall back to ANSI31.
    Pattern { name: String, angle: f64, scale: f64 },
    Gradient(HatchGradient),
}

#[derive(Debug, Clone)]
pub enum HatchEdge {
    Line { start: [f64; 2], end: [f64; 2] },
    /// Angles in degrees; `counter_clockwise: None` = `True`.
    Arc { center: [f64; 2], radius: f64, start: f64, end: f64, counter_clockwise: Option<bool> },
    Ellipse { center: [f64; 2], major: [f64; 2], ratio: f64, start: f64, end: f64, counter_clockwise: Option<bool> },
    /// `degree: None` = 3; missing knots are an open uniform knot vector.
    Spline { fit_points: Option<Vec<[f64; 2]>>, control_points: Option<Vec<[f64; 2]>>, knots: Option<Vec<f64>>, degree: Option<i64> },
}

#[derive(Debug, Clone)]
pub enum HatchPath {
    /// `bulges`, when given, must match `points` in length. `flags: None` = 1 (external).
    Polyline { points: Vec<[f64; 2]>, bulges: Option<Vec<f64>>, closed: bool, flags: Option<i64> },
    Edge { edges: Vec<HatchEdge>, flags: Option<i64> },
}

#[derive(Debug, Clone)]
pub struct HatchParams {
    /// `color` is the fill/pattern ACI (oracle default 7).
    pub common: CommonAttribs,
    pub elevation: Option<f64>,
    pub fill: HatchFill,
    pub paths: Vec<HatchPath>,
}

fn doc_err(e: PyErr) -> FacadeError {
    let kind = e.to_string();
    FacadeError::new(&kind, format!("{kind} raised by the document layer"))
}

fn attribs_of(p: &HatchParams) -> Attribs {
    let mut attribs: Attribs = vec![("layer".to_string(), PyVal::Str(p.common.layer.clone()))];
    if let Some(linetype) = &p.common.linetype {
        attribs.push(("linetype".to_string(), PyVal::Str(linetype.clone())));
    }
    if let Some(z) = p.elevation {
        attribs.push(("elevation".to_string(), PyVal::List(vec![PyVal::Float(0.0), PyVal::Float(0.0), PyVal::Float(z)])));
    }
    attribs
}

fn polyline_vertices(points: &[[f64; 2]], bulges: &Option<Vec<f64>>) -> Res<Vec<Vec<f64>>> {
    let Some(bulges) = bulges else {
        return Ok(points.iter().map(|p| vec![p[0], p[1]]).collect());
    };
    if bulges.len() != points.len() {
        return Err(FacadeError::new("DXFValueError", "bulges must match points in length"));
    }
    Ok(points.iter().zip(bulges).map(|(p, b)| vec![p[0], p[1], *b]).collect())
}

impl Facade {
    /// `layout.add_hatch(color, dxfattribs)` + fill + boundary paths. Requires R2000.
    pub fn add_hatch(&mut self, layout: &str, p: HatchParams) -> Res<String> {
        let record = self.record_of(layout)?;
        let color = p.common.color.unwrap_or(DEFAULT_COLOR);
        let id = hatch_doc::add_hatch(&mut self.doc, record, color, attribs_of(&p)).map_err(doc_err)?;
        let handle = self.doc.tables.db.handle_of(id).map_err(doc_err)?.unwrap_or_default();
        if let Err(e) = self.fill_hatch(id, color, &p) {
            let _ = self.delete_entity(&handle);
            return Err(e);
        }
        Ok(handle)
    }

    fn fill_hatch(&mut self, id: dxf_doc::entitydb::Id, color: i64, p: &HatchParams) -> Res<()> {
        let doc = &mut self.doc;
        match &p.fill {
            HatchFill::Solid => {}
            HatchFill::Pattern { name, angle, scale } => {
                let fill = PatternFill {
                    name: name.clone(),
                    color,
                    angle: *angle,
                    scale: *scale,
                    double: 0,
                    style: HATCH_STYLE_OUTER,
                    pattern_type: HATCH_TYPE_PREDEFINED,
                    definition: None,
                };
                hatch_doc::set_pattern_fill(doc, id, false, fill).map_err(doc_err)?;
            }
            HatchFill::Gradient(g) => {
                let gradient = Gradient {
                    color1: g.color1,
                    color2: g.color2,
                    rotation: g.rotation,
                    centered: g.centered,
                    one_color: g.one_color,
                    tint: g.tint,
                    name: g.name.clone(),
                    ..Gradient::default()
                };
                hatch_doc::set_gradient(doc, id, false, gradient).map_err(doc_err)?;
            }
        }
        for path in &p.paths {
            let hatch = hatch_doc::hatch_mut(doc, id).map_err(doc_err)?;
            match path {
                HatchPath::Polyline { points, bulges, closed, flags } => {
                    hatch.add_polyline_path(&polyline_vertices(points, bulges)?, *closed, *flags).map_err(doc_err)?;
                }
                HatchPath::Edge { edges, flags } => {
                    hatch.add_edge_path(*flags);
                    let index = hatch.paths.len() - 1;
                    for edge in edges {
                        add_edge(hatch, index, edge).map_err(doc_err)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn add_edge(hatch: &mut dxf_doc::hatch::Hatch, path: usize, edge: &HatchEdge) -> Result<(), PyErr> {
    match edge {
        HatchEdge::Line { start, end } => hatch.add_line(path, *start, *end),
        HatchEdge::Arc { center, radius, start, end, counter_clockwise } => {
            hatch.add_arc(path, *center, *radius, *start, *end, counter_clockwise.unwrap_or(true))
        }
        HatchEdge::Ellipse { center, major, ratio, start, end, counter_clockwise } => {
            hatch.add_ellipse(path, *center, *major, *ratio, *start, *end, counter_clockwise.unwrap_or(true))
        }
        HatchEdge::Spline { fit_points, control_points, knots, degree } => {
            let mut args = SplineArgs { fit_points: fit_points.clone(), control_points: control_points.clone(), knots: knots.clone(), ..SplineArgs::default() };
            if let Some(degree) = degree {
                args.degree = *degree;
            }
            hatch.add_spline(path, args)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dxf_doc::hatch::{Edge, Path};
    use serde_json::json;

    fn params(fill: HatchFill, paths: Vec<HatchPath>) -> HatchParams {
        HatchParams { common: CommonAttribs::default(), elevation: None, fill, paths }
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64, flags: Option<i64>) -> HatchPath {
        HatchPath::Polyline { points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], bulges: None, closed: true, flags }
    }

    fn paths_of(f: &Facade, handle: &str) -> Vec<Path> {
        let id = f.id_of(handle).unwrap();
        f.doc.tables.db.alive(id).unwrap().extra.hatch.clone().unwrap().paths
    }

    // Oracle values: ezdxf 1.4.5b0, R2018 modelspace.
    #[test]
    fn solid_polyline_rect() {
        let mut f = Facade::new("R2018").unwrap();
        let mut p = params(HatchFill::Solid, vec![rect(0.0, 0.0, 10.0, 5.0, None)]);
        p.common.color = Some(3);
        p.elevation = Some(2.0);
        let handle = f.add_hatch("Model", p).unwrap();
        let view = f.entity(&handle).unwrap();
        assert_eq!(view.dxftype, "HATCH");
        assert_eq!(view.attribs["solid_fill"], json!(1));
        assert_eq!(view.attribs["pattern_name"], json!("SOLID"));
        assert_eq!(view.attribs["color"], json!(3));
        assert_eq!(view.attribs["elevation"], json!([0.0, 0.0, 2.0]));
        let paths = paths_of(&f, &handle);
        assert_eq!(paths.len(), 1);
        match &paths[0] {
            Path::Polyline { flags, is_closed, vertices, .. } => {
                assert_eq!((*flags, *is_closed, vertices.len()), (3, 1, 4));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(f.entities("Model").unwrap().len(), 1);
        let text = f.write_string().unwrap();
        assert!(text.contains("HATCH"));
    }

    #[test]
    fn pattern_with_hole() {
        let mut f = Facade::new("R2018").unwrap();
        let fill = HatchFill::Pattern { name: "ANSI31".into(), angle: 45.0, scale: 2.0 };
        let paths = vec![rect(0.0, 0.0, 10.0, 10.0, Some(1)), rect(2.0, 2.0, 4.0, 4.0, Some(0))];
        let handle = f.add_hatch("Model", params(fill, paths)).unwrap();
        let view = f.entity(&handle).unwrap();
        assert_eq!(view.attribs["solid_fill"], json!(0));
        assert_eq!(view.attribs["pattern_name"], json!("ANSI31"));
        assert_eq!(view.attribs["pattern_scale"], json!(2.0));
        assert_eq!(view.attribs["pattern_angle"], json!(45.0));
        assert_eq!(view.attribs["hatch_style"], json!(1));
        let flags: Vec<i64> = paths_of(&f, &handle)
            .iter()
            .map(|p| match p {
                Path::Polyline { flags, .. } | Path::Edges { flags, .. } => *flags,
            })
            .collect();
        assert_eq!(flags, vec![3, 2]);
        let hatch = f.doc.tables.db.alive(f.id_of(&handle).unwrap()).unwrap().extra.hatch.clone().unwrap();
        assert_eq!(hatch.pattern.unwrap().len(), 1);
    }

    #[test]
    fn edge_path_line_and_arc() {
        let mut f = Facade::new("R2018").unwrap();
        let edges = vec![
            HatchEdge::Line { start: [0.0, 0.0], end: [4.0, 0.0] },
            HatchEdge::Arc { center: [2.0, 0.0], radius: 2.0, start: 0.0, end: 180.0, counter_clockwise: None },
        ];
        let handle = f.add_hatch("Model", params(HatchFill::Solid, vec![HatchPath::Edge { edges, flags: None }])).unwrap();
        let paths = paths_of(&f, &handle);
        assert_eq!(paths.len(), 1);
        match &paths[0] {
            Path::Edges { flags, edges, .. } => {
                assert_eq!((*flags, edges.len()), (1, 2));
                assert!(matches!(edges[1], Edge::Arc { ccw: true, .. }));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn spline_and_ellipse_edges() {
        let mut f = Facade::new("R2018").unwrap();
        let edges = vec![
            HatchEdge::Ellipse { center: [0.0, 0.0], major: [2.0, 0.0], ratio: 0.5, start: 0.0, end: 360.0, counter_clockwise: Some(false) },
            HatchEdge::Spline { fit_points: None, control_points: Some(vec![[0.0, 0.0], [1.0, 2.0], [2.0, 2.0], [3.0, 0.0]]), knots: None, degree: None },
        ];
        let handle = f.add_hatch("Model", params(HatchFill::Solid, vec![HatchPath::Edge { edges, flags: Some(0) }])).unwrap();
        match &paths_of(&f, &handle)[0] {
            Path::Edges { flags, edges, .. } => {
                assert_eq!(*flags, 0);
                assert!(matches!(edges[0], Edge::Ellipse { ccw: false, .. }));
                match &edges[1] {
                    Edge::Spline(s) => assert_eq!((s.degree, s.knots.len()), (3, 8)),
                    other => panic!("unexpected {other:?}"),
                }
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn gradient_hatch() {
        let mut f = Facade::new("R2018").unwrap();
        let g = HatchGradient { color1: [255, 0, 0], color2: [0, 0, 255], rotation: 30.0, name: "SPHERICAL".into(), ..HatchGradient::default() };
        let handle = f.add_hatch("Model", params(HatchFill::Gradient(g), vec![rect(0.0, 0.0, 1.0, 1.0, None)])).unwrap();
        let view = f.entity(&handle).unwrap();
        assert_eq!(view.attribs["solid_fill"], json!(1));
        assert_eq!(view.attribs["pattern_name"], json!("SOLID"));
        let hatch = f.doc.tables.db.alive(f.id_of(&handle).unwrap()).unwrap().extra.hatch.clone().unwrap();
        let gradient = hatch.gradient.unwrap();
        assert_eq!((gradient.name.as_str(), gradient.rotation, gradient.color1), ("SPHERICAL", 30.0, [255, 0, 0]));
    }

    #[test]
    fn bulged_polyline() {
        let mut f = Facade::new("R2018").unwrap();
        let path = HatchPath::Polyline { points: vec![[0.0, 0.0], [2.0, 0.0], [2.0, 2.0]], bulges: Some(vec![0.5, 0.0, 0.0]), closed: true, flags: None };
        let handle = f.add_hatch("Model", params(HatchFill::Solid, vec![path])).unwrap();
        match &paths_of(&f, &handle)[0] {
            Path::Polyline { vertices, .. } => assert_eq!(vertices[0], [0.0, 0.0, 0.5]),
            other => panic!("unexpected {other:?}"),
        }
        let bad = HatchPath::Polyline { points: vec![[0.0, 0.0]], bulges: Some(vec![]), closed: true, flags: None };
        assert_eq!(f.add_hatch("Model", params(HatchFill::Solid, vec![bad])).unwrap_err().kind, "DXFValueError");
    }

    #[test]
    fn errors_match_oracle() {
        let mut r12 = Facade::new("R12").unwrap();
        assert_eq!(r12.add_hatch("Model", params(HatchFill::Solid, vec![])).unwrap_err().kind, "DXFVersionError");

        let mut r2000 = Facade::new("R2000").unwrap();
        let gradient = HatchFill::Gradient(HatchGradient::default());
        assert_eq!(r2000.add_hatch("Model", params(gradient, vec![])).unwrap_err().kind, "DXFVersionError");
        assert!(r2000.entities("Model").unwrap().is_empty());

        let mut f = Facade::new("R2018").unwrap();
        let bad_name = HatchFill::Gradient(HatchGradient { name: "BAD".into(), ..HatchGradient::default() });
        assert_eq!(f.add_hatch("Model", params(bad_name, vec![])).unwrap_err().kind, "DXFValueError");
        let ellipse = HatchEdge::Ellipse { center: [0.0, 0.0], major: [1.0, 0.0], ratio: 2.0, start: 0.0, end: 360.0, counter_clockwise: None };
        let path = HatchPath::Edge { edges: vec![ellipse], flags: None };
        assert_eq!(f.add_hatch("Model", params(HatchFill::Solid, vec![path])).unwrap_err().kind, "DXFValueError");
        assert_eq!(f.add_hatch("Nope", params(HatchFill::Solid, vec![])).unwrap_err().kind, "KeyError");
        assert!(f.entities("Model").unwrap().is_empty());
    }
}
