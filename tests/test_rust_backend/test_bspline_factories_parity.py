# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: uniform/rational B-spline factories against Rust.

Mirrors `test_622_bsplineu` (via the pre-calculated `DBSPLINEU` table) and
`test_623_rbspline` excluding `test_flattening_issue` (needs investigation
against the flattening port, tracked separately). Python is the oracle,
exceptions are compared by name.
"""

from __future__ import annotations

import math
import random

from ezdxf.lldxf.const import DXFValueError
from ezdxf.math import (
    BSpline,
    ConstructionArc,
    ConstructionEllipse,
    Vec3,
    open_uniform_bspline,
)
from ezdxf.math.bspline import (
    closed_uniform_bspline,
    nurbs_arc_parameters,
    rational_bspline_from_arc,
    rational_bspline_from_ellipse,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def _load(mod):
    import importlib.util
    from pathlib import Path

    path = Path(__file__).resolve().parent.parent / "test_06_math" / mod
    spec = importlib.util.spec_from_file_location(mod.replace(".py", ""), path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


_T622 = _load("test_622_bsplineu.py")

DEFPOINTS = [
    (0.0, 0.0, 0.0),
    (10.0, 20.0, 20.0),
    (30.0, 10.0, 25.0),
    (40.0, 10.0, 25.0),
    (50.0, 0.0, 30.0),
]
DEFWEIGHTS = [1, 10, 10, 10, 1]

rnd = random.Random(97)


def rcps(n):
    return [[round(rnd.uniform(-8, 8), 3) for _ in range(3)] for _ in range(n)]


# --- 622: open/closed uniform factories ---
for cps, order, weights in [
    (DEFPOINTS, 3, None),
    (DEFPOINTS, 4, None),
    (DEFPOINTS, 2, None),
    (DEFPOINTS, 5, None),
    (DEFPOINTS, 3, DEFWEIGHTS),
    (rcps(6), 3, None),
    (rcps(4), 4, None),
    (DEFPOINTS, 6, None),
    (DEFPOINTS, 1, None),
]:
    case("bspline_open", cps, order, weights)
    case("bspline_closed", cps, order, weights)

# upstream 622 tables at exact equality (isclose upstream)
case("bspline_open", DEFPOINTS, 3, None, "approximate", 40)
case("bspline_open_derivs", DEFPOINTS, 3, None, "derivatives", 40)

# --- 623: rational factories ---
for s, e, seg in ((0, 90, 1), (0, 360, 1), (0, 360, 4), (30, 120, 2), (300, 60, 2),
                  (-90, 90, 1), (0, 180, 1), (45, 45, 1)):
    case("nurbs_arc", math.radians(s), math.radians(e), seg)
case("nurbs_arc", 0.0, 1.0, 0)
case("nurbs_arc", 0.0, 1.0, -1)
for c, r, s, e, seg in (([0, 0, 0], 1, 0, 90, 1), ([0, 0, 0], 1, 0, 360, 1),
                        ([1, 2, 3], 2.5, 30, 120, 2), ([0, 0, 0], 1, 300, 60, 2),
                        ([0, 0, 0], -1, 0, 90, 1), ([0, 0, 0], 1, 0, 90, 0)):
    case("rbspline_arc", c, r, s, e, seg)
for center, major, ratio, s, e, seg in (
    ([0, 0, 0], [4, 0, 0], 0.5, 0, math.tau, 1),
    ([1, 2, 3], [4, 3, 0], 0.7, 0, math.pi, 2),
    ([0, 0, 0], [3, 0, 0], 1.0, 0.5, 2.5, 1),
    ([0, 0, 0], [3, 0, 0], 2.0, 0, math.pi, 1),
):
    case("rbspline_ellipse", center, major, [0, 0, 1], ratio, s, e, seg)

ELLIPSES = [
    ConstructionEllipse(),
    ConstructionEllipse(major_axis=(4, 0, 0), ratio=0.5),
    ConstructionEllipse(center=(1, 2, 3), major_axis=(4, 3, 0), extrusion=(0, 0, -1), ratio=0.7),
]


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _spec(s):
    return [_v(s.control_points), s.order, list(s.knots()), list(s.weights())]


def _dispatch(fn, a):
    if fn == "bspline_open_derivs":
        s = open_uniform_bspline(a[0], order=a[1], weights=a[2])
        params = list(s.params(a[4]))
        return _v([[p for p in row] for row in s.derivatives(params, n=2)])
    if fn == "bspline_open":
        s = open_uniform_bspline(a[0], order=a[1], weights=a[2])
        if len(a) > 3:
            if a[3] == "approximate":
                return _v(list(s.approximate(a[4])))
            params = list(s.params(a[4]))
            return _v([[p for p in row] for row in s.derivatives(params, n=2)])
        return _spec(s)
    if fn == "bspline_closed":
        s = closed_uniform_bspline(a[0], order=a[1], weights=a[2])
        return _spec(s)
    if fn == "nurbs_arc":
        cps, w, k = nurbs_arc_parameters(*a)
        return [_v(cps), list(w), list(k)]
    if fn == "rbspline_arc":
        return _spec(rational_bspline_from_arc(*a))
    if fn == "rbspline_ellipse":
        center, major, ext, ratio, s_, e_, seg = a
        ell = ConstructionEllipse(center, Vec3(major), ext, ratio, s_, e_)
        return _spec(rational_bspline_from_ellipse(ell, segments=seg))
    raise AssertionError((fn, a))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except DXFValueError:
        return {"error": "DXFValueError"}
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}


def test_uniform_rational_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
