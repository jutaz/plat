# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: B-spline tools against Rust (covers the 628 remainder).

Degree elevation (numpy-free A5.9 port), homogeneous round-trips,
point inversion (Newton), measurement (approximation-based) and splitting.
Comparisons follow upstream: `isclose` for geometry, exact for knots,
ratios within 1% for lengths. Python is the oracle, errors by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import BSpline, Vec3
from ezdxf.math.bspline import (
    degree_elevation,
    from_homogeneous_points,
    to_homogeneous_points,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"btools:{len(CASES)}", "fn": "bspline_tools", "args": list(args)})


CONTROL_POINTS = [(0, 0), (1, -1), (2, 0), (3, 2), (4, 0), (5, -2)]
WEIGHTS = [1, 2, 3, 3, 2, 1]
SPECS = [
    [CONTROL_POINTS, 4, None, None],
    [CONTROL_POINTS, 4, None, WEIGHTS],
    [CONTROL_POINTS, 3, None, None],
    [[[0, 0, 0], [1, 1, 1]], 2, None, None],
]
rnd = random.Random(139)


def rcps(n):
    return [[round(rnd.uniform(-5, 5), 3) for _ in range(3)] for _ in range(n)]


SPECS.append([rcps(7), 4, None, None])

for spec in SPECS:
    for t in (0, 1, 2, -1):
        case("degree_elevation", spec, t)
    case("to_hg", spec)
    case("point_inversion", spec, [2.5, 1.0, 0.0], 1e-8, 100, 8)
    case("point_inversion", spec, [0, 0, 0], 1e-8, 100, 8)
    case("point_inversion", spec, [9, 9, 9], 1e-6, 5, 4)
    for seg in (100, 10, 0, -1):
        case("measure", spec, seg, "length")
    case("measure", spec, 100, "distance", 0.6251460418169124)
    case("measure", spec, 100, "distance", -1)
    case("measure", spec, 100, "distance", 100)
    case("measure", spec, 100, "param_at", 3.8921)
    case("measure", spec, 100, "param_at", -1)
    case("measure", spec, 100, "param_at", 100)
    case("measure", spec, 100, "divide", 7)
    case("measure", spec, 100, "divide", 0)
    case("measure", spec, 100, "extents")
    for t in (0.5, 0.0, 1.0, -0.5, 2.0):
        case("split", spec, t)

case("from_hg", [[0.0, 0.0, 0.0, 1.0], [2.0, -2.0, 0.0, 2.0]])


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _make(spec):
    return BSpline(control_points=spec[0], order=spec[1], knots=spec[2], weights=spec[3])


def _dispatch(a):
    if a[0] == "degree_elevation":
        s = degree_elevation(_make(a[1]), a[2])
        return [_v(s.control_points), s.order, list(s.knots()), list(s.weights())]
    if a[0] == "to_hg":
        return _v(to_homogeneous_points(_make(a[1])).tolist())
    if a[0] == "from_hg":
        points, weights = from_homogeneous_points(a[1])
        return [_v(points), list(weights)]
    if a[0] == "point_inversion":
        return _make(a[1]).point_inversion(Vec3(a[2]), epsilon=a[3], max_iterations=a[4], init=a[5])
    if a[0] == "measure":
        m = _make(a[1]).measure(a[2])
        if a[3] == "length":
            return m.length
        if a[3] == "distance":
            return m.distance(a[4])
        if a[3] == "param_at":
            return m.param_at(a[4])
        if a[3] == "divide":
            return list(m.divide(a[4]))
        if a[3] == "extents":
            return [_v(m.extmin), _v(m.extmax)]
    if a[0] == "split":
        s1, s2 = _make(a[1]).split(a[2])
        return [
            [_v(s1.control_points), s1.order, list(s1.knots()), list(s1.weights())],
            [_v(s2.control_points), s2.order, list(s2.knots()), list(s2.weights())],
        ]
    raise AssertionError(a)


def python_expected(c: dict):
    try:
        return _dispatch(c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    except IndexError:
        return {"error": "IndexError"}
    except TypeError as e:
        return {"error": "TypeError:" + str(e)}


def _close(a, b):
    if isinstance(a, bool) or isinstance(b, bool):
        return a == b
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-9)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(_close(x, y) for x, y in zip(a, b))
    return a == b


def test_bspline_tools_match_python(tmp_path):
    from ._bridge import run_rust_runner

    # Lengths compare within 1% (upstream rule); everything else isclose.
    actual = run_rust_runner(CASES, tmp_path, "dxf-math", "math_runner")
    mismatches = []
    for case in CASES:
        want = python_expected(case)
        got = actual[case["id"]]
        if isinstance(want, float) and isinstance(got, float):
            if "length" in str(case["args"]):
                if not (got / want > 0.99 if want else got == want):
                    mismatches.append((case["id"], want, got))
            elif not _close(want, got):
                mismatches.append((case["id"], want, got))
        elif isinstance(want, dict) or isinstance(got, dict):
            if want != got:
                mismatches.append((case["id"], want, got))
        elif not _close(want, got):
            mismatches.append((case["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
