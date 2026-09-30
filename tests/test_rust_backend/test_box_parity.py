# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ConstructionBox` against Rust (mirrors `test_643_construction_box.py`).

Each case builds a box, applies a mutation sequence (translate/expand/scale/
rotate and the property setters), then runs one query.
"""

from __future__ import annotations

import random

from ezdxf.math import ConstructionBox, ConstructionLine, Vec2

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"box:{len(CASES)}", "fn": "box", "args": list(args)})


rnd = random.Random(33)
SPECS = [
    [[0, 0], 1, 1, 0],
    [[0, 0], 4, 2, 0],
    [[1, 2], 4, 2, 30],
    [[-3, 1], 2, 6, 90],
    [[0, 0], -4, -2, 45],
    [[2, 2], 3, 3, 12.5],
    [[0, 0], 0, 2, 10],
]
for _ in range(6):
    SPECS.append([[rnd.uniform(-4, 4), rnd.uniform(-4, 4)], rnd.uniform(0.5, 5), rnd.uniform(0.5, 5), rnd.uniform(0, 180)])
OPS = [
    [],
    [["translate", 1, -2]],
    [["expand", 1, 2]],
    [["expand", -10, 1]],
    [["scale", 2, 0.5]],
    [["rotate", 33]],
    [["set_center", 5, 5], ["set_width", -3], ["set_height", 2], ["set_angle", 60]],
    [["rotate", 10], ["translate", 1, 1], ["scale", -1, 3]],
]
POINTS = [[0, 0], [1, 1], [0.9, 0.2], [3, 3], [-2, 0.1], [2, 1], [1.5, 0.5]]
LINES = [[[-5, 0], [5, 0]], [[0, -5], [0, 5]], [[-5, -5], [5, 5]], [[-9, 9], [9, 9]], [[1, 1], [3, 3]]]

for spec in SPECS:
    for ops in OPS:
        case("new", spec, ops, "state")
        case("new", spec, ops, "corners")
        case("new", spec, ops, "bounding_box")
        for p in POINTS:
            case("new", spec, ops, "is_inside", p)
        for line in LINES:
            case("new", spec, ops, "intersect", line)
        for other in SPECS[:4]:
            case("new", spec, ops, "is_overlapping", other)
            case("new", spec, ops, "is_any_corner_inside", other)
for p1, p2 in (([0, 0], [4, 2]), ([4, 2], [0, 0]), ([1, 1], [1, 1]), ([-2, 3], [5, -1])):
    case("from_points", [p1, p2], [], "state")
    case("from_points", [p1, p2], [["rotate", 20]], "corners")


def _v(value):
    if isinstance(value, Vec2):
        return [value.x, value.y]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _build(a):
    if a[0] == "from_points":
        box = ConstructionBox.from_points(*a[1])
    else:
        box = ConstructionBox(*a[1])
    for name, *vals in a[2]:
        if name == "translate":
            box.translate(*vals)
        elif name == "expand":
            box.expand(*vals)
        elif name == "scale":
            box.scale(*vals)
        elif name == "rotate":
            box.rotate(vals[0])
        elif name == "set_center":
            box.center = (vals[0], vals[1])
        elif name == "set_width":
            box.width = vals[0]
        elif name == "set_height":
            box.height = vals[0]
        elif name == "set_angle":
            box.angle = vals[0]
    return box


def python_expected(c: dict):
    a = c["args"]
    box = _build(a)
    query = a[3]
    if query == "state":
        return [_v(box.center), box.width, box.height, box.angle, box.incircle_radius, box.circumcircle_radius]
    if query == "corners":
        return _v(list(box.corners))
    if query == "bounding_box":
        bb = box.bounding_box
        return [_v(bb.extmin), _v(bb.extmax)]
    if query == "is_inside":
        return box.is_inside(a[4])
    if query == "is_overlapping":
        return box.is_overlapping(ConstructionBox(*a[4]))
    if query == "is_any_corner_inside":
        return box.is_any_corner_inside(ConstructionBox(*a[4]))
    if query == "intersect":
        return _v(box.intersect(ConstructionLine(*a[4])))
    raise AssertionError(query)


def test_box_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
