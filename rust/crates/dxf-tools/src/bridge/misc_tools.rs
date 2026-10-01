use crate::gfxattribs::GfxAttribs;
use serde_json::{json, Value};

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn err(name: &str) -> Value {
    json!({ "error": name })
}

fn gfx(a: &[Value]) -> Value {
    let attribs = match a[0].as_str().expect("mode") {
        "set" => {
            let mut g = GfxAttribs::default();
            for pair in a[1].as_array().expect("pairs") {
                if let Err(e) = g.set(pair[0].as_str().expect("name"), &pair[1]) {
                    return err(e);
                }
            }
            g
        }
        _ => match GfxAttribs::from_dict(a[1].as_object().expect("dict")) {
            Ok(g) => g,
            Err(e) => return err(e),
        },
    };
    attribs.snapshot()
}

pub fn dispatch(fn_: &str, a: &[Value]) -> Option<Value> {
    Some(match fn_ {
        "dwg_info" => {
            let (v, r) = crate::dwginfo::dwg_info(&hex(a[0].as_str().expect("hex")));
            json!([v, r])
        }
        "version" => {
            let (ma, mi, mc, rl) = crate::version::VERSION;
            json!([[ma, mi, mc, rl], crate::version::VERSION_STRING])
        }
        "comments" => {
            let codes: Vec<i64> = a[1].as_array().expect("codes").iter().filter_map(Value::as_i64).collect();
            match crate::comments::from_stream(a[0].as_str().expect("text"), &codes) {
                Ok(tags) => Value::Array(tags.into_iter().map(|(c, v)| json!([c, v])).collect()),
                Err(e) => err(e),
            }
        }
        "revcloud_points" => {
            let verts: Vec<(f64, f64)> = a[0]
                .as_array()
                .expect("vertices")
                .iter()
                .map(|p| (p[0].as_f64().expect("x"), p[1].as_f64().expect("y")))
                .collect();
            let bulge = a[2].as_f64().unwrap_or(crate::revcloud::REQUIRED_BULGE);
            match crate::revcloud::points(&verts, a[1].as_f64().expect("seg"), bulge, a[3].as_f64().expect("sw"), a[4].as_f64().expect("ew")) {
                Ok(p) => json!(p),
                Err(e) => err(e),
            }
        }
        "gfx" => gfx(a),
        _ => return None,
    })
}
