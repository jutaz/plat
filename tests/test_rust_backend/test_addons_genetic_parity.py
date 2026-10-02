# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: genetic_algorithm add-on against Rust (mirrors 817).

Op-scripts over a state of DNA objects (referenced by index) plus the global
Python `random` seeded via ["seed", n]; seeded runs must match the oracle
exactly (MT19937 from dxf-math). The first error aborts the script and
crosses as {"error": <ExcName>}. Whole optimizer runs (seeded) are compared
through generation/fitness/log/hall-of-fame/final candidates.
Log.dump/load is covered in test_addons_more_parity.py (text form).
Not ported: `time.perf_counter` runtime/feedback options.
"""

from __future__ import annotations

import random

from ezdxf.addons import genetic_algorithm as ga

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


MUTATIONS = {
    "flip": lambda b: ga.FlipMutate(),
    "neighbor": lambda b: ga.NeighborSwapMutate(),
    "random": lambda b: ga.RandomSwapMutate(),
    "reverse": lambda b: ga.ReverseMutate(b),
    "scramble": lambda b: ga.ScrambleMutate(b),
}
MATES = {
    "1p": ga.Mate1pCX,
    "2p": ga.Mate2pCX,
    "uniform": ga.MateUniformCX,
    "ordered": ga.MateOrderedCX,
}


def make_dna(kind, values, max_=0):
    if kind == "float":
        return ga.FloatDNA(values)
    if kind == "bit":
        return ga.BitDNA(values)
    if kind == "unique":
        return ga.UniqueIntDNA(values)
    if kind == "uniquelen":
        return ga.UniqueIntDNA(values)  # int -> range(values)
    return ga.IntegerDNA(values, max_)


def random_dna(kind, length, max_=0):
    if kind == "float":
        return ga.FloatDNA.random(length)
    if kind == "bit":
        return ga.BitDNA.random(length)
    if kind == "unique":
        return ga.UniqueIntDNA.random(length)
    return ga.IntegerDNA.random(length, max_)


def dna_state(d):
    return [[float(v) for v in d._data], d.fitness, d.is_valid]


def make_selection(kind, arg):
    if kind == "roulette":
        return ga.RouletteSelection(negative_values=arg)
    if kind == "rank":
        return ga.RankBasedSelection()
    return ga.TournamentSelection(arg)


def run_op(st, op):
    name = op[0]
    dnas = st["dnas"]
    if name == "seed":
        random.seed(op[1])
        return None
    if name == "new":
        dnas.append(make_dna(*op[1:]))
        return len(dnas) - 1
    if name == "random":
        dnas.append(random_dna(*op[1:]))
        return len(dnas) - 1
    if name == "state":
        return dna_state(dnas[op[1]])
    if name == "get":
        return float(dnas[op[1]][op[2]])
    if name == "set":
        dnas[op[1]][op[2]] = op[3]
        return None
    if name == "slice":
        return [float(v) for v in dnas[op[1]][op[2]:op[3]]]
    if name == "setslice":
        dnas[op[1]][op[2]:op[3]] = op[4]
        return None
    if name == "reset":
        dnas[op[1]].reset(op[2])
        return None
    if name == "flip":
        dnas[op[1]].flip_mutate_at(op[2])
        return None
    if name == "fitness":
        dnas[op[1]].fitness = op[2]
        return None
    if name == "copy":
        dnas.append(dnas[op[1]].copy())
        return len(dnas) - 1
    if name == "mutate":
        MUTATIONS[op[2]](op[3]).mutate(dnas[op[1]], op[4])
        return None
    if name == "mate":
        MATES[op[3]]().recombine(dnas[op[1]], dnas[op[2]])
        return None
    if name == "2pcx":
        ga.recombine_dna_2pcx(dnas[op[1]], dnas[op[2]], op[3], op[4])
        return None
    if name == "ocx1":
        ga.recombine_dna_ocx1(dnas[op[1]], dnas[op[2]], op[3], op[4])
        return None
    if name == "hof_new":
        st["hof"] = ga.HallOfFame(op[1])
        return None
    if name in ("hof_add", "hof_get", "hof_iter", "hof_purge", "hof_len"):
        hof = st["hof"]
        ids = {id(d): i for i, d in enumerate(dnas)}
        if name == "hof_add":
            hof.add(dnas[op[1]])
            return None
        if name == "hof_get":
            return [ids[id(d)] for d in hof.get(op[1])]
        if name == "hof_iter":
            return [ids[id(d)] for d in hof]
        if name == "hof_purge":
            hof.purge()
            return None
        return len(hof._unique_entries)
    if name == "select":
        sel = make_selection(op[1], op[2])
        sel.reset([dnas[i] for i in op[3]])
        ids = {id(d): i for i, d in enumerate(dnas)}
        return [ids[id(d)] for d in sel.pick(op[4])]
    if name == "threshold":
        cands = [ga.BitDNA([]) for _ in op[1]]
        for c, f in zip(cands, op[1]):
            c.fitness = f
        return [c.fitness for c in ga.threshold_filter(cands, op[2], op[3])]
    raise AssertionError(name)


def script(ops):
    random.seed(0)  # scripts without an explicit seed op stay deterministic
    st = {"dnas": [], "hof": None}
    out = []
    try:
        for op in ops:
            out.append(run_op(st, op))
    except (ValueError, TypeError, IndexError, ZeroDivisionError) as e:
        return {"error": type(e).__name__}
    return out


# --- upstream TestFloatDNAZeroOne ------------------------------------------
case("script", [["new", "float", [1.0] * 20], ["state", 0]])
case("script", [["new", "float", [-0.1] * 20]])
case("script", [["new", "float", [1.1] * 20]])
case("script", [["new", "float", [0, 0.1, 0.2, 0.3, 0.4]], *[["flip", 0, i] for i in range(5)], ["state", 0]])
case("script", [["new", "float", [0.0] * 20], ["reset", 0, [0.5] * 20], ["get", 0, 7], ["state", 0]])
case("script", [["new", "float", []], ["reset", 0, [0, 0, -1]]])
case("script", [["new", "float", []], ["reset", 0, [2, 2, 2, 2, 2]]])
case("script", [["seed", 1], ["random", "float", 20], ["state", 0]])
case("script", [["new", "float", [0.0] * 20], ["setslice", 0, -3, 20, [0.1, 0.2, 0.3]], ["slice", 0, -3, 20], ["state", 0]])
# --- BitDNA ---------------------------------------------------------------
case("script", [["new", "bit", [1] * 20], ["state", 0]])
case("script", [["new", "bit", [1] * 20], ["reset", 0, [False] * 20], ["get", 0, 7], ["state", 0]])
case("script", [["seed", 2], ["random", "bit", 20], ["state", 0]])
case("script", [["new", "bit", [1] * 20], ["setslice", 0, -3, 20, [False] * 3], ["slice", 0, -4, 20]])
case("script", [["new", "bit", [0, 2, 0.0, -1]], ["state", 0], ["flip", 0, 0], ["flip", 0, -1], ["state", 0]])
# --- UniqueIntDNA ------------------------------------------------------------
case("script", [["new", "uniquelen", 10], ["state", 0]])
case("script", [["new", "unique", [0, 1, 2, 3]], ["state", 0]])
case("script", [["new", "unique", [0, 1, 2, 2]]])
case("script", [["new", "uniquelen", 10], ["reset", 0, list(range(9, -1, -1))], ["get", 0, 0], ["get", 0, 9], ["state", 0]])
case("script", [["seed", 3], ["random", "unique", 10], ["state", 0]])
case("script", [["new", "uniquelen", 10], ["setslice", 0, -3, 10, [1, 2, 3]], ["slice", 0, -4, 10], ["state", 0]])
case("script", [["new", "uniquelen", 3], ["flip", 0, 0]])
case("script", [["new", "uniquelen", 3], ["get", 0, 3]])
case("script", [["new", "uniquelen", 3], ["get", 0, -4]])
case("script", [["new", "uniquelen", 3], ["set", 0, 3, 1]])
case("script", [["new", "uniquelen", 3], ["get", 0, -1], ["set", 0, -1, 7], ["state", 0]])
case("script", [["new", "uniquelen", 10], ["new", "uniquelen", 10], ["reset", 1, list(range(9, -1, -1))],
                ["ocx1", 0, 1, 0, 3], ["state", 0], ["state", 1]])
for _i1, _i2 in [(0, 3), (3, 7), (7, 9), (0, 9), (0, 0), (8, 8), (9, 9), (10, 11), (5, 2), (-3, 4), (2, -2)]:
    case("script", [["seed", 4], ["random", "unique", 10], ["random", "unique", 10],
                    ["ocx1", 0, 1, _i1, _i2], ["state", 0], ["state", 1]])
    case("script", [["seed", 4], ["random", "unique", 10], ["random", "unique", 10],
                    ["2pcx", 0, 1, _i1, _i2], ["state", 0], ["state", 1]])
# --- IntegerDNA ------------------------------------------------------------
case("script", [["new", "integer", [0, 1, 2, 3, 4], 5], ["state", 0]])
case("script", [["new", "integer", [0, 1, 2, 3, 5], 5]])
case("script", [["new", "integer", [0, 1, 2, 3, 4], 5], *[["flip", 0, i] for i in range(5)], ["state", 0]])
case("script", [["new", "integer", [0, 1, 2, 3, 4, 0, 1, 2, 3, 4], 5], ["reset", 0, [4, 3, 2, 1, 0, 1, 2, 3, 2, 1]],
                ["get", 0, 0], ["get", 0, 9], ["state", 0]])
case("script", [["seed", 5], ["random", "integer", 10, 5], ["state", 0]])
case("script", [["seed", 5], ["random", "integer", 10, 0]])
# --- HallOfFame --------------------------------------------------------------
_hof_fill = [["seed", 6]] + [["random", "bit", 5] for _ in range(9)] + \
            [["fitness", i, 0.1 * (i + 1)] for i in range(9)]
case("script", _hof_fill + [["hof_new", 3]] + [["hof_add", i] for i in range(9)] + [["hof_iter"], ["hof_get", 2], ["hof_get", 9]])
case("script", _hof_fill + [["hof_new", 3]] + [["hof_add", i] for i in range(9)] + [["hof_len"], ["hof_purge"], ["hof_len"], ["hof_iter"]])
case("script", _hof_fill[:10] + [["fitness", i, -0.1 * (i + 1)] for i in range(9)] + [["hof_new", 3]] +
     [["hof_add", i] for i in range(9)] + [["hof_get", 2], ["hof_iter"]])
case("script", _hof_fill + [["fitness", 3, 0.5], ["fitness", 4, 0.5], ["hof_new", 5]] +
     [["hof_add", i] for i in range(9)] + [["hof_iter"], ["hof_len"], ["hof_purge"], ["hof_iter"]])  # same-key replace
# --- mutations -----------------------------------------------------------------
case("script", [["new", "uniquelen", 10], ["mutate", 0, "reverse", 3, 1.0], ["state", 0]])
case("script", [["new", "uniquelen", 10], ["mutate", 0, "scramble", 5, 1.0], ["state", 0]])
for _seed in range(6):
    for _m, _bits in (("flip", 0), ("neighbor", 0), ("random", 0), ("reverse", 3), ("reverse", 0), ("scramble", 4), ("scramble", -2)):
        _kind = ["bit", "bit", "unique", "unique", "unique", "unique", "unique"]
        _k = "bit" if _m == "flip" else "unique"
        case("script", [["seed", _seed], ["random", _k, 12], ["mutate", 0, _m, _bits, 0.3], ["state", 0],
                        ["mutate", 0, _m, _bits, 1.0], ["state", 0]])
case("script", [["new", "float", [0.2, 0.4]], ["mutate", 0, "flip", 0, 1.0], ["state", 0]])
case("script", [["new", "integer", [1, 2, 3], 5], ["mutate", 0, "flip", 0, 1.0], ["state", 0]])
case("script", [["new", "uniquelen", 5], ["mutate", 0, "flip", 0, 1.0]])
case("script", [["new", "uniquelen", 2], ["mutate", 0, "reverse", 3, 1.0]])  # randrange(<=0)
case("script", [["new", "bit", []], ["mutate", 0, "random", 0, 1.0], ["state", 0]])
# --- mates ---------------------------------------------------------------------
for _seed in range(6):
    for _m in ("1p", "2p", "uniform", "ordered"):
        _k = "unique" if _m == "ordered" else "bit"
        case("script", [["seed", _seed], ["random", _k, 15], ["random", _k, 15], ["mate", 0, 1, _m],
                        ["state", 0], ["state", 1]])
case("script", [["new", "bit", []], ["new", "bit", []], ["mate", 0, 1, "2p"]])
# --- selection ---------------------------------------------------------------
_sel_fill = [["seed", 7]] + [["random", "bit", 4] for _ in range(6)]
for _seed in (42, 1, 99):
    for _sel, _arg, _fits in (
        ("roulette", False, [1, 10000, 3, 4.5, 0.25, 7]),
        ("roulette", True, [-10000, -1, -3, 0, -4.5, -7]),
        ("rank", None, [1, 10000, 3, 4.5, 0.25, 7]),
        ("rank", None, [3, 3, 3, 1, 1, 2]),
        ("tournament", 2, [0, 1, 2, 3, 4, 5]),
        ("tournament", 3, [5, 5, 1, 2, 5, 2]),
        ("tournament", 0, [5, 5, 1, 2, 5, 2]),
    ):
        case("script", _sel_fill + [["fitness", i, f] for i, f in enumerate(_fits)] +
             [["seed", _seed], ["select", _sel, _arg, list(range(6)), 20], ["select", _sel, _arg, [0, 1], 3]])
case("script", _sel_fill + [["fitness", i, 0] for i in range(6)] + [["select", "roulette", False, list(range(6)), 2]])
case("script", _sel_fill + [["fitness", i, 0] for i in range(6)] + [["select", "roulette", True, list(range(6)), 2]])
case("script", _sel_fill + [["select", "roulette", False, [], 2]] if False else
     [["select", "tournament", 2, [], 2]])
# --- threshold_filter -------------------------------------------------------
case("script", [["threshold", list(range(100)), 99, 0.1]])
case("script", [["threshold", [-i for i in range(100)], 0.0, 0.1]])
case("script", [["threshold", [-3, -1, -2.5], -1, 0.5]])
case("script", [["threshold", [], 0.0, 0.5]])
case("script", [["threshold", [1, 2, 3], 3, 0.0]])

# --- full optimizer runs ----------------------------------------------------
class Evaluator(ga.Evaluator):
    def __init__(self, kind):
        self.kind = kind

    def evaluate(self, dna):
        if self.kind == "dummy":
            return 0.5
        if self.kind == "ratio":
            return sum(dna) / len(dna)
        if self.kind == "alt":  # position weighted bit fitness
            return sum((i + 1) * int(v) for i, v in enumerate(dna)) / (len(dna) * (len(dna) + 1) / 2)
        if self.kind == "tsp":  # unique ints, negative cost
            return -sum(abs(dna[i] - dna[i - 1]) for i in range(len(dna)))
        raise AssertionError(self.kind)


def run_optimizer(spec):
    # spec: dict with seed, dna [kind, n, length, max], eval, max_generations, options
    random.seed(spec["seed"])
    try:
        kind, n, length, max_ = spec["dna"]
        opt = ga.GeneticOptimizer(Evaluator(spec["eval"]), spec["max_generations"], spec.get("max_fitness", 1.0))
        o = spec.get("options", {})
        if "max_stagnation" in o:
            opt.max_stagnation = o["max_stagnation"]
        if "crossover_rate" in o:
            opt.crossover_rate = o["crossover_rate"]
        if "mutation_rate" in o:
            opt.mutation_rate = o["mutation_rate"]
        if "elitism" in o:
            opt.elitism = o["elitism"]
        if "threshold" in o:
            opt.threshold = o["threshold"]
        if "selection" in o:
            opt.selection = make_selection(*o["selection"])
        if "mate" in o:
            opt.mate = MATES[o["mate"]]()
        if "mutation" in o:
            opt.mutation = MUTATIONS[o["mutation"][0]](o["mutation"][1])
        if "reset_fitness" in o:
            opt.reset_fitness(o["reset_fitness"])
        if kind == "bit":
            cands = ga.BitDNA.n_random(n, length)
        elif kind == "unique":
            cands = ga.UniqueIntDNA.n_random(n, length)
        elif kind == "float":
            cands = ga.FloatDNA.n_random(n, length)
        else:
            cands = ga.IntegerDNA.n_random(n, length, max_)
        opt.add_candidates(cands)
        out = [opt.is_executed, opt.count]
        opt.execute()
        out.append(opt.is_executed)
        out += [
            opt.generation,
            opt.best_fitness,
            [float(v) for v in opt.best_dna],
            opt.stagnation,
            [[e.fitness, e.avg_fitness] for e in opt.log.entries],
            [d.fitness for d in opt.hall_of_fame],
            [[float(v) for v in d] for d in opt.candidates],
        ]
        for again in (lambda: opt.execute(), lambda: opt.add_candidates([])):
            try:
                again()
                out.append("no error")
            except TypeError as e:
                out.append({"error": type(e).__name__})
        return out
    except (ValueError, TypeError, IndexError, ZeroDivisionError) as e:
        return {"error": type(e).__name__}


def opt_case(seed, dna, ev, gens, max_fitness=1.0, **options):
    case("optimizer", {"seed": seed, "dna": dna, "eval": ev, "max_generations": gens,
                       "max_fitness": max_fitness, "options": options})


# upstream: DummyEvaluator, 20 BitDNA of length 9, 10 generations
opt_case(1, ["bit", 20, 9, 0], "dummy", 10)
opt_case(1, ["bit", 20, 9, 0], "dummy", 100)
opt_case(1, ["bit", 20, 9, 0], "dummy", 0)  # ValueError
opt_case(1, ["bit", 20, 9, 0], "dummy", 5, max_fitness=0.5)
for _seed in (1, 2, 3):
    opt_case(_seed, ["bit", 20, 16, 0], "ratio", 30)
    opt_case(_seed, ["bit", 20, 16, 0], "alt", 30, 2.0)
    opt_case(_seed, ["bit", 12, 16, 0], "alt", 25, 2.0, selection=["rank", None])
    opt_case(_seed, ["bit", 12, 16, 0], "ratio", 25, selection=["tournament", 3], mate="uniform", elitism=0)
    opt_case(_seed, ["bit", 12, 16, 0], "ratio", 25, threshold=0.5, mate="1p", mutation_rate=0.05, crossover_rate=0.9)
    opt_case(_seed, ["bit", 11, 10, 0], "alt", 25, 2.0, max_stagnation=3, elitism=1, mutation_rate=0.0, crossover_rate=0.0)
    opt_case(_seed, ["unique", 16, 10, 0], "tsp", 40, 1.0, reset_fitness=-1e99, selection=["roulette", True],
             mate="ordered", mutation=["random", 0], mutation_rate=0.05)
    opt_case(_seed, ["unique", 16, 10, 0], "tsp", 40, 1.0, reset_fitness=-1e99, selection=["roulette", True],
             mate="ordered", mutation=["reverse", 3], mutation_rate=0.1, threshold=0.2)
    opt_case(_seed, ["unique", 16, 10, 0], "tsp", 40, 1.0, reset_fitness=-1e99, selection=["tournament", 2],
             mate="ordered", mutation=["scramble", 3], mutation_rate=0.1)
    opt_case(_seed, ["unique", 15, 9, 0], "tsp", 30, 1.0, reset_fitness=-1e99, selection=["rank", None],
             mate="ordered", mutation=["neighbor", 0], mutation_rate=0.05, elitism=3)
    opt_case(_seed, ["integer", 14, 8, 5], "ratio", 20, 100.0, mutation_rate=0.1, mate="2p")
    opt_case(_seed, ["float", 14, 8, 0], "ratio", 20, 100.0, mutation_rate=0.1, mate="uniform")
opt_case(1, ["bit", 0, 9, 0], "dummy", 4)  # no candidates (prints, then picks from nothing)
opt_case(1, ["bit", 6, 9, 0], "ratio", 10, selection=["roulette", False], elitism=0, threshold=0.99)


def python_expected(c: dict):
    if c["fn"] == "script":
        return script(c["args"][0])
    if c["fn"] == "optimizer":
        return run_optimizer(c["args"][0])
    raise AssertionError(c["fn"])


def test_genetic_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-addons", "addons_runner")
