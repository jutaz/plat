# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream npshapes (5e3dc6c95) against Rust.

Covers NumpyPoints2d/3d, NumpyPath2d, single_paths, orient_paths, extend,
concatenate. Includes nan/inf in every kind of vertex, empty shapes, one-point
paths, multi-paths, closed/open paths, all curve kinds in one path, reversing,
orientation, transform_inplace with every matrix kind including a non-finite
matrix, and flattening validation. Compare exactly, without tolerances.
"""

from __future__ import annotations

import math
import random

import pytest

from ezdxf.acc import USE_C_EXT
from ezdxf.math import BoundingBox, BoundingBox2d, Matrix44, Vec2, Vec3
from ezdxf.npshapes import (
    EmptyShapeError,
    NumpyPath2d,
    NumpyPoints2d,
    NumpyPoints3d,
    single_paths,
    orient_paths,
)
from ezdxf.path import Path

from ._bridge import assert_parity

pytestmark = pytest.mark.skipif(
    not USE_C_EXT, reason="oracle numerics (transform/orientation) require the C extension"
)

PKG, BIN = "dxf-shapes", "shapes_runner"
CASES: list[dict] = []
rnd = random.Random(1234)


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def enc_tok(x: float):
    if math.isnan(x):
        return "nan"
    if math.isinf(x):
        return "inf" if x > 0 else "-inf"
    return float(x)


def vtok2(p):
    return [enc_tok(float(p[0])), enc_tok(float(p[1]))]


def vtok3(p):
    return [enc_tok(float(p[0])), enc_tok(float(p[1])), enc_tok(float(p[2]))]


def num(x):
    if x == "nan":
        return float("nan")
    if x == "inf":
        return float("inf")
    if x == "-inf":
        return float("-inf")
    return x


def nvec2(v):
    return [num(v[0]), num(v[1])]


def nvec3(v):
    return [num(v[0]), num(v[1]), num(v[2])]


def mat16(kind: str):
    if kind == "translate":
        m = Matrix44.translate(7, 8, 0)
    elif kind == "scale_translate":
        m = Matrix44.scale(2, 3, 1) @ Matrix44.translate(-2, 10, 0)
    elif kind == "rot":
        m = Matrix44.z_rotate(0.7) @ Matrix44.translate(1.5, -2.25, 3)
    elif kind == "ident":
        m = Matrix44()
    elif kind == "nan":
        vals = [0.0] * 16
        vals[5] = float("nan")
        vals[0] = 1.0
        vals[10] = 1.0
        vals[15] = 1.0
        return [enc_tok(x) for x in vals]
    elif kind == "inf":
        vals = [0.0] * 16
        vals[0] = float("inf")
        vals[5] = 1.0
        vals[10] = 1.0
        vals[15] = 1.0
        return [enc_tok(x) for x in vals]
    else:
        m = Matrix44([rnd.uniform(-100, 100) for _ in range(16)])
    return list(m)


MATS = ["translate", "scale_translate", "rot", "ident", "rand", "rand"]
MATS_ALL = MATS + ["nan", "inf"]


def mat_for(kind: str):
    m = mat16(kind)
    # m may be list of tokens for nan/inf
    return m

def rf(scale=10.0):
    return rnd.uniform(-scale, scale)


def rpt2(scale=10.0):
    return [rf(scale), rf(scale)]


def rpt3(scale=10.0):
    return [rf(scale), rf(scale), rf(scale)]


def mkpath(s0, ops):
    p = Path(tuple(s0))
    for op in ops:
        if op[0] == "line":
            p.line_to(tuple(op[1]))
        elif op[0] == "move":
            p.move_to(tuple(op[1]))
        elif op[0] == "c3":
            p.curve3_to(tuple(op[1]), tuple(op[2]))
        elif op[0] == "c4":
            p.curve4_to(tuple(op[1]), tuple(op[2]), tuple(op[3]))
    return {
        "s0": vtok2((p.start.x, p.start.y)),
        "ops": [[o[0]] + [vtok2(x) if len(x) == 2 else vtok3(x) for x in o[1:]] for o in ops],
        "start": [enc_tok(float(p.start.x)), enc_tok(float(p.start.y))],
        "cv": [[enc_tok(float(v.x)), enc_tok(float(v.y))] for v in p.control_vertices()],
        "codes": [int(c) for c in p.command_codes()],
    }


def from_vertices_spec(vertices, close=False):
    return {"from_vertices": [vtok2(v) if len(v) == 2 else vtok3(v) for v in vertices], "close": close}


def from_vertices_raw(vertices, close=False):
    # vertices already in token form
    return {"from_vertices": vertices, "close": close}


def build_path(spec):
    if spec is None:
        return NumpyPath2d(None)
    if "from_vertices" in spec:
        vs = []
        for p in spec["from_vertices"]:
            pp = [num(x) for x in p]
            vs.append(Vec3(*pp) if len(pp) == 3 else Vec2(*pp))
        return NumpyPath2d.from_vertices(vs, close=spec["close"])
    # path-parts spec: start, cv, codes
    start = tuple(num(x) for x in spec["start"])
    cv = [tuple(num(x) for x in v) for v in spec["cv"]]
    codes = [int(c) for c in spec["codes"]]
    p = Path(start)
    # rebuild from cv/codes
    index = 1
    for cmd in codes:
        if cmd == 1:
            p.line_to(cv[index]); index += 1
        elif cmd == 4:
            p.move_to(cv[index]); index += 1
        elif cmd == 2:
            p.curve3_to(cv[index+1], cv[index]); index += 2
        elif cmd == 3:
            p.curve4_to(cv[index+2], cv[index], cv[index+1]); index += 3
    return NumpyPath2d(p)


def v2(v):
    return [enc_tok(float(v.x)), enc_tok(float(v.y))]


def bbox_out(b):
    if not b.has_data:
        return [False]
    return [True, [enc_tok(float(x)) for x in b.extmin], [enc_tok(float(x)) for x in b.extmax], [enc_tok(float(x)) for x in b.size]]


def path_state(p: NumpyPath2d):
    return [[[enc_tok(float(x)) for x in row] for row in p.np_vertices().tolist()], p.command_codes()]


def points2d_op(n: NumpyPoints2d, op):
    name = op[0]
    if name == "len":
        return len(n)
    if name == "vertices":
        return [v2(v) for v in n.vertices()]
    if name == "to_tuples":
        return [[enc_tok(float(t[0])), enc_tok(float(t[1]))] for t in n.to_tuples()]
    if name == "to_list":
        return [[enc_tok(float(x)) for x in row] for row in n.to_list()]
    if name == "np":
        return [[enc_tok(float(x)) for x in row] for row in n.np_vertices().tolist()]
    if name == "extents":
        lo, hi = n.extents()
        return [v2(lo), v2(hi)]
    if name == "bbox":
        return bbox_out(n.bbox())
    if name == "transform":
        m = Matrix44([num(x) for x in op[1]])
        n.transform_inplace(m)
        return [[enc_tok(float(x)) for x in row] for row in n.np_vertices().tolist()]
    if name == "clone_independent":
        c = n.clone()
        m = Matrix44([num(x) for x in op[1]])
        n.transform_inplace(m)
        return [[[enc_tok(float(x)) for x in row] for row in n.np_vertices().tolist()],
                [[enc_tok(float(x)) for x in row] for row in c.np_vertices().tolist()]]
    raise AssertionError(name)


def points3d_op(n: NumpyPoints3d, op):
    name = op[0]
    if name == "len":
        return len(n)
    if name == "vertices" or name == "np":
        return [[enc_tok(float(x)) for x in row] for row in n.np_vertices().tolist()]
    if name == "extents":
        lo, hi = n.extents()
        return [[enc_tok(float(v.x)), enc_tok(float(v.y)), enc_tok(float(v.z))] for v in (lo, hi)]
    if name == "bbox":
        b = n.bbox()
        if not b.has_data:
            return [False]
        return [True,
                [enc_tok(float(x)) for x in b.extmin],
                [enc_tok(float(x)) for x in b.extmax],
                [enc_tok(float(x)) for x in b.size]]
    if name == "transform":
        m = Matrix44([num(x) for x in op[1]])
        n.transform_inplace(m)
        return [[enc_tok(float(x)) for x in row] for row in n.np_vertices().tolist()]
    if name == "clone_independent":
        c = n.clone()
        m = Matrix44([num(x) for x in op[1]])
        n.transform_inplace(m)
        return [[[enc_tok(float(x)) for x in row] for row in n.np_vertices().tolist()],
                [[enc_tok(float(x)) for x in row] for row in c.np_vertices().tolist()]]
    raise AssertionError(name)

def path_op(p: NumpyPath2d, op):
    name = op[0]
    if name == "state":
        return path_state(p)
    if name == "len":
        return len(p)
    if name == "start":
        return v2(p.start)
    if name == "end":
        return v2(p.end)
    if name in ("cv", "vertices", "to_tuples", "to_list"):
        return [v2(v) for v in p.control_vertices()]
    if name == "codes":
        return p.command_codes()
    if name == "commands":
        out = []
        for c in p.commands():
            t = int(c.type)
            if t in (1, 4):
                out.append([t, v2(c.end)])
            elif t == 2:
                out.append([t, v2(c.end), v2(c.ctrl)])
            else:
                out.append([t, v2(c.end), v2(c.ctrl1), v2(c.ctrl2)])
        return out
    if name == "to_path":
        q = p.to_path()
        cv = []
        codes = []
        if len(p.vertices()) != 0 and len(p._commands) != 0:
            cv = [[enc_tok(float(v.x)), enc_tok(float(v.y)), 0.0] for v in p.vertices()]
            codes = p.command_codes()
            ln = len(p._commands)
        else:
            ln = 0
        if len(p.vertices()) == 0:
            start = [0.0, 0.0, 0.0]
            end = [0.0, 0.0, 0.0]
        else:
            start = [enc_tok(float(p.start.x)), enc_tok(float(p.start.y)), 0.0]
            end = [enc_tok(float(p.end.x)), enc_tok(float(p.end.y)), 0.0]
        return [start, end, cv, codes, ln]
    if name == "flags":
        return [p.has_sub_paths, p.is_closed, p.has_lines, p.has_curves]
    if name == "extents":
        lo, hi = p.extents()
        return [v2(lo), v2(hi)]
    if name == "bbox":
        return bbox_out(p.bbox())
    if name == "transform":
        m = Matrix44([num(x) for x in op[1]])
        p.transform_inplace(m)
        return path_state(p)
    if name == "sub_paths":
        return [path_state(s) for s in p.sub_paths()]
    if name == "has_cw":
        return p.has_clockwise_orientation()
    if name == "reverse":
        p.reverse()
        return path_state(p)
    if name == "clockwise":
        p.clockwise()
        return path_state(p)
    if name == "counter_clockwise":
        p.counter_clockwise()
        return path_state(p)
    if name == "flatten":
        dist = num(op[1])
        segs = op[2]
        if isinstance(segs, str):
            segs = num(segs)
        # segs may be float/int
        if isinstance(segs, float) and segs.is_integer():
            segs = int(segs)
        pts = list(p.flattening(dist, segs))
        return [v2(v) for v in pts]
    if name == "extend":
        others = [build_path(s) for s in op[1]]
        p.extend(others)
        return path_state(p)
    raise AssertionError(name)


def run_ops(fn, obj, ops):
    out = []
    for op in ops:
        try:
            out.append(fn(obj, op))
        except Exception as e:  # noqa: BLE001
            out.append({"error": type(e).__name__})
    return out


def make_points2d(pts):
    if pts is None:
        return NumpyPoints2d(None)
    arr = []
    for p in pts:
        pp = [num(x) for x in p]
        if len(pp) == 3:
            arr.append(Vec3(*pp))
        else:
            arr.append(Vec2(*pp))
    return NumpyPoints2d(arr)


def make_points3d(pts):
    if pts is None:
        return NumpyPoints3d(None)
    arr = []
    for p in pts:
        pp = [num(x) for x in p]
        arr.append(tuple(pp))
    return NumpyPoints3d(arr)


def expected(case_obj: dict):
    fn = case_obj["fn"]
    args = case_obj["args"]
    try:
        if fn == "points2d":
            pts = args[0]
            ops = args[1]
            p = make_points2d(pts)
            return run_ops(points2d_op, p, ops)
        if fn == "points3d":
            pts = args[0]
            ops = args[1]
            p = make_points3d(pts)
            return run_ops(points3d_op, p, ops)
        if fn == "path":
            p = build_path(args[0])
            return run_ops(path_op, p, args[1])
        if fn == "concat":
            paths = [build_path(s) for s in args[0]]
            r = NumpyPath2d.concatenate(paths)
            return path_state(r)
        if fn == "single_paths":
            paths = [build_path(s) for s in args[0]]
            return [path_state(p) for p in single_paths(paths)]
        if fn == "orient_paths":
            paths = [build_path(s) for s in args[0]]
            return [path_state(p) for p in orient_paths(paths)]
        raise AssertionError(fn)
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}

# ---- points2d ----
P2_OPS = [
    ["len"], ["vertices"], ["to_tuples"], ["to_list"], ["np"], ["extents"], ["bbox"],
    ["transform", mat_for("translate")], ["transform", mat_for("rand")],
    ["clone_independent", mat_for("rot")],
]
P2_OPS_MIN = [["len"], ["vertices"], ["extents"], ["bbox"]]

# valid
case("points2d", None, P2_OPS)
case("points2d", [], P2_OPS)
case("points2d", [[1, 2], [7, 4], [4, 7], [0, 1]], P2_OPS)
case("points2d", [[1, 2, 5], [3, 4, 6]], P2_OPS)
case("points2d", [[5.5, -1.25]], P2_OPS)
for _ in range(40):
    n = rnd.randint(1, 20)
    case("points2d", [rpt2() for _ in range(n)], [["extents"], ["bbox"], ["transform", mat_for(rnd.choice(MATS))], ["to_list"], ["to_tuples"], ["np"], ["vertices"]])

# nan/inf in points2d vertices
BAD_NUMS = ["nan", "inf", "-inf"]
for bad in BAD_NUMS:
    case("points2d", [[bad, 0.0]], P2_OPS_MIN)
    case("points2d", [[0.0, bad]], P2_OPS_MIN)
    case("points2d", [[1.0, 2.0], [bad, 3.0]], P2_OPS_MIN)
    case("points2d", [[1.0, 2.0], [3.0, bad]], P2_OPS_MIN)
    case("points2d", [[bad, bad]], P2_OPS_MIN)

# points3d
P3_OPS = [
    ["len"], ["vertices"], ["np"], ["extents"], ["bbox"],
    ["transform", mat_for("translate")], ["transform", mat_for("rand")],
    ["clone_independent", mat_for("rot")],
]
P3_OPS_MIN = [["len"], ["vertices"], ["extents"], ["bbox"]]

case("points3d", None, P3_OPS)
case("points3d", [], P3_OPS)
case("points3d", [[1, 2, 3], [7, 4, 3], [4, 7, 9], [0, 1, 3]], P3_OPS)
case("points3d", [[1, 2]], P3_OPS)
case("points3d", [[5.5, -1.25, 9.0]], P3_OPS)
for _ in range(30):
    n = rnd.randint(1, 20)
    case("points3d", [rpt3() for _ in range(n)], [["extents"], ["bbox"], ["transform", mat_for(rnd.choice(MATS))], ["np"], ["vertices"]])

for bad in BAD_NUMS:
    case("points3d", [[bad, 0.0, 0.0]], P3_OPS_MIN)
    case("points3d", [[0.0, bad, 0.0]], P3_OPS_MIN)
    case("points3d", [[0.0, 0.0, bad]], P3_OPS_MIN)
    case("points3d", [[1.0, 2.0, 3.0], [bad, 1.0, 1.0]], P3_OPS_MIN)
    case("points3d", [[1.0, 2.0, 3.0], [1.0, bad, 1.0]], P3_OPS_MIN)
    case("points3d", [[1.0, 2.0, 3.0], [1.0, 1.0, bad]], P3_OPS_MIN)

# ---- paths ----
BASIC_OPS = [["state"], ["len"], ["start"], ["end"], ["cv"], ["vertices"], ["to_tuples"],
             ["to_list"], ["codes"], ["commands"], ["to_path"], ["flags"], ["extents"], ["bbox"]]
ORIENT_OPS = [["has_cw"], ["reverse"], ["has_cw"], ["reverse"], ["clockwise"], ["has_cw"],
              ["counter_clockwise"], ["has_cw"], ["state"]]

# basic shapes
LINE_PATH = mkpath([0, 0], [["line", [10, 0]], ["line", [10, 5]], ["line", [0, 0]]])
OPEN_PATH = mkpath([0, 0], [["line", [5, 0]], ["line", [5, 5]]])
CURVE3_PATH = mkpath([0, 0], [["c3", [10, 0], [5, 5]]])
CURVE4_PATH = mkpath([0, 0], [["c4", [10, 0], [3, 5], [7, 5]]])
MIXED_PATH = mkpath([0, 0], [["line", [5, 0]], ["c3", [10, 5], [7, 2]], ["c4", [0, 5], [3, 6], [1, 4]], ["line", [0, 0]]])
MULTI_PATH = mkpath([0, 0], [["line", [1, 0]], ["move", [2, 0]], ["line", [3, 0]]])
MULTI_END_MOVE = mkpath([0, 0], [["line", [1, 0]], ["move", [2, 0]]])
EMPTY_P = mkpath([0, 0], [])
START_ONLY = mkpath([10, 20], [])
ONE_POINT_LINE = mkpath([0, 0], [["line", [1, 1]]])
CLOSED_CURVE3 = mkpath([0, 0], [["c3", [1, 1], [0.5, 2]], ["line", [0, 0]]])

base_specs = [
    None, LINE_PATH, OPEN_PATH, CURVE3_PATH, CURVE4_PATH, MIXED_PATH, MULTI_PATH,
    MULTI_END_MOVE, EMPTY_P, START_ONLY, ONE_POINT_LINE, CLOSED_CURVE3,
    from_vertices_spec([[0, 0], [1, 0], [1, 1]]),
    from_vertices_spec([[0, 0], [1, 0], [1, 1]], True),
    from_vertices_spec([[0, 0], [1, 0], [0, 0]], True),
    from_vertices_spec([[0, 0, 1], [1, 0, 1], [0, 0, 2]], True),
    from_vertices_spec([[3, 4]]),
    from_vertices_spec([[3, 4]], True),
    from_vertices_spec([]),
    from_vertices_spec([], True),
    from_vertices_spec([[0, 0], [0, 1e-13]], True),
]

for spec in base_specs:
    case("path", spec, BASIC_OPS)
    case("path", spec, ORIENT_OPS)

# transform with all matrix kinds including non-finite
for kind in MATS_ALL:
    m = mat_for(kind)
    case("path", LINE_PATH, [["transform", m], ["state"], ["extents"], ["bbox"]])
    case("path", CURVE4_PATH, [["transform", m], ["state"]])
    case("path", MIXED_PATH, [["transform", m], ["state"]])
    case("path", None, [["transform", m], ["state"]])
    case("path", MULTI_PATH, [["transform", m], ["state"]])

# random valid paths
for _ in range(60):
    nops = rnd.randint(0, 8)
    ops = [["line", rpt2()], ["c3", rpt2(), rpt2()], ["c4", rpt2(), rpt2(), rpt2()], ["move", rpt2()]]
    chosen = []
    for _i in range(nops):
        chosen.append(rnd.choice(ops))
    spec = mkpath(rpt2(), chosen)
    case("path", spec, BASIC_OPS)
    if nops > 0:
        case("path", spec, [["reverse"], ["state"], ["codes"], ["has_cw"]])

# nan/inf in every kind of vertex (path construction from parts)
# start vertex
for bad in BAD_NUMS:
    case("path", {"s0": [bad, 0.0], "ops": [], "start": [bad, 0.0], "cv": [], "codes": []}, BASIC_OPS)
    case("path", {"s0": [0.0, bad], "ops": [], "start": [0.0, bad], "cv": [], "codes": []}, BASIC_OPS)
# line_to end vertex
for bad in BAD_NUMS:
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [bad, 1.0]], "codes": [1]}
    case("path", spec, BASIC_OPS)
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [1.0, bad]], "codes": [1]}
    case("path", spec, BASIC_OPS)
# move_to end vertex
for bad in BAD_NUMS:
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [bad, 1.0]], "codes": [4]}
    case("path", spec, BASIC_OPS)
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [1.0, bad]], "codes": [4]}
    case("path", spec, BASIC_OPS)
# curve3 ctrl and end
for bad in BAD_NUMS:
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [bad, 1.0], [2.0, 2.0]], "codes": [2]}
    case("path", spec, BASIC_OPS)
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [1.0, bad], [2.0, 2.0]], "codes": [2]}
    case("path", spec, BASIC_OPS)
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [1.0, 1.0], [bad, 2.0]], "codes": [2]}
    case("path", spec, BASIC_OPS)
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [1.0, 1.0], [2.0, bad]], "codes": [2]}
    case("path", spec, BASIC_OPS)
# curve4 ctrl1, ctrl2, end
for bad in BAD_NUMS:
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [bad, 1.0], [2.0, 1.0], [3.0, 0.0]], "codes": [3]}
    case("path", spec, BASIC_OPS)
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [1.0, bad], [2.0, 1.0], [3.0, 0.0]], "codes": [3]}
    case("path", spec, BASIC_OPS)
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [1.0, 1.0], [bad, 1.0], [3.0, 0.0]], "codes": [3]}
    case("path", spec, BASIC_OPS)
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [1.0, 1.0], [2.0, bad], [3.0, 0.0]], "codes": [3]}
    case("path", spec, BASIC_OPS)
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [1.0, 1.0], [2.0, 1.0], [bad, 0.0]], "codes": [3]}
    case("path", spec, BASIC_OPS)
    spec = {"s0": [0.0, 0.0], "start": [0.0, 0.0], "cv": [[0.0, 0.0], [1.0, 1.0], [2.0, 1.0], [3.0, bad]], "codes": [3]}
    case("path", spec, BASIC_OPS)

# from_vertices with nan/inf
for bad in BAD_NUMS:
    case("path", from_vertices_raw([[bad, 0.0], [1.0, 1.0]], False), BASIC_OPS)
    case("path", from_vertices_raw([[0.0, bad], [1.0, 1.0]], False), BASIC_OPS)
    case("path", from_vertices_raw([[0.0, 0.0], [bad, 1.0]], False), BASIC_OPS)
    case("path", from_vertices_raw([[0.0, 0.0], [1.0, bad]], False), BASIC_OPS)
    case("path", from_vertices_raw([[0.0, 0.0], [1.0, 1.0], [bad, 2.0]], True), BASIC_OPS)
    case("path", from_vertices_raw([[bad, bad]], False), BASIC_OPS)

# ---- flattening ----
FLAT_PATHS = [
    None,
    EMPTY_P,
    START_ONLY,
    LINE_PATH,
    OPEN_PATH,
    CURVE3_PATH,
    CURVE4_PATH,
    MIXED_PATH,
    MULTI_PATH,
    mkpath([0, 0], [["line", [1, 0]]]),
    mkpath([0, 0], [["c3", [2, 0], [1, 1]], ["c4", [4, 0], [2.5, -1], [3.5, -1]], ["line", [5, 0]]]),
]

for spec in FLAT_PATHS:
    case("path", spec, [["flatten", 0.1, 4]])
    case("path", spec, [["flatten", 0.01, 4]])
    case("path", spec, [["flatten", 1.0, 1]])
    # invalid distance
    case("path", spec, [["flatten", 0.0, 4]])
    case("path", spec, [["flatten", -0.1, 4]])
    case("path", spec, [["flatten", "nan", 4]])
    case("path", spec, [["flatten", "inf", 4]])
    case("path", spec, [["flatten", "-inf", 4]])
    # invalid/edge segments
    case("path", spec, [["flatten", 0.1, 0]])
    case("path", spec, [["flatten", 0.1, -1]])
    case("path", spec, [["flatten", 0.1, 1]])

# more valid flattening
for _ in range(20):
    spec = mkpath(rpt2(), [["c3", rpt2(), rpt2()], ["c4", rpt2(), rpt2(), rpt2()], ["line", rpt2()]])
    case("path", spec, [["flatten", 0.05, 4]])
    case("path", spec, [["flatten", 0.5, 2]])

# ---- extend / concatenate ----
P_A = mkpath([0, 0], [["line", [1, 0]]])
P_B = mkpath([1, 0], [["line", [2, 0]]])  # contiguous
P_C = mkpath([5, 5], [["line", [6, 5]]])  # gap
P_D = mkpath([0, 0], [["c3", [1, 1], [0.5, 2]]])
P_E = mkpath([0.5, 2], [["c4", [2, 2], [1, 3], [1.5, 3]]])
P_EMPTY = mkpath([0, 0], [])
P_START = mkpath([9, 9], [])

EXT_BASES = [None, P_A, P_EMPTY, P_START, P_D, MULTI_PATH]
EXT_OTHERS = [
    [],
    [P_B],
    [P_C],
    [P_EMPTY],
    [P_START],
    [P_B, P_C],
    [P_EMPTY, P_B],
    [P_B, P_EMPTY, P_C],
    [P_D, P_E],
    [MULTI_PATH, P_A],
    [None],
    [None, P_A],
]

for base in EXT_BASES:
    for others in EXT_OTHERS:
        case("path", base, [["extend", others], ["state"], ["codes"], ["flags"]])

# concatenate
CONCAT_LISTS = [
    [],
    [None],
    [P_A],
    [P_A, P_B],
    [P_A, P_C],
    [P_A, P_B, P_C],
    [P_EMPTY, P_A],
    [P_START, P_A],
    [P_D, P_E],
    [None, P_A, P_EMPTY, P_B],
    [MULTI_PATH, P_A],
    [P_A, MULTI_PATH],
    [CURVE3_PATH, CURVE4_PATH],
    [MIXED_PATH, P_A],
]
for lst in CONCAT_LISTS:
    case("concat", lst)

for _ in range(30):
    k = rnd.randint(1, 5)
    lst = []
    for _i in range(k):
        r = rnd.random()
        if r < 0.1:
            lst.append(None)
        elif r < 0.2:
            lst.append(mkpath(rpt2(), []))
        else:
            ops = []
            for _j in range(rnd.randint(1, 4)):
                ops.append(rnd.choice([["line", rpt2()], ["c3", rpt2(), rpt2()], ["c4", rpt2(), rpt2(), rpt2()]]))
            lst.append(mkpath(rpt2(), ops))
    case("concat", lst)
    case("path", lst[0], [["extend", lst[1:]], ["state"], ["flags"]])

# chained adjacency
for _ in range(15):
    pts = [rpt2() for _ in range(5)]
    specs = [mkpath(pts[i], [["line", pts[i + 1]]]) for i in range(4)]
    case("concat", specs)

# ---- single_paths ----
for spec in [None, P_A, P_EMPTY, START_ONLY, MULTI_PATH, MULTI_END_MOVE, MIXED_PATH]:
    case("single_paths", [spec])
case("single_paths", [])
case("single_paths", [None, P_A, MIXED_PATH])
case("single_paths", [MULTI_PATH, MULTI_END_MOVE])
for _ in range(20):
    specs = []
    for _i in range(rnd.randint(0, 4)):
        specs.append(rnd.choice([None, P_A, MULTI_PATH, mkpath(rpt2(), [["line", rpt2()], ["move", rpt2()], ["line", rpt2()]])]))
    case("single_paths", specs)

# ---- orient_paths ----
# simple squares
SQ_CCW = from_vertices_spec([[0, 0], [1, 0], [1, 1], [0, 1]], True)
SQ_CW = from_vertices_spec([[0, 1], [1, 1], [1, 0], [0, 0]], True)
INNER_CCW = from_vertices_spec([[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]], True)
INNER_CW = from_vertices_spec([[0.2, 0.8], [0.8, 0.8], [0.8, 0.2], [0.2, 0.2]], True)
OUTER = from_vertices_spec([[-1, -1], [2, -1], [2, 2], [-1, 2]], True)
OUTER2 = from_vertices_spec([[5, 5], [7, 5], [7, 7], [5, 7]], True)

case("orient_paths", [SQ_CCW])
case("orient_paths", [SQ_CW])
case("orient_paths", [SQ_CCW, SQ_CW])
case("orient_paths", [OUTER, INNER_CCW])
case("orient_paths", [OUTER, INNER_CW])
case("orient_paths", [OUTER, INNER_CCW, OUTER2])
case("orient_paths", [OUTER2, OUTER, INNER_CW])
case("orient_paths", [])
case("orient_paths", [None])
case("orient_paths", [P_EMPTY])

# nested / multiple
TRI = from_vertices_spec([[0, 0], [2, 0], [1, 2]], True)
TRI_IN = from_vertices_spec([[0.5, 0.2], [1.5, 0.2], [1.0, 1.0]], True)
case("orient_paths", [TRI, TRI_IN])
case("orient_paths", [TRI_IN, TRI])

for _ in range(20):
    # random non-overlapping-ish squares
    specs = []
    for k in range(rnd.randint(1, 4)):
        x = k * 5.0 + rnd.uniform(-0.1, 0.1)
        y = rnd.uniform(-0.1, 0.1)
        s = rnd.uniform(0.5, 2.0)
        pts = [[x, y], [x+s, y], [x+s, y+s], [x, y+s]]
        if rnd.random() < 0.5:
            pts = list(reversed(pts))
        specs.append(from_vertices_spec(pts, True))
    case("orient_paths", specs)

# invalid for orient_paths? open paths may cause issues
case("orient_paths", [OPEN_PATH, P_A])
case("orient_paths", [MULTI_PATH])


# ---- part 9: seeded random paths, one call per case ----
_rng = random.Random(20261229)


def _rpt(_rng):
    return [round(_rng.uniform(-20, 20), 6), round(_rng.uniform(-20, 20), 6)]


def _rpath(_rng, n=None):
    n = n if n is not None else _rng.randint(0, 6)
    if n == 0:
        return mkpath(_rpt(_rng), [])
    ops = []
    for _ in range(n):
        t = _rng.choice(["line", "curve3", "curve4", "move"])
        if t == "line":
            ops.append(["line", _rpt(_rng)])
        elif t == "curve3":
            ops.append(["c3", _rpt(_rng), _rpt(_rng)])
        elif t == "curve4":
            ops.append(["c4", _rpt(_rng), _rpt(_rng), _rpt(_rng)])
        else:
            ops.append(["move", _rpt(_rng)])
    return mkpath(_rpt(_rng), ops)


_RPATHS = [_rpath(_rng, n) for n in range(0, 7)] + [_rpath(_rng) for _ in range(25)]
# include explicit multi-path and closed-ish paths
_RPATHS.append(mkpath([0.0, 0.0], [["line", [1.0, 0.0]], ["line", [1.0, 1.0]], ["line", [0.0, 0.0]]]))
_RPATHS.append(mkpath([0.0, 0.0], [["line", [2.0, 0.0]], ["move", [5.0, 5.0]], ["line", [6.0, 5.0]]]))
_RPATHS.append(None)

for _spec in _RPATHS:
    for _op in (["len"], ["start"], ["end"], ["cv"], ["codes"], ["commands"], ["to_path"], ["flags"], ["sub_paths"], ["has_cw"], ["reverse"], ["clockwise"], ["counter_clockwise"], ["extents"], ["bbox"], ["to_tuples"], ["to_list"], ["vertices"]):
        case("path", _spec, [_op])
    case("path", _spec, [["flatten", 0.1, 4]])
    case("path", _spec, [["flatten", 0.01, 8]])
    case("path", _spec, [["transform", mat16("translate")]])
    case("path", _spec, [["transform", mat16("scale_translate")]])

# extend / concatenate / single_paths / orient_paths with random paths (one call per case)
for _ in range(20):
    a = _rpath(_rng)
    b = _rpath(_rng)
    c = _rpath(_rng)
    case("path", a, [["extend", [b, c]]])
    case("concat", [a, b, c])
    case("single_paths", [a, b])
    case("orient_paths", [a, b])

for _ in range(10):
    a = _rpath(_rng)
    case("concat", [a])
    case("single_paths", [a])
    case("orient_paths", [a])


def test_npshapes_upstream_matches_python(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
