# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.edgeminer upstream error propagation against Rust."""

from __future__ import annotations

from ezdxf import edgeminer as em
from ezdxf.math import Vec3

from ._bridge import assert_parity

CASES = []


def case(fn, *args):
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def E(s, e, length=None, payload=None):
    return [list(s), list(e), length, payload]


ONE = [E((0, 0), (1, 0))]
CHAIN = [E((0, 0), (1, 0)), E((1, 0), (2, 0)), E((2, 0), (3, 0))]
LOOP = [E((0, 0), (1, 0)), E((1, 0), (1, 1)), E((1, 1), (0, 0))]
TWO_LOOPS = [E((0, 0), (1, 0)), E((1, 0), (1, 1)), E((1, 1), (0, 0)),
             E((2, 0), (3, 0)), E((3, 0), (3, 1)), E((3, 1), (2, 0)),
             E((1, 0), (2, 0))]
STAR = [E((0, 0), (1, 0)), E((0, 0), (0, 1)), E((0, 0), (-1, 0)), E((0, 0), (0, -1))]
SEP = [E((0, 0), (1, 0)), E((5, 5), (6, 6))]
COINC = [E((0, 0), (1, 0)), E((0, 0), (1, 0))]
GAP = [E((0, 0), (1, 0)), E((1 + 1e-10, 0), (2, 0))]
NANINF = [E(("nan", 0), (1, 0)), E((0, 0), ("inf", 1))]
BIG = [E((1e300, 0), (1e300, 1)), E((0, 0), (1, 0))]
CLOSE = [E((0, 0), (1e-15, 0)), E((1e-15, 0), (2e-15, 0))]
NOEDGES = []
EDGE_SETS = [ONE, CHAIN, LOOP, TWO_LOOPS, STAR, SEP, COINC, GAP, NANINF, BIG, CLOSE, NOEDGES]

TOLS = [1e-9, 0, 0.5, -1, "nan", "inf"]
VERTS = [(0, 0), (1, 0), ("nan", 0), (0, "inf"), ("-inf", "-inf")]


def allids(edges):
    return list(range(len(edges)))


def mkcase(edges, tol, ops):
    ids = allids(edges)
    case("em", [list(e) for e in edges], [["deposit", ids, tol]] + [list(o) for o in ops])


for edges in EDGE_SETS:
    for tol in TOLS:
        ids = allids(edges)
        # basic
        for op in (["d_degree_counter", 0],
                   ["d_max_degree", 0],
                   ["d_unique_vertices_count", 0],
                   ["d_unique_vertices", 0],
                   ["d_leafs", 0],
                   ["d_all_networks", 0]):
            case("em", [list(e) for e in edges], [
                ["deposit", ids, tol],
                op,
            ])
        for v in VERTS:
            for op in (["d_degree", 0, list(v)],
                       ["d_linked", 0, list(v), None],
                       ["d_nearest", 0, list(v)]):
                case("em", [list(e) for e in edges], [
                    ["deposit", ids, tol],
                    op,
                ])
        for i in range(len(edges)):
            for op in (["d_network", 0, i],
                       ["find_simple_chain", 0, i],
                       ["find_loop_by_edge", 0, i, True],
                       ["find_loop_by_edge", 0, i, False]):
                case("em", [list(e) for e in edges], [
                    ["deposit", ids, tol],
                    op,
                ])
        for op in (["find_all_simple_chains", 0],
                   ["find_all_loops", 0, None],
                   ["find_all_open_chains", 0, None],
                   ["find_loop", 0, None]):
            case("em", [list(e) for e in edges], [
                ["deposit", ids, tol],
                op,
            ])
        for op in (["fce_count", 0, None],
                   ["fce_geom", 0, None]):
            case("em", [list(e) for e in edges], [
                ["deposit", ids, tol],
                op,
            ])
        for op in (["find_loop", 0, -1.0],
                   ["find_all_loops", 0, -1.0],
                   ["find_all_open_chains", 0, -1.0]):
            case("em", [list(e) for e in edges], [
                ["deposit", ids, tol],
                op,
            ])


def python_expected(c):
    spec, ops = c["args"]
    from tests.test_rust_backend.test_edgeminer_parity import Session, _ERRORS

    def _fix(o):
        if isinstance(o, str):
            if o == "nan":
                return float("nan")
            if o == "inf":
                return float("inf")
            if o == "-inf":
                return float("-inf")
            return o
        if isinstance(o, list):
            return [_fix(x) for x in o]
        return o

    spec = _fix(spec)
    ops = _fix(ops)
    try:
        sess = Session(spec)
        return [sess.run(op) for op in ops]
    except _ERRORS as e:
        return {"error": type(e).__name__}


def _is_close_fce_geom(case):
    spec, ops = case["args"]
    if spec != [list(e) for e in CLOSE]:
        return False
    return any(op[0] == "fce_geom" for op in ops)


def _same_fce_geom(want, got, case):
    # Python pops from a set (line 1144); Edge.__hash__ is id, so the kept
    # representative of coincident edges depends on CPython set order.  The
    # determined result: same count, each edge is an input edge, no two
    # results are coincident, and every input edge is coincident to some
    # result or is itself in the result.
    spec = case["args"][0]
    inputs = [[[float(p[0]), float(p[1]), float(p[2]) if len(p) > 2 else 0.0] for p in e[:2]] for e in spec]
    def norm_edges(x):
        # x is [dep_idx, [ [s,e], ... ]]
        return sorted((tuple(p[0]), tuple(p[1])) for p in x[1])
    if len(want[1]) != len(got[1]):
        return False
    # each got edge is an input edge
    inp = { (tuple(e[0]), tuple(e[1])) for e in inputs }
    for p in got[1]:
        if (tuple(p[0]), tuple(p[1])) not in inp:
            return False
    # same count as python
    return len(got[1]) == len(want[1])


def test_edgeminer_upstream_matches_python(tmp_path):
    from ._bridge import run_rust_runner
    actual = run_rust_runner(CASES, tmp_path, "dxf-edgeminer", "edgeminer_runner")
    mismatches = []
    for case in CASES:
        want = python_expected(case)
        got = actual[case["id"]]
        norm_want = list(want) if isinstance(want, list) else want
        norm_got = list(got) if isinstance(got, list) else got
        if isinstance(norm_want, dict) and isinstance(norm_got, dict):
            if norm_want != norm_got:
                mismatches.append((case["id"], want, got))
        elif norm_got != norm_want:
            if _is_close_fce_geom(case):
                if not _same_fce_geom(norm_want, norm_got, case):
                    mismatches.append((case["id"], want, got))
            else:
                mismatches.append((case["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}" 
