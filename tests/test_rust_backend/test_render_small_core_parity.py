# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: small pure render/math modules against Rust.

Covers `ezdxf.math.shape.Shape2d` (test_705), `random_2d_path` /
`random_3d_path` (test_706, seeded with `random.seed`) and
`LineTypeRenderer` (test_709). Stateful objects cross as op-scripts.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Vec3
from ezdxf.math.shape import Shape2d
from ezdxf.render import random_2d_path, random_3d_path
from ezdxf.render.linetypes import LineTypeRenderer

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def L2(v):
    return [v.x, v.y]


def L3(v):
    return [v.x, v.y, v.z]


# ---- Shape2d -------------------------------------------------------------
SQUARE = [[0, 0], [1, 0], [1, 1], [0, 1]]
rng = random.Random(7)
RND = [[rng.uniform(-10, 10), rng.uniform(-10, 10)] for _ in range(9)]

case("shape_ops", SQUARE, [["len"], ["get", 0], ["get", 2], ["get", -1], ["get", 4],
                           ["get", -5], ["append", [3, 3]], ["get", -1], ["vertices"]])
case("shape_ops", SQUARE, [["translate", [1, 0]], ["get", 0], ["get", 2]])
case("shape_ops", SQUARE, [["scale", 2, 3], ["vertices"]])
case("shape_ops", SQUARE, [["scale_uniform", 1.5], ["vertices"]])
case("shape_ops", SQUARE, [["rotate", 90], ["vertices"], ["rotate", 90], ["vertices"]])
case("shape_ops", SQUARE, [["translate", [2, 2]], ["rotate", 90, [2, 2]], ["vertices"]])
case("shape_ops", SQUARE, [["rotate_rad", 0.3, [1.5, -2]], ["vertices"]])
case("shape_ops", RND, [["rotate", 33.3, [0.1, 0.2]], ["scale", 1.1, 0.7],
                        ["translate", [0.3, -0.9]], ["vertices"]])
case("shape_ops", RND, [["rotate_rad", 2.1], ["vertices"]])
for sl in ([None, None, None], [1, 3, None], [-2, None, None], [None, None, -1],
           [3, 0, -1], [None, -10, -2], [10, None, None], [0, 4, 2], [-100, 100, 1]):
    case("shape_ops", SQUARE, [["slice", *sl]])
case("shape_ops", SQUARE, [["slice", None, None, 0]])
case("shape_ops", [], [["len"], ["vertices"], ["translate", [1, 1]], ["vertices"],
                       ["extend", [[1, 2], [3, 4]]], ["vertices"], ["get", 0]])
case("shape_ops", SQUARE, [["offset", 0.5, False], ["offset", 0.5, True],
                           ["offset", -0.25, True], ["convex_hull"]])
case("shape_ops", RND, [["offset", 0.3, False], ["offset", 0.3, True], ["convex_hull"]])
case("shape_ops", [[0, 0]], [["offset", 1, False]])
case("shape_ops", [[0, 0], [1, 1]], [["convex_hull"]])
case("shape_ops", [[0, 0], [1, 0], [2, 0], [1, 1]], [["convex_hull"]])

# ---- random paths -------------------------------------------------------
for seed in (0, 1, 2, 42, 12345, 2**40 + 5, 2**63 + 11):
    case("random_2d_path", seed, 100, 1.0, math.pi / 2, 20)
    case("random_3d_path", seed, 100, 1.0, math.pi / 2, math.pi / 8, 20)
for seed in range(3, 10):
    case("random_2d_path", seed, 37, 2.5, 1.0, 7)
    case("random_3d_path", seed, 41, 0.5, 2.0, 0.4, 9)
case("random_2d_path", 5, 0, 1.0, 1.0, 20)
case("random_3d_path", 5, 10, 1.0, 1.0, 1.0, 0)
case("random_2d_path", 5, 10, 1.0, 1.0, 0)

# ---- LineTypeRenderer ---------------------------------------------------
PATTERNS = [[], [1], [1, 1], [2.0, 0.2, 0.1, 0.2], [0.0, 1.0], [0.5, 0.25, 0.0, 0.25],
            [0.3, 0.7]]
for dashes in PATTERNS:
    case("linetype_ops", dashes, [["segment", [0, 0, 0], [5, 0, 0]],
                                  ["segment", [0, 0, 0], [0, 0, 0]],
                                  ["segment", [1, 2, 3], [4.7, -2.2, 9.1]],
                                  ["segment", [0, 0, 0], [20, 0, 0]],
                                  ["segments", [[0, 0, 0], [1.3, 0, 0], [1.3, 2.9, 0],
                                                [-3, 2.9, 1.1]]]])
case("linetype_ops", [1, 1], [["segment", [0, 0, 0], [2, 0, 0]]])
case("linetype_ops", [1, 1], [["segment", [0, 0, 0], [4, 0, 0]]])
case("linetype_ops", [2.0, 0.2, 0.1, 0.2], [["segment", [0, 0, 0], [20, 0, 0]]])
# State after error: a failed op must not discard earlier output or mutate dash state.
case("linetype_ops", [2, 1], [
    ["segment", [0, 0, 0], [1, 0, 0]],      # consumes 1 of 2-unit dash
    ["segment", [0, 0, 0], [1e18, 0, 0]],    # ValueError: piece limit, state unchanged
    ["segment", [0, 0, 0], [1, 0, 0]],      # continues from remaining 1-unit dash
])
case("linetype_ops", [2, 1], [
    ["segment", [0, 0, 0], [1, 0, 0]],      # consumes 1 of 2-unit dash
    ["segments", [[0, 0, 0], [1, 0, 0], [1e18, 0, 0]]],  # first pair mutates, second errors
    ["segment", [0, 0, 0], [1, 0, 0]],      # sees state after first pair of failed segments
])
rng = random.Random(99)
for _ in range(40):
    dashes = [rng.choice([0.0, rng.uniform(0.01, 2)]) for _ in range(rng.choice([2, 4, 6]))]
    if sum(dashes) == 0:
        continue
    verts = [[rng.uniform(-5, 5) for _ in range(3)] for _ in range(4)]
    case("linetype_ops", dashes, [["segments", verts], ["segment", verts[0], verts[3]]])


def _shape_expected(a):
    s = Shape2d(a[0])
    out = []
    for op in a[1]:
        n = op[0]
        try:
            if n == "translate":
                s.translate(tuple(op[1])); out.append(None)
            elif n == "scale":
                s.scale(op[1], op[2]); out.append(None)
            elif n == "scale_uniform":
                s.scale_uniform(op[1]); out.append(None)
            elif n == "rotate":
                s.rotate(op[1], tuple(op[2]) if len(op) > 2 else None); out.append(None)
            elif n == "rotate_rad":
                s.rotate_rad(op[1], tuple(op[2]) if len(op) > 2 else None); out.append(None)
            elif n == "append":
                s.append(tuple(op[1])); out.append(None)
            elif n == "extend":
                s.extend([tuple(p) for p in op[1]]); out.append(None)
            elif n == "len":
                out.append(len(s))
            elif n == "vertices":
                out.append([L2(v) for v in s.vertices])
            elif n == "get":
                out.append(L2(s[op[1]]))
            elif n == "slice":
                out.append([L2(v) for v in s[slice(op[1], op[2], op[3])]])
            elif n == "offset":
                out.append([L2(v) for v in s.offset(op[1], op[2]).vertices])
            elif n == "convex_hull":
                out.append([L2(v) for v in s.convex_hull().vertices])
            else:
                raise AssertionError(op)
        except (ValueError, IndexError, ArithmeticError, TypeError) as e:
            out.append({"error": type(e).__name__})
    return out


def _segs(it):
    return [[L3(p), L3(q)] for p, q in it]


def _linetype_expected(a):
    r = LineTypeRenderer(a[0])
    out = [{"is_solid": r.is_solid}]
    for op in a[1]:
        try:
            if op[0] == "segment":
                out.append(_segs(r.line_segment(Vec3(op[1]), Vec3(op[2]))))
            else:
                out.append(_segs(r.line_segments([Vec3(v) for v in op[1]])))
        except (ValueError, IndexError, ArithmeticError, TypeError) as e:
            out.append({"error": type(e).__name__})
    return out


def _path_expected(fn, a):
    random.seed(a[0])
    try:
        if fn == "random_2d_path":
            return [L2(v) for v in random_2d_path(*a[1:])]
        return [L3(v) for v in random_3d_path(*a[1:])]
    except ZeroDivisionError as e:
        return {"error": type(e).__name__}


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    if fn == "shape_ops":
        return _shape_expected(a)
    if fn == "linetype_ops":
        return _linetype_expected(a)
    return _path_expected(fn, a)


def test_render_small_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
