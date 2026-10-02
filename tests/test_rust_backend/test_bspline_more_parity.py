# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: BSpline factories/decomposition/approximation (621, 623, 906).

Covers `from_fit_points`, `ellipse_approximation`, `arc_approximation`,
`fit_points_to_cad_cv`, `fit_points_to_cubic_bezier`, `required_*`,
`points`/`derivatives`, `bezier_decomposition`, `approximation_params`,
`cubic_bezier_approximation`, plus the Cython `Basis`/`Evaluator` twins
(906 fixtures) against Rust.

Solver-based results (Gauss vs LAPACK differ ~1e-12) compare structure
exactly and control points with `isclose`; solver-free results compare
exactly. Not ported: `BSpline.from_nurbs_python_curve` (needs the optional
`geomdl` package, not installed; it only forwards `ctrlpts`/`order`/
`knotvector`/`weights` to `BSpline(...)`).
"""

from __future__ import annotations

import math
import random

import numpy as np
import pytest

from ezdxf.acc import USE_C_EXT
from ezdxf.math import ConstructionArc, ConstructionEllipse, Vec3
from ezdxf.math.bspline import (
    BSpline,
    fit_points_to_cad_cv,
    fit_points_to_cubic_bezier,
    required_control_points,
    required_fit_points,
)

from ._bridge import run_rust_runner

CASES: list[dict] = []


def case(kind: str, *args) -> None:
    CASES.append({"id": f"bm:{len(CASES)}", "fn": "bspline_more", "args": [kind, list(args)]})


rnd = random.Random(2026)


def rpts(n, flat=False):
    return [[round(rnd.uniform(-8, 8), 3), round(rnd.uniform(-8, 8), 3),
             0.0 if flat else round(rnd.uniform(-8, 8), 3)] for _ in range(n)]


DEF = [[0, 0, 0], [10, 20, 20], [30, 10, 25], [40, 10, 25], [50, 0, 30]]
FITS = [DEF, rpts(4), rpts(7), rpts(12), rpts(2), rpts(3), [[0, 0, 0]], [], [[1, 1, 1]] * 4]

for fit in FITS:
    for degree in (2, 3, 4):
        for method in ("chord", "uniform", "centripetal"):
            case("from_fit", fit, degree, method)
    case("cad_cv", fit, None)
    case("cad_cv", fit, [[1, 0, 0], [0, 1, 0]])
    case("cad_cv", fit, [[0, 0, 0], [0, 1, 0]])
    case("cad_cv", fit, [[1, 0, 0], [0, 1, 0], [1, 1, 0]])
    case("cubic_bezier", fit)

for order in range(-1, 8):
    case("required_fit", order, True)
    case("required_fit", order, False)
    case("required_cp", order)

ELLIPSES = [
    [[0, 0, 0], [5, 0, 0], [0, 0, 1], 0.5, 0, math.tau],
    [[1, 2, 3], [3, 1, 0], [0, 0, 1], 0.3, 0.5, 2.5],
    [[0, 0, 0], [4, 0, 0], [0, 0, 1], 1.0, 1.0, 0.5],
    [[0, 0, 0], [4, 0, 0], [0, 1, 1], 0.7, 0, math.pi],
]
for e in ELLIPSES:
    for n in (3, 8, 16, 33, 2, 1):
        case("ellipse_approx", e, n)
ARCS = [[[0, 0], 5, 0, 90], [[1, 2], 3.5, 30, 300], [[0, 0], 2, 270, 90], [[0, 0], 1, 0, 360]]
for arc in ARCS:
    for n in (3, 8, 16, 33, 2, 1):
        case("arc_approx", *arc, n)

SPLINES = []
for count, order in ((5, 4), (6, 3), (8, 4), (9, 5), (4, 4), (7, 2), (10, 4)):
    SPLINES.append([rpts(count), order, None, None])
SPLINES += [
    [DEF, 4, [0, 0, 0, 0, 0.5, 1, 1, 1, 1], None],
    [DEF, 3, [0, 0, 0, 0.5, 0.5, 1, 1, 1], None],
    [DEF, 4, [0, 1, 2, 3, 4, 5, 6, 7, 8], None],  # not clamped
    [DEF, 4, None, [1, 2, 1, 2, 1]],  # rational
    [rpts(12), 4, [0, 0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 3, 3, 3][:16], None],
    [rpts(9), 4, [0, 0, 0, 0, 1, 1, 1, 2, 2, 3, 3, 3, 3][:13], None],
    [rpts(10), 4, [0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 6, 6, 6], None],
    [rpts(8), 4, [0, 0, 0, 0, 2.5, 2.5, 5, 5, 5, 5, 5, 5][:12], None],
]
for sp in SPLINES:
    case("decomposition", sp)
    for level in (1, 2, 3, 4):
        case("bezier_approx", sp, level, None)
        case("approx_params", sp, level)
    for seg in (2, 5, 40):
        case("bezier_approx", sp, 3, seg)
    ts = [0, 0.1, 0.5, 0.99, 1.0, 2.5, -1]
    case("points", sp, ts)
    case("derivatives", sp, ts, 2)
    case("derivatives", sp, ts, 1)


def _v(x):
    if isinstance(x, Vec3):
        return [x.x, x.y, x.z]
    if isinstance(x, (list, tuple)):
        return [_v(i) for i in x]
    return x


def _out(s):
    return [s.count, s.order, list(s.knots()), _v(s.control_points)]


def _make(sp):
    return BSpline(sp[0], order=sp[1], knots=sp[2], weights=sp[3])


def _dispatch(kind, b):
    if kind == "from_fit":
        return _out(BSpline.from_fit_points(b[0], b[1], b[2]))
    if kind == "ellipse_approx":
        e = ConstructionEllipse(*b[0])
        return _out(BSpline.ellipse_approximation(e, b[1]))
    if kind == "arc_approx":
        return _out(BSpline.arc_approximation(ConstructionArc(b[0], b[1], b[2], b[3]), b[4]))
    if kind == "cad_cv":
        return _out(fit_points_to_cad_cv(b[0], b[1]))
    if kind == "cubic_bezier":
        return _out(fit_points_to_cubic_bezier(b[0]))
    if kind == "required_fit":
        return required_fit_points(b[0], b[1])
    if kind == "required_cp":
        return required_control_points(b[0])
    s = _make(b[0])
    if kind == "decomposition":
        return [_v(c) for c in s.bezier_decomposition()]
    if kind == "bezier_approx":
        return [_v(list(c.control_points)) for c in s.cubic_bezier_approximation(b[1], b[2])]
    if kind == "approx_params":
        return list(s.approximation_params(b[1]))
    if kind == "points":
        return _v(list(s.points(b[1])))
    if kind == "derivatives":
        return _v(list(s.derivatives(b[1], b[2])))
    raise AssertionError(kind)


EXACT = {"required_fit", "required_cp", "decomposition", "approx_params", "points", "derivatives"}


def python_expected(c):
    try:
        return _dispatch(c["args"][0], c["args"][1])
    except Exception as e:  # compared by exception type name
        return {"error": type(e).__name__}


def _close(a, b):
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(_close(x, y) for x, y in zip(a, b))
    if isinstance(a, float) or isinstance(b, float):
        return math.isclose(a, b, rel_tol=1e-6, abs_tol=1e-7)
    return a == b


def _same(kind, want, got):
    if isinstance(want, dict) or isinstance(got, dict):
        return want == got
    if kind in EXACT:
        return want == got
    # [count, order, knots, cps]: structure exact, points loose
    if kind in ("from_fit", "ellipse_approx", "arc_approx", "cad_cv", "cubic_bezier"):
        return want[:3] == got[:3] and _close(want[3], got[3])
    return _close(want, got)


def test_bspline_more_matches_python(tmp_path):
    actual = run_rust_runner(CASES, tmp_path, "dxf-math", "math_runner")
    bad = []
    for c in CASES:
        want, got = python_expected(c), actual[c["id"]]
        if not _same(c["args"][0], want, got):
            bad.append((c["id"], c["args"][0], want, got))
    assert not bad, f"{len(bad)} mismatches, first: {bad[:3]}"


# --- 906: Cython Basis/Evaluator on the upstream fixtures (uniform knots) ---
acc_bspline = pytest.importorskip("ezdxf.acc.bspline")

COUNT, ORDER = 10, 4
KNOTS906 = list(range(COUNT + ORDER))
WEIGHTS906 = [1.0, 0.7, 0.6, 0.5, 0.5, 0.5, 0.5, 0.6, 0.7, 1.0]
POINTS906 = [
    [0.181, 0.753, 0.15], [0.527, 0.944, 0.176], [1.326, 1.015, 0.184],
    [1.086, 0.607, 0.185], [1.286, 1.468, 0.255], [1.451, 0.596, 0.175],
    [1.282, 0.703, 0.17], [0.79, 0.77, 0.169], [1.622, 0.831, 0.172],
    [1.099, 0.922, 0.163],
]
T906 = [float(t) for t in np.linspace(0, max(KNOTS906), 20)]
CASES906: list[dict] = []


def case906(*args) -> None:
    CASES906.append({"id": f"c906:{len(CASES906)}", "fn": args[0], "args": list(args[1:])})


for weights in (None, WEIGHTS906):
    spec = [KNOTS906, ORDER, COUNT, weights]
    for u in T906:
        case906("basis", spec, "find_span", u)
        case906("basis", spec, "basis_vector", u)
        case906("evals", spec, POINTS906, "point", u)
        for n in (0, 1, 2, 3):
            case906("evals", spec, POINTS906, "derivative", [u, n])
        for span in range(ORDER - 1, COUNT):
            case906("basis", spec, "basis_funcs", span, u)
            case906("basis", spec, "derivatives", span, u, 3)


def _cy_expected(c):
    fn, a = c["fn"], c["args"]
    knots, order, count, weights = a[0]
    basis = acc_bspline.Basis(tuple(knots), order, count, weights)
    if fn == "basis":
        q = a[1]
        if q == "find_span":
            return basis.find_span(a[2])
        if q == "basis_vector":
            return list(basis.basis_vector(a[2]))
        if q == "basis_funcs":
            return list(basis.basis_funcs(a[2], a[3]))
        return [list(r) for r in basis.basis_funcs_derivatives(a[2], a[3], a[4])]
    ev = acc_bspline.Evaluator(basis, [Vec3(p) for p in a[1]])
    if a[2] == "point":
        return _v(ev.point(a[3]))
    return _v(ev.derivative(a[3][0], a[3][1]))


def test_cython_bspline_906_matches_rust(tmp_path):
    actual = run_rust_runner(CASES906, tmp_path, "dxf-math", "math_runner")
    bad = []
    for c in CASES906:
        want, got = _cy_expected(c), actual[c["id"]]
        if isinstance(want, list):
            ok = _close_exact(want, got)
        else:
            ok = want == got
        if not ok:
            bad.append((c["id"], want, got))
    assert not bad, f"{len(bad)} mismatches, first: {bad[:3]}"


def _close_exact(a, b):
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(_close_exact(x, y) for x, y in zip(a, b))
    return a == b


# --- 901/902: Cython Vec2/Vec3 classes against Rust (reuse the pure-Python cases) ---
def test_cython_vec3_class_matches_rust(tmp_path, monkeypatch):
    from ezdxf.acc import vector as cy
    from . import test_vec3_parity as m

    monkeypatch.setattr(m, "Vec3", cy.Vec3)
    from ._bridge import assert_parity

    assert_parity(m.CASES, m.python_expected, tmp_path)


def test_cython_vec2_class_matches_rust(tmp_path, monkeypatch):
    from ezdxf.acc import vector as cy
    from . import test_vec2_parity as m

    monkeypatch.setattr(m, "Vec2", cy.Vec2)
    from ._bridge import assert_parity

    assert_parity(m.CASES, m.python_expected, tmp_path)
