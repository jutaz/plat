# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `EulerSpiral` against Rust (mirrors `test_631_euler_spiral`).

`bspline()` needs the unported knot solver and is not covered. Python is
the oracle, exceptions are compared by name.
"""

from __future__ import annotations

import random

from ezdxf.math import EulerSpiral, Vec3

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"euler:{len(CASES)}", "fn": "euler", "args": list(args)})


EXPECTED = [
    (0.0, 0.0),
    (0.4999511740825297, 0.0052079700401204106),
    (0.99843862987320509, 0.041620186803547267),
    (1.4881781381789292, 0.13983245006538086),
    (1.9505753764262783, 0.32742809475246343),
    (2.3516635639763064, 0.62320387651494735),
    (2.6419212729287223, 1.0273042715153904),
    (2.7637635905799862, 1.5086926753401932),
    (2.6704397998515645, 1.9952561538526452),
    (2.3566156629790327, 2.3766072153088964),
    (1.8936094203448928, 2.5322897289776636),
]

rnd = random.Random(17)
CURVATURES = [2.0, 1.0, 0.5, 3.25, -1.5, 0.1, 10.0, round(rnd.uniform(-5, 5), 3)]
TS = [0.0, 0.5, 1.0, 2.0, 5.0, -1.0, -3.5, 0.125, 7.25] + [round(rnd.uniform(-8, 8), 3) for _ in range(12)]

for c in CURVATURES:
    for t in TS:
        case(c, "radius", t)
        case(c, "tangent", t)
        case(c, "point", t)
        case(c, "circle_center", t)
    for r in (10.0, 0.4, 1.0, -2.0, 0.0, 0.001):
        case(c, "distance", r)
    for length, seg in ((5.0, 10), (5.0, 1), (2.0, 4), (0.0, 3), (5.0, 0), (5.0, -2), (5.0, 2)):
        case(c, "approximate", [length, seg])
case(2.0, "approximate", [5.0, 10])


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(a):
    e = EulerSpiral(a[0])
    q = a[1]
    if q == "radius":
        return e.radius(a[2])
    if q == "tangent":
        return _v(e.tangent(a[2]))
    if q == "distance":
        return e.distance(a[2])
    if q == "point":
        return _v(e.point(a[2]))
    if q == "approximate":
        return _v(list(e.approximate(a[2][0], a[2][1])))
    if q == "circle_center":
        return _v(e.circle_center(a[2]))
    raise AssertionError(q)


def python_expected(c: dict):
    try:
        return _dispatch(c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}


def test_euler_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
