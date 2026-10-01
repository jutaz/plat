# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: BSpline point evaluation with imprecise knots against Rust (mirrors
test_issue_1284_spline_knot_imprecision.py). Reuses the dxf-math BSpline.
Python is the oracle.
"""

from __future__ import annotations

from ezdxf.math import BSpline

from ._bridge import assert_parity

CPS = [
        (159.5656249999983, 183.9117098801389, 0.0),
        (159.5656249999983, 184.9700432134714, 0.0),
        (161.2671023719358, 186.0283765468039, 0.0),
        (162.9685797438733, 187.0867098801363, 0.0),
        (165.9156249999978, 188.1450432134697, 0.0),
        (168.8626702561232, 189.2033765468022, 0.0),
        (172.2656249999982, 190.2617098801356, 0.0),
        (175.6685797438731, 191.320043213469, 0.0),
        (178.6156249999985, 192.3783765468024, 0.0),
        (181.5626702561221, 193.4367098801367, 0.0),
        (183.2641476280605, 194.495043213471, 0.0),
        (184.965624999998, 195.5533765468053, 0.0),
        (184.965624999998, 196.6117098801396, 0.0),
        (184.965624999998, 197.2448894245854, 0.0),
        (184.329228833606, 197.8993733974857, 0.0),
    ]
KNOTS = [
        0.5,
        0.5,
        0.5000000000000006,
        0.541666666666667,
        0.541666666666667,
        0.5833333333333331,
        0.5833333333333331,
        0.625,
        0.625,
        0.666666666666667,
        0.666666666666667,
        0.7083333333333331,
        0.7083333333333331,
        0.75,
        0.75,
        0.775274290106482,
        0.775274290106482,
        0.775274290106482,
    ]
WEIGHTS = [
        0.9999999999999996,
        0.9659258262890682,
        1.0,
        0.9659258262890679,
        1.0,
        0.9659258262890679,
        1.0,
        0.9659258262890679,
        1.0,
        0.9659258262890679,
        1.0,
        0.9659258262890679,
        1.0,
        0.97933118676379,
        0.9837370734582357,
    ]

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


# upstream: point(0) must not be the null vector
case("bspline_point", CPS, 3, KNOTS, WEIGHTS, 0)
for _u in (0.0, 0.5, 0.5000000000000006, 0.52, 0.6, 0.75, 0.775274290106482, 0.7752742901064821, 0.8, 1.0, -1.0):
    case("bspline_point", CPS, 3, KNOTS, WEIGHTS, _u)
case("bspline_point", CPS, 3, KNOTS, None, 0)
case("bspline_point", CPS, 3, None, None, 0.5)
case("bspline_point", CPS, 3, None, WEIGHTS, 0.5)
case("bspline_point", CPS, 3, KNOTS[:-1], WEIGHTS, 0)  # wrong knot count


def python_expected(c: dict):
    cps, order, knots, weights, u = c["args"]
    try:
        p = BSpline(cps, order, knots, weights).point(u)
    except (ValueError, ZeroDivisionError, IndexError, TypeError) as e:
        return {"error": type(e).__name__}
    return [p.x, p.y, p.z, p.is_null]


def test_bspline_point_knot_imprecision_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-addons", "addons_runner")
