//! VIEWPORT API of `src/ezdxf/entities/viewport.py`: frozen-layer list,
//! visibility, clipping rectangle, scale / view direction / transformation
//! matrix and the modelspace limits (fast and rotated slow path).
//! Errors are Python exception type names.

use crate::entity::{Entity, EntityDef};
use dxf_codec::tag::TagValue;
use dxf_codec::text::{compile_text, CompiledItem};
use dxf_codec::xtags::XTags;
use dxf_math::Matrix44;
use serde_json::{json, Value};

type Res<T> = Result<T, String>;

const VSF_NON_RECTANGULAR_CLIPPING: i64 = 0x10000;

pub struct ViewportApi {
    pub entity: Entity,
    pub frozen: Vec<String>,
}

fn key(name: &str) -> String {
    name.to_lowercase()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn pt(v: &Value) -> [f64; 3] {
    let a = v.as_array();
    let at = |i: usize| a.and_then(|a| a.get(i)).map(num).unwrap_or(0.0);
    [at(0), at(1), at(2)]
}

fn determinant(m: &[f64; 16]) -> f64 {
    m[0] * m[5] * m[10] * m[15] - m[0] * m[5] * m[11] * m[14] + m[0] * m[6] * m[11] * m[13] - m[0] * m[6] * m[9] * m[15] + m[0] * m[7] * m[9] * m[14]
        - m[0] * m[7] * m[10] * m[13]
        - m[1] * m[6] * m[11] * m[12]
        + m[1] * m[6] * m[8] * m[15]
        - m[1] * m[7] * m[8] * m[14]
        + m[1] * m[7] * m[10] * m[12]
        - m[1] * m[4] * m[10] * m[15]
        + m[1] * m[4] * m[11] * m[14]
        + m[2] * m[7] * m[8] * m[13]
        - m[2] * m[7] * m[9] * m[12]
        + m[2] * m[4] * m[9] * m[15]
        - m[2] * m[4] * m[11] * m[13]
        + m[2] * m[5] * m[11] * m[12]
        - m[2] * m[5] * m[8] * m[15]
        - m[3] * m[4] * m[9] * m[14]
        + m[3] * m[4] * m[10] * m[13]
        - m[3] * m[5] * m[10] * m[12]
        + m[3] * m[5] * m[8] * m[14]
        - m[3] * m[6] * m[8] * m[13]
        + m[3] * m[6] * m[9] * m[12]
}

/// Cython `Matrix44.inverse`: `ZeroDivisionError` for a zero determinant.
fn inverse(m: &[f64; 16]) -> Res<[f64; 16]> {
    let det = determinant(m);
    if det == 0.0 {
        return Err("ZeroDivisionError".into());
    }
    let f = 1.0 / det;
    let mut r = [0.0; 16];
    r[0] = (m[6] * m[11] * m[13] - m[7] * m[10] * m[13] + m[7] * m[9] * m[14] - m[5] * m[11] * m[14] - m[6] * m[9] * m[15] + m[5] * m[10] * m[15]) * f;
    r[1] = (m[3] * m[10] * m[13] - m[2] * m[11] * m[13] - m[3] * m[9] * m[14] + m[1] * m[11] * m[14] + m[2] * m[9] * m[15] - m[1] * m[10] * m[15]) * f;
    r[2] = (m[2] * m[7] * m[13] - m[3] * m[6] * m[13] + m[3] * m[5] * m[14] - m[1] * m[7] * m[14] - m[2] * m[5] * m[15] + m[1] * m[6] * m[15]) * f;
    r[3] = (m[3] * m[6] * m[9] - m[2] * m[7] * m[9] - m[3] * m[5] * m[10] + m[1] * m[7] * m[10] + m[2] * m[5] * m[11] - m[1] * m[6] * m[11]) * f;
    r[4] = (m[7] * m[10] * m[12] - m[6] * m[11] * m[12] - m[7] * m[8] * m[14] + m[4] * m[11] * m[14] + m[6] * m[8] * m[15] - m[4] * m[10] * m[15]) * f;
    r[5] = (m[2] * m[11] * m[12] - m[3] * m[10] * m[12] + m[3] * m[8] * m[14] - m[0] * m[11] * m[14] - m[2] * m[8] * m[15] + m[0] * m[10] * m[15]) * f;
    r[6] = (m[3] * m[6] * m[12] - m[2] * m[7] * m[12] - m[3] * m[4] * m[14] + m[0] * m[7] * m[14] + m[2] * m[4] * m[15] - m[0] * m[6] * m[15]) * f;
    r[7] = (m[2] * m[7] * m[8] - m[3] * m[6] * m[8] + m[3] * m[4] * m[10] - m[0] * m[7] * m[10] - m[2] * m[4] * m[11] + m[0] * m[6] * m[11]) * f;
    r[8] = (m[5] * m[11] * m[12] - m[7] * m[9] * m[12] + m[7] * m[8] * m[13] - m[4] * m[11] * m[13] - m[5] * m[8] * m[15] + m[4] * m[9] * m[15]) * f;
    r[9] = (m[3] * m[9] * m[12] - m[1] * m[11] * m[12] - m[3] * m[8] * m[13] + m[0] * m[11] * m[13] + m[1] * m[8] * m[15] - m[0] * m[9] * m[15]) * f;
    r[10] = (m[1] * m[7] * m[12] - m[3] * m[5] * m[12] + m[3] * m[4] * m[13] - m[0] * m[7] * m[13] - m[1] * m[4] * m[15] + m[0] * m[5] * m[15]) * f;
    r[11] = (m[3] * m[5] * m[8] - m[1] * m[7] * m[8] - m[3] * m[4] * m[9] + m[0] * m[7] * m[9] + m[1] * m[4] * m[11] - m[0] * m[5] * m[11]) * f;
    r[12] = (m[6] * m[9] * m[12] - m[5] * m[10] * m[12] - m[6] * m[8] * m[13] + m[4] * m[10] * m[13] + m[5] * m[8] * m[14] - m[4] * m[9] * m[14]) * f;
    r[13] = (m[1] * m[10] * m[12] - m[2] * m[9] * m[12] + m[2] * m[8] * m[13] - m[0] * m[10] * m[13] - m[1] * m[8] * m[14] + m[0] * m[9] * m[14]) * f;
    r[14] = (m[2] * m[5] * m[12] - m[1] * m[6] * m[12] - m[2] * m[4] * m[13] + m[0] * m[6] * m[13] + m[1] * m[4] * m[14] - m[0] * m[5] * m[14]) * f;
    r[15] = (m[1] * m[6] * m[8] - m[2] * m[5] * m[8] + m[2] * m[4] * m[9] - m[0] * m[6] * m[9] - m[1] * m[4] * m[10] + m[0] * m[5] * m[10]) * f;
    Ok(r)
}

fn isclose(a: f64, b: f64) -> bool {
    (a - b).abs() <= (1e-9 * a.abs().max(b.abs())).max(1e-12)
}

impl ViewportApi {
    fn attr(&self, key: &str) -> Res<Value> {
        self.entity.ns.attr(key).map_err(|e| e.to_string())
    }

    fn f(&self, key: &str) -> Res<f64> {
        Ok(num(&self.attr(key)?))
    }

    fn layer_index(&self, name: &str) -> Option<usize> {
        let k = key(name);
        self.frozen.iter().position(|n| key(n) == k)
    }

    fn is_visible(&self) -> Res<bool> {
        if self.entity.ns.hasattr("status") {
            return Ok(self.f("status")? > 0.0);
        }
        Ok(self.f("id")? > 1.0)
    }

    fn corners(&self) -> Res<Vec<[f64; 2]>> {
        let c = pt(&self.attr("center")?);
        let w2 = self.f("width")? / 2.0;
        let h2 = self.f("height")? / 2.0;
        Ok(vec![[c[0] - w2, c[1] - h2], [c[0] + w2, c[1] - h2], [c[0] + w2, c[1] + h2], [c[0] - w2, c[1] + h2]])
    }

    fn scale(&self) -> Res<f64> {
        let msp = self.f("view_height")?;
        if msp.abs() < 1e-12 {
            return Ok(0.0);
        }
        Ok(self.f("height")? / msp)
    }

    fn view_direction(&self) -> Res<[f64; 3]> {
        let v = pt(&self.attr("view_direction_vector")?);
        let mag = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if mag == 0.0 {
            return Ok([0.0, 0.0, 1.0]);
        }
        let s = 1.0 / mag;
        Ok([v[0] * s, v[1] * s, v[2] * s])
    }

    fn matrix(&self) -> Res<Matrix44> {
        let scale = self.scale()?;
        let angle = self.f("view_twist_angle")?;
        let msp = pt(&self.attr("view_center_point")?);
        let c = pt(&self.attr("center")?);
        let off = [c[0] - msp[0] * scale, c[1] - msp[1] * scale];
        let base = pt(&self.attr("view_target_point")?);
        let mut m = Matrix44::translate(-base[0], -base[1], -base[2]).mul(Matrix44::scale(scale, None, None));
        if angle != 0.0 {
            m = m.mul(Matrix44::z_rotate(angle.to_radians()));
        }
        Ok(m.mul(Matrix44::translate(off[0], off[1], 0.0)))
    }

    fn aspect(&self) -> Res<f64> {
        let h = self.f("height")?;
        if h == 0.0 {
            return Ok(0.0);
        }
        Ok(self.f("width")? / h)
    }

    fn limits(&self) -> Res<Value> {
        if self.f("view_twist_angle")? != 0.0 {
            let inv = inverse(&self.matrix()?.as_array())?;
            let c = pt(&self.attr("center")?);
            let w2 = self.f("width")? / 2.0;
            let h2 = self.f("height")? / 2.0;
            let frame = [[-w2 + c[0], -h2 + c[1]], [w2 + c[0], -h2 + c[1]], [w2 + c[0], h2 + c[1]], [-w2 + c[0], h2 + c[1]]];
            let pts: Vec<[f64; 2]> = frame.iter().map(|p| [p[0] * inv[0] + p[1] * inv[4] + inv[12], p[0] * inv[1] + p[1] * inv[5] + inv[13]]).collect();
            let minx = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
            let miny = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
            let maxx = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
            let maxy = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
            return Ok(json!([minx, miny, maxx, maxy]));
        }
        let vc = pt(&self.attr("view_center_point")?);
        let vt = pt(&self.attr("view_target_point")?);
        let (mx, my) = (vc[0] + vt[0], vc[1] + vt[1]);
        let height = self.f("view_height")?;
        let ratio = self.aspect()?;
        if ratio == 0.0 {
            return Err("ValueError".into());
        }
        let w2 = height * ratio * 0.5;
        let h2 = height * 0.5;
        Ok(json!([mx - w2, my - h2, mx + w2, my + h2]))
    }

    fn step(&mut self, step: &Value) -> Res<Value> {
        let op = step.get("op").and_then(Value::as_str).unwrap_or("?");
        let name = step.get("name").and_then(Value::as_str).unwrap_or("");
        match op {
            "freeze" => {
                if self.layer_index(name).is_none() {
                    self.frozen.push(name.to_string());
                }
                Ok(Value::Null)
            }
            "thaw" => {
                if let Some(i) = self.layer_index(name) {
                    self.frozen.remove(i);
                }
                Ok(Value::Null)
            }
            "is_frozen" => Ok(json!(self.layer_index(name).is_some())),
            "frozen" => Ok(json!(self.frozen)),
            "is_visible" => Ok(json!(self.is_visible()?)),
            "corners" => Ok(json!(self.corners()?)),
            "rect" => {
                let c = self.corners()?;
                Ok(json!([c[0], c[2]]))
            }
            "has_extended_clipping_path" => {
                let flags = self.attr("flags")?.as_i64().unwrap_or(0);
                if flags & VSF_NON_RECTANGULAR_CLIPPING == 0 {
                    return Ok(json!(false));
                }
                Ok(json!(self.attr("clipping_boundary_handle")?.as_str() != Some("0")))
            }
            "scale" => Ok(json!(self.scale()?)),
            "view_direction" => Ok(json!(self.view_direction()?)),
            "is_top_view" => {
                let d = self.view_direction()?;
                Ok(json!(isclose(d[0], 0.0) && isclose(d[1], 0.0) && isclose(d[2], 1.0)))
            }
            "view_center" => Ok(json!(pt(&self.attr("view_center_point")?))),
            "matrix" => Ok(json!(self.matrix()?.as_array())),
            "aspect" => Ok(json!(self.aspect()?)),
            "limits" => self.limits(),
            "post_load" => {
                let names = step.get("names").and_then(Value::as_object);
                self.frozen = self
                    .frozen
                    .iter()
                    .filter_map(|h| names.and_then(|n| n.get(h)).and_then(Value::as_str).map(String::from))
                    .collect();
                Ok(json!(self.frozen))
            }
            _ => Err(format!("unknown viewport op: {op}")),
        }
    }
}

fn load(case: &Value, def: &EntityDef) -> Res<ViewportApi> {
    let mut frozen = Vec::new();
    let marker = case.get("marker").and_then(Value::as_str).unwrap_or("AcDbViewport");
    if let Some(text) = case.get("text").and_then(Value::as_str) {
        let mut structure = compile_text(text).map_err(|e| e.to_string()).and_then(|i| XTags::split(i).map_err(|e| e.to_string()))?;
        let is_marker = |s: &Vec<CompiledItem>| matches!(s.first(), Some(CompiledItem::Tag(t)) if t.code == 100 && matches!(&t.value, TagValue::Str(n) if n == marker));
        if let Some(pos) = structure.subclasses.iter().position(is_marker) {
            let group = std::mem::take(&mut structure.subclasses[pos]);
            for item in group {
                match &item {
                    CompiledItem::Tag(t) if t.code == 331 => frozen.push(match &t.value {
                        TagValue::Str(s) => s.clone(),
                        TagValue::Int(n) => n.to_string(),
                        TagValue::Float(x) => x.to_string(),
                    }),
                    _ => structure.subclasses[pos].push(item),
                }
            }
        }
        let entity = Entity::load(&def.dxftype, def.schema.clone(), &def.mapping, &structure);
        return Ok(ViewportApi { entity, frozen });
    }
    let mut entity = Entity::load(&def.dxftype, def.schema.clone(), &def.mapping, &XTags::empty());
    entity.ns.unprotected_set("handle", json!("ABBA"));
    entity.ns.unprotected_set("owner", json!("0"));
    if let Some(attrs) = case.get("dxfattribs").and_then(Value::as_object) {
        for (k, v) in attrs {
            entity.ns.set(k, v.clone()).map_err(|e| e.to_string())?;
        }
    }
    Ok(ViewportApi { entity, frozen })
}

/// Runs one `ty: "viewport_api"` case.
pub fn run_case(case: &Value) -> Value {
    let built = EntityDef::from_case(case).and_then(|def| load(case, &def));
    let mut api = match built {
        Ok(a) => a,
        Err(e) => return json!({"error": e}),
    };
    let steps = case.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
    Value::Array(
        steps
            .iter()
            .map(|s| match api.step(s) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            })
            .collect(),
    )
}
