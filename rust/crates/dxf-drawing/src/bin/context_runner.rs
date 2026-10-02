//! Fixture runner for `RenderContext` (upstream test_810): replays an op-script on
//! `Drawing::new(version)` and reports one result per step.
//!
//! Usage: context_runner <input.json> <output.json>

use dxf_addons2::acadctb::{Data, Styles, Table};
use dxf_doc::docops;
use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::factories::{self, Args, Attribs};
use dxf_doc::hatch::{Gradient, PatternLine};
use dxf_doc::hatch_doc::{self, PatternFill};
use dxf_doc::layer_ovr::{self, standards, LayerOverrides};
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{BLOCK_RECORD, LAYER, LTYPE, STYLE};
use dxf_drawing::context::{self as ctx, Ctb, Filling, LayerProperties, Properties, RenderContext};
use dxf_tools::colors;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::rc::Rc;

const ACAD_APPID: &str = "ACAD";
const TRANSPARENCY_APPID: &str = "AcCmTransparency";
const FONT_DEFAULT_FLAGS: i64 = 34;
const FONT_ITALIC: i64 = 1 << 26;
const FONT_BOLD: i64 = 1 << 27;

struct State {
    doc: Drawing,
    ids: HashMap<String, Id>,
    ctbs: HashMap<String, Table>,
    ctxs: HashMap<String, RenderContext>,
}

fn s<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or_else(|| panic!("step needs {key}"))
}

fn opt<'a>(step: &'a Value, key: &str) -> Option<&'a Value> {
    step.get(key).filter(|v| !v.is_null())
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().expect("floats").iter().map(f).collect()
}

fn pt(v: &Value) -> [f64; 2] {
    [f(&v[0]), f(&v[1])]
}

fn rgb(v: &Value) -> [i64; 3] {
    [v[0].as_i64().expect("r"), v[1].as_i64().expect("g"), v[2].as_i64().expect("b")]
}

fn id_of(st: &State, key: &str) -> Res<Id> {
    st.ids.get(key).copied().ok_or(PyErr::KeyError)
}

fn layer_of(st: &State, name: &str) -> Res<Id> {
    Ok(st.doc.tables.get(LAYER, &PyVal::Str(name.to_string()))?[0])
}

fn record_of(st: &State, layout: &str) -> Res<Id> {
    let name = if layout == "msp" { "*Model_Space" } else { layout };
    Ok(st.doc.tables.get(BLOCK_RECORD, &PyVal::Str(name.to_string()))?[0])
}

fn to_attribs(step: &Value, key: &str) -> Res<Attribs> {
    let Some(Value::Object(map)) = step.get(key) else { return Ok(Vec::new()) };
    map.iter().map(|(k, v)| Ok((k.clone(), PyVal::from_json(v)?))).collect()
}

fn definition(v: &Value) -> Vec<PatternLine> {
    v.as_array()
        .expect("definition")
        .iter()
        .map(|l| PatternLine { angle: f(&l[0]), base_point: pt(&l[1]), offset: pt(&l[2]), dashes: floats(&l[3]) })
        .collect()
}

fn dump_pattern(p: &Option<Vec<dxf_tools::pattern::PatLine>>) -> Value {
    match p {
        None => Value::Null,
        Some(lines) => json!(lines.iter().map(|l| json!([l.angle, [l.base.0, l.base.1], [l.offset.0, l.offset.1], l.dashes])).collect::<Vec<_>>()),
    }
}

fn dump_font(font: &Option<dxf_fonts::fonts::FontFace>) -> Value {
    match font {
        None => Value::Null,
        Some(f) => json!([f.filename, f.family, f.style, f.weight, f.width]),
    }
}

fn dump_filling(filling: &Option<Filling>) -> Value {
    match filling {
        None => Value::Null,
        Some(x) => json!({
            "type": x.kind, "name": x.name, "angle": x.angle, "color1": x.gradient_color1,
            "color2": x.gradient_color2, "centered": x.gradient_centered,
            "scale": x.pattern_scale, "pattern": dump_pattern(&x.pattern),
        }),
    }
}

fn dump_props(p: &Properties) -> Value {
    json!({
        "color": p.color, "pen": p.pen, "linetype_name": p.linetype_name,
        "linetype_pattern": p.linetype_pattern, "linetype_scale": p.linetype_scale,
        "lineweight": p.lineweight, "is_visible": p.is_visible, "layer": p.layer,
        "font": dump_font(&p.font), "filling": dump_filling(&p.filling), "units": p.units,
    })
}

fn dump_layer(p: &LayerProperties) -> Value {
    json!([p.layer, p.color, p.pen, p.is_visible, p.linetype_name, p.linetype_pattern, p.lineweight, p.has_aci_color_7])
}

fn ctb_arg(st: &State, v: Option<&Value>) -> Ctb {
    match v {
        None => Ctb::Path(String::new()),
        Some(Value::String(p)) => Ctb::Path(p.clone()),
        Some(o) => Ctb::Table(st.ctbs.get(o["$ctb"].as_str().expect("ctb name")).expect("ctb").clone()),
    }
}

fn ctx_ref<'a>(st: &'a State, step: &Value) -> Res<&'a RenderContext> {
    st.ctxs.get(s(step, "ctx")).ok_or(PyErr::KeyError)
}

fn set_transparency(st: &mut State, id: Id, value: f64) -> Res<()> {
    if !(0.0..=1.0).contains(&value) {
        return Err(PyErr::ValueError);
    }
    let _ = st.doc.tables.db.alive_mut(id)?.entity.discard_xdata(TRANSPARENCY_APPID);
    docops::set_xdata(&mut st.doc, id, TRANSPARENCY_APPID, &json!([["tag", 1071, colors::float2transparency(value)]]))
}

fn run_ctx(st: &mut State, step: &Value, op: &str) -> Res<Value> {
    match op {
        "ctb_new" => {
            let mut table = Table::new(false, "", 1.0, false);
            for entry in step["styles"].as_array().expect("styles") {
                let aci = entry[0].as_i64().expect("aci");
                let c = rgb(&entry[1]);
                table.new_style(&json!(aci), &Data::new(), None).map_err(|e| dxf_doc::tables::py_err(e))?;
                if let Styles::Ctb(v) = &mut table.styles {
                    v[aci as usize].set_color(c[0], c[1], c[2]);
                }
            }
            st.ctbs.insert(s(step, "as").to_string(), table);
        }
        "ctx_new" => {
            let ctb = ctb_arg(st, opt(step, "ctb"));
            let export = opt(step, "export_mode").is_some_and(|v| v.as_bool().expect("bool"));
            let doc = if step["nodoc"].as_bool().unwrap_or(false) { None } else { Some(&st.doc) };
            let c = RenderContext::new(doc, ctb, export)?;
            st.ctxs.insert(s(step, "as").to_string(), c);
        }
        "set_layout" => {
            let layout = st.doc.layouts_get(s(step, "layout"))?;
            let ctb = ctb_arg(st, opt(step, "ctb"));
            let c = st.ctxs.get_mut(s(step, "ctx")).ok_or(PyErr::KeyError)?;
            c.set_current_layout(&st.doc, &layout, &ctb)?;
        }
        "from_viewport" => {
            let vp = id_of(st, s(step, "vp"))?;
            let c = ctx_ref(st, step)?.from_viewport(&st.doc, vp)?;
            st.ctxs.insert(s(step, "as").to_string(), c);
        }
        "push_state" => {
            let e = id_of(st, s(step, "ref"))?;
            let props = ctx_ref(st, step)?.resolve_all(&st.doc.tables.db, e)?;
            st.ctxs.get_mut(s(step, "ctx")).ok_or(PyErr::KeyError)?.push_state(props);
        }
        "pop_state" => st.ctxs.get_mut(s(step, "ctx")).ok_or(PyErr::KeyError)?.pop_state()?,
        "set_colors" => {
            let c = st.ctxs.get_mut(s(step, "ctx")).ok_or(PyErr::KeyError)?;
            c.current_layout_properties.set_colors(s(step, "bg"), opt(step, "fg").and_then(Value::as_str))?;
        }
        "is_valid_color" => return Ok(json!(ctx::is_valid_color(&step["value"])?)),
        "override_off" => {
            let names: Vec<String> = step["names"].as_array().expect("names").iter().map(|n| n.as_str().expect("name").to_string()).collect();
            let c = st.ctxs.get_mut(s(step, "ctx")).ok_or(PyErr::KeyError)?;
            c.set_layer_properties_override(Some(Rc::new(move |layers: &mut [&mut LayerProperties]| ctx::set_layers_state(layers, &names, false))));
        }
        "rc" => {
            let c = ctx_ref(st, step)?;
            let db = &st.doc.tables.db;
            let m = s(step, "m");
            if m == "resolve_units" {
                return Ok(json!(c.resolve_units()));
            }
            if m == "resolve_aci_color" {
                return Ok(json!(c.resolve_aci_color(step["aci"].as_i64().expect("aci"), s(step, "layer"))?));
            }
            let e = id_of(st, s(step, "ref"))?;
            let layer = opt(step, "layer").and_then(Value::as_str);
            return Ok(match m {
                "resolve_all" => dump_props(&c.resolve_all(db, e)?),
                "resolve_visible" => json!(c.resolve_visible(db, e, layer)?),
                "resolve_layer" => json!(c.resolve_layer(db, e)?),
                "resolve_color" => json!(c.resolve_color(db, e, layer)?),
                "resolve_pen" => json!(c.resolve_pen(db, e, layer)?),
                "resolve_linetype" => {
                    let (name, pattern) = c.resolve_linetype(db, e, layer)?;
                    json!([name, pattern])
                }
                "resolve_lineweight" => json!(c.resolve_lineweight(db, e, layer)?),
                "resolve_linetype_scale" => json!(c.resolve_linetype_scale(db, e)?),
                "resolve_font" => dump_font(&c.resolve_font(db, e)?),
                "resolve_filling" => dump_filling(&c.resolve_filling(db, e)?),
                _ => return Err(PyErr::Unsupported),
            });
        }
        "layers_dump" => {
            let c = ctx_ref(st, step)?;
            let map: serde_json::Map<String, Value> = c.layers.iter().map(|(k, v)| (k.clone(), dump_layer(v))).collect();
            return Ok(Value::Object(map));
        }
        "ctx_attr" => {
            let c = ctx_ref(st, step)?;
            let l = &c.current_layout_properties;
            return Ok(match s(step, "name") {
                "units" => json!(c.units),
                "linetype_scale" => json!(c.linetype_scale),
                "pdsize" => json!(c.pdsize),
                "pdmode" => json!(c.pdmode),
                "measurement" => json!(c.measurement),
                "inside_block_reference" => json!(c.inside_block_reference()),
                "line_pattern" => json!(c.line_pattern),
                "fonts" => Value::Object(c.fonts.iter().map(|(k, v)| (k.clone(), dump_font(&Some(v.clone())))).collect()),
                "layout" => json!([l.name, l.units, l.background_color(), l.default_color(), l.has_dark_background()]),
                _ => return Err(PyErr::Unsupported),
            });
        }
        _ => return Err(PyErr::Unsupported),
    }
    Ok(Value::Null)
}

fn run_step(st: &mut State, step: &Value) -> Res<Value> {
    let op = s(step, "op");
    match op {
        "layer_add" => {
            let pv = |k: &str| opt(step, k).map(PyVal::from_json).transpose();
            st.doc.tables.add_layer(&PyVal::Str(s(step, "name").into()), pv("color")?, pv("linetype")?, pv("lineweight")?, pv("plot")?, pv("true_color")?, Vec::new())?;
        }
        "layer_set" => {
            let id = layer_of(st, s(step, "name"))?;
            st.doc.tables.db.set_ns(id, s(step, "attr"), step["value"].clone())?;
        }
        "layer_transp" => {
            let id = layer_of(st, s(step, "name"))?;
            set_transparency(st, id, f(&step["value"]))?;
        }
        "ltype_add" => {
            let pattern = PyVal::from_json(&step["pattern"])?;
            let desc = PyVal::Str(opt(step, "description").and_then(Value::as_str).unwrap_or("").to_string());
            st.doc.tables.add_ltype(&PyVal::Str(s(step, "name").into()), pattern, Some(desc), Vec::new())?;
        }
        "style_add" => {
            let id = st.doc.tables.add_style(&PyVal::Str(s(step, "name").into()), &PyVal::Str(s(step, "font").into()), Vec::new())?;
            if let Some(family) = opt(step, "family").and_then(Value::as_str) {
                let _ = st.doc.tables.db.alive_mut(id)?.entity.discard_xdata(ACAD_APPID);
                let mut flags = FONT_DEFAULT_FLAGS;
                if step["italic"].as_bool().unwrap_or(false) {
                    flags += FONT_ITALIC;
                }
                if step["bold"].as_bool().unwrap_or(false) {
                    flags += FONT_BOLD;
                }
                docops::set_xdata(&mut st.doc, id, ACAD_APPID, &json!([["tag", 1000, family], ["tag", 1071, flags]]))?;
            }
        }
        "new_block" => {
            let doc = &mut st.doc;
            doc.blocks.new_block(&mut doc.tables, &PyVal::Str(s(step, "name").to_string()), &PyVal::Tuple(vec![PyVal::Int(0), PyVal::Int(0)]), Vec::new())?;
        }
        "add" => {
            let record = record_of(st, s(step, "layout"))?;
            let mut args = Args::default();
            for a in step["args"].as_array().expect("args") {
                args.positional.push(PyVal::from_json(a)?);
            }
            let version = st.doc.version.clone();
            let id = factories::add(&mut st.doc.tables.db, &version, record, s(step, "m"), &args, &to_attribs(step, "dxfattribs")?)?;
            st.ids.insert(s(step, "as").to_string(), id);
        }
        "add_attrib" => {
            let insert = id_of(st, s(step, "insert"))?;
            let id = factories::add_attrib(&mut st.doc.tables.db, insert, &PyVal::Str(s(step, "tag").into()), &PyVal::Str(s(step, "text").into()), None, &to_attribs(step, "dxfattribs")?)?;
            st.ids.insert(s(step, "as").to_string(), id);
        }
        "header" => st.doc.header.set_item(s(step, "var"), &PyVal::from_json(&step["value"])?)?,
        "vp_add" => {
            let id = layer_ovr::add_viewport(&mut st.doc, s(step, "layout"), &floats(&step["center"]), [f(&step["size"][0]), f(&step["size"][1])], &floats(&step["view_center_point"]), f(&step["view_height"]), step["status"].as_i64().expect("status"))?;
            st.ids.insert(s(step, "as").to_string(), id);
        }
        "vp_frozen" => {
            let id = id_of(st, s(step, "vp"))?;
            st.doc.tables.db.alive_mut(id)?.extra.frozen = step["names"].as_array().expect("names").iter().map(|n| n.as_str().expect("name").to_string()).collect();
        }
        "ovr_commit" => {
            let layer = layer_of(st, s(step, "layer"))?;
            let vp = id_of(st, s(step, "vp"))?;
            let h = st.doc.tables.db.handle_of(vp)?.ok_or(PyErr::Unsupported)?;
            let mut o = LayerOverrides::load(&st.doc, layer)?;
            if let Some(v) = opt(step, "color") {
                o.set_color(&st.doc, &h, v.as_i64().expect("color"))?;
            }
            if let Some(v) = opt(step, "rgb") {
                o.set_rgb(&st.doc, &h, Some(v.as_array().expect("rgb").iter().map(|n| n.as_i64().expect("int")).collect()))?;
            }
            if let Some(v) = opt(step, "transparency") {
                o.set_transparency(&st.doc, &h, f(v))?;
            }
            if let Some(v) = opt(step, "linetype") {
                o.set_linetype(&st.doc, &h, v.as_str().expect("ltype"))?;
            }
            if let Some(v) = opt(step, "lineweight") {
                o.set_lineweight(&st.doc, &h, v.as_i64().expect("lw"))?;
            }
            o.commit(&mut st.doc)?;
        }
        "add_hatch" => {
            let layout = record_of(st, s(step, "layout"))?;
            let color = opt(step, "color").map_or(7, |v| v.as_i64().expect("color"));
            let id = hatch_doc::add_hatch(&mut st.doc, layout, color, to_attribs(step, "dxfattribs")?)?;
            st.ids.insert(s(step, "as").to_string(), id);
        }
        "set_pattern_fill" => {
            let id = id_of(st, s(step, "ref"))?;
            let int = |key: &str, default: i64| opt(step, key).map_or(default, |v| v.as_i64().expect("int"));
            let float = |key: &str, default: f64| opt(step, key).map_or(default, f);
            let fill = PatternFill {
                name: s(step, "name").to_string(),
                color: int("color", 7),
                angle: float("angle", 0.0),
                scale: float("scale", 1.0),
                double: int("double", 0),
                style: int("style", 1),
                pattern_type: int("pattern_type", 1),
                definition: opt(step, "definition").map(definition),
            };
            hatch_doc::set_pattern_fill(&mut st.doc, id, false, fill)?;
        }
        "set_gradient" => {
            let id = id_of(st, s(step, "ref"))?;
            let mut g = Gradient { color1: [0, 0, 0], color2: [255, 255, 255], ..Gradient::default() };
            if let Some(v) = opt(step, "color1") {
                g.color1 = rgb(v);
            }
            if let Some(v) = opt(step, "color2") {
                g.color2 = rgb(v);
            }
            g.rotation = opt(step, "rotation").map_or(0.0, f);
            g.centered = opt(step, "centered").map_or(0.0, f);
            g.tint = opt(step, "tint").map_or(0.0, f);
            g.one_color = opt(step, "one_color").map_or(0, |v| v.as_i64().expect("one_color"));
            if let Some(v) = opt(step, "name") {
                g.name = v.as_str().expect("name").to_string();
            }
            hatch_doc::set_gradient(&mut st.doc, id, false, g)?;
        }
        "set_solid_fill" => {
            let id = id_of(st, s(step, "ref"))?;
            let color = opt(step, "color").map_or(7, |v| v.as_i64().expect("color"));
            let style = opt(step, "style").map_or(1, |v| v.as_i64().expect("style"));
            hatch_doc::set_solid_fill(&mut st.doc, id, color, style, opt(step, "rgb").map(rgb))?;
        }
        _ => return run_ctx(st, step, op),
    }
    Ok(Value::Null)
}

fn run_case(case: &Value) -> Res<Value> {
    let mut doc = Drawing::new(s(case, "version"))?;
    for topic in case["setup"].as_array().cloned().unwrap_or_default() {
        match topic.as_str() {
            Some("linetypes") => standards::setup_linetypes(&mut doc)?,
            _ => return Err(PyErr::Unsupported),
        }
    }
    let mut st = State { doc, ids: HashMap::new(), ctbs: HashMap::new(), ctxs: HashMap::new() };
    let mut out = Vec::new();
    for step in case["steps"].as_array().expect("steps") {
        out.push(match run_step(&mut st, step) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: context_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let results: Vec<Value> = doc["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|c| {
            let value = match run_case(c) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.to_string()}),
            };
            json!({"id": c["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write output");
}

#[allow(dead_code)]
const _USED: (usize, usize) = (LTYPE, STYLE);
