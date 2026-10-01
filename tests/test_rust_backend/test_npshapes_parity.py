# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.npshapes` against Rust (mirrors test_539_npshapes).

Python is the oracle. Stateful objects (NumpyPoints2d/3d, NumpyPath2d) cross
the bridge as op-scripts: a constructor spec plus a list of ops; every op
yields its result or `{"error": <ExcTypeName>}` and the script continues.

Paths cross as the observable parts of `ezdxf.path.Path` (`start`,
`control_vertices()`, `command_codes()`), computed by the real Path class when
the case is built; `ezdxf.path` itself is not ported.

Numerics: with the Cython extension active `transform_array_inplace` and
`np_support.has_clockwise_orientation` are plain IEEE loops, so parity is
bit-exact (asserted with `==`).  The pure-Python `Matrix44` fallback uses
`np.matmul`, which is NOT bit-identical (measured: ~390/400 random cases
differ in the last ulp), see `test_transform_pure_python_fallback_isclose`.

NOT covered: `to_qpainter_path` (Qt), `to_matplotlib_path` (matplotlib, not
installed), `orient_paths` (needs `ezdxf.path.nesting`).
Known divergence, not tested: `NumpyPath2d.sub_paths()` returns numpy *views*
(and `self` for single paths), so later in-place mutation of a sub-path leaks
into the parent; the Rust port returns owned copies.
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
)
from ezdxf.path import Path

from ._bridge import assert_parity, run_rust_runner

pytestmark = pytest.mark.skipif(
    not USE_C_EXT, reason="oracle numerics (transform/orientation) require the C extension"
)

PKG, BIN = "dxf-shapes", "shapes_runner"
GROUPS: dict[str, list[dict]] = {
    k: [] for k in ("points", "path", "extend", "sub", "orient", "flatten")
}


def case(group: str, fn: str, *args) -> None:
    cases = GROUPS[group]
    cases.append({"id": f"{group}:{fn}:{len(cases)}", "fn": fn, "args": list(args)})


rnd = random.Random(539)


def rf(scale=10.0):
    return rnd.uniform(-scale, scale)


def rpt(dim, scale=10.0):
    return [rf(scale) for _ in range(dim)]


def mat16(kind: str):
    if kind == "translate":
        m = Matrix44.translate(7, 8, 0)
    elif kind == "scale_translate":
        m = Matrix44.scale(2, 3, 1) @ Matrix44.translate(-2, 10, 0)
    elif kind == "rot":
        m = Matrix44.z_rotate(0.7) @ Matrix44.translate(1.5, -2.25, 3)
    elif kind == "ident":
        m = Matrix44()
    else:
        m = Matrix44([rf(1e3) for _ in range(16)])
    return list(m)


MATS = ["translate", "scale_translate", "rot", "ident", "rand", "rand", "rand"]

# ---------------------------------------------------------------- Points2d/3d

P2_FIXTURE = [[1, 2], [7, 4], [4, 7], [0, 1]]
P3_FIXTURE = [[1, 2, 3], [7, 4, 3], [4, 7, 9], [0, 1, 3]]
P2_OPS = [
    ["len"], ["vertices"], ["to_tuples"], ["to_list"], ["np"], ["extents"], ["bbox"],
    ["transform", mat16("translate")], ["transform", mat16("rand")],
    ["clone_independent", mat16("rot")],
]
P3_OPS = [
    ["len"], ["vertices"], ["np"], ["extents"], ["bbox"],
    ["transform", mat16("translate")], ["transform", mat16("rand")],
    ["clone_independent", mat16("rot")],
]
for pts in (P2_FIXTURE, [[1, 2, 5], [3, 4, 6]], [[5.5, -1.25]], [], None):
    case("points", "points2d", pts, P2_OPS)
for pts in (P3_FIXTURE, [[1, 2]], [[5.5, -1.25, 9.0]], [], None):
    case("points", "points3d", pts, P3_OPS)
for _ in range(40):
    n = rnd.randint(1, 30)
    case("points", "points2d", [rpt(rnd.choice((2, 3))) for _ in range(n)],
         [["extents"], ["bbox"], ["transform", mat16(rnd.choice(MATS))],
          ["to_list"], ["transform", mat16(rnd.choice(MATS))], ["vertices"]])
    case("points", "points3d", [rpt(3) for _ in range(n)],
         [["extents"], ["bbox"], ["transform", mat16(rnd.choice(MATS))],
          ["np"], ["transform", mat16(rnd.choice(MATS))], ["vertices"]])


def v2(v):
    return [float(v.x), float(v.y)]


def v3(v):
    return [float(v.x), float(v.y), float(v.z)]


def bbox_out(b):
    if not b.has_data:
        return [False]
    return [True, list(map(float, b.extmin)), list(map(float, b.extmax)),
            list(map(float, b.size))]


def points_op(n, op, dim):
    name = op[0]
    conv = v2 if dim == 2 else v3
    if name == "len":
        return len(n)
    if name == "vertices":
        return [conv(v) for v in n.vertices()]
    if name == "to_tuples":
        return [list(t) for t in n.to_tuples()]
    if name == "to_list":
        return n.to_list()
    if name == "np":
        return n.np_vertices().tolist()
    if name == "extents":
        lo, hi = n.extents()
        return [conv(lo), conv(hi)]
    if name == "bbox":
        return bbox_out(n.bbox())
    if name == "transform":
        n.transform_inplace(Matrix44(op[1]))
        return n.np_vertices().tolist()
    if name == "clone_independent":
        c = n.clone()
        n.transform_inplace(Matrix44(op[1]))
        return [n.np_vertices().tolist(), c.np_vertices().tolist()]
    raise AssertionError(name)


def run_ops(fn, obj, ops):
    out = []
    for op in ops:
        try:
            out.append(fn(obj, op))
        except Exception as e:  # noqa: BLE001 - oracle error name crosses the bridge
            out.append({"error": type(e).__name__})
    return out


def make_points(fn: str, pts):
    if fn == "points2d":
        return NumpyPoints2d(
            None if pts is None else [Vec3(*p) if len(p) == 3 else Vec2(*p) for p in pts]
        )
    return NumpyPoints3d(None if pts is None else [tuple(p) for p in pts])


# ----------------------------------------------------------------------- Paths


def mkpath(s0, ops):
    """Build with the real Path class; spec carries the observable parts."""
    p = Path(s0)
    for op in ops:
        if op[0] == "line":
            p.line_to(op[1])
        elif op[0] == "move":
            p.move_to(op[1])
        elif op[0] == "c3":
            p.curve3_to(op[1], op[2])
        elif op[0] == "c4":
            p.curve4_to(op[1], op[2], op[3])
    return {
        "s0": s0, "ops": ops, "start": v3(p.start),
        "cv": [v3(v) for v in p.control_vertices()],
        "codes": [int(c) for c in p.command_codes()],
    }


def from_vertices_spec(vertices, close=False):
    return {"from_vertices": vertices, "close": close}


def build_path(spec):
    if spec is None:
        return NumpyPath2d(None)
    if "from_vertices" in spec:
        vs = [Vec3(*p) if len(p) == 3 else Vec2(*p) for p in spec["from_vertices"]]
        return NumpyPath2d.from_vertices(vs, close=spec["close"])
    p = Path(spec["s0"])
    for op in spec["ops"]:
        if op[0] == "line":
            p.line_to(op[1])
        elif op[0] == "move":
            p.move_to(op[1])
        elif op[0] == "c3":
            p.curve3_to(op[1], op[2])
        elif op[0] == "c4":
            p.curve4_to(op[1], op[2], op[3])
    return NumpyPath2d(p)


def rand_path(n_ops, ints=False, dim=3, with_move=True):
    def pt():
        if ints:
            return [rnd.randint(-5, 5) for _ in range(dim)]
        return rpt(dim)

    ops = []
    for _ in range(n_ops):
        r = rnd.random()
        if r < 0.4:
            ops.append(["line", pt()])
        elif r < 0.55 and with_move:
            ops.append(["move", pt()])
        elif r < 0.78:
            ops.append(["c3", pt(), pt()])
        else:
            ops.append(["c4", pt(), pt(), pt()])
    return mkpath(pt(), ops)


# upstream fixtures (test_539)
F_PATH = mkpath([1, 2], [["line", [7, 4]], ["c3", [4, 7], [0, 1]], ["move", [10, 0]],
                         ["c4", [15, 7], [13, 3], [14, 5]]])
FIRST = mkpath([0, 0], [["line", [10, 0]]])
SECOND = mkpath([10, 0], [["line", [20, 0]]])
THIRD = mkpath([20, 0], [["line", [30, 0]]])
CURVE3 = mkpath([0, 0], [["c3", [10, 0], [5, 3]]])
CURVE4 = mkpath([10, 0], [["c4", [20, 0], [13, -3], [17, 3]]])
EMPTY_P = mkpath([0, 0], [])
START_ONLY = mkpath([10, 20], [])
START_7 = mkpath([7, 7], [])
P1 = mkpath([0, 0], [["line", [2, 0]], ["c4", [4, 0], [2, 1], [4, 1]], ["c3", [6, 0], [5, -1]]])
MULTI = mkpath([0, 0], [["line", [1, 0, 0]], ["move", [2, 0, 0]], ["line", [3, 0, 0]]])
MULTI_END_MOVE = mkpath([0, 0], [["line", [1, 0, 0]], ["move", [2, 0, 0]]])

BASIC_OPS = [
    ["state"], ["len"], ["start"], ["end"], ["cv"], ["vertices"], ["to_tuples"],
    ["to_list"], ["codes"], ["commands"], ["to_path"], ["flags"], ["extents"],
    ["bbox"],
]
for spec in (F_PATH, FIRST, SECOND, CURVE3, CURVE4, EMPTY_P, START_ONLY, P1, MULTI,
             MULTI_END_MOVE, None,
             from_vertices_spec([[0, 0], [1, 0], [1, 1]]),
             from_vertices_spec([[0, 0], [1, 0], [1, 1]], True),
             from_vertices_spec([[0, 0], [1, 0], [0, 0]], True),
             from_vertices_spec([[0, 0, 1], [1, 0, 1]], True),
             from_vertices_spec([[0, 0, 1], [1, 0, 1], [0, 0, 2]], True),
             from_vertices_spec([[3, 4]]), from_vertices_spec([[3, 4]], True),
             from_vertices_spec([]), from_vertices_spec([], True),
             from_vertices_spec([[0, 0], [0, 1e-13]], True)):
    case("path", "path", spec, BASIC_OPS)
for kind in MATS:
    m = mat16(kind)
    case("path", "path", F_PATH, [["transform", m], ["state"], ["extents"]])
    case("path", "path", None, [["transform", m], ["state"]])
for _ in range(50):
    spec = rand_path(rnd.randint(0, 8), ints=rnd.random() < 0.3, dim=rnd.choice((2, 3)))
    case("path", "path", spec, BASIC_OPS + [["transform", mat16(rnd.choice(MATS))], ["state"]])
# is_closed / has_* on constructed closed shapes
case("path", "path", mkpath([0, 0], [["line", [1, 0]], ["line", [0, 0]]]), [["flags"]])
case("path", "path", mkpath([0, 0], [["line", [1, 0]], ["line", [1e-13, 0]]]), [["flags"]])
case("path", "path", mkpath([100, 0], [["line", [101, 0]], ["line", [100 + 5e-8, 0]]]), [["flags"]])

# ---------------------------------------------------------------------- extend
EXT_CASES = [
    (None, [SECOND]), (FIRST, [None]), (FIRST, [EMPTY_P]), (FIRST, [START_7]),
    (FIRST, []), (None, []), (None, [None]), (None, [None, FIRST]),
    (None, [FIRST, SECOND]), (None, [FIRST, THIRD]), (EMPTY_P, [FIRST]),
    (START_ONLY, [FIRST]), (START_ONLY, [FIRST, THIRD]),
    (FIRST, [SECOND]), (FIRST, [THIRD]), (FIRST, [SECOND, THIRD]),
    (CURVE3, [CURVE4]), (CURVE4, [THIRD, FIRST]), (FIRST, [FIRST, FIRST]),
    (FIRST, [mkpath([10 + 1e-13, 0], [["line", [11, 0]]])]),
    (FIRST, [mkpath([10 + 1e-5, 0], [["line", [11, 0]]])]),
    (F_PATH, [P1, F_PATH]), (MULTI, [MULTI]),
]
for base, others in EXT_CASES:
    case("extend", "path", base, [["extend", others], ["state"], ["codes"], ["flags"]])
    case("extend", "concat", [base] + others)
case("extend", "concat", [])
case("extend", "concat", [None])
case("extend", "concat", [FIRST, SECOND, THIRD])
case("extend", "concat", [FIRST, THIRD])
case("extend", "concat", [CURVE3, CURVE4])
case("extend", "concat", [CURVE4, THIRD, FIRST])
for _ in range(60):
    k = rnd.randint(1, 5)
    specs = []
    for _ in range(k):
        r = rnd.random()
        if r < 0.1:
            specs.append(None)
        elif r < 0.2:
            specs.append(mkpath(rpt(2), []))
        else:
            specs.append(rand_path(rnd.randint(1, 4), ints=True, dim=2))
    case("extend", "concat", specs)
    case("extend", "path", specs[0], [["extend", specs[1:]], ["state"], ["flags"]])
# chained adjacency: end of each == start of next -> no MOVE_TO
for _ in range(20):
    pts = [rpt(2) for _ in range(6)]
    specs = [mkpath(pts[i], [["line", pts[i + 1]]]) for i in range(5)]
    case("extend", "concat", specs)

# ------------------------------------------------------------------- sub paths
SUB_SPECS = [
    None, FIRST, F_PATH, MULTI, MULTI_END_MOVE, EMPTY_P, START_ONLY,
    mkpath([0, 0], [["move", [5, 5]], ["line", [6, 5]]]),
    mkpath([0, 0], [["line", [1, 0]], ["move", [5, 5]], ["move", [6, 6]], ["line", [7, 7]]]),
]
for spec in SUB_SPECS:
    case("sub", "path", spec, [["sub_paths"], ["flags"]])
for specs in ([None, FIRST, F_PATH], [MULTI, MULTI], [], [EMPTY_P, START_ONLY]):
    case("sub", "single_paths", specs)
for _ in range(40):
    spec = rand_path(rnd.randint(0, 9))
    case("sub", "path", spec, [["sub_paths"], ["flags"]])
for _ in range(10):
    case("sub", "single_paths", [rand_path(rnd.randint(0, 6)) for _ in range(rnd.randint(0, 4))])

# --------------------------------------------------- reverse / orientation
ORIENT_OPS = [
    ["has_cw"], ["reverse"], ["has_cw"], ["reverse"], ["clockwise"], ["has_cw"],
    ["counter_clockwise"], ["has_cw"], ["state"],
]
SQUARE = [[0, 0], [10, 0], [10, 10], [0, 10]]
SQUARE_CW = [[0, 10], [10, 10], [10, 0], [0, 0]]
for vs in (SQUARE, SQUARE_CW):
    for close in (False, True):
        case("orient", "path", from_vertices_spec(vs, close), ORIENT_OPS)
        # same as an upstream-style Path-built shape
        case("orient", "path", mkpath(vs[0], [["line", p] for p in vs[1:]]
                                       + ([["line", vs[0]]] if close else [])), ORIENT_OPS)
for spec in (None, FIRST, P1, MULTI, MULTI_END_MOVE, F_PATH, EMPTY_P, START_ONLY,
             CURVE3, CURVE4, from_vertices_spec([[0, 0], [1, 1]]),
             from_vertices_spec([[0, 0], [1, 0], [2, 0]])):
    case("orient", "path", spec, ORIENT_OPS + [["reverse"], ["state"], ["codes"]])
for _ in range(80):
    spec = rand_path(rnd.randint(1, 7), with_move=rnd.random() < 0.3,
                     ints=rnd.random() < 0.3)
    case("orient", "path", spec, ORIENT_OPS + [["reverse"], ["cv"], ["flags"]])
for _ in range(40):  # polygons with random float vertices (summation order sensitive)
    n = rnd.randint(3, 12)
    vs = [rpt(2, 1e3) for _ in range(n)]
    case("orient", "path", from_vertices_spec(vs, rnd.random() < 0.5), ORIENT_OPS)
for _ in range(20):  # near-zero area: sign decided by the rounding of the sum
    a = rpt(2, 100)
    b = [a[0] + rf(1), a[1] + rf(1)]
    vs = [a, b, [a[0] + 2 * (b[0] - a[0]) + 1e-13 * rf(), a[1] + 2 * (b[1] - a[1])], a]
    case("orient", "path", from_vertices_spec(vs, False), [["has_cw"]])

# -------------------------------------------------------------------- flatten
FL_SPECS = [P1, F_PATH, CURVE3, CURVE4, FIRST, EMPTY_P, None, MULTI,
            mkpath([0, 0], [["c4", [3, 0], [1, 1], [2, 1]]])]
for spec in FL_SPECS:
    for dist, segs in ((0.01, 4), (0.1, 4), (0.001, 2), (1.0, 1)):
        case("flatten", "path", spec, [["flatten", dist, segs]])
case("flatten", "path", P1, [["flatten", 0.01, 0]])
for _ in range(30):
    spec = rand_path(rnd.randint(1, 4))
    case("flatten", "path", spec, [["flatten", rnd.choice((0.5, 0.05, 0.005)), rnd.choice((1, 2, 4, 8))]])


def path_state(n):
    return [[v2(v) for v in n.vertices()] if len(n.np_vertices()) else [],
            [int(c) for c in n.command_codes()]]


def path_op(n, op):
    name = op[0]
    if name == "state":
        return path_state(n)
    if name == "len":
        return len(n)
    if name == "start":
        return v2(n.start)
    if name == "end":
        return v2(n.end)
    if name == "cv":
        return [v2(v) for v in n.control_vertices()]
    if name == "vertices":
        return [v2(v) for v in n.vertices()]
    if name == "to_tuples":
        return [list(t) for t in n.to_tuples()]
    if name == "to_list":
        return n.to_list()
    if name == "codes":
        return [int(c) for c in n.command_codes()]
    if name == "commands":
        return [[int(c.type)] + [v2(x) for x in c] for c in n.commands()]
    if name == "to_path":
        p = n.to_path()
        return [v3(p.start), v3(p.end), [v3(v) for v in p.control_vertices()],
                [int(c) for c in p.command_codes()], len(p)]
    if name == "flags":
        return [bool(n.has_sub_paths), bool(n.is_closed), bool(n.has_lines), bool(n.has_curves)]
    if name == "extents":
        lo, hi = n.extents()
        return [v2(lo), v2(hi)]
    if name == "bbox":
        return bbox_out(n.bbox())
    if name == "transform":
        n.transform_inplace(Matrix44(op[1]))
        return path_state(n)
    if name == "sub_paths":
        return [path_state(s) for s in n.sub_paths()]
    if name == "has_cw":
        return bool(n.has_clockwise_orientation())
    if name == "reverse":
        n.reverse()
        return path_state(n)
    if name == "clockwise":
        n.clockwise()
        return path_state(n)
    if name == "counter_clockwise":
        n.counter_clockwise()
        return path_state(n)
    if name == "flatten":
        return [v2(v) for v in n.flattening(op[1], op[2])]
    if name == "extend":
        n.extend([build_path(s) for s in op[1]])
        return path_state(n)
    raise AssertionError(name)


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    if fn in ("points2d", "points3d"):
        dim = 2 if fn == "points2d" else 3
        obj = make_points(fn, a[0])
        return run_ops(lambda o, op: points_op(o, op, dim), obj, a[1])
    if fn == "path":
        return run_ops(path_op, build_path(a[0]), a[1])
    if fn == "concat":
        try:
            return path_state(NumpyPath2d.concatenate([build_path(s) for s in a[0]]))
        except Exception as e:  # noqa: BLE001
            return {"error": type(e).__name__}
    if fn == "single_paths":
        try:
            return [path_state(p) for p in single_paths([build_path(s) for s in a[0]])]
        except Exception as e:  # noqa: BLE001
            return {"error": type(e).__name__}
    raise AssertionError(fn)


@pytest.mark.parametrize("group", list(GROUPS))
def test_npshapes_parity(group, tmp_path):
    assert GROUPS[group], group
    assert_parity(GROUPS[group], python_expected, tmp_path, PKG, BIN)


def test_error_names_are_exercised(tmp_path):
    """Guard against vacuous error coverage: the oracle really raises these."""
    seen: set[str] = set()
    for cases in GROUPS.values():
        for c in cases:
            res = python_expected(c)
            items = res if isinstance(res, list) else [res]
            for r in items:
                if isinstance(r, dict) and "error" in r:
                    seen.add(r["error"])
    assert {"EmptyShapeError", "IndexError", "TypeError", "ValueError"} <= seen, seen
    assert EmptyShapeError.__name__ in seen


def test_transform_pure_python_fallback_isclose(tmp_path):
    """Pure-Python Matrix44 (np.matmul) vs Rust: isclose(rel 1e-12) only.

    Evidence for the exactness boundary: np.matmul/BLAS reorders the sums, the
    result is not bit-identical to the Cython/Rust scalar loop.
    """
    from ezdxf.math._matrix44 import Matrix44 as PyMatrix44

    cases = []
    for i in range(150):
        n = rnd.randint(1, 20)
        dim = rnd.choice((2, 3))
        cases.append({
            "id": f"fb:{i}", "fn": "points2d" if dim == 2 else "points3d",
            "args": [[rpt(dim, 1e3) for _ in range(n)], [["transform", mat16("rand")]]],
        })
    actual = run_rust_runner(cases, tmp_path, PKG, BIN)
    exact = 0
    for c in cases:
        dim = 2 if c["fn"] == "points2d" else 3
        pts, ops = c["args"]
        arr = NumpyPoints2d([Vec2(*p) for p in pts]) if dim == 2 else NumpyPoints3d(pts)
        PyMatrix44(ops[0][1]).transform_array_inplace(arr.np_vertices(), dim)
        want = arr.np_vertices().tolist()
        got = actual[c["id"]][0]
        flat_w = [x for r in want for x in r]
        flat_g = [x for r in got for x in r]
        assert len(flat_w) == len(flat_g)
        exact += flat_w == flat_g
        for w, g in zip(flat_w, flat_g):
            assert math.isclose(w, g, rel_tol=1e-12, abs_tol=1e-9), (c["id"], w, g)
    # informational: the fallback is generally NOT bit-identical
    print(f"pure-python fallback bit-exact in {exact}/{len(cases)} cases")


def test_boundingbox_types_unused():
    # BoundingBox/BoundingBox2d are only used through shape.bbox()
    assert BoundingBox2d and BoundingBox
