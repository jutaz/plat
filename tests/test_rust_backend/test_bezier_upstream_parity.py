# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Bezier upstream (1.5.0b1) against Rust."""

from __future__ import annotations

import math
import random

import pytest

from ezdxf.math import (
    Bezier3P,
    Bezier4P,
    Matrix44,
    Vec3,
    cubic_bezier_arc_parameters,
    cubic_bezier_from_arc,
    ConstructionEllipse,
)

from ._bridge import assert_parity

cybez = pytest.importorskip("ezdxf.acc.bezier4p")


def _num(x):
    if isinstance(x, str):
        if x == "nan":
            return float("nan")
        if x == "inf":
            return float("inf")
        if x == "-inf":
            return float("-inf")
    return x


def _norm(o):
    if isinstance(o, float):
        if math.isnan(o):
            return "nan"
        if math.isinf(o):
            return "inf" if o > 0 else "-inf"
        return o
    if isinstance(o, list):
        return [_norm(x) for x in o]
    if isinstance(o, tuple):
        return [_norm(x) for x in o]
    return o


def _nums(o):
    if isinstance(o, list):
        return [_nums(x) for x in o]
    if isinstance(o, tuple):
        return [_nums(x) for x in o]
    return _num(o)

MATH_CASES: list[dict] = []
TOOL_CASES: list[dict] = []


def mcase(fn: str, *args) -> None:
    MATH_CASES.append({"id": f"{fn}:{len(MATH_CASES)}", "fn": fn, "args": list(args)})


def tcase(fn: str, *args) -> None:
    TOOL_CASES.append({"id": f"{fn}:{len(TOOL_CASES)}", "fn": fn, "args": list(args)})


def case(fn, *a):
    mcase(fn, *a)


def _v(value):
    if isinstance(value, Vec3):
        return [_norm(value.x), _norm(value.y), _norm(value.z)]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return _norm(value)


rnd = random.Random(7)


def rv():
    return [rnd.uniform(-5, 5) for _ in range(3)]


def mkcps(n, special=None):
    if special == "equal":
        p = [1.0, 2.0, 3.0]
        return [p[:] for _ in range(n)]
    if special == "line":
        return [[i, 2 * i, 3 * i] for i in range(n)]
    if special == "small":
        return [[1e-300 * (i + 1), 0, 0] for i in range(n)]
    if special == "large":
        return [[1e300 if i == 0 else 0.0, 0, 0] for i in range(n)]
    if special == "nan":
        return [["nan", 0, 0] for _ in range(n)]
    if special == "inf":
        return [["inf", 0, 0] for _ in range(n)]
    return [rv() for _ in range(n)]


SPECIALS = [None, "equal", "line", "small", "large", "nan", "inf"]
for clsname, n in (("bezier3p", 3), ("bezier4p", 4)):
    for sp in SPECIALS:
        cps = mkcps(n, sp)
        cps2d = [[p[0], p[1]] for p in cps]
        for c in (cps, cps2d):
            mcase(clsname, c, "control_points")
            for t in (0, 0.25, 0.5, 1, 1.5, -0.1, "nan", "inf", "-inf"):
                mcase(clsname, c, "point", t)
                mcase(clsname, c, "tangent", t)
            for nseg in (1, 4, 0, -1, 1000001):
                mcase(clsname, c, "approximate", nseg)
                mcase(clsname, c, "length", nseg)
            for dist, seg in ((0.1, 4), (0.0, 4), (-0.1, 4), ("nan", 4), ("inf", 4), (0.05, 0), (0.05, 1)):
                mcase(clsname, c, "flattening", dist, seg)
            mcase(clsname, c, "reverse")
            MAT = list(Matrix44.chain(Matrix44.z_rotate(0.7), Matrix44.translate(1, 2, 3), Matrix44.scale(2, 1, 3)))
            mcase(clsname, c, "transform", MAT)

for s, e, n in ((0, math.pi / 2, 1), (0, math.pi, 1), (0.3, 5.0, 1), (0, math.tau, 1), (0, math.tau, 8),
                (1, 1.5, 3), (1, 1, 1), (2, 1, 1), (0, 1, 0), (0, math.tau, 1000001)):
    mcase("cubic_bezier_arc_parameters", s, e, n)
for s, e, n in (("nan", 1.0, 1), (0.0, "inf", 1), (0.0, 1.0, 0), (0.0, 1.0, -1)):
    mcase("cubic_bezier_arc_parameters", s, e, n)

for c, r, s, e, n in (([0, 0, 0], 1, 0, 360, 1), ([1, 2, 3], 2.5, 30, 120, 1), ([0, 0, 0], 1, 300, 60, 2),
                      ([0, 0, 0], 1, 45, 45, 1), ([0, 0, 0], 1, -90, 90, 4), ([0, 0, 0], 1, 0, 0, 1),
                      ([0, 0, 0], 1, 90, 0, 1), ([0, 0, 0], 1, 0, 90, 0), ([0, 0, 0], 1, 0, 720, 2)):
    mcase("cubic_bezier_from_arc", c, r, s, e, n)
mcase("cubic_bezier_from_arc", [0, 0, 0], "nan", 0, 90, 1)
mcase("cubic_bezier_from_arc", [0, 0, 0], 1, "nan", 90, 1)
mcase("cubic_bezier_from_arc", [0, 0, 0], 1, 0, "nan", 1)
mcase("cubic_bezier_from_arc", [0, 0, 0], 1, 0, 90, 0)
mcase("cubic_bezier_from_arc", [0, 0, 0], 1, 0, 90, -1)

for s, e in ((0, math.pi), (math.pi, math.tau), (0, math.tau), (-1.0, 2.0), (5.0, 1.0),
             (1.0, 1.0), (0.0, 1e-10), (7.0, 20.0), (0.3, 3.0)):
    for seg in (1, 2, 5, 0, -1):
        tcase("cy_bezier_from_ellipse", [1, 2, 0], [2, 0, 0], [0, 0, 1], 0.5, s, e, seg)
rng = random.Random(11)
for _ in range(40):
    major = [rng.uniform(-3, 3), rng.uniform(-3, 3), rng.uniform(-3, 3)]
    ext = [rng.uniform(-1, 1), rng.uniform(-1, 1), rng.uniform(-1, 1)]
    tcase("cy_bezier_from_ellipse", [rng.uniform(-5, 5) for _ in range(3)], major, ext, rng.uniform(0.1, 1.0),
          rng.uniform(-7, 7), rng.uniform(-7, 7), rng.randint(1, 6))
tcase("cy_bezier_from_ellipse", [0, 0, 0], [0, 0, 0], [0, 0, 1], 0.5, 0, 1, 1)
tcase("cy_bezier_from_ellipse", [0, 0, 0], [1, 0, 0], [0, 0, 1], "nan", 0, 1, 1)
tcase("cy_bezier_from_ellipse", [0, 0, 0], [1, 0, 0], [0, 0, 1], 0.5, "nan", 1, 1)
tcase("cy_bezier_from_ellipse", [0, 0, 0], [1, 0, 0], [0, 0, 1], 0.5, 0, "inf", 1)

# interpolation
for n in (0, 1, 2, 3, 10):
    if n == 0:
        pl = []
    elif n == 1:
        pl = [[0, 0, 0]]
    elif n == 2:
        pl = [[0, 0, 0], [1, 1, 1]]
    else:
        pl = [[float(i), float(i * i), float(i * i * i)] for i in range(n)]
    mcase("m7_curve", "interpolation", pl)
mcase("m7_curve", "interpolation", [[0, 0, 0], [0, 0, 0], [0, 0, 0]])
mcase("m7_curve", "interpolation", [[1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1]])
mcase("m7_curve", "interpolation", [["nan", 0, 0], [1, 1, 1], [2, 2, 2]])
mcase("m7_curve", "interpolation", [["inf", 0, 0], [1, 1, 1], [2, 2, 2]])

for n in (0, 1, 2, 3, 10):
    if n == 0:
        pl = []
    elif n == 1:
        pl = [[0, 0, 0]]
    elif n == 2:
        pl = [[0, 0, 0], [1, 1, 1]]
    else:
        pl = [[float(i), float(i * i), 0] for i in range(n)]
    mcase("m7_curve", "interpolation_tangents", pl, True)
    mcase("m7_curve", "interpolation_tangents", pl, False)
mcase("m7_curve", "interpolation_tangents", [[0, 0, 0], [0, 0, 0], [0, 0, 0]], True)
mcase("m7_curve", "interpolation_tangents", [["nan", 0, 0], [1, 1, 1], [2, 2, 2]], True)


def python_expected_math(c: dict):
    fn = c["fn"]
    a = _nums(c["args"])
    if fn in ("bezier3p", "bezier4p"):
        cls = Bezier3P if fn == "bezier3p" else Bezier4P
        try:
            pts = a[0]
            if all(isinstance(x, (list, tuple)) for x in pts) and len(pts) > 0 and isinstance(pts[0], (list, tuple)):
                b = cls([Vec3(p) for p in pts])
            else:
                b = cls([Vec3(x) for x in pts])
        except Exception as ex:
            return {"error": type(ex).__name__}
        op = a[1]
        try:
            if op == "control_points":
                return _v(b.control_points)
            if op in ("point", "tangent"):
                return _v(getattr(b, op)(a[2]))
            if op == "approximate":
                return _v(list(b.approximate(a[2])))
            if op == "length":
                return _norm(b.approximated_length(a[2]))
            if op == "flattening":
                return _v(list(b.flattening(a[2], a[3])))
            if op == "reverse":
                return _v(b.reverse().control_points)
            if op == "transform":
                return _v(b.transform(Matrix44(a[2])).control_points)
        except Exception as ex:
            return {"error": type(ex).__name__}
    if fn == "cubic_bezier_arc_parameters":
        try:
            return _v(list(cubic_bezier_arc_parameters(*a)))
        except Exception as ex:
            return {"error": type(ex).__name__}
    if fn == "cubic_bezier_from_arc":
        try:
            from ezdxf.math import cubic_bezier_from_arc as _f
            return _v([b.control_points for b in _f(*a)])
        except Exception as ex:
            return {"error": type(ex).__name__}
    if fn == "m7_curve":
        op = a[0]
        if op == "interpolation":
            try:
                from ezdxf.math.bezier_interpolation import cubic_bezier_interpolation
                res = list(cubic_bezier_interpolation(a[1]))
                return [[[_norm(p.x), _norm(p.y), _norm(p.z)] for p in curve.control_points] for curve in res]
            except Exception as ex:
                return {"error": type(ex).__name__}
        if op == "interpolation_tangents":
            try:
                from ezdxf.math.bezier_interpolation import tangents_cubic_bezier_interpolation
                res = tangents_cubic_bezier_interpolation(a[1], normalize=a[2])
                return [[_norm(t.x), _norm(t.y), _norm(t.z)] for t in res]
            except Exception as ex:
                return {"error": type(ex).__name__}
        raise AssertionError((fn, op, a))
    raise AssertionError((fn, a))


def python_expected_tool(c: dict):
    a = _nums(c["args"])
    try:
        center, major, ext, ratio, s, e, seg = a
        ell = ConstructionEllipse(center=center, major_axis=major, extrusion=ext,
                                  ratio=ratio, start_param=s, end_param=e)
        return [[[_norm(p.x), _norm(p.y), _norm(p.z)] for p in b.control_points]
                for b in cybez.cubic_bezier_from_ellipse(ell, seg)]
    except Exception as ex:
        return {"error": type(ex).__name__}


def test_bezier_upstream_math(tmp_path):
    assert_parity(MATH_CASES, python_expected_math, tmp_path, "dxf-math", "math_runner")


def test_bezier_upstream_tools(tmp_path):
    assert_parity(TOOL_CASES, python_expected_tool, tmp_path, "dxf-tools", "tools_runner")
