//! Fixture runner for the `DXFGraphic` API (`dxf_entity::gfx_api`): scripted
//! sessions over named entities, class predicates and the matrices of the
//! basic transformation interface.
//!
//! Usage: gfx_api_runner <input.json> <output.json>

use dxf_codec::text::{compile_text, items_from_json};
use dxf_codec::xtags::XTags;
use dxf_entity::copy::{copy_entity, CopySettings};
use dxf_entity::entity::{Entity, EntityDef};
use dxf_entity::gfx_api::{self, EntityClass};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;

fn str_of<'a>(step: &'a Value, key: &str) -> &'a str {
    step.get(key).and_then(Value::as_str).expect(key)
}

fn vec_json(v: dxf_math::Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn load_entity(def: &EntityDef, text: Option<&str>) -> Result<Entity, String> {
    let structure = match text {
        Some(text) => {
            let items = compile_text(text).map_err(|e| e.to_string())?;
            XTags::split(items).map_err(|e| e.to_string())?
        }
        None => XTags::empty(),
    };
    Ok(Entity::load(&def.dxftype, def.schema.clone(), &def.mapping, &structure))
}

fn run_step(entities: &mut HashMap<String, Entity>, step: &Value) -> Result<Value, String> {
    let op = str_of(step, "op");
    let name = step.get("e").and_then(Value::as_str).unwrap_or("main").to_string();
    if op == "copy" {
        let clone = copy_entity(entities.get(&name).expect("entity"), &CopySettings::default())?;
        entities.insert(str_of(step, "into").to_string(), clone);
        return Ok(Value::Null);
    }
    let entity = entities.get_mut(&name).expect("entity");
    match op {
        "attr" => entity.ns_attr(str_of(step, "key")),
        "set" => entity.ns_set(str_of(step, "key"), step.get("value").cloned().unwrap_or(Value::Null)).map(|_| Value::Null),
        "has" => Ok(json!(entity.ns.hasattr(str_of(step, "key")))),
        "rgb_get" => gfx_api::rgb(entity).map(|v| json!(v)),
        "rgb_set" => {
            // `{"rgb": [r, g, b]}` encodes a `colors.RGB` named tuple.
            let value = step.get("value").unwrap_or(&Value::Null);
            gfx_api::set_rgb(entity, value.get("rgb").unwrap_or(value)).map(|_| Value::Null)
        }
        "rgb_del" => gfx_api::del_rgb(entity).map(|_| Value::Null),
        "transparency_get" => gfx_api::transparency(entity).map(|v| json!(v)),
        "transparency_set" => gfx_api::set_transparency(entity, step.get("value").unwrap_or(&Value::Null)).map(|_| Value::Null),
        "by_layer" => gfx_api::is_transparency_by_layer(entity).map(|v| json!(v)),
        "by_block" => gfx_api::is_transparency_by_block(entity).map(|v| json!(v)),
        "graphic_properties" => gfx_api::graphic_properties(entity),
        "ocs" => gfx_api::ocs(entity).map(|o| json!([vec_json(o.ux()), vec_json(o.uy()), vec_json(o.uz())])),
        "set_reactors" => {
            let handles = step["handles"].as_array().expect("handles").iter().filter_map(|h| h.as_str().map(String::from)).collect();
            entity.set_reactors(handles).map(|_| Value::Null)
        }
        "get_reactors" => entity.get_reactors().map(|h| json!(h)),
        "set_xdata" => entity.set_xdata(str_of(step, "appid"), &step["tags"]).map(|_| Value::Null),
        "get_xdata" => entity.get_xdata(str_of(step, "appid")).map(Value::Array),
        "unlink_no_doc" => gfx_api::unlink_from_layout_without_doc(entity).map(|_| Value::Null),
        "destroy" => {
            entity.destroy();
            Ok(Value::Null)
        }
        "recover" => {
            let items = items_from_json(&step["tags"]).map_err(|e| e.to_string())?;
            let rest = gfx_api::recover_graphic_attributes(&items, &mut entity.ns)?;
            Ok(Value::Array(rest.iter().map(|t| t.to_json()).collect()))
        }
        _ => Err(format!("unknown gfx op: {op}")),
    }
}

fn run_session(case: &Value) -> Value {
    let def = match EntityDef::from_case(case) {
        Ok(d) => d,
        Err(e) => return json!({"error": e}),
    };
    let entity = match load_entity(&def, case.get("text").and_then(Value::as_str)) {
        Ok(e) => e,
        Err(e) => return json!({"error": e}),
    };
    let mut entities = HashMap::new();
    let mut entity = entity;
    if let Some(attrs) = case.get("dxfattribs").and_then(Value::as_object) {
        for (key, value) in attrs {
            if let Err(e) = entity.ns_set(key, value.clone()) {
                return json!({"error": e});
            }
        }
    }
    entities.insert("main".to_string(), entity);
    let steps = case["steps"].as_array().expect("steps");
    Value::Array(
        steps
            .iter()
            .map(|s| match run_step(&mut entities, s) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            })
            .collect(),
    )
}

fn run_class(case: &Value) -> Value {
    let class = match str_of(case, "class") {
        "graphic" => EntityClass::Graphic,
        "object" => EntityClass::Object,
        _ => {
            let text = str_of(case, "text");
            match compile_text(text).map_err(|e| e.to_string()).and_then(|i| XTags::split(i).map_err(|e| e.to_string())) {
                Ok(x) => EntityClass::TagStorage(x),
                Err(e) => return json!({"error": e}),
            }
        }
    };
    json!({"graphic": gfx_api::is_graphic_entity(&class), "object": gfx_api::is_dxf_object(&class)})
}

/// `DXFTagStorage` views: dxftype/handle/owner, base class head, predicates,
/// `graphic_properties()` (AcDbEntity group codes via the oracle mapping),
/// virtual entity count and the verbatim export (R2000+, no appdata).
fn run_storage(case: &Value) -> Value {
    use dxf_codec::tag::TagValue;
    use dxf_codec::text::CompiledItem;
    let xtags = match case.get("text").and_then(Value::as_str) {
        Some(text) => match compile_text(text).map_err(|e| e.to_string()).and_then(|i| XTags::split(i).map_err(|e| e.to_string())) {
            Ok(x) => x,
            Err(e) => return json!({"error": e}),
        },
        None => XTags::empty(),
    };
    let class = EntityClass::TagStorage(xtags.clone());
    let base = xtags.subclasses.first().cloned().unwrap_or_default();
    let str_tag = |code: i32| -> Value {
        base.iter()
            .find_map(|i| match i {
                CompiledItem::Tag(t) if t.code == code => Some(t.value.to_json()),
                _ => None,
            })
            .unwrap_or(Value::Null)
    };
    let mapping = case.get("mapping").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut props = serde_json::Map::new();
    let mut has_proxy = false;
    for sub in &xtags.subclasses {
        let is_acdb_entity =
            matches!(sub.first(), Some(CompiledItem::Tag(t)) if matches!(&t.value, TagValue::Str(s) if s == "AcDbEntity"));
        if !is_acdb_entity {
            continue;
        }
        for item in sub {
            if let CompiledItem::Tag(t) = item {
                if let Some(name) = mapping.get(&t.code.to_string()).and_then(Value::as_str) {
                    props.insert(name.to_string(), t.value.to_json());
                }
            }
            if matches!(item, CompiledItem::Binary(b) if b.code == 310) {
                has_proxy = true;
            }
        }
        break;
    }
    // `TagCollector.write_tag` expands vertices through `dxftags()`.
    let flat = |items: &[CompiledItem]| -> Vec<Value> {
        let mut out = vec![];
        for item in items {
            match item {
                CompiledItem::Vertex(v) => {
                    for (k, c) in v.coords.iter().enumerate() {
                        out.push(json!(["tag", v.code + 10 * k as i32, c]));
                    }
                }
                other => out.push(other.to_json()),
            }
        }
        out
    };
    let mut export: Vec<Value> = vec![];
    if !xtags.subclasses.is_empty() {
        export.push(json!(["tag", 0, str_tag(0)]));
        export.push(json!(["tag", 5, str_tag(5)]));
        let owner = str_tag(330);
        export.push(json!(["tag", 330, if owner.is_null() { json!("0") } else { owner }]));
        for sub in xtags.subclasses.iter().skip(1) {
            export.extend(flat(sub));
        }
        for sub in xtags.embedded.iter().flatten() {
            export.extend(flat(sub));
        }
    }
    json!({
        "dxftype": str_tag(0),
        "handle": str_tag(5),
        "owner": str_tag(330),
        "base0": base.first().map(CompiledItem::to_json),
        "base1": base.get(1).map(CompiledItem::to_json),
        "graphic": gfx_api::is_graphic_entity(&class),
        "object": gfx_api::is_dxf_object(&class),
        "graphic_properties": Value::Object(props),
        "virtual": if has_proxy { json!({"error": "Unsupported"}) } else { json!(0) },
        "export": export,
    })
}

fn run_matrix(case: &Value) -> Value {
    let args: Vec<f64> = case["args"].as_array().expect("args").iter().filter_map(Value::as_f64).collect();
    match gfx_api::transform_matrix(str_of(case, "op"), &args) {
        Ok(m) => json!(m.as_array()),
        Err(e) => json!({"error": e}),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: gfx_api_runner <input.json> <output.json>");
        std::process::exit(2);
    }
    let input = fs::read_to_string(&args[1]).expect("read input");
    let doc: Value = serde_json::from_str(&input).expect("parse input");
    let cases = doc.get("cases").and_then(Value::as_array).cloned().unwrap_or_default();
    let results: Vec<Value> = cases
        .iter()
        .map(|case| {
            let value = match str_of(case, "ty") {
                "session" => run_session(case),
                "class" => run_class(case),
                "storage" => run_storage(case),
                "matrix" => run_matrix(case),
                other => json!({"error": format!("unknown ty {other}")}),
            };
            json!({"id": case["id"], "value": value})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).expect("serialize")).expect("write");
}
