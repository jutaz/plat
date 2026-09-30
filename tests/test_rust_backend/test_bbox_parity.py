# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `BoundingBox` / `BoundingBox2d` against Rust (mirrors `test_640_bbox`).

Python is the oracle, exceptions are compared by name.
"""

from __future__ import annotations

import random

from ezdxf.math import BoundingBox, BoundingBox2d, Vec2, Vec3

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"bbox:{len(CASES)}", "fn": "bbox", "args": list(args)})


rnd = random.Random(77)


def rv(scale=5):
    return [round(rnd.uniform(-scale, scale), 3) for _ in range(3)]


BOXES = [
    None,
    [[0, 0, 0], [1, 1, 1]],
    [[1, 1, 1], [2, 2, 2]],
    [[0, 0, 0], [1, 1, 0]],
    [[-1, -2, -3], [4, 5, 6], [0, 0, 0]],
    [[0, 0, 0]],
    [[0.5, 0.5, 0.5], [3, 3, 3]],
] + [[rv() for _ in range(rnd.randint(1, 6))] for _ in range(4)]
OPS = [[], [["extend", [[9, 9, 9]]]], [["extend", []]], [["grow", 0.5]], [["grow", -0.1]], [["grow", -10]]]
POINTS = [[0, 0, 0], [0.5, 0.5, 0.5], [1, 1, 1], [1, 1, 2], [-5, 0, 0]]

for dim in (2, 3):
    for verts in BOXES:
        for ops in OPS:
            box = [dim, verts]
            case(box, ops, "state")
            for p in POINTS:
                case(box, ops, "inside", p)
            case(box, ops, "any_inside", POINTS)
            case(box, ops, "all_inside", POINTS)
            case(box, ops, "any_inside", [])
            case(box, ops, "all_inside", [])
            case(box, ops, "rect_vertices")
            if dim == 3:
                case(box, ops, "cube_vertices")
            for odim in (2, 3):
                for overts in BOXES[:8]:
                    other = [odim, overts]
                    for q in ("has_intersection", "has_overlap", "contains", "intersection", "union"):
                        case(box, ops, q, other)


def _make(spec):
    cls = BoundingBox2d if spec[0] == 2 else BoundingBox
    return cls(spec[1])


def _v(value, dim):
    return [value.x, value.y] if dim == 2 else [value.x, value.y, value.z]


def _box(b):
    if not b.has_data:
        return None
    dim = 2 if isinstance(b, BoundingBox2d) else 3
    return [_v(b.extmin, dim), _v(b.extmax, dim)]


def _dispatch(a):
    b = _make(a[0])
    dim = a[0][0]
    for name, val in a[1]:
        if name == "extend":
            b.extend(val)
        else:
            b.grow(val)
    q = a[2]
    if q == "state":
        return [
            _box(b), b.has_data, b.is_empty,
            _v(b.size, dim) if b.has_data else None,
            _v(b.center, dim) if b.has_data else None,
        ]
    if q in ("inside",):
        return b.inside(a[3])
    if q in ("any_inside", "all_inside"):
        return getattr(b, q)(a[3])
    if q == "rect_vertices":
        return [_v(v, 2) for v in b.rect_vertices()]
    if q == "cube_vertices":
        if dim == 2:
            raise AttributeError("2D")
        return [_v(v, 3) for v in b.cube_vertices()]
    other = _make(a[3])
    if q in ("has_intersection", "has_overlap", "contains"):
        return getattr(b, q)(other)
    return _box(getattr(b, q)(other))


def python_expected(c: dict):
    try:
        return _dispatch(c["args"])
    except AttributeError:
        return {"error": "AttributeError"}
    except ValueError:
        return {"error": "ValueError"}


def test_bbox_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
