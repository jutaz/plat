# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: mapbox earcut triangulation against Rust (mirrors 657).

Triangles compare as exact coordinate sequences: the algorithm is
fully deterministic (stable sorts only, plain f64 ops) and the port
transliterates the Cython oracle node for node. Covers the 2D driver
(`mapbox_earcut_2d`: squares cw/ccw, gear, holes, Steiner point,
empty inputs, the POLYGON_DATA0 edge cases, seeded random shapes)
and the 3D wrapper (`mapbox_earcut_3d` over the ported OCS). Python
is the oracle, exceptions by name.
"""

from __future__ import annotations

import random
import importlib.util as _ilu
import pathlib as _pl

_spec = _ilu.spec_from_file_location(
    "t06_conftest",
    _pl.Path(__file__).resolve().parent.parent / "test_06_math" / "conftest.py",
)
_t06conf = _ilu.module_from_spec(_spec)
_spec.loader.exec_module(_t06conf)
POLYGON_DATA0 = _t06conf.POLYGON_DATA0

from ezdxf.math import Vec2, Vec3
from ezdxf.math.triangulation import mapbox_earcut_2d, mapbox_earcut_3d
from ezdxf.render import forms

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def v2list(pts):
    return [[p.x, p.y] for p in Vec2.list(pts)]


SQUARE = v2list(forms.square(2))
SQUARE_CW = v2list(reversed(forms.square(2)))
GEAR = v2list(forms.gear(32, top_width=1, bottom_width=3, height=2, outside_radius=10))
BIG = v2list(forms.square(4, center=True))
HOLE = v2list(forms.square(2, center=True))
HOLE0 = v2list(forms.translate(forms.square(1, center=True), (-1, -1)))
HOLE1 = v2list(forms.translate(forms.square(1, center=True), (1, 1)))

BASIC_2D = [
    (SQUARE, []),
    (SQUARE_CW, []),
    (GEAR, []),
    (BIG, [HOLE]),
    (BIG, [HOLE0, HOLE1]),
    (BIG, [[[0, 0]]]),
    ([], []),
    (SQUARE, [[[]][0]]),
    (SQUARE + [SQUARE[0]], []),
    ([[0, 0], [4, 0], [4, 4], [0, 4], [2, 2]], []),
    ([[0, 0], [2, 2], [4, 0], [4, 4], [0, 4]], []),
    ([[0, 0], [1, 1], [2, 0], [3, 1], [4, 0], [4, 4], [0, 4]], []),
    ([[0, 0], [0, 0], [4, 0], [4, 4], [0, 4]], []),
    ([[0, 0], [2, 0], [2, 0], [2, 2], [0, 2]], []),
]
for ext, holes in BASIC_2D:
    case("earcut", ext, holes, "triangles")

for data in POLYGON_DATA0:
    case("earcut", v2list(data.vertices), [], "triangles")

rnd = random.Random(657)


def star(n, r0, r1, cx=0.0, cy=0.0):
    pts = []
    for i in range(n):
        a = 2 * 3.141592653589793 * i / n
        r = r0 if i % 2 == 0 else r1
        pts.append([cx + r * rnd.uniform(0.9, 1.1) * __import__("math").cos(a),
                    cy + r * rnd.uniform(0.9, 1.1) * __import__("math").sin(a)])
    return pts


for _ in range(6):
    n = rnd.choice([5, 8, 12, 20])
    ext = star(n, 10.0, 4.0)
    holes = []
    if rnd.random() < 0.5:
        hx, hy = rnd.uniform(-2, 2), rnd.uniform(-2, 2)
        holes.append([[hx - 1, hy - 1], [hx + 1, hy - 1], [hx + 1, hy + 1], [hx - 1, hy + 1]])
    case("earcut", ext, holes, "triangles")

# --- 3D wrapper: flat polygons on rotated planes ---
SQ3 = [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]]
TILT = [[0, 0, 0], [4, 0, 1], [4, 4, 1], [0, 4, 0]]
VERT = [[0, 0, 0], [0, 4, 0], [0, 4, 4], [0, 0, 4]]
for ext in (SQ3, TILT, VERT, SQ3 + [SQ3[0]], GEAR and [[p[0], p[1], 1.0] for p in GEAR]):
    case("earcut", ext, [], "triangles3d")
case("earcut", SQ3, [[(1, 1, 0), (2, 1, 0), (2, 2, 0), (1, 2, 0)]], "triangles3d")
case("earcut", [], [], "triangles3d")
case("earcut", SQ3[:2], [], "triangles3d")
case("earcut", SQ3[:3], [], "triangles3d")


def _tri(tris):
    return [[[p.x, p.y] for p in t] for t in tris]


def _tri3(tris):
    return [[[p.x, p.y, p.z] for p in t] for t in tris]


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    assert fn == "earcut"
    try:
        if a[2] == "triangles":
            return _tri(mapbox_earcut_2d(Vec2.list(a[0]),
                                         [Vec2.list(h) for h in a[1]] if a[1] else None))
        return _tri3(mapbox_earcut_3d(Vec3.list(a[0]),
                                      [Vec3.list(h) for h in a[1]] if a[1] else None))
    except (ValueError, TypeError, ZeroDivisionError) as e:
        return {"error": type(e).__name__}


def test_earcut_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
