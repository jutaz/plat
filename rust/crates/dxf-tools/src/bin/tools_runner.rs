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
