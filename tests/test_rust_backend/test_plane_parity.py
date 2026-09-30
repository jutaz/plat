# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `Plane`, `split_polygon_by_plane` and the 3D polygon intersections.

Mirrors `test_616_plane`, `test_659_intersection_line_polygon_3d` and
`test_660_intersection_ray_polygon_3d`. Python is the oracle, exceptions are
compared by name.
"""

from __future__ import annotations

import random

from ezdxf.math import (
    Plane,
    Vec3,
    intersection_line_polygon_3d,
    intersection_ray_polygon_3d,
    split_polygon_by_plane,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


rnd = random.Random(78)


def rv(scale=5):
    return [round(rnd.uniform(-scale, scale), 3) for _ in range(3)]


SQUARE = [[-0.5, -0.5, 0], [0.5, -0.5, 0], [0.5, 0.5, 0], [-0.5, 0.5, 0]]
TRI = [[0, 0, 0], [4, 0, 0], [0, 3, 0]]
TILTED = [[0, 0, 0], [2, 0, 1], [2, 2, 0], [0, 2, 1]]
NONPLANAR = [[0, 0, 0], [2, 0, 0], [2, 2, 1], [0, 2, 0]]
POLYGONS = [SQUARE, TRI, TILTED, NONPLANAR, [rv(), rv(), rv()], [rv(), rv(), rv(), rv(), rv()]]

PLANES = [
    [[0, 0, 1], 0],
    [[1, 0, 0], 0],
    [[0, 0, 1], 2.5],
    [[1, 1, 1], -1],
    [[0, 0, 0], 0],
    [[1e-13, 0, 0], 1],
    [[5, 0, 0], 5],
] + [[[round(x, 3) for x in rv(2)], round(rnd.uniform(-3, 3), 3)] for _ in range(5)]

POINTS = [[0, 0, 0], [10, 0, 0], [0, 0, 5], [1, 2, 3], [-0.5, 0, 0], [5, 5, 5]] + [rv() for _ in range(4)]

for spec in PLANES:
    case("plane", spec, "spec")
    case("plane", spec, "vector")
    for p in POINTS:
        case("plane", spec, "signed_distance_to", p)
        case("plane", spec, "distance_to", p)
        case("plane", spec, "is_coplanar_vertex", [p, 1e-9])
        case("plane", spec, "is_coplanar_vertex", [p, 1e-3])
        case("plane", spec, "vertex_location_state", [p, 1e-9])
    for other in PLANES[:4]:
        case("plane", spec, "eq", other)
        case("plane", spec, "is_coplanar_plane", [other, 1e-9])
    for ln in [[[0, 0, -1], [0, 0, 1]], [[0, 0, 1], [0, 0, 2]], [[-1, -1, 0], [1, 1, 0]], [rv(), rv()]]:
        for coplanar in (True, False):
            case("plane", spec, "intersect_line", [ln[0], ln[1], coplanar, 1e-9])
    for o, d in [([0, 0, 5], [0, 0, -1]), ([0, 0, 5], [1, 0, 0]), ([1, 1, 1], [0, 0, 1]), [rv(), rv()]]:
        case("plane", spec, "intersect_ray", [o, d])

for a, b, c in [
    ([5, 0, 0], [5, 1, 5], [5, 0, 1]),
    ([0, 0, 0], [1, 0, 0], [0, 1, 0]),
    ([1, 0, 0], [1, 0, 0], [1, 0, 0]),
    ([0, 0, 0], [0, 0, 0], [1, 1, 1]),
    [rv(), rv(), rv()],
]:
    case("plane_from_3p", a, b, c)
for v in ([5, 0, 0], [0, 0, 0], [1, 2, 3], [0, 0, -1]):
    case("plane_from_vector", v)

for poly in POLYGONS:
    for spec in PLANES[:5]:
        for coplanar in (True, False):
            case("split_polygon_by_plane", poly, spec, coplanar, 1e-9)
    case("split_polygon_by_plane", [], spec, True, 1e-9)
    case("split_polygon_by_plane", [[0, 0, 0]], spec, True, 1e-9)

LINES = [
    [[0, 0, -2], [0, 0, 2]],
    [[0, 0, 1], [0, 0, 2]],
    [[-2, -2, 0], [2, 2, 0]],
    [[10, 10, 10], [11, 11, 11]],
    [[0.25, 0.25, -1], [0.25, 0.25, 1]],
    [[0.5, -0.5, 0], [0.5, 0.5, 0]],
]
for poly in POLYGONS:
    for s, e in LINES:
        for coplanar in (True, False):
            for boundary in (True, False):
                case("intersection_line_polygon_3d", s, e, poly, coplanar, boundary, 1e-9)
    case("intersection_line_polygon_3d", [0, 0, 0], [1, 1, 1], [[0, 0, 0]], True, True, 1e-9)
    case("intersection_line_polygon_3d", [0, 0, 0], [1, 1, 1], [], True, True, 1e-9)

RAYS = [
    [[0, 0, 5], [0, 0, -1]],
    [[0, 0, 5], [1, 0, 0]],
    [[10, 10, 10], [-1, -1, -1]],
    [[0.25, 0.25, 1], [0, 0, -1]],
]
for poly in POLYGONS:
    for o, d in RAYS:
        for boundary in (True, False):
            case("intersection_ray_polygon_3d", o, d, poly, boundary, 1e-9)
    case("intersection_ray_polygon_3d", [0, 0, 0], [0, 0, 1], [[1, 1, 1]], True, 1e-9)


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _plane(spec):
    return Plane(Vec3(spec[0]), spec[1])


def _dispatch(fn, a):
    if fn == "plane":
        p = _plane(a[0])
        q = a[1]
        if q == "spec":
            return [_v(p.normal), p.distance_from_origin]
        if q == "vector":
            return _v(p.vector)
        if q == "eq":
            return p == _plane(a[2])
        if q in ("signed_distance_to", "distance_to"):
            return getattr(p, q)(Vec3(a[2]))
        if q in ("is_coplanar_vertex", "vertex_location_state"):
            return getattr(p, q)(Vec3(a[2][0]), abs_tol=a[2][1])
        if q == "is_coplanar_plane":
            return p.is_coplanar_plane(_plane(a[2][0]), abs_tol=a[2][1])
        if q == "intersect_line":
            s, e, cop, tol = a[2]
            r = p.intersect_line(Vec3(s), Vec3(e), coplanar=cop, abs_tol=tol)
            return None if r is None else _v(r)
        if q == "intersect_ray":
            r = p.intersect_ray(Vec3(a[2][0]), Vec3(a[2][1]))
            return None if r is None else _v(r)
    if fn == "plane_from_3p":
        p = Plane.from_3p(Vec3(a[0]), Vec3(a[1]), Vec3(a[2]))
        return [_v(p.normal), p.distance_from_origin]
    if fn == "plane_from_vector":
        p = Plane.from_vector(Vec3(a[0]))
        return [_v(p.normal), p.distance_from_origin]
    if fn == "split_polygon_by_plane":
        f, b = split_polygon_by_plane(Vec3.list(a[0]), _plane(a[1]), coplanar=a[2], abs_tol=a[3])
        return [_v(list(f)), _v(list(b))]
    if fn == "intersection_line_polygon_3d":
        r = intersection_line_polygon_3d(Vec3(a[0]), Vec3(a[1]), Vec3.list(a[2]),
                                         coplanar=a[3], boundary=a[4], abs_tol=a[5])
        return None if r is None else _v(r)
    if fn == "intersection_ray_polygon_3d":
        r = intersection_ray_polygon_3d(Vec3(a[0]), Vec3(a[1]), Vec3.list(a[2]),
                                        boundary=a[3], abs_tol=a[4])
        return None if r is None else _v(r)
    raise AssertionError((fn, a))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except AssertionError as e:
        # Oracle `assert` failures carry a plain message; the dispatcher's own
        # AssertionError carries a tuple and must propagate.
        if e.args and isinstance(e.args[0], tuple):
            raise
        return {"error": "AssertionError"}
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}


def test_plane_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
