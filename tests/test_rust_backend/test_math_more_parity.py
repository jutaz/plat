# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: small math leftovers (test_611 / test_612 / test_645 / test_602).

`UCS.points_to_ocs`, `UCS.moveto`, `PassTroughUCS.points_*`,
`ConstructionArc._is_point_in_arc_range` and `Vec3.spatial_angle_deg`.
Python is the oracle.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import UCS, ConstructionArc, PassTroughUCS, Vec2, Vec3

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


rnd = random.Random(61)
PTS = [[1, 2, 3], [4, 5, 6], [9, 8, 7], [0, 0, 0]] + [
    [round(rnd.uniform(-5, 5), 3) for _ in range(3)] for _ in range(4)
]
SPECS = [
    [[0, 0, 0], None, None, None],
    [[1, 2, 3], [0, 0, -1], None, [1, 0, 0]],
    [[-2, 0.5, 4], [1, 2, 3], [-2, 1, 0], None],
]
for spec in SPECS:
    for q in ("points_to_wcs", "points_from_wcs", "points_to_ocs"):
        case("ucs", spec, [], q, PTS)
        case("ucs", spec, [], q, [])
    case("ucs", spec, [["moveto", [1, 2, 3]]], "axes")
    case("ucs", spec, [["moveto", [1, 2, 3]], ["moveto", [3, 2, 1]]], "axes")
    case("ucs", spec, [["moveto", [1, 2, 3]]], "to_wcs", [1, 1, 1])

ARCS = [
    [[0, 0], 1, -90, 90],
    [[0, 0], 1, 90, 270],
    [[1, 1], 2, 300, 60],
    [[0, 0], 1, 0, 360],
    [[0, 0], 1, 45, 45],
    [[0, 0], 1, 10, 350, False],
]
for spec in ARCS:
    for p in ([2, 0], [2, 2], [0, 2], [2, -2], [0, -2], [-2, 0], [1, 1], [3, 0.5], [0, 0]):
        case("arc", spec, [], "in_range", p)

for v in PTS + [[0, 0, 0], [1, 0, 0], [-1, 0, 0], [0, 0, 5]]:
    case("m7_curve", "vec3", "spatial_angle_deg", v)


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def _ucs(a):
    origin, ux, uy, uz = a[0]
    opt = lambda v: None if v is None else Vec3(v)
    u = UCS(origin, opt(ux), opt(uy), opt(uz))
    for name, *vals in a[1]:
        getattr(u, name)(*vals)
    q = a[2]
    if q == "axes":
        return [_v(u.origin), _v(u.ux), _v(u.uy), _v(u.uz)]
    arg = a[3]
    if q.startswith("points_"):
        # test_612: the passthrough UCS is the identity
        out = list(getattr(u, q)([Vec3(p) for p in arg]))
        return [_v(p) for p in out]
    return _v(getattr(u, q)(Vec3(arg)))


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "ucs":
            return _ucs(a)
        if fn == "arc":
            s = a[0]
            arc = ConstructionArc(s[0], s[1], s[2], s[3], s[4] if len(s) > 4 else True)
            return bool(arc._is_point_in_arc_range(Vec2(a[3])))
        return Vec3(a[2]).spatial_angle_deg
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    except TypeError:
        return {"error": "TypeError"}


def test_math_more_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")


def test_passthrough_points_are_identity(tmp_path):
    pts = [Vec3(p) for p in PTS]
    u = PassTroughUCS()
    assert list(u.points_to_wcs(pts)) == pts
    assert list(u.points_from_wcs(pts)) == pts
    assert list(u.points_to_ocs(pts)) == pts
    assert math.isclose(Vec3(0, 0, 5).spatial_angle_deg, 90)
