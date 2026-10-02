//! Fixture runner. Cases: `{"id", "fn", "args": [...]}`; errors are `{"error": <PythonExcName>}`.

use dxf_addons::genetic::{self, Dna, HallOfFame, Kind, Mate, Mutate, Optimizer, Selection, Selector};
use dxf_addons::binpacking::{self, Bin, BinRef, Item, ItemRef, Packer, Pick, Rot};
use dxf_addons::hpgl2;
use dxf_addons::pycsg::{self, BspNode, CsgOp, Plane, Polygon, Side};
use dxf_math::Vec3;
use std::cell::RefCell;
use std::rc::Rc;
use dxf_addons::pyerr::{py_sum, PyErr, PyResult};
use dxf_addons::pyrand::Rand;
use dxf_addons::layout::{self, Layout, Margins, Page, Settings};
use serde_json::{json, Value};
use std::fs;

fn num(v: &Value) -> f64 {
    match v.as_str() {
        Some("inf") => f64::INFINITY,
        Some("-inf") => f64::NEG_INFINITY,
        Some("nan") => f64::NAN,
        _ => v.as_f64().expect("number"),
    }
}

fn bytes(v: &Value) -> Vec<u8> {
    v.as_array().expect("bytes").iter().map(|b| b.as_u64().expect("byte") as u8).collect()
}

fn pe(c: &Value, name: &str) -> Value {
    let a = c["args"].as_array().expect("args");
    let int = |i: usize| a[i].as_i64().expect("int");
    match name {
        "pe_encode" => match hpgl2::pe_encode(num(&a[0]), int(1), int(2)) {
            Ok(b) => json!(b),
            Err(e) => json!({"error": e.name()}),
        },
        "pe_decode" => match hpgl2::pe_decode(&bytes(&a[0]), int(1), int(2), int(3)) {
            Ok((v, i)) => json!([v, i]),
            Err(e) => json!({"error": e.name()}),
        },
        _ => json!(hpgl2::fractional_bits(num(&a[0]))),
    }
}

fn page_of(v: &Value) -> Page {
    let m = v[3].as_array().expect("margins");
    Page {
        width: num(&v[0]),
        height: num(&v[1]),
        units: v[2].as_i64().expect("units"),
        margins: Margins { top: num(&m[0]), right: num(&m[1]), bottom: num(&m[2]), left: num(&m[3]) },
        max_width: num(&v[4]),
        max_height: num(&v[5]),
    }
}

fn page_json(p: &Page) -> Value {
    let m = p.margins;
    json!([p.width, p.height, p.units, [m.top, m.right, m.bottom, m.left], p.max_width, p.max_height])
}

fn settings_of(v: &Value) -> Result<Settings, layout::LayoutError> {
    Settings::new(
        v[0].as_i64().expect("rotation"),
        v[1].as_bool().expect("fit"),
        num(&v[2]),
        v[3].as_i64().expect("align"),
        num(&v[4]),
    )
}

fn pair(v: &Value) -> (f64, f64) {
    (num(&v[0]), num(&v[1]))
}

fn layout_case(c: &Value, name: &str) -> Value {
    let a = c["args"].as_array().expect("args");
    let lerr = |e: layout::LayoutError| json!({"error": e.name()});
    match name {
        "page_props" => {
            let p = page_of(&a[0]);
            let m = p.margins_in_mm();
            let (bl, tr) = p.get_margin_rect(true);
            let (bl2, tr2) = p.get_margin_rect(false);
            let (mut lc, mut pt) = (p, p);
            lc.to_landscape();
            pt.to_portrait();
            json!([
                p.width_in_mm(), p.height_in_mm(), p.max_width_in_mm(), p.max_height_in_mm(),
                [m.top, m.right, m.bottom, m.left], p.is_landscape(), p.is_portrait(),
                [[bl.0, bl.1], [tr.0, tr.1]], [[bl2.0, bl2.1], [tr2.0, tr2.1]],
                [lc.width, lc.height], [pt.width, pt.height]
            ])
        }
        "final_page_size" => match settings_of(&a[2]) {
            Err(e) => lerr(e),
            Ok(s) => page_json(&layout::final_page_size(pair(&a[0]), &page_of(&a[1]), &s)),
        },
        "fit_to_page" => json!(layout::fit_to_page(pair(&a[0]), &page_of(&a[1]))),
        "limit_page_size" => {
            let (w, h) = layout::limit_page_size(num(&a[0]), num(&a[1]), num(&a[2]), num(&a[3]));
            json!([w, h])
        }
        "settings" => match Settings::new(a[0].as_i64().expect("rot"), true, 1.0, 5, 1e6) {
            Ok(_) => json!(true),
            Err(e) => lerr(e),
        },
        "page_output_scale_factor" => match settings_of(&a[0]) {
            Err(e) => lerr(e),
            Ok(s) => json!(s.page_output_scale_factor(&page_of(&a[1]))),
        },
        _ => {
            let lay = Layout::new((pair(&a[0][0]), pair(&a[0][1])), a[1].as_bool().expect("flip"));
            let pg = page_of(&a[2]);
            let top = a[4].as_bool().expect("top");
            let st = match settings_of(&a[3]) {
                Ok(s) => s,
                Err(e) => return lerr(e),
            };
            if name == "layout_full" {
                match lay.get_final_page(&pg, &st).and_then(|f| lay.get_placement_matrix(&f, &st, top).map(|m| (f, m))) {
                    Ok((f, m)) => json!([page_json(&f), m.as_array()]),
                    Err(e) => lerr(e),
                }
            } else {
                match lay.get_placement_matrix(&pg, &st, top) {
                    Ok(m) => json!(m.as_array()),
                    Err(e) => lerr(e),
                }
            }
        }
    }
}

fn bspline_case(c: &Value) -> Value {
    use dxf_math::bspline::BSpline;
    use dxf_math::Vec3;
    let a = c["args"].as_array().expect("args");
    let floats = |v: &Value| -> Option<Vec<f64>> {
        v.as_array().map(|x| x.iter().map(num).collect())
    };
    let cps: Vec<Vec3> = a[0]
        .as_array()
        .expect("cps")
        .iter()
        .map(|p| Vec3::from_xyz(num(&p[0]), num(&p[1]), num(&p[2])))
        .collect();
    let r = BSpline::new(cps, a[1].as_i64().expect("order"), floats(&a[2]), floats(&a[3]))
        .and_then(|b| b.point(num(&a[4])));
    match r {
        Ok(p) => json!([p.x, p.y, p.z, p.is_null()]),
        Err(e) => json!({"error": e.name()}),
    }
}

fn fnum(v: &Value) -> f64 {
    match v {
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => num(v),
    }
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().expect("array").iter().map(fnum).collect()
}

fn jerr(e: PyErr) -> Value {
    json!({"error": e.name()})
}

fn dna_state(d: &Dna) -> Value {
    json!([d.data, d.fitness, d.is_valid()])
}

fn fit_json(f: Option<f64>) -> Value {
    f.map_or(Value::Null, |v| json!(v))
}

fn mutate_of(name: &str, bits: i64) -> Mutate {
    match name {
        "flip" => Mutate::Flip,
        "neighbor" => Mutate::NeighborSwap,
        "random" => Mutate::RandomSwap,
        "reverse" => Mutate::reverse(bits),
        "scramble" => Mutate::scramble(bits),
        other => panic!("mutation {other}"),
    }
}

fn mate_of(name: &str) -> Mate {
    match name {
        "1p" => Mate::OnePoint,
        "2p" => Mate::TwoPoint,
        "uniform" => Mate::Uniform,
        "ordered" => Mate::Ordered,
        other => panic!("mate {other}"),
    }
}

fn selection_of(spec: &Value) -> Selection {
    match spec[0].as_str().expect("selection") {
        "roulette" => Selection::Roulette { negative: spec[1].as_bool().expect("negative") },
        "rank" => Selection::Rank,
        _ => Selection::Tournament(spec[1].as_i64().expect("n")),
    }
}

struct GaState {
    dnas: Vec<Dna>,
    hof: HallOfFame,
    rng: Option<Rand>,
}

impl GaState {
    fn rng(&mut self) -> &mut Rand {
        self.rng.as_mut().expect("seeded")
    }
}

fn two(dnas: &mut [Dna], a: usize, b: usize) -> (Dna, Dna) {
    (dnas[a].clone(), dnas[b].clone())
}

fn ga_op(st: &mut GaState, op: &[Value]) -> PyResult<Value> {
    let idx = |i: usize| op[i].as_u64().expect("index") as usize;
    let int = |i: usize| op[i].as_i64().expect("int");
    match op[0].as_str().expect("op") {
        "seed" => {
            st.rng = Some(Rand::seed(op[1].as_u64().expect("seed")));
            Ok(Value::Null)
        }
        "new" => {
            let d = match op[1].as_str().expect("kind") {
                "float" => Dna::float(&floats(&op[2]))?,
                "bit" => Dna::bit(&floats(&op[2])),
                "unique" => Dna::unique(&floats(&op[2]))?,
                "uniquelen" => Dna::unique_len(op[2].as_u64().expect("len") as usize),
                _ => Dna::integer(&floats(&op[2]), int(3))?,
            };
            st.dnas.push(d);
            Ok(json!(st.dnas.len() - 1))
        }
        "random" => {
            let len = idx(2);
            let rng = st.rng();
            let d = match op[1].as_str().expect("kind") {
                "float" => Dna::random_float(rng, len)?,
                "bit" => Dna::random_bit(rng, len),
                "unique" => Dna::random_unique(rng, len),
                _ => Dna::random_integer(rng, len, op[3].as_i64().expect("max"))?,
            };
            st.dnas.push(d);
            Ok(json!(st.dnas.len() - 1))
        }
        "state" => Ok(dna_state(&st.dnas[idx(1)])),
        "get" => Ok(json!(st.dnas[idx(1)].get(int(2))?)),
        "set" => st.dnas[idx(1)].set(int(2), fnum(&op[3])).map(|_| Value::Null),
        "slice" => Ok(json!(st.dnas[idx(1)].slice(int(2), int(3)))),
        "setslice" => {
            st.dnas[idx(1)].set_slice(int(2), int(3), &floats(&op[4]));
            Ok(Value::Null)
        }
        "reset" => st.dnas[idx(1)].reset(&floats(&op[2])).map(|_| Value::Null),
        "flip" => st.dnas[idx(1)].flip_mutate_at(int(2)).map(|_| Value::Null),
        "fitness" => {
            st.dnas[idx(1)].fitness = Some(fnum(&op[2]));
            Ok(Value::Null)
        }
        "copy" => {
            let d = st.dnas[idx(1)].clone();
            st.dnas.push(d);
            Ok(json!(st.dnas.len() - 1))
        }
        "mutate" => {
            let m = mutate_of(op[2].as_str().expect("m"), int(3));
            let i = idx(1);
            let mut d = st.dnas[i].clone();
            let r = m.mutate(&mut d, fnum(&op[4]), st.rng());
            st.dnas[i] = d;
            r.map(|_| Value::Null)
        }
        "mate" => {
            let (a, b) = (idx(1), idx(2));
            let (mut x, mut y) = two(&mut st.dnas, a, b);
            let r = mate_of(op[3].as_str().expect("mate")).recombine(&mut x, &mut y, st.rng());
            st.dnas[a] = x;
            st.dnas[b] = y;
            r.map(|_| Value::Null)
        }
        "2pcx" | "ocx1" => {
            let (a, b) = (idx(1), idx(2));
            let (mut x, mut y) = two(&mut st.dnas, a, b);
            let r = if op[0] == "2pcx" {
                genetic::recombine_dna_2pcx(&mut x, &mut y, int(3), int(4));
                Ok(())
            } else {
                genetic::recombine_dna_ocx1(&mut x, &mut y, int(3), int(4))
            };
            st.dnas[a] = x;
            st.dnas[b] = y;
            r.map(|_| Value::Null)
        }
        "hof_new" => {
            st.hof = HallOfFame::new(idx(1));
            Ok(Value::Null)
        }
        "hof_add" => {
            let f = st.dnas[idx(1)].fitness.expect("fitness");
            st.hof.add(f, idx(1));
            Ok(Value::Null)
        }
        "hof_get" => Ok(json!(st.hof.get(idx(1)).iter().map(|e| e.1).collect::<Vec<_>>())),
        "hof_iter" => Ok(json!(st.hof.iter().iter().map(|e| e.1).collect::<Vec<_>>())),
        "hof_purge" => {
            st.hof.purge();
            Ok(Value::Null)
        }
        "hof_len" => Ok(json!(st.hof.len())),
        "select" => {
            let kind = match op[1].as_str().expect("sel") {
                "roulette" => Selection::Roulette { negative: op[2].as_bool().expect("neg") },
                "rank" => Selection::Rank,
                _ => Selection::Tournament(op[2].as_i64().expect("n")),
            };
            let mut sel = Selector::new(kind);
            let ids: Vec<usize> = op[3].as_array().expect("ids").iter().map(|v| v.as_u64().expect("id") as usize).collect();
            sel.reset(ids, &st.dnas);
            let n = idx(4);
            let dnas = std::mem::take(&mut st.dnas);
            let r = sel.pick(n, &dnas, st.rng());
            st.dnas = dnas;
            Ok(json!(r?))
        }
        "threshold" => {
            let fit = floats(&op[1]);
            let keep = genetic::threshold_filter(&fit, fnum(&op[2]), fnum(&op[3]))?;
            Ok(json!(keep.into_iter().map(|i| fit[i]).collect::<Vec<_>>()))
        }
        other => panic!("ga op {other}"),
    }
}

fn ga_script(ops: &Value) -> Value {
    let mut st = GaState { dnas: Vec::new(), hof: HallOfFame::new(10), rng: Some(Rand::seed(0)) };
    let mut out = Vec::new();
    for op in ops.as_array().expect("ops") {
        match ga_op(&mut st, op.as_array().expect("op")) {
            Ok(v) => out.push(v),
            Err(e) => return jerr(e),
        }
    }
    Value::Array(out)
}

fn evaluate(kind: &str, d: &Dna) -> f64 {
    let n = d.len() as f64;
    match kind {
        "dummy" => 0.5,
        "ratio" => {
            let total = if d.kind == Kind::Float { py_sum(d.data.iter().copied()) } else { d.data.iter().sum() };
            total / n
        }
        "alt" => {
            let num: f64 = d.data.iter().enumerate().map(|(i, v)| (i as f64 + 1.0) * v.trunc()).sum();
            num / (n * (n + 1.0) / 2.0)
        }
        "tsp" => {
            let len = d.data.len();
            let total: f64 = (0..len).map(|i| (d.data[i] - d.data[(i + len - 1) % len]).abs()).sum();
            -total
        }
        other => panic!("evaluator {other}"),
    }
}

fn optimizer_case(spec: &Value) -> Value {
    let o = &spec["options"];
    let selection = o.get("selection").map_or(Selection::Roulette { negative: false }, selection_of);
    let cfg = genetic::Config {
        max_generations: spec["max_generations"].as_i64().expect("gens"),
        max_fitness: num(&spec["max_fitness"]),
        max_stagnation: o.get("max_stagnation").map_or(100, |v| v.as_i64().expect("n")),
        crossover_rate: o.get("crossover_rate").map_or(0.70, num),
        mutation_rate: o.get("mutation_rate").map_or(0.01, num),
        elitism: o.get("elitism").map_or(2, |v| v.as_i64().expect("n")),
        threshold: o.get("threshold").map_or(0.0, num),
        selection,
        mate: o.get("mate").map_or(Mate::TwoPoint, |v| mate_of(v.as_str().expect("mate"))),
        mutation: o.get("mutation").map_or(Mutate::Flip, |v| mutate_of(v[0].as_str().expect("m"), v[1].as_i64().expect("b"))),
    };
    let mut opt = match Optimizer::new(cfg) {
        Ok(o) => o,
        Err(e) => return jerr(e),
    };
    let mut rng = Rand::seed(spec["seed"].as_u64().expect("seed"));
    if let Some(v) = o.get("reset_fitness") {
        opt.reset_fitness(num(v));
    }
    let dna = spec["dna"].as_array().expect("dna");
    let (kind, n, length, max) = (dna[0].as_str().expect("kind"), dna[1].as_u64().expect("n"), dna[2].as_u64().expect("len") as usize, dna[3].as_i64().expect("max"));
    let mut cands = Vec::new();
    for _ in 0..n {
        let d = match kind {
            "bit" => Ok(Dna::random_bit(&mut rng, length)),
            "unique" => Ok(Dna::random_unique(&mut rng, length)),
            "float" => Dna::random_float(&mut rng, length),
            _ => Dna::random_integer(&mut rng, length, max),
        };
        match d {
            Ok(d) => cands.push(d),
            Err(e) => return jerr(e),
        }
    }
    let ev = spec["eval"].as_str().expect("eval").to_string();
    let mut out = vec![json!(opt.is_executed())];
    if let Err(e) = opt.add_candidates(cands) {
        return jerr(e);
    }
    out.push(json!(opt.candidates.len()));
    if let Err(e) = opt.execute(&mut rng, &mut |d| Ok(evaluate(&ev, d))) {
        return jerr(e);
    }
    out.push(json!(opt.is_executed()));
    out.push(json!(opt.generation));
    out.push(json!(opt.best_fitness));
    out.push(json!(opt.arena[opt.best_dna].data));
    out.push(json!(opt.stagnation));
    out.push(Value::Array(opt.log.iter().map(|(b, a)| json!([b, a])).collect()));
    out.push(Value::Array(opt.hall_of_fame.iter().iter().map(|e| fit_json(opt.arena[e.1].fitness)).collect()));
    out.push(Value::Array(opt.candidates.iter().map(|i| json!(opt.arena[*i].data)).collect()));
    out.push(jerr(PyErr::Type));
    out.push(jerr(PyErr::Type));
    Value::Array(out)
}

fn bp_item_json(i: &ItemRef) -> Value {
    let i = i.borrow();
    json!([i.payload, i.position, i.rotation.name(), i.dimension(), i.transformation().as_array()])
}

fn bp_bin_json(b: &BinRef) -> Value {
    let items: Vec<Value> = b.borrow().items.iter().map(bp_item_json).collect();
    let b = b.borrow();
    json!([b.name, b.width, b.height, b.depth, b.max_weight, b.total_weight(), b.total_volume(), b.fill_ratio(), items])
}

fn bp_pick(v: &Value) -> Pick {
    match v.as_str().expect("pick") {
        "SMALLER_FIRST" => Pick::SmallerFirst,
        "BIGGER_FIRST" => Pick::BiggerFirst,
        _ => Pick::Shuffle,
    }
}

fn bp_make_item(flat: bool, a: &[Value]) -> Item {
    let weight = |i: usize| a.get(i).map_or(0.0, num);
    if flat {
        Item::new_flat(a[0].clone(), num(&a[1]), num(&a[2]), weight(3))
    } else {
        Item::new(a[0].clone(), num(&a[1]), num(&a[2]), num(&a[3]), weight(4))
    }
}

fn bp_make_bin(flat: bool, a: &[Value]) -> PyResult<Bin> {
    let mw = |i: usize| a.get(i).map_or(binpacking::UNLIMITED_WEIGHT, num);
    if flat {
        Bin::new(a[0].clone(), num(&a[1]), num(&a[2]), 1.0, mw(3), true)
    } else {
        Bin::new(a[0].clone(), num(&a[1]), num(&a[2]), num(&a[3]), mw(4), false)
    }
}

fn bp_op(st: &mut BpState, op: &[Value]) -> PyResult<Value> {
    let idx = |i: usize| op[i].as_u64().expect("index") as usize;
    let name = op[0].as_str().expect("op");
    match name {
        "seed" => {
            st.rng = Rand::seed(op[1].as_u64().expect("seed"));
            Ok(Value::Null)
        }
        "packer" => {
            st.packers.push(Rc::new(RefCell::new(Packer::new(op[1].as_bool().expect("flat")))));
            Ok(json!(st.packers.len() - 1))
        }
        "add_bin" => {
            let p = st.packers[idx(1)].clone();
            let flat = p.borrow().flat;
            let bin = bp_make_bin(flat, op[2].as_array().expect("args"))?;
            p.borrow_mut().append_bin(Rc::new(RefCell::new(bin)))?;
            Ok(Value::Null)
        }
        "add_item" => {
            let p = st.packers[idx(1)].clone();
            let flat = p.borrow().flat;
            let item = bp_make_item(flat, op[2].as_array().expect("args"));
            p.borrow_mut().append_item(Rc::new(RefCell::new(item)))?;
            Ok(Value::Null)
        }
        "force_width" => {
            let p = st.packers[idx(1)].clone();
            p.borrow().bins[idx(2)].borrow_mut().width = num(&op[3]);
            Ok(Value::Null)
        }
        "pack" => {
            let p = st.packers[idx(1)].clone();
            p.borrow_mut().pack(bp_pick(&op[2]), &mut st.rng)?;
            Ok(Value::Null)
        }
        "copy" => {
            let c = st.packers[idx(1)].borrow().copy()?;
            st.packers.push(Rc::new(RefCell::new(c)));
            Ok(json!(st.packers.len() - 1))
        }
        "append_bin" => {
            let p = st.packers[idx(1)].clone();
            let mut b = bp_make_bin(false, op[3].as_array().expect("args"))?;
            if op[4].as_bool().expect("prefill") {
                b.items.push(Rc::new(RefCell::new(Item::new(json!("dummy"), 1.0, 1.0, 1.0, 0.0))));
            }
            p.borrow_mut().append_bin(Rc::new(RefCell::new(b)))?;
            Ok(Value::Null)
        }
        "append_item" => {
            let p = st.packers[idx(1)].clone();
            let item = bp_make_item(false, op[2].as_array().expect("args"));
            p.borrow_mut().append_item(Rc::new(RefCell::new(item)))?;
            Ok(Value::Null)
        }
        "shuffle_pack" => {
            let src = st.packers[idx(1)].clone();
            let best = binpacking::shuffle_pack(&src.borrow(), op[2].as_i64().expect("n"), &mut st.rng)?;
            st.packers.push(best.map_or(src, |p| Rc::new(RefCell::new(p))));
            Ok(json!(st.packers.len() - 1))
        }
        "same" => Ok(json!(Rc::ptr_eq(&st.packers[idx(1)], &st.packers[idx(2)]))),
        "subset" => {
            let picker: Vec<bool> = op[2]
                .as_array()
                .expect("picker")
                .iter()
                .map(|v| v.as_bool().unwrap_or_else(|| fnum(v) != 0.0))
                .collect();
            let p = st.packers[idx(1)].clone();
            binpacking::pack_item_subset(&mut p.borrow_mut(), &picker, bp_pick(&op[3]), &mut st.rng)?;
            Ok(Value::Null)
        }
        "stats" => {
            let p = st.packers[idx(1)].borrow();
            Ok(json!([
                p.capacity(),
                p.total_weight(),
                p.total_volume(),
                p.unfitted_volume(),
                p.fill_ratio(),
                p.bins.len(),
                p.items.len(),
                p.is_packed()
            ]))
        }
        "dump" => {
            let p = st.packers[idx(1)].borrow();
            let bins: Vec<Value> = p.bins.iter().map(bp_bin_json).collect();
            let items: Vec<Value> = p.items.iter().map(|i| i.borrow().payload.clone()).collect();
            Ok(json!([bins, items, p.is_packed()]))
        }
        other => panic!("op {other}"),
    }
}

struct BpState {
    packers: Vec<Rc<RefCell<Packer>>>,
    rng: Rand,
}

fn bp_script(ops: &Value) -> Value {
    let mut st = BpState { packers: Vec::new(), rng: Rand::seed(0) };
    let mut out = Vec::new();
    for op in ops.as_array().expect("ops") {
        match bp_op(&mut st, op.as_array().expect("op")) {
            Ok(v) => out.push(v),
            Err(e) => return jerr(e),
        }
    }
    Value::Array(out)
}

fn bp_item_matrix(a: &[Value]) -> Value {
    let d = a[0].as_array().expect("dims");
    let flat = a[3].as_bool().expect("flat");
    let mut i = if flat {
        Item::new_flat(json!("x"), num(&d[0]), num(&d[1]), 0.0)
    } else {
        Item::new(json!("x"), num(&d[0]), num(&d[1]), num(&d[2]), 0.0)
    };
    let p = a[1].as_array().expect("pos");
    i.position = [num(&p[0]), num(&p[1]), num(&p[2])];
    i.rotation = Rot::from_name(a[2].as_str().expect("rot"));
    json!(i.transformation().as_array())
}

fn v3(v: &Value) -> Vec3 {
    Vec3::from_xyz(num(&v[0]), num(&v[1]), num(&v[2]))
}

fn v3j(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn csg_poly(v: &Value) -> PyResult<Polygon> {
    let verts: Vec<Vec3> = v[0].as_array().expect("vertices").iter().map(v3).collect();
    Polygon::new(verts, v[1].as_i64().expect("meshid"))
}

fn csg_polys(v: &Value) -> PyResult<Vec<Polygon>> {
    v.as_array().expect("polygons").iter().map(csg_poly).collect()
}

fn poly_json(p: &Polygon) -> Value {
    json!([p.vertices.iter().map(|v| v3j(*v)).collect::<Vec<_>>(), v3j(p.plane.normal), p.plane.w, p.meshid])
}

fn polys_json(p: &[Polygon]) -> Value {
    Value::Array(p.iter().map(poly_json).collect())
}

fn tree_json(n: &BspNode) -> Value {
    json!([
        n.plane.map_or(Value::Null, |p| json!([v3j(p.normal), p.w])),
        polys_json(&n.polygons),
        n.front.as_ref().map_or(Value::Null, |f| tree_json(f)),
        n.back.as_ref().map_or(Value::Null, |b| tree_json(b)),
    ])
}

fn csg_run(name: &str, a: &[Value]) -> PyResult<Value> {
    match name {
        "polygon" => Ok(poly_json(&csg_poly(&json!([a[0], a[1]]))?)),
        "plane_from_points" => {
            let p = Plane::from_points(v3(&a[0]), v3(&a[1]), v3(&a[2]))?;
            Ok(json!([v3j(p.normal), p.w]))
        }
        "split" => {
            let plane = Plane { normal: v3(&a[0]), w: num(&a[1]) };
            let mut lists: [Vec<Polygon>; 4] = Default::default();
            for (side, p) in plane.split_polygon(csg_poly(&json!([a[2], a[3]]))?)? {
                let i = match side {
                    Side::CoplanarFront => 0,
                    Side::CoplanarBack => 1,
                    Side::Front => 2,
                    Side::Back => 3,
                };
                lists[i].push(p);
            }
            Ok(Value::Array(lists.iter().map(|l| polys_json(l)).collect()))
        }
        "bsp" => Ok(tree_json(&BspNode::new(csg_polys(&a[0])?)?)),
        "bsp_clone" => Ok(tree_json(&BspNode::new(csg_polys(&a[0])?)?.cloned()?)),
        "bsp_invert" => {
            let mut n = BspNode::new(csg_polys(&a[0])?)?;
            n.invert()?;
            Ok(tree_json(&n))
        }
        "bsp_all" => Ok(polys_json(&BspNode::new(csg_polys(&a[0])?)?.all_polygons()?)),
        "bsp_clip_polygons" => {
            let n = BspNode::new(csg_polys(&a[0])?)?;
            Ok(polys_json(&n.clip_polygons(csg_polys(&a[1])?)?))
        }
        "bsp_clip_to" => {
            let mut n = BspNode::new(csg_polys(&a[0])?)?;
            let other = BspNode::new(csg_polys(&a[1])?)?;
            n.clip_to(&other)?;
            Ok(tree_json(&n))
        }
        "bsp_build_more" => {
            let mut n = BspNode::new(csg_polys(&a[0])?)?;
            n.build(csg_polys(&a[1])?)?;
            Ok(tree_json(&n))
        }
        "csg_inverse" => Ok(polys_json(&pycsg::csg_inverse(&csg_polys(&a[0])?)?)),
        "csg_union" | "csg_subtract" | "csg_intersect" => {
            let op = match name {
                "csg_union" => CsgOp::Union,
                "csg_subtract" => CsgOp::Subtract,
                _ => CsgOp::Intersect,
            };
            Ok(polys_json(&pycsg::csg_op(op, &csg_polys(&a[0])?, &csg_polys(&a[1])?)?))
        }
        other => panic!("csg fn {other}"),
    }
}

fn mesh_build(e: &Value) -> Result<dxf_render::mesh::MeshBuilder, &'static str> {
    use dxf_render::forms;
    let n = |i: usize| e[i].as_i64().expect("int");
    let x = |i: usize| num(&e[i]);
    match e[0].as_str().expect("op") {
        "cube" => Ok(forms::cube(e[1].as_bool().unwrap())),
        "sphere" => forms::sphere(n(1), n(2), x(3), true),
        "cylinder_2p" => forms::cylinder_2p(n(1), x(2), v3(&e[3]), v3(&e[4]), true),
        "cone_2p" => forms::cone_2p(n(1), x(2), v3(&e[3]), v3(&e[4]), true),
        "translate" => {
            let mut m = mesh_build(&e[1])?;
            m.translate(v3(&e[2]));
            Ok(m)
        }
        "scale" => {
            let mut m = mesh_build(&e[1])?;
            let s = v3(&e[2]);
            m.scale(s.x, s.y, s.z);
            Ok(m)
        }
        other => panic!("mesh {other}"),
    }
}

fn mesh_expr(e: &Value) -> Result<Vec<Polygon>, &'static str> {
    let op = e[0].as_str().expect("op");
    let cop = match op {
        "union" => CsgOp::Union,
        "subtract" => CsgOp::Subtract,
        "intersect" => CsgOp::Intersect,
        _ => {
            let mut m = mesh_build(e)?.copy_plain();
            m.normalize_faces();
            return m.faces_as_vertices()?.into_iter().map(|f| Polygon::new(f, 0).map_err(|e| e.name())).collect();
        }
    };
    let (a, b) = (mesh_expr(&e[1])?, mesh_expr(&e[2])?);
    pycsg::csg_op(cop, &a, &b).map_err(|e| e.name())
}

fn csg_mesh(e: &Value) -> Value {
    match mesh_expr(e) {
        Err(err) => json!({"error": err}),
        Ok(polys) => {
            let mut m = dxf_render::mesh::MeshBuilder::new(dxf_render::mesh::Kind::Merger, 6);
            for p in polys.iter().filter(|p| p.meshid == 0) {
                m.add_face(&p.vertices);
            }
            json!({
                "polygons": polys_json(&polys),
                "mesh": {"vertices": m.vertices.iter().map(|v| v3j(*v)).collect::<Vec<_>>(), "faces": m.faces},
            })
        }
    }
}

fn run(c: &Value) -> Value {
    let fn_ = c["fn"].as_str().expect("fn");
    match fn_ {
        "csg_mesh" => csg_mesh(&c["args"][0]),
        f if f == "polygon" || f == "plane_from_points" || f == "split" || f.starts_with("bsp_") || f == "bsp" || f.starts_with("csg_") => {
            csg_run(f, c["args"].as_array().expect("args")).unwrap_or_else(jerr)
        }
        "bp_script" => bp_script(&c["args"][0]),
        "item_matrix" => bp_item_matrix(c["args"].as_array().expect("args")),
        "pe_encode" | "pe_decode" | "fractional_bits" => pe(c, fn_),
        "page_props" | "final_page_size" | "fit_to_page" | "limit_page_size" | "settings"
        | "page_output_scale_factor" | "layout_matrix" | "layout_full" => layout_case(c, fn_),
        "script" => ga_script(&c["args"][0]),
        "optimizer" => optimizer_case(&c["args"][0]),
        "bp_export" => docexport_case(&c["args"]),
        "r12spline_render" => docexport_case_r12(&c["args"]),
        "log_dump" => {
            let e: Vec<(f64, f64, f64)> = c["args"][0]
                .as_array()
                .expect("entries")
                .iter()
                .map(|r| (num(&r[0]), num(&r[1]), num(&r[2])))
                .collect();
            json!(genetic::log_dump(&e))
        }
        "log_load" => match genetic::log_load(c["args"][0].as_str().expect("text")) {
            Ok(v) => json!(v),
            Err(e) => jerr(e),
        },
        "bspline_point" => bspline_case(c),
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

fn layout_dump(doc: &dxf_doc::drawing::Drawing, record: usize) -> Value {
    let db = &doc.tables.db;
    let dump = |id: usize| -> Value {
        let rec = db.alive(id).expect("alive");
        let mut attribs = serde_json::Map::new();
        for (k, v) in rec.entity.ns.ordered_items() {
            if k != "handle" && k != "owner" {
                attribs.insert(k, v);
            }
        }
        json!({"type": rec.entity.dxftype, "attribs": attribs})
    };
    let items: Vec<Value> = dxf_doc::layout_core::entities(db, record)
        .into_iter()
        .map(|id| {
            let mut v = dump(id);
            let subs: Vec<Value> = db.records[id].extra.subs.iter().map(|s| dump(*s)).collect();
            if !subs.is_empty() {
                v["subs"] = json!(subs);
            }
            v
        })
        .collect();
    json!(items)
}

fn docexport_case(a: &Value) -> Value {
    use dxf_addons::docexport;
    let a = a.as_array().expect("args");
    let flat = a[0].as_bool().expect("flat");
    let mut packer = Packer::new(flat);
    for b in a[1].as_array().expect("bins") {
        match bp_make_bin(flat, b.as_array().expect("bin")).and_then(|b| packer.append_bin(Rc::new(RefCell::new(b)))) {
            Ok(()) => {}
            Err(e) => return jerr(e),
        }
    }
    for i in a[2].as_array().expect("items") {
        let item = bp_make_item(flat, i.as_array().expect("item"));
        if let Err(e) = packer.append_item(Rc::new(RefCell::new(item))) {
            return jerr(e);
        }
    }
    let mut rng = Rand::seed(0);
    if let Err(e) = packer.pack(bp_pick(&a[3]), &mut rng) {
        return jerr(e);
    }
    let off = a[4].as_array().expect("offset");
    let mut doc = dxf_doc::drawing::Drawing::new(a[5].as_str().expect("version")).expect("new");
    let run = (|| -> Result<Value, dxf_doc::PyErr> {
        let msp = docexport::modelspace(&doc)?;
        docexport::export_dxf(&mut doc, msp, &packer.bins, [num(&off[0]), num(&off[1]), num(&off[2])])?;
        Ok(layout_dump(&doc, msp))
    })();
    run.unwrap_or_else(|e| json!({"error": e.to_string()}))
}

fn docexport_case_r12(a: &Value) -> Value {
    use dxf_addons::docexport;
    let a = a.as_array().expect("args");
    let pts: Vec<Vec3> = a[0].as_array().expect("pts").iter().map(v3).collect();
    let ucs = match a[4].as_array() {
        Some(u) => match dxf_math::ucs::Ucs::new(v3(&u[0]), Some(v3(&u[1])), Some(v3(&u[2])), None) {
            Ok(u) => Some(u),
            Err(e) => return json!({"error": e.name()}),
        },
        None => None,
    };
    let mut attribs: dxf_doc::factories::Attribs = Vec::new();
    if let Some(l) = a[5].as_str() {
        attribs.push(("layer".to_string(), dxf_doc::PyVal::Str(l.to_string())));
    }
    let mut doc = dxf_doc::drawing::Drawing::new("R12").expect("new");
    let run = (|| -> Result<Value, dxf_doc::PyErr> {
        let msp = docexport::modelspace(&doc)?;
        docexport::r12spline_render(&mut doc, msp, pts, a[1].as_i64().expect("deg"), a[2].as_bool().expect("closed"), a[3].as_i64().expect("seg"), ucs.as_ref(), &attribs)?;
        Ok(layout_dump(&doc, msp))
    })();
    run.unwrap_or_else(|e| json!({"error": e.to_string()}))
}
