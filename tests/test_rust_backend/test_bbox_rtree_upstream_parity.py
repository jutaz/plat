# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: combined BoundingBox/BoundingBox2d + RTree upstream."""

from __future__ import annotations

import math
import os
import types

from ezdxf.math import BoundingBox, BoundingBox2d, Vec2, Vec3
from ezdxf.math import rtree
from ezdxf.math.rtree import RTree

from ._bridge import run_rust_runner

_BASE = os.path.dirname(__file__)
def _load(name):
    ns = types.ModuleType(name)
    ns.__package__ = "tests.test_rust_backend"
    exec(open(os.path.join(_BASE, name + ".py")).read(), ns.__dict__)
    return ns

_b = _load("test_bbox_parity")
_r = _load("test_rtree_parity")

CASES = []
for c in _b.CASES:
    CASES.append({"id": "upstream:" + c["id"], "fn": c["fn"], "args": c["args"]})
for c in _r.CASES:
    CASES.append({"id": "upstream:" + c["id"], "fn": c["fn"], "args": c["args"]})


def python_expected(c):
    cid = c["id"].split(":", 1)[1]
    fake = {"id": cid, "fn": c["fn"], "args": c["args"]}
    if c["fn"] == "bbox":
        return _b.python_expected(fake)
    return _r.python_expected(fake)


def test_bbox_rtree_upstream_matches_python(tmp_path):
    actual = run_rust_runner(CASES, tmp_path, "dxf-math", "math_runner")
    mismatches = []
    for c in CASES:
        want = python_expected(c)
        got = actual[c["id"]]
        if c["fn"] == "rtree":
            query = c["args"][2]
            if query in ("avg_leaf_size", "avg_envelope_radius", "avg_nn") and isinstance(want, float):
                if not math.isclose(got, want, rel_tol=1e-9, abs_tol=1e-12):
                    mismatches.append((c["id"], want, got))
                continue
            if query in ("sphere", "bbox"):
                if sorted(map(repr, got)) != sorted(map(repr, want)):
                    mismatches.append((c["id"], want, got))
                continue
        if isinstance(want, dict) and isinstance(got, dict):
            if want != got:
                mismatches.append((c["id"], want, got))
        elif got != want:
            mismatches.append((c["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches[:5]}"
