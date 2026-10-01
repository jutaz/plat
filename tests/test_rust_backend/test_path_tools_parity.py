# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: entity-free ezdxf.path.tools against Rust (mirrors 708b/708e).

Paths cross as {start, commands}, matrices as flat 16 floats, bounding boxes
as [min, max] | null, Bezier curves as control point lists. Python (Cython)
is the oracle, exceptions are compared by type name. Input geometry is given
as explicit vertex lists (no `ezdxf.render.forms`).
"""

from __future__ import annotations

import math
import random

from ezdxf.math import (
    Bezier3P,
    Bezier4P,
    BoundingBox,
    Matrix44,
    OCS,
    Vec3,
    cubic_bezier_arc_parameters,
    cubic_bezier_bbox,
    quadratic_bezier_bbox,
    reverse_bezier_curves,
)
from ezdxf.path import Path, tools

from ._bridge import assert_parity
from .test_path_core_parity import dec, enc, mat, v

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def paths_of(a):
    return [dec(p) for p in a]


def bb(box: BoundingBox):
    return [v(box.extmin), v(box.extmax)] if box.has_data else None


def tri(t):
    return [[float(p.x), float(p.y)] for p in t]


def expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "to_multi_path":
            return enc(tools.to_multi_path(paths_of(a[0])))
        if fn == "single_paths":
            return [enc(p) for p in tools.single_paths(paths_of(a[0]))]
        if fn == "transform_paths":
            return [enc(p) for p in tools.transform_paths(paths_of(a[0]), Matrix44(a[1]))]
        if fn == "transform_paths_to_ocs":
            return [enc(p) for p in tools.transform_paths_to_ocs(paths_of(a[0]), OCS(a[1]))]
        if fn == "bbox":
            return bb(tools.bbox(paths_of(a[0]), fast=a[1]))
        if fn == "precise_bbox":
            return bb(tools.precise_bbox(dec(a[0])))
        if fn == "fit_paths_into_box":
            src = None if a[3] is None else BoundingBox(a[3])
            return [enc(p) for p in tools.fit_paths_into_box(paths_of(a[0]), a[1], a[2], src)]
        if fn == "have_close_control_vertices":
            return tools.have_close_control_vertices(dec(a[0]), dec(a[1]), rel_tol=a[2], abs_tol=a[3])
        if fn == "lines_to_curve3":
            return enc(tools.lines_to_curve3(dec(a[0])))
        if fn == "lines_to_curve4":
            return enc(tools.lines_to_curve4(dec(a[0])))
        if fn == "fillet":
            return enc(tools.fillet([Vec3(p) for p in a[0]], a[1]))
        if fn == "polygonal_fillet":
            return enc(tools.polygonal_fillet([Vec3(p) for p in a[0]], a[1], a[2]))
        if fn == "chamfer":
            return enc(tools.chamfer([Vec3(p) for p in a[0]], a[1]))
        if fn == "chamfer2":
            return enc(tools.chamfer2([Vec3(p) for p in a[0]], a[1], a[2]))
        if fn == "triangulate":
            return [tri(t) for t in tools.triangulate(paths_of(a[0]), a[1], a[2])]
        if fn == "triangulate_set":
            # random degenerate inputs: earcut emits the same triangles in a
            # different order/rotation, so compare as a canonical set
            return sorted(sorted(list(p) for p in tri(t)) for t in tools.triangulate(paths_of(a[0]), a[1], a[2]))
        if fn == "is_rectangular":
            return tools.is_rectangular(dec(a[0]), a[1])
        if fn == "add_bezier4p":
            p = dec(a[0])
            tools.add_bezier4p(p, [Bezier4P([Vec3(q) for q in pts]) for pts in a[1]])
            return enc(p)
        if fn == "add_bezier3p":
            p = dec(a[0])
            tools.add_bezier3p(p, [Bezier3P([Vec3(q) for q in pts]) for pts in a[1]])
            return enc(p)
        if fn == "cubic_bezier_bbox":
            return bb(cubic_bezier_bbox(Bezier4P([Vec3(q) for q in a[0]]), abs_tol=a[1]))
        if fn == "quadratic_bezier_bbox":
            return bb(quadratic_bezier_bbox(Bezier3P([Vec3(q) for q in a[0]]), abs_tol=a[1]))
        if fn == "reverse_bezier_curves":
            curves = [(Bezier4P if len(p) == 4 else Bezier3P)([Vec3(q) for q in p]) for p in a[0]]
            return [[v(p) for p in cv.control_points] for cv in reverse_bezier_curves(curves)]
    except Exception as e:
        return {"error": type(e).__name__}
    raise AssertionError(fn)


def P(start, *cmds):
    return {"start": list(start), "commands": [list(c) for c in cmds]}


def poly(*pts, close=False):
    p = Path(pts[0])
    for q in pts[1:]:
        p.line_to(q)
    if close:
        p.close()
    return enc(p)


def circle(radius=1.0, segments=1):
    p = Path()
    first = True
    for s, c1, c2, e in cubic_bezier_arc_parameters(0, math.tau, segments):
        if first:
            p.start = s
            first = False
        p.curve4_to(e, c1, c2)
    return enc(p.transform(Matrix44.scale(radius)))


def square(size, dx=0.0, dy=0.0):
    return poly((dx, dy), (dx + size, dy), (dx + size, dy + size), (dx, dy + size), close=True)


EMPTY = P([1, 2, 3])
LINE = P([0, 0, 0], [1, [4, 5, 6]])
MP = P([0, 0, 0], [1, [1, 0, 0]], [4, [5, 5, 0]], [1, [6, 5, 0]], [2, [7, 7, 0], [7, 5, 0]], [4, [9, 9, 9]], [3, [10, 10, 10], [9, 9, 10], [10, 9, 9]])
CURVE3 = P([0, 0, 0], [2, [2, 0, 0], [1, 1, 0]])
CURVE4 = P([0, 0, 0], [3, [3, 0, 0], [1, 2, 0], [2, -2, 1]])
CURVE4_S = P([0, 0, 0], [3, [3, 0, 0], [0.5, 2, 0], [2.5, -2, 1]])
ALL = [EMPTY, LINE, MP, CURVE3, CURVE4, CURVE4_S, square(2), circle(2, 2)]

# ---- multi path / single paths / transform ----
for ps in [[], [EMPTY], [LINE], [LINE, EMPTY, MP], ALL, [MP, MP]]:
    case("to_multi_path", ps)
    case("single_paths", ps)
    case("transform_paths", ps, mat(Matrix44.translate(1, 2, 3) @ Matrix44.scale(2, 3, 4)))
    case("transform_paths", ps, mat(Matrix44.z_rotate(0.7) @ Matrix44.x_rotate(0.2)))
    for ext in ([0, 0, 1], [0, 0, -1], [1, 1, 1], [0.3, -0.4, 0.5], [0, 1, 0], [1, 0, 0]):
        case("transform_paths_to_ocs", ps, ext)
case("transform_paths_to_ocs", [LINE], [0, 0, 0])

# ---- bbox ----
for ps in [[], [EMPTY], [LINE], [MP], ALL, [CURVE4], [CURVE3], [CURVE4_S, CURVE3]]:
    case("bbox", ps, True)
    case("bbox", ps, False)
for pth in ALL + [circle(1, 1), circle(3, 3)]:
    case("precise_bbox", pth)
for pts in [[[0, 0, 0], [1, 2, 0], [2, 2, 0], [3, 0, 0]], [[0, 0, 0], [1, 1, 1], [2, 2, 2], [3, 3, 3]],
            [[0, 0, 0], [0, 0, 0], [0, 0, 0], [0, 0, 0]], [[0, 0, 0], [3, 1, 0], [-2, 1, 0], [1, 0, 0]],
            [[1, 1, 1], [1, 1, 1], [2, 2, 2], [2, 2, 2]]]:
    case("cubic_bezier_bbox", pts, 1e-12)
    case("cubic_bezier_bbox", pts, 1e-3)
    case("quadratic_bezier_bbox", pts[:3], 1e-12)
    case("quadratic_bezier_bbox", pts[:3], 0.5)

# ---- fit_paths_into_box ----
SIZES = [[1, 1, 1], [2, 2, 0], [0, 4, 4], [3, 0, 0], [0, 0, 0], [-1, 1, 1], [1, -1, 0], [5, 2, 1e-7], [10, 10, 10]]
for ps in [[], [EMPTY], [LINE], [MP], [square(3, 1, 1)], [CURVE4, CURVE3], [P([0, 0, 0], [1, [0, 0, 0]])]]:
    for size in SIZES:
        for uniform in (True, False):
            case("fit_paths_into_box", ps, size, uniform, None)
case("fit_paths_into_box", [LINE], [2, 2, 2], True, [[0, 0, 0], [10, 10, 10]])
case("fit_paths_into_box", [LINE], [2, 2, 2], False, [[0, 0, 0], [10, 20, 0]])
case("fit_paths_into_box", [LINE], [2, 2, 2], True, [[0, 0, 0], [0, 0, 0]])
case("fit_paths_into_box", [LINE], [2, 2, 2], True, [])
case("fit_paths_into_box", [LINE], [1, 1, 1], True, [[0, 0, 0], [1e-9, 1e-9, 1e-9]])
case("fit_paths_into_box", [LINE], [1, 1, 1], True, [[0, 0, 0], [1e-9, 0, 0]])
case("fit_paths_into_box", [LINE], [0, 1, 1], True, [[0, 0, 0], [5, 0, 0]])
case("fit_paths_into_box", [LINE], [1e300, 1, 1], True, [[0, 0, 0], [1e-300, 0, 0]])
# size == (0, 0, 0) is exact, not isclose (1e-13 would be "close")
case("fit_paths_into_box", [LINE], [1, 1, 1], True, [[0, 0, 0], [1e-13, 1e-13, 1e-13]])
case("fit_paths_into_box", [LINE], [1e-13, 0, 0], True, None)
# (1.7e308 target on a 1e-5 source yields inf/nan paths in Python; JSON cannot carry them -> not probed)

# ---- have_close_control_vertices ----
for a_, b_ in [(LINE, LINE), (LINE, EMPTY), (EMPTY, EMPTY), (CURVE4, CURVE4_S), (MP, MP), (MP, LINE)]:
    for tol in [(1e-9, 1e-12), (0.0, 0.0), (1e-3, 1e-3), (0.5, 1.0)]:
        case("have_close_control_vertices", a_, b_, *tol)
case("have_close_control_vertices", LINE, P([0, 0, 0], [1, [4, 5, 6 + 1e-13]]), 1e-9, 1e-12)
case("have_close_control_vertices", LINE, P([0, 0, 0], [1, [4, 5, 6 + 1e-6]]), 1e-9, 1e-12)

# ---- lines_to_curve ----
for pth in ALL + [P([0, 0, 0], [1, [0, 0, 0]]), P([0, 0, 0], [1, [0, 0, 0]], [1, [1, 1, 0]]), P([0, 0, 0], [1, [1e-13, 0, 0]]),
                  P([0, 0, 0], [1, [1, 0, 0]], [4, [3, 3, 0]], [1, [3, 4, 0]], [1, [3, 4, 0]])]:
    case("lines_to_curve3", pth)
    case("lines_to_curve4", pth)

# ---- fillet / chamfer ----
CORNER = [[0, 0, 0], [10, 0, 0], [10, 10, 0]]
ZIGZAG = [[0, 0, 0], [10, 0, 0], [10, 10, 0], [20, 10, 3], [20, 0, 0]]
for pts in [CORNER, ZIGZAG, [[0, 0, 0], [5, 0, 0], [10, 0, 0]], [[0, 0, 0], [5, 0, 0], [0, 0, 0]],
            [[0, 0, 0], [0, 0, 0], [10, 0, 0]], [[0, 0, 0], [10, 0, 0], [10, 0, 0]],
            [[0, 0, 0], [10, 0, 0]], [[0, 0, 0]], [], [[0, 0, 0], [1, 0, 0], [1, 1e-9, 0]],
            [[0, 0, 0], [1, 1, 1], [2, 0, 3], [3, 3, 1]]]:
    for r in (1.0, 0.25, 3.0, 0.0, -1.0):
        case("fillet", pts, r)
        case("polygonal_fillet", pts, r, 32)
    for count in (-1, 0, 3, 4, 7, 64):
        case("polygonal_fillet", pts, 1.0, count)
    for ln in (1.0, 0.0, -2.0, 30.0):
        case("chamfer", pts, ln)
    case("chamfer2", pts, 1.0, 2.0)
    case("chamfer2", pts, 0.0, -1.0)

# ---- triangulate ----
RING = ([circle(3, 8), circle(1, 8)], 0.01, 16)
case("triangulate", *RING)
case("triangulate", [circle(3, 8), circle(1, 8)], 0.01, 4)
case("triangulate", [square(10), square(2, 1, 1)], 0.01, 16)
case("triangulate", [square(10), square(8, 1, 1), square(2, 3, 3), square(2, 20, 20)], 0.01, 4)
case("triangulate", [LINE, EMPTY], 0.01, 4)
case("triangulate", [], 0.01, 4)
case("triangulate", [MP], 0.01, 4)
case("triangulate", [CURVE4], 0.0, 4)
case("triangulate", [square(1)], 0.0, 4)
case("triangulate", [circle(1, 1)], 0.0, 4)
case("triangulate", [circle(1, 1)], 0.1, 1)
case("triangulate", [circle(1, 1)], 0.1, 0)

# ---- is_rectangular ----
RECT = [[0, 0, 0], [4, 0, 0], [4, 2, 0], [0, 2, 0]]


def rot(pts, a):
    c, s = math.cos(a), math.sin(a)
    return [[x * c - y * s, x * s + y * c, z] for x, y, z in pts]


def pl(pts, close=False):
    return poly(*pts, close=close)


for aligned in (True, False):
    for pts in [RECT, rot(RECT, 0.5), [[0, 0, 0], [4, 0, 0], [4, 2, 0], [0.1, 2, 0]], RECT[:3], RECT + [[1, 1, 0]],
                [[0, 0, 0], [2, 2, 0], [0, 4, 0], [-2, 2, 0]], [[0, 0, 0], [4, 0, 0], [4, 2, 1e-13], [0, 2, 0]]]:
        case("is_rectangular", pl(pts), aligned)
        case("is_rectangular", pl(pts, True), aligned)
    for pth in (EMPTY, LINE, CURVE4, MP, square(3), square(1e-13)):
        case("is_rectangular", pth, aligned)

# ---- add_bezier ----
def seg4(a, b, c, d):
    return [a, b, c, d]


C4 = [seg4([0, 0, 0], [1, 2, 0], [2, 2, 0], [3, 0, 0]), seg4([3, 0, 0], [4, -2, 0], [5, -2, 0], [6, 0, 0])]
C4_LIN = [seg4([0, 0, 0], [0, 0, 0], [3, 0, 0], [3, 0, 0])]
C4_HALF = [seg4([0, 0, 0], [0, 0, 0], [1, 1, 0], [3, 0, 0])]
C3 = [[[0, 0, 0], [1, 2, 0], [3, 0, 0]], [[3, 0, 0], [4, 2, 0], [6, 0, 0]]]
C3_LIN = [[[0, 0, 0], [0, 0, 0], [3, 0, 0]], [[3, 0, 0], [3, 0, 0], [6, 0, 0]], [[6, 0, 0], [7, 1, 0], [6, 0, 0]]]
for pth in [EMPTY, P([0, 0, 0]), P([6, 0, 0]), P([3, 0, 0]), P([-5, 5, 0]), LINE, CURVE4,
            P([0, 0, 0], [1, [6, 0, 1e-13]]), P([0, 0, 0], [1, [6, 1e-6, 0]])]:
    for cv in (C4, C4_LIN, C4_HALF, []):
        case("add_bezier4p", pth, cv)
    for cv in (C3, C3_LIN, []):
        case("add_bezier3p", pth, cv)
case("reverse_bezier_curves", C4)
case("reverse_bezier_curves", C3)
case("reverse_bezier_curves", C4 + C3)
case("reverse_bezier_curves", [])

# ---- randomized ----
rng = random.Random(708)


def rv(digits=None):
    d = rng.choice([0, 1, 3, 12]) if digits is None else digits
    return [round(rng.uniform(-20, 20), d) for _ in range(3)]


def rand_path(n):
    p = Path(rv())
    for _ in range(n):
        k = rng.choice(["l", "l", "l", "c3", "c4", "m", "close"])
        if k == "l":
            p.line_to(rv())
        elif k == "c3":
            p.curve3_to(rv(), rv())
        elif k == "c4":
            p.curve4_to(rv(), rv(), rv())
        elif k == "m":
            p.move_to(rv())
        else:
            p.close()
    return enc(p)


def rand_pts(n):
    pts = [rv(rng.choice([0, 1, 3])) for _ in range(n)]
    if rng.random() < 0.3 and n > 2:
        pts[rng.randrange(n)] = list(pts[rng.randrange(n)])  # duplicates / collinear-ish
    if rng.random() < 0.2:
        pts = [[x, y, 0.0] for x, y, _ in pts]
    return pts


def rand_m():
    return mat(Matrix44.scale(rng.uniform(-3, 3), rng.uniform(-3, 3), rng.uniform(-3, 3)) @ Matrix44.z_rotate(rng.uniform(-3, 3)) @ Matrix44.translate(*rv()))


for _ in range(60):
    ps = [rand_path(rng.randint(0, 7)) for _ in range(rng.randint(0, 4))]
    case("to_multi_path", ps)
    case("single_paths", ps)
    case("transform_paths", ps, rand_m())
    case("transform_paths_to_ocs", ps, [rng.uniform(-1, 1) for _ in range(3)])
    case("bbox", ps, True)
    case("bbox", ps, False)
    for pth in ps:
        case("precise_bbox", pth)
        case("lines_to_curve3", pth)
        case("lines_to_curve4", pth)
    size = rng.choice([[rng.uniform(0, 9), rng.uniform(0, 9), rng.uniform(0, 9)], [rng.uniform(0, 9), rng.uniform(0, 9), 0], [5, 0, 0]])
    case("fit_paths_into_box", ps, size, rng.random() < 0.5, rng.choice([None, [rv(), rv()]]))
    a_ = rand_path(rng.randint(0, 5))
    b_ = a_ if rng.random() < 0.3 else rand_path(rng.randint(0, 5))
    case("have_close_control_vertices", a_, b_, rng.choice([1e-9, 1e-3, 0.0]), rng.choice([1e-12, 1e-3, 1.0]))
for _ in range(80):
    c4 = [rv() for _ in range(4)]
    if rng.random() < 0.3:
        step = rv(2)
        c4 = [[c4[0][i] + step[i] * k for i in range(3)] for k in range(4)]
    case("cubic_bezier_bbox", c4, rng.choice([1e-12, 1e-6, 1e-1]))
    case("quadratic_bezier_bbox", c4[:3], rng.choice([1e-12, 1e-6, 1e-1]))
for _ in range(150):
    pts = rand_pts(rng.randint(2, 8))
    r = rng.choice([rng.uniform(0.05, 4), 0.0, -1.0])
    case("fillet", pts, r)
    case("polygonal_fillet", pts, r, rng.randint(-1, 64))
    case("chamfer", pts, rng.uniform(-1, 4))
    case("chamfer2", pts, rng.uniform(-1, 4), rng.uniform(-1, 4))
for _ in range(60):
    ps = []
    for _ in range(rng.randint(0, 5)):
        k = rng.random()
        if k < 0.3:
            ps.append(circle(rng.uniform(0.5, 10), rng.randint(1, 5)))
        elif k < 0.8:
            ps.append(square(rng.uniform(0.5, 10), rng.uniform(-5, 5), rng.uniform(-5, 5)))
        else:
            ps.append(rand_path(rng.randint(0, 5)))
    case("triangulate_set", ps, rng.choice([0.01, 0.1, 1.0, 0.0]), rng.randint(0, 16))
for _ in range(80):
    w, h = rng.uniform(0.1, 9), rng.uniform(0.1, 9)
    pts = [[0, 0, 0], [w, 0, 0], [w, h, 0], [0, h, 0]]
    mode = rng.random()
    if mode < 0.3:
        pts = rot(pts, rng.uniform(-3, 3))
    elif mode < 0.5:
        pts[2][0] += rng.choice([1e-13, 1e-8, 0.1])
    elif mode < 0.6:
        pts = [[round(x, 1), round(y, 1), z] for x, y, z in pts]
    case("is_rectangular", pl(pts, rng.random() < 0.5), rng.random() < 0.5)
for _ in range(60):
    pth = rng.choice([rand_path(0), enc(Path(rv())), P(rv()), P(rv(), [1, rv()])])
    cur = rv()
    curves4, curves3 = [], []
    for _ in range(rng.randint(0, 3)):
        c4 = [cur, rv(), rv(), rv()]
        if rng.random() < 0.3:
            c4[1] = list(c4[0])
        if rng.random() < 0.3:
            c4[2] = list(c4[3])
        curves4.append(c4)
        curves3.append([c4[0], rng.choice([c4[0], c4[3], rv()]), c4[3]])
        cur = c4[3] if rng.random() < 0.8 else rv()
    if rng.random() < 0.4 and curves4:
        pth = P(curves4[-1][3], *([[1, rv()]] if rng.random() < 0.5 else []))
    case("add_bezier4p", pth, curves4)
    case("add_bezier3p", pth, curves3)
    case("reverse_bezier_curves", curves4)


def test_doughnut_has_258_triangles():
    assert len(expected({"fn": "triangulate", "args": [[circle(3, 8), circle(1, 8)], 0.01, 16]})) == 258


def test_path_tools_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-path", "path_runner")
