# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: t-vector / tangent / knot-generation helpers against Rust.

Covers the pure parts of `test_624_global_bspline_interpolation` (t-vectors,
arc distances, knot generators) and the `parametrize` tangent estimators.
The interpolation solvers themselves need LAPACK-grade dense solves and are
out of scope. Python is the oracle, exceptions by name.
"""

from __future__ import annotations

import random

from ezdxf.math import Vec3
from ezdxf.math.bspline import (
    averaged_knots_constrained,
    averaged_knots_unconstrained,
    double_knots,
    knots_from_parametrization,
    natural_knots_constrained,
    natural_knots_unconstrained,
)
from ezdxf.math.parametrize import (
    arc_distances,
    arc_t_vector,
    centripetal_t_vector,
    chord_length,
    create_t_vector,
    distance_t_vector,
    estimate_end_tangent_magnitude,
    estimate_tangents,
    linear_distances,
    uniform_t_vector,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


POINTS1 = [[1, 1, 0], [2, 4, 0], [4, 1, 0], [7, 6, 0]]
POINTS2 = [[1, 1, 0], [2, 4, 0], [4, 1, 0], [7, 6, 0], [5, 8, 0], [3, 3, 0], [1, 7, 0]]
POINTS9 = [[0, 0, 0], [0, 10, 0], [10, 10, 0], [20, 10, 0], [20, 0, 0],
           [30, 0, 0], [30, 10, 0], [40, 10, 0], [40, 0, 0]]
ARC5 = [[0, 0, 0], [2, 2, 0], [4, 0, 0], [6, -2, 0], [8, 0, 0]]
IDENT2 = [[0, 0, 0], [0, 0, 0]]
rnd = random.Random(113)


def rpts(n):
    return [[round(rnd.uniform(-8, 8), 3) for _ in range(3)] for _ in range(n)]


SETS = [POINTS1, POINTS2, POINTS9, ARC5, IDENT2, [[1, 2, 3]], [], rpts(5), rpts(9)]
for pts in SETS:
    for q in ("uniform", "distance", "centripetal", "arc", "chord_length",
              "arc_distances", "linear_distances"):
        case("tvector", q, pts)
    for kind in ("uniform", "distance", "chord", "centripetal", "sqrt_chord", "arc", "bogus"):
        case("tvector", "create", pts, kind)

for pts in SETS:
    for kind in ("5-points", "3-points", "bezier", "diff", "BEZIER", "bogus"):
        for norm in (True, False):
            case("tangents", "estimate", pts, kind, norm)
    for kind in ("chord", "arc", "bezier-4", "bogus"):
        case("tangents", "endmag", pts, kind)
    for kind in ("chord", "uniform", "bogus"):
        for norm in (True, False):
            case("tangents", "t3", pts, kind, norm)
    for norm in (True, False):
        case("tangents", "t5", pts, norm)
        case("tangents", "diff", pts, norm)

T9 = list(distance_t_vector([Vec3(p) for p in POINTS9]))
for t, n, p in ((T9, 8, 2), (T9, 8, 3), (T9, 8, 4), (T9, 8, 5)):
    case("knotgen", "avg", n, t, p)
    case("knotgen", "nat", n, t, p)
    case("knotgen", "avg_c", n + 2, t, p)
    case("knotgen", "nat_c", n + 2, t, p)
    case("knotgen", "double", n, t, p)
    for method in ("average", "natural", "bogus"):
        for constrained in (False, True):
            case("knotgen", "from_param", n, t, p, method, constrained)
case("knotgen", "from_param", 3, [], 3, "average", False)
case("knotgen", "from_param", 3, [0.5, 1.0], 2, "average", False)
case("knotgen", "avg", 8, [0.0] * 9, 3)
case("knotgen", "double", 8, [0.0] * 9, 3)
case("knotgen", "avg", 3, [0.0, 1.0], 2)


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(fn, a):
    if fn == "tvector":
        pts = Vec3.list(a[1])
        q = a[0]
        if q == "uniform":
            return list(uniform_t_vector(len(pts)))
        if q == "distance":
            return list(distance_t_vector(pts))
        if q == "centripetal":
            return list(centripetal_t_vector(pts))
        if q == "arc":
            return list(arc_t_vector(pts))
        if q == "chord_length":
            return chord_length(pts)
        if q == "arc_distances":
            return list(arc_distances(pts))
        if q == "linear_distances":
            return list(linear_distances(pts))
        if q == "create":
            return list(create_t_vector(pts, a[2]))
    if fn == "tangents":
        pts = Vec3.list(a[1])
        if a[0] == "estimate":
            return _v(estimate_tangents(pts, a[2], normalize=a[3]))
        if a[0] == "t3":
            from ezdxf.math.parametrize import tangents_3_point_interpolation

            return _v(tangents_3_point_interpolation(pts, a[2], normalize=a[3]))
        if a[0] == "t5":
            from ezdxf.math.parametrize import tangents_5_point_interpolation

            return _v(tangents_5_point_interpolation(pts, normalize=a[2]))
        if a[0] == "diff":
            from ezdxf.math.parametrize import finite_difference_interpolation

            return _v(finite_difference_interpolation(pts, normalize=a[2]))
        if a[0] == "endmag":
            return list(estimate_end_tangent_magnitude(pts, a[2]))
    if fn == "knotgen":
        t = a[2]
        if a[0] == "from_param":
            return list(knots_from_parametrization(a[1], a[3], t, a[4], constrained=a[5]))
        if a[0] == "avg":
            return list(averaged_knots_unconstrained(a[1], a[3], t))
        if a[0] == "avg_c":
            return list(averaged_knots_constrained(a[1], a[3], t))
        if a[0] == "nat":
            return list(natural_knots_unconstrained(a[1], a[3], t))
        if a[0] == "nat_c":
            return list(natural_knots_constrained(a[1], a[3], t))
        if a[0] == "double":
            return list(double_knots(a[1], a[3], t))
    raise AssertionError((fn, a))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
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
    except Exception as e:
        # Bezier-method tangent estimation needs the unported
        # bezier-interpolation path; record but never match the oracle.
        return {"error": "Unsupported:" + type(e).__name__}


def test_parametrize_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
