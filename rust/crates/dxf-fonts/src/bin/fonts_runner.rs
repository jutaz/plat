//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use dxf_fonts::fonts as ft;
use dxf_fonts::lff;
use dxf_fonts::shapefile::{self as sh, GlyphCache, ShapeFile, E};
use dxf_shapes::npshapes::{Path2d, PathCmd, P2};
use serde_json::{json, Value};
use std::fs;

fn err(e: E) -> Value {
    json!({ "error": e })
}

fn unhex(v: &Value) -> Vec<u8> {
    let s = v.as_str().expect("hex");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn pt(p: P2) -> Value {
    json!([lff::fl(p.0), lff::fl(p.1)])
}

fn path_json(p: &Path2d) -> Value {
    let (start, end) = match (p.start(), p.end()) {
        (Ok(s), Ok(e)) => (pt(s), pt(e)),
        _ => (Value::Null, Value::Null),
    };
    let cmds: Vec<Value> = p
        .commands()
        .iter()
        .map(|c| match *c {
            PathCmd::Line(e) => json!([1, pt(e)]),
            PathCmd::Curve3 { end, ctrl } => json!([2, pt(end), pt(ctrl)]),
            PathCmd::Curve4 { end, ctrl1, ctrl2 } => json!([3, pt(end), pt(ctrl1), pt(ctrl2)]),
            PathCmd::Move(e) => json!([4, pt(e)]),
        })
        .collect();
    json!({"start": start, "end": end, "cmds": cmds})
}

fn symbol_json(s: &sh::Symbol) -> Value {
    json!([s.number, s.byte_count, hex(&s.name), s.data])
}

fn header(sf: &ShapeFile) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    m.insert("name".into(), json!(hex(&sf.name)));
    m.insert("above".into(), json!(sf.above));
    m.insert("below".into(), json!(sf.below));
    m.insert("mode".into(), json!(sf.mode));
    m.insert("encoding".into(), json!(sf.encoding));
    m.insert("embed".into(), json!(sf.embed));
    m.insert("len".into(), json!(sf.shapes.len()));
    m
}

fn summary(sf: &ShapeFile) -> Value {
    let mut m = header(sf);
    m.insert("is_font".into(), json!(sf.is_font()));
    m.insert("is_shape_file".into(), json!(!sf.is_font()));
    m.insert("cap_height".into(), json!(sf.above as f64));
    m.insert("descender".into(), json!(sf.below as f64));
    m.insert("shapes".into(), Value::Array(sf.shapes.values().map(symbol_json).collect()));
    Value::Object(m)
}

fn digest(sf: &ShapeFile) -> Value {
    const MOD: i128 = 1 << 61;
    let mut h: i128 = 0;
    for (k, s) in sf.shapes.iter() {
        let vals = [*k, s.number, s.byte_count].into_iter().chain(s.name.iter().map(|&b| b as i64)).chain(s.data.iter().copied());
        for v in vals {
            h = (h * 1000003 + v as i128).rem_euclid(MOD);
        }
    }
    let mut m = header(sf);
    m.insert("digest".into(), json!(h as i64));
    Value::Object(m)
}

fn load(kind: &str, data: &[u8]) -> Result<ShapeFile, E> {
    if kind == "shp" {
        sh::shp_load(data)
    } else {
        sh::shx_load(data)
    }
}

fn res(r: Result<Value, E>) -> Value {
    r.unwrap_or_else(err)
}

fn i64s(v: &Value) -> Vec<i64> {
    v.as_array().expect("array").iter().map(|x| x.as_i64().expect("int")).collect()
}

fn sf_op(sf: &ShapeFile, op: &[Value]) -> Result<Value, E> {
    let name = op[0].as_str().expect("op");
    let path = |r: Result<Path2d, E>| r.map(|p| path_json(&p));
    match name {
        "summary" => Ok(summary(sf)),
        "shape" => path(sf.render_shape(op[1].as_i64().unwrap(), op[2].as_bool().unwrap())),
        "shapes" => path(sf.render_shapes(&i64s(&op[1]), op[2].as_bool().unwrap())),
        "text" => path(sf.render_text_stacked(op[1].as_str().unwrap(), op[2].as_bool().unwrap())),
        "codes" => sf.get_codes(op[1].as_i64().unwrap()).map(|c| json!(c)),
        "find" => Ok(sf.find(&unhex(&op[1])).map_or(Value::Null, |s| json!(s.number))),
        "item" => sf.shapes.get(&op[1].as_i64().unwrap()).map(symbol_json).ok_or("KeyError"),
        "shape_string" => sf
            .shape_string(op[1].as_i64().unwrap(), op[2].as_i64().unwrap())
            .map(|v| Value::Array(v.iter().map(|b| json!(hex(b))).collect())),
        other => panic!("unknown shape_file op {other}"),
    }
}

fn cache_op(c: &mut GlyphCache, op: &[Value]) -> Result<Value, E> {
    let name = op[0].as_str().expect("op");
    let f = |i: usize| op[i].as_f64().unwrap();
    let n = |i: usize| op[i].as_i64().unwrap();
    match name {
        "shape" => c.get_shape(n(1)).map(|p| path_json(&p)),
        "advance" => c.get_advance_width(n(1)).map(|w| json!(w)),
        "measure" => {
            let m = c.font_measurements.unwrap();
            Ok(json!([m.baseline, m.cap_height, m.x_height, m.descender_height]))
        }
        "space_width" => Ok(json!(c.space_width)),
        "empty_box" => Ok(path_json(c.empty_box.as_ref().unwrap())),
        "scaling" => Ok(json!(c.get_scaling_factor(f(1)))),
        "length" => c.get_text_length(op[1].as_str().unwrap(), f(2), f(3)).map(|w| json!(w)),
        "glyph_paths" => c
            .get_text_glyph_paths(op[1].as_str().unwrap(), f(2), f(3))
            .map(|v| Value::Array(v.iter().map(path_json).collect())),
        "text_path" => c.get_text_path(op[1].as_str().unwrap(), f(2), f(3)).map(|p| path_json(&p)),
        "same_box" => {
            let b = c.get_shape(n(1))?;
            let same = b.c == c.empty_box.as_ref().unwrap().c;
            Ok(json!([false, same]))
        }
        other => panic!("unknown cache op {other}"),
    }
}

fn polylines_json(g: &lff::Glyph) -> Value {
    Value::Array(g.polylines.iter().map(|pl| Value::Array(pl.iter().map(|v| Value::Array(v.iter().map(|&x| lff::fl(x)).collect())).collect())).collect())
}

fn lff_summary(f: &lff::LcFont) -> Value {
    json!({
        "name": f.name,
        "letter_spacing": lff::fl(f.letter_spacing),
        "word_spacing": lff::fl(f.word_spacing),
        "len": f.glyphs.len(),
        "glyphs": f.glyphs.iter().map(|(k, g)| json!([k, g.code, polylines_json(g)])).collect::<Vec<_>>(),
    })
}

fn lff_font_op(f: &lff::LcFont, op: &[Value]) -> Result<Value, E> {
    match op[0].as_str().expect("op") {
        "summary" => Ok(lff_summary(f)),
        "get" => Ok(f.get(op[1].as_i64().unwrap()).map_or(Value::Null, |g| json!([g.code, polylines_json(g)]))),
        "item" => f.glyphs.get(&op[1].as_i64().unwrap()).map(|g| json!([g.code, polylines_json(g)])).ok_or("KeyError"),
        "path" => f.get(op[1].as_i64().unwrap()).ok_or("AttributeError")?.to_path().map(|p| path_json(&p)),
        other => panic!("unknown lff op {other}"),
    }
}

fn lff_cache_op(c: &mut lff::GlyphCache, op: &[Value]) -> Result<Value, E> {
    let name = op[0].as_str().expect("op");
    let f = |i: usize| op[i].as_f64().unwrap();
    let n = |i: usize| op[i].as_i64().unwrap();
    match name {
        "shape" => c.get_shape(n(1)).map(|p| path_json(&p)),
        "advance" => c.get_advance_width(n(1)).map(|w| json!(w)),
        "measure" => {
            let m = c.measurements();
            Ok(json!([m.baseline, m.cap_height, m.x_height, m.descender_height]))
        }
        "space_width" => Ok(json!(c.space_width)),
        "empty_box" => Ok(path_json(c.empty_box.as_ref().unwrap())),
        "scaling" => Ok(json!(c.get_scaling_factor(f(1)))),
        "length" => c.get_text_length(op[1].as_str().unwrap(), f(2), f(3)).map(|w| json!(w)),
        "glyph_paths" => c
            .get_text_glyph_paths(op[1].as_str().unwrap(), f(2), f(3))
            .map(|v| Value::Array(v.iter().map(path_json).collect())),
        "text_path" => c.get_text_path(op[1].as_str().unwrap(), f(2), f(3)).map(|p| path_json(&p)),
        other => panic!("unknown lff cache op {other}"),
    }
}

fn render_codes(a: &[Value]) -> Result<Value, E> {
    let tbl: std::collections::HashMap<i64, Vec<i64>> = a[0]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.parse().unwrap(), i64s(v)))
        .collect();
    let get = |n: i64| tbl.get(&n).map(|v| v.as_slice()).ok_or(sh::UNSUPPORTED_SHAPE_NUMBER);
    let start = a[3].as_array().unwrap();
    let start = (start[0].as_f64().unwrap(), start[1].as_f64().unwrap());
    sh::render_shapes(&i64s(&a[1]), &get, a[2].as_bool().unwrap(), start, a[4].as_bool().unwrap())
        .map(|p| path_json(&p))
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().expect("array").iter().map(|x| x.as_str().expect("str").to_string()).collect()
}

fn f64s(v: &Value) -> Vec<f64> {
    v.as_array().expect("array").iter().map(|x| x.as_f64().expect("num")).collect()
}

fn meas_json(m: &ft::Measurements) -> Value {
    json!([lff::fl(m.baseline), lff::fl(m.cap_height), lff::fl(m.x_height), lff::fl(m.descender_height)])
}

fn face_of(v: &Value) -> ft::FontFace {
    let a = v.as_array().expect("face");
    ft::FontFace {
        filename: a[0].as_str().unwrap().into(),
        family: a[1].as_str().unwrap().into(),
        style: a[2].as_str().unwrap().into(),
        weight: a[3].as_i64().unwrap(),
        width: a[4].as_i64().unwrap(),
    }
}

fn pairs(t: Vec<(&str, &str)>) -> Value {
    let mut t = t;
    t.sort();
    Value::Array(t.into_iter().map(|(k, v)| json!([k, v])).collect())
}

fn mono_op(f: &ft::MonospaceFont, op: &[Value]) -> Result<Value, E> {
    let s = |i: usize| op[i].as_str().unwrap();
    let n = |i: usize| op[i].as_f64().unwrap();
    match op[0].as_str().expect("op") {
        "space" => Ok(lff::fl(f.space_width())),
        "measure" => Ok(meas_json(&f.measurements)),
        "width" => Ok(lff::fl(f.text_width(s(1)))),
        "width_ex" => Ok(lff::fl(f.text_width_ex(s(1), n(2), n(3)))),
        "path" => f.text_path(s(1)).map(|p| path_json(&p)),
        "path_ex" => f.text_path_ex(s(1), n(2), n(3)).map(|p| path_json(&p)),
        "glyph_paths" => f
            .text_glyph_paths(s(1), n(2), n(3))
            .map(|v| Value::Array(v.iter().map(path_json).collect())),
        other => panic!("unknown mono op {other}"),
    }
}

fn face_json(f: &ft::FontFace) -> Value {
    json!([f.filename, f.family, f.style, f.weight, f.width])
}

fn opt_face(f: Option<ft::FontFace>) -> Value {
    f.map_or(Value::Null, |f| face_json(&f))
}

fn cached_op(f: &ft::CachedFont, op: &[Value]) -> Result<Value, E> {
    let s = |i: usize| op[i].as_str().unwrap();
    let n = |i: usize| op[i].as_f64().unwrap();
    match op[0].as_str().expect("op") {
        "space" => Ok(lff::fl(f.space_width())),
        "measure" => Ok(meas_json(&f.measurements)),
        "width" => f.text_width(s(1)).map(lff::fl),
        "width_ex" => f.text_width_ex(s(1), n(2), n(3)).map(lff::fl),
        "path" => f.text_path(s(1)).map(|p| path_json(&p)),
        "path_ex" => f.text_path_ex(s(1), n(2), n(3)).map(|p| path_json(&p)),
        "glyph_paths" => f.text_glyph_paths(s(1), n(2), n(3)).map(|v| Value::Array(v.iter().map(path_json).collect())),
        other => panic!("unknown font op {other}"),
    }
}

fn font_case(fm: &mut ft::FontManager, op: &[Value]) -> Result<Value, E> {
    let font = fm.make_font(op[1].as_str().unwrap(), op[2].as_f64().unwrap(), op[3].as_f64().unwrap())?;
    let subs = op[4].as_array().unwrap();
    match &font {
        ft::Font::TrueType(_) => Ok(json!([font.class_name(), font.name()])),
        ft::Font::Mono(m) => Ok(json!([
            font.class_name(),
            font.name(),
            lff::fl(m.space_width()),
            meas_json(&m.measurements),
            subs.iter().map(|o| res(mono_op(m, o.as_array().unwrap()))).collect::<Vec<_>>()
        ])),
        ft::Font::Cached(c) => Ok(json!([
            font.class_name(),
            font.name(),
            lff::fl(c.space_width()),
            meas_json(&c.measurements),
            subs.iter().map(|o| res(cached_op(c, o.as_array().unwrap()))).collect::<Vec<_>>()
        ])),
    }
}

fn ttf_op(f: &mut dxf_fonts::ttf::TtfFont, op: &[Value]) -> Result<Value, E> {
    let s = |i: usize| op[i].as_str().unwrap();
    let n = |i: usize| op[i].as_f64().unwrap();
    let ch = |i: usize| s(i).chars().next().unwrap();
    match op[0].as_str().expect("op") {
        "width" => Ok(lff::fl(f.glyph_width(ch(1)))),
        "gid" => Ok(json!(f.glyph_id(ch(1)))),
        "kern" => Ok(lff::fl(f.kerning(op[1].as_str().unwrap().chars().next(), ch(2)))),
        "name" => Ok(json!(f.font_name())),
        "space" => Ok(lff::fl(f.space_width())),
        "measure" => Ok(meas_json(&f.measurements())),
        "scale" => f.scaling_factor(n(1)).map(lff::fl),
        "has_kern" => Ok(json!(f.has_kerning_table())),
        "glyph" => f.glyph_path(ch(1)).map(|p| path_json(&p)),
        "length" => f.text_length(s(1), n(2), n(3)).map(lff::fl),
        "glyph_paths" => f.text_glyph_paths(s(1), n(2), n(3)).map(|v| Value::Array(v.iter().map(path_json).collect())),
        "path" => f.text_path(s(1), n(2), n(3)).map(|p| path_json(&p)),
        other => panic!("unknown ttf op {other}"),
    }
}

/// `["ttf", font_path, kerning, ops]`; `sideload` ops: `["font", cap, wf, subops]` use `cached_op`.
fn ttf_case(a: &[Value]) -> Value {
    let data = match fs::read(a[0].as_str().unwrap()) {
        Ok(d) => d,
        Err(_) => return err("FileNotFoundError"),
    };
    let ops = a[2].as_array().unwrap();
    let kerning = a[1].as_bool().unwrap();
    match dxf_fonts::ttf::TtfFont::from_bytes(data.clone(), kerning) {
        Ok(mut f) => Value::Array(
            ops.iter()
                .map(|op| {
                    let op = op.as_array().unwrap();
                    if op[0] == "font" {
                        let r = ft::sideload_ttf(data.clone(), op[1].as_f64().unwrap(), op[2].as_f64().unwrap());
                        return res(r.and_then(|c| {
                            Ok(json!([
                                lff::fl(c.space_width()),
                                meas_json(&c.measurements),
                                op[3].as_array().unwrap().iter().map(|o| res(cached_op(&c, o.as_array().unwrap()))).collect::<Vec<_>>()
                            ]))
                        }));
                    }
                    res(ttf_op(&mut f, op))
                })
                .collect(),
        ),
        Err(e) => err(e),
    }
}

fn manager_op(fm: &mut ft::FontManager, op: &[Value]) -> Result<Value, E> {
    let s = |i: usize| op[i].as_str().unwrap();
    let opt_bool = |v: &Value| v.as_bool();
    match op[0].as_str().expect("op") {
        "loads" => fm.loads(s(1)).map(|_| Value::Null),
        "clear" => {
            fm.clear();
            Ok(Value::Null)
        }
        "scan" => fm.scan_all(&strs(&op[1]).iter().map(String::as_str).collect::<Vec<_>>()).map(|_| Value::Null),
        "syn" => {
            fm.add_synonyms(&ft::FONT_SYNONYMS, op[1].as_bool().unwrap());
            Ok(Value::Null)
        }
        "has" => Ok(json!(fm.has_font(s(1)))),
        "len" => Ok(json!(fm.len())),
        "face" => fm.get_font_face(s(1)).map(|f| face_json(&f)),
        "fonts_face" => fm.fonts_get_font_face(s(1), op[2].as_bool().unwrap()).map(|f| face_json(&f)),
        "resolve_face" => fm.resolve_font_face(s(1), s(2)).map(|f| face_json(&f)),
        "best" => Ok(opt_face(fm.find_best_match(
            s(1),
            s(2),
            op[3].as_i64().unwrap(),
            op[4].as_i64().unwrap(),
            opt_bool(&op[5]),
        ))),
        "find_name" => fm.find_font_name(&face_of(&op[1])).map(|n| json!(n)),
        "fallbacks" => Ok(json!([fm.fallback_font_name(), fm.fallback_shapefile(), fm.fallback_lff()])),
        "map_lff" => Ok(json!(fm.map_shx_to_lff(s(1)))),
        "resolve" => Ok(json!(fm.resolve_shx_font_name(s(1), s(2)))),
        "font" => font_case(fm, op),
        "shape_cache" => {
            let c = fm.get_shapefile_glyph_cache(s(1))?;
            let mut c = c.borrow_mut();
            Ok(Value::Array(op[2].as_array().unwrap().iter().map(|o| res(cache_op(&mut c, o.as_array().unwrap()))).collect()))
        }
        "lff_cache" => {
            let c = fm.get_lff_glyph_cache(s(1))?;
            let mut c = c.borrow_mut();
            Ok(Value::Array(op[2].as_array().unwrap().iter().map(|o| res(lff_cache_op(&mut c, o.as_array().unwrap()))).collect()))
        }
        other => panic!("unknown manager op {other}"),
    }
}

fn manager_case(a: &[Value]) -> Value {
    let mut fm = ft::FontManager::new();
    Value::Array(a[0].as_array().unwrap().iter().map(|op| res(manager_op(&mut fm, op.as_array().unwrap()))).collect())
}

fn entity_face_case(a: &[Value]) -> Value {
    let styles: Vec<ft::StyleData> = a[0]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            let v = v.as_array().unwrap();
            ft::StyleData {
                name: v[0].as_str().unwrap().into(),
                font: v[1].as_str().unwrap().into(),
                family: v[2].as_str().unwrap().into(),
                italic: v[3].as_bool().unwrap(),
                bold: v[4].as_bool().unwrap(),
            }
        })
        .collect();
    let mut fm = ft::FontManager::new();
    let setup = a[4].as_array().unwrap();
    for op in setup {
        let _ = manager_op(&mut fm, op.as_array().unwrap());
    }
    let with_doc = a[1].as_bool().unwrap();
    res(ft::get_entity_font_face(&mut fm, if with_doc { Some(&styles) } else { None }, if a[2] == "line" { "" } else { a[3].as_str().unwrap() })
        .map(|f| face_json(&f)))
}

fn run(c: &Value) -> Value {
    let fn_ = c["fn"].as_str().expect("fn");
    let a = c["args"].as_array().expect("args");
    match fn_ {
        "filter_noise" => json!(sh::filter_noise(&unhex(&a[0])).iter().map(|b| hex(b)).collect::<Vec<_>>()),
        "merge_lines" => {
            json!(sh::merge_lines(&sh::filter_noise(&unhex(&a[0]))).iter().map(|b| hex(b)).collect::<Vec<_>>())
        }
        "string_records" => res(sh::parse_string_records(&sh::merge_lines(&sh::filter_noise(&unhex(&a[0])))).map(|r| {
            Value::Array(r.iter().map(|(k, v)| json!([hex(k), v.iter().map(|x| hex(x)).collect::<Vec<_>>()])).collect())
        })),
        "parse_codes" => {
            let items: Vec<Vec<u8>> = a[0].as_array().unwrap().iter().map(unhex).collect();
            let refs: Vec<&[u8]> = items.iter().map(|v| v.as_slice()).collect();
            res(sh::parse_codes(&refs).map(|v| json!(v)))
        }
        "parse_shape_codes" => {
            let data = unhex(&a[0]);
            res(sh::parse_shape_codes(&mut sh::DataReader::new(&data, 0), a[1].as_bool().unwrap()).map(|v| json!(v)))
        }
        "load" => res(load(a[0].as_str().unwrap(), &unhex(&a[1])).map(|sf| if a[2] == "full" { summary(&sf) } else { digest(&sf) })),
        "readfile" => res(sh::readfile(a[0].as_str().unwrap()).map(|sf| digest(&sf))),
        "shape_file" => match load(a[0].as_str().unwrap(), &unhex(&a[1])) {
            Ok(sf) => Value::Array(a[2].as_array().unwrap().iter().map(|op| res(sf_op(&sf, op.as_array().unwrap()))).collect()),
            Err(e) => err(e),
        },
        "cache" => match load(a[0].as_str().unwrap(), &unhex(&a[1])).and_then(GlyphCache::new) {
            Ok(mut gc) => {
                Value::Array(a[2].as_array().unwrap().iter().map(|op| res(cache_op(&mut gc, op.as_array().unwrap()))).collect())
            }
            Err(e) => err(e),
        },
        "lff_props" => {
            let text = a[0].as_str().unwrap();
            let lines: Vec<&str> = text.split('\n').collect();
            let (n, l, w) = lff::parse_properties(&lines);
            json!([n, lff::fl(l), lff::fl(w)])
        }
        "lff_scan_int" => json!(lff::scan_int_ex(a[0].as_str().unwrap())),
        "lff_loads" => res(lff::loads(a[0].as_str().unwrap()).map(|f| lff_summary(&f))),
        "lff_font" => match lff::loads(a[0].as_str().unwrap()) {
            Ok(f) => Value::Array(a[1].as_array().unwrap().iter().map(|op| res(lff_font_op(&f, op.as_array().unwrap()))).collect()),
            Err(e) => err(e),
        },
        "lff_cache" => match lff::loads(a[0].as_str().unwrap()).and_then(lff::GlyphCache::new) {
            Ok(mut gc) => Value::Array(
                a[1].as_array().unwrap().iter().map(|op| res(lff_cache_op(&mut gc, op.as_array().unwrap()))).collect(),
            ),
            Err(e) => err(e),
        },
        "ttf" => ttf_case(a),
        "manager" => manager_case(a),
        "entity_face" => entity_face_case(a),
        "tables" => json!([
            pairs(ft::shx_fonts()),
            pairs(ft::LFF_FONTS.to_vec()),
            pairs(ft::ttf_to_shx_table()),
            pairs(ft::FONT_SYNONYMS.to_vec()),
            [ft::DESCENDER_FACTOR, ft::X_HEIGHT_FACTOR]
        ]),
        "map_ttf" => json!(ft::map_shx_to_ttf(a[0].as_str().unwrap())),
        "map_shx" => json!(ft::map_ttf_to_shx(a[0].as_str().unwrap())),
        "is_shx" => json!(ft::is_shx_font_name(a[0].as_str().unwrap())),
        "map_lff" => {
            let h = strs(&a[1]);
            json!(ft::map_shx_to_lff(a[0].as_str().unwrap(), &|n| h.iter().any(|x| x == n)))
        }
        "resolve" => {
            let h = strs(&a[2]);
            json!(ft::resolve_shx_font_name(a[0].as_str().unwrap(), a[1].as_str().unwrap(), &|n| h.iter().any(|x| x == n)))
        }
        "weight_str" => json!(ft::get_weight_str(a[0].as_i64().unwrap())),
        "width_str" => json!(ft::get_width_str(a[0].as_i64().unwrap())),
        "face" => {
            let f = face_of(&a[0]);
            Value::Array(
                a[1].as_array()
                    .unwrap()
                    .iter()
                    .map(|op| match op[0].as_str().unwrap() {
                        "props" => json!([f.is_italic(), f.is_oblique(), f.is_bold(), f.weight_str(), f.width_str()]),
                        "distance" => {
                            let d = f.distance(&face_of(&op[1]));
                            json!([d.0, d.1])
                        }
                        other => panic!("unknown face op {other}"),
                    })
                    .collect(),
            )
        }
        "measurements" => {
            let v = f64s(&a[0]);
            let m = ft::Measurements { baseline: v[0], cap_height: v[1], x_height: v[2], descender_height: v[3] };
            Value::Array(
                a[1].as_array()
                    .unwrap()
                    .iter()
                    .map(|op| {
                        let n = || op[1].as_f64().unwrap();
                        match op[0].as_str().unwrap() {
                            "props" => json!([lff::fl(m.cap_top()), lff::fl(m.x_top()), lff::fl(m.bottom()), lff::fl(m.total_height())]),
                            "scale" => meas_json(&m.scale(n())),
                            "shift" => meas_json(&m.shift(n())),
                            "sfb" => res(m.scale_from_baseline(n()).map(|x| meas_json(&x))),
                            other => panic!("unknown measurements op {other}"),
                        }
                    })
                    .collect(),
            )
        }
        "shx_measurements" => {
            let n = a[0].as_str().unwrap();
            if ft::is_shx_font_name(n) {
                meas_json(&ft::shx_default_measurements())
            } else {
                json!({"error": "NONPORTABLE"})
            }
        }
        "mono" => {
            let v = f64s(&a[0]);
            let f = ft::MonospaceFont::new(
                v[0],
                v.get(1).copied().unwrap_or(1.0),
                v.get(2).copied().unwrap_or(0.0),
                v.get(3).copied().unwrap_or(ft::DESCENDER_FACTOR),
                v.get(4).copied().unwrap_or(ft::X_HEIGHT_FACTOR),
            );
            Value::Array(a[1].as_array().unwrap().iter().map(|op| res(mono_op(&f, op.as_array().unwrap()))).collect())
        }
        "text_size" => {
            let (w, c, t) = ft::text_size(a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_str().unwrap());
            json!([lff::fl(w), lff::fl(c), lff::fl(t)])
        }
        "render_codes" => res(render_codes(a)),
        "export_str" => {
            let sym = sh::Symbol {
                number: a[0].as_i64().unwrap(),
                byte_count: a[1].as_i64().unwrap(),
                name: unhex(&a[2]),
                data: i64s(&a[3]),
            };
            json!(sym.export_str(a[4].as_i64().unwrap()).iter().map(|b| hex(b)).collect::<Vec<_>>())
        }
        "format_data" => json!(sh::format_shape_data_string(&i64s(&a[0])).iter().map(|b| hex(b)).collect::<Vec<_>>()),
        "octant" => {
            let (s, sp, ccw) = sh::decode_octant_specs(a[0].as_i64().unwrap());
            json!([s, sp, ccw])
        }
        other => panic!("unknown fn {other}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(|c| json!({"id": c["id"], "value": run(c)})).collect();
    fs::write(&args[2], serde_json::to_string_pretty(&json!({"results": results})).expect("serialize")).expect("write output");
}
