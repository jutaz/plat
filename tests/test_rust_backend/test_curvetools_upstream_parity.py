# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: curvetools upstream (5e3dc6c95) against Rust."""

from __future__ import annotations

import math
import random

from ezdxf.math import (
    BSpline,
    Bezier3P,
    Bezier4P,
    Vec2,
    Vec3,
    bezier_to_bspline,
    cubic_bezier_bbox,
    cubic_bezier_from_3p,
    have_bezier_curves_g1_continuity,
    intersection_ray_cubic_bezier_2d,
    quadratic_bezier_bbox,
    quadratic_bezier_from_3p,
    quadratic_to_cubic_bezier,
    reverse_bezier_curves,
    split_bezier,
)
from ezdxf.math.curvetools import intersection_params_ray_cubic_bezier

from ._bridge import assert_parity

MATH_CASES: list[dict] = []


def mcase(fn: str, *args) -> None:
    MATH_CASES.append({"id": f"{fn}:{len(MATH_CASES)}", "fn": fn, "args": list(args)})


def _norm(x):
    if isinstance(x, float):
        if math.isnan(x):
            return "nan"
        if math.isinf(x):
            return "inf" if x > 0 else "-inf"
        return x
    if isinstance(x, (list, tuple)):
        return [_norm(v) for v in x]
    if isinstance(x, dict):
        return {k: _norm(v) for k, v in x.items()}
    return x


def _num(x):
    if isinstance(x, str):
        if x == "nan":
            return float("nan")
        if x == "inf":
            return float("inf")
        if x == "-inf":
            return float("-inf")
    return x


def _nums(x):
    if isinstance(x, list):
        return [_nums(v) for v in x]
    if isinstance(x, tuple):
        return tuple(_nums(v) for v in x)
    return _num(x)


def _v(v):
    if isinstance(v, Vec3):
        return [_norm(v.x), _norm(v.y), _norm(v.z)]
    if isinstance(v, Vec2):
        return [_norm(v.x), _norm(v.y)]
    return _norm(v)


def _vv(seq):
    return [_v(v) for v in seq]


def _vec(v):
    v = _nums(v)
    if len(v) == 2:
        return Vec2(v[0], v[1])
    return Vec3(v[0], v[1], v[2])


def _vecs(seq):
    return [_vec(v) for v in seq]


def _bez(points):
    pts = _vecs(points)
    return Bezier3P(pts) if len(pts) == 3 else Bezier4P(pts)


def _bbox(b):
    if not b.has_data:
        return None
    return [[_norm(b.extmin.x), _norm(b.extmin.y), _norm(b.extmin.z)],
            [_norm(b.extmax.x), _norm(b.extmax.y), _norm(b.extmax.z)]]


rnd = random.Random(11)

SPECIAL_NUMS = [0.0, 1.0, -1.0, 2.0, 1e-12, -1e-12, 1e300, -1e300, 1e-300, "nan", "inf", "-inf"]
BAD_T = ["nan", "inf", "-inf", -0.1, 1.1, 2.0, -1.0]
GOOD_T = [0.0, 1.0, 0.25, 0.5, 0.75, 1e-6, 1 - 1e-6]


def s3():
    return [rnd.choice(SPECIAL_NUMS) for _ in range(3)]


def p2():
    return [rnd.uniform(-10, 10), rnd.uniform(-10, 10)]


def p3():
    return [rnd.uniform(-10, 10), rnd.uniform(-10, 10), rnd.uniform(-10, 10)]


# quadratic_to_cubic_bezier
qcurves = [
    [[0, 0, 0], [1, 2, 0], [2, 0, 0]],
    [[0, 0], [1, 2], [2, 0]],
    [[1, 1, 1], [1, 1, 1], [1, 1, 1]],
    [[0, 0, 0], [0, 0, 0], [1, 1, 0]],
    [[0, 0, 0], [1, 0, 0], [2, 0, 0]],
    [[1e300, 0, 0], [0, 1e300, 0], [0, 0, 1e300]],
    [[1e-300, 0, 0], [0, 1e-300, 0], [0, 0, 1e-300]],
]
for i in range(60):
    qcurves.append([p3(), p3(), p3()])
for i in range(30):
    qcurves.append([p2(), p2(), p2()])
# bad count / bad values
qcurves.extend([[[0, 0, 0], [1, 1, 1]], [[0, 0, 0], [1, 1, 1], [2, 2, 2], [3, 3, 3]], []])
for bad in ("nan", "inf", "-inf"):
    qcurves.append([[bad, 0, 0], [1, 1, 1], [2, 2, 2]])
    qcurves.append([[0, 0, 0], [1, bad, 1], [2, 2, 2]])
    qcurves.append([[0, 0, 0], [1, 1, 1], [2, 2, bad]])
for cp in qcurves:
    mcase("m7_curve", "quadratic_to_cubic", cp)

# have_bezier_curves_g1_continuity
# simple continuity
for tol in (1e-4, 0.0, 1e-12, "nan", "inf", "-inf", -1.0):
    mcase("m7_curve", "g1", [[0, 0, 0], [1, 0, 0], [2, 0, 0]], [[2, 0, 0], [3, 0, 0], [4, 0, 0]], tol)
    mcase("m7_curve", "g1", [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]], [[3, 0, 0], [4, 0, 0], [5, 0, 0], [6, 0, 0]], tol)

base_b1 = [[0, 0, 0], [1, 1, 0], [2, 1, 0], [3, 0, 0]]
base_b2 = [[3, 0, 0], [4, -1, 0], [5, -1, 0], [6, 0, 0]]
for tol in (1e-4, 1e-6, 0.5):
    mcase("m7_curve", "g1", base_b1, base_b2, tol)
# disconnected
mcase("m7_curve", "g1", base_b1, [[3.1, 0, 0], [4, 0, 0], [5, 0, 0]], 1e-4)
# degenerate tangent
mcase("m7_curve", "g1", [[0, 0, 0], [1, 0, 0], [2, 0, 0]], [[2, 0, 0], [2, 0, 0], [3, 0, 0]], 1e-4)
mcase("m7_curve", "g1", [[0, 0, 0], [2, 0, 0], [2, 0, 0]], [[2, 0, 0], [3, 0, 0], [4, 0, 0]], 1e-4)
# wrong counts
mcase("m7_curve", "g1", [[0, 0, 0], [1, 0, 0]], [[1, 0, 0], [2, 0, 0], [3, 0, 0]], 1e-4)
# nan/inf in points/tol
for bad in ("nan", "inf", "-inf"):
    mcase("m7_curve", "g1", [[bad, 0, 0], [1, 0, 0], [2, 0, 0]], [[2, 0, 0], [3, 0, 0], [4, 0, 0]], 1e-4)
    mcase("m7_curve", "g1", [[0, 0, 0], [1, 0, 0], [2, 0, 0]], [[2, 0, 0], [3, bad, 0], [4, 0, 0]], 1e-4)
    mcase("m7_curve", "g1", base_b1, base_b2, bad)
# random
for i in range(40):
    p = p3(); q = p3(); r = p3(); s = p3()
    b1 = [p, q, r, s]
    b2 = [s, [s[0] + (s[0]-r[0]), s[1] + (s[1]-r[1]), s[2] + (s[2]-r[2])], p3(), p3()]
    mcase("m7_curve", "g1", b1, b2, 1e-4)

# reverse_bezier_curves
rev_cases = [
    [[[0, 0, 0], [1, 1, 0], [2, 0, 0]]],
    [[[0, 0, 0], [1, 1, 0], [2, 1, 0], [3, 0, 0]]],
    [[[0, 0, 0], [1, 1, 0], [2, 0, 0]], [[2, 0, 0], [3, -1, 0], [4, 0, 0]]],
    [],
]
for i in range(20):
    rev_cases.append([[[rnd.uniform(-5,5), rnd.uniform(-5,5), rnd.uniform(-5,5)] for _ in range(4)] for _k in range(3)])
# bad: wrong count, nan/inf
rev_cases.append([[[0,0,0],[1,1,1]]])
rev_cases.append([[[ "nan",0,0],[1,1,0],[2,0,0]]])
rev_cases.append([[[ "inf",0,0],[1,1,0],[2,0,0],[3,0,0]]])
for curves in rev_cases:
    mcase("m7_curve", "reverse_bezier_curves", curves)

# split_bezier
split_cases = []
base3 = [[0,0,0],[1,2,0],[2,0,0]]
base4 = [[0,0,0],[1,2,0],[3,2,0],[4,0,0]]
for t in GOOD_T + BAD_T:
    split_cases.append((base3, t))
    split_cases.append((base4, t))
for i in range(40):
    n = 3 if i % 2 == 0 else 4
    pts = [p3() for _ in range(n)]
    split_cases.append((pts, rnd.uniform(0,1)))
# bad: too few points, nan/inf in points
split_cases.append(([[0,0,0]], 0.5))
split_cases.append(([], 0.5))
split_cases.append(([["nan",0,0],[1,1,0],[2,0,0]], 0.5))
split_cases.append(([[0,0,0],["inf",1,0],[2,0,0],[3,0,0]], 0.5))
# 2D points
split_cases.append(([[0,0],[1,2],[2,0]], 0.3))
for pts, t in split_cases:
    mcase("m7_curve", "split", pts, t)

# quadratic_bezier_from_3p / cubic_bezier_from_3p
threep = [
    ([0,0,0],[1,1,0],[2,0,0]),
    ([0,0,0],[0,0,0],[2,0,0]),  # degenerate start==mid
    ([0,0,0],[2,0,0],[2,0,0]),  # degenerate mid==end
    ([0,0,0],[1,0,0],[2,0,0]),  # collinear
    ([0,0,0],[2,0,0],[1,0,0]),  # backtrack
    ([1e300,0,0],[0,1e300,0],[0,0,1e300]),
    ([1e-300,0,0],[0,1e-300,0],[0,0,1e-300]),
]
for i in range(40):
    threep.append((p3(), p3(), p3()))
for bad in ("nan","inf","-inf"):
    threep.append(([bad,0,0],[1,1,0],[2,0,0]))
    threep.append(([0,0,0],[1,bad,0],[2,0,0]))
    threep.append(([0,0,0],[1,1,0],[2,0,bad]))
# 2D
threep.append(([0,0],[1,1],[2,0]))
for a,b,c in threep:
    mcase("m7_curve", "quad_3p", a, b, c)
    mcase("m7_curve", "cubic_3p", a, b, c)

# bounding boxes
bbox_curves4 = [
    [[0,0,0],[1,2,0],[3,2,0],[4,0,0]],
    [[0,0,0],[0,0,0],[0,0,0],[0,0,0]],
    [[0,0,0],[1,0,0],[2,0,0],[3,0,0]],
    [[1e300,0,0],[0,1e300,0],[0,0,1e300],[1,1,1]],
    [[1e-300,0,0],[0,1e-300,0],[0,0,1e-300],[1,1,1]],
]
for i in range(40):
    bbox_curves4.append([p3(), p3(), p3(), p3()])
bbox_curves3 = [
    [[0,0,0],[1,2,0],[2,0,0]],
    [[0,0,0],[0,0,0],[0,0,0]],
    [[0,0,0],[1,0,0],[2,0,0]],
]
for i in range(40):
    bbox_curves3.append([p3(), p3(), p3()])
bad_tols = ["nan","inf","-inf",-1.0]
good_tols = [1e-12, 0.0, 1e-6]
for cp in bbox_curves4:
    for tol in good_tols:
        mcase("m7_curve", "cubic_bezier_bbox", cp, tol)
for cp in bbox_curves3:
    for tol in good_tols:
        mcase("m7_curve", "quadratic_bezier_bbox", cp, tol)
# bad tol / bad points / wrong count
for tol in bad_tols:
    mcase("m7_curve", "cubic_bezier_bbox", bbox_curves4[0], tol)
    mcase("m7_curve", "quadratic_bezier_bbox", bbox_curves3[0], tol)
for bad in ("nan","inf","-inf"):
    mcase("m7_curve", "cubic_bezier_bbox", [[bad,0,0],[1,1,0],[2,1,0],[3,0,0]], 1e-12)
    mcase("m7_curve", "quadratic_bezier_bbox", [[bad,0,0],[1,1,0],[2,0,0]], 1e-12)
mcase("m7_curve", "cubic_bezier_bbox", [[0,0,0],[1,1,0],[2,0,0]], 1e-12) # wrong count
mcase("m7_curve", "quadratic_bezier_bbox", [[0,0,0],[1,1,0],[2,0,0],[3,0,0]], 1e-12)

# intersection params / points
rays = [
    ((0,0),(1,0)),
    ((0,0),(0,1)),
    ((0,1),(1,1)),
    ((2,0),(2,1)),
    ((-1,-1),(2,2)),
    ((0,0),(0,0)), # zero direction
]
curves4 = [
    [[0,-1,0],[1,2,0],[2,-2,0],[3,1,0]],
    [[0,0,0],[1,0,0],[2,0,0],[3,0,0]], # collinear with ray
    [[0,0,0],[0,1,0],[0,2,0],[0,3,0]],
    [[1,-1,0],[1,1,0],[1,1,0],[1,-1,0]], # touches vertical line
    [[-1,-1,0],[0,2,0],[1,-2,0],[2,1,0]],
]
for i in range(40):
    curves4.append([p3(), p3(), p3(), p3()])
for (p0,p1), cp in [(r,c) for r in rays for c in curves4[:8]]:
    mcase("m7_curve", "ray_cubic_params", list(p0), list(p1), cp)
    mcase("m7_curve", "ray_cubic", list(p0), list(p1), cp)
# 3D points but z ignored for params (xy plane) - include z/nan z
mcase("m7_curve", "ray_cubic_params", [0,0,5],[1,0,5], [[0,-1,"nan"],[1,2,"nan"],[2,-2,"nan"],[3,1,"nan"]])
mcase("m7_curve", "ray_cubic", [0,0,5],[1,0,5], [[0,-1,"nan"],[1,2,"nan"],[2,-2,"nan"],[3,1,"nan"]])
# bad args
for bad in ("nan","inf","-inf"):
    mcase("m7_curve", "ray_cubic_params", [bad,0],[1,0], curves4[0])
    mcase("m7_curve", "ray_cubic_params", [0,0],[1,bad], curves4[0])
    mcase("m7_curve", "ray_cubic", [bad,0],[1,0], curves4[0])
    mcase("m7_curve", "ray_cubic", [0,0],[1,bad], curves4[0])
# wrong cp count
mcase("m7_curve", "ray_cubic_params", [0,0],[1,0], [[0,0,0],[1,1,0],[2,0,0]])
mcase("m7_curve", "ray_cubic", [0,0],[1,0], [[0,0,0],[1,1,0],[2,0,0]])
# more random
for i in range(40):
    cp = [p3() for _ in range(4)]
    p0 = [rnd.uniform(-2,2), rnd.uniform(-2,2)]
    ang = rnd.uniform(0, math.pi*2)
    p1 = [p0[0]+math.cos(ang), p0[1]+math.sin(ang)]
    mcase("m7_curve", "ray_cubic_params", p0, p1, cp)
    mcase("m7_curve", "ray_cubic", p0, p1, cp)

# bezier_to_bspline
b2b = [
    [[[0,0,0],[1,1,0],[2,0,0]]],
    [[[0,0,0],[1,1,0],[2,1,0],[3,0,0]]],
    [[[0,0,0],[1,1,0],[2,0,0]], [[2,0,0],[3,-1,0],[4,0,0]]],
    [[[0,0,0],[1,1,0],[2,1,0],[3,0,0]], [[3,0,0],[4,-1,0],[5,-1,0],[6,0,0]]],
    [[[0,0,0],[1,1,0],[2,0,0]], [[2,0,0],[3,-1,0],[4,-1,0],[5,0,0]]],
]
for i in range(20):
    seq = []
    x = 0.0
    for k in range(rnd.randint(1,4)):
        if k % 2 == 0:
            seq.append([[x,0,0],[x+1,1,0],[x+2,0,0]])
            x += 2
        else:
            seq.append([[x,0,0],[x+1,1,0],[x+2,1,0],[x+3,0,0]])
            x += 3
    b2b.append(seq)
# bad cases
b2b.append([]) # no curves
b2b.append([[[0,0,0],[1,1,0]]]) # wrong count
b2b.append([[[ "nan",0,0],[1,1,0],[2,0,0]]])
b2b.append([[[ "inf",0,0],[1,1,0],[2,1,0],[3,0,0]]])
# more error/nan cases for mincases
for bad in ("nan","inf","-inf"):
    b2b.append([[[bad,1,0],[1,1,0],[2,0,0]]])
    b2b.append([[[0,bad,0],[1,1,0],[2,0,0]]])
    b2b.append([[[0,0,bad],[1,1,0],[2,0,0]]])
    b2b.append([[[0,0,0],[bad,1,0],[2,0,0]]])
    b2b.append([[[0,0,0],[1,bad,0],[2,0,0]]])
    b2b.append([[[0,0,0],[1,1,bad],[2,0,0]]])
    b2b.append([[[0,0,0],[1,1,0],[bad,0,0]]])
    b2b.append([[[0,0,0],[1,1,0],[2,bad,0]]])
    b2b.append([[[0,0,0],[1,1,0],[2,0,bad]]])
    b2b.append([[[0,0,0],[1,1,0],[2,1,0],[bad,0,0]]])
    b2b.append([[[0,0,0],[1,1,0],[2,1,0],[3,bad,0]]])
for curves in b2b:
    mcase("m7_curve", "to_bspline", curves)

# extra error/nan/inf cases to satisfy mincases
for bad in ("nan","inf","-inf"):
    for t in (0.5, 0.0, 1.0):
        mcase("m7_curve", "split", [[bad,0,0],[1,1,0],[2,0,0]], t)
        mcase("m7_curve", "split", [[0,bad,0],[1,1,0],[2,0,0]], t)
        mcase("m7_curve", "split", [[0,0,bad],[1,1,0],[2,0,0]], t)
        mcase("m7_curve", "split", [[0,0,0],[1,bad,0],[2,0,0],[3,0,0]], t)
    mcase("m7_curve", "quad_3p", [bad,0,0],[1,1,0],[2,0,0])
    mcase("m7_curve", "quad_3p", [0,bad,0],[1,1,0],[2,0,0])
    mcase("m7_curve", "quad_3p", [0,0,bad],[1,1,0],[2,0,0])
    mcase("m7_curve", "cubic_3p", [bad,0,0],[1,1,0],[2,0,0])
    mcase("m7_curve", "cubic_3p", [0,bad,0],[1,1,0],[2,0,0])
    mcase("m7_curve", "cubic_3p", [0,0,bad],[1,1,0],[2,0,0])
    mcase("m7_curve", "cubic_bezier_bbox", [[0,0,0],[bad,1,0],[2,1,0],[3,0,0]], 1e-12)
    mcase("m7_curve", "cubic_bezier_bbox", [[0,0,0],[1,bad,0],[2,1,0],[3,0,0]], 1e-12)
    mcase("m7_curve", "cubic_bezier_bbox", [[0,0,0],[1,1,bad],[2,1,0],[3,0,0]], 1e-12)
    mcase("m7_curve", "quadratic_bezier_bbox", [[0,0,0],[bad,1,0],[2,0,0]], 1e-12)
    mcase("m7_curve", "quadratic_bezier_bbox", [[0,0,0],[1,bad,0],[2,0,0]], 1e-12)
    mcase("m7_curve", "quadratic_bezier_bbox", [[0,0,0],[1,1,bad],[2,0,0]], 1e-12)
    mcase("m7_curve", "reverse_bezier_curves", [[[bad,0,0],[1,1,0],[2,0,0]]])
    mcase("m7_curve", "reverse_bezier_curves", [[[0,bad,0],[1,1,0],[2,1,0],[3,0,0]]])
# wrong counts / bad t
for bad_t in ("nan","inf","-inf",-0.1,1.1):
    mcase("m7_curve", "split", [[0,0,0],[1,1,0],[2,0,0]], bad_t)
    mcase("m7_curve", "split", [[0,0,0],[1,1,0],[2,1,0],[3,0,0]], bad_t)
for bad_cp in ([], [[0,0,0]], [[0,0,0],[1,1,0]]):
    mcase("m7_curve", "quadratic_to_cubic", bad_cp)
    mcase("m7_curve", "split", bad_cp, 0.5)
for bad_cp in ([[0,0,0],[1,1,0]], [[0,0,0],[1,1,0],[2,0,0],[3,0,0],[4,0,0]]):
    mcase("m7_curve", "cubic_bezier_bbox", bad_cp, 1e-12)
for bad_cp in ([[0,0,0],[1,1,0]], [[0,0,0],[1,1,0],[2,0,0],[3,0,0],[4,0,0]]):
    mcase("m7_curve", "quadratic_bezier_bbox", bad_cp, 1e-12)



def python_expected_math(c: dict) -> dict:
    fn = c["fn"]
    a = _nums(c["args"])
    try:
        if fn == "m7_curve":
            op = a[0]
            if op == "quadratic_to_cubic":
                return _vv(quadratic_to_cubic_bezier(_bez(a[1])).control_points)
            if op == "g1":
                return have_bezier_curves_g1_continuity(_bez(a[1]), _bez(a[2]), a[3])
            if op == "reverse_bezier_curves":
                curves = [_bez(cp) for cp in a[1]]
                return [_vv(c.control_points) for c in reverse_bezier_curves(curves)]
            if op == "split":
                left, right = split_bezier(_vecs(a[1]), a[2])
                return [_vv(left), _vv(right)]
            if op == "quad_3p":
                return _vv(quadratic_bezier_from_3p(_vec(a[1]), _vec(a[2]), _vec(a[3])).control_points)
            if op == "cubic_3p":
                return _vv(cubic_bezier_from_3p(_vec(a[1]), _vec(a[2]), _vec(a[3])).control_points)
            if op == "cubic_bezier_bbox":
                return _bbox(cubic_bezier_bbox(_bez(a[1]), abs_tol=a[2]))
            if op == "quadratic_bezier_bbox":
                return _bbox(quadratic_bezier_bbox(_bez(a[1]), abs_tol=a[2]))
            if op == "ray_cubic_params":
                return _norm(intersection_params_ray_cubic_bezier(_vec(a[1]), _vec(a[2]), _vecs(a[3])))
            if op == "ray_cubic":
                return _vv(intersection_ray_cubic_bezier_2d(_vec(a[1]), _vec(a[2]), _bez(a[3])))
            if op == "to_bspline":
                curves = [_bez(cp) for cp in a[1]]
                s = bezier_to_bspline(curves)
                return [_vv(s.control_points), s.order, _norm(list(s.knots()))]
        raise AssertionError((fn, a))
    except Exception as ex:
        return {"error": type(ex).__name__}


def test_curvetools_upstream_math(tmp_path):
    assert_parity(MATH_CASES, python_expected_math, tmp_path, "dxf-math", "math_runner")
