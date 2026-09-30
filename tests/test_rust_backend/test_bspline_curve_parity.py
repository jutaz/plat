# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `BSpline` core against Rust (mirrors `test_621_bspline` in part).

Covered: construction/props/`is_clamped`/`normalize_knots`, `reverse`,
`transform`, `point`/`derivative`/`approximate`/`params`/`flattening`,
`insert_knot` (plain + rational), `knot_refinement`, `subdivide_params`,
`round_knots`. Not covered: interpolation factories (`from_fit_points`,
global/local interpolation need the linalg solvers), `bezier_decomposition`,
`split`/`measure`/`point_inversion`, ellipse/arc approximations.
`flattening` with zero/negative segment counts cannot terminate in the
oracle (infinite subdivision) and is excluded. Python is the oracle,
exceptions are compared by name (`DXFValueError` subclasses `ValueError`).
"""

from __future__ import annotations

import random

from ezdxf.lldxf.const import DXFValueError
from ezdxf.math import Matrix44, Vec3
from ezdxf.math.bspline import (
    BSpline,
    normalize_knots,
    round_knots,
    subdivide_params,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def _load_621():
    import importlib.util
    from pathlib import Path

    path = Path(__file__).resolve().parent.parent / "test_06_math" / "test_621_bspline.py"
    spec = importlib.util.spec_from_file_location("t621_bspline", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


_T621 = _load_621()

DEFPOINTS = [
    (0.0, 0.0, 0.0),
    (10.0, 20.0, 20.0),
    (30.0, 10.0, 25.0),
    (40.0, 10.0, 25.0),
    (50.0, 0.0, 30.0),
]
rnd = random.Random(83)


def rcps(n):
    return [[round(rnd.uniform(-8, 8), 3) for _ in range(3)] for _ in range(n)]


# --- module helpers ---
case("normalize_knots", [0, 0.25, 0.5, 0.75, 1.0])
case("normalize_knots", [0, 1, 2, 3, 4])
case("normalize_knots", [2, 3, 4, 5, 6])
case("normalize_knots", [])
case("normalize_knots", [3.0])
case("normalize_knots", [2.0, 2.0, 2.0])
for knots, tol in (([0.5, 0.5, 0.5000000000000006], 1e-9), ([1, 2, 3], 0), ([1, 2, 3], -1),
                   ([1, 2, 3], 1), ([0.1, 0.2], 0.01), ([1.5, 2.5], 2.0)):
    case("round_knots", knots, tol)
case("subdivide_params", [0.0, 1.0])
case("subdivide_params", [0.0, 0.5, 1.0])
case("subdivide_params", [3.0])
case("subdivide_params", [])

SPECS = [
    [DEFPOINTS, 3, None, None],
    [DEFPOINTS, 2, None, None],
    [DEFPOINTS, 4, None, None],
    [DEFPOINTS, 5, None, None],
    [DEFPOINTS, 4, [0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0], None],
    [DEFPOINTS, 4, [2.0, 2.0, 2.0, 2.0, 3.0, 6.0, 6.0, 6.0, 6.0], None],
    [DEFPOINTS, 4, [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0], None],
    [DEFPOINTS, 4, [0.0, 0.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 8.0], None],
    [[[0, 0], [10, 20], [30, 10], [40, 10], [50, 0], [60, 20], [70, 50], [80, 70]], 4, None, None],
    [[[0, 0], [0, 1], [1, 1]], 3, None, [1, 0.7071067811865476, 1]],
    [rcps(6), 3, None, None],
    [rcps(4), 2, None, None],
    [DEFPOINTS, 6, None, None],
    [DEFPOINTS, 4, [0.0, 0.0, 0.0, 0.0], None],
    [[[1, 2, 3]], 1, None, None],
]
OPS = [
    [],
    [["reverse"]],
    [["transform", list(Matrix44.translate(1, 2, 3))]],
    [["insert_knot", 0.5]],
    [["insert_knot", 0.0]],
    [["insert_knot", 1.0]],
    [["insert_knot", -0.5]],
    [["knot_refinement", [0.25, 0.75]]],
    [["reverse"], ["insert_knot", 0.5]],
]
for spec in SPECS:
    for ops in OPS:
        case("bspline", spec, ops, "props")
        case("bspline", spec, ops, "as_spec")
        for t in (0, 0.25, 0.5, 0.75, 1.0, 1.5, -0.5, 100.0):
            case("bspline", spec, ops, "point", t)
            for n in (0, 1, 2, 3):
                case("bspline", spec, ops, "derivative", [t, n])
        for n in (1, 2, 5, 20, 0):
            case("bspline", spec, ops, "approximate", n)
            case("bspline", spec, ops, "params", n)
        for dist, seg in ((0.01, 4), (0.1, 2), (1.0, 1)):
            case("bspline", spec, ops, "flattening", [dist, seg])

# upstream pre-calculated tables (exact here, isclose upstream)
for order, table in ((2, _T621.POINTS_ORDER_2), (3, _T621.POINTS_ORDER_3), (4, _T621.POINTS_ORDER_4)):
    spec = [DEFPOINTS, order, None, None]
    case("bspline", spec, [], "params", 20)
    for t in [round(i * 0.05, 10) for i in range(21)]:
        case("bspline", spec, [], "point", t)
case("bspline", [DEFPOINTS, 4, None, None], [], "derivative", [0.0, 2])


def _v(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _make(spec):
    cps, order, knots, weights = spec
    return BSpline(control_points=cps, order=order, knots=knots, weights=weights)


def _spec(s):
    return [_v(s.control_points), s.order, list(s.knots()), list(s.weights())]


def _dispatch(fn, a):
    if fn == "normalize_knots":
        return list(normalize_knots(a[0]))
    if fn == "round_knots":
        return list(round_knots(a[0], a[1]))
    if fn == "subdivide_params":
        return list(subdivide_params(a[0]))
    s = _make(a[0])
    for name, *vals in a[1]:
        if name == "reverse":
            s = s.reverse()
        elif name == "transform":
            s = s.transform(Matrix44(vals[0]))
        elif name == "insert_knot":
            s = s.insert_knot(*vals)
        elif name == "knot_refinement":
            s = s.knot_refinement(vals[0])
    q = a[2]
    if q == "props":
        return [s.count, s.order, s.degree, s.max_t, s.is_clamped, s.is_rational,
                list(s.knots()), list(s.weights()), _v(s.control_points)]
    if q == "as_spec":
        return _spec(s)
    if q == "point":
        return _v(s.point(a[3]))
    if q == "derivative":
        return _v(s.derivative(a[3][0], a[3][1]))
    if q == "approximate":
        return _v(list(s.approximate(a[3])))
    if q == "params":
        return list(s.params(a[3]))
    if q == "flattening":
        return _v(list(s.flattening(a[3][0], a[3][1])))
    raise AssertionError((fn, a))


def python_expected(c: dict):
    try:
        return _dispatch(c["fn"], c["args"])
    except DXFValueError:
        return {"error": "DXFValueError"}
    except AssertionError as e:
        if e.args and isinstance(e.args[0], tuple):
            raise
        return {"error": "AssertionError"}
    except IndexError:
        return {"error": "IndexError"}
    except ZeroDivisionError:
        return {"error": "ZeroDivisionError"}
    except ValueError:
        return {"error": "ValueError"}


def test_bspline_curve_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
