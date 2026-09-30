# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ConstructionRay / ConstructionLine / ConstructionCircle and
`offset_vertices_2d` against Rust.

Mirrors `test_641_construction_ray.py`, `test_642_construction_line.py`,
`test_644_construction_circle.py` and `test_646_offset_vertices_2d.py`.
Python is the oracle, exception classes are compared by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import ConstructionCircle, ConstructionLine, ConstructionRay, Vec2
from ezdxf.math import offset_vertices_2d
from ezdxf.math.line import ParallelRaysError

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


rnd = random.Random(21)


def rp():
    return [round(rnd.uniform(-6, 6), 3), round(rnd.uniform(-6, 6), 3)]


def rspec(p1, p2=None, angle=None):
    return {"p1": p1, "p2": p2, "angle": angle}


RAYS = [
    rspec([0, 0], [1, 1]),
    rspec([0, 0], [1, 0]),
    rspec([0, 0], [0, 1]),
    rspec([1, 1], [-3, 2]),
    rspec([2, 2], None, math.pi / 2),
    rspec([2, 2], None, 0.0),
    rspec([-1, 4], None, 2.0),
    rspec([0, 0], [1e-13, 5]),
    rspec([0, 0], [1, 1]),
    rspec([0, 1], [1, 2]),
    rspec([3, 0], None, -0.7),
]
for _ in range(12):
    RAYS.append(rspec(rp(), rp()))
case("ray", rspec([0, 0], [0, 0]), "props")
case("ray", rspec([0, 0]), "props")
for r in RAYS:
    case("ray", r, "props")
    case("ray", r, "xof", 1.5)
    case("ray", r, "yof", 1.5)
    case("ray", r, "orthogonal", [1, 2])
    for other in RAYS[:9]:
        case("ray", r, "intersect", other)
        case("ray", r, "is_parallel", other)
        case("ray", r, "bisectrix", other)

LINES = [
    [[0, 0], [4, 4]],
    [[4, 4], [0, 0]],
    [[0, 4], [4, 0]],
    [[0, 0], [4, 0]],
    [[1, 0], [1, 5]],
    [[2, 2], [2, 2]],
    [[1, 1], [5, 2]],
]
for _ in range(6):
    LINES.append([rp(), rp()])
for ln in LINES:
    for op in ("sorted_points", "length", "midpoint", "is_vertical", "is_horizontal"):
        case("line", ln, op)
    case("line", ln, "ray")
    for p in ([1, 1], [2, 2], [9, 9], [0, 0], [-1, 3]):
        case("line", ln, "inside_bounding_box", p)
        case("line", ln, "is_point_left_of_line", p, False)
        case("line", ln, "is_point_left_of_line", p, True)
    for other in LINES[:7]:
        case("line", ln, "intersect", other)

CIRCLES = [([0, 0], 1), ([0, 0], 2), ([1, 0], 1), ([3, 0], 1), ([0.5, 0], 0.5), ([1, 1], 3.5), ([0, 0], 0), ([0, 0], -1)]
for c in CIRCLES:
    case("circle", list(c), "bounding_box")
    for angle in (0.0, 1.1, -2.0, math.pi):
        case("circle", list(c), "point_at", angle)
        case("circle", list(c), "tangent", angle)
    for p in ([0.5, 0.5], [3, 0], [1, 0], [0, 0]):
        case("circle", list(c), "inside", p)
    for s in (0.1, 0.01, 5.0):
        case("circle", list(c), "flattening", s)
    for r in RAYS[:9]:
        case("circle", list(c), "intersect_ray", r)
    for ln in LINES[:6]:
        case("circle", list(c), "intersect_line", ln)
    for other in CIRCLES[:6]:
        case("circle", list(c), "intersect_circle", list(other))
case("circle", "from_3p", [0, 0], [1, 0], [0, 1])
case("circle", "from_3p", [0, 0], [1, 0], [2, 0])
case("circle", "from_3p", [1, 1], [4, 2], [-2, 5])
for _ in range(6):
    case("circle", "from_3p", rp(), rp(), rp())

SHAPES = [
    [[0, 0], [2, 0]],
    [[0, 0], [0, 2]],
    [[0, 0], [1, 0], [2, 0]],
    [[0, 0], [0, 1], [0, 2]],
    [[0, 0], [1, 1], [2, 0]],
    [[0, 0], [4, 0], [4, 4], [0, 4]],
    [[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]],
    [[0, 0], [4, 0], [2, 3]],
    [[0, 0], [2, 0], [4, 0], [4, 2], [0, 2]],
    [[0, 0]],
    [[0, 0], [1, 0], [0, 0]],
]
for shape in SHAPES:
    for off in (0, 0.5, -0.5, 1.0):
        for closed in (False, True):
            case("offset_vertices_2d", shape, off, closed)


def _v(value):
    if isinstance(value, Vec2):
        return [value.x, value.y]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _ray(spec):
    return ConstructionRay(spec["p1"], spec["p2"], spec["angle"])


def _ray_json(r):
    return {
        "location": _v(r.location),
        "direction": _v(r.direction),
        "angle": r.angle,
        "slope": r.slope,
        "is_vertical": r.is_vertical,
        "is_horizontal": r.is_horizontal,
    }


def _line(v):
    return ConstructionLine(v[0], v[1])


def _circle(v):
    return ConstructionCircle(v[0], v[1])


def _dispatch(fn, a):
    if fn == "ray":
        r = _ray(a[0])
        op = a[1]
        if op == "props":
            return _ray_json(r)
        if op == "intersect":
            return _v(r.intersect(_ray(a[2])))
        if op == "is_parallel":
            return r.is_parallel(_ray(a[2]))
        if op == "orthogonal":
            return _ray_json(r.orthogonal(a[2]))
        if op == "bisectrix":
            return _ray_json(r.bisectrix(_ray(a[2])))
        if op in ("yof", "xof"):
            return getattr(r, op)(a[2])
    if fn == "line":
        ln = _line(a[0])
        op = a[1]
        if op == "sorted_points":
            return _v(ln.sorted_points)
        if op == "ray":
            return _ray_json(ln.ray)
        if op in ("length", "midpoint"):
            return _v(getattr(ln, op)())
        if op in ("is_vertical", "is_horizontal"):
            return getattr(ln, op)
        if op == "inside_bounding_box":
            return ln.inside_bounding_box(a[2])
        if op == "intersect":
            return _v(ln.intersect(_line(a[2])))
        if op == "is_point_left_of_line":
            return ln.is_point_left_of_line(Vec2(a[2]), colinear=a[3])
    if fn == "circle":
        if a[0] == "from_3p":
            c = ConstructionCircle.from_3p(*a[1:])
            return [_v(c.center), c.radius]
        c = _circle(a[0])
        op = a[1]
        if op == "bounding_box":
            bb = c.bounding_box
            return [_v(bb.extmin), _v(bb.extmax)]
        if op == "point_at":
            return _v(c.point_at(a[2]))
        if op == "flattening":
            return _v(list(c.flattening(a[2])))
        if op == "inside":
            return c.inside(a[2])
        if op == "tangent":
            return _ray_json(c.tangent(a[2]))
        if op == "intersect_ray":
            return _v(c.intersect_ray(_ray(a[2])))
        if op == "intersect_line":
            return _v(c.intersect_line(_line(a[2])))
        if op == "intersect_circle":
            return _v(c.intersect_circle(_circle(a[2])))
    if fn == "offset_vertices_2d":
        return _v(list(offset_vertices_2d(a[0], a[1], a[2])))
    raise AssertionError((fn, a))


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        return _dispatch(fn, a)
    except ParallelRaysError:
        return {"error": "ParallelRaysError"}
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ArithmeticError:
        return {"error": "ArithmeticError"}
    except ValueError:
        return {"error": "ValueError"}


def test_constructions_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
