//! Port of `addons/genetic_algorithm.py`. DNA objects live in an arena
//! (`Vec<Dna>`, ids are indices) because the oracle shares references between
//! the candidate list, the hall of fame and `best_dna`.

use crate::pyerr::{py_sum, PyErr, PyResult};
use crate::pyrand::Rand;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Float,
    Bit,
    Unique,
    Integer(i64),
}

#[derive(Debug, Clone)]
pub struct Dna {
    pub kind: Kind,
    pub data: Vec<f64>,
    pub fitness: Option<f64>,
}

/// Python slice bounds for `seq[start:stop]` with non-None ints.
fn slice_bounds(len: usize, start: i64, stop: i64) -> (usize, usize) {
    let n = len as i64;
    let norm = |i: i64| if i < 0 { (i + n).max(0) } else { i.min(n) };
    let a = norm(start);
    let b = norm(stop).max(a);
    (a as usize, b as usize)
}

fn wrap_index(len: usize, i: i64) -> PyResult<usize> {
    let n = len as i64;
    let j = if i < 0 { i + n } else { i };
    if j < 0 || j >= n {
        return Err(PyErr::Index);
    }
    Ok(j as usize)
}

impl Dna {
    pub fn float(values: &[f64]) -> PyResult<Dna> {
        let d = Dna { kind: Kind::Float, data: values.to_vec(), fitness: None };
        if !d.is_valid() {
            return Err(PyErr::Value);
        }
        Ok(d)
    }

    pub fn bit(values: &[f64]) -> Dna {
        let data = values.iter().map(|v| if *v != 0.0 { 1.0 } else { 0.0 }).collect();
        Dna { kind: Kind::Bit, data, fitness: None }
    }

    pub fn unique_len(n: usize) -> Dna {
        Dna { kind: Kind::Unique, data: (0..n).map(|i| i as f64).collect(), fitness: None }
    }

    pub fn unique(values: &[f64]) -> PyResult<Dna> {
        let d = Dna { kind: Kind::Unique, data: values.iter().map(|v| v.trunc()).collect(), fitness: None };
        if !d.is_valid() {
            return Err(PyErr::Type);
        }
        Ok(d)
    }

    pub fn integer(values: &[f64], max: i64) -> PyResult<Dna> {
        let d = Dna { kind: Kind::Integer(max), data: values.to_vec(), fitness: None };
        if !d.is_valid() {
            return Err(PyErr::Type);
        }
        Ok(d)
    }

    pub fn random_float(rng: &mut Rand, length: usize) -> PyResult<Dna> {
        let v: Vec<f64> = (0..length).map(|_| rng.random()).collect();
        Dna::float(&v)
    }

    pub fn random_bit(rng: &mut Rand, length: usize) -> Dna {
        let v: Vec<f64> = (0..length).map(|_| rng.randint01() as f64).collect();
        Dna::bit(&v)
    }

    pub fn random_unique(rng: &mut Rand, length: usize) -> Dna {
        let mut d = Dna::unique_len(length);
        rng.shuffle(&mut d.data);
        d
    }

    pub fn random_integer(rng: &mut Rand, length: usize, max: i64) -> PyResult<Dna> {
        let mut v = Vec::with_capacity(length);
        for _ in 0..length {
            v.push(rng.randrange(max)? as f64);
        }
        Dna::integer(&v, max)
    }

    pub fn is_valid(&self) -> bool {
        match self.kind {
            Kind::Float => self.data.iter().all(|v| 0.0 <= *v && *v <= 1.0),
            Kind::Bit => true,
            Kind::Unique => {
                let mut s: Vec<f64> = Vec::new();
                for v in &self.data {
                    if s.contains(v) {
                        return false;
                    }
                    s.push(*v);
                }
                true
            }
            Kind::Integer(max) => self.data.iter().all(|v| 0.0 <= *v && *v < max as f64),
        }
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    fn taint(&mut self) {
        self.fitness = None;
    }

    pub fn reset(&mut self, values: &[f64]) -> PyResult<()> {
        match self.kind {
            Kind::Float => {
                self.data = values.to_vec();
                if !self.is_valid() {
                    return Err(PyErr::Value);
                }
            }
            Kind::Bit => self.data = values.iter().map(|v| if *v != 0.0 { 1.0 } else { 0.0 }).collect(),
            Kind::Unique | Kind::Integer(_) => self.data = values.iter().map(|v| v.trunc()).collect(),
        }
        self.taint();
        Ok(())
    }

    pub fn get(&self, i: i64) -> PyResult<f64> {
        Ok(self.data[wrap_index(self.data.len(), i)?])
    }

    pub fn set(&mut self, i: i64, v: f64) -> PyResult<()> {
        let j = wrap_index(self.data.len(), i)?;
        self.data[j] = v;
        self.taint();
        Ok(())
    }

    pub fn slice(&self, start: i64, stop: i64) -> Vec<f64> {
        let (a, b) = slice_bounds(self.data.len(), start, stop);
        self.data[a..b].to_vec()
    }

    pub fn set_slice(&mut self, start: i64, stop: i64, values: &[f64]) {
        let (a, b) = slice_bounds(self.data.len(), start, stop);
        self.data.splice(a..b, values.iter().copied());
        self.taint();
    }

    /// Note: does not taint (direct `_data` access in the oracle).
    pub fn flip_mutate_at(&mut self, index: i64) -> PyResult<()> {
        if self.kind == Kind::Unique {
            return Err(PyErr::Type);
        }
        let j = wrap_index(self.data.len(), index)?;
        let v = self.data[j];
        self.data[j] = match self.kind {
            Kind::Float => 1.0 - v,
            Kind::Bit => {
                if v != 0.0 {
                    0.0
                } else {
                    1.0
                }
            }
            Kind::Integer(max) => max as f64 - v - 1.0,
            Kind::Unique => unreachable!(),
        };
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Mutate {
    Flip,
    NeighborSwap,
    RandomSwap,
    Reverse(i64),
    Scramble(i64),
}

impl Mutate {
    pub fn reverse(bits: i64) -> Mutate {
        Mutate::Reverse(bits.max(1))
    }

    pub fn scramble(bits: i64) -> Mutate {
        Mutate::Scramble(bits.max(1))
    }

    pub fn mutate(&self, dna: &mut Dna, rate: f64, rng: &mut Rand) -> PyResult<()> {
        let length = dna.len();
        match *self {
            Mutate::Flip => {
                for index in 0..length {
                    if rng.random() < rate {
                        dna.flip_mutate_at(index as i64)?;
                    }
                }
            }
            Mutate::NeighborSwap => {
                for index in 0..length {
                    if rng.random() < rate {
                        let i2 = index as i64 - 1;
                        let tmp = dna.get(i2)?;
                        let v = dna.get(index as i64)?;
                        dna.set(i2, v)?;
                        dna.set(index as i64, tmp)?;
                    }
                }
            }
            Mutate::RandomSwap => {
                for index in 0..length {
                    if rng.random() < rate {
                        let mut i2 = rng.randrange(length as i64)?;
                        if i2 == index as i64 {
                            i2 -= 1;
                        }
                        let tmp = dna.get(i2)?;
                        let v = dna.get(index as i64)?;
                        dna.set(i2, v)?;
                        dna.set(index as i64, tmp)?;
                    }
                }
            }
            Mutate::Reverse(bits) | Mutate::Scramble(bits) => {
                if rng.random() < rate * (length as f64 / bits as f64) {
                    let i1 = rng.randrange(length as i64 - bits)?;
                    let i2 = i1 + bits;
                    let mut part = dna.slice(i1, i2);
                    if matches!(self, Mutate::Reverse(_)) {
                        part.reverse();
                    } else {
                        rng.shuffle(&mut part);
                    }
                    dna.set_slice(i1, i2, &part);
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Mate {
    OnePoint,
    TwoPoint,
    Uniform,
    Ordered,
}

pub fn recombine_dna_2pcx(a: &mut Dna, b: &mut Dna, i1: i64, i2: i64) {
    let p1 = a.slice(i1, i2);
    let p2 = b.slice(i1, i2);
    a.set_slice(i1, i2, &p2);
    b.set_slice(i1, i2, &p1);
}

pub fn replace_dna_ocx1(dna1: &mut Dna, dna2: &Dna, i1: i64, i2: i64) -> PyResult<()> {
    let old = dna1.clone();
    let new = dna2.slice(i1, i2);
    dna1.set_slice(i1, i2, &new);
    let mut index: i64 = 0;
    for value in &old.data {
        if new.contains(value) {
            continue;
        }
        if index == i1 {
            index = i2;
        }
        dna1.set(index, *value)?;
        index += 1;
    }
    Ok(())
}

pub fn recombine_dna_ocx1(dna1: &mut Dna, dna2: &mut Dna, i1: i64, i2: i64) -> PyResult<()> {
    let copy1 = dna1.clone();
    replace_dna_ocx1(dna1, dna2, i1, i2)?;
    replace_dna_ocx1(dna2, &copy1, i1, i2)
}

impl Mate {
    pub fn recombine(&self, a: &mut Dna, b: &mut Dna, rng: &mut Rand) -> PyResult<()> {
        let length = a.len() as i64;
        match self {
            Mate::OnePoint => {
                let index = rng.randrange(length)?;
                recombine_dna_2pcx(a, b, index, length);
            }
            Mate::TwoPoint | Mate::Ordered => {
                let mut i1 = rng.randrange(length)?;
                let mut i2 = rng.randrange(length)?;
                if i1 > i2 {
                    std::mem::swap(&mut i1, &mut i2);
                }
                if matches!(self, Mate::TwoPoint) {
                    recombine_dna_2pcx(a, b, i1, i2);
                } else {
                    recombine_dna_ocx1(a, b, i1, i2)?;
                }
            }
            Mate::Uniform => {
                for index in 0..length {
                    if rng.random() > 0.5 {
                        let tmp = a.get(index)?;
                        let v = b.get(index)?;
                        a.set(index, v)?;
                        b.set(index, tmp)?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
pub struct HallOfFame {
    pub count: usize,
    entries: Vec<(f64, usize)>,
}

impl HallOfFame {
    pub fn new(count: usize) -> HallOfFame {
        HallOfFame { count, entries: Vec::new() }
    }

    fn sorted(&self) -> Vec<(f64, usize)> {
        let mut e = self.entries.clone();
        e.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        e
    }

    pub fn add(&mut self, fitness: f64, id: usize) {
        for e in self.entries.iter_mut() {
            if e.0 == fitness {
                e.1 = id;
                return;
            }
        }
        self.entries.push((fitness, id));
    }

    pub fn iter(&self) -> Vec<(f64, usize)> {
        self.sorted().into_iter().take(self.count).collect()
    }

    pub fn get(&self, count: usize) -> Vec<(f64, usize)> {
        self.sorted().into_iter().take(count.min(self.count)).collect()
    }

    pub fn purge(&mut self) {
        if self.entries.len() <= self.count {
            return;
        }
        self.entries = self.sorted().into_iter().take(self.count).collect();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Indices of `fitness` values passing the filter.
pub fn threshold_filter(fitness: &[f64], best_fitness: f64, threshold: f64) -> PyResult<Vec<usize>> {
    let min_value = if best_fitness <= 0.0 {
        let mut it = fitness.iter();
        let mut m = *it.next().ok_or(PyErr::Value)?;
        for f in it {
            if *f < m {
                m = *f;
            }
        }
        (1.0 - threshold) * m
    } else {
        best_fitness * threshold
    };
    Ok(fitness.iter().enumerate().filter(|(_, f)| **f > min_value).map(|(i, _)| i).collect())
}

#[derive(Debug, Clone, Copy)]
pub enum Selection {
    Roulette { negative: bool },
    Rank,
    Tournament(i64),
}

/// Selection state; `candidates` are arena ids.
pub struct Selector {
    pub kind: Selection,
    pub candidates: Vec<usize>,
    weights: Vec<f64>,
}

impl Selector {
    pub fn new(kind: Selection) -> Selector {
        Selector { kind, candidates: Vec::new(), weights: Vec::new() }
    }

    pub fn reset(&mut self, ids: Vec<usize>, arena: &[Dna]) {
        self.candidates = ids;
        let fit = |id: &usize| arena[*id].fitness.expect("fitness");
        match self.kind {
            Selection::Roulette { negative } => {
                self.weights = self
                    .candidates
                    .iter()
                    .map(|i| {
                        let w = fit(i);
                        if !negative {
                            w
                        } else if w == 0.0 {
                            0.0
                        } else {
                            1.0 / w.abs()
                        }
                    })
                    .collect();
            }
            Selection::Rank => {
                // stable sort by fitness (Python `list.sort`)
                let mut c = self.candidates.clone();
                c.sort_by(|a, b| fit(a).partial_cmp(&fit(b)).unwrap_or(std::cmp::Ordering::Equal));
                self.candidates = c;
                self.weights = (1..=self.candidates.len()).map(|i| i as f64).collect();
            }
            Selection::Tournament(_) => {}
        }
    }

    pub fn pick(&self, count: usize, arena: &[Dna], rng: &mut Rand) -> PyResult<Vec<usize>> {
        match self.kind {
            Selection::Roulette { .. } | Selection::Rank => {
                Ok(rng.choices(&self.weights, count)?.into_iter().map(|i| self.candidates[i]).collect())
            }
            Selection::Tournament(n) => {
                let mut out = Vec::new();
                for _ in 0..count {
                    let mut values = Vec::new();
                    for _ in 0..n.max(0) {
                        values.push(self.candidates[rng.choice(self.candidates.len())?]);
                    }
                    let fit = |id: &usize| arena[*id].fitness.expect("fitness");
                    values.sort_by(|a, b| fit(a).partial_cmp(&fit(b)).unwrap_or(std::cmp::Ordering::Equal));
                    out.push(*values.last().ok_or(PyErr::Index)?);
                }
                Ok(out)
            }
        }
    }
}

pub struct Config {
    pub max_generations: i64,
    pub max_fitness: f64,
    pub max_stagnation: i64,
    pub crossover_rate: f64,
    pub mutation_rate: f64,
    pub elitism: i64,
    pub threshold: f64,
    pub selection: Selection,
    pub mate: Mate,
    pub mutation: Mutate,
}

pub struct Optimizer {
    pub cfg: Config,
    pub arena: Vec<Dna>,
    pub candidates: Vec<usize>,
    pub generation: i64,
    pub best_dna: usize,
    pub best_fitness: f64,
    pub stagnation: i64,
    pub hall_of_fame: HallOfFame,
    pub log: Vec<(f64, f64)>,
    selector: Selector,
}

impl Optimizer {
    pub fn new(cfg: Config) -> PyResult<Optimizer> {
        if cfg.max_generations < 1 {
            return Err(PyErr::Value);
        }
        let selector = Selector::new(cfg.selection);
        let arena = vec![Dna::bit(&[])];
        Ok(Optimizer {
            cfg,
            arena,
            candidates: Vec::new(),
            generation: 0,
            best_dna: 0,
            best_fitness: 0.0,
            stagnation: 0,
            hall_of_fame: HallOfFame::new(10),
            log: Vec::new(),
            selector,
        })
    }

    pub fn reset_fitness(&mut self, v: f64) {
        self.best_fitness = v;
    }

    pub fn is_executed(&self) -> bool {
        self.generation != 0
    }

    pub fn add_candidates(&mut self, dna: Vec<Dna>) -> PyResult<()> {
        if self.is_executed() {
            return Err(PyErr::Type);
        }
        for d in dna {
            self.arena.push(d);
            self.candidates.push(self.arena.len() - 1);
        }
        Ok(())
    }

    pub fn execute(&mut self, rng: &mut Rand, evaluate: &mut dyn FnMut(&Dna) -> PyResult<f64>) -> PyResult<()> {
        if self.is_executed() {
            return Err(PyErr::Type);
        }
        for g in 1..=self.cfg.max_generations {
            self.generation = g;
            self.measure_fitness(evaluate)?;
            if self.best_fitness >= self.cfg.max_fitness || self.stagnation >= self.cfg.max_stagnation {
                break;
            }
            self.next_generation(rng)?;
        }
        Ok(())
    }

    fn measure_fitness(&mut self, evaluate: &mut dyn FnMut(&Dna) -> PyResult<f64>) -> PyResult<()> {
        self.stagnation += 1;
        let mut sum: Vec<f64> = Vec::new();
        for &id in &self.candidates.clone() {
            if let Some(f) = self.arena[id].fitness {
                sum.push(f);
                continue;
            }
            let f = evaluate(&self.arena[id])?;
            self.arena[id].fitness = Some(f);
            sum.push(f);
            self.hall_of_fame.add(f, id);
            if f > self.best_fitness {
                self.best_fitness = f;
                self.best_dna = id;
                self.stagnation = 0;
            }
        }
        self.hall_of_fame.purge();
        // the oracle accumulates with plain `+=` from 0.0
        let mut fitness_sum = 0.0;
        for f in &sum {
            fitness_sum += f;
        }
        let avg = if self.candidates.is_empty() { 0.0 } else { fitness_sum / self.candidates.len() as f64 };
        self.log.push((self.best_fitness, avg));
        Ok(())
    }

    fn next_generation(&mut self, rng: &mut Rand) -> PyResult<()> {
        let count = self.candidates.len();
        let mut candidates: Vec<usize> = Vec::new();
        let ids: Vec<usize> = if self.cfg.threshold > 0.0 {
            let fit: Vec<f64> = self.candidates.iter().map(|i| self.arena[*i].fitness.expect("fitness")).collect();
            threshold_filter(&fit, self.best_fitness, self.cfg.threshold)?
                .into_iter()
                .map(|i| self.candidates[i])
                .collect()
        } else {
            self.candidates.clone()
        };
        self.selector.reset(ids, &self.arena);
        if self.cfg.elitism > 0 {
            candidates.extend(self.hall_of_fame.get(self.cfg.elitism as usize).into_iter().map(|e| e.1));
        }
        while candidates.len() < count {
            let picked = self.selector.pick(2, &self.arena, rng)?;
            let mut d1 = self.arena[picked[0]].clone();
            let mut d2 = self.arena[picked[1]].clone();
            if rng.random() < self.cfg.crossover_rate {
                self.cfg.mate.recombine(&mut d1, &mut d2, rng)?;
            }
            self.cfg.mutation.mutate(&mut d1, self.cfg.mutation_rate, rng)?;
            self.cfg.mutation.mutate(&mut d2, self.cfg.mutation_rate, rng)?;
            self.arena.push(d1);
            candidates.push(self.arena.len() - 1);
            self.arena.push(d2);
            candidates.push(self.arena.len() - 1);
        }
        self.candidates = candidates;
        Ok(())
    }

    pub fn sum_of(values: &[f64]) -> f64 {
        py_sum(values.iter().copied())
    }
}

/// `Log.dump` text: `json.dump(list of (runtime, fitness, avg_fitness), indent=4)`.
pub fn log_dump(entries: &[(f64, f64, f64)]) -> String {
    fn num(v: f64) -> String {
        if v.is_nan() {
            "NaN".to_string()
        } else if v.is_infinite() {
            if v > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
        } else {
            dxf_codec::pynum::py_float_repr(v)
        }
    }
    if entries.is_empty() {
        return "[]".to_string();
    }
    let rows: Vec<String> = entries
        .iter()
        .map(|(a, b, c)| format!("    [\n        {},\n        {},\n        {}\n    ]", num(*a), num(*b), num(*c)))
        .collect();
    format!("[\n{}\n]", rows.join(",\n"))
}

/// `Log.load` text -> entries (`for runtime, fitness, avg_fitness in data`).
pub fn log_load(text: &str) -> PyResult<Vec<[serde_json::Value; 3]>> {
    use serde_json::Value;
    let data: Value = serde_json::from_str(text).map_err(|_| PyErr::JsonDecode)?;
    let items: Vec<Value> = match data {
        Value::Array(a) => a,
        Value::Object(m) => m.keys().map(|k| Value::String(k.clone())).collect(),
        Value::String(s) => s.chars().map(|c| Value::String(c.to_string())).collect(),
        _ => return Err(PyErr::Type),
    };
    let mut out = Vec::new();
    for item in items {
        let parts: Vec<Value> = match item {
            Value::Array(a) => a,
            Value::Object(m) => m.keys().map(|k| Value::String(k.clone())).collect(),
            Value::String(s) => s.chars().map(|c| Value::String(c.to_string())).collect(),
            _ => return Err(PyErr::Type),
        };
        let [a, b, c]: [Value; 3] = parts.try_into().map_err(|_| PyErr::Value)?;
        out.push([a, b, c]);
    }
    Ok(out)
}
