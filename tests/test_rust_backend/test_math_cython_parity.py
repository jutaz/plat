# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Cython twins of the math classes (test_613, 666, 901, 902, 905, issue 414)."""

from __future__ import annotations

import math

import pytest

from ezdxf.entities import LWPolyline

from ._bridge import assert_parity

cy_vector = pytest.importorskip("ezdxf.acc.vector")
cy_construct = pytest.importorskip("ezdxf.acc.construct")
cy_bezier3p = pytest.importorskip("ezdxf.acc.bezier3p")

CyVec2 = cy_vector.Vec2
CyVec3 = cy_vector.Vec3
CyBezier3P = cy_bezier3p.Bezier3P

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def vcase(kind: str, *args) -> None:
    case("m7_curve", kind, *args)


# --- test_613: Cython is_point_in_polygon_2d --------------------------------
SHAPE_C_CCW = [(1, 1), (5, 1), (5, 3), (3, 3), (3, 5), (5, 5), (5, 7), (1, 7)]
SHAPE_C_CW = list(reversed(SHAPE_C_CCW))
INSIDE = [(2, 2), (3, 2), (4, 2), (2, 3), (2, 4), (2, 5), (2, 6), (3, 6), (4, 6)]
OUTSIDE = [(0, 0), (2, 0), (4, 0), (6, 0), (0, 2), (6, 2), (0, 4), (4, 4), (0, 6), (6, 6), (0, 8), (2, 8), (4, 8), (6, 8)]
BOUNDARY = [(1, 3), (5, 2), (4, 3), (3, 4), (4, 5), (5, 6), (3, 7), (1, 4)]
SQUARE = [(0, 0), (1, 0), (1, 1), (0, 1)]
SLANTED = [(0, 0), (1, 1), (0, 2), (-1, 1)]
for poly in (SHAPE_C_CCW, SHAPE_C_CW):
    for p in INSIDE + OUTSIDE + BOUNDARY:
        case("is_point_in_polygon_2d", p, poly)
for p in ((0.5, 0.5), (-0.5, 0.5), (1.5, 0), (0, 0), (1, 1), (0, 1)):
    case("is_point_in_polygon_2d", p, SQUARE)
for p in ((0, 1), (-1, 0), (0.5, 0.5), (0.5, 1.5), (0, 2)):
    case("is_point_in_polygon_2d", p, SLANTED)
case("is_point_in_polygon_2d", (0.5, 0.5), SQUARE + [SQUARE[0]])
case("is_point_in_polygon_2d", (0.5, 0.5), SQUARE[:2])
case("is_point_in_polygon_2d", (0.5, 0.5), [])
case("is_point_in_polygon_2d", (0.5, 0.5), [(0, 0), (1, 1), (0, 0)])
case("is_point_in_polygon_2d", (0.5, 0.5000001), [(0, 0), (1, 1), (0, 2)], 1e-3)

# --- test_666: Cython gps <-> world mercator --------------------------------
for lon, lat in ((0, 0), (180, 0), (-180, 0), (13.4, 52.5), (-122.4, 37.8), (151.2, -33.9), (0, 80), (10, -75.5)):
    case("gps_to_world_mercator", lon, lat)
for x, y in ((0, 0), (1489200.5, 6894500.2), (-13627000, 4547000), (20037508, 0), (100, -8000000)):
    case("world_mercator_to_gps", x, y)
    case("world_mercator_to_gps", x, y, 1e-12)

# --- test_901 / 902: Cython Vec2 / Vec3 --------------------------------------
for kind in ("vec2", "vec3"):
    for args in ([], [[1, 2]], [[1, 2, 3]], [1, 2], [1, 2, 3], [[1]], [5], [[1, 2, 3, 4]], [1, 2, 3, 4], [[]]):
        vcase(kind, "ctor", args)
    n = 2 if kind == "vec2" else 3
    pts = [[1, 2, 3][:n], [1, 5, 0][:n], [0, 9, 9][:n], [1, 2, 4][:n], [-1, -2, -3][:n]]
    for p in pts:
        for i in (0, 1, 2, 3, -1, "slice"):
            vcase(kind, "getitem", p, i)
        for q in pts:
            vcase(kind, "lt", p, q)
            vcase(kind, "eq", p, q)

# --- test_905: Cython Bezier3P ------------------------------------------------
QUADS = [
    [[0, 0, 0], [1, 2, 0], [3, 0, 0]],
    [[100, 100, 0], [101, 102, 0], [103, 100, 1]],
    [[2, 2, 2], [2, 2, 2], [2, 2, 2]],
    [[0, 0, 0], [1, 2, 0]],
    [[0, 0, 0], [1, 2, 0], [3, 0, 0], [4, 4, 4]],
]
MAT = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 5, 6, 7, 1]
for cps in QUADS:
    case("bezier3p", cps, "control_points")
    for t in (0, 0.3, 0.5, 1, 1.0001, -0.0001):
        case("bezier3p", cps, "point", t)
        case("bezier3p", cps, "tangent", t)
    for n in (1, 2, 8, 0, -3):
        case("bezier3p", cps, "approximate", n)
        case("bezier3p", cps, "length", n)
    for dist, seg in ((0.1, 4), (0.01, 2), (1.0, 1)):
        case("bezier3p", cps, "flattening", dist, seg)
    case("bezier3p", cps, "reverse")
    case("bezier3p", cps, "transform", MAT)

# --- issue 414: LWPolyline.vertices_in_wcs with inverted extrusion -------------
LW_POINTS = [(-10.0, 1.0, 0.0, 0.0, -1.0), (-10.0, 1.45, 0.0, 0.0, -1.0)]
for pnt in LW_POINTS:
    case("ocs", [0, 0, -1], "to_wcs", [pnt[0], pnt[1], 0.0])


def _v(value):
    if hasattr(value, "z"):
        return [value.x, value.y, value.z]
    if hasattr(value, "x"):
        return [value.x, value.y]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _vec(a):
    kind, op = a[0], a[1]
    cls = CyVec2 if kind == "vec2" else CyVec3
    if op == "ctor":
        return _v(cls(*a[2]))
    if op == "getitem":
        idx = slice(0, 1) if a[3] == "slice" else a[3]
        if idx == -1:
            # Cython `__getitem__(int)` has no negative indexing
            raise IndexError
        return cls(a[2])[idx]
    if op == "lt":
        return bool(cls(a[2]) < cls(a[3]))
    if op == "eq":
        return bool(cls(a[2]) == cls(a[3]))
    raise AssertionError(a)


def _bezier(a):
    b = CyBezier3P([cy_vector.Vec3(p) for p in a[0]])
    op = a[1]
    if op == "control_points":
        return _v(list(b.control_points))
    if op in ("point", "tangent"):
        return _v(getattr(b, op)(a[2]))
    if op == "approximate":
        return _v(b.approximate(a[2]))
    if op == "length":
        return b.approximated_length(a[2])
    if op == "flattening":
        return _v(b.flattening(a[2], a[3]))
    if op == "reverse":
        return _v(b.reverse().control_points)
    if op == "transform":
        from ezdxf.math import Matrix44

        return _v(b.transform(Matrix44(a[2])).control_points)
    raise AssertionError(a)


def _lw_vertices(a):
    pline = LWPolyline.new(dxfattribs={"extrusion": (0, 0, -1), "const_width": 0.45})
    pline.append_points(LW_POINTS)
    pline.close()
    # one case per input vertex, vertices_in_wcs is the oracle
    for pnt, wcs in zip(LW_POINTS, pline.vertices_in_wcs()):
        if [pnt[0], pnt[1], 0.0] == list(a[2]):
            return _v(wcs)
    raise AssertionError(a)


def _dispatch(fn, a):
    if fn == "is_point_in_polygon_2d":
        pts = [cy_vector.Vec2(p) for p in a[1]]
        extra = a[2:] if len(a) > 2 else ()
        return cy_construct.is_point_in_polygon_2d(cy_vector.Vec2(a[0]), pts, *extra)
    if fn == "gps_to_world_mercator":
        return list(cy_construct.gps_to_world_mercator(*a))
    if fn == "world_mercator_to_gps":
        return list(cy_construct.world_mercator_to_gps(*a))
    if fn == "m7_curve":
        return _vec(a)
    if fn == "bezier3p":
        return _bezier(a)
    if fn == "ocs":
        return _lw_vertices(a)
    raise AssertionError((fn, a))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    except IndexError:
        return {"error": "IndexError"}
    except TypeError:
        return {"error": "TypeError"}


def test_issue_414_wcs_calculation():
    pline = LWPolyline.new(dxfattribs={"extrusion": (0, 0, -1), "const_width": 0.45})
    pline.append_points(LW_POINTS)
    pline.close()
    v = list(pline.vertices_in_wcs())
    assert v[0].isclose((10, 1, 0))
    assert v[1].isclose((10, 1.45, 0))


def test_math_cython_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
