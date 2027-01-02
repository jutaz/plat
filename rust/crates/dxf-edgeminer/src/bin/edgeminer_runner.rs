//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.
//!
//! The only fn is `em`: `args = [edge_specs, ops]` (see
//! `tests/test_rust_backend/test_edgeminer_parity.py`). Edges are addressed by
//! table index; the first failing op aborts the script and its exception name
//! is the result.

use dxf_edgeminer as em;
use dxf_edgeminer::{Deposit, Edge, EmError, LoopFinder, Payload};
use dxf_math::Vec3;
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;

type R = Result<Value, &'static str>;

fn err(e: EmError) -> &'static str {
    e.name()
}

fn cmp_f(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

fn cmp_v(a: &[f64; 3], b: &[f64; 3]) -> Ordering {
    cmp_f(a[0], b[0]).then(cmp_f(a[1], b[1])).then(cmp_f(a[2], b[2]))
}

fn xyz(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn parse_f64(v: &Value) -> Result<f64, &'static str> {
    if let Some(n) = v.as_f64() { return Ok(n); }
    if let Some(s) = v.as_str() {
        match s {
            "nan" => return Ok(f64::NAN),
            "inf" => return Ok(f64::INFINITY),
            "-inf" => return Ok(f64::NEG_INFINITY),
            _ => {}
        }
    }
    Err("TypeError")
}
fn vec3(v: &Value) -> Result<Vec3, &'static str> {
    let Some(arr) = v.as_array() else { return Err("TypeError") };
    let mut f = Vec::with_capacity(arr.len());
    for x in arr {
        f.push(parse_f64(x)?);
    }
    em::vec3_from_seq(&f).map_err(err)
}

fn tol(v: &Value) -> f64 {
    parse_f64(v).unwrap_or(em::GAP_TOL)
}

fn timeout(v: &Value) -> f64 {
    v.as_f64().unwrap_or(em::TIMEOUT)
}

type Enc = Vec<(usize, bool)>;

fn flip(chain: &Enc) -> Enc {
    chain.iter().rev().map(|(i, r)| (*i, !*r)).collect()
}

fn canon(chain: Enc, closed: bool) -> Enc {
    let mut best: Option<Enc> = None;
    for v in [chain.clone(), flip(&chain)] {
        let rots = if closed && !v.is_empty() { v.len() } else { 1 };
        for k in 0..rots {
            let mut cand = v.clone();
            cand.rotate_left(k);
            if best.as_ref().map_or(true, |b| cand < *b) {
                best = Some(cand);
            }
        }
    }
    best.unwrap_or_default()
}

fn enc_json(c: &Enc) -> Value {
    Value::Array(c.iter().map(|(i, r)| json!([i, r])).collect())
}

struct Session {
    table: Vec<Edge>,
    idx: HashMap<usize, usize>,
    deposits: Vec<Deposit>,
    finders: Vec<(usize, LoopFinder)>,
}

impl Session {
    fn new(spec: &Value) -> Result<Session, &'static str> {
        let mut s = Session { table: vec![], idx: HashMap::new(), deposits: vec![], finders: vec![] };
        for item in spec.as_array().expect("spec") {
            let start = vec3(&item[0])?;
            let end = vec3(&item[1])?;
            let length = item[2].as_f64().unwrap_or(-1.0);
            let payload = match item[3].as_str() {
                Some(p) => Payload::Str(p.to_string()),
                None => Payload::None,
            };
            s.add(em::make_edge(start, end, length, payload));
        }
        Ok(s)
    }

    fn add(&mut self, e: Edge) -> usize {
        self.idx.entry(e.id).or_insert(self.table.len());
        self.table.push(e);
        self.table.len() - 1
    }

    fn edge(&self, v: &Value) -> Result<Edge, &'static str> {
        let Some(i) = v.as_u64() else { return Err("TypeError") };
        self.table.get(i as usize).cloned().ok_or("IndexError")
    }

    fn opt_edge(&self, v: &Value) -> Result<Option<Edge>, &'static str> {
        if v.is_null() {
            Ok(None)
        } else {
            self.edge(v).map(Some)
        }
    }

    fn refs(&self, v: &Value) -> Result<Vec<Edge>, &'static str> {
        v.as_array().expect("refs").iter().map(|x| self.edge(x)).collect()
    }

    fn chains(&self, v: &Value) -> Result<Vec<Vec<Edge>>, &'static str> {
        v.as_array().expect("chains").iter().map(|x| self.refs(x)).collect()
    }

    fn pos(&self, e: &Edge) -> usize {
        self.idx[&e.id]
    }

    fn enc(&self, e: &Edge) -> (usize, bool) {
        (self.pos(e), e.is_reverse)
    }

    fn encs(&self, es: &[Edge]) -> Enc {
        es.iter().map(|e| self.enc(e)).collect()
    }

    fn encs_json(&self, es: &[Edge]) -> Value {
        enc_json(&self.encs(es))
    }

    fn chains_json(&self, cs: &[Vec<Edge>]) -> Value {
        Value::Array(cs.iter().map(|c| self.encs_json(c)).collect())
    }

    fn dep(&self, v: &Value) -> &Deposit {
        &self.deposits[v.as_u64().expect("deposit") as usize]
    }

    fn flatten_json(&self, v: &Value, out: &mut Vec<Edge>) -> Result<(), &'static str> {
        match v {
            Value::Array(a) => {
                for x in a {
                    self.flatten_json(x, out)?;
                }
                Ok(())
            }
            _ => {
                em::flatten_edge(&self.edge(v)?, out);
                Ok(())
            }
        }
    }

    fn type_check(&self, v: &Value) -> Result<Vec<Edge>, &'static str> {
        self.refs(v)
    }

    fn run(&mut self, op: &Value) -> R {
        let op = op.as_array().expect("op");
        let name = op[0].as_str().expect("name");
        let a = &op[1..];
        match name {
            "edge" => {
                let e = self.edge(&a[0])?;
                Ok(json!([self.pos(&e), e.is_reverse, xyz(e.start), xyz(e.end), e.length]))
            }
            "reversed" => {
                let e = self.edge(&a[0])?.reversed();
                Ok(json!(self.add(e)))
            }
            "eq" => Ok(json!(self.edge(&a[0])?.id == self.edge(&a[1])?.id)),
            "repr" => Ok(json!(self.edge(&a[0])?.repr())),
            "isclose" => {
                let (p, q) = (vec3(&a[0])?, vec3(&a[1])?);
                Ok(json!(em::isclose(p, q, tol(&a[2]))))
            }
            "is_forward_connected" => {
                let (x, y) = (self.edge(&a[0])?, self.edge(&a[1])?);
                Ok(json!(em::is_forward_connected(&x, &y, tol(&a[2]))))
            }
            "is_chain" => Ok(json!(em::is_chain(&self.refs(&a[0])?, tol(&a[1])))),
            "is_loop" => Ok(json!(em::is_loop(&self.refs(&a[0])?, tol(&a[1])).map_err(err)?)),
            "length" => Ok(json!(em::length(&self.refs(&a[0])?))),
            "shortest_chain" => Ok(self.encs_json(&em::shortest_chain(&self.chains(&a[0])?))),
            "longest_chain" => Ok(self.encs_json(&em::longest_chain(&self.chains(&a[0])?))),
            "reverse_chain" => Ok(self.encs_json(&em::reverse_chain(&self.refs(&a[0])?))),
            "find_sequential_chain" => {
                let edges = self.type_check(&a[0])?;
                Ok(self.encs_json(&em::find_sequential_chain(&edges, tol(&a[1]))))
            }
            "find_all_sequential_chains" => {
                let edges = self.type_check(&a[0])?;
                Ok(self.chains_json(&em::find_all_sequential_chains(&edges, tol(&a[1]))))
            }
            "unique_chains" => Ok(self.chains_json(&em::unique_chains(&self.chains(&a[0])?))),
            "subtract_edges" => {
                Ok(self.encs_json(&em::subtract_edges(&self.refs(&a[0])?, &self.refs(&a[1])?)))
            }
            "loop_key" => {
                let key = em::loop_key(&self.refs(&a[0])?, a[1].as_bool().unwrap()).map_err(err)?;
                Ok(json!(key.iter().map(|i| self.idx[i]).collect::<Vec<_>>()))
            }
            "sort_edges_to_base" => {
                let edges = self.refs(&a[0])?;
                let base = self.edge(&a[1])?;
                let r = em::sort_edges_to_base(&edges, &base, tol(&a[2])).map_err(err)?;
                Ok(self.encs_json(&r))
            }
            "wrap" => {
                let w = em::wrap_simple_chain(&self.refs(&a[0])?, tol(&a[1])).map_err(err)?;
                Ok(json!(self.add(w)))
            }
            "unwrap" => Ok(self.encs_json(&em::unwrap_simple_chain(&self.edge(&a[0])?))),
            "is_wrapped" => Ok(json!(em::is_wrapped_chain(&self.edge(&a[0])?))),
            "wrapped_edges" => match self.edge(&a[0])?.payload {
                Payload::Wrapper(w) => Ok(self.encs_json(&w)),
                _ => Err("AttributeError"),
            },
            "flatten" => {
                let mut out = vec![];
                self.flatten_json(&a[0], &mut out)?;
                Ok(self.encs_json(&out))
            }
            "fcv" | "fcv_points" => {
                let pts: Vec<Vec3> = a[0]
                    .as_array()
                    .expect("points")
                    .iter()
                    .map(vec3)
                    .collect::<Result<_, _>>()?;
                let r = em::filter_close_vertices(&pts, a[1].as_f64().unwrap()).map_err(err)?;
                if name == "fcv" {
                    return Ok(json!(r.len()));
                }
                let mut v: Vec<[f64; 3]> = r.into_iter().map(xyz).collect();
                v.sort_by(cmp_v);
                Ok(json!(v))
            }
            "count_checker" => {
                let n = a[0].as_i64().unwrap();
                Ok(json!(self.refs(&a[1])?.len() as i64 >= n))
            }
            "id_gen" => {
                let start = a[0].as_i64().unwrap();
                Ok(json!((1..=a[1].as_i64().unwrap()).map(|k| start + k).collect::<Vec<_>>()))
            }
            "deposit" => {
                let edges = self.type_check(&a[0])?;
                let d = Deposit::new(edges, tol(&a[1])).map_err(err)?;
                self.deposits.push(d);
                Ok(json!(self.deposits.len() - 1))
            }
            "d_edges" => Ok(self.encs_json(self.dep(&a[0]).edges())),
            "d_set_gap_tol" => {
                self.deposits[a[0].as_u64().unwrap() as usize].gap_tol = a[1].as_f64().unwrap();
                Ok(Value::Null)
            }
            "d_degree" => Ok(json!(self.dep(&a[0]).degree(vec3(&a[1])?).map_err(err)?)),
            "d_degrees" => {
                let d = self.dep(&a[0]);
                let mut out = vec![];
                for v in a[1].as_array().expect("vertices") {
                    out.push(d.degree(vec3(v)?).map_err(err)?);
                }
                Ok(json!(out))
            }
            "d_degree_counter" => {
                let c = self.dep(&a[0]).degree_counter().map_err(err)?;
                Ok(json!(c.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()))
            }
            "d_max_degree" => Ok(json!(self.dep(&a[0]).max_degree().map_err(err)?)),
            "d_unique_vertices_count" => Ok(json!(self.dep(&a[0]).unique_vertices().map_err(err)?.len())),
            "d_unique_vertices" => {
                let mut v: Vec<[f64; 3]> = self.dep(&a[0]).unique_vertices().map_err(err)?.into_iter().map(xyz).collect();
                v.sort_by(cmp_v);
                Ok(json!(v))
            }
            "d_linked" => {
                let d = self.dep(&a[0]);
                let radius = a[2].as_f64().unwrap_or(-1.0);
                let es: Vec<Edge> = d.edges_linked_to(vec3(&a[1])?, radius).map_err(err)?.into_iter().cloned().collect();
                Ok(self.encs_json(&es))
            }
            "d_nearest" => {
                let d = self.dep(&a[0]);
                Ok(match d.find_nearest_edge(vec3(&a[1])?).map_err(err)? {
                    Some(e) => json!([self.pos(e), e.is_reverse]),
                    None => Value::Null,
                })
            }
            "d_network" => {
                let net = self.dep(&a[0]).find_network(&self.edge(&a[1])?).map_err(err)?;
                let mut v: Vec<usize> = net.iter().map(|i| *self.idx.get(i).unwrap()).collect();
                v.sort_unstable();
                Ok(json!(v))
            }
            "d_all_networks" => {
                let mut nets: Vec<Vec<usize>> = self
                    .dep(&a[0])
                    .find_all_networks().map_err(err)?
                    .iter()
                    .map(|n| {
                        let mut v: Vec<usize> = n.iter().map(|i| *self.idx.get(i).unwrap()).collect();
                        v.sort_unstable();
                        v
                    })
                    .collect();
                nets.sort_by(|x, y| x.len().cmp(&y.len()).then(x.cmp(y)));
                Ok(json!(nets))
            }
            "d_leafs" => {
                let es: Vec<Edge> = self.dep(&a[0]).find_leafs().map_err(err)?.into_iter().cloned().collect();
                Ok(self.encs_json(&es))
            }
            "find_simple_chain" => {
                let c = em::find_simple_chain(self.dep(&a[0]), &self.edge(&a[1])?).map_err(err)?;
                Ok(self.encs_json(&c))
            }
            "find_all_simple_chains" => {
                let d = self.dep(&a[0]);
                let gap = d.gap_tol;
                let mut out: Vec<Enc> = em::find_all_simple_chains(d).map_err(err)?
                    .iter()
                    .map(|c| {
                        let closed = c.len() > 1 && em::isclose(c[c.len() - 1].end, c[0].start, gap);
                        canon(self.encs(c), closed)
                    })
                    .collect();
                out.sort();
                Ok(Value::Array(out.iter().map(enc_json).collect()))
            }
            "find_loop" => {
                let d = self.dep(&a[0]);
                let r = em::find_loop(d, timeout(&a[1])).map_err(err)?;
                if r.is_empty() {
                    return Ok(json!([false, Value::Null]));
                }
                Ok(json!([true, em::is_loop(&r, d.gap_tol).map_err(err)?]))
            }
            "find_loop_canon" => {
                let d = self.dep(&a[0]);
                let r = em::find_loop(d, em::TIMEOUT).map_err(err)?;
                assert!(em::find_all_loops(d, em::TIMEOUT).map_err(err)?.len() <= 1);
                Ok(enc_json(&canon(self.encs(&r), true)))
            }
            "find_all_loops" => {
                let r = em::find_all_loops(self.dep(&a[0]), timeout(&a[1])).map_err(err)?;
                let mut out: Vec<Enc> = r.iter().map(|c| canon(self.encs(c), true)).collect();
                out.sort();
                Ok(Value::Array(out.iter().map(enc_json).collect()))
            }
            "find_all_open_chains" => {
                let r = em::find_all_open_chains(self.dep(&a[0]), timeout(&a[1])).map_err(err)?;
                let mut out: Vec<Enc> = r.iter().map(|c| canon(self.encs(c), false)).collect();
                out.sort_by(|x, y| x.len().cmp(&y.len()).then(x.cmp(y)));
                Ok(Value::Array(out.iter().map(enc_json).collect()))
            }
            "find_loop_by_edge" => {
                let r = em::find_loop_by_edge(self.dep(&a[0]), &self.edge(&a[1])?, a[2].as_bool().unwrap())
                    .map_err(err)?;
                Ok(self.encs_json(&r))
            }
            "fce_count" | "fce_geom" => {
                let abs_tol = a[1].as_f64().unwrap_or(em::ABS_TOL);
                let eq = em::line_checker(abs_tol);
                let r = em::filter_coincident_edges(self.dep(&a[0]), &eq).map_err(err)?;
                if name == "fce_count" {
                    return Ok(json!(r.len()));
                }
                let mut v: Vec<[[f64; 3]; 2]> = r
                    .iter()
                    .map(|e| {
                        let mut p = [xyz(e.start), xyz(e.end)];
                        p.sort_by(cmp_v);
                        p
                    })
                    .collect();
                v.sort_by(|x, y| cmp_v(&x[0], &y[0]).then(cmp_v(&x[1], &y[1])));
                Ok(json!(v))
            }
            "lf_new" => {
                let di = a[0].as_u64().unwrap() as usize;
                let f = LoopFinder::new(&self.deposits[di], timeout(&a[1])).map_err(err)?;
                self.finders.push((di, f));
                Ok(json!(self.finders.len() - 1))
            }
            "lf_search" => {
                let start = self.edge(&a[1])?;
                let fi = a[0].as_u64().unwrap() as usize;
                let (di, f) = &mut self.finders[fi];
                f.search(&self.deposits[*di], &start, a[2].as_bool().unwrap()).map_err(err)?;
                Ok(Value::Null)
            }
            "lf_any" => {
                let start = self.opt_edge(&a[1])?;
                let fi = a[0].as_u64().unwrap() as usize;
                let (di, f) = &mut self.finders[fi];
                let r = f.find_any_loop(&self.deposits[*di], start.as_ref()).map_err(err)?;
                if r.is_empty() {
                    return Ok(json!([false, Value::Null, Value::Null]));
                }
                let lp = em::is_loop(&r, em::GAP_TOL).map_err(err)?;
                Ok(json!([true, lp, [self.pos(&r[0]), r[0].is_reverse]]))
            }
            "lf_len" => Ok(json!(self.finders[a[0].as_u64().unwrap() as usize].1.len())),
            "lf_solutions" => {
                let f = &self.finders[a[0].as_u64().unwrap() as usize].1;
                let mut out: Vec<Enc> = f.solutions().map(|c| canon(self.encs(c), true)).collect();
                out.sort();
                Ok(Value::Array(out.iter().map(enc_json).collect()))
            }
            other => panic!("unknown op {other}"),
        }
    }
}

fn run_script(spec: &Value, ops: &Value) -> Value {
    let mut s = match Session::new(spec) {
        Ok(s) => s,
        Err(e) => return json!({"error": e}),
    };
    let mut out = vec![];
    for op in ops.as_array().expect("ops") {
        match s.run(op) {
            Ok(v) => out.push(v),
            Err(e) => return json!({"error": e}),
        }
    }
    Value::Array(out)
}

fn run(c: &Value) -> Value {
    let fn_ = c["fn"].as_str().expect("fn");
    let a = c["args"].as_array().expect("args");
    match fn_ {
        "em" => run_script(&a[0], &a[1]),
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
