# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: 2D clippers against Rust (mirrors 618/664/665 in part).

Covered: `ConvexClippingPolygon2d`, `ClippingRect2d`,
`ConcaveClippingPolygon2d` (line/polyline paths), `CohenSutherland`,
`polygon_line_intersections_2d`, `has_collinear_edge`,
`find_closest_vertices`, `make_inverted_clipping_polygon`.
NOT covered: polygon-polygon paths (`clip_polygon` on concave inputs,
`clip_arbitrary_polygons`, Greiner-Hormann 619) — needs the GH port.
Python is the oracle, exceptions by name.
"""

from __future__ import annotations

import random

from ezdxf.math import Vec2
from ezdxf.math.clipping import (
    ClippingRect2d,
    ConcaveClippingPolygon2d,
    ConvexClippingPolygon2d,
    find_closest_vertices,
    has_collinear_edge,
    make_inverted_clipping_polygon,
    polygon_line_intersections_2d,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


RECT = [[0, 0], [2, 0], [2, 2], [0, 2]]
WIDE = [[0, 0], [8, 0], [8, 2], [0, 2]]
SHAPE_C = [[1, 1], [5, 1], [5, 3], [3, 3], [3, 5], [5, 5], [5, 7], [1, 7]]
LINES = [
    [[-1, 3], [3, 3]], [[-1, -1], [3, -1]], [[-1, 0], [3, 0]], [[3, 0], [3, 2]],
    [[1, 1], [3, 1]], [[3, 1], [1, 1]], [[-1, 1], [3, 1]], [[3, 1], [-1, 1]],
    [[1, -1], [1, 3]], [[-1, 0], [2, 3]], [[0, 0], [2, 2]], [[-1, 2], [3, 2]],
    [[0, 0], [0, 0]], [[1, 1], [1, 1]],
]
POLYLINES = [
    [[0, -1], [4, 3], [8, -1]],
    [[1, 1], [8, 1], [8, 8], [1, 8], [1, 1]],
    [[0, 0]],
    [[1, 1]],
    [],
]
rnd = random.Random(161)


def rpts(n, scale=6):
    return [[round(rnd.uniform(-scale, scale), 3) for _ in range(2)] for _ in range(n)]


# --- convex clipper (+ rect twin) ---
for verts, ccw in ((RECT, True), (RECT, False), (WIDE, True), (list(reversed(RECT)), True),
                   ([[0, 0]], True), ([[0, 0], [1, 1]], True), (rpts(5), True)):
    case("clip_convex", verts, ccw, 1e-10, "is_inside", [1, 1])
    for ln in LINES:
        case("clip_convex", verts, ccw, 1e-10, "clip_line", ln)
    for pl in POLYLINES:
        case("clip_convex", verts, ccw, 1e-10, "clip_polyline", pl)
for lo, hi in (([[0, 0], [2, 2]], [[2, 2], [0, 0]], [[0, 0], [8, 2]])):
    case("clip_rect", lo, hi, 1e-10, "is_inside", [1, 1])
    for ln in LINES:
        case("clip_rect", lo, hi, 1e-10, "clip_line", ln)
    for pl in POLYLINES:
        case("clip_rect", lo, hi, 1e-10, "clip_polyline", pl)
# Cohen-Sutherland direct
for lo, hi in (([[0, 0], [2, 2]], [[0, 0], [8, 2]])):
    for ln in LINES:
        case("clip_cohen", lo, hi, ln)

# --- concave clipper (664 shape + edges) ---
for verts in (SHAPE_C, RECT, rpts(6)):
    case("clip_concave", verts, 1e-10, "is_inside", [2, 2])
    case("clip_concave", verts, 1e-10, "is_inside", [0, 0])
    case("clip_concave", verts, 1e-10, "is_inside", [4, 4])
    for ln in LINES + [[[2, 0], [2, 8]], [[0, 4], [6, 4]], [[1, 1], [5, 7]]]:
        case("clip_concave", verts, 1e-10, "clip_line", ln)
    for pl in POLYLINES:
        case("clip_concave", verts, 1e-10, "clip_polyline", pl)
case("clip_concave", [[0, 0]], 1e-10, "is_inside", [0, 0])

# --- helpers ---
for poly, ln in ((SHAPE_C, [[0, 4], [6, 4]]), (RECT, [[-1, 1], [3, 1]]),
                 (RECT, [[0, 0], [0, 0]]), (rpts(5), [rpts(2)[0], rpts(2)[0]])):
    case("clip_helpers", "intersections", poly, ln, 1e-10)
    case("clip_helpers", "collinear", poly, ln)
case("clip_helpers", "closest", [[0, 0], [3, 4]], [[1, 1], [5, 5]])
case("clip_helpers", "inverted", [[1, 1], [3, 1], [3, 3], [1, 3]], [[0, 0], [8, 8]], 1e-10)
case("clip_helpers", "inverted", [[0, 0]], [[0, 0], [8, 8]], 1e-10)


def _v(value):
    if isinstance(value, Vec2):
        return [value.x, value.y]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(fn, a):
    if fn == "clip_convex":
        c = ConvexClippingPolygon2d(Vec2.list(a[0]), ccw_check=a[1], abs_tol=a[2])
        if a[3] == "clip_line":
            return _v([list(seg) for seg in c.clip_line(Vec2(a[4][0]), Vec2(a[4][1]))])
        if a[3] == "clip_polyline":
            return _v([list(part) for part in c.clip_polyline(Vec2.list(a[4]))])
        if a[3] == "clip_polygon":
            return _v([list(part) for part in c.clip_polygon(Vec2.list(a[4]))])
        return c.is_inside(Vec2(a[4]))
    if fn == "clip_rect":
        c = ClippingRect2d(Vec2(a[0]), Vec2(a[1]), abs_tol=a[2])
        if a[3] == "clip_line":
            return _v([list(seg) for seg in c.clip_line(Vec2(a[4][0]), Vec2(a[4][1]))])
        if a[3] == "clip_polyline":
            return _v([list(part) for part in c.clip_polyline(Vec2.list(a[4]))])
        if a[3] == "clip_polygon":
            return _v([list(part) for part in c.clip_polygon(Vec2.list(a[4]))])
        return c.is_inside(Vec2(a[4]))
    if fn == "clip_concave":
        c = ConcaveClippingPolygon2d(Vec2.list(a[0]), abs_tol=a[1])
        if a[2] == "clip_line":
            return _v([list(seg) for seg in c.clip_line(Vec2(a[3][0]), Vec2(a[3][1]))])
        if a[2] == "clip_polyline":
            return _v([list(part) for part in c.clip_polyline(Vec2.list(a[3]))])
        return c.is_inside(Vec2(a[3]))
    if fn == "clip_cohen":
        from ezdxf.math.clipping import CohenSutherlandLineClipping2d

        c = CohenSutherlandLineClipping2d(Vec2(a[0]), Vec2(a[1]))
        return _v([list(seg) for seg in [c.clip_line(Vec2(a[2][0]), Vec2(a[2][1]))] if seg])
    if fn == "clip_helpers":
        if a[0] == "intersections":
            return _v(polygon_line_intersections_2d(Vec2.list(a[1]), (Vec2(a[2][0]), Vec2(a[2][1])), abs_tol=a[3]))
        if a[0] == "collinear":
            return has_collinear_edge(Vec2.list(a[1]), Vec2(a[2][0]), Vec2(a[2][1]))
        if a[0] == "closest":
            return list(find_closest_vertices(Vec2.list(a[1]), Vec2.list(a[2])))
        if a[0] == "inverted":
            from ezdxf.math import BoundingBox2d

            return _v(make_inverted_clipping_polygon(Vec2.list(a[1]), BoundingBox2d(a[2]), a[3]))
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
    except AssertionError as e:
        if e.args and isinstance(e.args[0], tuple):
            raise
        return {"error": "AssertionError"}


def test_clipping_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
