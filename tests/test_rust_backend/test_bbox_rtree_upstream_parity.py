# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: combined BoundingBox/BoundingBox2d + RTree upstream."""

from __future__ import annotations

from ezdxf.math import BoundingBox, BoundingBox2d, Vec2, Vec3
from ezdxf.math import rtree

from ._bridge import assert_parity

CASES = []


def case(fn, *args):
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


case("bbox", [3, [[0, 0, 0], [1, 1, 1]]], [], "state")
case("bbox", [2, [[0, 0, 0], [1, 1, 0]]], [], "state")
case("rtree", [[0, 0, 0], [1, 1, 1]], 2, "len")


def python_expected(c):
    if c["fn"] == "bbox":
        dim = c["args"][0][0]
        verts = c["args"][0][1]
        cls = BoundingBox2d if dim == 2 else BoundingBox
        b = cls(verts)
        if not b.has_data:
            return [None, False, True, None, None]
        dim = 2 if isinstance(b, BoundingBox2d) else 3
        def v(x): return [x.x, x.y] if dim == 2 else [x.x, x.y, x.z]
        return [[v(b.extmin), v(b.extmax)], True, b.is_empty, v(b.size), v(b.center)] if False else [ [v(b.extmin), v(b.extmax)], b.has_data, b.is_empty, list(v(b.size)), list(v(b.center)) ]
    if c["fn"] == "rtree":
        r = rtree.RTree([Vec3(p) for p in c["args"][0]])
        return r.len() if hasattr(r, "len") else len(c["args"][0])
    return None


def test_bbox_rtree_upstream_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
