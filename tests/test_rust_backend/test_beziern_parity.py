# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: generic `Bezier` against Rust (mirrors `test_629_bezier`).

The `control_points` immutability test is pure Python API surface and is not
ported. Python is the oracle, exceptions are compared by name.
"""

from __future__ import annotations

import random

from ezdxf.math import Bezier, Matrix44, Vec3

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"beziern:{len(CASES)}", "fn": "beziern", "args": list(args)})


DEF2D = [(0.0, 0.0, 0.0), (3.0, 0.0, 0.0), (7.0, 10.0, 0.0), (10.0, 10.0, 0.0)]
DEF3D = [(0.0, 0.0, 0.0), (10.0, 20.0, 20.0), (30.0, 10.0, 25.0), (40.0, 10.0, 25.0), (50.0, 0.0, 30.0)]
FLAT = [(0, 0), (1, 1), (2, -1), (3, 0)]

rnd = random.Random(41)


def rcps(n):
    return [[round(rnd.uniform(-5, 5), 3) for _ in range(3)] for _ in range(n)]


CURVES = [DEF2D, DEF3D, FLAT, [(0, 0, 0), (1, 2, 3)], [(1, 1, 1)], [],
          [(0, 0, 0), (0, 0, 0), (0, 0, 0)], rcps(3), rcps(6), rcps(8)]
TS = [0.0, 0.1, 0.25, 0.5, 0.9, 0.999999, 0.9999995, 1.0, -0.1, 1.1] + [
    round(rnd.uniform(-0.2, 1.2), 4) for _ in range(8)
]
MAT = list(Matrix44.translate(1, 2, 3))

for cps in CURVES:
    case(cps, "control_points")
    for t in TS:
        case(cps, "point", t)
        case(cps, "derivative", t)
    for n in (1, 4, 10, 40, 0, -1):
        case(cps, "approximate", n)
        case(cps, "params", n)
    for dist, seg in ((1.0, 4), (0.1, 4), (0.05, 2), (0.5, 0)):
        case(cps, "flattening", dist, seg)
    case(cps, "reverse")
    case(cps, "transform", MAT)


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(a):
    b = Bezier(Vec3.list(a[0]) if a[0] else [])
    op = a[1]
    if op == "control_points":
        return _v(b.control_points)
    if op == "point":
        return _v(b.point(a[2]))
    if op == "derivative":
        return _v(b.derivative(a[2]))
    if op == "approximate":
        return _v(list(b.approximate(a[2])))
    if op == "params":
        return list(b.params(a[2]))
    if op == "flattening":
        return _v(list(b.flattening(a[2], a[3])))
    if op == "reverse":
        return _v(b.reverse().control_points)
    if op == "transform":
        return _v(b.transform(Matrix44(a[2])).control_points)
    raise AssertionError(op)


def python_expected(c: dict):
    try:
        return _dispatch(c["args"])
    except IndexError:
        return {"error": "IndexError"}
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}


def test_beziern_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
