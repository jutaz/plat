# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.path.shapes + converter.from_vertices against Rust (708e).

`ngon`/`star`/`gear` build on dxf-render forms; `add_spline` (and the
BSpline.bezier_decomposition / cubic_bezier_approximation it uses) is ported
in dxf-path/src/spline.rs. Matrices cross
as flat lists of 16 floats, paths as {start, commands}. Python (Cython) is
the oracle, exceptions compared by type name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import BSpline, Matrix44, basic_transformation
from ezdxf.path import Path, from_vertices, shapes, tools

from ._bridge import assert_parity
from .test_path_core_parity import enc, mat

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def M(m):
    return None if m is None else mat(m)


def mx(a):
    return None if a is None else Matrix44(a)


def mk_spline(d):
    return BSpline(d["cps"], d["order"], d.get("knots"), d.get("weights"))


def from_enc(d):
    p = Path(d["start"])
    for c in d["commands"]:
        if c[0] == 1:
            p.line_to(c[1])
        elif c[0] == 4:
            p.move_to(c[1])
        elif c[0] == 2:
            p.curve3_to(c[1], c[2])
        else:
            p.curve4_to(c[1], c[2], c[3])
    return p


def spl(cps, order=4, knots=None, weights=None):
    d = {"cps": cps, "order": order}
    if knots is not None:
        d["knots"] = knots
    if weights is not None:
        d["weights"] = weights
    return d


def expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "from_vertices":
            return enc(from_vertices(a[0], close=a[1]))
        if fn == "unit_circle":
            return enc(shapes.unit_circle(a[0], a[1], a[2], mx(a[3])))
        if fn == "wedge":
            return enc(shapes.wedge(a[0], a[1], a[2], mx(a[3])))
        if fn == "elliptic_transformation":
            return mat(shapes.elliptic_transformation(a[0], a[1], a[2], a[3]))
        if fn == "basic_transformation":
            return mat(basic_transformation(a[0], a[1], a[2]))
        if fn == "rect":
            return enc(shapes.rect(a[0], a[1], mx(a[2])))
        if fn == "ngon":
            return enc(shapes.ngon(a[0], a[1], a[2], mx(a[3])))
        if fn == "star":
            return enc(shapes.star(a[0], a[1], a[2], mx(a[3])))
        if fn == "gear":
            return enc(shapes.gear(a[0], a[1], a[2], a[3], a[4], mx(a[5])))
        if fn == "add_spline":
            path = from_enc(a[0])
            tools.add_spline(path, mk_spline(a[1]), a[2], a[3])
            return enc(path)
        if fn == "bezier_decomposition":
            return [[[float(c) for c in p] for p in pts] for pts in mk_spline(a[0]).bezier_decomposition()]
        if fn == "cubic_bezier_approximation":
            return [[[float(c) for c in p] for p in b.control_points] for b in mk_spline(a[0]).cubic_bezier_approximation(level=a[1])]
        if fn == "helix":
            return enc(shapes.helix(a[0], a[1], a[2], a[3], a[4]))
    except Exception as e:
        return {"error": type(e).__name__}
    raise AssertionError(fn)


TAU = math.tau
# from_vertices
for verts in [[], [[1, 2]], [[0, 0], [1, 0]], [[0, 0], [1, 0], [1, 1], [0, 1]],
              [[0, 0], [0, 0], [1, 0], [1, 0, 0], [1, 1e-13]], [[0, 0, 0], [0, 0, 1e-13]],
              [[1, 2, 3], [4, 5, 6], [1, 2, 3]]]:
    for close in (False, True):
        case("from_vertices", verts, close)

# unit_circle / wedge
SPANS = [(0, TAU), (0, math.pi / 2), (1.0, 2.5), (-1, 1), (0, 1e-3), (0, 8 * math.pi), (2, 2), (3, 1)]
for s, e in SPANS:
    for seg in (1, 2, 8):
        for fn in ("unit_circle", "wedge"):
            case(fn, s, e, seg, None)
            case(fn, s, e, seg, M(Matrix44.scale(3)))
case("unit_circle", 0, TAU, 0, None)
case("unit_circle", 0, TAU, -2, None)
case("wedge", 0, TAU, 0, None)

# elliptic_transformation / basic_transformation
for args in [([0, 0, 0], 1, 1, 0), ([1, 2, 3], 2, 0.5, math.pi / 2), ([-1, 0, 0], 1, 1, 0),
             ([0, 0, 1e-13], 3, 0.25, 0.3), ([0, 0], 1e-6, 1, 0), ([0, 0], 1e-7, 1, 0),
             ([0, 0], 1, 1e-7, 0), ([0, 0], 1, 1e-6, 0), ([0, 0], -1, 1, 0), ([0, 0], 1, -1, 0)]:
    case("elliptic_transformation", *args)
case("basic_transformation", [0, 0, 0], [1, 1, 1], 0)
case("basic_transformation", [1, 2, 3], [2, 3, 4], 0.5)
case("basic_transformation", [0, 0, 1e-13], [2, 2, 1], math.pi)
case("basic_transformation", [0, 0, 0], [-1, 2, 1], -0.0)

# rect
for w, h in [(1, 1), (3, 2), (0, 0), (1, 0), (0, 1), (-1, 1), (1, -1), (1e-9, 1), (1e-10, 1), (1, 1e-10), (0.1, 7.3)]:
    case("rect", w, h, None)
    case("rect", w, h, M(basic_transformation(z_rotation=math.pi / 2)))

# helix
for r, p, t, ccw, seg in [(2.0, 1.0, 10, True, 4), (2.0, 1.0, 10, False, 4), (2.0, -1.0, 3, True, 4),
                          (1, 0.5, 0.0, True, 4), (1, 0.5, 0.3, True, 4), (1, 0.5, 2.25, False, 3),
                          (1, 0.5, 1, True, 0), (1, 0.5, 0, True, 0), (1, 0.5, 2, True, -1),
                          (1, 0.5, 1e-7, True, 4), (1, 0.5, -1.5, True, 4), (1, 0.0, 2.5, True, 4),
                          (1, 1, 1, True, 1), (1, 1, 1, True, 2)]:
    case("helix", r, p, t, ccw, seg)

rng = random.Random(708)
for _ in range(120):
    s = rng.uniform(-7, 7)
    e = s + rng.uniform(-0.5, 9)
    seg = rng.randint(1, 9)
    m = M(Matrix44.scale(rng.uniform(-3, 3)) @ Matrix44.z_rotate(rng.uniform(-3, 3)) @ Matrix44.translate(*[rng.uniform(-9, 9) for _ in range(3)]))
    case(rng.choice(["unit_circle", "wedge"]), s, e, seg, rng.choice([None, m]))
for _ in range(60):
    case("elliptic_transformation", [rng.uniform(-9, 9) for _ in range(3)], rng.uniform(1e-5, 20), rng.uniform(1e-5, 2), rng.uniform(-7, 7))
    case("basic_transformation", [rng.uniform(-9, 9) for _ in range(3)], [rng.uniform(-4, 4) for _ in range(3)], rng.uniform(-7, 7))
    case("rect", rng.uniform(0, 20), rng.uniform(0, 20), rng.choice([None, M(Matrix44.z_rotate(rng.uniform(-3, 3)))]))
for _ in range(120):
    case("helix", rng.uniform(0.1, 9), rng.uniform(-5, 5), rng.choice([rng.uniform(0, 6), float(rng.randint(0, 5))]),
         rng.random() < 0.5, rng.randint(1, 8))
for _ in range(60):
    n = rng.randint(0, 7)
    case("from_vertices", [[rng.choice([0, 1, rng.uniform(-5, 5)]) for _ in range(rng.choice([2, 3]))] for _ in range(n)], rng.random() < 0.5)

# ngon / star / gear
rot = M(Matrix44.z_rotate(0.7) @ Matrix44.translate(1, 2, 3))
for args in [(3, None, 1.0), (4, 2.0, 1.0), (5, None, 2.5), (6, 1.0, 9.0), (2, None, 1.0), (0, None, 1.0),
             (3, 0.0, 1.0), (3, -1.0, 1.0), (3, None, 0.0), (3, None, -1.0), (12, None, 1e-9)]:
    case("ngon", *args, None)
    case("ngon", *args, rot)
for args in [(3, 1, 0.5), (5, 2, 1), (8, 1, 3), (2, 1, 1), (3, 0, 1), (3, 1, 0), (3, -1, 1)]:
    case("star", *args, None)
    case("star", *args, rot)
for args in [(8, 0.2, 0.4, 0.3, 2.0), (3, 0.5, 1.0, 0.5, 2.0), (2, 1, 1, 1, 5), (8, 0, 1, 1, 5), (8, 1, 1, 0, 5),
             (8, 1, 1, 5, 5), (8, 1, 1, 6, 5), (8, 5, 1, 1, 2), (20, 0.1, 0.2, 0.3, 3.0)]:
    case("gear", *args, None)
    case("gear", *args, rot)
for _ in range(60):
    tr = rng.choice([None, M(Matrix44.scale(rng.uniform(0.5, 3)) @ Matrix44.z_rotate(rng.uniform(-3, 3)) @ Matrix44.translate(*[rng.uniform(-9, 9) for _ in range(3)]))])
    case("ngon", rng.randint(2, 20), rng.choice([None, rng.uniform(0.1, 5)]), rng.uniform(0.1, 9), tr)
    case("star", rng.randint(2, 20), rng.uniform(0.1, 9), rng.uniform(0.1, 9), tr)
    o = rng.uniform(1, 9)
    case("gear", rng.randint(3, 20), rng.uniform(0.05, 1), rng.uniform(0.05, 1), rng.uniform(0.1, o * 0.9), o, tr)

# add_spline (708a test_add_spline / test_from_spline) + decomposition / approximation
FIT = BSpline.from_fit_points([(2, 0), (4, 1), (6, -1), (8, 0)])
FIT_D = spl([[float(c) for c in p] for p in FIT.control_points], FIT.order, FIT.knots(), None)
EMPTY = {"start": [0, 0, 0], "commands": []}
for base in (EMPTY, {"start": [8, 0, 0], "commands": []}, {"start": [0, 0, 0], "commands": [[1, [1, 1, 0]]]}):
    for reset in (True, False):
        case("add_spline", base, FIT_D, 4, reset)
        case("add_spline", base, FIT_D, 1, reset)
case("bezier_decomposition", FIT_D)
case("cubic_bezier_approximation", FIT_D, 3)
RAT = spl([[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0]], 4, None, [1, 2, 0.5, 1])
for sp in (RAT, spl([[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0]], 3),
           spl([[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0], [5, 1, 1]], 2),
           spl([[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0]], 4, [0, 1, 2, 3, 4, 5, 6, 7])):
    case("bezier_decomposition", sp)
    for lv in (1, 2, 3, 4):
        case("cubic_bezier_approximation", sp, lv)
    case("add_spline", EMPTY, sp, 4, True)
for _ in range(80):
    n = rng.randint(4, 12)
    order = rng.choice([2, 3, 4, 4, 4, 5])
    order = min(order, n)
    cps = [[rng.uniform(-9, 9), rng.uniform(-9, 9), rng.choice([0, rng.uniform(-3, 3)])] for _ in range(n)]
    knots = None
    if rng.random() < 0.3:
        knots = sorted(rng.choice([0, 1, 2, 3, rng.uniform(0, 5)]) for _ in range(n + order))
        knots[0] = 0
        if knots[-1] == 0:
            knots[-1] = 1
    weights = [rng.uniform(0.5, 2) for _ in range(n)] if rng.random() < 0.25 else None
    sp = spl(cps, order, knots, weights)
    case("bezier_decomposition", sp)
    case("cubic_bezier_approximation", sp, rng.randint(1, 4))
    base = rng.choice([EMPTY, {"start": cps[0], "commands": []}, {"start": cps[-1], "commands": []},
                       {"start": [rng.uniform(-9, 9), 0, 0], "commands": [[1, [1, 1, 0]]]}])
    case("add_spline", base, sp, rng.randint(1, 4), rng.random() < 0.5)


def test_path_shapes_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-path", "path_runner")
