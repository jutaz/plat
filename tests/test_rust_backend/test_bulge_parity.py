# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.math.bulge` (mirrors `test_601_bulge.py`) against Rust.

Python is the oracle, including `ValueError` for a zero bulge, which is compared
by exception name.
"""

from __future__ import annotations

import math

import pytest

from ezdxf.math import bulge as py

from ._bridge import assert_parity

PI = math.pi
POINTS = [
    ((0, 0), (1, 0)),
    ((0, 0), (3, 4)),
    ((-2.5, 1), (4, -3)),
    ((1, 1), (1, 1)),
]
BULGES = [1, -1, 0.5, -0.25, 2.75, 0, 1e-9, -1e9]

CASES = []
for pi_, (s, e) in enumerate(POINTS):
    for bulge in BULGES:
        cid = f"{pi_}:{bulge}"
        for fn in ("bulge_radius", "bulge_center", "bulge_to_arc"):
            CASES.append({"id": f"{fn}:{cid}", "fn": fn, "args": [s, e, bulge]})
    for p in ((0.5, -0.5), (2, 2), (0, 0)):
        CASES.append({"id": f"b3p:{pi_}:{p}", "fn": "bulge_3_points", "args": [s, e, p]})
for c, sa, ea, r in [
    ((0.5, 0), PI, 0, 0.5),
    ((0, 0), 0, PI / 2, 2),
    ((1, -1), 4, 1, 3),
    ((0, 0), 0, 2 * PI, 1),
    ((0, 0), -PI, PI, 1),
    ((0, 0), 0, 0, 1),
]:
    CASES.append({"id": f"a2b:{c}:{sa}:{ea}", "fn": "arc_to_bulge", "args": [c, sa, ea, r]})
for radius, chord in [(5, 10), (6.25, 10), (0, 10), (1, 10), (-5, 10), (5, -10), (1e-9, 1e-9)]:
    CASES.append(
        {"id": f"rc:{radius}:{chord}", "fn": "bulge_from_radius_and_chord", "args": [radius, chord]}
    )
for deg in (180, -180, 106.26020471, -56.14497387, 0, 360, 720):
    CASES.append(
        {"id": f"angle:{deg}", "fn": "bulge_from_arc_angle", "args": [math.radians(deg)]}
    )


def _norm(value):
    if isinstance(value, (tuple, list)):
        return [_norm(v) for v in value]
    if hasattr(value, "x") and hasattr(value, "y"):
        return [float(value.x), float(value.y)]
    return value


def python_expected(case: dict):
    fn = getattr(py, case["fn"])
    try:
        return _norm(fn(*case["args"]))
    except (ValueError, ZeroDivisionError) as e:
        return {"error": type(e).__name__}


def test_bulge_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")


@pytest.mark.parametrize("bulge", [1, -1])
def test_python_reference_semantics(bulge):
    assert py.bulge_radius((0, 0), (1, 0), bulge) == 0.5


@pytest.mark.parametrize("fn", ["bulge_radius", "bulge_center", "bulge_to_arc"])
def test_zero_bulge_raises_value_error(fn):
    with pytest.raises(ValueError, match="bulge value must not be 0"):
        getattr(py, fn)((0, 0), (1, 0), 0.0)


def test_upstream_bulge_edge_cases():
    assert py.bulge_3_points((0, 0), (1, 0), (0, 0)) == 0.0
    assert py.bulge_from_radius_and_chord(-5, 10) == 1.0
    assert py.bulge_from_radius_and_chord(5, -10) == 1.0
    assert py.bulge_from_arc_angle(math.radians(360)) == 0.0
    assert py.bulge_from_arc_angle(math.radians(720)) == 0.0
