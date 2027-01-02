# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream test_658_bevel_tools (inscribe_circle_tangent_length,
bending_angle, chamfer, chamfer2, fillet, polygonal_fillet).

Python (Cython) is the oracle. Every upstream parametrisation is a case; the
approx/close_vectors literals of upstream are replaced by exact equality with
the oracle. Paths are compared as {start, commands}; flattening is compared
through a `path` script on the Rust side fed with the Python path commands.
Nothing is left unported.
"""
from __future__ import annotations

import math

from ezdxf.math import X_AXIS, Y_AXIS, Z_AXIS, Vec3
from ezdxf.math.construct3d import bending_angle, inscribe_circle_tangent_length
from ezdxf.path import tools

from ._bridge import assert_parity
from .test_path_core_parity import enc, v

PATH_CASES: list[dict] = []
MATH_CASES: list[dict] = []


def pcase(fn, *args):
    PATH_CASES.append({"id": f"{fn}:{len(PATH_CASES)}", "fn": fn, "args": list(args)})


def mcase(fn, *args):
    MATH_CASES.append({"id": f"{fn}:{len(MATH_CASES)}", "fn": fn, "args": list(args)})


def L(*pts):
    return [[float(x), float(y), 0.0] for x, y in pts]


def vl(pts):
    return [Vec3(p) for p in pts]


AX = {"x": [1, 0, 0], "y": [0, 1, 0], "z": [0, 0, 1]}

# TestInscribeCircle
for d1, d2, r in [("x", "y", 0.0), ("x", "x", 1.0), ("x", "-x", 1.0)]:
    a, b = AX[d1.lstrip("-")], AX[d2.lstrip("-")]
    if d2.startswith("-"):
        b = [-c for c in b]
    mcase("inscribe_circle_tangent_length", a, b, r)
for a1, a2 in [("x", "y"), ("x", "z"), ("y", "x"), ("y", "z")]:
    for r in (1.0, -1.0, 2.0, -2.0):
        mcase("inscribe_circle_tangent_length", AX[a1], AX[a2], r)
mcase("inscribe_circle_tangent_length", [1, 0, 0], [1, 1, 0], 1.0)

# test_bending_angle
mcase("bending_angle", AX["x"], AX["y"], [0, 0, 1])
mcase("bending_angle", AX["x"], AX["y"], [0, 0, -1])
mcase("bending_angle", AX["x"], AX["z"], [0, 1, 0])
mcase("bending_angle", AX["x"], AX["z"], [0, -1, 0])
_b = Vec3(0, 1, 1)
_n = X_AXIS.cross(_b)
mcase("bending_angle", AX["x"], [0, 1, 1], [_n.x, _n.y, _n.z])
mcase("bending_angle", AX["x"], [0, 1, 1], [-_n.x, -_n.y, -_n.z])

COLINEAR = [L((0, 0), (5, 0), (10, 0)), L((0, 0), (5, 0), (0, 0))]
ONE = L((0, 0), (5, 0), (5, 5))
TWO = L((0, 0), (5, 0), (5, 5), (10, 5))
TWO_FILLET = [[-5.0, 0.0, 0.0], [0.0, 0.0, 0.0], [-5.0, -5.0, 0.0]]
FILLET135 = [[-5.0, 0.0, 0.0], [0.0, 0.0, 0.0], [-5.0, 5.0, 0.0]]
TOO_FEW = [[[0, 0, 0], [0, 0, 0]]]

# (fn, points, extra args, flatten (distance, segments))
# Flattening now validates that distance is positive before iterating, so use
# the upstream test_658 value 0.1 instead of 0 for line-only paths.
SPECS: list[tuple] = []
for pts in TOO_FEW:
    SPECS += [("chamfer", pts, [1.0], (0.1, 4)), ("chamfer2", pts, [1.0, 1.0], (0.1, 4)),
              ("fillet", pts, [1.0], (0.1, 4)), ("polygonal_fillet", pts, [1.0, 32], (0.1, 4))]
for pts in COLINEAR:
    SPECS += [("chamfer", pts, [1.0], (0.1, 4)), ("chamfer2", pts, [1.0, 1.0], (0.1, 4)),
              ("fillet", pts, [1.0], (0.1, 4)), ("polygonal_fillet", pts, [1.0, 32], (0.1, 4))]
SPECS += [
    ("chamfer", ONE, [1.0], (0.1, 4)),
    ("chamfer", TWO, [1.0], (0.1, 4)),
    ("chamfer2", ONE, [1.0, 1.0], (0.1, 4)),
    ("chamfer2", TWO, [0.5, 0.5], (0.1, 4)),
    ("fillet", TWO_FILLET, [1.0], (1, 16)),
    ("fillet", FILLET135, [1.0], (1, 16)),
]
for count in (0, 1, 4, 16, 32):
    SPECS.append(("polygonal_fillet", ONE, [1, count], (0.1, 4)))

for fn, pts, extra, (dist, seg) in SPECS:
    pcase(fn, pts, *extra)
    pcase("flat_" + fn, pts, extra, dist, seg)


def cmd_ops(p):
    ops = []
    for c in enc(p)["commands"]:
        name = {1: "line_to", 4: "move_to", 2: "curve3_to", 3: "curve4_to"}[c[0]]
        ops.append([name, *c[1:]])
    return ops


def path_expected(c):
    fn, a = c["fn"], c["args"]
    try:
        return enc(getattr(tools, fn)(vl(a[0]), *a[1:]))
    except Exception as e:
        return {"error": type(e).__name__}


def _flat_case(c):
    """Python path -> script case for the Rust runner, plus the oracle value."""
    fn, a = c["fn"][5:], c["args"]
    try:
        p = getattr(tools, fn)(vl(a[0]), *a[1])
    except Exception as e:
        return None, {"error": type(e).__name__}
    pts = [v(q) for q in p.flattening(a[2], a[3])]
    start = v(p.start)
    return {"id": c["id"], "fn": "path", "args": [start, cmd_ops(p) + [["flattening", a[2], a[3]]]]}, \
        {"path": enc(p), "out": [pts]}


def test_bevel_math_parity(tmp_path):
    def expected(c):
        a = c["args"]
        try:
            if c["fn"] == "inscribe_circle_tangent_length":
                return inscribe_circle_tangent_length(Vec3(a[0]), Vec3(a[1]), a[2])
            return bending_angle(*[Vec3(x) for x in a])
        except Exception as e:
            return {"error": type(e).__name__}

    assert_parity(MATH_CASES, expected, tmp_path, "dxf-math", "math_runner")


def test_bevel_path_parity(tmp_path):
    plain = [c for c in PATH_CASES if not c["fn"].startswith("flat_")]
    assert_parity(plain, path_expected, tmp_path, "dxf-path", "path_runner")


def test_bevel_flattening_parity(tmp_path):
    cases, want = [], {}
    for c in PATH_CASES:
        if not c["fn"].startswith("flat_"):
            continue
        rc, w = _flat_case(c)
        if rc is None:
            continue
        cases.append(rc)
        want[c["id"]] = w
    assert cases
    assert_parity(cases, lambda c: want[c["id"]], tmp_path, "dxf-path", "path_runner")


def test_upstream_literals():
    # sanity of the oracle values behind upstream's approx asserts
    assert math.isclose(inscribe_circle_tangent_length(X_AXIS, Vec3(1, 1, 0), 1.0), 2.41421356237309515)
    assert math.isclose(bending_angle(X_AXIS, Y_AXIS, normal=Z_AXIS), math.pi / 2)
