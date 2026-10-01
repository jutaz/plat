# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `R12Spline.approximate` (pure part of test_801_r12spline).

The upstream tests call `render()` into an R12 modelspace (Drawing needed,
not ported); the vertex math behind it is `approximate()`.
"""

from __future__ import annotations

import random

from ezdxf.math import UCS
from ezdxf.render import R12Spline

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"r12spline:{len(CASES)}", "fn": "r12spline", "args": list(args)})


CONTROL_POINTS = [[8.55, 2.96, 0], [8.55, -0.03, 0], [2.75, -0.03, 0],
                  [2.76, 3.05, 0], [4.29, 1.78, 0], [6.79, 3.05, 0]]
UCSS = [None, [[1, 2, 3], [1, 0, 0], [0, 1, 0]], [[0, 0, 5], [0, 1, 0], [-1, 0, 0]],
        [[1, 1, 1], [1, 1, 0], [0, 0, 1]]]
for degree in (2, 3):
    for closed in (False, True):
        for u in UCSS:
            case(CONTROL_POINTS, degree, closed, 40, u)
rng = random.Random(8)
for _ in range(20):
    n = rng.randint(2, 9)
    pts = [[rng.uniform(-5, 5), rng.uniform(-5, 5), 0.0] for _ in range(n)]
    case(pts, rng.choice([2, 3]), rng.choice([True, False]), rng.randint(1, 60), rng.choice(UCSS))
case([], 2, True, 40, None)
case(CONTROL_POINTS[:2], 3, False, 40, None)
case(CONTROL_POINTS, 3, False, 0, None)


def python_expected(c: dict):
    pts, degree, closed, seg, u = c["args"]
    try:
        ucs = UCS(origin=u[0], ux=u[1], uy=u[2]) if u else None
        v = R12Spline(pts, degree=degree, closed=closed).approximate(seg, ucs)
        return [[p.x, p.y, p.z] for p in v]
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def test_r12spline_approximate_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
