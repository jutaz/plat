//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use dxf_acis::entities::{self, Kind, Model, Val};
use dxf_acis::pyfmt;
use dxf_acis::sab::{self, Decoder, SEnt, SabBuilder, Token, V};
use dxf_acis::sat::{self, Builder, Ent, Header, Ref, Tok};
use serde_json::{json, Value};
use std::fs;

fn err(e: &str) -> Value {
    json!({ "error": e })
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().expect("array").iter().map(|x| x.as_str().expect("str").to_string()).collect()
}

fn fnum(v: f64) -> Value {
    if v.is_finite() {
        json!(v)
    } else {
        json!(pyfmt::float_repr(v))
    }
}

fn date_json(d: &Option<[i64; 6]>) -> Value {
    match d {
        None => json!("now"),
        Some(d) => json!(d),
    }
}

fn norm_header(h: &Header) -> Value {
    json!({
        "version": h.version, "n_records": h.n_records, "n_entities": h.n_entities,
        "flags": h.flags, "product_id": h.product_id, "acis_version": h.acis_version,
        "creation_date": date_json(&h.creation_date), "units_in_mm": fnum(h.units_in_mm),
        "asm_version": h.asm_version,
    })
}

fn ref_json(r: Ref) -> Value {
    match r {
        Ref::Null => json!({"ptr": null}),
        Ref::Id(i) => json!({"ptr": i}),
    }
}

fn norm_builder(b: &Builder) -> Value {
    let ents: Vec<Value> = b
        .entities
        .iter()
        .map(|&i| {
            let e = &b.arena[i];
            let data: Vec<Value> = e
                .data
                .iter()
                .map(|t| match t {
                    Tok::S(s) => json!(s),
                    Tok::P(r) => ref_json(*r),
                })
                .collect();
            json!({"name": e.name, "id": e.id, "attr": ref_json(e.attributes),
                   "attr_ptr": e.attr_ptr, "data": data})
        })
        .collect();
    json!({"header": norm_header(&b.header), "bodies": b.bodies, "entities": ents})
}

fn make_header(spec: &Value, builder_id: &str) -> Result<Header, &'static str> {
    let mut h = Header::new(builder_id);
    h.set_version(spec["version"].as_i64().unwrap())?;
    let d: Vec<i64> = spec["date"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
    h.creation_date = Some([d[0], d[1], d[2], d[3], d[4], d[5]]);
    h.units_in_mm = spec.get("units").and_then(Value::as_f64).unwrap_or(1.0);
    if let Some(p) = spec.get("product_id").and_then(Value::as_str) {
        h.product_id = p.to_string();
    }
    h.flags = spec.get("flags").and_then(Value::as_i64).unwrap_or(0);
    h.asm_end_marker = spec.get("asm_end_marker").and_then(Value::as_bool).unwrap_or(false);
    Ok(h)
}

fn py_str(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else {
                pyfmt::float_repr(n.as_f64().unwrap())
            }
        }
        _ => panic!("bad token"),
    }
}

/// Builds arena entities from specs; returns (arena, listed indices).
fn make_entities(specs: &Value) -> (Vec<Ent>, Vec<usize>) {
    let specs = specs.as_array().unwrap();
    let n = specs.len();
    let mut arena: Vec<Ent> =
        specs.iter().map(|s| Ent::new(s["name"].as_str().unwrap(), s.get("id").and_then(Value::as_i64).unwrap_or(-1), vec![])).collect();
    let mut ext: Vec<(String, usize)> = vec![];
    let mut ext_ref = |name: &str, arena: &mut Vec<Ent>| -> usize {
        if let Some((_, i)) = ext.iter().find(|(n, _)| n == name) {
            return *i;
        }
        arena.push(Ent::new(name, -1, vec![]));
        ext.push((name.to_string(), arena.len() - 1));
        arena.len() - 1
    };
    for (i, s) in specs.iter().enumerate() {
        if let Some(a) = s.get("attr").filter(|a| a.is_number()) {
            arena[i].attributes = Ref::Id(a.as_u64().unwrap() as usize);
        }
        let mut data = vec![];
        for t in s.get("data").and_then(Value::as_array).cloned().unwrap_or_default() {
            if t.is_object() {
                if let Some(name) = t.get("ext").and_then(Value::as_str) {
                    data.push(Tok::P(Ref::Id(ext_ref(name, &mut arena))));
                } else if t["ptr"].is_null() {
                    data.push(Tok::P(Ref::Null));
                } else {
                    data.push(Tok::P(Ref::Id(t["ptr"].as_u64().unwrap() as usize)));
                }
            } else {
                data.push(Tok::S(py_str(&t)));
            }
        }
        arena[i].data = data;
    }
    for (i, s) in specs.iter().enumerate() {
        if let Some(name) = s.get("attr").and_then(|a| a.get("ext")).and_then(Value::as_str) {
            arena[i].attributes = Ref::Id(ext_ref(name, &mut arena));
        }
    }
    (arena, (0..n).collect())
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn f3(v: [f64; 3]) -> Value {
    json!([fnum(v[0]), fnum(v[1]), fnum(v[2])])
}

fn v_json(v: &V, idx_of: &dyn Fn(Ref) -> Value) -> Value {
    match v {
        V::None => Value::Null,
        V::Bool(b) => json!(b),
        V::Int(i) => json!(i),
        V::Float(f) => fnum(*f),
        V::Str(s) => json!(s),
        V::Vec3(a) | V::Tuple(a) => f3(*a),
        V::List(l) => json!(l.iter().map(|x| fnum(*x)).collect::<Vec<_>>()),
        V::Ptr(r) => idx_of(*r),
    }
}

fn rec_json(r: &sab::Record) -> Value {
    json!(r.iter().map(|t| json!([t.tag, v_json(&t.value, &|r| ref_json(r))])).collect::<Vec<_>>())
}

fn sab_header_json(h: &Header) -> Value {
    let mut v = norm_header(h);
    v.as_object_mut().unwrap().remove("asm_version");
    v
}

fn sab_builder_json(b: &SabBuilder) -> Value {
    let ents: Vec<Value> = b
        .entities
        .iter()
        .map(|&i| {
            let e = &b.arena[i];
            json!({"name": e.name, "id": e.id, "attr": ref_json(e.attributes.unwrap()),
                   "attr_ptr": e.attr_ptr, "data": rec_json(&e.data)})
        })
        .collect();
    json!({"header": sab_header_json(&b.header), "bodies": b.bodies, "entities": ents})
}

fn json_to_v(v: &Value) -> V {
    match v {
        Value::Null => V::None,
        Value::Bool(b) => V::Bool(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => V::Int(i),
            None => match n.as_u64() {
                Some(u) => V::Int(u as i64),
                None => V::Float(n.as_f64().unwrap()),
            },
        },
        Value::String(s) => V::Str(s.clone()),
        Value::Array(a) => {
            V::List(a.iter().map(|x| x.as_f64().unwrap()).collect())
        }
        Value::Object(o) => {
            let a: Vec<f64> = o.values().next().unwrap().as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            let a = [a[0], a[1], a[2]];
            if o.contains_key("vec") {
                V::Vec3(a)
            } else {
                V::Tuple(a)
            }
        }
    }
}

// JSON ints beyond i64 (2**31 range is fine) never occur in the SAB cases.
fn json_tokens(v: &Value) -> Vec<Token> {
    v.as_array().unwrap().iter().map(|t| Token { tag: t[0].as_i64().unwrap(), value: json_to_v(&t[1]) }).collect()
}

fn sab_header_from(a: &[Value]) -> Result<Header, &'static str> {
    let mut h = Header::new("");
    h.version = a[0].as_i64().ok_or("error")?;
    h.n_records = a[1].as_i64().ok_or("error")?;
    h.n_entities = a[2].as_i64().ok_or("error")?;
    h.flags = a[3].as_i64().ok_or("error")?;
    h.product_id = a[4].as_str().unwrap().into();
    h.acis_version = a[5].as_str().unwrap().into();
    let d: Vec<i64> = a[6].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
    h.creation_date = Some([d[0], d[1], d[2], d[3], d[4], d[5]]);
    h.units_in_mm = a[7].as_f64().unwrap();
    Ok(h)
}

fn sab_ops(data: &[u8], ops: &Value) -> Value {
    let mut d = Decoder::new(data);
    let mut out = vec![];
    for op in ops.as_array().unwrap() {
        let name = op[0].as_str().unwrap();
        let r: Result<Value, &'static str> = (|| {
            Ok(match name {
                "header" => sab_header_json(&d.read_header("")?),
                "record" => rec_json(&d.read_record()?),
                "records" => json!(d.read_records()?.iter().map(rec_json).collect::<Vec<_>>()),
                "index" => json!(d.index),
                "has_data" => json!(d.has_data()),
                "read_byte" => json!(d.read_byte()?),
                "read_bytes" => json!(hex(&d.read_bytes(op[1].as_i64().unwrap()))),
                "read_int" => json!(d.read_int()?),
                "read_float" => fnum(d.read_float()?),
                "read_floats" => json!(d.read_floats(op[1].as_i64().unwrap())?.into_iter().map(fnum).collect::<Vec<_>>()),
                "read_str" => json!(d.read_str(op[1].as_i64().unwrap())?),
                "read_str_tag" => json!(d.read_str_tag()?),
                "read_double_tag" => fnum(d.read_double_tag()?),
                other => panic!("unknown op {other}"),
            })
        })();
        match r {
            Ok(v) => out.push(v),
            Err(e) => return err(e),
        }
    }
    json!(out)
}

fn sab_dump(a: &[Value]) -> Result<Vec<u8>, &'static str> {
    let mut h = make_header(&a[0], "")?;
    h.product_id = a[0]["product_id"].as_str().unwrap().into();
    let specs = a[1].as_array().unwrap();
    let mut arena: Vec<SEnt> = vec![];
    for s in specs {
        arena.push(SEnt::new(s["name"].as_str().unwrap(), -1, s.get("id").and_then(Value::as_i64).unwrap_or(-1), vec![]));
    }
    let mut ext: Vec<(String, usize)> = vec![];
    let mut resolve = |r: &Value, arena: &mut Vec<SEnt>| -> Ref {
        if r.is_null() {
            return Ref::Null;
        }
        if let Some(name) = r.get("ext").and_then(Value::as_str) {
            if let Some((_, i)) = ext.iter().find(|(n, _)| n == name) {
                return Ref::Id(*i);
            }
            let mut e = SEnt::new(name, -1, -1, vec![]);
            e.attributes = Some(Ref::Null);
            arena.push(e);
            ext.push((name.to_string(), arena.len() - 1));
            return Ref::Id(arena.len() - 1);
        }
        Ref::Id(r.as_u64().unwrap() as usize)
    };
    for (i, s) in specs.iter().enumerate() {
        let attr = resolve(s.get("attr").unwrap_or(&Value::Null), &mut arena);
        arena[i].attributes = Some(attr);
        let mut data = vec![];
        for t in s.get("data").and_then(Value::as_array).cloned().unwrap_or_default() {
            let tag = t[0].as_i64().unwrap();
            let value = if tag == sab::T_POINTER { V::Ptr(resolve(if t[1].get("ext").is_some() { &t[1] } else { &t[1]["ptr"] }, &mut arena)) } else { json_to_v(&t[1]) };
            data.push(Token { tag, value });
        }
        arena[i].data = data;
    }
    let mut b = SabBuilder { header: h, arena, bodies: vec![], entities: vec![] };
    b.set_entities((0..specs.len()).collect());
    b.dump_sab()
}

fn lines_or_err(r: Result<Vec<String>, &'static str>) -> Value {
    match r {
        Ok(v) => json!(v),
        Err(e) => err(e),
    }
}

fn input_lines(v: &Value) -> Vec<String> {
    match v.as_str() {
        Some(s) => pyfmt::splitlines(s),
        None => strs(v),
    }
}

fn run(c: &Value) -> Value {
    let fn_ = c["fn"].as_str().expect("fn");
    let a = c["args"].as_array().expect("args");
    if let Some(v) = dxf_acis::mesh_bridge::run(fn_, a) {
        return v;
    }
    if let Some(v) = dxf_acis::mesh_more::run(fn_, a) {
        return v;
    }
    match fn_ {
        "default_header" => {
            let h = Header::new("");
            json!({"version": h.version, "n_entities": h.n_entities, "n_records": h.n_records, "has_date": true})
        }
        "header_dumps" => {
            let mut h = Header::new(a[4].as_str().unwrap());
            if let Err(e) = h.set_version(a[0].as_i64().unwrap()) {
                return err(e);
            }
            let d: Vec<i64> = a[1].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
            h.creation_date = Some([d[0], d[1], d[2], d[3], d[4], d[5]]);
            h.n_entities = a[2].as_i64().unwrap();
            h.units_in_mm = a[3].as_f64().unwrap();
            h.flags = a[5].as_i64().unwrap();
            json!(h.dumps())
        }
        "parse_header_str" => json!(sat::parse_header_str(a[0].as_str().unwrap())),
        "parse_header" => match sat::parse_header(&strs(&a[0]), a[1].as_str().unwrap()) {
            Ok((h, rest)) => {
                let mut v = norm_header(&h);
                v["rest"] = json!(rest);
                v
            }
            Err(e) => err(e),
        },
        "merge_record_strings" => json!(sat::merge_record_strings(&strs(&a[0]))),
        "parse_records" => match sat::parse_records(&strs(&a[0])) {
            Ok(r) => json!(r),
            Err(e) => err(e),
        },
        "build_entities" => {
            let recs: Vec<Vec<String>> = a[0].as_array().unwrap().iter().map(strs).collect();
            match sat::build_entities(&recs, a[1].as_i64().unwrap()) {
                Ok(es) => json!(es
                    .iter()
                    .map(|e| json!({"name": e.name, "attr_ptr": e.attr_ptr, "id": e.id,
                        "data": e.data.iter().map(|t| match t { Tok::S(s) => s.clone(), _ => unreachable!() }).collect::<Vec<_>>()}))
                    .collect::<Vec<_>>()),
                Err(e) => err(e),
            }
        }
        "parse_sat" => match sat::parse_sat(&input_lines(&a[0]), a[1].as_str().unwrap()) {
            Ok(b) => norm_builder(&b),
            Err(e) => err(e),
        },
        "sat_roundtrip" => match sat::parse_sat(&input_lines(&a[0]), a[1].as_str().unwrap()) {
            Ok(mut b) => lines_or_err(b.dump_sat()),
            Err(e) => err(e),
        },
        "dump_sat" => {
            let h = match make_header(&a[0], "unused") {
                Ok(h) => h,
                Err(e) => return err(e),
            };
            let (arena, listed) = make_entities(&a[1]);
            let mut b = Builder::new(h);
            b.arena = arena;
            b.set_entities(listed);
            lines_or_err(b.dump_sat())
        }
        "sab_decoder" => sab_ops(&unhex(a[0].as_str().unwrap()), &a[1]),
        "parse_sab" => {
            let data = match a[0].as_object() {
                Some(o) => o["str"].as_str().unwrap().as_bytes().to_vec(),
                None => unhex(a[0].as_str().unwrap()),
            };
            if a[0].is_object() {
                return err("TypeError");
            }
            match sab::parse_sab(&data, "") {
                Ok(b) => sab_builder_json(&b),
                Err(e) => err(e),
            }
        }
        "header_roundtrip" => {
            let data = unhex(a[0].as_str().unwrap());
            let r = Decoder::new(&data).read_header("").and_then(|h| sab::dumpb(&h));
            match r {
                Ok(out) => json!([data.starts_with(&out), hex(&out)]),
                Err(e) => err(e),
            }
        }
        "sab_roundtrip" => {
            let data = unhex(a[0].as_str().unwrap());
            match sab::parse_sab(&data, "") {
                Ok(mut b) => match b.dump_sab() {
                    Ok(o) => json!(hex(&o)),
                    Err(e) => err(e),
                },
                Err(e) => err(e),
            }
        }
        "sab_build_entities" => {
            let recs: Vec<sab::Record> = a[0].as_array().unwrap().iter().map(json_tokens).collect();
            match sab::build_entities(&recs, a[1].as_i64().unwrap()) {
                Ok(es) => json!(es
                    .iter()
                    .map(|e| json!({"name": e.name, "attr_ptr": e.attr_ptr, "id": e.id, "data": rec_json(&e.data)}))
                    .collect::<Vec<_>>()),
                Err(e) => err(e),
            }
        }
        "header_dumpb" => match sab_header_from(a).and_then(|h| sab::dumpb(&h)) {
            Ok(b) => json!(hex(&b)),
            Err(e) => err(e),
        },
        "encode_tokens" => {
            let mut enc = sab::Encoder::default();
            for t in json_tokens(&a[0]) {
                if let Err(e) = enc.write_token(&t) {
                    return err(e);
                }
            }
            json!(hex(&enc.buffer))
        }
        "encode_entity_type" => match sab::encode_entity_type(a[0].as_str().unwrap()) {
            Ok(ts) => json!(ts.iter().map(|t| json!([t.tag, v_json(&t.value, &|_| Value::Null)])).collect::<Vec<_>>()),
            Err(e) => err(e),
        },
        "dump_sab" => match sab_dump(a) {
            Ok(b) => json!(hex(&b)),
            Err(e) => err(e),
        },
        "build_str_records" => {
            let (arena, listed) = make_entities(&a[1]);
            lines_or_err(sat::build_str_records(&arena, &listed, a[0].as_i64().unwrap()))
        }
        "script" => run_script(&a[0], a[1].as_str().unwrap()),
        other => panic!("unknown fn {other}"),
    }
}

const NEW_KINDS: &[(&str, Kind)] = &[
    ("body", Kind::Body), ("lump", Kind::Lump), ("shell", Kind::Shell), ("face", Kind::Face),
    ("loop", Kind::Loop), ("coedge", Kind::Coedge), ("edge", Kind::Edge), ("vertex", Kind::Vertex),
    ("plane-surface", Kind::Plane), ("surface", Kind::Surface), ("curve", Kind::Curve),
    ("straight-curve", Kind::StraightCurve), ("point", Kind::Point), ("transform", Kind::Transform),
    ("asmheader", Kind::AsmHeader), ("wire", Kind::Wire), ("pattern", Kind::Pattern),
    ("subshell", Kind::Subshell), ("pcurve", Kind::PCurve), ("unsupported", Kind::Unsupported),
];

fn dec_f(v: &Value) -> f64 {
    match v {
        Value::String(s) => pyfmt::float(s).expect("float string"),
        other => other.as_f64().expect("number"),
    }
}

fn dec_scalar(field: &str, v: &Value) -> Result<Val, &'static str> {
    let arr = |n: usize| -> Vec<f64> { v.as_array().unwrap().iter().take(n).map(dec_f).collect() };
    Ok(match field {
        "matrix" => {
            let a = v.as_array().unwrap();
            if a.len() != 16 {
                return Err("ValueError");
            }
            let mut m = [0.0; 16];
            for (i, x) in a.iter().enumerate() {
                m[i] = dec_f(x);
            }
            Val::Mat(m)
        }
        f if f.ends_with("bounds") => {
            let a = arr(2);
            Val::Pair([a[0], a[1]])
        }
        "origin" | "normal" | "u_dir" | "v_dir" | "direction" | "location" => {
            let a = arr(3);
            Val::Vec3([a[0], a[1], a[2]])
        }
        "start_param" | "end_param" => Val::Float(dec_f(v)),
        _ => match v {
            Value::Bool(b) => Val::Bool(*b),
            Value::String(s) => Val::Str(s.clone()),
            Value::Number(n) => match n.as_i64() {
                Some(i) => Val::Int(i),
                None => Val::Float(n.as_f64().unwrap()),
            },
            _ => panic!("bad scalar"),
        },
    })
}

fn norm_scalar(v: &Val) -> Result<Value, &'static str> {
    Ok(match v {
        Val::Bool(b) => json!(b),
        Val::Int(i) => json!(i),
        Val::Str(s) => json!(s),
        Val::Float(f) => fnum(*f),
        Val::Pair(p) => json!(p.iter().map(|x| fnum(*x)).collect::<Vec<_>>()),
        Val::Vec3(p) => json!(p.iter().map(|x| fnum(*x)).collect::<Vec<_>>()),
        Val::Mat(p) => json!(p.iter().map(|x| fnum(*x)).collect::<Vec<_>>()),
        Val::Ent(_) => return Err("TypeError"),
    })
}

fn norm_graph(m: &Model, roots: &[usize]) -> Result<Value, &'static str> {
    let mut order: Vec<usize> = vec![];
    let mut idx = std::collections::HashMap::new();
    let mut visit = |e: usize, order: &mut Vec<usize>| -> bool {
        if idx.contains_key(&e) {
            return false;
        }
        idx.insert(e, order.len());
        order.push(e);
        true
    };
    for &r in roots {
        if visit(r, &mut order) {
            let mut q = std::collections::VecDeque::from([r]);
            while let Some(n) = q.pop_front() {
                for s in m.entities_of(n) {
                    if visit(s, &mut order) {
                        q.push_back(s);
                    }
                }
            }
        }
    }
    let mut out = vec![];
    for &e in &order {
        let ent = &m.ents[e];
        let slots: Vec<Value> = ent
            .vars
            .iter()
            .filter_map(|(k, v)| match v {
                Val::Ent(None) => Some(json!([k, null])),
                Val::Ent(Some(i)) => Some(json!([k, idx[i]])),
                _ => None,
            })
            .collect();
        let mut scalars = serde_json::Map::new();
        for f in ent.kind.scalar_names() {
            scalars.insert(f.to_string(), norm_scalar(&m.get(e, f)?)?);
        }
        out.push(json!({"type": ent.kind.type_name(), "id": ent.id, "slots": slots, "scalars": scalars}));
    }
    Ok(json!(out))
}

fn mask_sat(mut lines: Vec<String>) -> Vec<String> {
    let i = lines[1].rfind('@').unwrap();
    lines[1] = format!("{}<date>", &lines[1][..i]);
    lines
}

fn mask_sab(data: &[u8]) -> String {
    let mut pos = 15 + 16;
    for _ in 0..2 {
        pos += 2 + data[pos + 1] as usize;
    }
    let n = data[pos + 1] as usize;
    let mut out = data[..pos + 2].to_vec();
    out.extend(std::iter::repeat(b'#').take(n));
    out.extend_from_slice(&data[pos + 2 + n..]);
    hex(&out)
}

fn date_arg(v: &Value) -> Option<[i64; 6]> {
    v.as_array().map(|d| {
        let d: Vec<i64> = d.iter().map(|x| x.as_i64().unwrap()).collect();
        [d[0], d[1], d[2], d[3], d[4], d[5]]
    })
}

fn run_script(ops: &Value, builder_id: &str) -> Value {
    match script_ops(ops, builder_id) {
        Ok(v) => v,
        Err(e) => err(e),
    }
}

fn script_ops(ops: &Value, bid: &str) -> Result<Value, &'static str> {
    let mut m = Model::default();
    let mut objs: Vec<usize> = vec![];
    let mut out: Vec<Value> = vec![];
    fn table(objs: &mut Vec<usize>, e: Option<usize>) -> Value {
        match e {
            None => Value::Null,
            Some(e) => match objs.iter().position(|x| *x == e) {
                Some(i) => json!(i),
                None => {
                    objs.push(e);
                    json!(objs.len() - 1)
                }
            },
        }
    }
    let ids = |v: &Value, objs: &[usize]| -> Result<Vec<usize>, &'static str> {
        v.as_array().unwrap().iter().map(|i| objs.get(i.as_u64().unwrap() as usize).copied().ok_or("IndexError")).collect()
    };
    for op in ops.as_array().unwrap() {
        let name = op[0].as_str().unwrap();
        let o = |i: usize| -> Result<usize, &'static str> { objs.get(op[i].as_u64().unwrap() as usize).copied().ok_or("IndexError") };
        let r: Value = match name {
            "load_sat" => {
                let lines = input_lines(&op[1]);
                let bodies = entities::load_sat(&mut m, &lines, bid)?;
                json!(bodies.into_iter().map(|b| table(&mut objs, Some(b))).collect::<Vec<_>>())
            }
            "load_sab" => {
                let bodies = entities::load_sab(&mut m, &unhex(op[1].as_str().unwrap()), bid)?;
                json!(bodies.into_iter().map(|b| table(&mut objs, Some(b))).collect::<Vec<_>>())
            }
            "new" => {
                let kind = NEW_KINDS.iter().find(|(n, _)| *n == op[1].as_str().unwrap()).unwrap().1;
                let e = m.new_entity(kind);
                if kind == Kind::AsmHeader {
                    if let Some(v) = op.get(2).and_then(Value::as_str) {
                        m.set(e, "version", Val::Str(v.to_string()));
                    }
                }
                objs.push(e);
                json!(objs.len() - 1)
            }
            "get" => {
                let v = m.get_ref(o(1)?, op[2].as_str().unwrap())?;
                table(&mut objs, v)
            }
            "set" => {
                let target = op[3].as_u64().map(|i| objs[i as usize]);
                m.set_ref(o(1)?, op[2].as_str().unwrap(), target);
                Value::Null
            }
            "setv" => {
                let field = op[2].as_str().unwrap();
                let v = dec_scalar(field, &op[3])?;
                m.set(o(1)?, field, v);
                Value::Null
            }
            "getv" => norm_scalar(&m.get(o(1)?, op[2].as_str().unwrap())?)?,
            "type" => json!(m.ents[o(1)?].kind.type_name()),
            "id" => json!(m.ents[o(1)?].id),
            "setid" => {
                m.ents[o(1)?].id = op[2].as_i64().unwrap();
                Value::Null
            }
            "lumps" | "shells" | "faces" | "loops" | "coedges" | "partner_coedges" => {
                let l = match name {
                    "lumps" => m.lumps(o(1)?)?,
                    "shells" => m.shells(o(1)?)?,
                    "faces" => m.faces(o(1)?)?,
                    "loops" => m.loops(o(1)?)?,
                    "coedges" => m.coedges(o(1)?)?,
                    _ => m.partner_coedges(o(1)?)?,
                };
                json!(l.into_iter().map(|e| table(&mut objs, Some(e))).collect::<Vec<_>>())
            }
            "append_lump" => m.append_lump(o(1)?, o(2)?).map(|_| Value::Null)?,
            "append_shell" => m.append_shell(o(1)?, o(2)?).map(|_| Value::Null)?,
            "append_face" => m.append_face(o(1)?, o(2)?).map(|_| Value::Null)?,
            "append_loop" => m.append_loop(o(1)?, o(2)?).map(|_| Value::Null)?,
            "set_coedges" => {
                let cs = ids(&op[2], &objs)?;
                m.set_coedges(o(1)?, &cs, op[3].as_bool().unwrap())?;
                Value::Null
            }
            "add_partner_coedge" => m.add_partner_coedge(o(1)?, o(2)?).map(|_| Value::Null)?,
            "graph" => norm_graph(&m, &ids(&op[1], &objs)?)?,
            "export_sat" | "reload_sat" => {
                let bodies = ids(&op[1], &objs)?;
                let date = date_arg(&op[3 - (name == "reload_sat") as usize]);
                let version = op[2].as_i64().unwrap();
                let has_date = name == "export_sat" && date.is_some();
                let lines = entities::export_sat(&mut m, &bodies, version, bid, if name == "export_sat" { date } else { None })?;
                if name == "reload_sat" {
                    let bodies = entities::load_sat(&mut m, &lines, bid)?;
                    json!(bodies.into_iter().map(|b| table(&mut objs, Some(b))).collect::<Vec<_>>())
                } else if has_date {
                    json!(lines)
                } else {
                    json!(mask_sat(lines))
                }
            }
            "export_sab" | "reload_sab" => {
                let bodies = ids(&op[1], &objs)?;
                let version = op[2].as_i64().unwrap();
                let date = if name == "export_sab" { date_arg(&op[3]) } else { None };
                let data = entities::export_sab(&mut m, &bodies, version, bid, date)?;
                if name == "reload_sab" {
                    let bodies = entities::load_sab(&mut m, &data, bid)?;
                    json!(bodies.into_iter().map(|b| table(&mut objs, Some(b))).collect::<Vec<_>>())
                } else if date.is_some() {
                    json!(hex(&data))
                } else {
                    json!(mask_sab(&data))
                }
            }
            "transform_sat" => {
                let (sat_toks, _) = m.export_single(o(1)?, false)?;
                let parts: Vec<String> = sat_toks
                    .into_iter()
                    .map(|t| match t {
                        sat::Tok::S(s) => s,
                        sat::Tok::P(_) => unreachable!(),
                    })
                    .collect();
                json!(parts.join(" "))
            }
            "transform_sab" => {
                let (_, toks) = m.export_single(o(1)?, true)?;
                json!(toks.iter().map(|t| json!([t.tag, v_json(&t.value, &|_| Value::Null)])).collect::<Vec<_>>())
            }
            other => panic!("unknown op {other}"),
        };
        out.push(r);
    }
    Ok(json!(out))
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
