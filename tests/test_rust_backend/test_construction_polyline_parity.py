# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ConstructionPolyline` / `ApproxParamT` / polyline intersections.

Mirrors `test_651_construction_polyline` (core), `test_652_approx_param_t`
(bezier + bspline curves through the ported samplers) and
`test_653_polyline_intersection` (sorted before compare, like upstream).
Python is the oracle, exceptions by name.
"""

from __future__ import annotations

import random

from ezdxf.math import (
    ApproxParamT,
    Bezier3P,
    Bezier4P,
    BSpline,
    ConstructionPolyline,
    Vec2,
    Vec3,
    intersect_polylines_2d,
    intersect_polylines_3d,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


POLY1 = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]
POLY2 = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 0, 0]]
rnd = random.Random(151)


def rpts(n, scale=5):
    return [[round(rnd.uniform(-scale, scale), 3) for _ in range(3)] for _ in range(n)]


POLYS = [POLY1, POLY2, [], [[1, 2, 3]], [[0, 0, 0], [0, 0, 0]],
         [[0, 0, 0], [1, 1, 1], [1, 1, 1], [2, 2, 2]], rpts(2), rpts(5), rpts(8)]
for verts in POLYS:
    for close in (False, True):
        for tol in (1e-9, 1e-6):
            spec = [verts, close, tol]
            case("polyline", spec, "props")
            for idx in (0, 1, 2, -1, 5, -9):
                case("polyline", spec, "data", idx)
            for d in (0.0, 0.5, 1.0, 2.5, 10.0, -1.0):
                case("polyline", spec, "index_at", d)
                case("polyline", spec, "vertex_at", d)
            for n in (2, 3, 5, 1, 0):
                case("polyline", spec, "divide", n)
            for length, force in ((1.0, False), (1.0, True), (0.5, True), (0.0, False), (-1.0, True)):
                case("polyline", spec, "divide_by_length", [length, force])

# --- 652: ApproxParamT over ported samplers ---
B3 = [[0, 0, 0], [1, 2, 0], [2, 4, 0]]
B4 = [[0, 0, 0], [1, 2, 0], [2, 4, 0], [3, 1, 0]]
SPLINE = [[[0, 0, 0], [1, 2, 0], [2, 4, 0], [3, 1, 0], [4, 2, 0]], 4, None]
# Non-normalized twin from 652 (max_t == 2.0 exercises the max_t path).
SPLINE2 = [[[0, 0], [1, 2], [2, 4], [3, 1], [4, 2]], 4,
           [0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 2.0, 2.0, 2.0]]
case("bezier_approx", "bezier3p", B3, 100, 1.0, "props")
case("bezier_approx", "bezier4p", B4, 100, 1.0, "props")
case("bspline_approx", SPLINE, "props")
case("bspline_approx", SPLINE2, "props")
for fn, spec in (("bezier_approx", ["bezier3p", B3, 100, 1.0]),
                   ("bezier_approx", ["bezier4p", B4, 100, 1.0]),
                   ("bspline_approx", [SPLINE]),
                   ("bspline_approx", [SPLINE2])):
    for q, vals in (("param_t", [0, 2.0, 4.472135954999586, -1.0, 99.0]),
                    ("distance", [0, 0.5, 1.0, -0.5, 5.0])):
        for v in vals:
            if fn == "bezier_approx":
                case(fn, *spec[:3], spec[3], q, v)
            else:
                case(fn, spec[0], q, v)

# --- 653: intersections (sorted before compare) ---
PAIRS2D = [
    ([[0, 1], [2, 1]], [[1, 0], [1, 2]]),
    ([[0, 0], [2, 0]], [[0, 1], [2, 1]]),
    ([[0, 1], [1, 1], [2, 1]], [[1, 0], [1, 1], [1, 2]]),
    ([[0, 0], [1, 1], [2, 2]], [[2, 0], [1, 1], [0, 2]]),
    ([[0, 0], [2, 2], [4, 0], [6, 2], [8, 0]], [[0, 2], [2, 0], [4, 2], [6, 0], [8, 2]]),
    ([[0, 0], [2, 2], [4, 0], [6, 2], [8, 0]], [[0, 4], [2, 2], [4, 4], [6, 2], [8, 4]]),
    ([[0, 0]], [[1, 1], [2, 2]]),
    ([[0, 0], [1, 1]], [[0, 0], [1, 1]]),
    ([[rnd.uniform(-5, 5), rnd.uniform(-5, 5)] for _ in range(6)],
     [[rnd.uniform(-5, 5), rnd.uniform(-5, 5)] for _ in range(6)]),
]
for p1, p2 in PAIRS2D:
    case("intersect2d", p1, p2)
    case("intersect2d", p1, p2, 1e-6)
PAIRS3D = [
    ([[0, 0, 0], [2, 2, 2]], [[2, 0, 0], [0, 2, 2]]),
    ([[0, 0, 0], [1, 0, 0]], [[0, 1, 0], [1, 1, 0]]),
    ([[0, 0, 0], [1, 1, 1], [2, 2, 2]], [[2, 0, 2], [1, 1, 1], [0, 2, 0]]),
    ([[0, 0, 0]], [[1, 1, 1], [2, 2, 2]]),
    ([[rnd.uniform(-5, 5), rnd.uniform(-5, 5), rnd.uniform(-5, 5)] for _ in range(5)],
     [[rnd.uniform(-5, 5), rnd.uniform(-5, 5), rnd.uniform(-5, 5)] for _ in range(5)]),
]
for p1, p2 in PAIRS3D:
    case("intersect3d", p1, p2)


def _v(value):
    if isinstance(value, (Vec3, Vec2)):
        return [value.x, value.y] if isinstance(value, Vec2) else [value.x, value.y, value.z]
    if isinstance(value, (tuple, list)):
        return [_v(x) for x in value]
    return value


def _dispatch(fn, a):
    if fn == "polyline":
        p = ConstructionPolyline(a[0][0], close=a[0][1], rel_tol=a[0][2])
        q = a[1]
        if q == "props":
            return [len(p), p.length, p.is_closed, _v(list(p))]
        if q == "data":
            d, prev, v = p.data(a[2])
            return [d, prev, _v(v)]
        if q == "index_at":
            return p.index_at(a[2])
        if q == "vertex_at":
            return _v(p.vertex_at(a[2]))
        if q == "divide":
            return _v(list(p.divide(a[2])))
        if q == "divide_by_length":
            return _v(list(p.divide_by_length(a[2][0], a[2][1])))
    if fn == "bezier_approx":
        kind, cps, n, maxt = a[0], a[1], a[2], a[3]
        cls = Bezier3P if kind == "bezier3p" else Bezier4P
        approx = ApproxParamT(cls(Vec3.list(cps)), segments=n)
        q = a[4]
        if q == "props":
            return [approx.max_t, approx._step, approx.polyline.length, len(approx.polyline)]
        if q == "param_t":
            return approx.param_t(a[5])
        if q == "distance":
            return approx.distance(a[5])
    if fn == "bspline_approx":
        spec = a[0]
        cps, order, knots = spec
        s = BSpline(cps, order=order, knots=knots) if knots else BSpline(cps, order=order)
        # Oracle: ApproxParamT samples s.point() itself (NOT s.max_t).
        approx = ApproxParamT(s, max_t=s.max_t, segments=100)
        q = a[1]
        if q == "props":
            return [approx.max_t, approx._step, approx.polyline.length, len(approx.polyline)]
        if q == "param_t":
            return approx.param_t(a[2])
        if q == "distance":
            return approx.distance(a[2])
    if fn == "intersect2d":
        return sorted(_v(intersect_polylines_2d(Vec2.list(a[0]), Vec2.list(a[1]),
                                                **({"abs_tol": a[2]} if len(a) > 2 else {}))))
    if fn == "intersect3d":
        return sorted(_v(intersect_polylines_3d(Vec3.list(a[0]), Vec3.list(a[1]))))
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
    except ArithmeticError:
        return {"error": "ArithmeticError"}
    except AssertionError as e:
        if e.args and isinstance(e.args[0], tuple):
            raise
        return {"error": "AssertionError"}


def test_construction_polyline_matches_python(tmp_path):
    from ._bridge import run_rust_runner

    # Intersection lists are unordered on both sides: sort before compare.
    actual = run_rust_runner(CASES, tmp_path, "dxf-math", "math_runner")
    mismatches = []
    for case in CASES:
        want = python_expected(case)
        got = actual[case["id"]]
        if case["fn"] in ("intersect2d", "intersect3d") and isinstance(want, list) and isinstance(got, list):
            if sorted(map(str, want)) != sorted(map(str, got)):
                mismatches.append((case["id"], want, got))
        elif want != got:
            mismatches.append((case["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
