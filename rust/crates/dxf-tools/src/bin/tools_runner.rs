//! Fixture runner for the pure `ezdxf` tools ports (colors, units,
//! iterator helpers, string tools).
//!
//! Cases: `{"id", "fn", "args": [...]}`; errors are Python exception names.

use dxf_tools::ToolError;
use serde_json::{json, Value};
use std::fs;

fn tool(r: Result<Value, ToolError>) -> Value {
    r.unwrap_or_else(|e| json!({"error": e.name()}))
}

fn err_stream(r: Result<Value, dxf_tools::binstream::StreamError>) -> Value {
    r.unwrap_or_else(|e| json!({"error": e.name()}))
}

fn hex_bytes(v: &Value) -> Result<Vec<u8>, dxf_tools::binstream::StreamError> {
    use dxf_tools::binstream::StreamError;
    let s = v.as_str().expect("hex");
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.len() % 2 != 0 {
        return Err(StreamError::Value);
    }
    let mut out = vec![];
    for pair in clean.chunks(2) {
        let h = (pair[0] as char).to_digit(16).ok_or(StreamError::Value)?;
        let l = (pair[1] as char).to_digit(16).ok_or(StreamError::Value)?;
        out.push(((h << 4) | l) as u8);
    }
    Ok(out)
}

fn num(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn int(v: &Value) -> i64 {
    v.as_i64().expect("int")
}

fn str_(v: &Value) -> &str {
    v.as_str().expect("str")
}

fn i64trio(v: &Value) -> [i64; 3] {
    let a = v.as_array().expect("rgb");
    [a[0].as_i64().expect("r"), a[1].as_i64().expect("g"), a[2].as_i64().expect("b")]
}

fn run(c: &Value) -> Value {
    let fn_ = c["fn"].as_str().expect("fn");
    let a = c["args"].as_array().expect("args");
    match fn_ {
        "color" => tool((|| {
            Ok(match a[0].as_str().expect("op") {
                "int2rgb" => {
                    let v = dxf_tools::colors::int2rgb(a[1].as_u64().expect("v") as u32);
                    json!([v[0], v[1], v[2]])
                }
                "rgb2int" => json!(dxf_tools::colors::rgb2int(i64trio(&a[1]))),
                "aci2rgb" => {
                    let v = dxf_tools::colors::aci2rgb(int(&a[1]))?;
                    json!([v[0], v[1], v[2]])
                }
                "luminance" => {
                    let v = a[1].as_array().expect("c");
                    json!(dxf_tools::colors::luminance([num(&v[0]), num(&v[1]), num(&v[2])]))
                }
                "rgb_from_hex" => {
                    let v = dxf_tools::colors::rgb_from_hex(str_(&a[1]))?;
                    json!([v[0], v[1], v[2]])
                }
                "rgba_from_hex" => {
                    let v = dxf_tools::colors::rgba_from_hex(str_(&a[1]))?;
                    json!([v[0], v[1], v[2], v[3]])
                }
                "rgb_from_floats" => {
                    let v = a[1].as_array().expect("f");
                    let r = dxf_tools::colors::rgb_from_floats([num(&v[0]), num(&v[1]), num(&v[2])]);
                    json!([r[0], r[1], r[2]])
                }
                "rgba_from_floats" => {
                    let v: Vec<f64> = a[1].as_array().expect("f").iter().map(num).collect();
                    let r = dxf_tools::colors::rgba_from_floats(&v);
                    json!([r[0], r[1], r[2], r[3]])
                }
                "rgb_to_floats" => {
                    let r = dxf_tools::colors::rgb_to_floats(i64trio(&a[1]));
                    json!([r[0], r[1], r[2]])
                }
                "to_hex" => json!(dxf_tools::colors::rgb_to_hex(i64trio(&a[1]))),
                "to_hex_a" => {
                    let v = a[1].as_array().expect("rgba");
                    json!(dxf_tools::colors::rgba_to_hex([
                        v[0].as_i64().expect("r"),
                        v[1].as_i64().expect("g"),
                        v[2].as_i64().expect("b"),
                        v[3].as_i64().expect("a"),
                    ]))
                }
                "decode" => {
                    let (t, v) = dxf_tools::colors::decode_raw_value(a[1].as_i64().expect("v") as i32)?;
                    if t == dxf_tools::colors::COLOR_TYPE_RGB {
                        let r = dxf_tools::colors::int2rgb(v);
                        json!([t, [r[0], r[1], r[2]]])
                    } else {
                        json!([t, v])
                    }
                }
                "encode" => {
                    let kind = a[1][0].as_str().expect("kind");
                    if kind == "int" {
                        json!(dxf_tools::colors::encode_raw_int(a[1][1].as_i64().expect("v"))?)
                    } else {
                        json!(dxf_tools::colors::encode_raw_rgb(i64trio(&a[1][1])))
                    }
                }
                "transparency2float" => {
                    json!(dxf_tools::colors::transparency2float(a[1].as_i64().expect("v") as i32))
                }
                "float2transparency" => json!(dxf_tools::colors::float2transparency(num(&a[1]))),
                q => panic!("color op {q}"),
            })
        })()),
        "units" => tool((|| {
            Ok(match a[0].as_str().expect("op") {
                "factor" => {
                    let u = dxf_tools::units::DrawingUnits::new(num(&a[1]), str_(&a[2]))?;
                    json!(u.factor(str_(&a[3]))?)
                }
                "from_msp" | "to_msp" => {
                    let msp = dxf_tools::units::DrawingUnits::new(1.0, "m")?;
                    let psu = dxf_tools::units::PaperSpaceUnits::new(
                        msp,
                        str_(&a[3]),
                        num(&a[4]),
                    )?;
                    if a[0].as_str() == Some("from_msp") {
                        json!(psu.from_msp(num(&a[1]), str_(&a[2]))?)
                    } else {
                        json!(psu.to_msp(num(&a[1]), str_(&a[2]))?)
                    }
                }
                "conversion" => json!(dxf_tools::units::conversion_factor(int(&a[1]), int(&a[2]))?),
                "unit_name" => json!(dxf_tools::units::unit_name(int(&a[1]))),
                "decode" => match dxf_tools::units::decode(int(&a[1]))? {
                    Some(s) => json!(s),
                    None => Value::Null,
                },
                q => panic!("units op {q}"),
            })
        })()),
        "iters" => {
            let items = a[1].as_array().expect("items");
            let pairs = match a[0].as_str().expect("op") {
                "take2" => dxf_tools::iters::take2(items),
                "pairwise" => dxf_tools::iters::pairwise(items, a[2].as_bool().unwrap_or(false)),
                q => panic!("iters op {q}"),
            };
            Value::Array(pairs.into_iter().map(|(x, y)| json!([x, y])).collect())
        }
        "suppress" => tool(dxf_tools::strtools::suppress_zeros(
            str_(&a[1]),
            a[2].as_bool().unwrap_or(false),
            a[3].as_bool().unwrap_or(true),
        ).map(Value::String)),
        "bytestream" => err_stream((|| {
            use dxf_tools::binstream::{ByteStream, StructValue};
            let data = hex_bytes(&a[0])?;
            let mut bs = ByteStream::new(data, a[1].as_u64().expect("align") as usize);
            let mut out = vec![];
            for op in a[2].as_array().expect("ops") {
                let name = op[0].as_str().expect("op");
                out.push(match name {
                    "struct" => Value::Array(
                        bs.read_struct(op[1].as_str().expect("fmt"))?
                            .into_iter()
                            .map(|v| match v {
                                StructValue::Int(i) => json!(i),
                                StructValue::Float(f) => json!(f),
                                StructValue::Bool(b) => json!(b),
                            })
                            .collect(),
                    ),
                    "float" => json!(bs.read_struct("<d")?[0].as_f64()),
                    "long" => json!(bs.read_struct("<L")?[0].as_i64()),
                    "slong" => json!(bs.read_struct("<l")?[0].as_i64()),
                    "vertex" => Value::Array(
                        bs.read_struct("<3d")?.into_iter().map(|v| json!(v.as_f64())).collect(),
                    ),
                    "pstr" => json!(bs.read_padded_string(op[1].as_str().unwrap_or("utf_8"))?),
                    "pustr" => json!(bs.read_padded_unicode_string()?),
                    "index" => json!(bs.index),
                    "has_data" => json!(bs.has_data()),
                    "alignidx" => json!(bs.align_index(op[1].as_u64().expect("i") as usize)),
                    q => panic!("bytestream op {q}"),
                });
            }
            Ok(Value::Array(vec![Value::Array(out), json!(bs.index)]))
        })()),
        "bitstream" => err_stream((|| {
            use dxf_tools::binstream::{BitStream, CmEnc, CodeValue};
            let data = hex_bytes(&a[0])?;
            let mut bs = BitStream::new(data, a[1].as_str().unwrap_or("AC1015"), a[2].as_str().unwrap_or("cp1252"));
            let mut out = vec![];
            for op in a[3].as_array().expect("ops") {
                let name = op[0].as_str().expect("op");
                let arg = op.get(1);
                let iarg = || arg.map(|v| v.as_i64().expect("int")).unwrap_or(0);
                out.push(match name {
                    "bit" => json!(bs.read_bit()?),
                    "bits" => json!(bs.read_bits(iarg())?),
                    "ubyte" => json!(bs.read_unsigned_byte()?),
                    "sbyte" => json!(bs.read_signed_byte()?),
                    "ushort" => json!(bs.read_unsigned_short()?),
                    "sshort" => json!(bs.read_signed_short()?),
                    "ulong" => json!(bs.read_unsigned_long()?),
                    "slong" => json!(bs.read_signed_long()?),
                    "float" => json!(bs.read_float()?),
                    "bit3" => json!(bs.read_3_bits()?),
                    "bitshort" => match arg.map(|v| v.as_i64().expect("n")) {
                        // count == 1 returns a scalar like the oracle
                        None => json!(bs.read_bit_short(1)?[0]),
                        Some(n) => Value::Array(bs.read_bit_short(n)?.into_iter().map(|v| json!(v)).collect()),
                    },
                    "bitlong" => match arg.map(|v| v.as_i64().expect("n")) {
                        None => json!(bs.read_bit_long(1)?[0]),
                        Some(n) => Value::Array(bs.read_bit_long(n)?.into_iter().map(|v| json!(v)).collect()),
                    },
                    "bitlonglong" => json!(bs.read_bit_long_long()?),
                    "rawdouble" => json!(bs.read_raw_double(1)?[0]),
                    "rawdoubles" => Value::Array(bs.read_raw_double(iarg())?.into_iter().map(|v| json!(v)).collect()),
                    "bitdouble" => json!(bs.read_bit_double(1)?[0]),
                    "bitdoubles" => Value::Array(bs.read_bit_double(iarg())?.into_iter().map(|v| json!(v)).collect()),
                    "bitdoubledef" => {
                        let n = op[1].as_i64().expect("n");
                        let v = bs.read_bit_double_default(n, op[2].as_f64().expect("default"))?;
                        // count == 1 returns a scalar like the oracle
                        if n == 1 {
                            json!(v[0])
                        } else {
                            Value::Array(v.into_iter().map(|x| json!(x)).collect())
                        }
                    }
                    "modchars_signed" => json!(bs.read_signed_modular_chars()?),
                    "modchars_unsigned" => json!(bs.read_unsigned_modular_chars()?),
                    "modshorts" => json!(bs.read_modular_shorts()?),
                    "extrusion" => {
                        let e = bs.read_bit_extrusion()?;
                        json!([e[0], e[1], e[2]])
                    }
                    "thickness" => json!(bs.read_bit_thickness(op[1].as_str().unwrap_or("AC1015"))?),
                    "cmcolor" => json!(bs.read_bit_short(1)?[0]),
                    "cms" => {
                        let (rgb, cn, bn) = bs.read_cm_color_cms()?;
                        json!([rgb, cn, bn])
                    }
                    "enc" => match bs.read_cm_color_enc()? {
                        CmEnc::Index(i) => json!(i),
                        CmEnc::Full { rgb, handle, ttype, transparency } => json!([
                            rgb.map(|v| json!(v)).unwrap_or(Value::Null),
                            handle.map(|v| json!(v)).unwrap_or(Value::Null),
                            ttype.map(|v| json!(v)).unwrap_or(Value::Null),
                            transparency.map(|v| json!(v)).unwrap_or(Value::Null),
                        ]),
                    },
                    "objtype" => json!(bs.read_object_type()?),
                    "text" => json!(bs.read_text()?),
                    "textu" => json!(bs.read_text_unicode()?),
                    "textv" => json!(bs.read_text_variable()?),
                    "handle" => json!(bs.read_handle(iarg())?),
                    "hexhandle" => json!(format!("{:X}", bs.read_handle(iarg())?)),
                    "aligned" => Value::Array(bs.read_aligned_bytes(iarg())?.into_iter().map(|v| json!(v)).collect()),
                    "skip" => {
                        bs.skip(iarg());
                        Value::Null
                    }
                    "align" => {
                        bs.align(iarg());
                        Value::Null
                    }
                    "has_data" => json!(bs.has_data()),
                    "code" => match bs.read_code(op[1].as_str().expect("code"))? {
                        CodeValue::Int(i) => json!(i),
                        CodeValue::Ints(v) => Value::Array(v.into_iter().map(|i| json!(i)).collect()),
                        CodeValue::Floats(v) => Value::Array(v.into_iter().map(|f| json!(f)).collect()),
                        CodeValue::Str(s) => json!(s),
                    },
                    q => panic!("bitstream op {q}"),
                });
            }
            Ok(Value::Array(vec![Value::Array(out), json!(bs.bit_index)]))
        })()),
        "binhelpers" => err_stream((|| {
            Ok(match a[0][0].as_str().expect("op") {
                "unhex" => Value::Array(
                    dxf_tools::binstream::hex_strings_to_bytes(
                        &a[0][1].as_array().expect("hex").iter().map(|v| v.as_str().expect("s").to_string()).collect::<Vec<_>>(),
                    )?.into_iter().map(|v| json!(v)).collect(),
                ),
                "hexstr" => json!(dxf_tools::binstream::bytes_to_hexstr(&hex_bytes(&a[0][1])?)),
                q => panic!("binhelpers op {q}"),
            })
        })()),
        "julian" => tool((|| {
            Ok(match a[0].as_str().expect("op") {
                "to_jd" => {
                    let d = a[1].as_array().expect("date");
                    let c: Vec<i64> = d.iter().map(|v| v.as_i64().expect("comp")).collect();
                    json!(dxf_tools::julian::juliandate(c[0], c[1], c[2], c[3], c[4], c[5])?)
                }
                "to_cal" => {
                    let d = dxf_tools::julian::calendardate(num(&a[1]))?;
                    json!([d[0], d[1], d[2], d[3], d[4], d[5]])
                }
                "roundtrip" => {
                    let d = a[1].as_array().expect("date");
                    let c: Vec<i64> = d.iter().map(|v| v.as_i64().expect("comp")).collect();
                    let jd = dxf_tools::julian::juliandate(c[0], c[1], c[2], c[3], c[4], c[5])?;
                    let b = dxf_tools::julian::calendardate(jd)?;
                    json!([b[0], b[1], b[2], b[3], b[4], b[5]])
                }
                q => panic!("julian op {q}"),
            })
        })()),
        "handle" => tool((|| {
            if a[0].as_str() == Some("safe") {
                return Ok(json!(dxf_tools::handle::safe_handle(match &a[1] {
                    Value::Null => None,
                    v => Some(v.as_str().ok_or(ToolError::Assertion)?),
                })?));
            }
            let mut gen = dxf_tools::handle::HandleGenerator::new(
                a[0].as_str().expect("start"),
                a[1].as_bool().unwrap_or(false),
            )?;
            let mut out = vec![];
            for op in a[2].as_array().expect("ops") {
                out.push(match op.as_str().expect("op") {
                    "next" => json!(gen.next()),
                    "str" => json!(gen.current()),
                    q => panic!("handle op {q}"),
                });
            }
            Ok(Value::Array(out))
        })()),
        "guid" => {
            use std::time::{SystemTime, UNIX_EPOCH};
            // OS-random by design (like uuid4); only the shape is specified.
            let mut s = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x12345678);
            let mut next = || {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                s
            };
            let mut h = |n: usize| -> String {
                (0..n).map(|_| format!("{:X}", next() % 16)).collect()
            };
            json!(format!("{{{}-{}-{}-{}-{}}}", h(8), h(4), h(4), h(4), h(12)))
        }
        "pattern" => tool((|| {
            use dxf_tools::pattern::{PatLine, Pattern};
            fn line_json(l: &PatLine) -> Value {
                json!([l.angle, [l.base.0, l.base.1], [l.offset.0, l.offset.1], l.dashes])
            }
            fn table_json(t: &Pattern) -> Value {
                Value::Array(
                    t.iter().map(|(k, v)| json!([k, Value::Array(v.iter().map(line_json).collect())])).collect(),
                )
            }
            fn read_lines(v: &Value) -> Vec<PatLine> {
                v.as_array().expect("lines").iter().map(|l| PatLine {
                    angle: l[0].as_f64().expect("angle"),
                    base: (l[1][0].as_f64().expect("x"), l[1][1].as_f64().expect("y")),
                    offset: (l[2][0].as_f64().expect("x"), l[2][1].as_f64().expect("y")),
                    dashes: l[3].as_array().expect("dashes").iter().map(|d| d.as_f64().expect("d")).collect(),
                }).collect()
            }
            Ok(match a[0].as_str().expect("op") {
                "load" => {
                    let factor = if a[2].is_null() { None } else { Some(a[2].as_f64().expect("f")) };
                    table_json(&dxf_tools::pattern::load(a[1].as_i64().expect("m"), factor))
                }
                "scale" => Value::Array(
                    dxf_tools::pattern::scale_pattern(
                        &read_lines(&a[1]),
                        a[2].as_f64().expect("factor"),
                        a[3].as_f64().expect("angle"),
                    ).iter().map(line_json).collect(),
                ),
                "parse" => table_json(&dxf_tools::pattern::parse(a[1].as_str().expect("text"))?),
                "is_solid" => json!(dxf_tools::pattern::is_solid(
                    &a[1].as_array().expect("d").iter().map(|d| d.as_f64().expect("d")).collect::<Vec<_>>(),
                )),
                "round15" => json!(dxf_tools::pattern::round_angle_15_deg(a[1].as_f64().expect("a"))),
                "analyse" => {
                    let an = dxf_tools::pattern::PatternAnalyser::new(&read_lines(&a[1]));
                    let q = &a[2];
                    match q[0].as_str().expect("q") {
                        "has_angle" => json!(an.has_angle(q[1].as_i64().expect("a"))),
                        "all_angles" => json!(an.all_angles(q[1].as_i64().expect("a"))),
                        "has_line" => json!(an.has_line(q[1].as_i64().expect("a"), q[2].as_bool().expect("s"))),
                        "all_lines" => json!(an.all_lines(q[1].as_i64().expect("a"), q[2].as_bool().expect("s"))),
                        "has_solid" => json!(an.has_solid_line()),
                        "has_dashed" => json!(an.has_dashed_line()),
                        "all_solid" => json!(an.all_solid_lines()),
                        "all_dashed" => json!(an.all_dashed_lines()),
                        qq => panic!("analyse query {qq}"),
                    }
                }
                q => panic!("pattern op {q}"),
            })
        })()),
        "index" => tool((|| {
            fn opt(v: &Value) -> Option<i64> {
                if v.is_null() { None } else { Some(v.as_i64().expect("int")) }
            }
            Ok(match a[0].as_str().expect("op") {
                "index" => json!(dxf_tools::index::index(
                    a[1].as_i64().expect("len"),
                    a[2].as_i64().expect("i"),
                    a[3].as_str().is_some(),
                )?),
                "slicing" => Value::Array(
                    dxf_tools::index::slicing(
                        a[1].as_i64().expect("len"),
                        opt(&a[2]), opt(&a[3]), opt(&a[4]),
                    )?.into_iter().map(|v| json!(v)).collect(),
                ),
                q => panic!("index op {q}"),
            })
        })()),
        "mtext" => tool((|| {
            use dxf_tools::mtext::{EditorOp, MTextContext, MTextEditor, Num, Paragraph, Parser, TabStop};
            fn num(v: &Value) -> Num {
                if let Some(i) = v.as_i64() {
                    Num::Int(i)
                } else {
                    Num::Float(v.as_f64().expect("num"))
                }
            }
            fn tab(v: &Value) -> TabStop {
                match v[0].as_str().expect("tabkind") {
                    "i" => TabStop::Int(v[1].as_i64().expect("i")),
                    "f" => TabStop::Float(v[1].as_f64().expect("f")),
                    _ => TabStop::Str(v[1].as_str().expect("s").to_string()),
                }
            }
            fn para(v: &Value) -> Paragraph {
                Paragraph {
                    indent: num(&v[0]),
                    left: num(&v[1]),
                    right: num(&v[2]),
                    align: v[3].as_i64().expect("align"),
                    tabs: v[4].as_array().expect("tabs").iter().map(tab).collect(),
                }
            }
            fn ctx_json(c: &MTextContext) -> Value {
                let tabs: Vec<Value> = c.paragraph.tabs.iter().map(|t| match t {
                    TabStop::Int(i) => json!(["i", i]),
                    TabStop::Float(f) => json!(["f", f]),
                    TabStop::Str(s) => json!(["s", s]),
                }).collect();
                fn num_json(n: &dxf_tools::mtext::Num) -> Value {
                    match n {
                        dxf_tools::mtext::Num::Int(i) => json!(i),
                        dxf_tools::mtext::Num::Float(f) => json!(f),
                    }
                }
                json!([
                    c.stroke, c.continue_stroke, c.aci,
                    c.rgb.map(|r| json!([r[0], r[1], r[2]])).unwrap_or(Value::Null),
                    c.align,
                    [c.font_face.filename, c.font_face.family, c.font_face.style,
                     json!(c.font_face.weight), json!(c.font_face.width)],
                    c.cap_height, c.width_factor, c.char_tracking_factor, c.oblique,
                    [num_json(&c.paragraph.indent), num_json(&c.paragraph.left),
                     num_json(&c.paragraph.right), c.paragraph.align, tabs],
                ])
            }
            Ok(match a[0].as_str().expect("op") {
                "editor" => {
                    let init = match &a[1] {
                        Value::Number(n) => n.to_string(),
                        Value::String(s) => s.clone(),
                        _ => panic!("editor init"),
                    };
                    let mut ed = MTextEditor::new(&init);
                    for op in a[2..].iter() {
                        let o = op.as_array().expect("op");
                        let eop = match o[0].as_str().expect("name") {
                            "append" => EditorOp::Append(o[1].as_str().expect("t").to_string()),
                            "stack" => EditorOp::Stack(
                                o[1].as_str().expect("u").to_string(),
                                o[2].as_str().expect("l").to_string(),
                                o[3].as_str().expect("t").to_string(),
                            ),
                            "color" => EditorOp::Color(o[1].as_str().expect("n").to_string()),
                            "aci" => EditorOp::Aci(o[1].as_i64().expect("a")),
                            "rgb" => EditorOp::Rgb([
                                o[1][0].as_i64().expect("r"),
                                o[1][1].as_i64().expect("g"),
                                o[1][2].as_i64().expect("b"),
                            ]),
                            "font" => EditorOp::Font(
                                o[1].as_str().expect("n").to_string(),
                                o[2].as_bool().expect("b"),
                                o[3].as_bool().expect("i"),
                            ),
                            "height" => EditorOp::Height(num(&o[1])),
                            "scale_height" => EditorOp::ScaleHeight(num(&o[1])),
                            "width_factor" => EditorOp::WidthFactor(num(&o[1])),
                            "char_tracking_factor" => EditorOp::CharTracking(num(&o[1])),
                            "oblique" => EditorOp::Oblique(o[1].as_f64().expect("o")),
                            "group" => EditorOp::Group(o[1].as_str().expect("t").to_string()),
                            "underline" => EditorOp::Underline(o[1].as_str().expect("t").to_string()),
                            "overline" => EditorOp::Overline(o[1].as_str().expect("t").to_string()),
                            "strike" => EditorOp::Strike(o[1].as_str().expect("t").to_string()),
                            "paragraph" => EditorOp::Paragraph(para(&o[1])),
                            "bullet_list" => EditorOp::BulletList(
                                o[1].as_f64().expect("indent"),
                                o[2].as_array().expect("b").iter().map(|v| v.as_str().expect("s").to_string()).collect(),
                                o[3].as_array().expect("c").iter().map(|v| v.as_str().expect("s").to_string()).collect(),
                            ),
                            "clear" => EditorOp::Clear,
                            q => panic!("editor op {q}"),
                        };
                        ed.apply(&eop)?;
                    }
                    json!(ed.result())
                }
                "parse" => {
                    let mut p = Parser::new(a[1].as_str().expect("content"), a[2].as_bool().unwrap_or(false));
                    let (toks, final_ctx) = p.parse()?;
                    Value::Array(vec![
                        Value::Array(toks.into_iter().map(|(t, c, d)| {
                            let dj = match d {
                                None => Value::Null,
                                Some(dxf_tools::mtext::TokData::Str(s)) => json!(s),
                                Some(dxf_tools::mtext::TokData::Stack(u, l, ty)) => json!([u, l, ty]),
                            };
                            json!([t, ctx_json(&c), dj])
                        }).collect()),
                        ctx_json(&final_ctx),
                    ])
                }
                "caret" => json!(dxf_tools::mtext::caret_decode(a[1].as_str().expect("t"))),
                q => panic!("mtext op {q}"),
            })
        })()),
        "scanner" => tool((|| {
            use dxf_tools::mtext::Scanner;
            let mut s = Scanner::new(a[0].as_str().expect("text"));
            let mut out = vec![];
            for op in a[1].as_array().expect("ops") {
                let name = op[0].as_str().expect("op");
                out.push(match name {
                    "props" => json!([s.is_empty(), s.has_data(), s.index()]),
                    "peek" => json!(s.peek_checked(op.get(1).map(|v| v.as_i64().expect("n")).unwrap_or(0))?.map(|c| c.to_string()).unwrap_or_default()),
                    "get" => json!(s.get().map(|c| c.to_string()).unwrap_or_default()),
                    "consume" => {
                        s.consume(op.get(1).map(|v| v.as_i64().expect("n")).unwrap_or(1))?;
                        Value::Null
                    }
                    "find" => json!(s.find(
                        op[1].as_str().expect("c").chars().next().expect("char"),
                        op[2].as_bool().unwrap_or(false),
                    )),
                    "substr" => json!(s.substr(op[1].as_i64().expect("stop"))?),
                    "substr2" => json!(s.substr2(
                        op[1].as_u64().expect("start") as usize,
                        op[2].as_u64().expect("stop") as usize,
                    )),
                    "tail" => json!(s.tail()),
                    "index" => json!(s.index()),
                    q => panic!("scanner op {q}"),
                });
            }
            Ok(Value::Array(out))
        })()),
        "texthelp" => tool((|| {
            use dxf_tools::texthelp;
            Ok(match a[0].as_str().expect("op") {
                "plain_text" => json!(texthelp::plain_text(a[1].as_str().expect("t"))),
                "fast_plain" => {
                    let lines = texthelp::fast_plain_mtext(
                        a[1].as_str().expect("t"),
                        a[2].as_bool().unwrap_or(false),
                    );
                    if a[2].as_bool().unwrap_or(false) {
                        Value::Array(lines.into_iter().map(|s| json!(s)).collect())
                    } else {
                        json!(lines.join("\n"))
                    }
                }
                "plain_mtext" => {
                    let lines = texthelp::plain_mtext(
                        a[1].as_str().expect("t"),
                        a[2].as_bool().unwrap_or(false),
                        a[3].as_u64().expect("tab") as usize,
                    )?;
                    if a[2].as_bool().unwrap_or(false) {
                        Value::Array(lines.into_iter().map(|s| json!(s)).collect())
                    } else {
                        json!(lines.join("\n"))
                    }
                }
                "split_chunks" => Value::Array(
                    texthelp::split_mtext_string(
                        a[1].as_str().expect("s"),
                        a[2].as_u64().expect("size") as usize,
                    ).into_iter().map(|s| json!(s)).collect(),
                ),
                "escape_endings" => json!(texthelp::escape_dxf_line_endings(a[1].as_str().expect("t"))),
                "replace_nonprint" => json!(texthelp::replace_non_printable_characters(
                    a[1].as_str().expect("t"),
                    a.get(2).map(|v| v.as_str().expect("r")).unwrap_or("▯"),
                )),
                "is_nonprint" => json!(texthelp::is_non_printable_char(
                    a[1].as_str().expect("c").chars().next().expect("char"),
                )),
                "rstrip0" => json!(match &a[1] {
                    Value::Number(n) if n.as_i64().is_some() => texthelp::rstrip0_int(n.as_i64().unwrap()),
                    Value::Number(n) => texthelp::rstrip0_float(n.as_f64().expect("f")),
                    Value::String(s) => s.clone(),
                    _ => panic!("rstrip0 arg"),
                }),
                "has_inline" => json!(texthelp::has_inline_formatting_codes(a[1].as_str().expect("t"))),
                "upside" => json!(texthelp::is_upside_down_text_angle(num(&a[1]), num(&a[2]))),
                "upright" => json!(texthelp::upright_text_angle(num(&a[1]), num(&a[2]))),
                "scale_cmds" => json!(texthelp::scale_mtext_inline_commands(
                    a[1].as_str().expect("c"),
                    num(&a[2]),
                )),
                "valid_height" => json!(texthelp::valid_text_height(num(&a[1]), num(&a[2]))),
                "leading" => json!(texthelp::leading(num(&a[1]), num(&a[2]))),
                q => panic!("texthelp op {q}"),
            })
        })()),
        other => panic!("unknown fn {other}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: tools_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let doc: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("read input")).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
    let results: Vec<Value> = cases.iter().map(|c| json!({"id": c["id"], "value": run(c)})).collect();
    fs::write(&args[2], serde_json::to_string_pretty(&json!({"results": results})).expect("serialize")).expect("write output");
}
