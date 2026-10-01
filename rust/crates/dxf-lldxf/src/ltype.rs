//! `tools.complex_ltype`: line type pattern tokenizer, parser and compiler.

use crate::util::*;
use dxf_codec::pynum::{py_float_parse, py_int_parse, py_strip};
use serde_json::{json, Map, Value};

pub fn dispatch(name: &str, a: &[Value]) -> Option<R> {
    Some(match name {
        "lin_tokenizer" => {
            let (tokens, err) = tokenize(text(&a[0]).ok()?);
            match err {
                Some(e) => Err(e),
                None => Ok(Value::from(tokens)),
            }
        }
        "lin_parser" => text(&a[0]).and_then(parse),
        "lin_compiler" => text(&a[0]).and_then(compile),
        _ => return None,
    })
}

/// Python's tokenizer is a generator: the tokens before the unbalanced quote
/// are yielded first and the error follows at the end.
fn tokenize(definition: &str) -> (Vec<String>, Option<String>) {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut escape = false;
    for c in definition.chars() {
        if c == ',' && !escape {
            tokens.push(py_strip(&token).to_string());
            token.clear();
            continue;
        }
        token.push(c);
        if c == '"' {
            escape = !escape;
        }
    }
    if escape {
        return (tokens, Some("DXFValueError".to_string()));
    }
    if !token.is_empty() {
        tokens.push(py_strip(&token).to_string());
    }
    (tokens, None)
}

fn parse_tokens(definition: &str) -> Result<Vec<Value>, String> {
    let (tokens, tokenizer_error) = tokenize(definition);
    let mut bag: Vec<Value> = Vec::new();
    let mut sublist: Option<Vec<Value>> = None;
    let mut first = true;
    for token in &tokens {
        if token == "A" && first {
            bag.push(Value::from("A"));
            first = false;
            continue;
        }
        if let Some(f) = py_float_parse(token) {
            bag.push(json!(f));
            continue;
        }
        if token.starts_with('[') {
            if sublist.is_some() {
                return fail("DXFValueError");
            }
            let mut sub = Vec::new();
            if token.starts_with("[\"") {
                let chars: Vec<char> = token.chars().collect();
                let body: String = if chars.len() >= 3 { chars[2..chars.len() - 1].iter().collect() } else { String::new() };
                sub.push(Value::from("TEXT"));
                sub.push(Value::from(body));
            } else {
                sub.push(Value::from("SHAPE"));
                match py_int_parse(&token[1..]) {
                    Some(i) => sub.push(Value::from(i)),
                    None => return fail("DXFValueError"),
                }
            }
            sublist = Some(sub);
        } else {
            let Some(sub) = sublist.as_mut() else {
                return fail("AttributeError");
            };
            let stripped = token.trim_end_matches(']');
            let parts: Vec<&str> = stripped.split('=').collect();
            if parts.len() == 2 {
                sub.push(Value::from(parts[0].to_lowercase()));
                match py_float_parse(parts[1]) {
                    Some(f) => sub.push(json!(f)),
                    None => return fail("ValueError"),
                }
            } else {
                sub.push(Value::from(stripped));
            }
        }
        if token.ends_with(']') {
            match sublist.take() {
                Some(sub) => bag.push(Value::Array(sub)),
                None => return fail("DXFValueError"),
            }
        }
    }
    match tokenizer_error {
        Some(e) => Err(e),
        None => Ok(bag),
    }
}

fn parse(definition: &str) -> R {
    parse_tokens(definition).map(Value::Array)
}

fn cmd_code(cmd: &Value) -> i64 {
    match cmd.as_str() {
        Some("s") => 46,
        Some("r") | Some("u") => 50,
        Some("x") => 44,
        Some("y") => 45,
        _ => 0,
    }
}

fn complex_part(tokens: &[Value]) -> R {
    if tokens.len() < 3 {
        return fail("IndexError");
    }
    let mut commands: Vec<&Value> = tokens[3..].iter().collect();
    let mut params: Map<String, Value> = Map::new();
    let mut at = 0;
    while at < commands.len() {
        let cmd = commands[at];
        let Some(value) = commands.get(at + 1) else {
            return fail("IndexError");
        };
        params.insert(cmd_code(cmd).to_string(), (*value).clone());
        at += 2;
    }
    commands.clear();
    let tags: Vec<Value> = [46, 50, 44, 45]
        .iter()
        .map(|code| pair(*code, params.get(&code.to_string()).cloned().unwrap_or_else(|| json!(0.0))))
        .collect();
    let mut ltype_tags = Vec::new();
    let is_text = tokens[0].as_str() == Some("TEXT");
    if is_text {
        ltype_tags.push(pair(74, json!(2)));
        ltype_tags.push(pair(75, json!(0)));
    } else {
        ltype_tags.push(pair(74, json!(4)));
        ltype_tags.push(pair(75, tokens[1].clone()));
    }
    ltype_tags.push(pair(340, json!("0")));
    ltype_tags.extend(tags.iter().cloned());
    if is_text {
        ltype_tags.push(pair(9, tokens[1].clone()));
    }
    Ok(json!({
        "type": tokens[0],
        "value": tokens[1],
        "font": tokens[2],
        "tags": tags,
        "ltype_tags": ltype_tags,
    }))
}

fn compile(definition: &str) -> R {
    let mut out = Vec::new();
    for token in parse_tokens(definition)? {
        match &token {
            Value::String(_) => continue,
            Value::Number(_) => out.push(pair(49, token.clone())),
            Value::Array(sub) => out.push(complex_part(sub)?),
            _ => {}
        }
    }
    Ok(Value::Array(out))
}
