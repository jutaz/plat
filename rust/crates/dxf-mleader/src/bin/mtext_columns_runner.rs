//! Fixture runner for MTEXT columns (upstream test_247 / test_248).
//!
//! Case kinds: `embedded` (R2018 embedded object), `xdata` (ACAD XDATA),
//! `linked` (new MTEXT with setup_columns and a list of ops). The result is
//! a state dump or `{"error": <PythonExcName>}`.
//!
//! Usage: mtext_columns_runner <input.json> <output.json>

use dxf_math::Matrix44;
use dxf_mleader::mtext_columns::{vec3, Cols, Mt, Res, Tag};
use serde_json::{json, Value};
use std::fs;

fn f(v: &Value) -> Res<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

fn tags(v: &Value) -> Res<Vec<Tag>> {
    v.as_array()
        .ok_or("TypeError")?
        .iter()
        .map(|t| Ok((t[0].as_i64().ok_or("TypeError")?, t[1].clone())))
        .collect()
}

fn run_embedded(case: &Value) -> Res<Value> {
    let mut mt = Mt::fresh();
    if let Some(r) = case["rotation"].as_f64() {
        mt.rotation = Some(r);
    }
    mt.load_embedded(&tags(&case["tags"])?)?;
    let mut out = mt.dump();
    out["export"] = json!(mt.export_embedded()?);
    Ok(out)
}

fn run_xdata(case: &Value) -> Res<Value> {
    let acad = if case["acad"].is_null() { None } else { Some(tags(&case["acad"])?) };
    let mut mt = Mt::fresh();
    mt.cols = dxf_mleader::mtext_columns::load_columns_from_xdata(acad.as_deref())?;
    let mut out = mt.dump();
    if mt.cols.is_some() {
        out["xdata"] = json!(mt.set_column_xdata()?);
    }
    Ok(out)
}

fn matrix(v: &Value) -> Res<Matrix44> {
    let values: Vec<f64> = v.as_array().ok_or("TypeError")?.iter().map(f).collect::<Res<_>>()?;
    Matrix44::from_slice(&values).map_err(|_| "ValueError".to_string())
}

fn run_linked(case: &Value) -> Res<Value> {
    let mut cols = Cols::new();
    cols.count = case["count"].as_i64().ok_or("TypeError")?;
    cols.width = f(&case["width"])?;
    cols.gutter = f(&case["gutter"])?;
    cols.defined_height = f(&case["defined_height"])?;
    let mut mt = Mt::new();
    if !case["insert"].is_null() {
        mt.insert = Some(vec3(&case["insert"])?);
    }
    mt.setup_columns(cols, case["linked"].as_bool().unwrap_or(true))?;
    let mut log: Vec<Value> = vec![];
    for op in case["ops"].as_array().cloned().unwrap_or_default() {
        match op["op"].as_str().ok_or("TypeError")? {
            "transform" => mt.transform(&matrix(&op["m"])?)?,
            "style" => mt.style = Some(op["value"].as_str().ok_or("TypeError")?.to_string()),
            "sync" => mt.sync_common_attribs(),
            "texts" => {
                mt.text = op["main"].as_str().ok_or("TypeError")?.to_string();
                for (col, t) in mt.linked.iter_mut().zip(op["cols"].as_array().ok_or("TypeError")?) {
                    col.text = t.as_str().ok_or("TypeError")?.to_string();
                }
            }
            "handles" => {
                for (col, h) in mt.linked.iter_mut().zip(op["values"].as_array().ok_or("TypeError")?) {
                    col.handle = Some(h.as_str().ok_or("TypeError")?.to_string());
                }
            }
            "preprocess" => log.push(json!(mt.preprocess_export(op["version"].as_str().ok_or("TypeError")?))),
            "destroy_col" => mt.linked[op["index"].as_u64().ok_or("TypeError")? as usize].alive = false,
            "set_count" => mt.cols.as_mut().ok_or("AttributeError")?.count = op["value"].as_i64().ok_or("TypeError")?,
            "raw" => log.push(json!(mt.all_raw())),
            "plain" => log.push(mt.all_plain(op["split"].as_bool().unwrap_or(false))),
            "xdata" => log.push(json!(mt.set_column_xdata()?)),
            "copy" => log.push(mt.clone().dump()),
            other => return Err(format!("unknown op {other}")),
        }
    }
    let mut out = mt.dump();
    out["log"] = json!(log);
    Ok(out)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input: Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("input")).expect("json");
    let results: Vec<Value> = input["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| {
            let outcome = match case["kind"].as_str() {
                Some("embedded") => run_embedded(case),
                Some("xdata") => run_xdata(case),
                Some("linked") => run_linked(case),
                Some("doc") => dxf_mleader::mtext_doc::run_case(case),
                other => Err(format!("unknown kind {other:?}")),
            };
            json!({"id": case["id"], "value": outcome.unwrap_or_else(|e| json!({"error": e}))})
        })
        .collect();
    fs::write(&args[2], serde_json::to_string(&json!({"results": results})).unwrap()).expect("output");
}
