# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ConstructionArc` against Rust (mirrors `test_645_construction_arc.py`).

Python is the oracle, exception classes are compared by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import ConstructionArc, ConstructionCircle, ConstructionLine, ConstructionRay, Vec2
from ezdxf.math.line import ParallelRaysError

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"arc:{len(CASES)}", "fn": "arc", "args": list(args)})


rnd = random.Random(44)
SPECS = [
    [[0, 0], 1, 0, 360],
    [[0, 0], 2, 30, 120],
    [[0, 0], 2, 300, 60],
    [[1, 1], 3, 90, 270],
    [[0, 0], 1, 45, 45],
    [[0, 0], 1, 10, 350, False],
    [[2, -1], 0, 0, 90],
    [[2, -1], -2, 0, 90],
    [[0, 0], 1, -90, 90],
]
for _ in range(6):
    SPECS.append([[rnd.uniform(-3, 3), rnd.uniform(-3, 3)], rnd.uniform(0.5, 4), rnd.uniform(0, 360), rnd.uniform(0, 360)])
OPS = [[], [["translate", 1, -2]], [["scale_uniform", 2.5]], [["rotate_z", 47]], [["rotate_z", -400], ["translate", 0.1, 0.2]]]
RAYS = [
    {"p1": [0, 0], "p2": [1, 1], "angle": None},
    {"p1": [0, 0], "p2": [1, 0], "angle": None},
    {"p1": [0, 0], "p2": [0, 1], "angle": None},
    {"p1": [-3, 1], "p2": None, "angle": 0.4},
]
LINES = [[[-5, 0], [5, 0]], [[0, -5], [0, 5]], [[-5, -5], [5, 5]], [[1, 1], [2, 2]]]
CIRCLES = [[[0, 0], 1], [[1, 0], 1], [[1, 1], 2.5], [[3, 0], 1]]
OTHER_ARCS = [[[1, 0], 1, 0, 360], [[0, 0], 2, 0, 180], [[1, 1], 3, 100, 260]]

for spec in SPECS:
    for ops in OPS:
        for q in ("props", "bounding_box", "main_axis_points"):
            case(spec, ops, q)
        for n in (2, 3, 7):
            case(spec, ops, "angles", n)
        case(spec, ops, "angles", 1)
        for s in (0.1, 0.01, 5.0):
            case(spec, ops, "flattening", s)
        case(spec, ops, "vertices", [0, 45.5, 359])
        case(spec, ops, "tangents", [0, 45.5, 359])
        for r in RAYS:
            case(spec, ops, "intersect_ray", r)
        for ln in LINES:
            case(spec, ops, "intersect_line", ln)
        for c in CIRCLES:
            case(spec, ops, "intersect_circle", c)
        for o in OTHER_ARCS:
            case(spec, ops, "intersect_arc", o)

for start, end in (([0, 0], [2, 0]), ([1, 1], [1, 1]), ([0, 0], [1, 2]), ([-2, 3], [4, -1])):
    for ang in (90, 180, 45, -60, 0, 360):
        for ccw in (True, False):
            case("from_2p_angle", start, end, ang, ccw)
    for r in (1, 2, 5, 0, -1):
        for ccw in (True, False):
            for left in (True, False):
                case("from_2p_radius", start, end, r, ccw, left)
    for d in ([1, 1], [0, 3], [2, 0], [0, 0], [1, -1]):
        for ccw in (True, False):
            case("from_3p", start, end, d, ccw)


def _v(value):
    if isinstance(value, Vec2):
        return [value.x, value.y]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _arc_json(a):
    return [_v(a.center), a.radius, a.start_angle, a.end_angle]


def _ray(spec):
    return ConstructionRay(spec["p1"], spec["p2"], spec["angle"])


def _dispatch(a):
    if a[0] == "from_2p_angle":
        return _arc_json(ConstructionArc.from_2p_angle(*a[1:]))
    if a[0] == "from_2p_radius":
        return _arc_json(ConstructionArc.from_2p_radius(*a[1:]))
    if a[0] == "from_3p":
        return _arc_json(ConstructionArc.from_3p(*a[1:]))
    spec = a[0]
    arc = ConstructionArc(*spec)
    for name, *vals in a[1]:
        if name == "translate":
            arc.translate(*vals)
        elif name == "scale_uniform":
            arc.scale_uniform(*vals)
        elif name == "rotate_z":
            arc.rotate_z(*vals)
    q = a[2]
    if q == "props":
        return [
            _arc_json(arc), _v(arc.start_point), _v(arc.end_point), arc.is_passing_zero,
            arc.angle_span, arc.start_angle_rad, arc.end_angle_rad,
        ]
    if q == "bounding_box":
        bb = arc.bounding_box
        return [_v(bb.extmin), _v(bb.extmax)]
    if q == "main_axis_points":
        return _v(list(arc.main_axis_points()))
    if q == "angles":
        return list(arc.angles(a[3]))
    if q == "vertices":
        return _v(list(arc.vertices(a[3])))
    if q == "tangents":
        return _v(list(arc.tangents(a[3])))
    if q == "flattening":
        return _v(list(arc.flattening(a[3])))
    if q == "intersect_ray":
        return _v(list(arc.intersect_ray(_ray(a[3]))))
    if q == "intersect_line":
        return _v(list(arc.intersect_line(ConstructionLine(*a[3]))))
    if q == "intersect_circle":
        return _v(list(arc.intersect_circle(ConstructionCircle(*a[3]))))
    if q == "intersect_arc":
        return _v(list(arc.intersect_arc(ConstructionArc(*a[3]))))
    raise AssertionError(q)


def python_expected(c: dict):
    try:
        return _dispatch(c["args"])
    except ParallelRaysError:
        return {"error": "ParallelRaysError"}
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ArithmeticError:
        return {"error": "ArithmeticError"}
    except ValueError:
        return {"error": "ValueError"}


def test_arc_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
