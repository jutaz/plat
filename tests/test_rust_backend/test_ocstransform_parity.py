# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `OCSTransform` against Rust (mirrors `test_647_transform_tools`).

`WCSTransform` and `InsertCoordinateSystem` are not ported. Python is the
oracle, exceptions are compared by name.

The Rust port in `rust/crates/dxf-math/src/ocs.rs` matches ezdxf v1.5.0b1
`math/transformtools.py`: degenerate transformed axes raise `TransformError`,
and the combined-matrix transform path is used. Floating-point results can
differ by 1 ULP, so comparisons use a tolerance.
"""

from __future__ import annotations

import math
import random

import pytest

from ezdxf.math import Matrix44, Vec2, Vec3, Z_AXIS
from ezdxf.math.transformtools import OCSTransform, TransformError

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"ocstransform:{len(CASES)}", "fn": "ocstransform", "args": list(args)})


rnd = random.Random(31)


def rv():
    return [round(rnd.uniform(-4, 4), 3) for _ in range(3)]


def mat(m):
    return list(m)


MATS = [
    Matrix44(),
    Matrix44.scale(2, 3, 4),
    Matrix44.scale(-2, 1, 1),
    Matrix44.scale(1, -2, 1),
    Matrix44.scale(1, 1, -2),
    Matrix44.scale(-2, -2, 1),
    Matrix44.scale(2, 1, 1),
    Matrix44.scale(1, 2, 1),
    Matrix44.scale(-3, -2, 1),
    Matrix44.z_rotate(math.pi / 2),
    Matrix44.z_rotate(0.7),
    Matrix44.chain(Matrix44.scale(-1, 1, 1), Matrix44.z_rotate(0.9)),
    Matrix44.chain(Matrix44.scale(1, -1, 1), Matrix44.z_rotate(-1.2)),
    Matrix44.translate(1, 2, 3),
    Matrix44.scale(0, 1, 1),
    Matrix44.scale(1e6, 1e6, 1e6),
]
EXTRUSIONS = [[0, 0, 1], [0, 0, -1], [1, 1, 1], [0, 0, 0], [0.1, 0.2, 0.3], rv()]

for ext in EXTRUSIONS:
    for m in MATS:
        a = [ext, mat(m)]
        case(*a, "props")
        for v, r in [([2, 0, 0], 1.0), ([0, 2, 0], 1.0), ([0, 0, 2], -1.0), (rv(), 2.0)]:
            case(*a, "transform_length", [v, r])
        for w in (-2, 0, 2, 1e-13):
            case(*a, "transform_width", w)
        for t in (-2, 0, 2):
            case(*a, "transform_thickness", t)
        for p in ([1, 2, 3], [0, 0, 0], rv()):
            case(*a, "transform_vertex", p)
            case(*a, "transform_2d_vertex", [p, 1.5])
            case(*a, "transform_direction", p)
            case(*a, "transform_scale_vector", p)
        for ang in (0, 0.5, math.pi, -1.0):
            case(*a, "transform_angle", ang)
            case(*a, "transform_deg_angle", math.degrees(ang))
        for s, e in [(0, 0), (0, math.pi / 2), (0, math.pi), (0, math.tau),
                     (1.0, 2.0), (2.0, 1.0), (0.3, 5.0)]:
            case(*a, "transform_ccw_arc_angles", [s, e])
            case(*a, "transform_ccw_arc_angles_deg", [math.degrees(s), math.degrees(e)])


def _v(value):
    if isinstance(value, (Vec3, Vec2)):
        return [value.x, value.y] if isinstance(value, Vec2) else [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(a):
    t = OCSTransform(Vec3(a[0]), Matrix44(a[1]))
    q = a[2]
    if q == "props":
        return [_v(t.old_ocs.uz), _v(t.new_ocs.uz), t.scale_uniform]
    if q == "transform_length":
        return t.transform_length(Vec3(a[3][0]), a[3][1])
    if q == "transform_width":
        return t.transform_width(a[3])
    if q == "transform_thickness":
        return t.transform_thickness(a[3])
    if q == "transform_vertex":
        return _v(t.transform_vertex(Vec3(a[3])))
    if q == "transform_2d_vertex":
        return _v(t.transform_2d_vertex(Vec3(a[3][0]), a[3][1]))
    if q == "transform_direction":
        return _v(t.transform_direction(Vec3(a[3])))
    if q in ("transform_angle", "transform_deg_angle"):
        return getattr(t, q)(a[3])
    if q in ("transform_ccw_arc_angles", "transform_ccw_arc_angles_deg"):
        return list(getattr(t, q)(a[3][0], a[3][1]))
    if q == "transform_scale_vector":
        return _v(t.transform_scale_vector(Vec3(a[3])))
    raise AssertionError(q)


def python_expected(c: dict):
    try:
        return _dispatch(c["args"])
    except (ValueError, ZeroDivisionError, TransformError) as e:
        return {"error": type(e).__name__}


def _close(a, b):
    if isinstance(a, bool) or isinstance(b, bool):
        return math.isclose(a, b, rel_tol=1e-14, abs_tol=1e-14)
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return math.isclose(a, b, rel_tol=1e-14, abs_tol=1e-14)
    if isinstance(a, (list, tuple)) and isinstance(b, (list, tuple)):
        return len(a) == len(b) and all(_close(x, y) for x, y in zip(a, b))
    if isinstance(a, dict) and isinstance(b, dict):
        return math.isclose(a, b, rel_tol=1e-14, abs_tol=1e-14)
    return a == b


def test_ocstransform_matches_python(tmp_path):
    from ._bridge import run_rust_runner

    actual = run_rust_runner(CASES, tmp_path, "dxf-math", "math_runner")
    mismatches = []
    for case in CASES:
        want = python_expected(case)
        got = actual[case["id"]]
        if isinstance(want, dict) or isinstance(got, dict):
            if want != got:
                mismatches.append((case["id"], want, got))
        elif not _close(want, got):
            mismatches.append((case["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches[:20]}"


@pytest.mark.parametrize("scale", [(0, 1, 1), (1, 0, 1)])
def test_degenerate_axes_raise_transform_error(scale):
    with pytest.raises(TransformError, match="degenerate"):
        OCSTransform(Vec3(0, 0, 1), Matrix44.scale(*scale))
