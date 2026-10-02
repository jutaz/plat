# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ClippingShape.clip_polygon` for a closed polygon whose last vertex
repeats the first within tolerance. The oracle's `Vec2.isclose(abs_tol=...)` also
applies the default `rel_tol` (1e-9), so large coordinates count as duplicates
even when the absolute difference exceeds `abs_tol`; Python is the oracle."""
from __future__ import annotations

import pytest

from ezdxf.acc import USE_C_EXT

from ._bridge import assert_parity
from .test_clipping_portal_parity import PKG, BIN, python_expected

pytestmark = pytest.mark.skipif(not USE_C_EXT, reason="oracle numerics require the C extension")

SHAPES = {
    "rect": ["rect", [[0, 0], [2000, 1500]]],
    "convex": ["convex", [[0, 0], [2000, 0], [2200, 1000], [1000, 1800], [0, 1000]]],
    "concave": ["concave", [[0, 0], [2000, 0], [2000, 1500], [1000, 700], [0, 1500]]],
}
POLYGONS = {
    "abs_close": [[500, 500], [1500, 500], [1500, 1000], [500, 1000], [500, 500 + 5e-11]],
    "rel_close": [[1000, 100], [1900, 100], [1900, 900], [1000, 900], [1000, 100 + 5e-7]],
    "rel_close_crossing": [[1000, 100], [2500, 100], [2500, 900], [1000, 900], [1000, 100 + 5e-7]],
    "edge_touch": [[1000, 0], [2000, 700], [1000, 1500], [0, 700], [1000, 1e-10]],
    "far": [[1000, 100], [1900, 100], [1900, 900], [1000, 900], [1000, 100 + 5e-4]],
}


def cases():
    out = []
    for sk, shape in SHAPES.items():
        for pk, poly in POLYGONS.items():
            out.append({"id": f"{sk}:{pk}", "fn": "shape", "args": [shape, [["clip_polygon", poly]]]})
    return out


def test_clip_polygon_duplicate_closing_vertex(tmp_path):
    assert_parity(cases(), python_expected, tmp_path, PKG, BIN)
