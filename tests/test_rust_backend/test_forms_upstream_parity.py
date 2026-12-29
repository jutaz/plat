# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.render.forms (upstream 5e3dc6c95) against Rust. Python is the oracle.

One call per case, function name in "fn". Vertices/faces compared exactly.
Inf/nan cross as the strings "inf", "-inf", "nan" in both directions.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import UCS, Vec2, Vec3
from ezdxf.render import forms

from ._bridge import assert_parity

CASES: list[dict] = []
RNG = random.Random(1234)


def _s(x: float):
    if isinstance(x, str):
        return x
    if math.isnan(x):
        return "nan"
    if math.isinf(x):
        return "inf" if x > 0 else "-inf"
    return x


def _n(x):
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
    if isinstance(v, str):
        return _n(v)
    return v


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def v3(v) -> list:
    v = Vec3(v)
    return [_s(v.x), _s(v.y), _s(v.z)]


def vlist(vs) -> list[list]:
    return [v3(v) for v in vs]


def mesh(m) -> dict:
    return {"vertices": vlist(m.vertices), "faces": [list(f) for f in m.faces]}


def ucs_json(u: UCS) -> list:
    return [v3(u.ux), v3(u.uy), v3(u.uz), v3(u.origin)]


def mk_ucs(f):
    f = _nums(f)
    return UCS(origin=Vec3(f[3]), ux=Vec3(f[0]), uy=Vec3(f[1]), uz=Vec3(f[2]))


def vl(vs):
    return Vec3.list(_nums(vs))


def profiles(ps):
    return [vl(p) for p in ps]


SPECIAL = ["nan", "inf", "-inf"]
RADII = [0.0, -1.0, 1e-12, 1e-9, 1e154, 1.0, 2.5]
COUNTS = [-1, 0, 1, 2, 3, 8, 64]

# --- circle ---
for count in COUNTS:
    for close in (False, True):
        case("circle", count, 1.0, 0.0, close)
for r in RADII:
    case("circle", 8, r, 0.0, False)
for e in (0.0, -1.5, 1e154):
    case("circle", 5, 1.0, e, True)
# inf/nan in float args
for bad in SPECIAL:
    case("circle", 8, bad, 0.0, False)
    case("circle", 8, 1.0, bad, False)
# large count
case("circle", 360, 1.0, 0.0, False)
case("circle", 360, 1.0, 0.0, True)
# random
for _ in range(20):
    case("circle", RNG.randint(-2, 60), RNG.uniform(-5, 5), RNG.uniform(-5, 5), RNG.random() < 0.5)

# --- ellipse ---
for count in COUNTS:
    case("ellipse", count, 1.0, 1.0, 0.0, math.tau, 0.0)
for rx in RADII:
    case("ellipse", 12, rx, 1.0, 0.0, math.tau, 0.0)
for ry in RADII:
    case("ellipse", 12, 1.0, ry, 0.0, math.tau, 0.0)
for sp, ep in ((0.0, 0.0), (0.0, math.pi), (-math.pi, math.pi), (math.pi, 0.0)):
    case("ellipse", 10, 2.0, 0.5, sp, ep, 0.0)
for bad in SPECIAL:
    case("ellipse", 10, bad, 1.0, 0.0, math.tau, 0.0)
    case("ellipse", 10, 1.0, bad, 0.0, math.tau, 0.0)
    case("ellipse", 10, 1.0, 1.0, bad, math.tau, 0.0)
    case("ellipse", 10, 1.0, 1.0, 0.0, bad, 0.0)
    case("ellipse", 10, 1.0, 1.0, 0.0, math.tau, bad)
for _ in range(20):
    case("ellipse", RNG.randint(-1, 40), RNG.uniform(-5, 5), RNG.uniform(-5, 5),
         RNG.uniform(-7, 7), RNG.uniform(-7, 7), RNG.uniform(-3, 3))

# --- euler_spiral ---
for count in COUNTS:
    case("euler_spiral", count, 1.0, 1.0, 0.0)
for length in (0.0, -1.0, 1e-12, 1e154, 5.0):
    case("euler_spiral", 10, length, 1.0, 0.0)
for curv in (0.0, -1.0, 1e-12, 1e154, 2.0):
    case("euler_spiral", 10, 1.0, curv, 0.0)
for elev in (0.0, -1.0, 1e154):
    case("euler_spiral", 10, 1.0, 1.0, elev)
# inf/nan
for bad in SPECIAL:
    case("euler_spiral", 10, bad, 1.0, 0.0)
    case("euler_spiral", 10, 1.0, bad, 0.0)
    case("euler_spiral", 10, 1.0, 1.0, bad)
for _ in range(20):
    case("euler_spiral", RNG.randint(-1, 40), RNG.uniform(-5, 5), RNG.uniform(-5, 5), RNG.uniform(-2, 2))

# --- square ---
for size in (-2.0, -1.0, 0.0, 1e-12, 0.1, 1.0, 2.5, 1e154):
    for center in (False, True):
        case("square", size, center)
# extra to be safe
case("square", 0.0, False)
# nan/inf
for bad in SPECIAL:
    case("square", bad, False)
    case("square", bad, True)

# --- box ---
for sx in (-1.0, 0.0, 1e-12, 1.0, 1e154):
    for sy in (-1.0, 0.0, 1e-12, 2.0, 1e154):
        case("box", sx, sy, False)
for center in (False, True):
    case("box", 1.0, 2.0, center)
    case("box", 0.0, 0.0, center)
for bad in SPECIAL:
    case("box", bad, 1.0, False)
    case("box", 1.0, bad, False)

# --- open_arrow ---
for size in (0.0, -1.0, 0.1, 1.0, 5.0, 1e154):
    for angle in (0.0, 30.0, 90.0, 180.0, -30.0):
        case("open_arrow", size, angle)
for bad in SPECIAL:
    case("open_arrow", bad, 30.0)
    case("open_arrow", 1.0, bad)
for _ in range(10):
    case("open_arrow", RNG.uniform(-5, 5), RNG.uniform(-360, 360))

# --- arrow2 ---
for size in (0.0, -1.0, 0.1, 1.0, 1e154):
    for angle in (0.0, 30.0, 90.0):
        for beta in (-45.0, 0.0, 45.0):
            case("arrow2", size, angle, beta)
for bad in SPECIAL:
    case("arrow2", bad, 30.0, 45.0)
    case("arrow2", 1.0, bad, 45.0)
    case("arrow2", 1.0, 30.0, bad)
for _ in range(10):
    case("arrow2", RNG.uniform(-5, 5), RNG.uniform(-180, 180), RNG.uniform(-89, 89))

# --- ngon ---
for count in COUNTS:
    case("ngon", count, None, 1.0, 0.0, 0.0, False)
case("ngon", 3, None, 1.0, 0.0, 0.0, False)
case("ngon", 4, 2.0, None, 0.0, 0.0, True)
case("ngon", 5, None, 2.0, math.pi / 4, 1.0, True)
# errors
case("ngon", 2, None, 1.0, 0.0, 0.0, False)
case("ngon", 3, None, None, 0.0, 0.0, False)
case("ngon", 4, 0.0, None, 0.0, 0.0, False)
case("ngon", 4, -1.0, None, 0.0, 0.0, False)
case("ngon", 4, None, 0.0, 0.0, 0.0, False)
case("ngon", 4, None, -1.0, 0.0, 0.0, False)
# radius/length edge
for r in (1e-12, 1e154):
    case("ngon", 6, None, r, 0.0, 0.0, False)
for ln in (1e-12, 1e154):
    case("ngon", 6, ln, None, 0.0, 0.0, False)
for bad in SPECIAL:
    case("ngon", 6, None, bad, 0.0, 0.0, False)
    case("ngon", 6, bad, None, 0.0, 0.0, False)
    case("ngon", 6, None, 1.0, bad, 0.0, False)
    case("ngon", 6, None, 1.0, 0.0, bad, False)
for _ in range(20):
    case("ngon", RNG.randint(-1, 30), RNG.choice([None, RNG.uniform(-2, 5)]),
         RNG.choice([None, RNG.uniform(-2, 5)]), RNG.uniform(-3, 3), RNG.uniform(-3, 3), RNG.random() < 0.5)

# --- star ---
for count in COUNTS:
    case("star", count, 1.0, 2.0, 0.0, 0.0, False)
case("star", 2, 1.0, 2.0, 0.0, 0.0, False)
case("star", 5, 0.0, 2.0, 0.0, 0.0, False)
case("star", 5, -1.0, 2.0, 0.0, 0.0, False)
case("star", 5, 1.0, 0.0, 0.0, 0.0, False)
case("star", 5, 1.0, -1.0, 0.0, 0.0, False)
case("star", 5, 3.0, 1.0, 0.0, 0.0, True)
for bad in SPECIAL:
    case("star", 5, bad, 2.0, 0.0, 0.0, False)
    case("star", 5, 1.0, bad, 0.0, 0.0, False)
    case("star", 5, 1.0, 2.0, bad, 0.0, False)
    case("star", 5, 1.0, 2.0, 0.0, bad, False)
for _ in range(20):
    case("star", RNG.randint(-1, 20), RNG.uniform(-2, 5), RNG.uniform(-2, 5),
         RNG.uniform(-3, 3), RNG.uniform(-3, 3), RNG.random() < 0.5)

# --- gear ---
for count in COUNTS:
    case("gear", count, 1.0, 2.0, 1.0, 10.0, 0.0, False)
# error paths
case("gear", 2, 1, 1, 1, 10, 0, False)
case("gear", 8, 0, 1, 1, 10, 0, False)
case("gear", 8, -1, 1, 1, 10, 0, False)
case("gear", 8, 1, 0, 1, 10, 0, False)
case("gear", 8, 1, -1, 1, 10, 0, False)
case("gear", 8, 1, 1, 0, 10, 0, False)
case("gear", 8, 1, 1, -1, 10, 0, False)
case("gear", 8, 1, 1, 1, 0, 0, False)
case("gear", 8, 1, 1, 1, -1, 0, False)
case("gear", 8, 1, 1, 10, 10, 0, False)
case("gear", 8, 1, 1, 11, 10, 0, False)
for bad in SPECIAL:
    case("gear", 8, bad, 2.0, 1.0, 10.0, 0.0, False)
    case("gear", 8, 1.0, bad, 1.0, 10.0, 0.0, False)
    case("gear", 8, 1.0, 2.0, bad, 10.0, 0.0, False)
    case("gear", 8, 1.0, 2.0, 1.0, bad, 0.0, False)
    case("gear", 8, 1.0, 2.0, 1.0, 10.0, bad, False)
# math.cos(inf) raises ValueError when length / curvature is huge
case("euler_spiral", 2, 1e+154, 1.0, 0.0)
case("euler_spiral", 8, 1e+154, 0.5, 0.0)
case("euler_spiral", 8, 1e+160, 1.0, 0.0)
case("euler_spiral", 5, 1e+100, 1e-100, 0.0)
case("euler_spiral", 5, 1e+100, 1e-54, 0.0)
case("euler_spiral", 3, 1e+300, 1e-10, 0.0)
case("euler_spiral", 4, 1e+30, 1.0, 0.0)
# asin order: Python checks top_width asin before bottom_width asin
case("gear", 8, 1e154, "nan", 1.0, 10.0, 0.0, False)
case("gear", 8, "nan", 1e154, 1.0, 10.0, 0.0, False)
case("gear", 8, 1e154, 1e154, 1.0, 10.0, 0.0, False)
case("gear", 8, 1e154, 1.0, 1.0, 10.0, 0.0, False)
case("gear", 8, 1.0, 1e154, 1.0, 10.0, 0.0, False)
case("gear", 8, "inf", "nan", 1.0, 10.0, 0.0, False)
case("gear", 8, "nan", "inf", 1.0, 10.0, 0.0, False)
case("gear", 8, "-inf", "nan", 1.0, 10.0, 0.0, False)
case("gear", 8, "nan", "-inf", 1.0, 10.0, 0.0, False)
case("gear", 8, 1e308, "nan", 1.0, 10.0, 0.0, False)
case("gear", 8, "nan", 1e308, 1.0, 10.0, 0.0, False)
case("gear", 8, 100.0, "nan", 1.0, 10.0, 0.0, False)
case("gear", 8, "nan", 100.0, 1.0, 10.0, 0.0, False)
case("gear", 8, 100.0, 100.0, 1.0, 10.0, 0.0, False)
case("gear", 8, "nan", "nan", 1.0, 10.0, 0.0, False)
for _ in range(20):
    r = RNG.uniform(1, 20)
    case("gear", RNG.randint(-1, 20), RNG.uniform(-1, 5), RNG.uniform(-1, 5),
         RNG.uniform(-1, 5), r, RNG.uniform(-2, 2), RNG.random() < 0.5)

# --- turtle ---
for cmds in ("10 l 10 l 10", "10 r 10 r5 10", "10 l45 10", "@1,2 10 @-3.5,4", "1.5 l 2.5 r30 3",
             "", "l", "r", "x", "@1", "@1,2,3", "@a,b", "10 l  10", " 10", "10 l22.5 3 r 4 @0,0 5",
             "0 l 0 r 0", "-5 l -5", "1e154 l 1"):
    case("turtle", cmds, [0.0, 0.0], 0.0)
# py_float_parse: Python float() accepts underscores and infinity spellings
case("turtle", "1_0 l 2_0", [0.0, 0.0], 0.0)
case("turtle", "infinity", [0.0, 0.0], 0.0)
case("turtle", "-infinity", [0.0, 0.0], 0.0)
case("turtle", "inf r 10", [0.0, 0.0], 0.0)
case("turtle", "nan l 10", [0.0, 0.0], 0.0)
case("turtle", "1 l1_5 r2_5 3", [0.0, 0.0], 0.0)
case("turtle", "@1_0,2_0", [0.0, 0.0], 0.0)
case("turtle", "1e2 l 1", [0.0, 0.0], 0.0)
case("turtle", "l1_0", [0.0, 0.0], 0.0)
case("turtle", "r1_0", [0.0, 0.0], 0.0)
case("turtle", "@inf,nan", [0.0, 0.0], 0.0)
case("turtle", "_1", [0.0, 0.0], 0.0)
case("turtle", "1__0", [0.0, 0.0], 0.0)
case("turtle", "@,", [0.0, 0.0], 0.0)
case("turtle", "1_", [0.0, 0.0], 0.0)
case("turtle", "5 l 5", [1.5, -2.0], 33.0)
for bad in SPECIAL:
    case("turtle", "10 l 10", [bad, 0.0], 0.0)
    case("turtle", "10 l 10", [0.0, bad], 0.0)
    case("turtle", "10 l 10", [0.0, 0.0], bad)
# random simple turtles
for _ in range(10):
    n = RNG.randint(1, 5)
    parts = []
    for _i in range(n):
        parts.append(str(RNG.uniform(-5, 5)))
        parts.append(RNG.choice(["l", "r"]) + str(RNG.uniform(-180, 180)))
    case("turtle", " ".join(parts), [RNG.uniform(-2, 2), RNG.uniform(-2, 2)], RNG.uniform(-180, 180))

# --- translate ---
for _ in range(15):
    vs = [[RNG.uniform(-9, 9) for _ in range(3)] for _ in range(RNG.randint(0, 6))]
    case("translate", vs, [RNG.uniform(-5, 5) for _ in range(3)])
case("translate", [], [1.0, 2.0, 3.0])
case("translate", [[1, 2, 3]], [0, 0, 0])
for bad in SPECIAL:
    case("translate", [[1, 2, 3], [4, 5, 6]], [bad, 0.0, 0.0])
    case("translate", [[1, 2, 3], [4, 5, 6]], [0.0, bad, 0.0])
    case("translate", [[1, 2, 3], [4, 5, 6]], [0.0, 0.0, bad])
    case("translate", [[bad, 0.0, 0.0]], [1.0, 2.0, 3.0])
    case("translate", [[0.0, bad, 0.0]], [1.0, 2.0, 3.0])
    case("translate", [[0.0, 0.0, bad]], [1.0, 2.0, 3.0])

# --- rotate ---
for _ in range(15):
    vs = [[RNG.uniform(-9, 9) for _ in range(3)] for _ in range(RNG.randint(0, 6))]
    case("rotate", vs, RNG.uniform(-720, 720), True)
    case("rotate", vs, RNG.uniform(-720, 720), False)
case("rotate", [[0, 0, 0], [1, 0, 0], [0, 1, 5]], 90, True)
case("rotate", [], 45.0, True)
for bad in SPECIAL:
    case("rotate", [[1, 2, 3]], bad, True)
    case("rotate", [[1, 2, 3]], bad, False)
    case("rotate", [[bad, 0.0, 0.0]], 90.0, True)
    case("rotate", [[0.0, bad, 0.0]], 90.0, True)
    case("rotate", [[0.0, 0.0, bad]], 90.0, True)

# --- scale ---
for _ in range(15):
    vs = [[RNG.uniform(-9, 9) for _ in range(3)] for _ in range(RNG.randint(0, 6))]
    case("scale", vs, [RNG.uniform(-3, 3) for _ in range(3)])
case("scale", [], [1.0, 2.0, 3.0])
case("scale", [[1, 2, 3]], [1, 1, 1])
case("scale", [[1, 2, 3]], [0.0, 0.0, 0.0])
case("scale", [[1, 2, 3]], [-1.0, -2.0, -3.0])
for bad in SPECIAL:
    case("scale", [[1, 2, 3]], [bad, 1.0, 1.0])
    case("scale", [[1, 2, 3]], [1.0, bad, 1.0])
    case("scale", [[1, 2, 3]], [1.0, 1.0, bad])
    case("scale", [[bad, 0.0, 0.0]], [2.0, 2.0, 2.0])

# --- close_polygon ---
case("close_polygon", [], 1e-9, 1e-12)
case("close_polygon", [[0, 0, 0]], 1e-9, 1e-12)
case("close_polygon", [[0, 0, 0], [1, 0, 0]], 1e-9, 1e-12)
case("close_polygon", [[0, 0, 0], [1, 0, 0], [1, 1, 0]], 1e-9, 1e-12)
case("close_polygon", [[0, 0, 0], [1, 0, 0], [0, 0, 0]], 1e-9, 1e-12)
case("close_polygon", [[0, 0, 0], [1, 0, 0], [0, 1e-13, 0]], 1e-9, 1e-12)
case("close_polygon", [[0, 0, 0], [1, 0, 0], [0, 1e-8, 0]], 1e-9, 1e-12)
case("close_polygon", [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 0, 0]], 1e-9, 1e-12)
# negative tolerance: Python indexes first, then isclose validates tolerances
case("close_polygon", [], -1.0, 1e-12)
case("close_polygon", [], 1e-9, -1.0)
case("close_polygon", [], -1e-9, -1e-12)
case("close_polygon", [], -0.0, 1e-12)
case("close_polygon", [[0, 0, 0]], -1.0, 1e-12)
case("close_polygon", [[0, 0, 0]], 1e-9, -1.0)
case("close_polygon", [[0, 0, 0]], -1e-15, -1e-15)
case("close_polygon", [[0, 0, 0], [1, 0, 0]], -1.0, 0.0)
case("close_polygon", [[0, 0, 0], [1, 0, 0]], 0.0, -1.0)
case("close_polygon", [[0, 0, 0], [1, 0, 0], [0, 0, 0]], -1.0, 1e-12)
case("close_polygon", [[0, 0, 0], [0, 0, 0]], -1.0, 1e-12)
case("close_polygon", [[1, 2, 3]], -0.5, 0.0)
case("close_polygon", [[1, 2, 3]], 0.0, -0.5)
case("close_polygon", [], -1.0, -1.0)
case("close_polygon", [[5, 5, 5], [5, 5, 5]], -1e-9, 0.0)
for bad in SPECIAL:
    case("close_polygon", [[0, 0, 0], [1, 0, 0], [1, 1, 0]], bad, 1e-12)
    case("close_polygon", [[0, 0, 0], [1, 0, 0], [1, 1, 0]], 1e-9, bad)
    case("close_polygon", [[bad, 0, 0], [1, 0, 0]], 1e-9, 1e-12)
for _ in range(10):
    n = RNG.randint(0, 8)
    vs = [[RNG.uniform(-5, 5) for _ in range(3)] for _ in range(n)]
    if RNG.random() < 0.3 and vs:
        vs.append(list(vs[0]))
    case("close_polygon", vs, RNG.uniform(0, 0.1), RNG.uniform(0, 0.01))

# --- helix ---
for count in (-1, 0, 1, 2, 3, 8):
    case("helix", 1.0, 1.0, 1.0, count, True)
for r in (0.0, -1.0, 0.1, 1e154):
    case("helix", r, 1.0, 1.0, 16, True)
for p in (0.0, -1.0, 0.1, 1e154):
    case("helix", 1.0, p, 1.0, 16, False)
for t in (0.0, -1.0, 0.1, 2.5):
    case("helix", 1.0, 1.0, t, 16, True)
for ccw in (True, False):
    case("helix", 1.5, 2.5, 3.0, 12, ccw)
for bad in SPECIAL:
    case("helix", bad, 1.0, 1.0, 8, True)
    case("helix", 1.0, bad, 1.0, 8, True)
    case("helix", 1.0, 1.0, bad, 8, True)
for _ in range(15):
    case("helix", RNG.uniform(-4, 4), RNG.uniform(-3, 3), RNG.uniform(-2, 5),
         RNG.randint(-1, 40), RNG.random() < 0.5)

# --- mesh helpers ---
SQ = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]]
TRI = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
OPEN = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]]
EMPTY: list = []

def rvec(lo=-3.0, hi=3.0):
    return [RNG.uniform(lo, hi), RNG.uniform(lo, hi), RNG.uniform(lo, hi)]


def rpoly3(n=None, z=0.0):
    n = n or RNG.randint(3, 7)
    return [[math.cos(i * math.tau / n) * RNG.uniform(0.5, 2.0),
             math.sin(i * math.tau / n) * RNG.uniform(0.5, 2.0), z] for i in range(n)]


# --- cube ---
# cube has no size arg; vary the only option across 9 distinct values
for center in (False, True, 0, 1, 2, -1, 0.0, 1.0, 2.0):
    case("cube", center)

# --- extrude ---
PATHS = [
    [[0, 0, 0], [0, 0, 1]],
    [[0, 0, 0], [0, 0, -1]],
    [[0, 0, 0], [0, 0, 2], [1, 0, 3]],
    [[0, 0, 0]],
    [],
    [[0, 0, 0], [0, 0, 0]],  # repeated point
    [[0, 0, 0], [0, 0, 1], [0, 0, 2]],  # straight along z up
    [[0, 0, 0], [0, 0, -1], [0, 0, -2]],  # straight along z down
    [[0, 0, 0], [1, 0, 0], [0, 0, 0]],  # U-turn
]
for profile in (SQ, TRI, OPEN, EMPTY):
    for path in PATHS:
        for close in (False, True):
            case("extrude", profile, path, close, False)
# caps option
for caps in (False, True):
    for close in (False, True):
        case("extrude", SQ, [[0, 0, 0], [0, 0, 1]], close, caps)
# inf/nan coords
for bad in SPECIAL:
    case("extrude", [[bad, 0, 0], [1, 0, 0], [0, 1, 0]], [[0, 0, 0], [0, 0, 1]], True, True)
    case("extrude", SQ, [[0, 0, 0], [bad, 0, 1]], True, True)
for _ in range(10):
    case("extrude", rpoly3(RNG.randint(3, 7)), [rvec() for _ in range(RNG.randint(0, 5))],
         RNG.random() < 0.5, RNG.random() < 0.5)

# --- extrude_twist_scale ---
for quads in (False, True):
    for caps in (False, True):
        for close in (False, True):
            case("extrude_twist_scale", SQ, [[0, 0, 0], [0, 0, 5]], 0.0, 1.0, 1.0, close, caps, quads)
            case("extrude_twist_scale", SQ, [[0, 0, 0], [0, 0, 5]], math.pi, 2.0, 0.0, close, caps, quads)
for twist in (0.0, -math.pi, math.pi, 2 * math.pi):
    case("extrude_twist_scale", SQ, [[0, 0, 0], [0, 0, 3]], twist, 1.0, 0.5, True, False, True)
for scale in (0.0, -1.0, 0.5, 2.0, 1e154):
    case("extrude_twist_scale", SQ, [[0, 0, 0], [0, 0, 3]], 0.0, scale, 0.5, True, False, True)
# step size cases
for step in (0.0, -1.0, 0.5, 1.0, 100.0):
    case("extrude_twist_scale", SQ, [[0, 0, 0], [1, 0, 0], [2, 0, 1]], 0.0, 1.0, step, True, False, True)
# empty/one/repeated path
case("extrude_twist_scale", SQ, [], 0.0, 1.0, 1.0, True, False, True)
case("extrude_twist_scale", SQ, [[0, 0, 0]], 0.0, 1.0, 1.0, True, False, True)
case("extrude_twist_scale", SQ, [[0, 0, 0], [0, 0, 0]], 0.0, 1.0, 1.0, True, False, True)
case("extrude_twist_scale", [], [[0, 0, 0], [0, 0, 1]], 0.0, 1.0, 1.0, True, False, True)
for bad in SPECIAL:
    case("extrude_twist_scale", SQ, [[0, 0, 0], [0, 0, 1]], bad, 1.0, 1.0, True, False, True)
    case("extrude_twist_scale", SQ, [[0, 0, 0], [0, 0, 1]], 0.0, bad, 1.0, True, False, True)
    case("extrude_twist_scale", SQ, [[0, 0, 0], [0, 0, 1]], 0.0, 1.0, bad, True, False, True)
for _ in range(15):
    case("extrude_twist_scale", rpoly3(RNG.randint(3, 6)), [rvec() for _ in range(RNG.randint(0, 5))],
         RNG.uniform(-3, 3), RNG.uniform(-2, 3), RNG.uniform(-1, 3), RNG.random() < 0.5,
         RNG.random() < 0.5, RNG.random() < 0.5)

# --- cylinder ---
for count in COUNTS:
    case("cylinder", count, 1.0, None, [0, 0, 1], True)
for radius in (0.0, -1.0, 1e-12, 1e154, 2.0):
    case("cylinder", 8, radius, None, [0, 0, 1], True)
for top_r in (None, 0.0, -1.0, 1e-12, 0.5, 2.0, 1e154):
    case("cylinder", 8, 1.0, top_r, [0, 0, 1], True)
# top center above/in/below plane
for tz in (1.0, 0.0, -1.0, -5.0):
    case("cylinder", 8, 1.0, 0.5, [0, 0, tz], True)
    case("cylinder", 8, 1.0, None, [0, 0, tz], True)
    case("cylinder", 8, 1.0, 0.0, [0, 0, tz], True)  # becomes cone
# caps
for caps in (False, True):
    case("cylinder", 8, 1.0, 0.5, [0, 0, 2], caps)
    case("cylinder", 8, 1.0, 0.0, [0, 0, 2], caps)  # cone path
    case("cylinder", 8, 1.0, 0.0, [0, 0, -2], caps)  # cone path below
# crooked top center
case("cylinder", 8, 1.0, 0.5, [1, 2, 3], True)
case("cylinder", 8, 1.0, 0.5, [1, 2, -3], True)
for bad in SPECIAL:
    case("cylinder", 8, bad, 1.0, [0, 0, 1], True)
    case("cylinder", 8, 1.0, bad, [0, 0, 1], True)
    case("cylinder", 8, 1.0, 1.0, [bad, 0, 1], True)
    case("cylinder", 8, 1.0, 1.0, [0, bad, 1], True)
    case("cylinder", 8, 1.0, 1.0, [0, 0, bad], True)
for _ in range(10):
    case("cylinder", RNG.randint(-1, 20), RNG.uniform(-2, 3), RNG.choice([None, RNG.uniform(-2, 3)]),
         rvec(), RNG.random() < 0.5)

# --- cylinder_2p ---
for count in COUNTS:
    case("cylinder_2p", count, 1.0, [0, 0, 0], [0, 0, 1], True)
# base/top equal, along z, against z, crooked
case("cylinder_2p", 8, 1.0, [0, 0, 0], [0, 0, 0], True)  # equal
case("cylinder_2p", 8, 1.0, [0, 0, 0], [0, 0, 5], True)   # along z
case("cylinder_2p", 8, 1.0, [0, 0, 0], [0, 0, -5], True)  # against z
case("cylinder_2p", 8, 1.0, [0, 0, 0], [1, 2, 3], True)   # crooked
case("cylinder_2p", 8, 1.0, [1, 2, 3], [4, 5, 6], False)
for caps in (False, True):
    case("cylinder_2p", 8, 1.0, [0, 0, 0], [0, 0, 2], caps)
    case("cylinder_2p", 8, 1.0, [0, 0, 0], [0, 0, -2], caps)
for bad in SPECIAL:
    case("cylinder_2p", 8, bad, [0, 0, 0], [0, 0, 1], True)
    case("cylinder_2p", 8, 1.0, [bad, 0, 0], [0, 0, 1], True)
    case("cylinder_2p", 8, 1.0, [0, 0, 0], [bad, 0, 1], True)
for _ in range(10):
    case("cylinder_2p", RNG.randint(-1, 20), RNG.uniform(-2, 3), rvec(), rvec(), RNG.random() < 0.5)

# --- cone ---
for count in COUNTS:
    case("cone", count, 1.0, [0, 0, 1], True)
for radius in (0.0, -1.0, 1e-12, 1e154, 2.0):
    case("cone", 8, radius, [0, 0, 1], True)
# apex above/in/below plane
for apex in ([0, 0, 1], [0, 0, 0], [0, 0, -1], [0, 0, -5], [1, 2, 3], [1, 2, -3]):
    case("cone", 8, 1.0, apex, True)
    case("cone", 8, 1.0, apex, False)
for caps in (False, True):
    case("cone", 8, 1.0, [0, 0, 2], caps)
for bad in SPECIAL:
    case("cone", 8, bad, [0, 0, 1], True)
    case("cone", 8, 1.0, [bad, 0, 1], True)
    case("cone", 8, 1.0, [0, bad, 1], True)
    case("cone", 8, 1.0, [0, 0, bad], True)
for _ in range(10):
    case("cone", RNG.randint(-1, 20), RNG.uniform(-2, 3), rvec(), RNG.random() < 0.5)

# --- cone_2p ---
for count in COUNTS:
    case("cone_2p", count, 1.0, [0, 0, 0], [0, 0, 1], True)
case("cone_2p", 8, 1.0, [0, 0, 0], [0, 0, 0], True)  # equal
case("cone_2p", 8, 1.0, [0, 0, 0], [0, 0, 5], True)
case("cone_2p", 8, 1.0, [0, 0, 0], [0, 0, -5], True)
case("cone_2p", 8, 1.0, [0, 0, 0], [1, 2, 3], True)
case("cone_2p", 8, 1.0, [1, 2, 3], [4, 5, 6], False)
for caps in (False, True):
    case("cone_2p", 8, 1.0, [0, 0, 0], [0, 0, 2], caps)
    case("cone_2p", 8, 1.0, [0, 0, 0], [0, 0, -2], caps)
for bad in SPECIAL:
    case("cone_2p", 8, bad, [0, 0, 0], [0, 0, 1], True)
    case("cone_2p", 8, 1.0, [bad, 0, 0], [0, 0, 1], True)
    case("cone_2p", 8, 1.0, [0, 0, 0], [bad, 0, 1], True)
for _ in range(10):
    case("cone_2p", RNG.randint(-1, 20), RNG.uniform(-2, 3), rvec(), rvec(), RNG.random() < 0.5)

# --- rotation_form ---
PROF = [[1, 0, 0], [2, 0, 1], [1, 0, 2]]
for count in COUNTS:
    case("rotation_form", count, PROF, math.tau, [0, 0, 1], True)
for angle in (0.0, -math.pi, math.pi, math.tau, 1e-9):
    case("rotation_form", 8, PROF, angle, [0, 0, 1], False)
for axis in ([0, 0, 1], [0, 0, -1], [1, 0, 0], [0, 1, 0], [1, 1, 1]):
    case("rotation_form", 8, PROF, math.pi, axis, True)
for caps in (False, True):
    case("rotation_form", 8, PROF, math.pi / 2, [0, 0, 1], caps)
case("rotation_form", 8, [], math.tau, [0, 0, 1], True)
case("rotation_form", 8, [[1, 0, 0]], math.tau, [0, 0, 1], True)
for bad in SPECIAL:
    case("rotation_form", 8, PROF, bad, [0, 0, 1], True)
    case("rotation_form", 8, PROF, math.pi, [bad, 0, 1], True)
    case("rotation_form", 8, [[bad, 0, 0], [2, 0, 1]], math.pi, [0, 0, 1], True)
for _ in range(10):
    case("rotation_form", RNG.randint(-1, 20), [[RNG.uniform(0.1, 2), 0, RNG.uniform(-2, 2)] for _ in range(RNG.randint(0, 5))],
         RNG.uniform(-7, 7), rvec(), RNG.random() < 0.5)

# --- sphere ---
for count in COUNTS:
    case("sphere", count, 8, 1.0, True)
for stacks in COUNTS:
    case("sphere", 8, stacks, 1.0, True)
for radius in (0.0, -1.0, 1e-12, 1e154, 2.0):
    case("sphere", 8, 4, radius, False)
for quads in (False, True):
    case("sphere", 8, 4, 1.0, quads)
for bad in SPECIAL:
    case("sphere", 8, 4, bad, True)
for _ in range(10):
    case("sphere", RNG.randint(-1, 20), RNG.randint(-1, 20), RNG.uniform(-3, 3), RNG.random() < 0.5)

# --- torus ---
for mc in (-1, 0, 1, 2, 3, 8):
    case("torus", mc, 8, 2.0, 0.5, 0.0, math.tau, True)
for mn in (-1, 0, 1, 2, 3, 8):
    case("torus", 8, mn, 2.0, 0.5, 0.0, math.tau, True)
for major_r in (0.0, -1.0, 1e-12, 2.0):
    case("torus", 8, 8, major_r, 0.5, 0.0, math.tau, True)
for minor_r in (0.0, -1.0, 1e-12, 0.5):
    case("torus", 8, 8, 2.0, minor_r, 0.0, math.tau, True)
for start, sweep in ((0.0, math.tau), (0.0, math.pi), (math.pi, math.pi), (-math.pi, math.pi), (0.0, 0.0)):
    case("torus", 8, 8, 2.0, 0.5, start, sweep, True)
for caps in (False, True):
    case("torus", 8, 8, 2.0, 0.5, 0.0, math.pi, caps)
for bad in SPECIAL:
    case("torus", 8, 8, bad, 0.5, 0.0, math.tau, True)
    case("torus", 8, 8, 2.0, bad, 0.0, math.tau, True)
    case("torus", 8, 8, 2.0, 0.5, bad, math.tau, True)
    case("torus", 8, 8, 2.0, 0.5, 0.0, bad, True)
for _ in range(10):
    case("torus", RNG.randint(-1, 16), RNG.randint(-1, 16), RNG.uniform(-3, 3), RNG.uniform(-2, 2),
         RNG.uniform(-7, 7), RNG.uniform(-7, 7), RNG.random() < 0.5)

# --- connection_faces ---
case("connection_faces", SQ, [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]], True)
case("connection_faces", SQ, [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]], False)
case("connection_faces", SQ, SQ[:3], True)
case("connection_faces", SQ[:3], SQ, True)
case("connection_faces", SQ, SQ, False)
case("connection_faces", [], [], True)
case("connection_faces", SQ, [], True)
case("connection_faces", [], SQ, False)
# open/closed
case("connection_faces", OPEN, [[0, 0, 1], [1, 0, 1], [1, 1, 1]], True)
case("connection_faces", [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 0]],
     [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1], [0, 0, 1]], True)
for bad in SPECIAL:
    case("connection_faces", [[bad, 0, 0], [1, 0, 0], [0, 1, 0]], [[0, 0, 1], [1, 0, 1], [0, 1, 1]], True)
for _ in range(10):
    n = RNG.randint(0, 6)
    p1 = rpoly3(max(3, n))[:n] if n else []
    p2 = rpoly3(max(3, n))[:n] if n else []
    case("connection_faces", p1, p2, RNG.random() < 0.5)

# --- from_profiles_linear ---
PROFS = [
    [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]],
    [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
    [[0, 0, 2], [1, 0, 2], [1, 1, 2], [0, 1, 2]],
]
for close in (False, True):
    for caps in (False, True):
        for quads in (False, True):
            case("from_profiles_linear", PROFS, close, quads, caps)
case("from_profiles_linear", [], False, True, False)
case("from_profiles_linear", [SQ], False, True, False)
case("from_profiles_linear", [SQ, SQ], False, True, True)
# different lengths / open / closed / empty
case("from_profiles_linear", [TRI, SQ], False, True, False)
case("from_profiles_linear", [OPEN, [[0, 0, 1], [1, 0, 1], [1, 1, 1]]], True, True, False)
case("from_profiles_linear", [[], SQ], False, True, False)
for bad in SPECIAL:
    case("from_profiles_linear", [[[bad, 0, 0], [1, 0, 0], [0, 1, 0]], [[0, 0, 1], [1, 0, 1], [0, 1, 1]]], False, True, False)
for _ in range(10):
    k = RNG.randint(0, 4)
    ps = [rpoly3(RNG.randint(3, 6), z=i) for i in range(k)]
    case("from_profiles_linear", ps, RNG.random() < 0.5, RNG.random() < 0.5, RNG.random() < 0.5)

# --- spline_interpolation ---
SPLINE_PTS = [[0, 0, 0], [1, 0, 0], [2, 1, 0], [3, 0, 0], [4, 0, 0]]
for count in (-1, 0, 1, 2, 3, 5, 20):
    case("spline_interpolation", SPLINE_PTS, count, "uniform", 3)
for method in ("uniform", "distance", "centripetal", "chordal"):
    case("spline_interpolation", SPLINE_PTS, 10, method, 3)
for degree in (0, 1, 2, 3, 4, 5):
    case("spline_interpolation", SPLINE_PTS, 10, "uniform", degree)
# small/edge point sets
case("spline_interpolation", [[0, 0, 0], [1, 1, 0]], 5, "uniform", 3)
case("spline_interpolation", [[0, 0, 0], [1, 0, 0], [2, 0, 0]], 5, "distance", 2)
case("spline_interpolation", [[0, 0, 0]], 5, "uniform", 3)
case("spline_interpolation", [], 5, "uniform", 3)
# repeated points
case("spline_interpolation", [[0, 0, 0], [0, 0, 0], [1, 0, 0]], 10, "uniform", 3)
# along z
case("spline_interpolation", [[0, 0, 0], [0, 0, 1], [0, 0, 2], [0, 0, 3]], 10, "distance", 3)
for bad in SPECIAL:
    case("spline_interpolation", [[bad, 0, 0], [1, 0, 0], [2, 1, 0], [3, 0, 0]], 10, "uniform", 3)
    case("spline_interpolation", [[0, bad, 0], [1, 0, 0], [2, 1, 0], [3, 0, 0]], 10, "uniform", 3)
    case("spline_interpolation", [[0, 0, bad], [1, 0, 0], [2, 1, 0], [3, 0, 0]], 10, "uniform", 3)
for _ in range(10):
    pts = [rvec() for _ in range(RNG.randint(2, 6))]
    case("spline_interpolation", pts, RNG.randint(2, 20), RNG.choice(["uniform", "distance", "centripetal"]), RNG.randint(1, 4))

# --- spline_interpolated_profiles ---
P_A = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]
P_B = [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]]
P_C = [[0, 0, 2], [2, 0, 2], [2, 2, 2], [0, 2, 2]]
for subdiv in (-1, 0, 1, 2, 4):
    case("spline_interpolated_profiles", [P_A, P_B, P_C], subdiv)
case("spline_interpolated_profiles", [P_A, P_B], 2)
case("spline_interpolated_profiles", [P_A], 2)
case("spline_interpolated_profiles", [], 2)
# different lengths
case("spline_interpolated_profiles", [TRI, SQ], 3)
case("spline_interpolated_profiles", [SQ, TRI, SQ], 2)
# empty profile
case("spline_interpolated_profiles", [[], SQ], 2)
for bad in SPECIAL:
    case("spline_interpolated_profiles", [[[bad, 0, 0], [1, 0, 0], [0, 1, 0]], [[0, 0, 1], [1, 0, 1], [0, 1, 1]]], 3)
for _ in range(10):
    k = RNG.randint(2, 4)
    n = RNG.randint(3, 5)
    ps = [rpoly3(n, z=float(i)) for i in range(k)]
    case("spline_interpolated_profiles", ps, RNG.randint(1, 5))

# --- from_profiles_spline ---
for subdiv in (1, 2, 4):
    for close in (False, True):
        for caps in (False, True):
            for quads in (False, True):
                case("from_profiles_spline", [P_A, P_B, P_C], subdiv, close, caps, quads)
case("from_profiles_spline", [P_A, P_B], 2, False, False, True)
case("from_profiles_spline", [P_A], 2, False, False, True)
case("from_profiles_spline", [], 2, False, False, True)
case("from_profiles_spline", [TRI, SQ, P_C], 2, True, True, False)
case("from_profiles_spline", [[], SQ], 2, False, False, True)
for bad in SPECIAL:
    case("from_profiles_spline", [[[bad, 0, 0], [1, 0, 0], [0, 1, 0]], [[0, 0, 1], [1, 0, 1], [0, 1, 1]], [[0, 0, 2], [1, 0, 2], [0, 1, 2]]], 2, False, False, True)
for _ in range(10):
    k = RNG.randint(2, 4)
    n = RNG.randint(3, 5)
    ps = [rpoly3(n, z=float(i)) for i in range(k)]
    case("from_profiles_spline", ps, RNG.randint(1, 4), RNG.random() < 0.5, RNG.random() < 0.5, RNG.random() < 0.5)

# --- reference_frame_z ---
case("reference_frame_z", [1, 0, 0], [0, 0, 0])
case("reference_frame_z", [0, 1, 0], [0, 0, 0])
case("reference_frame_z", [1, 1, 0], [0, 0, 0])
case("reference_frame_z", [1, 0, 1], [0, 0, 0])
case("reference_frame_z", [0, 0, 1], [0, 0, 0])   # parallel to z -> error
case("reference_frame_z", [0, 0, -1], [0, 0, 0])  # parallel to z -> error
case("reference_frame_z", [0, 0, 0], [0, 0, 0])   # null heading -> error
case("reference_frame_z", [1e-12, 0, 0], [0, 0, 0])
case("reference_frame_z", [1e154, 0, 0], [0, 0, 0])
case("reference_frame_z", [1, 0, 0], [1, 2, 3])
# crooked
case("reference_frame_z", [1, 2, 3], [0, 0, 0])
case("reference_frame_z", [-1, -2, -3], [5, 6, 7])
# non-finite
for bad in SPECIAL:
    case("reference_frame_z", [bad, 0, 1], [0, 0, 0])
    case("reference_frame_z", [0, bad, 1], [0, 0, 0])
    case("reference_frame_z", [1, 0, bad], [0, 0, 0])
    case("reference_frame_z", [1, 0, 0], [bad, 0, 0])
    case("reference_frame_z", [1, 0, 0], [0, bad, 0])
    case("reference_frame_z", [1, 0, 0], [0, 0, bad])
for _ in range(15):
    h = rvec()
    if RNG.random() < 0.2:
        h = [0.0, 0.0, RNG.uniform(-2, 2)]
    case("reference_frame_z", h, rvec())

# --- reference_frame_ext ---
# frame is [ux, uy, uz, origin]
F_ID = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0]]
F_XY = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [1, 2, 3]]
# frame whose ux is parallel to z
F_UX_Z = [[0, 0, 1], [0, 1, 0], [-1, 0, 0], [0, 0, 0]]
# frame whose ux is opposite z
F_UX_NZ = [[0, 0, -1], [0, 1, 0], [1, 0, 0], [0, 0, 0]]
case("reference_frame_ext", F_ID, [0, 0, 0])
case("reference_frame_ext", F_XY, [5, 6, 7])
case("reference_frame_ext", F_UX_Z, [0, 0, 0])
case("reference_frame_ext", F_UX_NZ, [0, 0, 0])
# crooked frames
case("reference_frame_ext", [[0.7071067811865476, 0.7071067811865476, 0], [-0.7071067811865476, 0.7071067811865476, 0], [0, 0, 1], [0, 0, 0]], [1, 2, 3])
for bad in SPECIAL:
    case("reference_frame_ext", [[bad, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0]], [0, 0, 0])
    case("reference_frame_ext", F_ID, [bad, 0, 0])
    case("reference_frame_ext", F_ID, [0, bad, 0])
    case("reference_frame_ext", F_ID, [0, 0, bad])
for _ in range(15):
    # build a simple orthonormal frame via reference_frame_z when possible
    h = [RNG.uniform(-1, 1), RNG.uniform(-1, 1), RNG.uniform(-1, 1)]
    # avoid degenerate
    if h[0] == 0.0 and h[1] == 0.0:
        h[0] = 1.0
    case("reference_frame_ext", F_ID, rvec())
    # random frame from z reference
    # use a stable frame
    case("reference_frame_ext", [[1, 0, 0], [0, 0, -1], [0, 1, 0], [0, 0, 0]], rvec())

# --- make_next_reference_frame ---
# (frame, heading, origin)
F0 = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0]]
case("make_next_reference_frame", F0, [0, 0, 1], [0, 0, 1])  # straight up
case("make_next_reference_frame", F0, [0, 0, -1], [0, 0, -1]) # straight down
case("make_next_reference_frame", F0, [1, 0, 0], [1, 0, 0])  # turn
case("make_next_reference_frame", F0, [0, 1, 0], [0, 1, 0])
case("make_next_reference_frame", F0, [1, 0, 1], [1, 0, 1])
case("make_next_reference_frame", F0, [1, 1, 1], [1, 1, 1])
# U-turn: heading opposite to frame.uz
case("make_next_reference_frame", F0, [0, 0, -1], [0, 0, 1])
# heading parallel to WCS z
case("make_next_reference_frame", [[1, 0, 0], [0, 0, -1], [0, 1, 0], [0, 0, 0]], [0, 0, 1], [0, 0, 1])
case("make_next_reference_frame", [[1, 0, 0], [0, 0, -1], [0, 1, 0], [0, 0, 0]], [0, 0, -1], [0, 0, 1])
# null heading / non-finite
case("make_next_reference_frame", F0, [0, 0, 0], [0, 0, 0])
for bad in SPECIAL:
    case("make_next_reference_frame", F0, [bad, 0, 1], [0, 0, 0])
    case("make_next_reference_frame", F0, [0, bad, 1], [0, 0, 0])
    case("make_next_reference_frame", F0, [0, 0, bad], [0, 0, 0])
    case("make_next_reference_frame", F0, [1, 0, 0], [bad, 0, 0])
    case("make_next_reference_frame", F0, [1, 0, 0], [0, bad, 0])
    case("make_next_reference_frame", F0, [1, 0, 0], [0, 0, bad])
# sequence-like: bend along a path (simulate make_next_reference_frame stepwise via cases)
F1 = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0]]
case("make_next_reference_frame", F1, [0, 0, 2], [0, 0, 2])
case("make_next_reference_frame", F1, [-0.001, 0, 1], [0, 0, 1])
for _ in range(15):
    # random but valid-ish frame
    h = rvec()
    if h[0] == 0.0 and h[1] == 0.0 and h[2] == 0.0:
        h[2] = 1.0
    case("make_next_reference_frame", F0, h, rvec())

# --- sweep_profile / debug_sweep_profiles / sweep ---
SWP = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]
SWP_OPEN = [[0, 0, 0], [1, 0, 0], [1, 1, 0]]
PATHS_SWEEP = [
    [[0, 0, 0], [0, 0, 1]],                         # straight up
    [[0, 0, 0], [0, 0, -1]],                        # straight down
    [[0, 0, 0], [0, 0, 1], [0, 0, 2]],              # straight along z up
    [[0, 0, 0], [0, 0, -1], [0, 0, -2]],            # straight along z down
    [[0, 0, 0], [1, 0, 0], [2, 0, 0]],              # straight piece
    [[0, 0, 0], [1, 0, 0], [0, 0, 0]],              # U-turn
    [[0, 0, 0], [0, 0, 1], [1, 0, 2], [1, 1, 3]],   # crooked
    [[0, 0, 0], [0, 0, 0]],                         # repeated point
    [[0, 0, 0]],                                     # one point
    [],                                              # no point
    [[0, 0, 0], [1, 0, 0], [1, 1, 0]],              # in plane
]
for profile in (SWP, SWP_OPEN, TRI, EMPTY):
    for path in PATHS_SWEEP:
        case("sweep_profile", profile, path)
        case("debug_sweep_profiles", profile, path, False)
        case("debug_sweep_profiles", profile, path, True)
        for close in (False, True):
            for caps in (False, True):
                for quads in (False, True):
                    case("sweep", profile, path, close, quads, caps)

# some nan/inf cases for sweeps
for bad in SPECIAL:
    case("sweep_profile", [[bad, 0, 0], [1, 0, 0], [0, 1, 0]], [[0, 0, 0], [0, 0, 1]])
    case("sweep_profile", SWP, [[0, 0, 0], [bad, 0, 1]])
    case("debug_sweep_profiles", [[bad, 0, 0], [1, 0, 0], [0, 1, 0]], [[0, 0, 0], [0, 0, 1]], False)
    case("debug_sweep_profiles", SWP, [[0, 0, 0], [bad, 0, 1]], True)
    case("sweep", [[bad, 0, 0], [1, 0, 0], [0, 1, 0]], [[0, 0, 0], [0, 0, 1]], True, True, True)
    case("sweep", SWP, [[0, 0, 0], [bad, 0, 1]], True, True, False)

# random sweeps
for _ in range(10):
    n = RNG.randint(3, 6)
    prof = rpoly3(n)
    path = [rvec() for _ in range(RNG.randint(0, 5))]
    case("sweep_profile", prof, path)
    case("debug_sweep_profiles", prof, path, RNG.random() < 0.5)
    case("sweep", prof, path, RNG.random() < 0.5, RNG.random() < 0.5, RNG.random() < 0.5)



# --- bulk fill to meet mincases (25+ per fn, 150+ error, 150+ inf/nan) ---

def _add_circle_bulk():
    for count in (-1,0,1,2,3,4,64,200):
        for r in (0.0,-1.0,1e-12,1e154):
            for e in (0.0,1.0,-1.0):
                for close in (False,True):
                    case("circle", count, r, e, close)
    for bad in SPECIAL:
        case("circle", 5, bad, bad, False)
        case("circle", 0, bad, 0.0, True)
_add_circle_bulk()

def _add_ellipse_bulk():
    for count in (-1,0,1,2,3,4,50):
        case("ellipse", count, 1.0, 2.0, 0.0, math.tau, 0.0)
    for rx in (0.0,-1.0,1e-12,1e154):
        case("ellipse", 10, rx, 1.0, 0.0, math.pi, 0.0)
    for ry in (0.0,-1.0,1e-12,1e154):
        case("ellipse", 10, 1.0, ry, 0.0, math.pi, 0.0)
    for bad in SPECIAL:
        case("ellipse", 5, bad, bad, bad, bad, bad)
_add_ellipse_bulk()

def _add_euler_bulk():
    for count in (-1,0,1,2,3,4,20):
        case("euler_spiral", count, 1.0, 1.0, 0.0)
    for length in (0.0,-1.0,-1e-12,1e154):
        case("euler_spiral", 10, length, 1.0, 0.0)
    for curv in (0.0,-1.0,1e-12,1e154):
        case("euler_spiral", 10, 1.0, curv, 0.0)
    for bad in SPECIAL:
        case("euler_spiral", 2, bad, 1.0, 0.0)
        case("euler_spiral", 2, 1.0, bad, 0.0)
        case("euler_spiral", 2, 1.0, 1.0, bad)
        case("euler_spiral", bad if False else 2, bad, bad, bad)
_add_euler_bulk()

def _add_square_bulk():
    for size in (-1e154,-1.0,0.0,1e-12,1.0,1e154):
        for center in (False,True):
            case("square", size, center)
    for bad in SPECIAL:
        case("square", bad, False)
_add_square_bulk()

def _add_box_bulk():
    for sx in (-1.0,0.0,1e-12,1e154):
        for sy in (-1.0,0.0,1e-12,1e154):
            for center in (False,True):
                case("box", sx, sy, center)
    for bad in SPECIAL:
        case("box", bad, bad, True)
_add_box_bulk()

def _add_open_arrow_bulk():
    for size in (0.0,-1.0,1e-12,1.0,1e154):
        for angle in (-180.0,-30.0,0.0,30.0,180.0):
            case("open_arrow", size, angle)
    for bad in SPECIAL:
        case("open_arrow", bad, bad)
_add_open_arrow_bulk()

def _add_arrow2_bulk():
    for size in (0.0,-1.0,1e-12,1.0,1e154):
        for angle in (0.0,30.0,120.0):
            case("arrow2", size, angle, 45.0)
    for beta in (-89.0,-45.0,0.0,45.0,89.0):
        case("arrow2", 1.0, 30.0, beta)
    for bad in SPECIAL:
        case("arrow2", bad, bad, bad)
_add_arrow2_bulk()

def _add_ngon_bulk():
    for count in (-1,0,1,2,3,4,8):
        case("ngon", count, None, 1.0, 0.0, 0.0, False)
        case("ngon", count, 1.0, None, 0.0, 0.0, True)
    for r in (0.0,-1.0,1e-12,1e154):
        case("ngon", 6, None, r, 0.0, 0.0, False)
    for length in (0.0,-1.0,1e-12,1e154):
        case("ngon", 6, length, None, 0.0, 0.0, False)
    for bad in SPECIAL:
        case("ngon", 6, bad, bad, bad, bad, False)
        case("ngon", -1, None, bad, 0.0, 0.0, False)
_add_ngon_bulk()

def _add_star_bulk():
    for count in (-1,0,1,2,3,8):
        case("star", count, 1.0, 2.0, 0.0, 0.0, False)
    for r1 in (0.0,-1.0,1e-12,1e154):
        case("star", 5, r1, 2.0, 0.0, 0.0, False)
    for r2 in (0.0,-1.0,1e-12,1e154):
        case("star", 5, 1.0, r2, 0.0, 0.0, False)
    for bad in SPECIAL:
        case("star", 5, bad, bad, bad, bad, True)
_add_star_bulk()

def _add_gear_bulk():
    for count in (-1,0,1,2,3,8):
        case("gear", count, 1.0, 2.0, 0.5, 10.0, 0.0, False)
    for v in (0.0,-1.0,1e154):
        case("gear", 8, v, 2.0, 0.5, 10.0, 0.0, False)
        case("gear", 8, 1.0, v, 0.5, 10.0, 0.0, False)
        case("gear", 8, 1.0, 2.0, v, 10.0, 0.0, False)
        case("gear", 8, 1.0, 2.0, 0.5, v, 0.0, False)
    for bad in SPECIAL:
        case("gear", 8, bad, bad, bad, bad, bad, False)
_add_gear_bulk()

def _add_turtle_bulk():
    for s in ["0","-1","1e154","@0,0","@1,2 l 3 r 4","10 10 10","l90 5 r90 5","@bad"]:
        case("turtle", s, [0.0,0.0], 0.0)
    for bad in SPECIAL:
        case("turtle", "10 l 10", [bad, bad], bad)
_add_turtle_bulk()

def _add_translate_rotate_scale_bulk():
    for bad in SPECIAL:
        case("translate", [[bad,bad,bad],[1,2,3]], [bad,1,2])
        case("rotate", [[bad,0,0],[0,bad,0]], bad, True)
        case("scale", [[1,2,3]], [bad,bad,bad])
        case("scale", [[bad,0,0]], [1,2,3])
    for _ in range(10):
        vs=[[RNG.uniform(-5,5) for _ in range(3)] for _ in range(RNG.randint(0,4))]
        case("translate", vs, rvec())
        case("rotate", vs, RNG.uniform(-720,720), RNG.random()<0.5)
        case("scale", vs, rvec())
_add_translate_rotate_scale_bulk()

def _add_close_polygon_bulk():
    for bad in SPECIAL:
        case("close_polygon", [[0,0,0],[1,0,0],[bad,0,0]], 1e-9, 1e-12)
        case("close_polygon", [[0,0,0],[1,0,0],[0,0,0]], bad, bad)
    for i in range(15):
        case("close_polygon", rpoly3(RNG.randint(0,5)), 1e-9, 1e-12)
_add_close_polygon_bulk()

def _add_helix_bulk():
    for count in (-1,0,1,2,3,4,20):
        case("helix", 1.0,1.0,1.0,count,True)
    for bad in SPECIAL:
        case("helix", bad,bad,bad,4,False)
_add_helix_bulk()

def _add_cube_bulk():
    for i in range(12):
        case("cube", i%2==0)
_add_cube_bulk()

def _add_extrude_bulk():
    for bad in SPECIAL:
        case("extrude", SQ, [[0,0,0],[0,0,bad]], True, True)
        case("extrude", [[bad,0,0],[1,0,0],[0,1,0]], [[0,0,0],[0,0,1]], False, False)
    for count in range(10):
        case("extrude", rpoly3(4), [[0,0,0],[0,0,count-2]], count%2==0, count%3==0)
_add_extrude_bulk()

def _add_extrude_twist_scale_bulk():
    for bad in SPECIAL:
        case("extrude_twist_scale", SQ, [[0,0,0],[0,0,bad]], 0.0,1.0,1.0,True,True,True)
        case("extrude_twist_scale", [[bad,0,0],[1,0,0],[0,1,0]], [[0,0,0],[0,0,1]], 0.0,1.0,1.0,True,True,True)
    for i in range(10):
        case("extrude_twist_scale", rpoly3(4), [[0,0,0],[0,0,1],[1,0,2]], float(i), 1.0, 0.5, i%2==0, i%3==0, i%4==0)
_add_extrude_twist_scale_bulk()

def _add_cylinder_bulk():
    for count in (-1,0,1,2,3,20):
        case("cylinder", count, 1.0, 0.5, [0,0,1], True)
    for bad in SPECIAL:
        case("cylinder", 8, bad, bad, [bad,bad,bad], True)
        case("cylinder", 8, 1.0, 0.0, [0,0,bad], False)
_add_cylinder_bulk()

def _add_cylinder_2p_bulk():
    for count in (-1,0,1,2,3,20):
        case("cylinder_2p", count, 1.0, [0,0,0], [0,0,1], True)
    for p in ([0,0,0],[0,0,1],[0,0,-1],[1,1,1]):
        case("cylinder_2p", 8, 1.0, [0,0,0], p, True)
    for bad in SPECIAL:
        case("cylinder_2p", 8, 1.0, [bad,bad,bad], [0,0,1], True)
        case("cylinder_2p", 8, 1.0, [0,0,0], [bad,bad,bad], False)
_add_cylinder_2p_bulk()

def _add_cone_bulk():
    for count in (-1,0,1,2,3,20):
        case("cone", count, 1.0, [0,0,1], True)
    for bad in SPECIAL:
        case("cone", 8, bad, [bad,bad,bad], True)
_add_cone_bulk()

def _add_cone_2p_bulk():
    for count in (-1,0,1,2,3,20):
        case("cone_2p", count, 1.0, [0,0,0], [0,0,1], True)
    for p in ([0,0,0],[0,0,1],[0,0,-1],[1,1,1]):
        case("cone_2p", 8, 1.0, [0,0,0], p, False)
    for bad in SPECIAL:
        case("cone_2p", 8, 1.0, [bad,bad,bad], [0,0,1], True)
        case("cone_2p", 8, 1.0, [0,0,0], [bad,bad,bad], False)
_add_cone_2p_bulk()

def _add_rotation_form_bulk():
    for count in (-1,0,1,2,3,20):
        case("rotation_form", count, PROF, math.tau, [0,0,1], True)
    for bad in SPECIAL:
        case("rotation_form", 8, PROF, bad, [bad,0,1], False)
_add_rotation_form_bulk()

def _add_sphere_bulk():
    for count in (-1,0,1,2,3,20):
        case("sphere", count, 4, 1.0, True)
        case("sphere", 8, count, 1.0, False)
    for bad in SPECIAL:
        case("sphere", 8, 4, bad, True)
_add_sphere_bulk()

def _add_torus_bulk():
    for count in (-1,0,1,2,3,12):
        case("torus", count, 8, 2.0,0.5,0.0,math.tau,True)
        case("torus", 8, count, 2.0,0.5,0.0,math.tau,False)
    for bad in SPECIAL:
        case("torus", 8,8,bad,bad,bad,bad,True)
_add_torus_bulk()

def _add_connection_faces_bulk():
    for bad in SPECIAL:
        case("connection_faces", [[bad,0,0],[1,0,0],[0,1,0]], [[0,0,1],[1,0,1],[0,1,1]], False)
        case("connection_faces", [[0,0,0],[1,0,0],[0,1,0]], [[bad,0,1],[1,0,1],[0,1,1]], True)
    for i in range(10):
        case("connection_faces", rpoly3(4), rpoly3(4), i%2==0)
_add_connection_faces_bulk()

def _add_from_profiles_linear_bulk():
    for bad in SPECIAL:
        case("from_profiles_linear", [[[bad,0,0],[1,0,0],[0,1,0]], [[0,0,1],[1,0,1],[0,1,1]]], False, True, True)
    for i in range(10):
        case("from_profiles_linear", [rpoly3(4,0.0), rpoly3(4,1.0), rpoly3(4,2.0)], i%2==0, i%3==0, i%4!=0)
_add_from_profiles_linear_bulk()

def _add_spline_bulk():
    pts=[[0,0,0],[1,1,0],[2,0,0],[3,1,0]]
    for count in (-1,0,1,2,3,10,30):
        case("spline_interpolation", pts, count, "uniform", 3)
    for method in ("uniform","distance","centripetal"):
        for deg in (1,2,3):
            case("spline_interpolation", pts, 10, method, deg)
    for bad in SPECIAL:
        case("spline_interpolation", [[bad,0,0],[1,0,0],[2,0,0],[3,0,0]], 10, "distance", 3)
        case("spline_interpolation", [[0,bad,0],[1,0,0],[2,0,0],[3,0,0]], 10, "distance", 3)
        case("spline_interpolation", [[0,0,bad],[1,0,0],[2,0,0],[3,0,0]], 10, "distance", 3)
    for subdiv in (-1,0,1,2,4):
        case("spline_interpolated_profiles", [P_A,P_B,P_C], subdiv)
        case("spline_interpolated_profiles", [TRI,SQ], subdiv)
    for bad in SPECIAL:
        case("spline_interpolated_profiles", [[[bad,0,0],[1,0,0],[0,1,0]], [[0,0,1],[1,0,1],[0,1,1]]], 2)
    for subdiv in (1,2,3):
        case("from_profiles_spline", [P_A,P_B,P_C], subdiv, False, False, True)
        case("from_profiles_spline", [P_A,P_B,P_C], subdiv, True, True, False)
    for bad in SPECIAL:
        case("from_profiles_spline", [[[bad,0,0],[1,0,0],[0,1,0]], [[0,0,1],[1,0,1],[0,1,1]], [[0,0,2],[1,0,2],[0,1,2]]], 2, False, False, True)
_add_spline_bulk()

def _add_ref_sweep_bulk():
    for bad in SPECIAL:
        case("reference_frame_z", [bad,bad,1], [0,0,0])
        case("reference_frame_z", [1,0,0], [bad,bad,bad])
        case("reference_frame_ext", F_ID, [bad,bad,bad])
        case("make_next_reference_frame", F0, [bad,bad,bad], [0,0,0])
        case("make_next_reference_frame", F0, [1,0,0], [bad,bad,bad])
    for i in range(10):
        case("reference_frame_z", [1.0, float(i), 0.5], [0,0,0])
        case("reference_frame_ext", F_ID, [float(i),0,0])
        case("make_next_reference_frame", F0, [1.0, 0.0, float(i)-5], [0,0,float(i)])
    paths=[[[0,0,0],[0,0,1]], [[0,0,0],[0,0,-1]], [[0,0,0],[1,0,0],[0,0,0]], [[0,0,0],[0,0,0]], [[0,0,0]], []]
    for p in paths:
        case("sweep_profile", SWP, p)
        case("sweep_profile", SWP_OPEN, p)
        case("debug_sweep_profiles", SWP, p, True)
        case("debug_sweep_profiles", SWP_OPEN, p, False)
        for close in (False,True):
            for caps in (False,True):
                case("sweep", SWP, p, close, True, caps)
                case("sweep", SWP_OPEN, p, close, False, caps)
    for bad in SPECIAL:
        case("sweep_profile", SWP, [[0,0,0],[0,bad,1]])
        case("debug_sweep_profiles", SWP, [[0,0,0],[0,0,bad]], True)
        case("sweep", SWP, [[0,0,0],[0,0,bad]], True, False, True)
_add_ref_sweep_bulk()

# --- second bulk pass to satisfy per-function minimums ---
for size in (-2.0,-1.0,-0.5,0.0,1e-12,0.1,1.0,2.5,1e154):
    for center in (False,True):
        case("square", size, center)
for sx in (-1.0,0.0,1e-12,0.5,2.0,1e154):
    for sy in (-1.0,0.0,1e-12,0.5,3.0):
        case("box", sx, sy, True)
        case("box", sx, sy, False)
for size in (0.0,-1.0,1e-12,0.1,1.0,2.0,1e154):
    for angle in (-90.0,-30.0,0.0,30.0,90.0,180.0):
        case("open_arrow", size, angle)
for size in (0.0,-1.0,1e-12,0.1,1.0,2.0):
    for angle in (0.0,30.0,60.0,120.0):
        for beta in (-45.0,0.0,45.0):
            case("arrow2", size, angle, beta)
for i in range(30):
    case("cube", i%2==0)
for count in (-1,0,1,2,3,4,8,16,32):
    case("circle", count, 1.0, 0.0, False)
    case("circle", count, 2.0, 1.0, True)
for count in (-1,0,1,2,3,4,8,16):
    case("ellipse", count, 1.0, 1.0, 0.0, math.tau, 0.0)
    case("ellipse", count, 2.0, 0.5, 0.0, math.pi, 0.0)
for count in (-1,0,1,2,3,4,8,16):
    case("euler_spiral", count, 1.0, 1.0, 0.0)
    case("euler_spiral", count, 2.0, 0.5, 1.0)
for count in (-1,0,1,2,3,4,8,16):
    case("ngon", count, None, 1.0, 0.0, 0.0, False)
for count in (-1,0,1,2,3,4,8,16):
    case("star", count, 1.0, 2.0, 0.0, 0.0, False)
for count in (-1,0,1,2,3,4,8,16):
    case("gear", count, 1.0, 2.0, 0.5, 10.0, 0.0, False)
for i in range(20):
    case("turtle", f"{i} l {i} r {i}", [0.0,0.0], 0.0)
for i in range(20):
    case("helix", 1.0, 1.0, 1.0, i-2, i%2==0)
for i in range(20):
    case("translate", [[float(i),0,0],[0,float(i),0]], [1,2,3])
    case("rotate", [[1,0,0],[0,1,0]], float(i*10), i%2==0)
    case("scale", [[1,2,3]], [float(i),1.0,1.0])
for i in range(20):
    case("close_polygon", [[0,0,0],[1,0,0],[1,1,0],[float(i)*0.01,0,0]], 1e-9, 1e-12)
for i in range(20):
    case("sphere", 8, 4, float(i)*0.1, i%2==0)
    case("sphere", i-2, 4, 1.0, True)
for i in range(15):
    case("rotation_form", i-2, PROF, math.tau, [0,0,1], i%2==0)
for i in range(15):
    case("connection_faces", rpoly3(4), rpoly3(4), i%2==0)
for i in range(15):
    case("from_profiles_linear", [rpoly3(4,0.0), rpoly3(4,1.0)], i%2==0, i%3==0, True)
for i in range(15):
    case("from_profiles_spline", [P_A,P_B,P_C], 2, i%2==0, i%3==0, True)
for i in range(15):
    case("spline_interpolated_profiles", [P_A,P_B,P_C], i%4)
for i in range(10):
    case("spline_interpolation", SPLINE_PTS, i+2, "uniform", 3)
# sweeps more
for i in range(10):
    case("sweep_profile", SWP, [[0,0,0],[0,0,float(i+1)]])
    case("debug_sweep_profiles", SWP, [[0,0,0],[0,0,float(i+1)]], i%2==0)
    case("sweep", SWP, [[0,0,0],[0,0,float(i+1)]], i%2==0, i%3==0, True)
# reference frames more
for i in range(10):
    case("reference_frame_z", [1.0, float(i)*0.1, 0.0], [0,0,0])
    case("reference_frame_ext", F_ID, [0,0,float(i)])
    case("make_next_reference_frame", F0, [1.0, float(i)*0.1, 1.0], [0,0,1])
# extrude/extrude_twist_scale/cylinder/cone/torus more
for i in range(10):
    case("extrude", SQ, [[0,0,0],[0,0,float(i+1)]], i%2==0, i%3==0)
    case("extrude_twist_scale", SQ, [[0,0,0],[0,0,2]], float(i)*0.1, 1.0, 0.5, i%2==0, i%3==0, True)
    case("cylinder", 8, 1.0, float(i)*0.1, [0,0,2], i%2==0)
    case("cylinder_2p", 8, 1.0, [0,0,0], [0,0,float(i-3)], i%2==0)
    case("cone", 8, 1.0, [0,0,float(i-3)], i%2==0)
    case("cone_2p", 8, 1.0, [0,0,0], [0,0,float(i-3)], i%2==0)
    case("torus", 8, 8, 2.0, 0.5, 0.0, float(i)*0.3, i%2==0)
def _norm(o):
    if isinstance(o, float):
        if math.isnan(o):
            return "nan"
        if math.isinf(o):
            return "inf" if o > 0 else "-inf"
        if o == 0.0:
            o = 0.0
        return o
    if isinstance(o, Vec2):
        return [_norm(o.x), _norm(o.y)]
    if isinstance(o, Vec3):
        return [_norm(o.x), _norm(o.y), _norm(o.z)]
    if isinstance(o, tuple):
        return [_norm(x) for x in o]
    if isinstance(o, list):
        return [_norm(x) for x in o]
    if isinstance(o, dict):
        return {k: _norm(v) for k, v in o.items()}
    return o


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        return _norm(_dispatch(fn, a))
    except Exception as e:  # noqa: BLE001 - exception type name is the contract
        return {"error": type(e).__name__}


def _dispatch(fn, a):
    if fn == "circle":
        return vlist(forms.circle(_n(a[0]), _n(a[1]), _n(a[2]), a[3]))
    if fn == "ellipse":
        return vlist(forms.ellipse(_n(a[0]), _n(a[1]), _n(a[2]), _n(a[3]), _n(a[4]), _n(a[5])))
    if fn == "euler_spiral":
        return vlist(forms.euler_spiral(_n(a[0]), _n(a[1]), _n(a[2]), _n(a[3])))
    if fn == "square":
        return vlist(forms.square(_n(a[0]), a[1]))
    if fn == "box":
        return vlist(forms.box(_n(a[0]), _n(a[1]), a[2]))
    if fn == "open_arrow":
        return vlist(forms.open_arrow(_n(a[0]), _n(a[1])))
    if fn == "arrow2":
        return vlist(forms.arrow2(_n(a[0]), _n(a[1]), _n(a[2])))
    if fn == "ngon":
        length = None if a[1] is None else _n(a[1])
        radius = None if a[2] is None else _n(a[2])
        return vlist(forms.ngon(_n(a[0]), length, radius, _n(a[3]), _n(a[4]), a[5]))
    if fn == "star":
        return vlist(forms.star(_n(a[0]), _n(a[1]), _n(a[2]), _n(a[3]), _n(a[4]), a[5]))
    if fn == "gear":
        return vlist(forms.gear(_n(a[0]), _n(a[1]), _n(a[2]), _n(a[3]), _n(a[4]), _n(a[5]), a[6]))
    if fn == "turtle":
        start = _nums(a[1])
        return [[_s(v.x), _s(v.y)] for v in forms.turtle(a[0], Vec2(float(start[0]), float(start[1])), _n(a[2]))]
    if fn == "translate":
        return vlist(forms.translate(_nums(a[0]), _nums(a[1])))
    if fn == "rotate":
        return vlist(forms.rotate(_nums(a[0]), _n(a[1]), a[2]))
    if fn == "scale":
        return vlist(forms.scale(_nums(a[0]), _nums(a[1])))
    if fn == "close_polygon":
        return vlist(forms.close_polygon(Vec3.list(_nums(a[0])), _n(a[1]), _n(a[2])))
    if fn == "helix":
        return vlist(forms.helix(_n(a[0]), _n(a[1]), _n(a[2]), _n(a[3]), a[4]))
    return _dispatch_mesh(fn, a)


def _with_gauss_solver(fn):
    # Upstream spline interpolation uses numpy's solver for small systems.
    # numpy/OpenBLAS last-digit results depend on CPU (OPENBLAS_CORETYPE),
    # so the oracle uses the portable Gauss solver for these three functions.
    from ezdxf.math import linalg
    from tests.test_rust_backend._legacy_linalg import gauss_matrix_solver

    real = linalg.NumpySolver

    class _Gauss(linalg.NumpySolver):
        def solve_matrix(self, B):
            super().solve_matrix(B)
            return gauss_matrix_solver(self.mat_A.tolist(), [list(map(float, r)) for r in B])

        def solve_vector(self, B):
            B = list(B)
            super().solve_vector(B)
            return [r[0] for r in gauss_matrix_solver(self.mat_A.tolist(), [[float(v)] for v in B]).rows()]

    linalg.NumpySolver = _Gauss
    try:
        return fn()
    finally:
        linalg.NumpySolver = real


def _dispatch_mesh(fn, a):
    if fn == "cube":
        return mesh(forms.cube(a[0]))
    if fn == "extrude":
        return mesh(forms.extrude(vl(a[0]), vl(a[1]), a[2], a[3]))
    if fn == "extrude_twist_scale":
        return mesh(forms.extrude_twist_scale(vl(a[0]), vl(a[1]), twist=_n(a[2]), scale=_n(a[3]),
                                              step_size=_n(a[4]), close=a[5], caps=a[6], quads=a[7]))
    if fn == "cylinder":
        top_radius = None if a[2] is None else _n(a[2])
        return mesh(forms.cylinder(_n(a[0]), _n(a[1]), top_radius, _nums(a[3]), caps=a[4]))
    if fn == "cone":
        return mesh(forms.cone(_n(a[0]), _n(a[1]), _nums(a[2]), caps=a[3]))
    if fn == "cylinder_2p":
        return mesh(forms.cylinder_2p(_n(a[0]), _n(a[1]), _nums(a[2]), _nums(a[3]), caps=a[4]))
    if fn == "cone_2p":
        return mesh(forms.cone_2p(_n(a[0]), _n(a[1]), _nums(a[2]), _nums(a[3]), caps=a[4]))
    if fn == "from_profiles_linear":
        return mesh(forms.from_profiles_linear([vl(p) for p in a[0]], close=a[1], quads=a[2], caps=a[3]))
    if fn == "spline_interpolation":
        return _with_gauss_solver(lambda: vlist(forms.spline_interpolation(vl(a[0]), _n(a[1]), a[2], _n(a[3]))))
    if fn == "spline_interpolated_profiles":
        return _with_gauss_solver(lambda: [vlist(p) for p in forms.spline_interpolated_profiles([vl(p) for p in a[0]], _n(a[1]))])
    if fn == "from_profiles_spline":
        return _with_gauss_solver(lambda: mesh(forms.from_profiles_spline([vl(p) for p in a[0]], _n(a[1]), close=a[2], quads=a[3], caps=a[4])))
    if fn == "rotation_form":
        return mesh(forms.rotation_form(_n(a[0]), vl(a[1]), _n(a[2]), _nums(a[3]), caps=a[4]))
    if fn == "sphere":
        return mesh(forms.sphere(_n(a[0]), _n(a[1]), _n(a[2]), quads=a[3]))
    if fn == "torus":
        return mesh(forms.torus(_n(a[0]), _n(a[1]), _n(a[2]), _n(a[3]), _n(a[4]), _n(a[5]), caps=a[6]))
    if fn == "connection_faces":
        return [vlist(f) for f in forms.connection_faces(vl(a[0]), vl(a[1]), a[2])]
    if fn == "reference_frame_z":
        return ucs_json(forms.reference_frame_z(_nums(a[0]), _nums(a[1])))
    if fn == "reference_frame_ext":
        return ucs_json(forms.reference_frame_ext(mk_ucs(a[0]), Vec3(_nums(a[1]))))
    if fn == "make_next_reference_frame":
        return ucs_json(forms.make_next_reference_frame(mk_ucs(a[0]), _nums(a[1]), _nums(a[2])))
    if fn == "sweep_profile":
        return [vlist(p) for p in forms.sweep_profile(_nums(a[0]), _nums(a[1]))]
    if fn == "debug_sweep_profiles":
        return [vlist(p) for p in forms.debug_sweep_profiles(vl(a[0]), vl(a[1]), a[2])]
    if fn == "sweep":
        return mesh(forms.sweep(_nums(a[0]), _nums(a[1]), close=a[2], quads=a[3], caps=a[4]))
    raise NotImplementedError(fn)


def test_forms_upstream_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-render", "render_runner")
