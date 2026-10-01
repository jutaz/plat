//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use dxf_addons2::acadctb as ctb;
use serde_json::{json, Value};
use std::fs;

fn unhex(v: &Value) -> Vec<u8> {
    let s = v.as_str().expect("hex");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn err(e: &str) -> Value {
    json!({ "error": e })
}

fn data_of(v: &Value) -> ctb::Data {
    v.as_object().cloned().unwrap_or_default()
}

fn ctb_script(args: &[Value]) -> Value {
    let mut table: Option<ctb::Table> = None;
    let mut free: Option<ctb::PlotStyle> = None;
    let mut out = Vec::new();
    for op in args[0].as_array().expect("ops") {
        let o = op.as_array().expect("op");
        let name = o[0].as_str().unwrap();
        let r: Result<Value, &str> = (|| {
            match name {
                "new_table" => {
                    table = Some(ctb::Table::new(o[1] == "stb", o[2].as_str().unwrap(), 1.0, false));
                    Ok(Value::Null)
                }
                "load" => {
                    table = Some(ctb::load(&unhex(&o[1]), o[2].as_str().unwrap())?);
                    Ok(table.as_ref().unwrap().dump())
                }
                "free" => {
                    if !o[1].is_i64() {
                        return Err("TypeError");
                    }
                    free = Some(ctb::PlotStyle::new(o[1].as_i64().unwrap(), &data_of(&o[2]), false)?);
                    Ok(Value::Null)
                }
                "on" => {
                    // ["on", target ("free" | key), subop, args...]
                    let sub = o[2].as_str().unwrap();
                    let key = &o[1];
                    let is_free = key == "free";
                    let mut cur: ctb::PlotStyle = if is_free {
                        free.clone().ok_or("AttributeError")?
                    } else {
                        table.as_ref().ok_or("TypeError")?.get_style(key)?.clone()
                    };
                    let res: Result<Value, &str> = match sub {
                        "dump" => Ok(Value::Null),
                        "set_color" => {
                            let a = o[3].as_array().unwrap();
                            cur.set_color(a[0].as_i64().unwrap(), a[1].as_i64().unwrap(), a[2].as_i64().unwrap());
                            Ok(Value::Null)
                        }
                        "set_object_color" => {
                            cur.set_object_color();
                            Ok(Value::Null)
                        }
                        "dithering" | "grayscale" | "named_color" => {
                            let bit = match sub {
                                "dithering" => 1,
                                "grayscale" => 2,
                                _ => 4,
                            };
                            if o[3].as_bool().unwrap() {
                                cur.color_policy |= bit;
                            } else {
                                cur.color_policy &= !bit;
                            }
                            Ok(Value::Null)
                        }
                        "color_type" => {
                            cur.color_type = o[3].as_i64().unwrap();
                            Ok(Value::Null)
                        }
                        "set_lineweight" => {
                            if !cur.parent {
                                Err("AssertionError")
                            } else {
                                let t = table.as_mut().unwrap();
                                cur.lineweight = t.get_lineweight_index(o[3].as_f64().unwrap());
                                Ok(Value::Null)
                            }
                        }
                        "get_lineweight" => {
                            if !cur.parent {
                                Err("AssertionError")
                            } else {
                                table.as_ref().unwrap().get_table_lineweight(cur.lineweight).map(|v| json!(v))
                            }
                        }
                        "write" => {
                            let mut s = String::new();
                            cur.write(&mut s);
                            Ok(json!(s))
                        }
                        _ => panic!("subop {sub}"),
                    };
                    let v = res?;
                    if is_free {
                        free = Some(cur.clone());
                    } else if let Some(t) = table.as_mut() {
                        let parent = cur.parent;
                        let mut c = cur.clone();
                        c.parent = parent;
                        replace_style(t, key, c);
                    }
                    Ok(if v.is_null() { cur.dump() } else { v })
                }
                "new_style" => {
                    let t = table.as_mut().unwrap();
                    let s = t.new_style(&o[1], &data_of(&o[2]), o.get(3).and_then(|v| v.as_str()))?;
                    Ok(s.dump())
                }
                "get_style" => table.as_ref().unwrap().get_style(&o[1]).map(|s| s.dump()),
                "table_lineweight" => {
                    let t = table.as_ref().unwrap();
                    let s = t.get_style(&o[1])?;
                    let v = t.style_lineweight(s.lineweight, s.parent)?;
                    Ok(if v == 0.0 { Value::Null } else { json!(v) })
                }
                "get_lineweight_index" => Ok(json!(table.as_mut().unwrap().get_lineweight_index(o[1].as_f64().unwrap()))),
                "set_table_lineweight" => Ok(json!(table.as_mut().unwrap().set_table_lineweight(o[1].as_i64().unwrap(), o[2].as_f64().unwrap()))),
                "get_table_lineweight" => table.as_ref().unwrap().get_table_lineweight(o[1].as_i64().unwrap()).map(|v| json!(v)),
                "write_header" | "write_aci_table" | "write_lineweights" | "write_content" => {
                    let t = table.as_mut().unwrap();
                    let mut s = String::new();
                    match name {
                        "write_header" => t.write_header(&mut s),
                        "write_aci_table" => t.write_aci_table(&mut s),
                        "write_lineweights" => t.write_lineweights(&mut s),
                        _ => t.write_content(&mut s),
                    }
                    Ok(json!(s))
                }
                "write_roundtrip" => {
                    // header facts + decompressed body of the written file
                    let t = table.as_mut().unwrap();
                    let bytes = t.write();
                    let body = ctb::decompress(&bytes)?;
                    Ok(json!([hex(&bytes[..48]), String::from_utf8(body).unwrap(), bytes.len() > 60]))
                }
                "write_hex" => Ok(json!(hex(&table.as_mut().unwrap().write()))),
                "keys" => Ok(json!(table.as_ref().unwrap().style_names())),
                "del" => table.as_mut().unwrap().del_style(o[1].as_str().unwrap()).map(|_| Value::Null),
                "parse" => table.as_mut().unwrap().parse(o[1].as_str().unwrap()).map(|_| Value::Null),
                "dump" => Ok(table.as_ref().unwrap().dump()),
                "parser" => {
                    let items = ctb::parse_file(o[1].as_str().unwrap())?;
                    let mut m = serde_json::Map::new();
                    for (k, v) in items {
                        m.insert(k, ctb::pval_json(&v));
                    }
                    Ok(Value::Object(m))
                }
                "color_name" => Ok(json!(ctb::color_name(o[1].as_i64().unwrap()))),
                "get_bool" => ctb::get_bool_str(o[1].as_str().unwrap()).map(|b| json!(b)),
                "int2color" => {
                    let (r, g, b, t) = ctb::int2color(o[1].as_i64().unwrap());
                    Ok(json!([r, g, b, t]))
                }
                "color2int" => {
                    let a: Vec<i64> = o[1..5].iter().map(|v| v.as_i64().unwrap()).collect();
                    Ok(json!(ctb::color2int(a[0], a[1], a[2], a[3])))
                }
                "mode_color2int" => {
                    let a: Vec<i64> = o[1..5].iter().map(|v| v.as_i64().unwrap()).collect();
                    Ok(json!(ctb::mode_color2int(a[0], a[1], a[2], a[3])))
                }
                _ => panic!("op {name}"),
            }
        })();
        out.push(match r {
            Ok(v) => v,
            Err(e) => err(e),
        });
    }
    Value::Array(out)
}

fn replace_style(t: &mut ctb::Table, key: &Value, s: ctb::PlotStyle) {
    match &mut t.styles {
        ctb::Styles::Ctb(v) => v[key.as_i64().unwrap() as usize] = s,
        ctb::Styles::Stb(m) => {
            m.insert(key.as_str().unwrap().to_string(), s);
        }
    }
}

fn run(c: &Value) -> Value {
    let args = c["args"].as_array().expect("args");
    match c["fn"].as_str().expect("fn") {
        "ctb" => ctb_script(args),
        "props" => dxf_addons2::properties::run(args).unwrap_or_else(err),
        f => panic!("unknown fn {f}"),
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
