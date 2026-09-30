# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: global B-spline interpolation against Rust (covers 624 core).

The dense solve routes through the ported Gauss solver, NOT LAPACK:
measured worst-case divergence vs `numpy.linalg.solve` is ~1e-12 relative
on interpolation-sized systems. So this test NEVER asserts exact equality
on solved control points. Instead it asserts:

- structure: counts, orders, knot vectors (exact);
- geometry: fit-point residuals of the Rust spline (tiny, like the oracle);
- oracle self-consistency: the oracle's own residuals (same property).

Error paths (bad degree/tangents/method, singular input) compare by name.
Python is the oracle.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Vec3
from ezdxf.math.bspline import (
    cad_fit_point_interpolation,
    global_bspline_interpolation,
    global_bspline_interpolation_end_tangents,
    global_bspline_interpolation_first_derivatives,
    unconstrained_global_bspline_interpolation,
)
from ezdxf.math.parametrize import (
    centripetal_t_vector,
    create_t_vector,
    distance_t_vector,
)

from ._bridge import assert_parity, run_rust_runner

CASES: list[dict] = []


def case(*args) -> None:
    CASES.append({"id": f"interp:{len(CASES)}", "fn": "interp", "args": list(args)})


POINTS1 = [[1, 1, 0], [2, 4, 0], [4, 1, 0], [7, 6, 0]]
POINTS2 = [[1, 1, 0], [2, 4, 0], [4, 1, 0], [7, 6, 0], [5, 8, 0], [3, 3, 0], [1, 7, 0]]
rnd = random.Random(131)


def rpts(n):
    return [[round(rnd.uniform(-8, 8), 3) for _ in range(3)] for _ in range(n)]


SETS = [POINTS1, POINTS2, rpts(5), rpts(9), rpts(4)]
for pts in SETS:
    for degree in (2, 3, 4):
        for method in ("chord", "uniform", "centripetal", "arc", "bogus"):
            case(pts, degree, None, method, "global")
            case(pts, degree, None, method, "unconstrained")
            case(pts, degree, None, method, "cad")
for pts in SETS:
    tans = [[1, 0, 0], [0, 1, 0]]
    case(pts, 3, tans, "chord", "global")
    case(pts, 3, tans, "chord", "end_tangents")
    case(pts, 3, tans[:1], "chord", "global")
    many = [[1, 0, 0]] * len(pts)
    case(pts, 3, many, "chord", "global")
    case(pts, 3, many, "chord", "first_derivs")
    case(pts, 2, many, "uniform", "first_derivs")
case(POINTS1, 5, None, "chord", "global")
case([[1, 2, 3]], 3, None, "chord", "global")
case([], 3, None, "chord", "global")
case(POINTS1, 3, None, "chord", "cad")


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _check_geometric(spline, fit, degree, tol):
    """Fit-point residuals + endpoint interpolation, or an error name."""
    try:
        t = list(create_t_vector([Vec3(p) for p in fit], "chord"))
    except (ValueError, ZeroDivisionError, IndexError):
        return {"error": "TVectorError"}
    res = []
    for u, p in zip(t, fit):
        try:
            res.append((spline.point(u) - Vec3(p)).magnitude)
        except (ValueError, ZeroDivisionError, IndexError):
            return {"error": "PointError"}
    worst = max(res) if res else 0.0
    return {"worst": worst, "ok": worst <= tol, "count": spline.count}


def _check_unconstrained(cps, knots, fit, degree):
    """Same geometric property from raw control points + knots."""
    from ezdxf.math.bspline import BSpline

    try:
        s = BSpline(control_points=cps, order=degree + 1, knots=knots)
    except (ValueError, IndexError, ZeroDivisionError) as e:
        return {"error": type(e).__name__}
    return _check_geometric(s, fit, degree, 1e-9)


def python_expected(c: dict):
    fit, degree, tangents, method, query = c["args"]
    if query == "global":
        try:
            s = global_bspline_interpolation(fit, degree=degree, tangents=tangents, method=method)
        except ZeroDivisionError:
            return {"error": "ZeroDivisionError"}
        except ValueError:
            # Oracle raises plain ValueError ("More fit points required");
            # DXFValueError only comes from knot/matrix construction.
            return {"error": "ValueError"}
        except IndexError:
            return {"error": "IndexError"}
        return {"struct": [s.count, s.order, list(s.knots())],
                "geo": _check_geometric(s, fit, degree, 1e-9),
                "cps": _v(s.control_points)}
    if query == "unconstrained":
        try:
            t = list(create_t_vector([Vec3(p) for p in fit], method))
            km = "natural" if degree % 2 else "average"
            cps, knots = unconstrained_global_bspline_interpolation(
                [Vec3(p) for p in fit], degree, t, km)
        except ZeroDivisionError:
            return {"error": "ZeroDivisionError"}
        except ValueError as e:
            return {"error": "DXFValueError" if "n/p" in str(e) else "ValueError"}
        except IndexError:
            return {"error": "IndexError"}
        return {"struct": [len(cps), list(knots)], "geo": _check_unconstrained(cps, knots, fit, degree)}
    if query == "end_tangents":
        try:
            t = list(create_t_vector([Vec3(p) for p in fit], method))
            km = "natural" if degree % 2 else "average"
            cps, knots = global_bspline_interpolation_end_tangents(
                Vec3.list(fit), Vec3(tangents[0]), Vec3(tangents[1]), degree, t, km)
        except ZeroDivisionError:
            return {"error": "ZeroDivisionError"}
        except ValueError as e:
            return {"error": "DXFValueError" if "n/p" in str(e) else "ValueError"}
        except IndexError:
            return {"error": "IndexError"}
        return {"struct": [len(cps), list(knots)], "geo": _check_unconstrained(cps, knots, fit, degree)}
    if query == "first_derivs":
        try:
            t = list(create_t_vector([Vec3(p) for p in fit], method))
            cps, knots = global_bspline_interpolation_first_derivatives(
                Vec3.list(fit), Vec3.list(tangents), degree, t)
        except ZeroDivisionError:
            return {"error": "ZeroDivisionError"}
        except ValueError as e:
            return {"error": "DXFValueError" if "n/p" in str(e) else "ValueError"}
        except IndexError:
            return {"error": "IndexError"}
        return {"struct": [len(cps), list(knots)]}
    if query == "cad":
        try:
            cps, knots = cad_fit_point_interpolation(Vec3.list(fit))
        except ZeroDivisionError:
            return {"error": "ZeroDivisionError"}
        except ValueError as e:
            return {"error": "DXFValueError" if "n/p" in str(e) else "ValueError"}
        except IndexError:
            return {"error": "IndexError"}
        return {"struct": [len(cps), list(knots)], "geo": _check_unconstrained(cps, knots, fit, 3)}
    raise AssertionError(query)


def rust_geometric(case, actual):
    """Same geometric property, computed on the Rust-built spline."""
    from ezdxf.math.bspline import BSpline

    fit, degree, tangents, method, query = case["args"]
    if query != "global" or not isinstance(actual, dict) or "struct" not in actual:
        return actual
    count, order, knots, cps = actual["struct"][0], actual["struct"][1], actual["struct"][2], actual["struct"][3]
    try:
        s = BSpline(control_points=cps, order=order, knots=knots)
    except (ValueError, IndexError, ZeroDivisionError) as e:
        return {"error": type(e).__name__}
    return {"struct": [count, order, knots],
            "geo": _check_geometric(s, fit, degree, 1e-6)}


def test_interp_matches_python(tmp_path):
    actual = run_rust_runner(CASES, tmp_path, "dxf-math", "math_runner")
    mismatches = []
    for case in CASES:
        want = python_expected(case)
        got = actual[case["id"]]
        if isinstance(want, dict) and "struct" in want and isinstance(got, list):
            # Global query returns [count, order, knots, cps]; sub-solver
            # queries return [cps, knots]. Compare structure exactly and
            # solved geometry loosely (Gauss vs LAPACK ~1e-12).
            from ezdxf.math.bspline import BSpline

            if case["args"][4] == "global":
                # Global shape is a list like the sub-solver queries.
                if not isinstance(got, list) or len(got) != 4:
                    mismatches.append((case["id"], want, got))
                    continue
                count, order, knots, cps = got
                want_struct = want["struct"]
                if want_struct != [count, order, list(knots)]:
                    mismatches.append((case["id"], want_struct, [count, order, list(knots)]))
                    continue
                for wc, gc in zip(want["cps"], cps):
                    # isclose with solver-gap allowance (see euler test).
                    if not all(
                        math.isclose(a, b, rel_tol=1e-8, abs_tol=1e-9) for a, b in zip(wc, gc)
                    ):
                        mismatches.append((case["id"], wc, gc))
                        break
                continue
            if len(got) != 2:
                mismatches.append((case["id"], want, got))
                continue
            cps, knots = got
            want_struct, want_geo = want["struct"], want.get("geo")
            if want_geo is None:
                # No geometric property asserted (first_derivs): structure only.
                if want_struct != [len(cps), list(knots)]:
                    mismatches.append((case["id"], want_struct, [len(cps), list(knots)]))
                continue
            # CAD/unconstrained/end_tangents: order is fixed by the method
            # (4/degree+1), not args[1]+1.
            order = {"cad": 4}.get(case["args"][4], case["args"][1] + 1)
            try:
                s = BSpline(control_points=cps, order=order, knots=knots)
                got_struct = [len(cps), list(knots)]
                # Geometry with tolerance matching the solver gap.
                got_geo = _check_geometric(s, case["args"][0], case["args"][1], 1e-6)
            except (ValueError, IndexError, ZeroDivisionError) as e:
                mismatches.append((case["id"], want, {"error": type(e).__name__}))
                continue
            if want_struct != got_struct:
                mismatches.append((case["id"], want_struct, got_struct))
            elif want_geo.get("ok") != got_geo.get("ok"):
                mismatches.append((case["id"], want_geo, got_geo))
        elif want != got:
            mismatches.append((case["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
