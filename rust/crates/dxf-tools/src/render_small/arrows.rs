//! Port of `ezdxf.render.arrows` (shape geometry + entity description;
//! BLOCK creation is not ported).

use crate::render_small::shape::{Shape2d, P};

pub const DEFAULT_ARROW_ANGLE: f64 = 18.924644;
const DEG2RAD: f64 = std::f64::consts::PI / 180.0;

#[derive(Debug, Clone, PartialEq)]
pub enum ArrowEntity {
    Line { start: P, end: P },
    LwPolyline { points: Vec<(f64, f64, f64)>, closed: bool, const_width: Option<f64> },
    Solid { vtx: [P; 4] },
    Circle { center: P, radius: f64 },
    Arc { center: P, radius: f64, start_angle: f64, end_angle: f64 },
}

const ACAD: [&str; 20] = [
    "", "DOT", "DOTSMALL", "DOTBLANK", "ORIGIN", "ORIGIN2", "OPEN", "OPEN90", "OPEN30", "CLOSED", "SMALL", "NONE",
    "OBLIQUE", "BOXFILLED", "BOXBLANK", "CLOSEDBLANK", "DATUMFILLED", "DATUMBLANK", "INTEGRAL", "ARCHTICK",
];
const EZDXF: [&str; 3] = ["EZ_ARROW", "EZ_ARROW_BLANK", "EZ_ARROW_FILLED"];
const ORIGIN_ZERO: [&str; 6] = ["ARCHTICK", "OBLIQUE", "DOTSMALL", "SMALL", "INTEGRAL", "NONE"];
const EXTENSIONS_ALLOWED: [&str; 6] = ["ARCHTICK", "OBLIQUE", "NONE", "SMALL", "INTEGRAL", "DOTSMALL"];

pub fn is_acad_arrow(item: &str) -> bool {
    ACAD.contains(&item.to_uppercase().as_str())
}

pub fn is_ezdxf_arrow(item: &str) -> bool {
    EZDXF.contains(&item.to_uppercase().as_str())
}

pub fn has_extension_line(name: &str) -> bool {
    EXTENSIONS_ALLOWED.contains(&name)
}

pub fn contains(item: &str) -> bool {
    is_acad_arrow(item) || is_ezdxf_arrow(item)
}

pub fn block_name(name: &str) -> String {
    if !is_acad_arrow(name) {
        name.to_uppercase()
    } else if name.is_empty() {
        "_CLOSEDFILLED".to_string()
    } else {
        format!("_{}", name.to_uppercase())
    }
}

pub fn arrow_name(block_name: &str) -> String {
    if let Some(rest) = block_name.strip_prefix('_') {
        let name = rest.to_uppercase();
        if name == "CLOSEDFILLED" {
            return String::new();
        }
        if is_acad_arrow(&name) {
            return name;
        }
    }
    block_name.to_string()
}

pub fn connection_point(name: &str, insert: P, scale: f64, rotation: f64) -> P {
    if ORIGIN_ZERO.contains(&arrow_name(name).as_str()) {
        return insert;
    }
    let a = rotation * DEG2RAD;
    (insert.0 - a.cos() * scale, insert.1 - a.sin() * scale)
}

pub fn arrow_length(name: &str, scale: f64) -> f64 {
    if ORIGIN_ZERO.contains(&arrow_name(name).as_str()) {
        0.0
    } else {
        scale
    }
}

fn open_arrow(size: f64, angle: f64) -> Vec<P> {
    let h = (angle / 2.0).to_radians().sin() * size;
    vec![(-size, h), (0.0, 0.0), (-size, -h)]
}

fn arrow2(size: f64, angle: f64, beta: f64) -> Vec<P> {
    let h = (angle / 2.0).to_radians().sin() * size;
    let back_step = beta.to_radians().tan() * h;
    vec![(-size, h), (0.0, 0.0), (-size, -h), (-size + back_step, 0.0)]
}

fn placed(points: Vec<P>, insert: P, angle: f64) -> Shape2d {
    let mut s = Shape2d::new(&points);
    let _ = s.rotate(angle, None);
    let _ = s.translate(insert);
    s
}

fn lerp(a: P, b: P) -> P {
    (a.0 + (b.0 - a.0) * 0.5, a.1 + (b.1 - a.1) * 0.5)
}

fn poly(points: &[P], closed: bool, const_width: Option<f64>) -> ArrowEntity {
    ArrowEntity::LwPolyline { points: points.iter().map(|p| (p.0, p.1, 0.0)).collect(), closed, const_width }
}

fn line(start: P, end: P) -> ArrowEntity {
    ArrowEntity::Line { start, end }
}

/// `ARROWS.arrow_shape(name, ...)` + `render()`; `None` for unknown names
/// (oracle: `virtual_entities` yields nothing if `name not in ARROWS`).
pub fn virtual_entities(name: &str, insert: P, size: f64, rotation: f64) -> Vec<ArrowEntity> {
    if !contains(name) {
        return vec![];
    }
    let name = name.to_uppercase();
    let mut size = size;
    if name == "DOTSMALL" {
        size *= 0.25;
    } else if name == "SMALL" {
        size *= 0.5;
    }
    let angle = rotation;
    match name.as_str() {
        "NONE" => vec![],
        "OBLIQUE" | "ARCHTICK" => {
            let s2 = size / 2.0;
            let sh = placed(vec![(-s2, -s2), (s2, s2)], insert, angle).vertices;
            if name == "OBLIQUE" {
                vec![line(sh[0], sh[1])]
            } else {
                vec![poly(&sh, false, Some(size * 0.15))]
            }
        }
        "" | "CLOSED" | "CLOSEDBLANK" => {
            let sh = placed(open_arrow(size, DEFAULT_ARROW_ANGLE), insert, angle).vertices;
            match name.as_str() {
                "" => vec![ArrowEntity::Solid { vtx: [sh[0], sh[1], sh[2], sh[2]] }],
                "CLOSED" => vec![poly(&sh, true, None), line(sh[1], lerp(sh[0], sh[2]))],
                _ => vec![poly(&sh, true, None)],
            }
        }
        "OPEN" | "OPEN30" | "OPEN90" => {
            let a = match name.as_str() {
                "OPEN" => DEFAULT_ARROW_ANGLE,
                "OPEN30" => 30.0,
                _ => 90.0,
            };
            let mut pts = open_arrow(size, a);
            pts.push((-1.0, 0.0));
            let sh = placed(pts, insert, angle).vertices;
            vec![poly(&sh[..sh.len() - 1], false, None), line(sh[1], sh[sh.len() - 1])]
        }
        "SMALL" | "ORIGIN" | "DOTBLANK" | "ORIGIN2" | "DOTSMALL" | "DOT" => {
            let radius = size / 2.0;
            let sh = placed(vec![(0.0, 0.0), (-radius, 0.0), (-size, 0.0)], insert, angle).vertices;
            let circle = |r: f64| ArrowEntity::Circle { center: sh[0], radius: r };
            let dot_small = || {
                let d = (radius / 2.0, 0.0);
                let p1 = (sh[0].0 - d.0, sh[0].1 - d.1);
                let p2 = (sh[0].0 + d.0, sh[0].1 + d.1);
                ArrowEntity::LwPolyline {
                    points: vec![(p1.0, p1.1, 1.0), (p2.0, p2.1, 1.0)],
                    closed: true,
                    const_width: Some(radius),
                }
            };
            match name.as_str() {
                "SMALL" => vec![circle(radius)],
                "ORIGIN" => vec![circle(radius), line(sh[0], sh[2])],
                "DOTBLANK" => vec![circle(radius), line(sh[1], sh[2])],
                "ORIGIN2" => vec![circle(radius), circle(radius / 2.0), line(sh[1], sh[2])],
                "DOTSMALL" => vec![dot_small()],
                _ => vec![line(sh[1], sh[2]), dot_small()],
            }
        }
        "BOXBLANK" | "BOXFILLED" => {
            let s2 = size / 2.0;
            let sh = placed(
                vec![(-s2, -s2), (s2, -s2), (s2, s2), (-s2, s2), (-s2, 0.0), (-size, 0.0)],
                insert,
                angle,
            )
            .vertices;
            let head = if name == "BOXBLANK" {
                poly(&sh[0..4], true, None)
            } else {
                ArrowEntity::Solid { vtx: [sh[0], sh[1], sh[3], sh[2]] }
            };
            vec![head, line(sh[4], sh[5])]
        }
        "INTEGRAL" => {
            let radius = size * 0.3535534;
            let sh = placed(vec![(0.0, 0.0), (-radius, 0.0), (radius, 0.0)], insert, angle).vertices;
            vec![
                ArrowEntity::Arc { center: sh[1], radius, start_angle: -90.0 + angle, end_angle: angle },
                ArrowEntity::Arc { center: sh[2], radius, start_angle: 90.0 + angle, end_angle: 180.0 + angle },
            ]
        }
        "DATUMBLANK" | "DATUMFILLED" => {
            let d = 0.577350269 * size;
            let sh = placed(vec![(0.0, d), (0.0, -d), (-size, 0.0)], insert, angle).vertices;
            if name == "DATUMBLANK" {
                vec![poly(&sh, true, None)]
            } else {
                vec![ArrowEntity::Solid { vtx: [sh[0], sh[1], sh[2], sh[2]] }]
            }
        }
        _ => {
            // EZ_ARROW, EZ_ARROW_BLANK, EZ_ARROW_FILLED
            let mut pts = arrow2(size, DEFAULT_ARROW_ANGLE, 45.0);
            pts.push((-1.0, 0.0));
            let sh = placed(pts, insert, angle).vertices;
            let n = sh.len();
            match name.as_str() {
                "EZ_ARROW_BLANK" => vec![poly(&sh[..n - 1], true, None), line(sh[n - 2], sh[n - 1])],
                "EZ_ARROW" => vec![poly(&sh[..n - 1], true, None), line(sh[1], sh[n - 1])],
                _ => vec![
                    ArrowEntity::Solid { vtx: [sh[0], sh[1], sh[3], sh[2]] },
                    line(sh[n - 2], sh[n - 1]),
                ],
            }
        }
    }
}
