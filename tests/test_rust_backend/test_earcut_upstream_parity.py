# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: mapbox earcut (upstream 5e3dc6c95) against Rust.

Every case is one call to the earcut function. Triangles compare as
exact coordinate sequences in output order.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Vec2, Vec3
from ezdxf.math.triangulation import mapbox_earcut_2d, mapbox_earcut_3d
from ezdxf.render import forms

from ._bridge import assert_parity

CASES: list[dict] = []


def _j(v):
    if isinstance(v, float):
        if math.isnan(v):
            return "nan"
        if math.isinf(v):
            return "inf" if v > 0 else "-inf"
    if isinstance(v, list):
        return [_j(x) for x in v]
    return v


def case(ext, holes, op):
    CASES.append({"id": f"earcut:{len(CASES)}", "fn": "earcut", "args": [_j(ext), _j(holes), op]})


def v2list(pts):
    return [[p.x, p.y] for p in Vec2.list(pts)]


def v3list(pts):
    return [[p.x, p.y, p.z] for p in Vec3.list(pts)]


def _tri(tris):
    return [[[p.x, p.y] for p in t] for t in tris]


def _tri3(tris):
    return [[[p.x, p.y, p.z] for p in t] for t in tris]


def _f(v):
    if isinstance(v, str):
        if v == "nan":
            return float("nan")
        if v == "inf":
            return float("inf")
        if v == "-inf":
            return float("-inf")
    if isinstance(v, list):
        return [_f(x) for x in v]
    return v


def python_expected(c: dict):
    a = c["args"]
    op = a[2]
    try:
        if op == "triangles":
            ext = Vec2.list(_f(a[0]))
            holes = [Vec2.list(_f(h)) for h in a[1]] if a[1] else None
            return _tri(mapbox_earcut_2d(ext, holes))
        ext3 = Vec3.list(_f(a[0]))
        holes3 = [Vec3.list(_f(h)) for h in a[1]] if a[1] else None
        return _tri3(list(mapbox_earcut_3d(ext3, holes3)))
    except (ValueError, TypeError, ZeroDivisionError) as e:
        return {"error": type(e).__name__}


# --- basic 2D sizes / winding / closure / repeats / collinear ---
SQUARE = v2list(forms.square(2))
SQUARE_CW = list(reversed(SQUARE))
TRI = [[0.0, 0.0], [4.0, 0.0], [2.0, 3.0]]
TRI_CW = list(reversed(TRI))

for op in ("triangles",):
    case([], [], op)
    case([[0.0, 0.0]], [], op)
    case([[0.0, 0.0], [1.0, 1.0]], [], op)
    case(TRI, [], op)
    case(TRI_CW, [], op)
    case(SQUARE, [], op)
    case(SQUARE_CW, [], op)
    case(SQUARE + [SQUARE[0]], [], op)  # closed
    case(TRI + [TRI[0]], [], op)
    # repeated / collinear
    case([[0, 0], [0, 0], [4, 0], [4, 4], [0, 4]], [], op)
    case([[0, 0], [2, 0], [2, 0], [2, 2], [0, 2]], [], op)
    case([[0, 0], [1, 0], [2, 0], [2, 2], [0, 2]], [], op)
    case([[0, 0], [2, 2], [4, 0], [4, 4], [0, 4]], [], op)  # self-intersecting
    case([[0, 0], [4, 0], [4, 4], [0, 4], [2, 2]], [], op)
    case([[0, 0], [1, 1], [2, 0], [3, 1], [4, 0], [4, 4], [0, 4]], [], op)

# --- star / self-intersecting / grid-like ---
for n in (5, 7, 8, 12, 20, 40):
    star = []
    for i in range(n * 2):
        a = 2 * math.pi * i / (n * 2)
        r = 5.0 if i % 2 == 0 else 2.0
        star.append([r * math.cos(a), r * math.sin(a)])
    case(star, [], "triangles")
    case(list(reversed(star)), [], "triangles")

# grid polygon
grid = [[0, 0], [3, 0], [3, 1], [1, 1], [1, 2], [3, 2], [3, 3], [0, 3]]
case(grid, [], "triangles")
case(list(reversed(grid)), [], "triangles")

# --- sizes around hash threshold 79..82 and 200 ---
for n in (79, 80, 81, 82, 83, 120, 200):
    ring = [[10 * math.cos(2 * math.pi * i / n), 10 * math.sin(2 * math.pi * i / n)] for i in range(n)]
    case(ring, [], "triangles")
    case(list(reversed(ring)), [], "triangles")

# --- holes 0..4 with various sizes ---
BIG = v2list(forms.square(10, center=True))
HOLE1 = v2list(forms.square(2, center=True))
HOLE2 = v2list(forms.translate(forms.square(1, center=True), (-3, -3)))
HOLE3 = v2list(forms.translate(forms.square(1, center=True), (3, 3)))
HOLE4 = v2list(forms.translate(forms.square(1, center=True), (3, -3)))
case(BIG, [], "triangles")
case(BIG, [HOLE1], "triangles")
case(BIG, [HOLE2, HOLE3], "triangles")
case(BIG, [HOLE2, HOLE3, HOLE4], "triangles")
case(BIG, [HOLE2, HOLE3, HOLE4, v2list(forms.translate(forms.square(1, center=True), (-3, 3)))], "triangles")

# hole with 0 points (ignored), 1 point (steiner), 2 points (error), 3+ points
case(BIG, [[]], "triangles")
case(BIG, [[[0.0, 0.0]]], "triangles")
case(BIG, [[[-1, -1], [0, 1]]], "triangles")  # 2-point hole -> error
case(BIG, [v2list(forms.square(1, center=True))], "triangles")
case([], [[[-1, -1], [0, 1]]], "triangles")  # empty exterior with bad hole
case([], [[]], "triangles")
case([], [[[0.0, 0.0]]], "triangles")

# holes touching each other / edge / outside / overlap
case(BIG, [v2list(forms.square(2, center=True)), v2list(forms.translate(forms.square(2, center=True), (2, 0)))], "triangles")
case(BIG, [[[ -5, -5], [0, -5], [0, 0], [-5, 0]]], "triangles")  # touches edge
case(BIG, [[[20, 20], [21, 20], [21, 21]]], "triangles")  # outside
case(BIG, [v2list(forms.square(3, center=True)), v2list(forms.square(2, center=True))], "triangles")  # overlap

# very small / very large / far-from-origin
for scale, origin in ((1e-12, 0.0), (1e-6, 0.0), (1e6, 0.0), (1e12, 0.0), (1.0, 1e9), (1.0, -1e9)):
    sq = [[origin + scale * x, origin + scale * y] for x, y in [(0, 0), (1, 0), (1, 1), (0, 1)]]
    case(sq, [], "triangles")
    hole = [[origin + scale * (0.25 + 0.25 * x), origin + scale * (0.25 + 0.25 * y)] for x, y in [(0, 0), (1, 0), (1, 1), (0, 1)]]
    case(sq, [hole], "triangles")

# --- nan / inf in each place (2D) ---
BAD = [float("nan"), float("inf"), float("-inf")]
base_sq = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
for bad in BAD:
    for i in range(4):
        for j in range(2):
            ext = [list(p) for p in base_sq]
            ext[i][j] = bad
            case(ext, [], "triangles")
    # in hole
    for i in range(4):
        for j in range(2):
            hole = [list(p) for p in [[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]]]
            hole[i][j] = bad
            case(base_sq, [hole], "triangles")
    # bad in exterior with empty exterior? (already empty) / bad hole with empty exterior
    case([], [[[bad, 0.0], [1.0, 0.0], [0.0, 1.0]]], "triangles")
    case([], [[[0.0, bad], [1.0, 0.0], [0.0, 1.0]]], "triangles")

# also huge values that may overflow in intermediate float ops? use very large finite
for big in (1e308, -1e308, 1e307, -1e307):
    case([[big, 0.0], [0.0, big], [-big, 0.0], [0.0, -big]], [], "triangles")

# --- 3D basic / planes / 3 points with holes / closure / nan inf ---
SQ3 = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0]]
TILT = [[0.0, 0.0, 0.0], [4.0, 0.0, 1.0], [4.0, 4.0, 1.0], [0.0, 4.0, 0.0]]
VERTX = [[0.0, 0.0, 0.0], [0.0, 4.0, 0.0], [0.0, 4.0, 4.0], [0.0, 0.0, 4.0]]
NEGZ = [[0.0, 0.0, -1.0], [1.0, 0.0, -1.0], [1.0, 1.0, -1.0], [0.0, 1.0, -1.0]]
DIAG = [[1.0, 2.0, 3.0], [5.0, 2.0, 4.0], [5.0, 6.0, 5.0], [1.0, 6.0, 4.0]]

for ext3 in (SQ3, TILT, VERTX, NEGZ, DIAG, SQ3 + [SQ3[0]], list(reversed(SQ3))):
    case(ext3, [], "triangles3d")

case(SQ3, [[[1.0, 1.0, 0.0], [2.0, 1.0, 0.0], [2.0, 2.0, 0.0], [1.0, 2.0, 0.0]]], "triangles3d")
case(TILT, [[[1.0, 1.0, 0.25], [2.0, 1.0, 0.25], [2.0, 2.0, 0.25], [1.0, 2.0, 0.25]]], "triangles3d")
case([], [], "triangles3d")
case(SQ3[:1], [], "triangles3d")
case(SQ3[:2], [], "triangles3d")
case(SQ3[:3], [], "triangles3d")
# 3 points with hole - Python returns triangle directly only without holes
case(SQ3[:3], [[[0.2, 0.2, 0.0]]], "triangles3d")
case(SQ3[:3], [[[0.2, 0.2, 0.0], [0.3, 0.2, 0.0], [0.3, 0.3, 0.0]]], "triangles3d")
case(SQ3[:3], [[[0.2, 0.2, 0.0], [0.3, 0.2, 0.0]]], "triangles3d")  # 2-point hole error

# 3D nan/inf
for bad in BAD:
    for i in range(4):
        for j in range(3):
            ext = [list(p) for p in SQ3]
            ext[i][j] = bad
            case(ext, [], "triangles3d")
    for i in range(4):
        for j in range(3):
            hole = [[1.0, 1.0, 0.0], [2.0, 1.0, 0.0], [2.0, 2.0, 0.0], [1.0, 2.0, 0.0]]
            hole[i][j] = bad
            case(SQ3, [hole], "triangles3d")
    case([], [[[bad, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]], "triangles3d")

# collinear 3D (all points on one line) -> ZeroDivisionError in normal calc
case([[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [2.0, 2.0, 2.0], [3.0, 3.0, 3.0]], [], "triangles3d")
case([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]], [], "triangles3d")

# --- seeded random cases (like .scratch/fuzz_earcut.py) ---

def _ring(rng, n, cx, cy, s, kind):
    if kind == "star":
        return [[cx + s * (1.0 if i % 2 else 0.4) * math.cos(math.tau * i / n),
                 cy + s * (1.0 if i % 2 else 0.4) * math.sin(math.tau * i / n)] for i in range(n)]
    if kind == "noise":
        return [[cx + s * rng.uniform(0.3, 1.0) * math.cos(math.tau * i / n),
                 cy + s * rng.uniform(0.3, 1.0) * math.sin(math.tau * i / n)] for i in range(n)]
    if kind == "cross":
        return [[cx + rng.uniform(-s, s), cy + rng.uniform(-s, s)] for _ in range(n)]
    if kind == "grid":
        return [[cx + s * rng.randint(-3, 3), cy + s * rng.randint(-3, 3)] for _ in range(n)]
    if kind == "line":
        return [[cx + s * i, cy + s * i] for i in range(n)]
    return [[cx + s * math.cos(math.tau * i / n), cy + s * math.sin(math.tau * i / n)] for i in range(n)]


def _poly(rng):
    s = 10.0 ** rng.choice([0, 0, 0, 1, 2, -3, -7, 6, 12])
    o = rng.choice([0.0, 0.0, 0.0, 1e3, 1e6, -5.0])
    k = rng.choice(["star", "noise", "cross", "grid", "line", "reg", "noise", "star"])
    n = rng.choice([0, 1, 2, 3, 3, 4, 4, 5, 6, 8, 12, 20, 40, 79, 80, 81, 82, 120, 200])
    ext = _ring(rng, n, o, o, s, k)
    holes = []
    for _ in range(rng.choice([0, 0, 0, 1, 1, 2, 4])):
        m = rng.choice([0, 1, 1, 2, 3, 4, 4, 6, 10])
        holes.append(_ring(rng, m, o + rng.uniform(-0.4, 0.4) * s, o + rng.uniform(-0.4, 0.4) * s,
                            s * rng.choice([0.05, 0.1, 0.2, 0.5]),
                            rng.choice(["reg", "star", "noise", "cross"])))
    if ext and rng.random() < 0.2:
        ext.append(list(ext[0]))
    if len(ext) > 2 and rng.random() < 0.15:
        i = rng.randrange(len(ext))
        ext.insert(i, list(ext[i]))
    for q in [ext] + holes:
        if rng.random() < 0.4:
            q.reverse()
    if rng.random() < 0.08:
        q = rng.choice([ext] + holes)
        if q:
            q[rng.randrange(len(q))][rng.randrange(2)] = rng.choice([float("nan"), float("inf"), float("-inf")])
    return ext, holes


def _lift(pts, M):
    out = []
    for p in pts:
        x, y = p[0], p[1]
        if isinstance(x, float) and (math.isnan(x) or math.isinf(x)):
            out.append([x, y, 1.0])
            continue
        if isinstance(y, float) and (math.isnan(y) or math.isinf(y)):
            out.append([x, y, 1.0])
            continue
        out.append([M[0][0] * x + M[1][0] * y + M[2][0],
                    M[0][1] * x + M[1][1] * y + M[2][1],
                    M[0][2] * x + M[1][2] * y + M[2][2]])
    return out


_MATS = [
    ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 0.0)),
    ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 3.0)),
    ((1.0, 0.0, 0.0), (0.0, -1.0, 0.0), (0.0, 0.0, 3.0)),
    ((0.0, 1.0, 0.0), (0.0, 0.0, 1.0), (4.0, 0.0, 0.0)),
    ((1.0, 0.0, 1.0), (0.0, 1.0, 0.5), (0.0, 0.0, 0.0)),
]

for seed in (1, 2, 3, 4, 5, 6, 7, 8):
    rng = random.Random(seed)
    for _ in range(120):
        ext, holes = _poly(rng)
        case(ext, holes, "triangles")
        M = _MATS[rng.randrange(len(_MATS))]
        case(_lift(ext, M), [_lift(h, M) for h in holes], "triangles3d")

# extra error-focused randoms: many 2-point holes / bad coords
for seed in (100, 101, 102):
    rng = random.Random(seed)
    for _ in range(60):
        ext, holes = _poly(rng)
        # force a 2-point hole sometimes
        if rng.random() < 0.5:
            holes.append([[rng.uniform(-1, 1), rng.uniform(-1, 1)], [rng.uniform(-1, 1), rng.uniform(-1, 1)]])
        case(ext, holes, "triangles")
    for _ in range(40):
        ext = _ring(rng, rng.choice([3, 4, 5, 10]), 0.0, 0.0, 1.0, "noise")
        # inject nan/inf
        if ext:
            ext[rng.randrange(len(ext))][rng.randrange(2)] = rng.choice([float("nan"), float("inf"), float("-inf")])
        case(ext, [], "triangles")


# holes whose leftmost points differ only in the sign of zero: -0.0 == 0.0 in the sort key
rng = random.Random(3)
for _ in range(200):
    holes = []
    for y in rng.sample([-7.0, -3.0, 0.0, 4.0], rng.randint(2, 4)):
        zero = rng.choice([0.0, -0.0])
        holes.append([[zero, y], [1.0 + rng.random(), y], [1.0, y + 1.5]])
    case([[-9.0, -9.0], [9.0, -9.0], [9.0, 9.0], [-9.0, 9.0]], holes, "triangles")


def test_earcut_upstream_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
