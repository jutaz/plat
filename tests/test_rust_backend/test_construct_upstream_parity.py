# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: construct.pyx upstream (5e3dc6c95) functions against Rust."""

from __future__ import annotations

import math
import random

from ezdxf.acc import construct as pyc
from ezdxf.math import Vec2, Vec3

from ._bridge import assert_parity

rnd = random.Random(1234)
CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def _s(x: float):
    if math.isnan(x):
        return "nan"
    if math.isinf(x):
        return "inf" if x > 0 else "-inf"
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


def _nums(v):
    if isinstance(v, list):
        return [_nums(x) for x in v]
    if isinstance(v, tuple):
        return tuple(_nums(x) for x in v)
    return _num(v)


def _norm(o):
    if isinstance(o, float):
        if math.isnan(o):
            return "nan"
        if math.isinf(o):
            return "inf" if o > 0 else "-inf"
        return o
    if isinstance(o, Vec2):
        return [_norm(o.x), _norm(o.y)]
    if isinstance(o, Vec3):
        return [_norm(o.x), _norm(o.y), _norm(o.z)]
    if isinstance(o, tuple):
        return [_norm(x) for x in o]
    if isinstance(o, list):
        return [_norm(x) for x in o]
    return o


def _v2(v):
    v = _nums(v)
    return Vec2(float(v[0]), float(v[1]))


def _v2s(v):
    return [_v2(p) for p in _nums(v)]


def _v3(v):
    v = _nums(v)
    return Vec3(float(v[0]), float(v[1]), float(v[2]))


SPECIAL2 = [
    [0.0, 0.0],
    [1.0, 0.0],
    [0.0, 1.0],
    [-1.0, -1.0],
    [1e-12, 2e-12],
    [1e12, -1e12],
    [1e150, 1e150],
    [1e-150, -1e-150],
    ["nan", 0.0],
    [0.0, "nan"],
    ["inf", 0.0],
    [0.0, "-inf"],
    ["inf", "-inf"],
    ["nan", "nan"],
]

SPECIAL3 = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [1e-12, 2e-12, 3e-12],
    [1e12, -1e12, 5e11],
    ["nan", 0.0, 0.0],
    [0.0, "nan", 0.0],
    [0.0, 0.0, "nan"],
    ["inf", 0.0, 0.0],
    [0.0, "-inf", 0.0],
    ["inf", "-inf", "nan"],
]

TOLS = [0.0, 1e-12, 1e-9, 1e-6, 0.1, 1.0, -1.0, "nan", "inf", "-inf"]
ANGLES = [
    0.0, 360.0, -360.0, 180.0, -180.0, 90.0, -90.0, 720.0, -720.0,
    1e-15, -1e-15, 1e15, -1e15, "nan", "inf", "-inf",
]


def rv2(scale=5.0):
    return [_s(rnd.uniform(-scale, scale)), _s(rnd.uniform(-scale, scale))]


def rv3(scale=5.0):
    return [_s(rnd.uniform(-scale, scale)) for _ in range(3)]


def rpoly(n=None, scale=1.0, closed=False):
    n = n or rnd.randint(3, 8)
    pts = [rv2(scale) for _ in range(n)]
    if closed:
        pts.append(list(pts[0]))
    return pts


# --- has_clockwise_orientation ---
POLYS = [
    [],
    [[0, 0]],
    [[0, 0], [1, 0]],
    [[0, 0], [1, 0], [0, 1]],
    [[0, 0], [0, 1], [1, 0]],
    [[0, 0], [1, 0], [1, 1], [0, 1]],
    [[0, 0], [0, 1], [1, 1], [1, 0]],
    [[0, 0], [1, 0], [1, 1], [0, 1], [0, 0]],  # closed
    [[0, 0], [0, 1], [1, 1], [1, 0], [0, 0]],
    [[1e6, 1e6], [1e6 + 1, 1e6], [1e6, 1e6 + 1]],  # far from origin
    [[1e-12, 0.0], [2e-12, 0.0], [1e-12, 1e-12]],
    [[0, 0], [1, 0], [2, 0], [2, 1], [0, 1]],  # collinear edge
    [[0, 0], [1, 0], [1, 0], [2, 0], [2, 1]],  # coincident
    [[0, 0], [0, 0], [1, 0], [0, 1]],
    [[0, 0], [1, 0], [0.5, 0]],  # degenerate
]
for p in POLYS:
    case("has_clockwise_orientation", p)
for p in SPECIAL2:
    case("has_clockwise_orientation", [p, [1.0, 0.0], [0.0, 1.0]])
    case("has_clockwise_orientation", [[0.0, 0.0], p, [0.0, 1.0]])
for _ in range(120):
    case("has_clockwise_orientation", rpoly(rnd.randint(3, 10), rnd.choice([1e-6, 1e-3, 1, 1e3, 1e6, 1e9]), rnd.random() < 0.3))
for _ in range(30):
    n = rnd.randint(3, 8)
    ang = [rnd.uniform(0, math.tau) for _ in range(n)]
    ang.sort(reverse=rnd.random() < 0.5)
    r = rnd.choice([1e-6, 1, 1e6])
    case("has_clockwise_orientation", [[_s(math.cos(a) * r), _s(math.sin(a) * r)] for a in ang])

# --- is_convex_polygon_2d ---
CONVEX_POLYS = [
    [],
    [[0, 0]],
    [[0, 0], [1, 0]],
    [[0, 0], [1, 0], [0, 1]],
    [[0, 0], [0, 1], [1, 0]],
    [[0, 0], [2, 0], [2, 2], [0, 2]],
    [[0, 0], [0, 2], [2, 2], [2, 0]],
    [[0, 0], [1, 0], [2, 0], [2, 1], [0, 1]],  # collinear
    [[0, 0], [2, 1], [0, 1], [1, 0], [2, 0]],  # concave
    [[0, 0], [1, 0], [1, 1], [0, 1], [0, 0]],  # closed
    [[0, 0], [1, 0], [1, 0], [1, 1], [0, 1]],  # coincident
    [[0, 0], [0, 0], [1, 0], [1, 1], [0, 1]],
    [[1, 1], [2, 2], [3, 3]],  # no turn
    [[1e9, 1e9], [1e9 + 1, 1e9], [1e9 + 1, 1e9 + 1], [1e9, 1e9 + 1]],
    [[1e-9, 0], [2e-9, 0], [2e-9, 1e-9], [1e-9, 1e-9]],
]
for poly in CONVEX_POLYS:
    for strict in (False, True):
        for eps in (1e-6, 0.0, 1e-12, -1.0, "nan", "inf", "-inf"):
            case("is_convex_polygon_2d", poly, strict, eps)
# invalid vertices / epsilon types
case("is_convex_polygon_2d", [[0, 0], [1, "nan"], [0, 1]], False, 1e-6)
case("is_convex_polygon_2d", [[0, 0], [1, "inf"], [0, 1]], False, 1e-6)
case("is_convex_polygon_2d", [[0, 0], ["-inf", 0], [0, 1]], True, 1e-6)
for _ in range(150):
    n = rnd.randint(3, 10)
    poly = rpoly(n, rnd.choice([1e-9, 1e-3, 1, 1e3, 1e9]), rnd.random() < 0.3)
    if rnd.random() < 0.1:
        poly.insert(1, list(poly[0]))
    case("is_convex_polygon_2d", poly, rnd.random() < 0.5, rnd.choice([1e-6, 1e-9, 0.0, 1e-3]))

# --- is_point_in_polygon_2d ---
BASE_POLY = [[0, 0], [4, 0], [4, 3], [0, 3]]
POINTS = [
    [2, 1], [0, 0], [4, 0], [2, 0], [4, 1.5], [2, 3], [0, 1.5],  # inside/boundary
    [-1, 1], [5, 1], [2, -1], [2, 4], [-1, -1],  # outside
    [0, 0.0000001], [0.0000001, 0], [3.9999999, 1.5],  # near boundary
]
for p in POINTS:
    for tol in (1e-10, 0.0, 1e-6, 0.1):
        case("is_point_in_polygon_2d", p, BASE_POLY, tol)
# closed polygon
case("is_point_in_polygon_2d", [2, 1], BASE_POLY + [[0, 0]], 1e-10)
case("is_point_in_polygon_2d", [-1, -1], BASE_POLY + [[0, 0]], 1e-10)
# concave
CONCAVE = [[0, 0], [4, 0], [4, 3], [2, 1], [0, 3]]
for p in [[2, 2], [2, 0.5], [2, 1], [2, 1.1], [-1, 0]]:
    case("is_point_in_polygon_2d", p, CONCAVE, 1e-10)
# far from origin
FAR = [[1e9, 1e9], [1e9 + 4, 1e9], [1e9 + 4, 1e9 + 3], [1e9, 1e9 + 3]]
for p in [[1e9 + 2, 1e9 + 1], [1e9, 1e9], [1e9 - 1, 1e9]]:
    case("is_point_in_polygon_2d", p, FAR, 1e-10)
# too few
case("is_point_in_polygon_2d", [0, 0], [], 1e-10)
case("is_point_in_polygon_2d", [0, 0], [[0, 0], [1, 1]], 1e-10)
# invalids
for tol in (-1.0, "nan", "inf", "-inf"):
    case("is_point_in_polygon_2d", [0, 0], BASE_POLY, tol)
case("is_point_in_polygon_2d", ["nan", 0], BASE_POLY, 1e-10)
case("is_point_in_polygon_2d", [0, "inf"], BASE_POLY, 1e-10)
case("is_point_in_polygon_2d", [0, 0], [[0, 0], ["nan", 0], [1, 1]], 1e-10)
case("is_point_in_polygon_2d", [0, 0], [[0, 0], [1, "inf"], [1, 1]], 1e-10)
# edge/vertex/tolerance boundary
SQUARE = [[0, 0], [10, 0], [10, 10], [0, 10]]
for tol in (0.0, 1e-9, 1e-6):
    for p in [[0, 0], [10, 0], [5, 0], [10, 5], [5, 10], [0, 5], [tol * 0.5, 5], [-tol * 0.5, 5], [5, tol * 0.5], [5, -tol * 0.5]]:
        case("is_point_in_polygon_2d", p, SQUARE, tol)
# random
for _ in range(120):
    poly = rpoly(rnd.randint(3, 8), rnd.choice([1e-3, 1, 1e3, 1e6]))
    pt = rv2(rnd.choice([1e-3, 1, 1e3, 1e6]))
    case("is_point_in_polygon_2d", pt, poly, rnd.choice([0.0, 1e-12, 1e-9, 1e-6, 1e-3]))
# random points on edges
for _ in range(40):
    a = rv2(10.0)
    b = rv2(10.0)
    t = rnd.random()
    pt = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    poly = [a, b, rv2(10.0), a]
    case("is_point_in_polygon_2d", pt, poly, 1e-10)

# --- intersection_line_line_2d ---
LINES = [
    ([[0, 0], [2, 0]], [[1, -1], [1, 1]]),
    ([[0, 0], [2, 2]], [[0, 2], [2, 0]]),
    ([[0, 0], [1, 1]], [[2, 2], [3, 3]]),  # parallel collinear
    ([[0, 0], [1, 0]], [[0, 1], [1, 1]]),  # parallel
    ([[0, 0], [0, 0]], [[1, 1], [2, 2]]),  # zero length
    ([[0, 0], [1, 1]], [[1, 1], [2, 0]]),  # endpoint
    ([[0, 0], [2, 0]], [[3, -1], [3, 1]]),  # virtual only
    ([[1e9, 1e9], [1e9 + 1, 1e9]], [[1e9 + 0.5, 1e9 - 1], [1e9 + 0.5, 1e9 + 1]]),
]
for l1, l2 in LINES:
    for virtual in (True, False):
        for tol in (1e-10, 0.0, 1e-6):
            case("intersection_line_line_2d", l1, l2, virtual, tol)
# nan/inf
case("intersection_line_line_2d", [[0, 0], ["nan", 0]], [[0, 0], [1, 1]], True, 1e-10)
case("intersection_line_line_2d", [[0, 0], [1, 0]], [[0, "inf",], [1, 1]], True, 1e-10)
case("intersection_line_line_2d", [[0, 0], [1, 0]], [[0, 0], [1, 1]], True, "nan")
case("intersection_line_line_2d", [[0, 0], [1, 0]], [[0, 0], [1, 1]], True, "-inf")
for _ in range(120):
    a = rv2(rnd.choice([1e-3, 1, 1e3]))
    b = rv2(rnd.choice([1e-3, 1, 1e3]))
    c = rv2(rnd.choice([1e-3, 1, 1e3]))
    d = rv2(rnd.choice([1e-3, 1, 1e3]))
    case("intersection_line_line_2d", [a, b], [c, d], rnd.random() < 0.5, rnd.choice([1e-10, 0.0, 1e-6, 1e-3]))

# --- intersection_ray_ray_3d ---
RAYS = [
    ([[0, 0, 0], [1, 0, 0]], [[0, 1, 0], [1, 1, 0]]),  # parallel
    ([[0, 0, 0], [1, 0, 0]], [[0, 0, 0], [0, 1, 0]]),  # intersect
    ([[0, 0, 0], [1, 0, 0]], [[0, 1, 1], [1, 1, 1]]),  # skew
    ([[0, 0, 0], [0, 0, 0]], [[0, 1, 0], [1, 1, 0]]),  # zero length
    ([[1, 2, 3], [4, 5, 6]], [[1, 2, 3], [4, 5, 6]]),  # coincident
    ([[0, 0, 0], [1, 0, 0]], [[0.5, 1, 0], [0.5, -1, 0]]),  # intersect mid
]
for r1, r2 in RAYS:
    for tol in (1e-10, 0.0, 1e-6):
        case("intersection_ray_ray_3d", r1, r2, tol)
# nan/inf
case("intersection_ray_ray_3d", [[0, 0, 0], ["nan", 0, 0]], [[0, 0, 0], [1, 1, 0]], 1e-10)
case("intersection_ray_ray_3d", [[0, 0, 0], [1, 0, 0]], [[0, 0, "inf"], [1, 1, 0]], 1e-10)
case("intersection_ray_ray_3d", [[0, 0, 0], [1, 0, 0]], [[0, 0, 0], [1, 1, 0]], "nan")
for _ in range(120):
    a = rv3(10.0); b = rv3(10.0); c = rv3(10.0); d = rv3(10.0)
    case("intersection_ray_ray_3d", [a, b], [c, d], rnd.choice([1e-10, 0.0, 1e-6, 1e-3]))
# skew/near-parallel
for _ in range(30):
    a = rv3(1.0); b = rv3(1.0)
    d = [b[0]-a[0], b[1]-a[1], b[2]-a[2]]
    c = rv3(1.0)
    e = [c[0] + d[0] + rnd.uniform(-1e-6,1e-6), c[1]+d[1], c[2]+d[2]+rnd.uniform(-1e-6,1e-6)]
    case("intersection_ray_ray_3d", [a, b], [c, e], 1e-10)

# --- arc_angle_span_deg/rad ---
for start in ANGLES:
    for end in ANGLES:
        case("arc_angle_span_deg", start, end)
for _ in range(120):
    case("arc_angle_span_deg", _s(rnd.uniform(-720, 720)), _s(rnd.uniform(-720, 720)))
for start in ANGLES:
    for end in ANGLES:
        case("arc_angle_span_rad", start, end)
for _ in range(120):
    case("arc_angle_span_rad", _s(rnd.uniform(-20, 20)), _s(rnd.uniform(-20, 20)))
# special full-circle cases
for v in [0.0, 360.0, -360.0, 720.0, 180.0, -180.0]:
    case("arc_angle_span_deg", v, v)
    case("arc_angle_span_deg", 0.0, v)
    case("arc_angle_span_deg", v, 0.0)
for v in [0.0, math.tau, -math.tau, 2*math.tau, math.pi, -math.pi]:
    case("arc_angle_span_rad", _s(v), _s(v))
    case("arc_angle_span_rad", 0.0, _s(v))
    case("arc_angle_span_rad", _s(v), 0.0)

# --- gps_to_world_mercator ---
GPS = [
    (0.0, 0.0), (10.0, 20.0), (-73.9857, 40.7484), (180.0, 0.0), (-180.0, 0.0),
    (0.0, 89.0), (0.0, -89.0), (179.9999, 45.0), (-179.9999, -45.0),
    (0.0, 89.999999), (0.0, -89.999999),
    (0.0, 90.0), (0.0, -90.0), (0.0, 91.0), (0.0, -91.0),
    ("nan", 0.0), (0.0, "nan"), ("inf", 0.0), (0.0, "inf"), ("-inf", 0.0), (0.0, "-inf"),
    (1e20, 0.0), (-1e20, 0.0), (0.0, 1e20), (0.0, -1e20),
]
for lon, lat in GPS:
    case("gps_to_world_mercator", lon, lat)
for _ in range(80):
    case("gps_to_world_mercator", _s(rnd.uniform(-180, 180)), _s(rnd.uniform(-89.9, 89.9)))

# --- world_mercator_to_gps ---
MERC = [
    (0.0, 0.0, 1e-6), (1000.0, 2000.0, 1e-6), (-1000.0, -2000.0, 1e-6),
    (20037508.34, 0.0, 1e-6), (0.0, 20037508.34, 1e-6),
    (0.0, 0.0, 0.0), (0.0, 0.0, -1.0), (0.0, 0.0, "nan"), (0.0, 0.0, "inf"), (0.0, 0.0, "-inf"),
    ("nan", 0.0, 1e-6), (0.0, "nan", 1e-6), ("inf", 0.0, 1e-6), (0.0, "-inf", 1e-6),
    (0.0, 1e30, 1e-6), (0.0, -1e30, 1e-6), (1e30, 0.0, 1e-6),
    (0.0, 0.0, 1e-12), (0.0, 0.0, 1e-3),
]
for x, y, tol in MERC:
    case("world_mercator_to_gps", x, y, tol)
for _ in range(80):
    case("world_mercator_to_gps", _s(rnd.uniform(-2e7, 2e7)), _s(rnd.uniform(-2e7, 2e7)), rnd.choice([1e-6, 1e-9, 1e-3, 1e-12]))



# --- greiner_hormann ---
from ezdxf.math import clipping as _cl

_GH_OPS = ("union", "intersection", "difference")
_GH_BAD = [
    ("two vertices", [[0.0, 0.0], [1.0, 1.0]]),
    ("no vertices", []),
    ("zero area", [[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]),
    ("nan", [[0.0, 0.0], ["nan", 1.0], [2.0, 0.0]]),
    ("inf", [[0.0, 0.0], ["inf", 1.0], [2.0, 0.0]]),
]
_SQ = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
for _name, bad in _GH_BAD:
    for op in _GH_OPS:
        case("greiner_hormann", bad, _SQ, op)
        case("greiner_hormann", _SQ, bad, op)

# seeded random polygon pairs
for seed in (11, 12, 13, 41, 42, 43):
    rr = random.Random(seed)
    for _ in range(60):
        a = rr.choice(["convex", "concave", "rect", "self"])
        b = rr.choice(["convex", "concave", "rect", "self"])
        def _gh_poly(kind, cx, cy, s, n=5):
            if kind == "convex":
                return [[cx + s * math.cos(math.tau * i / n), cy + s * math.sin(math.tau * i / n)] for i in range(n)]
            if kind == "concave":
                return [[cx, cy], [cx + s, cy], [cx + s, cy + s], [cx + s * 0.5, cy + s * 0.3], [cx, cy + s]]
            if kind == "self":
                return [[cx, cy], [cx + s, cy + s], [cx + s, cy], [cx, cy + s]]
            return [[cx, cy], [cx + s, cy], [cx + s, cy + s], [cx, cy + s]]
        p1 = _gh_poly(a, rr.uniform(-2, 2), rr.uniform(-2, 2), rr.uniform(0.5, 3.0), rr.randint(3, 7))
        p2 = _gh_poly(b, rr.uniform(-2, 2), rr.uniform(-2, 2), rr.uniform(0.5, 3.0), rr.randint(3, 7))
        op = rr.choice(_GH_OPS)
        case("greiner_hormann", p1, p2, op)

# touching / shared edge / shared vertex / one inside other
case("greiner_hormann", [[0,0],[2,0],[2,2],[0,2]], [[2,0],[4,0],[4,2],[2,2]], "union")
case("greiner_hormann", [[0,0],[2,0],[2,2],[0,2]], [[2,0],[4,0],[4,2],[2,2]], "intersection")
case("greiner_hormann", [[0,0],[2,0],[2,2],[0,2]], [[2,0],[4,0],[4,2],[2,2]], "difference")
case("greiner_hormann", [[0,0],[2,0],[2,2],[0,2]], [[2,2],[4,2],[4,4],[2,4]], "union")
case("greiner_hormann", [[0,0],[2,0],[2,2],[0,2]], [[2,2],[4,2],[4,4],[2,4]], "intersection")
case("greiner_hormann", [[0,0],[2,0],[2,2],[0,2]], [[2,2],[4,2],[4,4],[2,4]], "difference")
case("greiner_hormann", [[0,0],[4,0],[4,4],[0,4]], [[1,1],[3,1],[3,3],[1,3]], "union")
case("greiner_hormann", [[0,0],[4,0],[4,4],[0,4]], [[1,1],[3,1],[3,3],[1,3]], "intersection")
case("greiner_hormann", [[0,0],[4,0],[4,4],[0,4]], [[1,1],[3,1],[3,3],[1,3]], "difference")
case("greiner_hormann", [[1,1],[3,1],[3,3],[1,3]], [[0,0],[4,0],[4,4],[0,4]], "difference")

def python_expected(case: dict):
    fn = case["fn"]
    a = case["args"]
    try:
        if fn == "has_clockwise_orientation":
            return bool(pyc.has_clockwise_orientation(_v2s(a[0])))
        if fn == "is_convex_polygon_2d":
            poly = a[0]
            if isinstance(poly, str):
                poly_arg = poly
            else:
                poly_arg = _v2s(poly)
            return bool(pyc.is_convex_polygon_2d(poly_arg, strict=bool(a[1]), epsilon=_num(a[2])))
        if fn == "is_point_in_polygon_2d":
            poly = a[1]
            if isinstance(poly, str):
                poly_arg = poly
            else:
                poly_arg = _v2s(poly)
            return int(pyc.is_point_in_polygon_2d(_v2(a[0]), poly_arg, abs_tol=_num(a[2])))
        if fn == "intersection_line_line_2d":
            r = pyc.intersection_line_line_2d(_v2s(a[0]), _v2s(a[1]), virtual=bool(a[2]), abs_tol=_num(a[3]))
            return None if r is None else _norm(r)
        if fn == "intersection_ray_ray_3d":
            r = pyc.intersection_ray_ray_3d([_v3(p) for p in _nums(a[0])], [_v3(p) for p in _nums(a[1])], abs_tol=_num(a[2]))
            return _norm(r)
        if fn == "arc_angle_span_deg":
            return _norm(pyc.arc_angle_span_deg(_num(a[0]), _num(a[1])))
        if fn == "arc_angle_span_rad":
            return _norm(pyc.arc_angle_span_rad(_num(a[0]), _num(a[1])))
        if fn == "gps_to_world_mercator":
            return _norm(pyc.gps_to_world_mercator(_num(a[0]), _num(a[1])))
        if fn == "world_mercator_to_gps":
            return _norm(pyc.world_mercator_to_gps(_num(a[0]), _num(a[1]), tol=_num(a[2])))
        if fn == "greiner_hormann":
            p1 = _v2s(a[0])
            p2 = _v2s(a[1])
            op = a[2]
            if op == "union":
                r = _cl.greiner_hormann_union(p1, p2)
            elif op == "intersection":
                r = _cl.greiner_hormann_intersection(p1, p2)
            elif op == "difference":
                r = _cl.greiner_hormann_difference(p1, p2)
            else:
                raise AssertionError(op)
            return _norm(r)
        raise AssertionError(fn)
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    except TypeError:
        return {"error": "TypeError"}
    except _cl.IntersectionError:
        return {"error": "IntersectionError"}
    except ArithmeticError:
        return {"error": "ArithmeticError"}


def test_construct_upstream_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
