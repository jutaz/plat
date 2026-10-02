"""Parity: polygon-polygon clipping paths (`clip_arbitrary_polygons`,
`ConcaveClippingPolygon2d.clip_polygon`, `InvertedClippingPolygon2d`).
Python is the oracle; results compared exactly (order included)."""

from __future__ import annotations

import random

from ezdxf.math import BoundingBox2d, Vec2
from ezdxf.math.clipping import (
    ConcaveClippingPolygon2d,
    InvertedClippingPolygon2d,
    clip_arbitrary_polygons,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


SHAPE_U = [[1, 1], [13, 1], [13, 9], [9, 9], [9, 5], [5, 5], [5, 9], [1, 9]]
SHAPE_C = [[1, 1], [5, 1], [5, 3], [3, 3], [3, 5], [5, 5], [5, 7], [1, 7]]
SUBJECTS = [
    [[0, 0], [14, 0], [14, 10], [0, 10]],
    [[2, 2], [12, 2], [12, 4], [2, 4]],
    [[2, 2], [12, 2], [12, 7], [2, 7]],
    [[1, 2], [12, 2], [12, 5], [1, 5]],
    [[6, 6], [8, 6], [8, 8], [6, 8]],
    [[20, 20], [21, 20], [21, 21]],
    [[2, 2], [4, 2], [4, 4], [2, 4], [2, 2]],
    [[0, 0], [1, 1]],
    [[0, 0]],
    [],
]
rnd = random.Random(664)
for _ in range(12):
    SUBJECTS.append([[round(rnd.uniform(-1, 14), 2), round(rnd.uniform(-1, 10), 2)]
                     for _ in range(rnd.choice([3, 4, 5, 6]))])

for clip in (SHAPE_U, SHAPE_C, list(reversed(SHAPE_U)), [[0, 0], [4, 0], [4, 4]]):
    for sub in SUBJECTS:
        case("clip_concave_polygon", clip, 1e-10, sub)
        case("clip_arbitrary", clip, sub)
case("clip_concave_polygon", [[0, 0]], 1e-10, SUBJECTS[0])

INNER = [[3, 3], [5, 3], [5, 5], [3, 5]]
for inner, outer in ((INNER, [[1, 1], [8, 8]]), (INNER, [[0, 0], [9, 9]]),
                     (SHAPE_C, [[0, 0], [9, 9]]), ([[0, 0]], [[0, 0], [9, 9]]),
                     (INNER, [[1, 1], [2, 2]])):
    for sub in SUBJECTS[:12]:
        case("clip_inverted", inner, outer, 1e-10, "polygon", sub)
    for ln in ([[0, 4], [9, 4]], [[3, 0], [3, 9]], [[0, 0], [9, 9]], [[4, 4], [4, 4]]):
        case("clip_inverted", inner, outer, 1e-10, "clip_line", ln)
    case("clip_inverted", inner, outer, 1e-10, "clip_polyline", [[0, 0], [9, 4], [0, 8]])
    for p in ([4, 4], [1, 1], [7, 7], [20, 20]):
        case("clip_inverted", inner, outer, 1e-10, "is_inside", p)


def _v(value):
    if isinstance(value, Vec2):
        return [value.x, value.y]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(fn, a):
    if fn == "clip_concave_polygon":
        c = ConcaveClippingPolygon2d(Vec2.list(a[0]), abs_tol=a[1])
        return _v([list(p) for p in c.clip_polygon(Vec2.list(a[2]))])
    if fn == "clip_arbitrary":
        return _v([list(p) for p in clip_arbitrary_polygons(Vec2.list(a[0]), Vec2.list(a[1]))])
    if fn == "clip_inverted":
        c = InvertedClippingPolygon2d(Vec2.list(a[0]), BoundingBox2d(a[1]), abs_tol=a[2])
        if a[3] == "polygon":
            return _v([list(p) for p in c.clip_polygon(Vec2.list(a[4]))])
        if a[3] == "clip_line":
            return _v([list(s) for s in c.clip_line(Vec2(a[4][0]), Vec2(a[4][1]))])
        if a[3] == "clip_polyline":
            return _v([list(p) for p in c.clip_polyline(Vec2.list(a[4]))])
        return c.is_inside(Vec2(a[4]))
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


def test_clipping_polygons_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
