# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: SPLINE primitives (test_416a) from control points and from fit points.

Reuses the `prim_more` lane of text_bbox_runner.
"""
from __future__ import annotations

import ezdxf
from ezdxf import disassemble
from ezdxf.entities import factory

import pytest

from ._bridge import run_rust_runner
from .test_primitives_more_parity import benc, v3

CP = [[0, 0, 0], [3, 2, 0], [6, -2, 0], [9, 4, 0]]
FIT = [[0, 0, 0], [3, 2, 0], [6, -2, 0], [9, 4, 0], [12, 1, 2]]
SPECS = {
    "control_points": {"control_points": CP},
    "fit_points": {"fit_points": FIT},
    "fit_points_2": {"fit_points": FIT[:2]},
    "fit_points_tangents": {"fit_points": FIT, "attribs": {"start_tangent": [1, 0, 0], "end_tangent": [0, 1, 0]}},
    "fit_points_one_tangent": {"fit_points": FIT, "attribs": {"start_tangent": [1, 0, 0]}},
    "fit_points_1": {"fit_points": FIT[:1]},
    "cp_and_fit": {"control_points": CP, "fit_points": FIT},
    "empty": {},
}


def expected(case):
    s = case["entity"]
    try:
        e = factory.new("SPLINE", dxfattribs=dict(s.get("attribs", {})), doc=ezdxf.new())
        if "control_points" in s:
            e.control_points = s["control_points"]
        if "fit_points" in s:
            e.fit_points = s["fit_points"]
        p = disassemble.make_primitive(e)
        return {
            "ok": {
                "empty": bool(p.is_empty),
                "vertices": [v3(v) for v in p.vertices()],
                "bbox": benc(p.bbox()),
                "bbox_fast": benc(p.bbox(fast=True)),
            }
        }
    except Exception as ex:
        return {"error": type(ex).__name__}


def close(a, b):
    # fit point solver: LU in Rust vs numpy in the oracle differ by rounding noise
    if isinstance(a, float) and isinstance(b, float):
        return a == pytest.approx(b, abs=1e-9)
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(close(a[k], b[k]) for k in a)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(close(x, y) for x, y in zip(a, b))
    return a == b


def test_spline_fit_points_primitive(tmp_path):
    cases = [
        {"id": k, "fn": "prim_more", "entity": {"type": "SPLINE", "attribs": {}, **v}}
        for k, v in SPECS.items()
    ]
    for c in cases:
        c["entity"]["attribs"] = c["entity"].get("attribs") or {}
    actual = run_rust_runner(cases, tmp_path, "dxf-entity", "text_bbox_runner")
    bad = [c["id"] for c in cases if not close(expected(c), actual[c["id"]])]
    assert not bad, bad
