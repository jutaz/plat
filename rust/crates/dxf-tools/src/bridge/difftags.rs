use crate::difftags::{diff_tags, print_diff, round_tags, tag_from_json, tag_to_json, Tag};
use serde_json::{json, Value};

fn tags(v: &Value) -> Vec<Tag> {
    v.as_array().expect("tags").iter().map(tag_from_json).collect()
}

pub fn dispatch(fn_: &str, a: &[Value]) -> Option<Value> {
    match fn_ {
        "round_tags" => {
            let r = round_tags(&tags(&a[0]), a[1].as_u64().expect("ndigits") as usize);
            Some(Value::Array(r.iter().map(tag_to_json).collect()))
        }
        "diff_tags" | "print_diff" => {
            let (ta, tb) = (tags(&a[0]), tags(&a[1]));
            let nd = a[2].as_u64().map(|n| n as usize);
            let ops = diff_tags(&ta, &tb, nd);
            if fn_ == "print_diff" {
                return Some(json!(print_diff(&ta, &tb, &ops)));
            }
            Some(Value::Array(
                ops.iter().map(|o| json!([o.opcode.name(), o.i1, o.i2, o.j1, o.j2])).collect(),
            ))
        }
        _ => None,
    }
}
