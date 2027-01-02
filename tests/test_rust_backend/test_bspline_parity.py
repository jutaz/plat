# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: knot vectors, `Basis` and `Evaluator` against Rust.

Mirrors `test_620_knot` and `test_627_bspline_basis`. Python is the oracle,
exceptions are compared by name (`DXFValueError` subclasses `ValueError`).
"""

from __future__ import annotations

import random

from ezdxf.lldxf.const import DXFValueError
from ezdxf.math import Vec3
from ezdxf.math._vector import Vec3 as _PureVec3
from ezdxf.math import Basis as _CyBasis
from ezdxf.math._bspline import Basis as _PyBasis
from ezdxf.math._bspline import Evaluator as _PyEvaluator
try:
    from ezdxf.acc.bspline import Evaluator as _CyEvaluator
except ImportError:
    _CyEvaluator = None
from ezdxf.math.bspline import (
    bspline_basis,
    bspline_basis_vector,
    open_uniform_knot_vector,
    required_knot_values,
    uniform_knot_vector,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


# --- 620: knot vectors (upstream tables + edges) ---
for count, order in ((5, 2), (7, 3), (9, 4), (5, 5), (3, 2), (4, 4), (2, 2),
                     (5, 1), (5, 6), (1, 2), (0, 2), (4, 0)):
    case("knots_required", count, order)
for count, order in ((5, 2), (7, 3), (9, 4), (4, 3), (6, 2), (2, 3), (3, 3)):
    for norm in (False, True):
        case("knots_uniform", count, order, norm)
        case("knots_open", count, order, norm)
case("knots_uniform", 0, 1, True)
case("knots_open", 2, 3, True)


def _open(count, degree):
    return list(open_uniform_knot_vector(count, order=degree + 1))


# --- 627: Basis surface ---
SPECS = []
for count, degree in ((10, 3), (5, 2), (4, 1), (7, 4), (5, 1)):
    SPECS.append([_open(count, degree), degree + 1, count, None])
# rational basis (weights) + uniform knots (linear-search branch)
SPECS.append([_open(6, 2), 3, 6, [1.0, 0.5, 2.0, 1.0, 1.0, 3.0]])
SPECS.append([list(uniform_knot_vector(7, 3)), 3, 7, None])
SPECS.append([_open(4, 2), 3, 4, [1.0, 1.0]])
rnd = random.Random(71)


def rcps(n):
    return [[round(rnd.uniform(-5, 5), 3) for _ in range(3)] for _ in range(n)]


CPS = {i: rcps(spec[2]) for i, spec in enumerate(SPECS)}
for i, spec in enumerate(SPECS):
    case("basis", spec, "props")
    for u in (0, 2, 2.5, 3.5, 4, -1.0, 0.5, 100.0):
        case("basis", spec, "find_span", u)
        case("basis", spec, "basis_vector", u)
        case("bbasis_vector", u, spec[2], spec[1] - 1, spec[0])
        for idx in range(-1, spec[2] + 1):
            case("bbasis", u, idx, spec[1] - 1, spec[0])
    for span in range(-1, spec[2] + 1):
        for u in (0.5, 2.0, 3.25):
            case("basis", spec, "basis_funcs", span, u)
            for n in (-1, 0, 1, 2, 3):
                case("basis", spec, "derivatives", span, u, n)
    for u in (0, 1.5, 3.0, 100.0):
        case("evals", spec, CPS[i], "point", u)
        for n in (-1, 0, 1, 2):
            case("evals", spec, CPS[i], "derivative", [u, n])

# invalid constructions + empty knots
case("basis", [[0, 0, 1], 2, 2, None], "props")
case("basis", [[0, 0, 0, 1, 1, 1], 3, 4, [1.0]], "props")
case("basis", [[], 0, 0, None], "props")


def _v(value):
    # `_bspline.py` works in the pure-Python vector types internally.
    if isinstance(value, (Vec3, _PureVec3)):
        return [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _basis(spec):
    knots, order, count, weights = spec
    # The live oracle is the Cython class; degenerate objects it rejects
    # (order<2, count<2) fall back to the pure-Python twin, whose errors
    # (e.g. IndexError on empty knots) are also part of the oracle surface.
    try:
        basis = _CyBasis(knots=knots, order=order, count=count, weights=weights)
    except ValueError:
        basis = _PyBasis(knots=knots, order=order, count=count, weights=weights)
    return basis


def _is_fallback(spec) -> bool:
    knots, order, count, weights = spec
    try:
        _CyBasis(knots=knots, order=order, count=count, weights=weights)
        return False
    except ValueError:
        return True


def _dispatch(fn, a):
    if fn == "knots_required":
        return required_knot_values(*a)
    if fn == "knots_uniform":
        return list(uniform_knot_vector(*a))
    if fn == "knots_open":
        return list(open_uniform_knot_vector(*a))
    if fn == "bbasis":
        return bspline_basis(*a)
    if fn == "bbasis_vector":
        return list(bspline_basis_vector(*a))
    if fn == "basis":
        fallback = _is_fallback(a[0])
        b = _basis(a[0])
        q = a[1]
        if q == "props":
            if fallback:
                # Degenerate twin object: whole-query parity (the error
                # surfaces inside `max_t`, not at construction).
                try:
                    return [b.degree, b.order, b.max_t, list(b.knots), list(b.weights), b.is_rational]
                except IndexError:
                    return {"error": "IndexError"}
                except ValueError:
                    return {"error": "ValueError"}
            return [b.degree, b.order, b.max_t, list(b.knots), list(b.weights), b.is_rational]
        if q == "find_span":
            return b.find_span(a[2])
        if q == "basis_funcs":
            return list(b.basis_funcs(a[2], a[3]))
        if q == "basis_vector":
            return list(b.basis_vector(a[2]))
        if q == "derivatives":
            return _v(b.basis_funcs_derivatives(a[2], a[3], a[4]))
    if fn == "evals":
        b = _basis(a[0])
        # Evaluator lives in the same implementation as its Basis.
        cls = _CyEvaluator if (_CyEvaluator is not None and isinstance(b, _CyBasis)) else _PyEvaluator
        e = cls(b, Vec3.list(a[1]))
        if a[2] == "point":
            return _v(e.point(a[3]))
        return _v(e.derivative(a[3][0], a[3][1]))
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


def test_bspline_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-math", "math_runner")
