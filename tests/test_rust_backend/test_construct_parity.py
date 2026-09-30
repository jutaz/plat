# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.math._construct` against Rust.

Mirrors `test_608_intersection_line_line_2d`, `test_613_is_point_in_polygon_2d`,
`test_617_clockwise_orientation` and the mercator tools. Python is the oracle,
exceptions are compared by name.
"""

from __future__ import annotations

import random

from ezdxf.math import Vec2, Vec3, _construct as py

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


rnd = random.Random(11)
SQUARE = [(0, 0), (4, 0), (4, 4), (0, 4)]
CONCAVE = [(0, 0), (4, 0), (4, 4), (2, 1), (0, 4)]
for poly in (SQUARE, SQUARE[::-1], SQUARE + [(0, 0)], CONCAVE, CONCAVE[::-1], SQUARE[:2], []):
    case("has_clockwise_orientation", poly)

LINES = [
    ([(0, 0), (4, 4)], [(0, 4), (4, 0)]),
    ([(0, 0), (1, 1)], [(0, 4), (4, 0)]),
    ([(0, 0), (4, 0)], [(0, 1), (4, 1)]),
    ([(0, 0), (4, 0)], [(2, -1), (2, 1)]),
    ([(0, 0), (4, 0)], [(2, 1), (2, 3)]),
    ([(0, 0), (4, 4)], [(1, 1), (3, 3)]),
    ([(0, 0), (0, 0)], [(1, 1), (2, 3)]),
    ([(1, 1), (5, 2)], [(4, 1), (4, 9)]),
]
for l1, l2 in LINES:
    for virtual in (True, False):
        case("intersection_line_line_2d", l1, l2, virtual)
for _ in range(40):
    l1 = [(rnd.uniform(-9, 9), rnd.uniform(-9, 9)) for _ in range(2)]
    l2 = [(rnd.uniform(-9, 9), rnd.uniform(-9, 9)) for _ in range(2)]
    case("intersection_line_line_2d", l1, l2, False)
    case("intersection_line_line_2d", l1, l2, True)

RAYS = [
    ([[0, 0, 0], [1, 0, 0]], [[0, 0, 0], [0, 1, 0]]),
    ([[0, 0, 0], [1, 0, 0]], [[0, 1, 0], [1, 1, 0]]),
    ([[0, 0, 0], [1, 0, 0]], [[0, 1, 1], [0, 2, 1]]),
    ([[0, 0, 0], [1, 1, 1]], [[1, 0, 0], [0, 1, 1]]),
    ([[0, 0, 0], [0, 0, 0]], [[1, 0, 0], [0, 1, 1]]),
]
for r1, r2 in RAYS:
    case("intersection_ray_ray_3d", r1, r2)
for _ in range(20):
    r1 = [[rnd.uniform(-5, 5) for _ in range(3)] for _ in range(2)]
    r2 = [[rnd.uniform(-5, 5) for _ in range(3)] for _ in range(2)]
    case("intersection_ray_ray_3d", r1, r2)

for poly in (SQUARE, CONCAVE, SQUARE + [(0, 0)], SQUARE[:2]):
    for p in ((2, 2), (0, 0), (4, 2), (2, 0), (5, 5), (-1, 2), (2, 3), (3, 3), (2, 1), (2, 5)):
        case("is_point_in_polygon_2d", p, poly)
for _ in range(60):
    case(
        "is_point_in_polygon_2d",
        (rnd.uniform(-1, 5), rnd.uniform(-1, 5)),
        CONCAVE,
    )

for lon, lat in ((0, 0), (8.5, 47.3), (-122.4, 37.8), (179.9, -60.0), (12.3, 80.0), (-45.0, -1.5),
                  (15, 47), (-15, 47), (15, -47), (-15, -47)):
    case("gps_to_world_mercator", lon, lat)
    x, y = py.gps_to_world_mercator(lon, lat)
    case("world_mercator_to_gps", x, y)
    case("world_mercator_to_gps", x, y, 1e-3)


def _norm(value):
    if isinstance(value, (Vec2, Vec3)):
        return [value.x, value.y] if isinstance(value, Vec2) else [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_norm(v) for v in value]
    return value


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    v2 = Vec2.list
    v3 = Vec3.list
    try:
        if fn == "has_clockwise_orientation":
            return py.has_clockwise_orientation(a[0])
        if fn == "intersection_line_line_2d":
            return _norm(py.intersection_line_line_2d(v2(a[0]), v2(a[1]), a[2]))
        if fn == "intersection_ray_ray_3d":
            return _norm(list(py.intersection_ray_ray_3d(tuple(v3(a[0])), tuple(v3(a[1])))))
        if fn == "is_point_in_polygon_2d":
            return py.is_point_in_polygon_2d(Vec2(a[0]), v2(a[1]))
        if fn == "gps_to_world_mercator":
            return _norm(py.gps_to_world_mercator(*a))
        if fn == "world_mercator_to_gps":
            return _norm(py.world_mercator_to_gps(*a))
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    raise AssertionError(fn)


def test_construct_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
