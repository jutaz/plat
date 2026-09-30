# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Bezier3P / Bezier4P (3D) and the cubic arc helpers against Rust.

Mirrors `test_630a_bezier4p_base`, `test_630b_bezier4p_functions` and
`test_632_bezier3p`. Python is the oracle, exceptions are compared by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import (
    Bezier3P,
    Bezier4P,
    Matrix44,
    Vec3,
    cubic_bezier_arc_parameters,
    cubic_bezier_from_arc,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


rnd = random.Random(55)


def rv():
    return [rnd.uniform(-5, 5) for _ in range(3)]


CUBICS = [
    [[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0]],
    [[1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1]],
    [[100, 100, 0], [101, 102, 0], [103, 102, 1], [104, 100, 0]],
    [[0, 0, 0], [1, 2, 0], [3, 2, 0]],
] + [[rv() for _ in range(4)] for _ in range(5)]
QUADS = [
    [[0, 0, 0], [1, 2, 0], [3, 0, 0]],
    [[2, 2, 2], [2, 2, 2], [2, 2, 2]],
    [[50, 50, 0], [51, 52, 0], [53, 50, 1]],
    [[0, 0, 0], [1, 2, 0]],
] + [[rv() for _ in range(3)] for _ in range(5)]
MATRIX = Matrix44.chain(Matrix44.z_rotate(0.7), Matrix44.translate(1, 2, 3), Matrix44.scale(2, 1, 3))
MAT = list(MATRIX)

for fn, curves in (("bezier4p", CUBICS), ("bezier3p", QUADS)):
    for cps in curves:
        case(fn, cps, "control_points")
        for t in (0, 0.25, 0.5, 1, 1.5, -0.1):
            case(fn, cps, "point", t)
            case(fn, cps, "tangent", t)
        for n in (1, 4, 10, 0):
            case(fn, cps, "approximate", n)
            case(fn, cps, "length", n)
        for dist, seg in ((0.1, 4), (0.01, 4), (0.001, 2), (1.0, 1), (0.05, 0)):
            case(fn, cps, "flattening", dist, seg)
        case(fn, cps, "reverse")
        case(fn, cps, "transform", MAT)

for s, e, n in ((0, math.pi / 2, 1), (0, math.pi, 1), (0.3, 5.0, 1), (0, math.tau, 1), (0, math.tau, 8),
                (1, 1.5, 3), (1, 1, 1), (2, 1, 1), (0, 1, 0)):
    case("cubic_bezier_arc_parameters", s, e, n)
for c, r, s, e, n in (([0, 0, 0], 1, 0, 360, 1), ([1, 2, 3], 2.5, 30, 120, 1), ([0, 0, 0], 1, 300, 60, 2),
                      ([0, 0, 0], 1, 45, 45, 1), ([0, 0, 0], 1, -90, 90, 4), ([0, 0, 0], 1, 0, 0, 1),
                      ([0, 0, 0], 1, 90, 0, 1), ([0, 0, 0], 1, 0, 90, 0)):
    case("cubic_bezier_from_arc", c, r, s, e, n)


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(fn, a):
    if fn in ("bezier3p", "bezier4p"):
        cls = Bezier3P if fn == "bezier3p" else Bezier4P
        b = cls(Vec3.list(a[0]))
        op = a[1]
        if op == "control_points":
            return _v(b.control_points)
        if op in ("point", "tangent"):
            return _v(getattr(b, op)(a[2]))
        if op == "approximate":
            return _v(list(b.approximate(a[2])))
        if op == "length":
            return b.approximated_length(a[2])
        if op == "flattening":
            return _v(list(b.flattening(a[2], a[3])))
        if op == "reverse":
            return _v(b.reverse().control_points)
        if op == "transform":
            return _v(b.transform(Matrix44(a[2])).control_points)
    if fn == "cubic_bezier_arc_parameters":
        return _v(list(cubic_bezier_arc_parameters(*a)))
    if fn == "cubic_bezier_from_arc":
        return _v([b.control_points for b in cubic_bezier_from_arc(*a)])
    raise AssertionError((fn, a))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}


def test_bezier_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
