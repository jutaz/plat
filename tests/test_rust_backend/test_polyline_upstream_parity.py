# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: intersect_polylines_2d/3d upstream (5e3dc6c95) against Rust.

Python is the oracle. Results are compared exactly and in Python order
(no sorting). Each case is one call.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Vec2, Vec3, intersect_polylines_2d, intersect_polylines_3d

from ._bridge import assert_parity

rnd = random.Random(20260329)
CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def _s(x: float):
    if math.isnan(x):
        return "nan"
    if math.isinf(x):
        return "inf" if x > 0 else "-inf"
    return x


def _v2(v):
    return Vec2(float(v[0]), float(v[1]))


def _v3(v):
    return Vec3(float(v[0]), float(v[1]), float(v[2]))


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
    if isinstance(o, (list, tuple)):
        return [_norm(x) for x in o]
    return o


def _num(x):
    if isinstance(x, str):
        if x == "nan":
            return float("nan")
        if x == "inf":
            return float("inf")
        if x == "-inf":
            return float("-inf")
    return x


def _list2(v):
    return [_v2([_num(x) for x in p]) for p in v]


def _list3(v):
    return [_v3([_num(x) for x in p]) for p in v]


TOLS = [0.0, 1e-12, 1e-3, 1.0, -1.0, "nan", "inf", "-inf"]
GOOD_TOLS = [0.0, 1e-12, 1e-3, 1.0]
SCALES = [1e-9, 1.0, 1e8, 1e150]
OFFSETS = [0.0, 1e-9, 1.0, 1e8, 1e150]

# --- 2D explicit topologies ---
# crossing
case("intersect2d", [[0, 0], [2, 2]], [[0, 2], [2, 0]], 1e-9, 1e-12)
# touching at end
case("intersect2d", [[0, 0], [1, 1]], [[1, 1], [2, 0]], 1e-9, 1e-12)
# touching at vertex of both
case("intersect2d", [[0, 0], [1, 1], [2, 0]], [[2, 2], [1, 1], [0, 2]], 1e-9, 1e-12)
# parallel
case("intersect2d", [[0, 0], [2, 0]], [[0, 1], [2, 1]], 1e-9, 1e-12)
# on top of each other (collinear overlapping) - virtual intersection returns point? depends
case("intersect2d", [[0, 0], [2, 0]], [[1, 0], [3, 0]], 1e-9, 1e-12)
# nearly parallel (just inside/outside tolerance)
case("intersect2d", [[0, 0], [10, 0]], [[0, 1e-13], [10, 1e-13]], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [10, 0]], [[0, 1e-6], [10, 1e-6]], 1e-9, 1e-12)
# zero-length segments and repeated points
case("intersect2d", [[1, 1], [1, 1], [2, 2]], [[0, 2], [2, 0]], 1e-9, 1e-12)
case("intersect2d", [[1, 1], [1, 1]], [[0, 0], [2, 2]], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [1, 1], [1, 1], [2, 0]], [[0, 1], [2, 1]], 1e-9, 1e-12)
# closed polylines
square = [[0, 0], [1, 0], [1, 1], [0, 1], [0, 0]]
diamond = [[0.5, -0.5], [1.5, 0.5], [0.5, 1.5], [-0.5, 0.5], [0.5, -0.5]]
case("intersect2d", square, diamond, 1e-9, 1e-12)
# grid
grid_h = [[-1, y, ] for y in range(-2, 3) for _ in (0,)]
grid_h = []
for y in range(-2, 3):
    grid_h.extend([[ -2, y], [2, y]])
grid_v = []
for x in range(-2, 3):
    grid_v.extend([[x, -2], [x, 2]])
case("intersect2d", grid_h, grid_v, 1e-9, 1e-12)
# zigzag
zig1 = [[i, (-1) ** i] for i in range(20)]
zig2 = [[i, (-1) ** (i + 1) * 0.5] for i in range(20)]
case("intersect2d", zig1, zig2, 1e-9, 1e-12)
# star
star = []
for i in range(11):
    ang = i * math.pi * 4 / 10
    r = 2.0 if i % 2 == 0 else 1.0
    star.append([r * math.cos(ang), r * math.sin(ang)])
line_star = [[-3, 0], [3, 0]]
case("intersect2d", star, line_star, 1e-9, 1e-12)
# spiral
spiral = []
for i in range(60):
    ang = i * 0.3
    rad = 0.1 * i
    spiral.append([rad * math.cos(ang), rad * math.sin(ang)])
cross_line = [[-10, 1], [10, 1]]
case("intersect2d", spiral, cross_line, 1e-9, 1e-12)
# many intersections at same place
fan1 = []
fan2 = []
for i in range(10):
    fan1.extend([[0, 0], [math.cos(i * 0.3), math.sin(i * 0.3)]])
    fan2.extend([[0, 0], [math.cos(i * 0.3 + 0.1), math.sin(i * 0.3 + 0.1)]])
case("intersect2d", fan1, fan2, 1e-9, 1e-12)
# same point repeated many
case("intersect2d", [[1, 1]] * 5 + [[2, 2]], [[0, 2], [2, 0]], 1e-9, 1e-12)
# lengths 0,1,2,3
case("intersect2d", [], [], 1e-9, 1e-12)
case("intersect2d", [[0, 0]], [[0, 0], [1, 1]], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [1, 1]], [], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [1, 0]], [[0, 0], [0, 1]], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [1, 0], [2, 0]], [[1, -1], [1, 1]], 1e-9, 1e-12)
# coordinate scales and far from origin
for scale in SCALES:
    for ox, oy in [(0.0, 0.0), (1e6, -1e6), (1e150, 0.0)]:
        if scale == 1e150 and ox == 1e150:
            ox2 = 1e150
        else:
            ox2 = ox
        p1 = [[ox2, oy], [ox2 + scale, oy + scale], [ox2 + 2 * scale, oy]]
        p2 = [[ox2, oy + scale], [ox2 + scale, oy], [ox2 + 2 * scale, oy + scale]]
        case("intersect2d", p1, p2, 1e-9, 1e-12)
        # shifted far from origin
        p1s = [[ox2 + 1000 * scale, oy + 1000 * scale], [ox2 + 1001 * scale, oy + 1001 * scale]]
        p2s = [[ox2 + 1000 * scale, oy + 1001 * scale], [ox2 + 1001 * scale, oy + 1000 * scale]]
        case("intersect2d", p1s, p2s, 1e-9, 1e-12)

# tolerance variations
base1 = [[0, 0], [10, 0]]
base2 = [[0, 1e-6], [10, 1e-6]]
for rt in GOOD_TOLS:
    for at in GOOD_TOLS:
        case("intersect2d", base1, base2, rt, at)
# just inside/outside tolerance
case("intersect2d", [[0, 0], [1, 0]], [[0, 1e-13], [1, 1e-13]], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [1, 0]], [[0, 1e-8], [1, 1e-8]], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [1, 0]], [[0.5, -1e-13], [0.5, 1e-13]], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [1, 0]], [[0.5, -0.1], [0.5, 0.1]], 0.0, 0.0)

# invalid tolerances (errors)
for bad in [-1.0, -1e-12, float("nan"), float("inf"), float("-inf")]:
    case("intersect2d", [[0, 0], [1, 1]], [[0, 1], [1, 0]], _s(bad), 1e-12)
    case("intersect2d", [[0, 0], [1, 1]], [[0, 1], [1, 0]], 1e-9, _s(bad))

# (b) floor(inf) -> OverflowError, floor(nan) -> ValueError in cell coord
# large finite coords with tiny cell_size => v/cell_size is inf
case("intersect2d", [[1e308, 0.0], [1e308, 1.0]], [[1e308, 0.0], [1e308, 1.0]], 1e-300, 0.0)
case("intersect2d", [[-1e308, 0.0], [-1e308, 1.0]], [[-1e308, 0.0], [-1e308, 1.0]], 1e-300, 0.0)
case("intersect3d", [[1e308, 0.0, 0.0], [1e308, 1.0, 0.0]], [[1e308, 0.0, 0.0], [1e308, 1.0, 0.0]], 1e-300, 0.0)
case("intersect2d", [[1e308, 1e308], [1e308, 1e308 + 1.0]], [[1e308, 1e308], [1e308, 1e308 + 1.0]], 1e-300, 1e-300)
# (a) huge but finite cell coordinates (beyond i64 range) must not overflow
case("intersect2d", [[1e30, 0.0], [1e30 + 1.0, 0.0]], [[1e30, -1.0], [1e30 + 1.0, 1.0]], 1e-9, 1e-12)
case("intersect2d", [[-1e30, 0.0], [-1e30 + 1.0, 0.0]], [[-1e30, -1.0], [-1e30 + 1.0, 1.0]], 1e-9, 1e-12)
case("intersect3d", [[1e30, 0.0, 0.0], [1e30 + 1.0, 0.0, 0.0]], [[1e30, -1.0, 0.0], [1e30 + 1.0, 1.0, 0.0]], 1e-9, 1e-12)
case("intersect2d", [[1e100, 1e100], [1e100 + 1e90, 1e100]], [[1e100, 1e100 - 1e90], [1e100 + 1e90, 1e100 + 1e90]], 1e-9, 1e-12)
case("intersect3d", [[1e100, 1e100, 1e100], [1e100 + 1e90, 1e100, 1e100]], [[1e100, 1e100 - 1e90, 1e100], [1e100 + 1e90, 1e100 + 1e90, 1e100]], 1e-9, 1e-12)

# nan/inf in coordinates (errors) - one at a time
bad_vals = ["nan", "inf", "-inf"]
for bv in bad_vals:
    # in first polyline, first point
    case("intersect2d", [[bv, 0], [1, 1]], [[0, 1], [1, 0]], 1e-9, 1e-12)
    case("intersect2d", [[0, bv], [1, 1]], [[0, 1], [1, 0]], 1e-9, 1e-12)
    # in first polyline, second point
    case("intersect2d", [[0, 0], [bv, 1]], [[0, 1], [1, 0]], 1e-9, 1e-12)
    case("intersect2d", [[0, 0], [1, bv]], [[0, 1], [1, 0]], 1e-9, 1e-12)
    # in second polyline
    case("intersect2d", [[0, 0], [1, 1]], [[bv, 1], [1, 0]], 1e-9, 1e-12)
    case("intersect2d", [[0, 0], [1, 1]], [[0, bv], [1, 0]], 1e-9, 1e-12)
    case("intersect2d", [[0, 0], [1, 1]], [[0, 1], [bv, 0]], 1e-9, 1e-12)
    case("intersect2d", [[0, 0], [1, 1]], [[0, 1], [1, bv]], 1e-9, 1e-12)
    # in a polyline with one point
    case("intersect2d", [[bv, 0]], [[0, 0], [1, 1]], 1e-9, 1e-12)
    case("intersect2d", [[0, bv]], [[0, 0], [1, 1]], 1e-9, 1e-12)
    case("intersect2d", [[0, 0], [1, 1]], [[bv, 0]], 1e-9, 1e-12)
    case("intersect2d", [[0, 0], [1, 1]], [[0, bv]], 1e-9, 1e-12)

# size 0,1,2,3 and up to 200
for n in range(0, 21):
    p1 = [[float(i), float(i % 2)] for i in range(n)]
    p2 = [[float(i), 0.5] for i in range(n)]
    case("intersect2d", p1, p2, 1e-9, 1e-12)
# up to 200
p1_200 = [[float(i), float((-1) ** i)] for i in range(200)]
p2_200 = [[float(i), 0.3 * float((-1) ** (i + 1))] for i in range(200)]
case("intersect2d", p1_200, p2_200, 1e-9, 1e-12)
# another 200
p1b = [[float(i) * 0.1, math.sin(i * 0.2)] for i in range(200)]
p2b = [[float(i) * 0.1, math.cos(i * 0.2)] for i in range(200)]
case("intersect2d", p1b, p2b, 1e-9, 1e-12)
# --- 3D explicit topologies ---
case("intersect3d", [[0, 0, 0], [2, 2, 0]], [[0, 2, 0], [2, 0, 0]], 1e-9, 1e-12)
case("intersect3d", [[0, 0, 0], [1, 1, 1]], [[1, 1, 1], [2, 0, 0]], 1e-9, 1e-12)
case("intersect3d", [[0, 0, 0], [1, 1, 1], [2, 0, 0]], [[2, 2, 2], [1, 1, 1], [0, 2, 0]], 1e-9, 1e-12)
# parallel
case("intersect3d", [[0, 0, 0], [2, 0, 0]], [[0, 1, 0], [2, 1, 0]], 1e-9, 1e-12)
# on top of each other
case("intersect3d", [[0, 0, 0], [2, 0, 0]], [[1, 0, 0], [3, 0, 0]], 1e-9, 1e-12)
# nearly parallel
case("intersect3d", [[0, 0, 0], [10, 0, 0]], [[0, 1e-13, 0], [10, 1e-13, 0]], 1e-9, 1e-12)
case("intersect3d", [[0, 0, 0], [10, 0, 0]], [[0, 1e-6, 0], [10, 1e-6, 0]], 1e-9, 1e-12)
# skew
case("intersect3d", [[0, 0, 0], [1, 0, 0]], [[0, 1, 1], [1, 1, 1]], 1e-9, 1e-12)
# skew just inside/outside tolerance
case("intersect3d", [[0, 0, 0], [1, 0, 0]], [[0.5, 1, 1e-13], [0.5, -1, 1e-13]], 1e-9, 1e-12)
case("intersect3d", [[0, 0, 0], [1, 0, 0]], [[0.5, 1, 1e-6], [0.5, -1, 1e-6]], 1e-9, 1e-12)
# zero-length segments and repeated points
case("intersect3d", [[1, 1, 1], [1, 1, 1], [2, 2, 2]], [[0, 2, 0], [2, 0, 2]], 1e-9, 1e-12)
case("intersect3d", [[1, 1, 1], [1, 1, 1]], [[0, 0, 0], [2, 2, 2]], 1e-9, 1e-12)
# closed polylines
square3 = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 0]]
diag3 = [[-1, -1, 0], [2, 2, 0]]
case("intersect3d", square3, diag3, 1e-9, 1e-12)
# zigzag 3d
zig1_3 = [[i, (-1) ** i, 0.1 * i] for i in range(20)]
zig2_3 = [[i, (-1) ** (i + 1) * 0.5, 0.1 * i] for i in range(20)]
case("intersect3d", zig1_3, zig2_3, 1e-9, 1e-12)
# star 3d
star3 = []
for i in range(11):
    ang = i * math.pi * 4 / 10
    r = 2.0 if i % 2 == 0 else 1.0
    star3.append([r * math.cos(ang), r * math.sin(ang), 0.0])
case("intersect3d", star3, [[-3, 0, 0], [3, 0, 0]], 1e-9, 1e-12)
# spiral 3d
spiral3 = []
for i in range(60):
    ang = i * 0.3
    rad = 0.1 * i
    spiral3.append([rad * math.cos(ang), rad * math.sin(ang), i * 0.01])
case("intersect3d", spiral3, [[-10, 1, 0.3], [10, 1, 0.3]], 1e-9, 1e-12)
# many intersections at same place
fan1_3 = []
fan2_3 = []
for i in range(10):
    fan1_3.extend([[0, 0, 0], [math.cos(i * 0.3), math.sin(i * 0.3), 0.0]])
    fan2_3.extend([[0, 0, 0], [math.cos(i * 0.3 + 0.1), math.sin(i * 0.3 + 0.1), 0.0]])
case("intersect3d", fan1_3, fan2_3, 1e-9, 1e-12)
# repeated points
case("intersect3d", [[1, 1, 1]] * 5 + [[2, 2, 2]], [[0, 2, 0], [2, 0, 2]], 1e-9, 1e-12)
# sizes 0,1,2,3
case("intersect3d", [], [], 1e-9, 1e-12)
case("intersect3d", [[0, 0, 0]], [[0, 0, 0], [1, 1, 1]], 1e-9, 1e-12)
case("intersect3d", [[0, 0, 0], [1, 1, 0]], [], 1e-9, 1e-12)
case("intersect3d", [[0, 0, 0], [1, 0, 0]], [[0, 0, 0], [0, 1, 0]], 1e-9, 1e-12)
case("intersect3d", [[0, 0, 0], [1, 0, 0], [2, 0, 0]], [[1, -1, 0], [1, 1, 0]], 1e-9, 1e-12)

# 3D coordinate scales and far from origin
for scale in SCALES:
    for ox, oy, oz in [(0.0, 0.0, 0.0), (1e6, -1e6, 1e6), (1e150, 0.0, 0.0)]:
        p1 = [[ox, oy, oz], [ox + scale, oy + scale, oz], [ox + 2 * scale, oy, oz]]
        p2 = [[ox, oy + scale, oz], [ox + scale, oy, oz], [ox + 2 * scale, oy + scale, oz]]
        case("intersect3d", p1, p2, 1e-9, 1e-12)
        p1s = [[ox + 1000 * scale, oy + 1000 * scale, oz], [ox + 1001 * scale, oy + 1001 * scale, oz]]
        p2s = [[ox + 1000 * scale, oy + 1001 * scale, oz], [ox + 1001 * scale, oy + 1000 * scale, oz]]
        case("intersect3d", p1s, p2s, 1e-9, 1e-12)

# 3D tolerance variations
base1_3 = [[0, 0, 0], [10, 0, 0]]
base2_3 = [[0, 1e-6, 0], [10, 1e-6, 0]]
for rt in GOOD_TOLS:
    for at in GOOD_TOLS:
        case("intersect3d", base1_3, base2_3, rt, at)

# invalid tolerances 3D
for bad in [-1.0, -1e-12, float("nan"), float("inf"), float("-inf")]:
    case("intersect3d", [[0, 0, 0], [1, 1, 0]], [[0, 1, 0], [1, 0, 0]], _s(bad), 1e-12)
    case("intersect3d", [[0, 0, 0], [1, 1, 0]], [[0, 1, 0], [1, 0, 0]], 1e-9, _s(bad))

# nan/inf in 3D coordinates - one at a time
for bv in bad_vals:
    for coord in range(3):
        p_bad = [0.0, 0.0, 0.0]
        p_bad[coord] = bv
        case("intersect3d", [p_bad, [1, 1, 1]], [[0, 1, 0], [1, 0, 0]], 1e-9, 1e-12)
        case("intersect3d", [[0, 0, 0], p_bad], [[0, 1, 0], [1, 0, 0]], 1e-9, 1e-12)
        case("intersect3d", [[0, 0, 0], [1, 1, 1]], [p_bad, [1, 0, 0]], 1e-9, 1e-12)
        case("intersect3d", [[0, 0, 0], [1, 1, 1]], [[0, 1, 0], p_bad], 1e-9, 1e-12)
        # one-point polyline
        case("intersect3d", [p_bad], [[0, 0, 0], [1, 1, 1]], 1e-9, 1e-12)
        case("intersect3d", [[0, 0, 0], [1, 1, 1]], [p_bad], 1e-9, 1e-12)

# 3D sizes 0-20
for n in range(0, 21):
    p1 = [[float(i), float(i % 2), 0.0] for i in range(n)]
    p2 = [[float(i), 0.5, 0.0] for i in range(n)]
    case("intersect3d", p1, p2, 1e-9, 1e-12)
# up to 200 3D
p1_200_3 = [[float(i), float((-1) ** i), 0.0] for i in range(200)]
p2_200_3 = [[float(i), 0.3 * float((-1) ** (i + 1)), 0.0] for i in range(200)]
case("intersect3d", p1_200_3, p2_200_3, 1e-9, 1e-12)
p1b3 = [[float(i) * 0.1, math.sin(i * 0.2), math.cos(i * 0.1)] for i in range(200)]
p2b3 = [[float(i) * 0.1, math.cos(i * 0.2), math.sin(i * 0.1)] for i in range(200)]
case("intersect3d", p1b3, p2b3, 1e-9, 1e-12)
# --- random 2D cases ---
def _rpt2(scale, ox=0.0, oy=0.0):
    return [ox + rnd.uniform(-scale, scale), oy + rnd.uniform(-scale, scale)]

for i in range(120):
    n1 = rnd.randint(2, 12)
    n2 = rnd.randint(2, 12)
    scale = [1e-9, 1e-3, 1.0, 100.0, 1e6][i % 5]
    ox = [0.0, 1.0, 1e6, -1e6, 1e8][i % 5]
    oy = [0.0, -1.0, 1e6, 1e6, -1e8][i % 5]
    p1 = [_rpt2(scale, ox, oy) for _ in range(n1)]
    p2 = [_rpt2(scale, ox, oy) for _ in range(n2)]
    rt = [0.0, 1e-12, 1e-9, 1e-6, 1e-3][i % 5]
    at = [0.0, 1e-12, 1e-9, 1e-6, 1e-3][(i + 1) % 5]
    case("intersect2d", p1, p2, rt, at)

# random 2D with integer-grid intersections
for i in range(40):
    n1 = rnd.randint(2, 20)
    n2 = rnd.randint(2, 20)
    p1 = [[float(rnd.randint(-5, 5)), float(rnd.randint(-5, 5))] for _ in range(n1)]
    p2 = [[float(rnd.randint(-5, 5)), float(rnd.randint(-5, 5))] for _ in range(n2)]
    case("intersect2d", p1, p2, 1e-9, 1e-12)

# random 2D longer polylines
for i in range(30):
    n1 = rnd.randint(20, 80)
    n2 = rnd.randint(20, 80)
    p1 = [_rpt2(10.0) for _ in range(n1)]
    p2 = [_rpt2(10.0) for _ in range(n2)]
    case("intersect2d", p1, p2, 1e-9, 1e-12)

# random 2D near-miss / near-hit
for i in range(40):
    # construct two segments that nearly touch
    x = rnd.uniform(-10, 10)
    y = rnd.uniform(-10, 10)
    eps = [0.0, 1e-15, 1e-12, 1e-9, 1e-6, 1e-3, 1.0][i % 7]
    p1 = [[x, y - 1], [x, y + 1]]
    p2 = [[x - 1, y + eps], [x + 1, y + eps]]
    case("intersect2d", p1, p2, 1e-9, 1e-12)

# --- random 3D cases ---
def _rpt3(scale, ox=0.0, oy=0.0, oz=0.0):
    return [ox + rnd.uniform(-scale, scale), oy + rnd.uniform(-scale, scale), oz + rnd.uniform(-scale, scale)]

for i in range(120):
    n1 = rnd.randint(2, 12)
    n2 = rnd.randint(2, 12)
    scale = [1e-9, 1e-3, 1.0, 100.0, 1e6][i % 5]
    ox = [0.0, 1.0, 1e6, -1e6, 1e8][i % 5]
    oy = [0.0, -1.0, 1e6, 1e6, -1e8][i % 5]
    oz = [0.0, 0.5, -1e6, 1e6, 0.0][i % 5]
    p1 = [_rpt3(scale, ox, oy, oz) for _ in range(n1)]
    p2 = [_rpt3(scale, ox, oy, oz) for _ in range(n2)]
    rt = [0.0, 1e-12, 1e-9, 1e-6, 1e-3][i % 5]
    at = [0.0, 1e-12, 1e-9, 1e-6, 1e-3][(i + 1) % 5]
    case("intersect3d", p1, p2, rt, at)

for i in range(40):
    n1 = rnd.randint(2, 20)
    n2 = rnd.randint(2, 20)
    p1 = [[float(rnd.randint(-5, 5)), float(rnd.randint(-5, 5)), float(rnd.randint(-5, 5))] for _ in range(n1)]
    p2 = [[float(rnd.randint(-5, 5)), float(rnd.randint(-5, 5)), float(rnd.randint(-5, 5))] for _ in range(n2)]
    case("intersect3d", p1, p2, 1e-9, 1e-12)

for i in range(30):
    n1 = rnd.randint(20, 80)
    n2 = rnd.randint(20, 80)
    p1 = [_rpt3(10.0) for _ in range(n1)]
    p2 = [_rpt3(10.0) for _ in range(n2)]
    case("intersect3d", p1, p2, 1e-9, 1e-12)

# random 3D near-miss / near-hit (skew distance)
for i in range(40):
    x = rnd.uniform(-10, 10)
    y = rnd.uniform(-10, 10)
    eps = [0.0, 1e-15, 1e-12, 1e-9, 1e-6, 1e-3, 1.0][i % 7]
    p1 = [[x, y - 1, 0.0], [x, y + 1, 0.0]]
    p2 = [[x - 1, y, eps], [x + 1, y, eps]]
    case("intersect3d", p1, p2, 1e-9, 1e-12)
# more 2D: same-point intersections from different segments
# vertical line crosses a staircase at same x
stair = []
for i in range(10):
    stair.append([float(i), 0.0])
    stair.append([float(i), 1.0])
    stair.append([float(i + 1), 1.0])
    stair.append([float(i + 1), 0.0])
cross = [[5.0, -1.0], [5.0, 2.0]]
case("intersect2d", stair, cross, 1e-9, 1e-12)
case("intersect2d", cross, stair, 1e-9, 1e-12)

# overlapping collinear segments produce no intersection points? Python virtual+within gives endpoints
case("intersect2d", [[0, 0], [5, 0]], [[2, 0], [3, 0]], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [1, 1]], [[0, 0], [1, 1]], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [2, 2]], [[1, 1], [3, 3]], 1e-9, 1e-12)

# nearly touching endpoint
case("intersect2d", [[0, 0], [1, 0]], [[1 + 1e-13, 0], [2, 0]], 1e-9, 1e-12)
case("intersect2d", [[0, 0], [1, 0]], [[1 + 1e-6, 0], [2, 0]], 1e-9, 1e-12)

# 3D more
case("intersect3d", stair_3 := [[float(i), float((i%2)*2), 0.0] for i in range(40)], [[5.0, -1.0, 0.0], [5.0, 3.0, 0.0]], 1e-9, 1e-12)
case("intersect3d", [[0,0,0],[5,0,0]], [[2,0,0],[3,0,0]], 1e-9, 1e-12)
case("intersect3d", [[0,0,0],[1,1,1]], [[0,0,0],[1,1,1]], 1e-9, 1e-12)

# large coordinate random but valid
for i in range(30):
    n1 = rnd.randint(2, 8)
    n2 = rnd.randint(2, 8)
    p1 = [_rpt2(1e8, 1e8, -1e8) for _ in range(n1)]
    p2 = [_rpt2(1e8, 1e8, -1e8) for _ in range(n2)]
    case("intersect2d", p1, p2, 1e-9, 1e-12)

for i in range(30):
    n1 = rnd.randint(2, 8)
    n2 = rnd.randint(2, 8)
    p1 = [_rpt3(1e8, 1e8, -1e8, 1e7) for _ in range(n1)]
    p2 = [_rpt3(1e8, 1e8, -1e8, 1e7) for _ in range(n2)]
    case("intersect3d", p1, p2, 1e-9, 1e-12)

# tiny coordinate random
for i in range(30):
    n1 = rnd.randint(2, 8)
    n2 = rnd.randint(2, 8)
    p1 = [_rpt2(1e-9, 1e-9, -1e-9) for _ in range(n1)]
    p2 = [_rpt2(1e-9, 1e-9, -1e-9) for _ in range(n2)]
    case("intersect2d", p1, p2, 1e-9, 1e-12)

for i in range(30):
    n1 = rnd.randint(2, 8)
    n2 = rnd.randint(2, 8)
    p1 = [_rpt3(1e-9, 1e-9, -1e-9, 1e-10) for _ in range(n1)]
    p2 = [_rpt3(1e-9, 1e-9, -1e-9, 1e-10) for _ in range(n2)]
    case("intersect3d", p1, p2, 1e-9, 1e-12)

# more error cases: bad tol types/values already covered; add rel_tol/abs_tol combos
for rt in ["nan", "inf", "-inf", -1.0]:
    for at in [0.0, 1e-9]:
        case("intersect2d", [[0, 0], [1, 1]], [[0, 1], [1, 0]], _s(rt) if isinstance(rt, float) else rt, at)
        case("intersect3d", [[0, 0, 0], [1, 1, 0]], [[0, 1, 0], [1, 0, 0]], _s(rt) if isinstance(rt, float) else rt, at)
for at in ["nan", "inf", "-inf", -1.0]:
    for rt in [0.0, 1e-9]:
        case("intersect2d", [[0, 0], [1, 1]], [[0, 1], [1, 0]], rt, _s(at) if isinstance(at, float) else at)
        case("intersect3d", [[0, 0, 0], [1, 1, 0]], [[0, 1, 0], [1, 0, 0]], rt, _s(at) if isinstance(at, float) else at)

def _dispatch(fn, a):
    if fn == "intersect2d":
        p1 = _list2(a[0])
        p2 = _list2(a[1])
        rel_tol = float(_num(a[2]))
        abs_tol = float(_num(a[3]))
        res = intersect_polylines_2d(p1, p2, rel_tol=rel_tol, abs_tol=abs_tol)
        return _norm(res)
    if fn == "intersect3d":
        p1 = _list3(a[0])
        p2 = _list3(a[1])
        rel_tol = float(_num(a[2]))
        abs_tol = float(_num(a[3]))
        res = intersect_polylines_3d(p1, p2, rel_tol=rel_tol, abs_tol=abs_tol)
        return _norm(res)
    raise AssertionError((fn, a))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except (ValueError, OverflowError, ArithmeticError, TypeError, IndexError, ZeroDivisionError) as e:
        return {"error": type(e).__name__}
    except AssertionError as e:
        if e.args and isinstance(e.args[0], tuple):
            raise
        return {"error": type(e).__name__}


def test_polyline_upstream_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
