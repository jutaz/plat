# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_614 `TestIsVertexOrderCCW` yz/xz plane cases, i.e.
`Matrix44.x_rotate` / `y_rotate` + `transform_vertices` feeding
`is_vertex_order_ccw_3d`."""

from __future__ import annotations

import math

from ezdxf.math import Matrix44, Vec3, is_vertex_order_ccw_3d

from ._bridge import assert_parity

I_BEAM = [
    (0, 0), (3, 0), (3, 1), (2, 1), (2, 2), (3, 2), (3, 3), (0, 3), (0, 2), (1, 2), (1, 1), (0, 1),
]
I_BEAM = [list(map(float, p)) + [0.0] for p in I_BEAM]
NORMALS = [(0, 0, 1), (0, 0, -1), (0, 1, 0), (0, -1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 0)]
ANGLES = [math.pi / 2, -math.pi / 2, math.pi, 0.0, 0.3]
CASES = [
    {"id": f"{axis}/{ai}/{n}", "fn": "m7_curve", "args": ["ccw3d_rot", axis, ang, I_BEAM, list(n)]}
    for axis in "xy"
    for ai, ang in enumerate(ANGLES)
    for n in NORMALS
]


def expected(c):
    _, axis, ang, verts, n = c["args"]
    m = Matrix44.x_rotate(ang) if axis == "x" else Matrix44.y_rotate(ang)
    try:
        return is_vertex_order_ccw_3d(list(m.transform_vertices(Vec3.list(verts))), Vec3(n))
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}


def test_planes(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-math", "math_runner")
