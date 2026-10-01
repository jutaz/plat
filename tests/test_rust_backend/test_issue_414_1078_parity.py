# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity for issues 414 and 1078: bbox of wide (const_width) LWPOLYLINE,
including an inverted extrusion; Python is the oracle."""
from __future__ import annotations

import pytest
from ezdxf import bbox
from ezdxf.entities import LWPolyline

from ._bridge import assert_parity
from .test_extents_all_parity import benc

POINTS_1078 = [
    (218969.6310157223, 112295.8227786999, 0.0, 0.0, 0.0),
    (218969.6310157223, 108455.6934995856, 0.0, 0.0, 0.0),
    (218969.6310145899, 108455.8221127223, 0.0, 0.0, 0.0),
    (218969.6310145899, 107355.6934995856, 0.0, 0.0, 0.0),
    (218969.631013219, 105018.9770271163, 0.0, 0.0, -0.105069362517723),
    (226155.9223287149, 102073.9322948213, 0.0, 0.0, 0.0),
    (226679.8027970239, 102640.9121177326, 0.0, 0.0, 0.0),
    (228720.5539262934, 104995.7833161484, 0.0, 0.0, 0.0),
    (228040.5297859355, 112295.8227926101, 0.0, 0.0, 0.0),
]
POINTS_414 = [(-10.0, 1.0, 0.0, 0.0, -1.0), (-10.0, 1.45, 0.0, 0.0, -1.0)]

SPECS = {
    "1078": ({"const_width": 100}, POINTS_1078, False),
    "414": ({"extrusion": [0, 0, -1], "const_width": 0.45}, POINTS_414, True),
}


def make(attribs, points, closed):
    e = LWPolyline.new(dxfattribs=attribs)
    e.append_points(points)
    if closed:
        e.close()
    return e


@pytest.mark.xfail(
    strict=True,
    reason="Rust extents_runner returns Unsupported for wide LWPOLYLINE (TraceBuilder not ported in dxf-entity)",
)
@pytest.mark.parametrize("key", SPECS)
@pytest.mark.parametrize("fast", [False, True])
def test_wide_lwpolyline_bbox(key, fast, tmp_path):
    attribs, points, closed = SPECS[key]
    case = {"id": "c", "ty": "extents", "fast": fast,
            "entities": [{"type": "LWPOLYLINE", "attribs": dict(attribs, flags=1 if closed else 0),
                          "points": [list(p) for p in points]}]}

    def exp(c):
        e = make(dict(attribs, flags=1 if closed else 0), points, closed)
        return {"ok": benc(bbox.extents([e], fast=fast))}

    assert_parity([case], exp, tmp_path, pkg="dxf-entity", bin="extents_runner")
