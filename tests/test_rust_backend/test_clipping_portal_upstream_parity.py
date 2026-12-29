# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: clipping_portal upstream (5e3dc6c95) shapes and math clippers against Rust."""

from __future__ import annotations

import math
import random

import pytest

from ezdxf.acc import USE_C_EXT
from ezdxf.math import BoundingBox2d, Matrix44, Vec2
from ezdxf.math.clipping import ClippingRect2d, InvertedClippingPolygon2d
from ezdxf.npshapes import NumpyPoints2d
from ezdxf.path import Path
from ezdxf.tools import clipping_portal as cp
from ezdxf.tools.clipping_portal import (
    ClippingPortal,
    ClippingRect,
    ConcaveClippingPolygon,
    ConvexClippingPolygon,
    InvertedClippingPolygon,
    find_best_clipping_shape,
    make_inverted_clipping_shape,
)

from ._bridge import assert_parity

pytestmark = pytest.mark.skipif(not USE_C_EXT, reason="oracle numerics require the C extension")

PKG, BIN = "dxf-shapes", "shapes_runner"
CASES: list[dict] = []
rnd = random.Random(20260329)


def tok(x):
    if isinstance(x, str):
        return x
    if isinstance(x, (int,)) and not isinstance(x, bool):
        return int(x)
    if isinstance(x, float):
        if math.isnan(x):
            return "nan"
        if math.isinf(x):
            return "inf" if x > 0 else "-inf"
    return x


def vt(p):
    return [tok(float(p[0])), tok(float(p[1]))]


def vts(pts):
    return [vt(p) for p in pts]


def num(x):
    if x == "nan":
        return float("nan")
    if x == "inf":
        return float("inf")
    if x == "-inf":
        return float("-inf")
    return x


def nvec(p):
    return [num(p[0]), num(p[1])]


def npts(pts):
    return [nvec(p) for p in pts]


def case(shape, fn, **kw):
    c = {"id": f"{shape}:{fn}:{len(CASES)}", "shape": shape, "fn": fn}
    c.update(kw)
    CASES.append(c)


def rect_spec(v):
    return ["rect", vts(v)]

def convex_spec(v):
    return ["convex", vts(v)]

def concave_spec(v):
    return ["concave", vts(v)]

def inv_spec(v, outer):
    return ["inverted", vts(v), vts(outer)]


def rf(scale=8.0):
    return round(rnd.uniform(-scale, scale), 6)


def rpts(n, scale=8.0):
    return [[rf(scale), rf(scale)] for _ in range(n)]


def circle(n, r=3.0, cx=0.0, cy=0.0, ccw=True):
    pts = [[cx + r * math.cos(math.tau * i / n), cy + r * math.sin(math.tau * i / n)] for i in range(n)]
    return pts if ccw else pts[::-1]


def jitter(pts, e=1e-9):
    return [[p[0] + rnd.uniform(-e, e), p[1] + rnd.uniform(-e, e)] for p in pts]


# --- shape specs
RECTS = [
    rect_spec([[-1, -1], [1, 1]]),
    rect_spec([[0, 0], [4, 0], [4, 3], [0, 3]]),
    rect_spec([[0, 0], [4, 0], [4, 3], [0, 3], [0, 0]]),
    rect_spec([[0, 3], [4, 3], [4, 0], [0, 0]]),
    rect_spec([[-2.5, -1.25], [3.75, 4.5]]),
    rect_spec([[1, 1], [1, 1]]),
    rect_spec([[0, 0], [5, 0]]),
    rect_spec([[0, 0], [1e-5, 1e-5]]),
    rect_spec([]),
    rect_spec([[2, 2]]),
]
CONVEXS = [
    convex_spec([[0, 0], [6, 0], [3, 5]]),
    convex_spec([[0, 0], [3, 5], [6, 0]]),
    convex_spec(circle(6, 4)),
    convex_spec(circle(24, 5, 1, -1)),
    convex_spec(circle(5, 4) + [circle(5, 4)[0]]),
    convex_spec([[0, 0], [1, 1]]),
    convex_spec([]),
    convex_spec([[0, 0], [1, 1], [2, 2]]),
    convex_spec(circle(8, 2.5, 0.2, -0.3, ccw=False)),
]
CONCAVES = [
    concave_spec([[1, 1], [5, 1], [5, 3], [3, 3], [3, 5], [5, 5], [5, 7], [1, 7]]),
    concave_spec([[1, 1], [5, 1], [5, 3], [3, 3], [3, 5], [5, 5], [5, 7], [1, 7]][::-1]),
    concave_spec([[1, 1], [5, 1], [5, 3], [3, 3], [3, 5], [5, 5], [5, 7], [1, 7]] + [[1, 1]]),
    concave_spec([[3 * (1 if i % 2 == 0 else 0.45) * math.cos(math.tau*i/10), 3 * (1 if i % 2 == 0 else 0.45) * math.sin(math.tau*i/10)] for i in range(10)]),
    concave_spec([[0, 0], [1, 1]]),
    concave_spec([[0,0],[4,0],[4,4],[2,4],[2,1],[0,1]]),
]
OUTER = [[-10, -10], [10, 10]]
INVERS = [
    inv_spec([[-1, -1], [1, -1], [1, 1], [-1, 1]], OUTER),
    inv_spec([[-1, -1], [1, -1], [1, 1], [-1, 1], [-1, -1]], OUTER),
    inv_spec([[-2, -1], [3, -1], [0.5, 4]], [[-8, -8], [9, 9]]),
    inv_spec([[0, 0], [1, 1]], OUTER),
    inv_spec([[0, 0], [1, 1], [2, 0]], OUTER),
]

SHAPE_GROUPS = [("rect", RECTS), ("convex", CONVEXS), ("concave", CONCAVES), ("inverted", INVERS)]

LINES = [
    ([ -3,0],[3,0]), ([0,-3],[0,3]), ([-3,-3],[3,3]), ([5,5],[6,6]), ([0,0],[0,0]), ([1,1],[1,1]),
    ([ -20,0],[20,0]), ([2,1],[2,5]), ([-1,-1],[1,1]), ([-1,0],[1,0]), ([0.5,0.5],[0.6,0.6]),
]
POLYLINES = [
    [[0,1],[3,0],[0,-1]], [[-3,0],[3,0],[3,3],[-3,3]], [[0,0],[0.5,0.5]], [[0.2,0.2]], [],
    [[9,9],[10,10],[11,9]], [[-5,-5],[5,5],[5,-5],[-5,5]], [[0,0],[1,0],[1,1],[0,1],[0,0]],
]
POLYGONS = [
    [[0,1],[3,0],[0,-1]], [[-0.5,-0.5],[0.5,-0.5],[0.5,0.5],[-0.5,0.5]], [[-3,-3],[3,-3],[3,3],[-3,3]],
    [[9,9],[10,10],[11,9]], [[0,0],[1,1]], [[0,0]], [], [[-5,0],[0,5],[5,0],[0,-5]], [[-1.5,-1.5],[2.5,-1.5],[0.5,3.5]],
]
BOXES = [[[0,0],[0.5,0.5]], [[-1,-1],[1,1]], [[-2,-2],[2,2]], [[5,5],[6,6]], [[1,1],[2,2]], [[-20,-20],[20,20]], [[0.5,0.5]], []]
POINTS = [[0,0],[3,3],[0.5,0.5],[-1,-1],[1,1],[-1,0],[5,5],[2,4],[4,2],[1e6,1e6],[-1e-6,1e-6]]

# path helpers
def mkpath(start, cmds):
    p = Path(Vec2(*start))
    ops = []
    for cmd in cmds:
        t = cmd[0]
        if t == "line":
            p.line_to(Vec2(*cmd[1])); ops.append(["line", cmd[1]])
        elif t == "move":
            p.move_to(Vec2(*cmd[1])); ops.append(["move", cmd[1]])
        elif t == "curve3":
            p.curve3_to(Vec2(*cmd[1]), Vec2(*cmd[2])); ops.append(["c3", cmd[1], cmd[2]])
        elif t == "curve4":
            p.curve4_to(Vec2(*cmd[1]), Vec2(*cmd[2]), Vec2(*cmd[3])); ops.append(["c4", cmd[1], cmd[2], cmd[3]])
        else:
            raise AssertionError(t)
    return {
        "s0": list(start), "ops": ops, "start": vt(p.start),
        "cv": [vt(v) for v in p.control_vertices()],
        "codes": [int(c) for c in p.command_codes()],
    }

def line_to(p): return ["line", list(p)]
def move_to(p): return ["move", list(p)]
def curve3_to(p,c): return ["curve3", list(p), list(c)]
def curve4_to(p,c1,c2): return ["curve4", list(p), list(c1), list(c2)]

PATHS = [
    mkpath([0,0],[line_to([4,0])]),
    mkpath([1,2],[line_to([2,4]), line_to([3,2]), line_to([1,2])]),
    mkpath([0,0],[line_to([2,0]), curve4_to([4,0],[2.5,1.5],[3.5,1.5])]),
    mkpath([0,0],[line_to([1,1]), move_to([2,2]), line_to([3,3])]),
    mkpath([0,0],[curve3_to([1,1],[0.5,2])]),
    mkpath([0,0],[curve4_to([1,1],[0.2,0.8],[0.8,0.2])]),
    mkpath([-5,-5],[line_to([5,-5]), line_to([5,5]), line_to([-5,5]), line_to([-5,-5])]),
]

def make_shape_obj(spec):
    kind = spec[0]
    pts = [Vec2(*nvec(p)) for p in spec[1]]
    if kind == "rect":
        return ClippingRect(pts)
    if kind == "convex":
        return ConvexClippingPolygon(pts)
    if kind == "concave":
        return ConcaveClippingPolygon(pts)
    if kind == "inverted":
        outer = BoundingBox2d([Vec2(*nvec(p)) for p in spec[2]])
        return InvertedClippingPolygon(pts, outer)
    raise AssertionError(kind)

def shape_call_py(shape, fn, c):
    try:
        if shape in ("rect","convex","concave","inverted"):
            s = make_shape_obj(c["spec"])
            if fn == "clip_point":
                r = s.clip_point(Vec2(*nvec(c["point"])))
                return None if r is None else vt(r)
            if fn == "clip_line":
                r = s.clip_line(Vec2(*nvec(c["a"])), Vec2(*nvec(c["b"])))
                return [[vt(a), vt(b)] for a,b in r]
            if fn == "clip_polyline":
                inp = NumpyPoints2d([Vec2(*nvec(p)) for p in c["points"]])
                r = s.clip_polyline(inp)
                return [vts(list(part.vertices())) for part in r], vts(list(inp.vertices()))
            if fn == "clip_polygon":
                inp = NumpyPoints2d([Vec2(*nvec(p)) for p in c["points"]])
                r = s.clip_polygon(inp)
                return [vts(list(part.vertices())) for part in r], vts(list(inp.vertices()))
            if fn == "clip_paths":
                paths = [build_path(p) for p in c["paths"]]
                r = list(s.clip_paths(paths, float(num(c["max_sagitta"]))))
                return [path_state(p) for p in r]
            if fn == "clip_filled_paths":
                paths = [build_path(p) for p in c["paths"]]
                r = list(s.clip_filled_paths(paths, float(num(c["max_sagitta"]))))
                return [path_state(p) for p in r]
            if fn == "is_completely_inside":
                return s.is_completely_inside(BoundingBox2d([Vec2(*nvec(p)) for p in c["box"]]))
            if fn == "is_completely_outside":
                return s.is_completely_outside(BoundingBox2d([Vec2(*nvec(p)) for p in c["box"]]))
            raise AssertionError(fn)
        if shape == "best":
            s = find_best_clipping_shape([Vec2(*nvec(p)) for p in c["points"]])
            bb = s.bbox()
            return {"kind": type(s).__name__, "bbox": [bool(bb.has_data), vt(bb.extmin), vt(bb.extmax), vt(bb.size)] if bb.has_data else [False]}
        if shape == "portal":
            p = ClippingPortal()
            for spec, m in c["stages"]:
                s = make_shape_obj(spec)
                mm = None if m is None else Matrix44(m)
                p.push(s, mm)
            if fn == "clip_point":
                r = p.clip_point(Vec2(*nvec(c["point"])))
                return None if r is None else vt(r)
            if fn == "clip_line":
                r = p.clip_line(Vec2(*nvec(c["a"])), Vec2(*nvec(c["b"])))
                return [[vt(a), vt(b)] for a,b in r]
            if fn == "clip_polyline":
                inp = NumpyPoints2d([Vec2(*nvec(p)) for p in c["points"]])
                r = p.clip_polyline(inp)
                return [vts(list(part.vertices())) for part in r], vts(list(inp.vertices()))
            if fn == "clip_polygon":
                inp = NumpyPoints2d([Vec2(*nvec(p)) for p in c["points"]])
                r = p.clip_polygon(inp)
                return [vts(list(part.vertices())) for part in r], vts(list(inp.vertices()))
            if fn == "clip_paths":
                paths = [build_path(p) for p in c["paths"]]
                r = p.clip_paths(paths, float(num(c["max_sagitta"])))
                return [path_state(p) for p in r]
            if fn == "clip_filled_paths":
                paths = [build_path(p) for p in c["paths"]]
                r = p.clip_filled_paths(paths, float(num(c["max_sagitta"])))
                return [path_state(p) for p in r]
            raise AssertionError(fn)
        if shape == "rect2d":
            try:
                r = ClippingRect2d(Vec2(*nvec(c["min"])), Vec2(*nvec(c["max"])), float(num(c["abs_tol"])))
            except Exception as e:
                return {"error": type(e).__name__}
            if fn == "new":
                return {"ok": True, "bbox": [vt(r._bbox.extmin), vt(r._bbox.extmax)]}
            if fn == "is_inside":
                try:
                    return r.is_inside(Vec2(*nvec(c["point"])))
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_line":
                try:
                    return [[vt(a), vt(b)] for a,b in r.clip_line(Vec2(*nvec(c["a"])), Vec2(*nvec(c["b"])))]
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_polyline":
                try:
                    return [vts(part) for part in r.clip_polyline([Vec2(*nvec(p)) for p in c["points"]])]
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_polygon":
                try:
                    return [vts(part) for part in r.clip_polygon([Vec2(*nvec(p)) for p in c["points"]])]
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "has_intersection":
                return r.has_intersection(BoundingBox2d([Vec2(*nvec(p)) for p in c["box"]]))
            raise AssertionError(fn)
        if shape == "inverted2d":
            try:
                r = InvertedClippingPolygon2d([Vec2(*nvec(p)) for p in c["points"]], BoundingBox2d([Vec2(*nvec(p)) for p in c["outer"]]), float(num(c["abs_tol"])))
            except Exception as e:
                return {"error": type(e).__name__}
            if fn == "new":
                return {"ok": True}
            if fn == "is_inside":
                try:
                    return r.is_inside(Vec2(*nvec(c["point"])))
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_line":
                try:
                    return [[vt(a), vt(b)] for a,b in r.clip_line(Vec2(*nvec(c["a"])), Vec2(*nvec(c["b"])))]
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_polyline":
                try:
                    return [vts(part) for part in r.clip_polyline([Vec2(*nvec(p)) for p in c["points"]])]
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_polygon":
                try:
                    return [vts(part) for part in r.clip_polygon([Vec2(*nvec(p)) for p in c["points"]])]
                except Exception as e:
                    return {"error": type(e).__name__}
            raise AssertionError(fn)
        raise AssertionError(shape)
    except Exception as e:
        return {"error": type(e).__name__}


def build_path(spec):
    p = Path(tuple(spec["s0"]))
    for op in spec["ops"]:
        if op[0] == "line":
            p.line_to(op[1])
        elif op[0] == "move":
            p.move_to(op[1])
        elif op[0] == "c3":
            p.curve3_to(op[1], op[2])
        elif op[0] == "c4":
            p.curve4_to(op[1], op[2], op[3])
        else:
            raise AssertionError(op[0])
    return p


def path_state(p):
    return [[[vt(v) for v in sub.control_vertices()], list(sub.command_codes())] for sub in p.sub_paths()]


# generate cases
for shape, specs in SHAPE_GROUPS:
    for spec in specs:
        for pt in POINTS[:12]:
            case(shape, "clip_point", spec=spec, point=vt(pt))
        for a,b in LINES:
            case(shape, "clip_line", spec=spec, a=vt(a), b=vt(b))
        for pl in POLYLINES:
            case(shape, "clip_polyline", spec=spec, points=vts(pl))
        for pg in POLYGONS:
            case(shape, "clip_polygon", spec=spec, points=vts(pg))
        for box in BOXES[:6]:
            case(shape, "is_completely_inside", spec=spec, box=vts(box) if len(box)==2 else [vt(box[0]), vt(box[0])] if len(box)==1 else [vt([0,0]),vt([0,0])])
        for box in BOXES[2:8]:
            case(shape, "is_completely_outside", spec=spec, box=vts(box) if len(box)==2 else [vt(box[0]), vt(box[0])] if len(box)==1 else [vt([0,0]),vt([0,0])])
        for paths, sag in [([PATHS[0], PATHS[1]], 0.1), ([PATHS[2], PATHS[6]], 0.05), ([PATHS[3]], 0.0)]:
            case(shape, "clip_paths", spec=spec, paths=paths, max_sagitta=tok(sag))
            case(shape, "clip_filled_paths", spec=spec, paths=paths, max_sagitta=tok(sag))

# extra random cases to reach counts
for shape, specs in SHAPE_GROUPS:
    for _ in range(30):
        spec = rnd.choice(specs)
        a,b = rpts(1,6)[0], rpts(1,6)[0]
        case(shape, "clip_line", spec=spec, a=vt(a), b=vt(b))
        case(shape, "clip_point", spec=spec, point=vt(rpts(1,6)[0]))
        case(shape, "clip_polyline", spec=spec, points=vts(rpts(rnd.randint(2,8),6)))
        case(shape, "clip_polygon", spec=spec, points=vts(rpts(rnd.randint(3,9),6)))
        box = [rpts(1,6)[0], rpts(1,6)[0]]
        case(shape, "is_completely_inside", spec=spec, box=vts(box))
        case(shape, "is_completely_outside", spec=spec, box=vts(box))
        case(shape, "clip_paths", spec=spec, paths=[mkpath(rpts(1,4)[0],[line_to(rpts(1,4)[0]), line_to(rpts(1,4)[0]), line_to(rpts(1,4)[0])])], max_sagitta=tok(rnd.choice([0.0,0.01,0.1,1.0])))
        case(shape, "clip_filled_paths", spec=spec, paths=[mkpath(rpts(1,4)[0],[line_to(rpts(1,4)[0]), line_to(rpts(1,4)[0]), line_to(rpts(1,4)[0])])], max_sagitta=tok(rnd.choice([0.0,0.01,0.1,1.0])))

# best
for pts in [ [[0,0],[4,0],[4,3],[0,3]], [[0,0],[4,0],[4,3],[0,3],[0,0]], [[0,3],[4,3],[4,0],[0,0]], [[0,0],[4,1],[3,5],[-1,4]], [[0,0],[6,0],[3,5]], [[1,1],[5,1],[5,3],[3,3],[3,5],[5,5],[5,7],[1,7]], circle(6,3), circle(5,2,ccw=False), [[0,0],[1,1]], [[0,0]], [], [[0,0],[4,0],[4,0],[0,3]], [[0,0],[4,0],[4,3],[0,3.0000000001]] ]:
    case("best", "find_best_clipping_shape", points=vts(pts))
for _ in range(40):
    n = rnd.randint(3,8)
    pts = circle(n, rnd.uniform(1,5), rf(1), rf(1), rnd.random()<0.5)
    if rnd.random() < 0.2:
        pts = [[0,0],[2,0],[2,1],[0,1]]
    if rnd.random() < 0.1:
        pts = rpts(2,3)
    case("best", "find_best_clipping_shape", points=vts(pts))

# portal
def portal_stages():
    return [
        ([rect_spec([[-5,-5],[5,5]]), None]),
        ([convex_spec(circle(6,6)), None]),
        ([concave_spec([[1,1],[5,1],[5,3],[3,3],[3,5],[5,5],[5,7],[1,7]]), None]),
    ]

STAGES_LIST = [
    [[rect_spec([[-2,-2],[2,2]]), None]],
    [[convex_spec(circle(6,4)), None]],
    [[concave_spec([[1,1],[5,1],[5,3],[3,3],[3,5],[5,5],[5,7],[1,7]]), None]],
    [[rect_spec([[-2,-2],[2,2]]), None], [convex_spec(circle(6,3)), None]],
    [[rect_spec([[-5,-5],[5,5]]), [1,0,0,0, 0,1,0,0, 0,0,1,0, 1,2,0,1]]],
    [[inv_spec([[-1,-1],[1,-1],[1,1],[-1,1]], [[-6,-6],[6,6]]), None]],
]

for stages in STAGES_LIST:
    for pt in POINTS[:6]:
        case("portal", "clip_point", stages=stages, point=vt(pt))
    for a,b in LINES[:8]:
        case("portal", "clip_line", stages=stages, a=vt(a), b=vt(b))
    for pl in POLYLINES[:6]:
        case("portal", "clip_polyline", stages=stages, points=vts(pl))
    for pg in POLYGONS[:6]:
        case("portal", "clip_polygon", stages=stages, points=vts(pg))
    for paths, sag in [([PATHS[0]],0.1), ([PATHS[2]],0.0)]:
        case("portal", "clip_paths", stages=stages, paths=paths, max_sagitta=tok(sag))
        case("portal", "clip_filled_paths", stages=stages, paths=paths, max_sagitta=tok(sag))

# rect2d / inverted2d
RECT2D_CASES = [
    ([-1,-1],[1,1],0.0), ([-1,-1],[1,1],1e-6), ([0,0],[0,0],0.0), ([0,0],[5,0],0.0), ([0,0],[5,0],1e-6),
    ([1,1],[-1,-1],0.0), ([0,0],[1e6,1e6],0.0), ([-1e-6,-1e-6],[1e-6,1e-6],0.0),
]
BAD_TOLS = ["nan", "inf", -1.0]
for (mn,mx,tol) in RECT2D_CASES:
    case("rect2d","new", min=vt(mn), max=vt(mx), abs_tol=tok(tol))
    case("rect2d","is_inside", min=vt(mn), max=vt(mx), abs_tol=tok(tol), point=vt([0,0]))
    case("rect2d","is_inside", min=vt(mn), max=vt(mx), abs_tol=tok(tol), point=vt([mn[0],mn[1]]))
    case("rect2d","clip_line", min=vt(mn), max=vt(mx), abs_tol=tok(tol), a=vt([-2,0]), b=vt([2,0]))
    case("rect2d","clip_polyline", min=vt(mn), max=vt(mx), abs_tol=tok(tol), points=vts([[-2,0],[0,0],[2,0]]))
    case("rect2d","clip_polygon", min=vt(mn), max=vt(mx), abs_tol=tok(tol), points=vts([[-2,-2],[2,-2],[2,2],[-2,2]]))
    case("rect2d","has_intersection", min=vt(mn), max=vt(mx), abs_tol=tok(tol), box=vts([[-0.5,-0.5],[0.5,0.5]]))
for tol in BAD_TOLS:
    case("rect2d","new", min=vt([0,0]), max=vt([1,1]), abs_tol=tok(tol))
    case("rect2d","is_inside", min=vt([0,0]), max=vt([1,1]), abs_tol=tok(tol), point=vt([0,0]))
    case("rect2d","clip_line", min=vt([0,0]), max=vt([1,1]), abs_tol=tok(tol), a=vt([0,0]), b=vt([1,1]))
    case("rect2d","clip_polyline", min=vt([0,0]), max=vt([1,1]), abs_tol=tok(tol), points=vts([[0,0],[1,1]]))
    case("rect2d","clip_polygon", min=vt([0,0]), max=vt([1,1]), abs_tol=tok(tol), points=vts([[0,0],[1,0],[0,1]]))
    case("rect2d","has_intersection", min=vt([0,0]), max=vt([1,1]), abs_tol=tok(tol), box=vts([[0,0],[1,1]]))

# more rect2d to reach 20 per fn
for i in range(15):
    mn = [rf(2), rf(2)]; mx = [mn[0]+abs(rf(3))+0.1, mn[1]+abs(rf(3))+0.1]; tol = rnd.choice([0.0,1e-6,1e-9])
    case("rect2d","new", min=vt(mn), max=vt(mx), abs_tol=tok(tol))
    case("rect2d","is_inside", min=vt(mn), max=vt(mx), abs_tol=tok(tol), point=vt(rpts(1,4)[0]))
    case("rect2d","clip_line", min=vt(mn), max=vt(mx), abs_tol=tok(tol), a=vt(rpts(1,4)[0]), b=vt(rpts(1,4)[0]))
    case("rect2d","clip_polyline", min=vt(mn), max=vt(mx), abs_tol=tok(tol), points=vts(rpts(rnd.randint(2,6),4)))
    case("rect2d","clip_polygon", min=vt(mn), max=vt(mx), abs_tol=tok(tol), points=vts(rpts(rnd.randint(3,7),4)))
    case("rect2d","has_intersection", min=vt(mn), max=vt(mx), abs_tol=tok(tol), box=vts([rpts(1,4)[0], rpts(1,4)[0]]))

# inverted2d
INV2D_CASES = [
    ([[-1,-1],[1,-1],[1,1],[-1,1]], [[-5,-5],[5,5]], 0.0),
    ([[-1,-1],[1,-1],[1,1],[-1,1]], [[-5,-5],[5,5]], 1e-6),
    ([[-2,-1],[3,-1],[0.5,4]], [[-8,-8],[9,9]], 0.0),
    ([[-1,-1],[1,-1],[1,1],[-1,1]], [[-10,-10],[10,10]], 0.0),
]
for pts, outer, tol in INV2D_CASES:
    case("inverted2d","new", points=vts(pts), outer=vts(outer), abs_tol=tok(tol))
    case("inverted2d","is_inside", points=vts(pts), outer=vts(outer), abs_tol=tok(tol), point=vt([0,0]))
    case("inverted2d","is_inside", points=vts(pts), outer=vts(outer), abs_tol=tok(tol), point=vt([8,8]))
    case("inverted2d","clip_line", points=vts(pts), outer=vts(outer), abs_tol=tok(tol), a=vt([-3,0]), b=vt([3,0]))
    case("inverted2d","clip_polyline", points=vts(pts), outer=vts(outer), abs_tol=tok(tol), polyline=vts([[-3,0],[0,0],[3,0]]))
    case("inverted2d","clip_polygon", points=vts(pts), outer=vts(outer), abs_tol=tok(tol), polygon=vts([[-3,-3],[3,-3],[3,3],[-3,3]]))

# more inverted2d
for i in range(20):
    pts = circle(4, rnd.uniform(0.5,3), 0, 0)
    outer = [[-9,-9],[9,9]]
    tol = rnd.choice([0.0,1e-6])
    case("inverted2d","new", points=vts(pts), outer=vts(outer), abs_tol=tok(tol))
    case("inverted2d","is_inside", points=vts(pts), outer=vts(outer), abs_tol=tok(tol), point=vt(rpts(1,8)[0]))
    case("inverted2d","clip_line", points=vts(pts), outer=vts(outer), abs_tol=tok(tol), a=vt(rpts(1,8)[0]), b=vt(rpts(1,8)[0]))
    case("inverted2d","clip_polyline", points=vts(pts), outer=vts(outer), abs_tol=tok(tol), polyline=vts(rpts(rnd.randint(2,6),8)))
    case("inverted2d","clip_polygon", points=vts(pts), outer=vts(outer), abs_tol=tok(tol), polygon=vts(rpts(rnd.randint(3,7),8)))

# bad inverted2d for error cases
for tol in ["nan","inf",-1.0]:
    case("inverted2d","new", points=vts([[-1,-1],[1,-1],[1,1],[-1,1]]), outer=vts([[-5,-5],[5,5]]), abs_tol=tok(tol))
    case("inverted2d","is_inside", points=vts([[-1,-1],[1,-1],[1,1],[-1,1]]), outer=vts([[-5,-5],[5,5]]), abs_tol=tok(tol), point=vt([0,0]))
    case("inverted2d","clip_line", points=vts([[-1,-1],[1,-1],[1,1],[-1,1]]), outer=vts([[-5,-5],[5,5]]), abs_tol=tok(tol), a=vt([0,0]), b=vt([1,1]))
    case("inverted2d","clip_polyline", points=vts([[-1,-1],[1,-1],[1,1],[-1,1]]), outer=vts([[-5,-5],[5,5]]), abs_tol=tok(tol), polyline=vts([[0,0],[1,1]]))
    case("inverted2d","clip_polygon", points=vts([[-1,-1],[1,-1],[1,1],[-1,1]]), outer=vts([[-5,-5],[5,5]]), abs_tol=tok(tol), polygon=vts([[0,0],[1,0],[0,1]]))

# degenerate inverted2d
case("inverted2d","new", points=vts([[0,0],[1,1]]), outer=vts([[-5,-5],[5,5]]), abs_tol=tok(0.0))
case("inverted2d","new", points=vts([]), outer=vts([[-5,-5],[5,5]]), abs_tol=tok(0.0))

# inf/nan points in shape cases for mincases
NANP = ["nan", 0.0]
INFP = ["inf", 1.0]
for shape, specs in SHAPE_GROUPS:
    spec = specs[0]
    case(shape,"clip_point", spec=spec, point=NANP)
    case(shape,"clip_point", spec=spec, point=INFP)
    case(shape,"clip_line", spec=spec, a=NANP, b=vt([1,1]))
    case(shape,"clip_line", spec=spec, a=vt([0,0]), b=INFP)
    case(shape,"clip_polyline", spec=spec, points=[NANP, vt([1,1])])
    case(shape,"clip_polygon", spec=spec, points=[vt([0,0]), NANP, vt([1,1])])
    case(shape,"is_completely_inside", spec=spec, box=[NANP, vt([1,1])])
    case(shape,"is_completely_outside", spec=spec, box=[INFP, vt([1,1])])

# more error cases
case("best","find_best_clipping_shape", points=[])
case("rect","clip_line", spec=rect_spec([]), a=vt([0,0]), b=vt([1,1]))
case("convex","clip_line", spec=convex_spec([]), a=vt([0,0]), b=vt([1,1]))

def expected(case):
    shape = case["shape"]
    fn = case["fn"]
    try:
        if shape in ("rect","convex","concave","inverted"):
            s = make_shape_obj(case["spec"])
            if fn == "clip_point":
                r = s.clip_point(Vec2(*nvec(case["point"])))
                return None if r is None else vt(r)
            if fn == "clip_line":
                r = s.clip_line(Vec2(*nvec(case["a"])), Vec2(*nvec(case["b"])))
                return [[vt(a), vt(b)] for a,b in r]
            if fn == "clip_polyline":
                inp = NumpyPoints2d([Vec2(*nvec(p)) for p in case["points"]])
                r = s.clip_polyline(inp)
                return [vts(list(part.vertices())) for part in r], vts(list(inp.vertices()))
            if fn == "clip_polygon":
                inp = NumpyPoints2d([Vec2(*nvec(p)) for p in case["points"]])
                r = s.clip_polygon(inp)
                return [vts(list(part.vertices())) for part in r], vts(list(inp.vertices()))
            if fn == "clip_paths":
                paths = [build_path(p) for p in case["paths"]]
                r = list(s.clip_paths(paths, float(num(case["max_sagitta"]))))
                return [path_state(p) for p in r]
            if fn == "clip_filled_paths":
                paths = [build_path(p) for p in case["paths"]]
                r = list(s.clip_filled_paths(paths, float(num(case["max_sagitta"]))))
                return [path_state(p) for p in r]
            if fn == "is_completely_inside":
                return s.is_completely_inside(BoundingBox2d([Vec2(*nvec(p)) for p in case["box"]]))
            if fn == "is_completely_outside":
                return s.is_completely_outside(BoundingBox2d([Vec2(*nvec(p)) for p in case["box"]]))
            raise AssertionError(fn)
        if shape == "best":
            s = find_best_clipping_shape([Vec2(*nvec(p)) for p in case["points"]])
            bb = s.bbox()
            if bb.has_data:
                return {"kind": type(s).__name__, "bbox": [True, vt(bb.extmin), vt(bb.extmax), vt(bb.size)]}
            return {"kind": type(s).__name__, "bbox": [False]}
        if shape == "portal":
            p = ClippingPortal()
            for spec, m in case["stages"]:
                s = make_shape_obj(spec)
                mm = None if m is None else Matrix44(m)
                p.push(s, mm)
            if fn == "clip_point":
                r = p.clip_point(Vec2(*nvec(case["point"])))
                return None if r is None else vt(r)
            if fn == "clip_line":
                r = p.clip_line(Vec2(*nvec(case["a"])), Vec2(*nvec(case["b"])))
                return [[vt(a), vt(b)] for a,b in r]
            if fn == "clip_polyline":
                inp = NumpyPoints2d([Vec2(*nvec(p)) for p in case["points"]])
                r = p.clip_polyline(inp)
                return [vts(list(part.vertices())) for part in r], vts(list(inp.vertices()))
            if fn == "clip_polygon":
                inp = NumpyPoints2d([Vec2(*nvec(p)) for p in case["points"]])
                r = p.clip_polygon(inp)
                return [vts(list(part.vertices())) for part in r], vts(list(inp.vertices()))
            if fn == "clip_paths":
                paths = [build_path(p) for p in case["paths"]]
                r = p.clip_paths(paths, float(num(case["max_sagitta"])))
                return [path_state(p) for p in r]
            if fn == "clip_filled_paths":
                paths = [build_path(p) for p in case["paths"]]
                r = p.clip_filled_paths(paths, float(num(case["max_sagitta"])))
                return [path_state(p) for p in r]
            raise AssertionError(fn)
        if shape == "rect2d":
            try:
                r = ClippingRect2d(Vec2(*nvec(case["min"])), Vec2(*nvec(case["max"])), float(num(case["abs_tol"])))
            except Exception as e:
                return {"error": type(e).__name__}
            if fn == "new":
                return {"ok": True, "bbox": [vt(r._bbox.extmin), vt(r._bbox.extmax)]}
            if fn == "is_inside":
                try:
                    return r.is_inside(Vec2(*nvec(case["point"])))
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_line":
                try:
                    return [[vt(a), vt(b)] for a,b in r.clip_line(Vec2(*nvec(case["a"])), Vec2(*nvec(case["b"])))]
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_polyline":
                try:
                    return [vts(part) for part in r.clip_polyline([Vec2(*nvec(p)) for p in case["points"]])]
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_polygon":
                try:
                    return [vts(part) for part in r.clip_polygon([Vec2(*nvec(p)) for p in case["points"]])]
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "has_intersection":
                try:
                    return r.has_intersection(BoundingBox2d([Vec2(*nvec(p)) for p in case["box"]]))
                except Exception as e:
                    return {"error": type(e).__name__}
            raise AssertionError(fn)
        if shape == "inverted2d":
            try:
                r = InvertedClippingPolygon2d([Vec2(*nvec(p)) for p in case["points"]], BoundingBox2d([Vec2(*nvec(p)) for p in case["outer"]]), float(num(case["abs_tol"])))
            except Exception as e:
                return {"error": type(e).__name__}
            if fn == "new":
                return {"ok": True}
            if fn == "is_inside":
                try:
                    return r.is_inside(Vec2(*nvec(case["point"])))
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_line":
                try:
                    return [[vt(a), vt(b)] for a,b in r.clip_line(Vec2(*nvec(case["a"])), Vec2(*nvec(case["b"])))]
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_polyline":
                try:
                    return [vts(part) for part in r.clip_polyline([Vec2(*nvec(p)) for p in case["polyline"]])]
                except Exception as e:
                    return {"error": type(e).__name__}
            if fn == "clip_polygon":
                try:
                    return [vts(part) for part in r.clip_polygon([Vec2(*nvec(p)) for p in case["polygon"]])]
                except Exception as e:
                    return {"error": type(e).__name__}
            raise AssertionError(fn)
        raise AssertionError(shape)
    except Exception as e:
        return {"error": type(e).__name__}


def test_clipping_portal_upstream_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)

