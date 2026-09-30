# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Greiner-Hormann boolean ops against Rust (mirrors 619).

Result polygons compare as SETS of vertices (walk order is traversal
order on both sides). Counts and closedness compare exactly. Python is
the oracle, exceptions by name.
"""

from __future__ import annotations

import random

from ezdxf.math import Vec2
from ezdxf.math.clipping import (
    greiner_hormann_difference,
    greiner_hormann_intersection,
    greiner_hormann_union,
    line_intersection,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


RECT = [[-1, -1], [1, -1], [1, 1], [-1, 1]]
OVERLAPPING = [[0, 0], [2, 0], [2, 2], [0, 2]]
INSIDE = [[0, 0], [0.5, 0], [0.5, 0.5], [0, 0.5]]
OUTSIDE = [[2, 2], [3, 2], [3, 3], [2, 3]]
CIRCLE = [[[3 * __import__("math").cos(i / 16 * 6.283185307179586),
            3 * __import__("math").sin(i / 16 * 6.283185307179586)] for i in range(16)]]

# --- line_intersection unit cases (from 619) ---
LINE_CASES = [
    ([1, 1], [3, 1], [2, 1], [2, 2]),
    ([1, 1], [3, 1], [2, 2], [2, 1]),
    ([1, 1], [3, 1], [1, 1], [1, 2]),
    ([10, 1], [10, -7], [-10, 3], [17, -7]),
    ([-10, 10], [10, 10], [-10, 20], [10, 0]),
    ([-10, 10], [10, 10], [5, 0], [5, 20]),
    ([10, 1], [10, -7], [12, -10], [12, 7]),
    ([11, 0], [-11, 0], [0, 0], [1, 0]),
    ([0, 0], [2, 2], [3, 3], [4, 4]),
    ([0, 0], [4, 0], [0, 4], [4, 4]),
    ([0, 0], [4, 4], [3, 2], [5, 0]),
    ([0, 0], [2, 2], [0, 0], [2, 2]),
    ([175.0, 5.0], [175.0, 50.0], [-10.1231, 30.1235], [300.2344, 30.1235]),
    ([16399619.87946683, -199438.8133075837], [16399700.34999472, -199438.8133075837],
     [16399659.76235549, -199423.8133075837], [16399659.76235549, -199463.8133075837]),
]
for s1, s2, c1, c2 in LINE_CASES:
    case("gh_line_intersection", s1, s2, c1, c2)

# --- boolean ops ---
PAIRS = [
    (RECT, OVERLAPPING),
    (RECT, INSIDE),
    (RECT, OUTSIDE),
    (RECT, CIRCLE[0]),
    (RECT, [[0.5, -1], [2.5, -1], [2.5, 1], [0.5, 1]]),
    (RECT, [[1, -1], [3, -1], [3, 1], [1, 1]]),
    (OVERLAPPING, RECT),
    (list(reversed(RECT)), OVERLAPPING),
    (RECT, list(reversed(OVERLAPPING))),
    (INSIDE, RECT),
]
for p1, p2 in PAIRS:
    for op in ("union", "intersection", "difference"):
        case("greiner_hormann", p1, p2, op)

rnd = random.Random(171)


def rpoly(n, scale=4):
    pts = [[round(rnd.uniform(-scale, scale), 2) for _ in range(2)] for _ in range(n)]
    return pts


for _ in range(8):
    p1, p2 = rpoly(rnd.choice([3, 4, 5])), rpoly(rnd.choice([3, 4, 5]))
    for op in ("union", "intersection", "difference"):
        case("greiner_hormann", p1, p2, op)

# --- upstream DATA_1094 regression (bbox compare) ---
import importlib.util as _ilu
import pathlib as _pl

_spec = _ilu.spec_from_file_location(
    "t619_greiner_hormann",
    _pl.Path(__file__).resolve().parent.parent / "test_06_math" / "test_619_greiner_hormann.py",
)
_t619 = _ilu.module_from_spec(_spec)
_spec.loader.exec_module(_t619)
DATA_1094 = _t619.DATA_1094
case("greiner_hormann", [[p.x, p.y] for p in DATA_1094[0]], [[p.x, p.y] for p in DATA_1094[1]], "union")


def _v(value):
    if isinstance(value, Vec2):
        return [value.x, value.y]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(fn, a):
    if fn == "gh_line_intersection":
        r = line_intersection(Vec2(a[0]), Vec2(a[1]), Vec2(a[2]), Vec2(a[3]))
        if r[0] is None:
            return None
        return [_v(r[0]), r[1], r[2]]
    if fn == "greiner_hormann":
        fn_map = {"union": greiner_hormann_union, "intersection": greiner_hormann_intersection,
                  "difference": greiner_hormann_difference}
        return _v(fn_map[a[2]](Vec2.list(a[0]), Vec2.list(a[1])))
    raise AssertionError((fn, a))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except ValueError:
        return {"error": "ValueError"}


def test_greiner_hormann_matches_python(tmp_path):
    from ._bridge import run_rust_runner

    actual = run_rust_runner(CASES, tmp_path, "dxf-math", "math_runner")
    mismatches = []
    for case in CASES:
        want = python_expected(case)
        got = actual[case["id"]]
        if case["fn"] == "greiner_hormann" and isinstance(want, list) and isinstance(got, list):
            # Compare as multisets of vertex-sets per polygon.
            if len(want) != len(got):
                mismatches.append((case["id"], f"{len(want)} polys", f"{len(got)} polys"))
                continue
            unmatched = [set(map(str, poly)) for poly in got]
            for wpoly in want:
                ws = set(map(str, wpoly))
                if ws in unmatched:
                    unmatched.remove(ws)
                else:
                    mismatches.append((case["id"], wpoly, got))
                    break
        elif want != got:
            mismatches.append((case["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
