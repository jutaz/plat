# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Cython `cubic_bezier_from_ellipse` (test_904 correctness test).

The rest of test_904 / test_905 (point, tangent, approximate, flattening,
approximated_length, reverse, transform, arc parameters, from_arc) is
already covered by test_bezier_parity.py (Cython oracle) and
test_beziern_parity.py. Oracle here: `ezdxf.acc.bezier4p` (Cython).
"""

from __future__ import annotations

import math
import random

import pytest

from ezdxf.math import ConstructionEllipse

from ._bridge import assert_parity

cybez = pytest.importorskip("ezdxf.acc.bezier4p")

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"cy_bezier_from_ellipse:{len(CASES)}",
                  "fn": "cy_bezier_from_ellipse", "args": list(args)})


for s, e in ((0, math.pi), (math.pi, math.tau), (0, math.tau), (-1.0, 2.0), (5.0, 1.0),
             (1.0, 1.0), (0.0, 1e-10), (7.0, 20.0), (0.3, 3.0)):
    for seg in (1, 2, 5, 0):
        case([1, 2, 0], [2, 0, 0], [0, 0, 1], 0.5, s, e, seg)
rng = random.Random(11)
for _ in range(40):
    major = [rng.uniform(-3, 3), rng.uniform(-3, 3), rng.uniform(-3, 3)]
    ext = [rng.uniform(-1, 1), rng.uniform(-1, 1), rng.uniform(-1, 1)]
    case([rng.uniform(-5, 5) for _ in range(3)], major, ext, rng.uniform(0.1, 1.0),
         rng.uniform(-7, 7), rng.uniform(-7, 7), rng.randint(1, 6))
case([0, 0, 0], [0, 0, 0], [0, 0, 1], 0.5, 0, 1, 1)


def python_expected(c: dict):
    center, major, ext, ratio, s, e, seg = c["args"]
    try:
        ell = ConstructionEllipse(center=center, major_axis=major, extrusion=ext,
                                  ratio=ratio, start_param=s, end_param=e)
        return [[[p.x, p.y, p.z] for p in b.control_points]
                for b in cybez.cubic_bezier_from_ellipse(ell, seg)]
    except Exception as ex:  # noqa: BLE001
        return {"error": type(ex).__name__}


def test_cython_bezier_from_ellipse_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
