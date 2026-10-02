# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.tools.clipping_portal` against Rust (mirrors test_541).

Python is the oracle.  Shapes (`ClippingRect`, `ConvexClippingPolygon`,
`ConcaveClippingPolygon`, `InvertedClippingPolygon`, `find_best_clipping_shape`,
`make_inverted_clipping_shape`) and the `ClippingPortal` stack cross the bridge as
op-scripts; each op yields its result or `{"error": <ExcTypeName>}`.

Portal polyline/polygon ops also report the *input* points after the call: the
oracle transforms the caller's `NumpyPoints2d` in place (and returns the very same
object when it is completely inside), the Rust port models that identity.

Paths enter as observable parts of the real `ezdxf.path.Path` (not ported).

`foreach_stage` with callables is covered by test_tools_gaps_parity.py through a
named-callable registry.

NOT covered: `clip_paths` input aliasing of multi-path sub-path views (numpy views leak
mutations into the parent path in the oracle; Rust returns owned copies).
Documented oracle quirk: `clipping_portal.__all__` lists `MultiClip`, which does
not exist, so `from ezdxf.tools.clipping_portal import *` raises AttributeError.
"""

from __future__ import annotations

import random

import pytest

from ezdxf.acc import USE_C_EXT
from ezdxf.math import BoundingBox2d, Matrix44, Vec2
from ezdxf.npshapes import NumpyPoints2d
from ezdxf.tools import clipping_portal as cp
from ezdxf.tools.clipping_portal import (
    ClippingPortal,
    ClippingRect,
    ConvexClippingPolygon,
    InvertedClippingPolygon,
    find_best_clipping_shape,
    make_inverted_clipping_shape,
)

from ._bridge import assert_parity
from .test_npshapes_parity import (
    FIRST,
    F_PATH,
    P1,
    MULTI,
    THIRD,
    CURVE3,
    CURVE4,
    bbox_out,
    build_path,
    mat16,
    mkpath,
    path_state,
    rand_path,
    v2,
)

pytestmark = pytest.mark.skipif(
    not USE_C_EXT, reason="oracle numerics require the C extension"
)

PKG, BIN = "dxf-shapes", "shapes_runner"
GROUPS: dict[str, list[dict]] = {k: [] for k in ("upstream", "shape", "portal", "paths")}
rnd = random.Random(541)


def case(group: str, fn: str, *args) -> None:
    cases = GROUPS[group]
    cases.append({"id": f"{group}:{fn}:{len(cases)}", "fn": fn, "args": list(args)})


def rf(scale=8.0):
    return round(rnd.uniform(-scale, scale), 3)


def rpts(n, scale=8.0):
    return [[rf(scale), rf(scale)] for _ in range(n)]


def circle(n, r=3.0, cx=0.0, cy=0.0, ccw=True):
    import math

    pts = [[cx + r * math.cos(math.tau * i / n), cy + r * math.sin(math.tau * i / n)]
           for i in range(n)]
    return pts if ccw else pts[::-1]


# ------------------------------------------------------------------ shapes
RECT2 = ["rect", [[-1, -1], [1, 1]]]
RECT4 = ["rect", [[0, 0], [4, 0], [4, 3], [0, 3]]]
RECT5 = ["rect", [[0, 0], [4, 0], [4, 3], [0, 3], [0, 0]]]
RECT_CW = ["rect", [[0, 3], [4, 3], [4, 0], [0, 0]]]
RECT_FLOAT = ["rect", [[-2.5, -1.25], [3.75, 4.5]]]
RECT_ZERO = ["rect", [[1, 1], [1, 1]]]
RECT_FLAT = ["rect", [[0, 0], [5, 0]]]
RECT_TINY = ["rect", [[0, 0], [1e-5, 1e-5]]]
RECT_EMPTY = ["rect", []]
RECT_ONE = ["rect", [[2, 2]]]
CONVEX_TRI = ["convex", [[0, 0], [6, 0], [3, 5]]]
CONVEX_TRI_CW = ["convex", [[0, 0], [3, 5], [6, 0]]]
CONVEX_HEX = ["convex", circle(6, 4)]
CONVEX_CIRCLE = ["convex", circle(24, 5, 1, -1)]
CONVEX_CLOSED = ["convex", circle(5, 4) + [circle(5, 4)[0]]]
CONVEX_2 = ["convex", [[0, 0], [1, 1]]]
CONVEX_EMPTY = ["convex", []]
CONVEX_DEG = ["convex", [[0, 0], [1, 1], [2, 2]]]
C_SHAPE = [[1, 1], [5, 1], [5, 3], [3, 3], [3, 5], [5, 5], [5, 7], [1, 7]]
CONCAVE_C = ["concave", C_SHAPE]
CONCAVE_C_CW = ["concave", C_SHAPE[::-1]]
CONCAVE_C_CLOSED = ["concave", C_SHAPE + [C_SHAPE[0]]]
STAR = [[3 * (1 if i % 2 == 0 else 0.45) * c, 3 * (1 if i % 2 == 0 else 0.45) * s]
        for i, (c, s) in enumerate(circle(10, 1))]
CONCAVE_STAR = ["concave", STAR]
CONCAVE_2 = ["concave", [[0, 0], [1, 1]]]
INNER = [[-1, -1], [1, -1], [1, 1], [-1, 1]]
OUTER = [[-10, -10], [10, 10]]
INV_SQ = ["inverted", INNER, OUTER]
INV_SQ_CLOSED = ["inverted", INNER + [INNER[0]], OUTER]
INV_TRI = ["inverted", [[-2, -1], [3, -1], [0.5, 4]], [[-8, -8], [9, 9]]]
INV_STAR = ["inverted", STAR, [[-7, -7], [8, 8]]]
INV_NO_BOUNDS = ["inverted", INNER, None]
INV_FEW = ["inverted", [[0, 0], [1, 1]], OUTER]
INV_FEW3 = ["inverted", [[0, 0], [1, 1], [2, 0]], OUTER]
MAKE_INV = ["make_inverted", INNER, OUTER]
BEST = [
    ["best", [[0, 0], [4, 0], [4, 3], [0, 3]]],
    ["best", [[0, 0], [4, 0], [4, 3], [0, 3], [0, 0]]],
    ["best", [[0, 3], [4, 3], [4, 0], [0, 0]]],
    ["best", [[0, 0], [4, 1], [3, 5], [-1, 4]]],
    ["best", [[0, 0], [6, 0], [3, 5]]],
    ["best", C_SHAPE],
    ["best", STAR],
    ["best", [[0, 0], [1, 1]]],
    ["best", [[0, 0]]],
    ["best", []],
    ["best", [[0, 0], [4, 0], [4, 0], [0, 3]]],
    ["best", [[0, 0], [4, 0], [4, 3], [0, 3.0000000001]]],
]
SHAPES = [
    RECT2, RECT4, RECT5, RECT_CW, RECT_FLOAT, RECT_ZERO, RECT_FLAT, RECT_TINY,
    RECT_EMPTY, RECT_ONE, CONVEX_TRI, CONVEX_TRI_CW, CONVEX_HEX, CONVEX_CIRCLE,
    CONVEX_CLOSED, CONVEX_2, CONVEX_EMPTY, CONVEX_DEG, CONCAVE_C, CONCAVE_C_CW,
    CONCAVE_C_CLOSED, CONCAVE_STAR, CONCAVE_2, INV_SQ, INV_SQ_CLOSED, INV_TRI,
    INV_STAR, INV_NO_BOUNDS, INV_FEW, INV_FEW3, MAKE_INV, *BEST,
]


def vecs(pts):
    return [Vec2(*p) for p in pts]


def make_shape(spec):
    kind = spec[0]
    if kind == "rect":
        return ClippingRect(vecs(spec[1]))
    if kind == "convex":
        return ConvexClippingPolygon(vecs(spec[1]))
    if kind == "concave":
        return cp.ConcaveClippingPolygon(vecs(spec[1]))
    if kind in ("inverted", "make_inverted"):
        bounds = BoundingBox2d() if spec[2] is None else BoundingBox2d(vecs(spec[2]))
        if kind == "inverted":
            return InvertedClippingPolygon(vecs(spec[1]), bounds)
        return make_inverted_clipping_shape(vecs(spec[1]), bounds)
    if kind == "best":
        return find_best_clipping_shape(vecs(spec[1]))
    raise AssertionError(kind)


# ---------------------------------------------------------- shape-level cases
def gen_lines(n, scale=8.0):
    return [[rpts(1, scale)[0], rpts(1, scale)[0]] for _ in range(n)]


FIXED_LINES = [
    [[-3, 0], [3, 0]], [[0, -3], [0, 3]], [[-3, -3], [3, 3]], [[0.5, 0.5], [0.6, 0.6]],
    [[5, 5], [6, 6]], [[-1, 0], [1, 0]], [[-1, -1], [1, 1]], [[1, 1], [1, 1]],
    [[0, 0], [0, 0]], [[-20, 0], [20, 0]], [[-20, 20], [20, -20]], [[2, 1], [2, 5]],
]
FIXED_POLYLINES = [
    [[0, 1], [3, 0], [0, -1]], [[-3, 0], [3, 0], [3, 3], [-3, 3]],
    [[0, 0], [0.5, 0.5]], [[0.2, 0.2]], [], [[9, 9], [10, 10], [11, 9]],
    [[-5, -5], [5, 5], [5, -5], [-5, 5]],
]
FIXED_POLYGONS = [
    [[0, 1], [3, 0], [0, -1]], [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]],
    [[-3, -3], [3, -3], [3, 3], [-3, 3]], [[9, 9], [10, 10], [11, 9]],
    [[0, 0], [1, 1]], [[0, 0]], [], [[-5, 0], [0, 5], [5, 0], [0, -5]],
    [[-1.5, -1.5], [2.5, -1.5], [0.5, 3.5]],
]
FIXED_BOXES = [
    [[0, 0], [0.5, 0.5]], [[-1, -1], [1, 1]], [[-2, -2], [2, 2]], [[5, 5], [6, 6]],
    [[1, 1], [2, 2]], [[-20, -20], [20, 20]], [[0.5, 0.5]], [],
]
POINTS_Q = [[0, 0], [3, 3], [0.5, 0.5], [-1, -1], [1, 1], [-1, 0], [5, 5], [2, 4], [4, 2]]


def shape_ops(shape_spec):
    ops = [["kind"], ["bbox"]]
    for b in FIXED_BOXES:
        ops += [["inside", b], ["outside", b]]
    for p in POINTS_Q:
        ops.append(["clip_point", p])
    for ln in FIXED_LINES:
        ops.append(["clip_line", *ln])
    for pl in FIXED_POLYLINES:
        ops.append(["clip_polyline", pl])
    for pg in FIXED_POLYGONS:
        ops.append(["clip_polygon", pg])
    return ops


for spec in SHAPES:
    case("shape", "shape", spec, shape_ops(spec))

# upstream 541, literally
case("upstream", "shape", ["rect", [[-1, -1], [1, 1]]], [
    ["clip_point", [3, 3]], ["clip_point", [0.5, 0.5]],
    ["clip_line", [-3, 0], [3, 0]],
])
case("upstream", "shape", ["rect", [[-2, -2], [2, 2]]], [
    ["clip_polygon", [[0, 1], [3, 0], [0, -1]]],
])

# randomized: shapes x random geometry (floats, so degenerate GH cases are avoided)
for _ in range(25):
    kind = rnd.choice(["rect", "convex", "concave", "inverted"])
    if kind == "rect":
        a, b = rpts(2, 5)
        spec = ["rect", [a, b]]
    elif kind == "convex":
        spec = ["convex", circle(rnd.randint(3, 12), rnd.uniform(1, 6), rf(2), rf(2), rnd.random() < 0.5)]
    elif kind == "concave":
        spec = ["concave", [[round(x * rnd.uniform(0.5, 1.5), 3), round(y * rnd.uniform(0.5, 1.5), 3)]
                            for x, y in circle(rnd.randint(5, 10), rnd.uniform(2, 5))]]
    else:
        spec = ["inverted", circle(rnd.randint(3, 8), rnd.uniform(1, 3), rf(1), rf(1)), [[-9, -9], [9, 9]]]
    ops = [["bbox"], ["kind"]]
    for _ in range(12):
        ops.append(["clip_line", rpts(1)[0], rpts(1)[0]])
        ops.append(["clip_point", rpts(1)[0]])
    for _ in range(8):
        ops.append(["clip_polyline", rpts(rnd.randint(2, 8))])
        ops.append(["clip_polygon", rpts(rnd.randint(3, 7))])
        ops.append(["inside", rpts(2, 6)])
        ops.append(["outside", rpts(2, 6)])
    case("shape", "shape", spec, ops)


# --------------------------------------------------------------- path cases
PATH_SPECS = [
    FIRST, F_PATH, P1, MULTI, CURVE3, CURVE4, THIRD, None,
    mkpath([0, 0], [["line", [1, 0]], ["line", [1, 1]], ["line", [0, 1]], ["line", [0, 0]]]),
    mkpath([0.2, 0.2], [["line", [0.8, 0.2]], ["line", [0.5, 0.8]]]),
    mkpath([-3, -3], [["line", [3, -3]], ["line", [3, 3]], ["line", [-3, 3]], ["line", [-3, -3]]]),
    mkpath([0, 0], [["move", [5, 5]], ["line", [6, 5]]]),
    mkpath([0, 0], [["line", [9, 9]], ["move", [0.2, 0.2]], ["c3", [0.8, 0.2], [0.5, 0.9]]]),
    mkpath([7, 7], []),
]
for spec in SHAPES[:12] + [CONVEX_HEX, CONCAVE_C, CONCAVE_STAR, INV_SQ, INV_STAR, *BEST[:5]]:
    ops = []
    for sag in (0.1, 0.01):
        ops.append(["clip_paths", PATH_SPECS, sag])
        ops.append(["clip_filled_paths", PATH_SPECS, sag])
    for p in PATH_SPECS:
        ops.append(["clip_paths", [p], 0.05])
        ops.append(["clip_filled_paths", [p], 0.05])
    case("paths", "shape", spec, ops)
for _ in range(25):
    spec = rnd.choice([RECT_FLOAT, CONVEX_CIRCLE, CONCAVE_STAR, INV_STAR, CONVEX_HEX, RECT4])
    ps = [rand_path(rnd.randint(1, 5), dim=2) for _ in range(rnd.randint(1, 4))]
    case("paths", "shape", spec, [["clip_paths", ps, 0.1], ["clip_filled_paths", ps, 0.1]])


# ------------------------------------------------------------------- portal
def portal_ops():
    ops = []
    for _ in range(rnd.randint(1, 4)):
        ops.append(["push", rnd.choice(SHAPES[:8] + [CONVEX_HEX, CONVEX_TRI, CONCAVE_C, INV_SQ, CONCAVE_STAR]),
                    rnd.choice([None, mat16("translate"), mat16("scale_translate"), mat16("rot"), mat16("ident")])])
    for _ in range(rnd.randint(1, 6)):
        r = rnd.random()
        if r < 0.2:
            ops.append(["clip_point", rpts(1, 6)[0]])
        elif r < 0.4:
            ops.append(["clip_line", rpts(1, 6)[0], rpts(1, 6)[0]])
        elif r < 0.55:
            ops.append(["clip_polyline", rpts(rnd.randint(2, 6), 6)])
        elif r < 0.7:
            ops.append(["clip_polygon", rpts(rnd.randint(3, 6), 4)])
        elif r < 0.8:
            ops.append(["transform_matrix", mat16(rnd.choice(["translate", "rot", "rand", "ident"]))])
        elif r < 0.9:
            ops.append(["clip_paths", [rand_path(3, dim=2), rand_path(2, dim=2)], 0.1])
        else:
            ops.append(["pop"])
        ops.append(["depth"])
    return ops


T = mat16("translate")
ST = mat16("scale_translate")
ROT = mat16("rot")
case("portal", "portal", [["active"], ["depth"], ["pop"], ["depth"],
                          ["clip_point", [1, 1]], ["clip_line", [0, 0], [1, 1]],
                          ["clip_polyline", [[0, 0], [1, 1]]], ["clip_polygon", [[0, 0], [1, 1], [0, 1]]],
                          ["clip_paths", [FIRST], 0.1], ["clip_filled_paths", [FIRST], 0.1],
                          ["transform_matrix", T]])
case("portal", "portal", [
    ["push", RECT2, None], ["active"], ["depth"],
    ["clip_point", [0.5, 0.5]], ["clip_point", [3, 3]],
    ["clip_line", [-3, 0], [3, 0]], ["clip_line", [5, 5], [6, 6]],
    ["clip_polyline", [[0, 0], [0.5, 0.5], [0.7, 0.2]]], ["clip_polyline", [[0, 0], [5, 5]]],
    ["clip_polygon", [[0, 1], [3, 0], [0, -1]]], ["clip_polygon", [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5]]],
    ["transform_matrix", T], ["pop"], ["active"], ["pop"],
])
case("portal", "portal", [
    ["push", RECT_FLOAT, T], ["push", CONVEX_HEX, ST],
    ["clip_point", [0, 0]], ["clip_point", [-1.2, 0.3]],
    ["clip_line", [-6, 0.1], [6, 0.3]], ["clip_polyline", [[-4, 0], [0, 0], [4, 1]]],
    ["clip_polygon", [[-1, -1], [1, -1], [1, 1], [-1, 1]]], ["transform_matrix", ROT],
])
case("portal", "portal", [["push", RECT2, mat16("rand")[:15]], ["depth"],
                          ["push", RECT2, None], ["depth"]])
case("portal", "portal", [["push", RECT_EMPTY, None], ["depth"], ["push", INV_NO_BOUNDS, T],
                          ["depth"], ["push", RECT_ZERO, None], ["clip_point", [1, 1]],
                          ["clip_polyline", [[0, 0], [2, 2]]], ["clip_polygon", [[0, 0], [2, 0], [1, 2]]],
                          ["clip_line", [0, 0], [2, 2]], ["clip_paths", [FIRST], 0.1]])
for _ in range(120):
    case("portal", "portal", portal_ops())


# ----------------------------------------------------------------- oracle
def pts_list(p):
    return p.to_list()


def shape_op(s, op):
    name = op[0]
    if name == "kind":
        return type(s).__name__
    if name == "bbox":
        return bbox_out(s.bbox())
    if name == "inside":
        return bool(s.is_completely_inside(BoundingBox2d(vecs(op[1]))))
    if name == "outside":
        return bool(s.is_completely_outside(BoundingBox2d(vecs(op[1]))))
    if name == "clip_point":
        r = s.clip_point(Vec2(*op[1]))
        return None if r is None else v2(r)
    if name == "clip_line":
        return [[v2(a), v2(b)] for a, b in s.clip_line(Vec2(*op[1]), Vec2(*op[2]))]
    if name == "clip_polyline":
        return [pts_list(p) for p in s.clip_polyline(NumpyPoints2d(vecs(op[1])))]
    if name == "clip_polygon":
        return [pts_list(p) for p in s.clip_polygon(NumpyPoints2d(vecs(op[1])))]
    if name == "clip_paths":
        return [path_state(p) for p in s.clip_paths([build_path(x) for x in op[1]], op[2])]
    if name == "clip_filled_paths":
        return [path_state(p) for p in s.clip_filled_paths([build_path(x) for x in op[1]], op[2])]
    raise AssertionError(name)


def portal_op(portal, op):
    name = op[0]
    if name == "push":
        shape = make_shape(op[1])
        portal.push(shape, None if op[2] is None else Matrix44(op[2]))
        return None
    if name == "pop":
        portal.pop()
        return None
    if name == "active":
        return bool(portal.is_active)
    if name == "depth":
        return portal.stack_depth
    if name == "clip_point":
        r = portal.clip_point(Vec2(*op[1]))
        return None if r is None else v2(r)
    if name == "clip_line":
        return [[v2(a), v2(b)] for a, b in portal.clip_line(Vec2(*op[1]), Vec2(*op[2]))]
    if name in ("clip_polyline", "clip_polygon"):
        pts = NumpyPoints2d(vecs(op[1]))
        res = getattr(portal, name)(pts)
        return [[pts_list(p) for p in res], pts_list(pts)]
    if name == "clip_paths":
        return [path_state(p) for p in portal.clip_paths([build_path(x) for x in op[1]], op[2])]
    if name == "clip_filled_paths":
        return [path_state(p) for p in portal.clip_filled_paths([build_path(x) for x in op[1]], op[2])]
    if name == "transform_matrix":
        return list(portal.transform_matrix(Matrix44(op[1])))
    raise AssertionError(name)


def run_ops(fn, obj, ops):
    out = []
    for op in ops:
        try:
            out.append(fn(obj, op))
        except Exception as e:  # noqa: BLE001 - oracle error name crosses the bridge
            out.append({"error": type(e).__name__})
    return out


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    if fn == "shape":
        try:
            shape = make_shape(a[0])
        except Exception as e:  # noqa: BLE001
            return {"error": type(e).__name__}
        return run_ops(shape_op, shape, a[1])
    if fn == "portal":
        return run_ops(portal_op, ClippingPortal(), a[0])
    raise AssertionError(fn)


@pytest.mark.parametrize("group", list(GROUPS))
def test_clipping_portal_parity(group, tmp_path):
    assert GROUPS[group], group
    assert_parity(GROUPS[group], python_expected, tmp_path, PKG, BIN)


def test_oracle_exercises_errors_and_clipping():
    """Guard against vacuous cases: errors and non-empty clip results really occur."""
    errors: set[str] = set()
    nonempty = 0
    for cases in GROUPS.values():
        for c in cases:
            res = python_expected(c)
            items = res if isinstance(res, list) else [res]
            for r in items:
                if isinstance(r, dict) and "error" in r:
                    errors.add(r["error"])
                elif r:
                    nonempty += 1
    assert {"ValueError", "IndexError", "AssertionError"} <= errors, errors
    assert nonempty > 1000
