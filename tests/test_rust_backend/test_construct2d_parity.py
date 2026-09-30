# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.math.construct2d` + `xround` (mirrors `test_600_base.py`).

Also covers `test_606_convexhull` via the `cx_set*` datasets. Python is the
oracle; exceptions are compared by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Vec2, Vec3, xround
from ezdxf.math import construct2d as py

from ._bridge import assert_parity

PI = math.pi
CASES: list[dict] = []


def _load_606_datasets():
    """Import the inline `cx_set*` point tables from `test_606_convexhull`."""
    import importlib.util
    from pathlib import Path

    path = Path(__file__).resolve().parent.parent / "test_06_math" / "test_606_convexhull.py"
    spec = importlib.util.spec_from_file_location("t606_convexhull", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return {name: module.import_asc_coords(__import__("io").StringIO(text)) for name, text in
            (("cx_set1", module.cx_set1), ("cx_set2", module.cx_set2), ("cx_set3", module.cx_set3))}


_T606 = _load_606_datasets()


def case(fn: str, *args, tag: str = "") -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}:{tag}", "fn": fn, "args": list(args)})


for value in (0.5, 1.5, 2.5, -0.5, -1.5, 3.14159, 1234.5678, -7.25, 0.0):
    for rounding in (0, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0):
        case("xround", value, rounding)
for f in (-2.0, -0.0, 0.0, 1e-300, 5.0):
    case("sign", f)
for v in (0.0, 30.5, 12.3456789, -12.5, 180.0, 359.999999):
    case("decdeg2dms", v)
for a, b in ((0, PI), (0, -PI), (PI, -PI), (0, 2 * PI), (1, 1), (-PI, -PI), (0.5, 7.0)):
    case("ellipse_param_span", a, b)
rnd = random.Random(7)
for _ in range(40):
    angle, s, e = (rnd.uniform(-10, 10) for _ in range(3))
    for ccw in (True, False):
        case("enclosing_angles", angle, s, e, ccw)
for angle, s, e in ((0, 0, 0), (PI, PI, PI), (0.5, 0.0, PI), (PI, 0, PI), (0, 0, PI), (PI, PI, 0)):
    case("enclosing_angles", angle, s, e, True)
    case("enclosing_angles", angle, s, e, False)
    case("enclosing_angles", angle, s, e, True, 1e-3)
LINES = [((0, 0), (10, 0)), ((0, 0), (10, 10)), ((1, 1), (1, 5)), ((2, 2), (2, 2))]
POINTS = [(5, 0), (5, 5), (-5, 5), (5, -5), (11, 0), (1, 3), (0, 0), (5, 1e-11)]
for s, e in LINES:
    for p in POINTS:
        for ray in (True, False):
            case("is_point_on_line_2d", p, s, e, ray)
        case("point_to_line_relation", p, s, e)
        for colinear in (False, True):
            case("is_point_left_of_line", p, s, e, colinear)
        case("distance_point_line_2d", p, s, e)
case("circle_radius_3p", [0, 0, 0], [1, 0, 0], [0, 1, 0])
case("circle_radius_3p", [0, 0, 0], [1, 0, 0], [2, 0, 0])
case("circle_radius_3p", [0, 0, 0], [2, 3, 1], [-4, 1, 5])
SQUARE = [(0, 0), (1, 0), (1, 1), (0, 1)]
case("area", [])
case("area", [(0, 0), (1, 1)])
case("area", SQUARE)
case("area", SQUARE + [(0, 0)])
case("area", SQUARE[::-1])
for n in (5, 9, 17, 130, 300):
    poly = [(math.cos(i * 2 * PI / n) * 3.3, math.sin(i * 2 * PI / n) * 1.7) for i in range(n)]
    case("area", poly, tag=str(n))
    case("area", [(rnd.uniform(-9, 9), rnd.uniform(-9, 9)) for _ in range(n)], tag=f"rnd{n}")
CONVEX = [(0, 0), (2, 0), (2, 2), (1, 3), (0, 2)]
CONCAVE = [(0, 0), (4, 0), (4, 4), (2, 1), (0, 4)]
for poly in (CONVEX, CONVEX[::-1], CONCAVE, [(0, 0), (1, 0)], SQUARE, SQUARE + [(0, 0)],
             [(0, 0), (1, 0), (2, 0), (2, 2), (0, 2)], [(0, 0), (0, 0), (1, 0), (1, 1)]):
    for strict in (False, True):
        case("is_convex_polygon_2d", poly, strict)
case("convex_hull_2d", [(0, 0), (1, 0), (1, 1), (0, 1), (0.5, 0.5)])
case("convex_hull_2d", [(0, 0), (1, 1)])
case("convex_hull_2d", [(0, 0), (0, 0), (1, 1), (1, 1)])
case("convex_hull_2d", [(0, 0), (1, 1), (2, 2), (3, 3)])
case("convex_hull_2d", [(rnd.uniform(-5, 5), rnd.uniform(-5, 5)) for _ in range(60)])
case("convex_hull_2d", [])
case("convex_hull_2d", [(0.0, 0.0), (0.0, 0.0)])
case("convex_hull_2d", [(0.0, 0.0)] * 4)
for _name in ("cx_set1", "cx_set2", "cx_set3"):
    case("convex_hull_2d", list(_T606[_name].values()))
case("closest_point", [0, 0, 0], [[3, 4, 0], [1, 1, 1], [-1, 0, 0]])
case("closest_point", [0, 0, 0], [[1, 0, 0], [0, 1, 0]])
case("closest_point", [0, 0, 0], [])


def _norm(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, Vec2):
        return [value.x, value.y]
    if isinstance(value, (tuple, list)):
        return [_norm(v) for v in value]
    if isinstance(value, bool):
        return value
    return value


def python_expected(c: dict):
    fn, args = c["fn"], c["args"]
    v2 = lambda p: Vec2(p)  # noqa: E731
    v3 = lambda p: Vec3(p)  # noqa: E731
    try:
        if fn == "xround":
            return float(xround(args[0], args[1]))
        if fn in ("sign", "decdeg2dms", "ellipse_param_span"):
            return _norm(getattr(py, fn)(*args))
        if fn == "enclosing_angles":
            return py.enclosing_angles(*args)
        if fn == "is_point_on_line_2d":
            return py.is_point_on_line_2d(v2(args[0]), v2(args[1]), v2(args[2]), *args[3:])
        if fn in ("point_to_line_relation", "is_point_left_of_line", "distance_point_line_2d"):
            return getattr(py, fn)(v2(args[0]), v2(args[1]), v2(args[2]), *args[3:])
        if fn == "circle_radius_3p":
            return py.circle_radius_3p(v3(args[0]), v3(args[1]), v3(args[2]))
        if fn == "area":
            return float(py.area(args[0]))
        if fn == "is_convex_polygon_2d":
            return py.is_convex_polygon_2d(Vec2.list(args[0]), strict=args[1])
        if fn == "convex_hull_2d":
            return _norm(py.convex_hull_2d(args[0]))
        if fn == "closest_point":
            return _norm(py.closest_point(args[0], args[1]))
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    raise AssertionError(fn)


def test_construct2d_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
