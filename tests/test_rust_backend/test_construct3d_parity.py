# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: pure-vector subset of `ezdxf.math.construct3d` against Rust.

Mirrors the corresponding cases in `test_614_construct_3d.py` (incl.
`TestBarycentricCoords`) and `test_663_is_axes_aligned_rectange.py`.
Python is the oracle, exceptions are compared by name.
"""

from __future__ import annotations

import random

from ezdxf.math import Vec2, Vec3, construct2d, construct3d as py

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


rnd = random.Random(5)


def rv():
    return [rnd.uniform(-5, 5) for _ in range(3)]


QUAD = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]
TILTED = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 1]]
COLINEAR = [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]]
for face in (QUAD, TILTED, COLINEAR, QUAD[:3], QUAD[:2], QUAD + [[0.5, 0.5, 0]], [[0, 0, 0], [0, 0, 0], [1, 1, 1], [2, 0, 0]]):
    case("is_planar_face", face)
    case("safe_normal_vector", face)
    case("best_fit_normal", face)
for _ in range(10):
    case("normal_vector_3p", rv(), rv(), rv())
case("normal_vector_3p", [0, 0, 0], [1, 0, 0], [2, 0, 0])

for _ in range(10):
    case("distance_point_line_3d", rv(), rv(), rv())
case("distance_point_line_3d", [1, 1, 1], [0, 0, 0], [0, 0, 0])
case("distance_point_line_3d", [1, 0, 0], [0, 0, 0], [2, 0, 0])

for l1, l2 in (
    ([[0, 0, 0], [2, 2, 2]], [[0, 2, 0], [2, 0, 2]]),
    ([[0, 0, 0], [1, 1, 1]], [[0, 2, 0], [2, 0, 2]]),
    ([[0, 0, 0], [1, 0, 0]], [[0, 1, 0], [1, 1, 0]]),
    ([[0, 0, 0], [1, 0, 0]], [[0, 1, 1], [1, 1, 1]]),
):
    case("intersection_line_line_3d", l1, l2, True)
    case("intersection_line_line_3d", l1, l2, False)

for start, end, count in (([0, 0, 0], [4, 0, 0], 5), ([0, 0, 0], [4, 0, 0], 2), ([0, 0, 0], [4, 0, 0], 1),
                          ([1, 1, 1], [1, 1, 1], 3), ([0, 0, 0], [1, 2, 3], 7), ([0, 0, 0], [1, 2, 3], 0)):
    case("linear_vertex_spacing", start, end, count)

case("spherical_envelope", [rv() for _ in range(12)])
case("spherical_envelope", [[1, 2, 3]])
case("spherical_envelope", [])

for d1, d2 in (([1, 0, 0], [0, 1, 0]), ([1, 0, 0], [1, 0.1, 0]), ([1, 0, 0], [-1, 0, 0]), ([1, 0, 0], [1, 0, 0]), ([1, 0, 0], [0, 0, 0])):
    for r in (1, 2.5):
        case("inscribe_circle_tangent_length", d1, d2, r)
    case("bending_angle", d1, d2)
    case("bending_angle", d1, d2, [0, 0, -1])
    case("bending_angle", d1, d2, [1, 0, 0])

RECTS = [
    [(0, 0), (2, 0), (2, 1), (0, 1)],
    [(0, 0), (2, 0), (2, 1), (0, 1), (0, 0)],
    [(0, 0), (0, 1), (2, 1), (2, 0)],
    [(0, 0), (2, 0), (2, 1), (0.5, 1)],
    [(0, 0), (2, 0), (2, 1)],
    [(0, 0), (1, 0), (2, 0), (2, 1), (0, 1)],
    [(0, 0), (2, 1), (2, 0), (0, 1)],
]
for r in RECTS:
    case("is_axes_aligned_rectangle_2d", r)

TRIS = [
    ([0, 0, 0], [5, 0, 0], [5, 4, 0]),
    ([0, 0, 0], [1, 0, 0], [0, 1, 0]),
    ([0, 0, 0], [1, 0, 0], [2, 0, 0]),
    ([1, 1, 1], [1, 1, 1], [2, 2, 2]),
    ([0, 0, 0], [0, 0, 0], [0, 0, 0]),
    ([rv(), rv(), rv()]),
    ([rv(), rv(), rv()]),
]
BARRY_POINTS = [[0, 0, 0], [5, 0, 0], [5, 4, 0], [4, 1, 0], [4, 1, 1], [0, 4, 0], [7, 0, 0], [1, 2, 3]]
for tri in TRIS:
    for p in BARRY_POINTS:
        case("barycentric", tri[0], tri[1], tri[2], "from_cartesian", p)
    for b in ([1, 0, 0], [0, 1, 0], [0, 0, 1], [1 / 3, 1 / 3, 1 / 3], [0.5, 0.25, 0.25], [-0.5, 1, 0.5]):
        case("barycentric", tri[0], tri[1], tri[2], "to_cartesian", b)


def _norm(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_norm(v) for v in value]
    return value


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    v3 = Vec3.list
    try:
        if fn == "is_axes_aligned_rectangle_2d":
            return construct2d.is_axes_aligned_rectangle_2d(Vec2.list(a[0]))
        if fn == "is_planar_face":
            return py.is_planar_face(v3(a[0]))
        if fn in ("safe_normal_vector", "best_fit_normal"):
            return _norm(getattr(py, fn)(v3(a[0])))
        if fn in ("normal_vector_3p", "distance_point_line_3d"):
            return _norm(getattr(py, fn)(*[Vec3(x) for x in a]))
        if fn == "intersection_line_line_3d":
            return _norm(py.intersection_line_line_3d(tuple(v3(a[0])), tuple(v3(a[1])), a[2]))
        if fn == "linear_vertex_spacing":
            return _norm(py.linear_vertex_spacing(Vec3(a[0]), Vec3(a[1]), a[2]))
        if fn == "spherical_envelope":
            return _norm(py.spherical_envelope(a[0]))
        if fn == "inscribe_circle_tangent_length":
            return py.inscribe_circle_tangent_length(Vec3(a[0]), Vec3(a[1]), a[2])
        if fn == "bending_angle":
            return py.bending_angle(*[Vec3(x) for x in a])
        if fn == "barycentric":
            bc = py.BarycentricCoordinates(Vec3(a[0]), Vec3(a[1]), Vec3(a[2]))
            if a[3] == "from_cartesian":
                return _norm(bc.from_cartesian(Vec3(a[4])))
            return _norm(bc.to_cartesian(Vec3(a[4])))
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    raise AssertionError(fn)


def test_construct3d_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
