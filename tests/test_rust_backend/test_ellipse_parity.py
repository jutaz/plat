# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ConstructionEllipse` + module helpers against Rust.

Mirrors `test_648_construction_ellipse` and `test_650_elliptic_arc_span`.
Python is the oracle, exceptions are compared by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Matrix44, Vec3
from ezdxf.math.ellipse import (
    ConstructionEllipse,
    angle_to_param,
    mid_param,
    minor_axis,
    param_to_angle,
    rytz_axis_construction,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


rnd = random.Random(99)


def rv(scale=5):
    return [round(rnd.uniform(-scale, scale), 3) for _ in range(3)]


SPECS = [
    [[0, 0, 0], [1, 0, 0], [0, 0, 1], 1, 0, math.tau],
    [[1, 2, 3], [4, 3, 0], [0, 0, -1], 0.7, 0, math.tau],
    [[0, 0, 0], [3, 0, 0], [0, 0, 1], 0.5, 0, math.pi],
    [[0, 0, 0], [3, 0, 0], [0, 0, 1], 2.0, 0, math.pi],
    [[0, 0, 0], [3, 0, 0], [0, 0, 1], 0.0, 0, math.pi],
    [[0, 0, 0], [3, 0, 0], [0, 0, 1], 1e-7, 0.5, 2.5],
    [[0, 0, 0], [0, 0, 0], [0, 0, 1], 1, 0, math.tau],
    [[0, 0, 0], [1, 0, 0], [0, 0, 0], 1, 0, math.tau],
    [[0, 0, 0], [1, 0, 0], [0, 0, 1], 1, 0, math.tau, False],
    [[1, 1, 1], [2, 0, 0], [0, 1, 0], 0.4, -math.pi / 2, math.pi / 2],
] + [[[round(x, 3) for x in rv(3)], [round(x, 3) for x in rv(3)], [0, 0, 1],
      round(rnd.uniform(0.1, 2), 3), round(rnd.uniform(0, 6.28), 3), round(rnd.uniform(0, 6.28), 3)]
     for _ in range(5)]

OPS = [
    [],
    [["swap_axis"]],
    [["transform", list(Matrix44.scale(2, 2, 2))]],
    [["transform", list(Matrix44.scale(2, 1, 1))]],
    [["transform", list(Matrix44.translate(1, 2, 3))]],
    [["transform", list(Matrix44.chain(Matrix44.z_rotate(0.7), Matrix44.scale(2, 1, 1)))]],
    [["transform", list(Matrix44.scale(-2, 1, 1))]],
    [["swap_axis"], ["transform", list(Matrix44.scale(1, 2, 3))]],
]
MAT4 = "transform"

for spec in SPECS:
    for ops in OPS:
        for q in ("props", "start_point", "end_point", "dxfattribs", "main_axis_points", "to_ocs"):
            case("ellipse", spec, ops, q)
        for n in (2, 3, 7, 1):
            case("ellipse", spec, ops, "params", n)
        case("ellipse", spec, ops, "vertices", [0, 0.7, math.pi, 6.0])
        case("ellipse", spec, ops, "tangents", [0, 0.7, math.pi, 6.0])
        case("ellipse", spec, ops, "params_from_vertices", [[3, 0, 0], [0, 1, 0], [1, 1, 1]])
        for dist, seg in ((0.1, 4), (0.35, 2), (0.01, 2)):
            case("ellipse", spec, ops, "flattening", [dist, seg])

for c, r, ext, s, e, ccw in [
    ([0, 0, 0], 1, [0, 0, 1], 0, 360, True),
    ([2, 2, 2], 3, [0, 0, 1], 30, 120, True),
    ([0, 0, 0], 1, [0, 0, -1], 300, 60, True),
    ([0, 0, 0], -2, [0, 0, 1], 0, 360, True),
    ([0, 0, 0], 1, [0, 0, 0], 0, 360, True),
    ([0, 0, 0], 1, [0, 0, 1], 45, 45, True),
    ([0, 0, 0], 1, [0, 0, 1], 0, 360, False),
]:
    case("ellipse_from_arc", c, r, ext, s, e, ccw)

for ratio, ang in [(1, 0.5), (0.5, 1.0), (0.25, 2.0), (0, 0.5), (1e-6, 5.0)]:
    case("ellipse_angle_to_param", ratio, ang)
    case("ellipse_param_to_angle", ratio, ang)
for s, e in [(0, 1), (2, 1), (0, math.tau)]:
    case("ellipse_mid_param", s, e)
for maj, ext, r in [([4, 0, 0], [0, 0, 1], 0.5), ([1, 0, 0], [0, 1, 0], 1.0), ([1, 0, 0], [1, 0, 0], 0.5)]:
    case("ellipse_minor_axis", maj, ext, r)
for d1, d2 in [([3, 0, 0], [0, 2, 0]), ([2, 1, 0], [-1, 2, 0]), ([1, 0, 0], [1, 0, 0]), ([0, 0, 0], [0, 0, 0]),
               ([1, 1, 1], [2, 2, 2]), [rv(), rv()]]:
    case("ellipse_rytz", d1, d2)


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _spec(e):
    return [_v(e.center), _v(e.major_axis), _v(e.extrusion), e.ratio, e.start_param, e.end_param]


def _dispatch(fn, a):
    if fn == "ellipse":
        e = ConstructionEllipse(*a[0])
        for name, *vals in a[1]:
            if name == "swap_axis":
                e.swap_axis()
            elif name == "transform":
                e.transform(Matrix44(vals[0]))
        q = a[2]
        if q == "props":
            return [_spec(e), _v(e.minor_axis), e.param_span]
        if q in ("start_point", "end_point"):
            return _v(getattr(e, q))
        if q == "dxfattribs":
            d = e.dxfattribs()
            return {"center": _v(d["center"]), "major_axis": _v(d["major_axis"]),
                    "extrusion": _v(d["extrusion"]), "ratio": d["ratio"],
                    "start_param": d["start_param"], "end_param": d["end_param"]}
        if q == "main_axis_points":
            return _v(list(e.main_axis_points()))
        if q == "params":
            return list(e.params(a[3]))
        if q == "vertices":
            return _v(list(e.vertices(a[3])))
        if q == "tangents":
            return _v(list(e.tangents(a[3])))
        if q == "params_from_vertices":
            return list(e.params_from_vertices(Vec3.list(a[3])))
        if q == "flattening":
            return _v(list(e.flattening(a[3][0], a[3][1])))
        if q == "to_ocs":
            return _spec(e.to_ocs())
    if fn == "ellipse_from_arc":
        return _spec(ConstructionEllipse.from_arc(*a))
    if fn == "ellipse_angle_to_param":
        return angle_to_param(*a)
    if fn == "ellipse_param_to_angle":
        return param_to_angle(*a)
    if fn == "ellipse_mid_param":
        return mid_param(*a)
    if fn == "ellipse_minor_axis":
        return _v(minor_axis(Vec3(a[0]), Vec3(a[1]), a[2]))
    if fn == "ellipse_rytz":
        m, n, r = rytz_axis_construction(Vec3(a[0]), Vec3(a[1]))
        return [_v(m), _v(n), r]
    raise AssertionError((fn, a))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ArithmeticError:
        return {"error": "ArithmeticError"}
    except ValueError:
        return {"error": "ValueError"}


def test_ellipse_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
