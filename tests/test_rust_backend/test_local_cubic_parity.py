# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: local cubic B-spline interpolation against Rust.

Mirrors `test_626_local_bspline_interpolation`. Python is the oracle,
exceptions by name.
"""

from __future__ import annotations

import random

from ezdxf.math import Vec3, estimate_tangents, local_cubic_bspline_interpolation
from ezdxf.math.bspline import local_cubic_bspline_interpolation_from_tangents

from ._bridge import assert_parity

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"localcubic:{len(CASES)}", "fn": "local_cubic", "args": list(args)})


POINTS1 = [[1, 1, 0], [2, 4, 0], [4, 1, 0], [7, 6, 0]]
POINTS2 = [[1, 1, 0], [2, 4, 0], [4, 1, 0], [7, 6, 0], [5, 8, 0], [3, 3, 0], [1, 7, 0]]
rnd = random.Random(127)


def rpts(n):
    return [[round(rnd.uniform(-8, 8), 3) for _ in range(3)] for _ in range(n)]


for pts in (POINTS1, POINTS2, rpts(4), rpts(7), rpts(3),
            [[0, 0, 0], [1, 0, 0]], [[1, 2, 3]], [],
            [[0, 0, 0], [0, 0, 0], [0, 0, 0]], [[0, 0, 0], [1, 1, 1], [2, 2, 2]]):
    for method in ("5-points", "3-points", "bezier", "diff", "bogus"):
        case(pts, method, None)
    tangents = [[0, 1, 0]] * len(pts)
    case(pts, "5-points", tangents)
    case(pts, "5-points", tangents[:1])
    case(pts, "5-points", [])


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(a):
    fit, method, tangents = a
    if tangents is not None:
        tangents = Vec3.list(tangents)
    s = local_cubic_bspline_interpolation(fit, method=method, tangents=tangents)
    return [_v(s.control_points), list(s.knots())]


def python_expected(c: dict):
    try:
        return _dispatch(c["args"])
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}
    except IndexError:
        return {"error": "IndexError"}
    except AssertionError as e:
        if e.args and isinstance(e.args[0], tuple):
            raise
        return {"error": "AssertionError"}


def test_local_cubic_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
