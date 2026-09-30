# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `WCSTransform` / `InsertCoordinateSystem` against Rust.

Completes `test_647_transform_tools` coverage (no dedicated `test_06_math`
module exists for these classes; the entity-level `test_236_multileader`
needs the Drawing API). Python is the oracle, exceptions by name.
"""

from __future__ import annotations

import random

from ezdxf.math import Matrix44, Vec3
from ezdxf.math.transformtools import InsertCoordinateSystem, WCSTransform

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


rnd = random.Random(53)


def rv():
    return [round(rnd.uniform(-4, 4), 3) for _ in range(3)]


MATS = [
    Matrix44(),
    Matrix44.scale(2, 2, 2),
    Matrix44.scale(2, 3, 4),
    Matrix44.scale(-2, 1, 1),
    Matrix44.scale(0, 0, 0),
    Matrix44.scale(0, 1, 1),
    Matrix44.z_rotate(0.7),
    Matrix44.translate(1, 2, 3),
    Matrix44.chain(Matrix44.scale(2, 1, 3), Matrix44.z_rotate(1.1)),
    Matrix44(  # skewed: non-orthogonal target system
        [1, 0, 0, 0, 0.5, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
    ),
]
for m in MATS:
    case("wcs", list(m), "props")
    for v, ax in ((2.0, "x"), (2.0, "y"), (2.0, "z"), (-1.5, "x"), (0.0, "y")):
        case("wcs", list(m), "transform_length", [v, ax])
    case("wcs", list(m), "transform_length", [1.0, "w"])

SPECS = [
    [[0, 0, 0], [1, 1, 1], 0, [0, 0, 1]],
    [[1, 2, 3], [2, 2, 2], 30, [0, 0, 1]],
    [[1, 2, 3], [2, 1, 3], 45, [0, 0, -1]],
    [[-1, 0, 4], [1, 2, 0.5], -30, [1, 1, 1]],
    [[0, 0, 0], [0, 2, 1], 0, [0, 0, 1]],
    [[1, 1, 1], [1, 1, 1], 10, [0, 0, 0]],
    [rv(), [round(rnd.uniform(-2, 3), 2) for _ in range(3)], round(rnd.uniform(-180, 180), 2), rv()],
]
for spec in SPECS:
    for m in MATS:
        case("insert_transform", spec, list(m))
        case("insert_transform", spec, list(m), 1e-6)


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(fn, a):
    if fn == "wcs":
        t = WCSTransform(Matrix44(a[0]))
        if a[1] == "props":
            return [t.has_uniform_xy_scaling, t.has_uniform_xyz_scaling, t.uniform_scale]
        return t.transform_length(a[2][0], a[2][1])
    spec, m = a[0], Matrix44(a[1])
    tol = a[2] if len(a) > 2 else 1e-9
    e = InsertCoordinateSystem(spec[0], tuple(spec[1]), spec[2], spec[3])
    o = e.transform(m, tol=tol)
    return [_v(o.insert), [o.scale_factor_x, o.scale_factor_y, o.scale_factor_z],
            o.rotation, _v(o.extrusion)]


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    except Exception as e:
        return {"error": type(e).__name__}


def test_wcs_insert_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
