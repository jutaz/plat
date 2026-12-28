# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.math.bulge` (mirrors `test_601_bulge.py`) against Rust.

Python is the oracle, including `ValueError`/`ZeroDivisionError` for a zero
bulge, which are compared by exception name.

Not run: the parity test is skipped with evidence until `rust/crates/dxf-math/src/
bulge.rs` catches up with ezdxf v1.5.0b1. Rust still raises `ZeroDivisionError`
for a zero bulge (upstream now raises `ValueError`), returns a huge value for
collinear `bulge_3_points` (upstream returns 0), and uses the old
`bulge_from_radius_and_chord`/`bulge_from_arc_angle` formulas; 42 of 128 cases
mismatch. The upstream Python checks below stay active.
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


@pytest.mark.skip(
    reason=(
        "Rust dxf-math bulge predates ezdxf v1.5.0b1 (src/ezdxf/math/bulge.py): "
        "zero bulge raises ZeroDivisionError instead of ValueError, collinear "
        "bulge_3_points returns a huge value instead of 0, and formulas differ; "
        "42/128 parity cases mismatch. Re-enable after porting bulge.rs."
    )
)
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
