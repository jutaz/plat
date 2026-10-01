# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.render.curves` Bezier / Spline / EulerSpiral vertex generation.

Layout calls are replaced by a recording layout; the oracle is the live
Python class. `random_2d_path` / `random_3d_path` are covered in
test_render_small_core_parity.py. Fit-point splines go through the ported
Gauss solver (not LAPACK) and are compared with a tolerance.
"""

from __future__ import annotations

import math
import random

from ezdxf.math import Matrix44, Vec3
from ezdxf.render import Bezier, EulerSpiral, Spline

from ._bridge import assert_parity, run_rust_runner

CASES: list[dict] = []
APPROX = {"curve_spline:fit", "curve_euler:spline"}


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def L3(v):
    v = Vec3(v)
    return [v.x, v.y, v.z]


class Rec:
    def add_polyline3d(self, points, dxfattribs=None):
        self.out = {"is3d": True, "vertices": [L3(p) for p in points]}

    def add_polyline2d(self, points, dxfattribs=None):
        self.out = {"is3d": False, "vertices": [L3(p) for p in points]}

    def add_open_spline(self, control_points, degree, knots, dxfattribs=None):
        self.out = {"degree": degree, "knots": list(knots),
                    "cps": [L3(p) for p in control_points]}


rng = random.Random(5)


def rp(z=True):
    return [rng.uniform(-5, 5), rng.uniform(-5, 5), rng.uniform(-5, 5) if z else 0.0]


# ---- Bezier ---------------------------------------------------------------
case("curve_bezier", [["start", [0, 0, 0], [5, 0, 0]],
                      ["append", [10, 5, 0], [-3, 0, 0], None, 20]], False)
case("curve_bezier", [["start", [0, 0, 0], [5, 0, 0]],
                      ["append", [10, 5, 0], [-3, 0, 0], None, 20]], True)
case("curve_bezier", [["start", [0, 0, 0], [5, 0, 0]],
                      ["append", [10, 5, 1], [-3, 0, 0], [3, 1, 0], 7],
                      ["append", [20, 0, 0], [0, 4, 0], [0, -4, 0], 1]], False)
case("curve_bezier", [["start", [0, 0, 0], [1, 0, 0]]], False)
case("curve_bezier", [], False)
case("curve_bezier", [["start", [0, 0, 0], [1, 0, 0]], ["append", [1, 1, 0], [1, 0, 0], None, 0]], False)
for n in (2, 3, 5):
    ops = [["start", rp(False), rp(False)]]
    for _ in range(n):
        ops.append(["append", rp(False), rp(False), rng.choice([None, rp(False)]),
                    rng.randint(1, 30)])
    case("curve_bezier", ops, False)
    ops = [["start", rp(), rp()]]
    for _ in range(n):
        ops.append(["append", rp(), rp(), rng.choice([None, rp()]), rng.randint(1, 30)])
    case("curve_bezier", ops, False)

# ---- Spline -----------------------------------------------------------------
KINDS = ("fit", "open", "uniform", "closed", "open_r", "uniform_r", "closed_r")
for kind in KINDS:
    for n, degree, seg in ((6, 3, 40), (5, 2, 10), (8, 3, 100), (4, 3, 7), (3, 3, 10), (2, 2, 5)):
        for z in (True, False):
            pts = [rp(z) for _ in range(n)]
            w = [rng.uniform(0.5, 3) for _ in range(n)]
            method = rng.choice(["uniform", "chord", "centripetal", "arc"]) if kind == "fit" else "chord"
            case("curve_spline", kind, pts, seg, degree, method, w)
case("curve_spline", "fit", [rp() for _ in range(5)], 20, 3, "bogus", None)
case("curve_spline", "open_r", [rp() for _ in range(5)], 20, 3, "chord", [1.0, 2.0])
case("curve_spline", "open", [rp() for _ in range(5)], 0, 3, "chord", None)
case("curve_spline", "closed", [], 10, 3, "chord", None)

# ---- EulerSpiral ----------------------------------------------------------
MATS = [None, Matrix44.translate(1, 2, 3), Matrix44.z_rotate(0.7) @ Matrix44.translate(-2, 0.5, 0),
        Matrix44.scale(2, 3, 1)]
for curv in (1.0, 0.5, 2.0):
    for length, seg in ((1.0, 100), (3.0, 10), (0.0, 5)):
        for m in MATS:
            case("curve_euler", curv, "polyline", length, seg, 3, list(m) if m else None)
    case("curve_euler", curv, "polyline", 1.0, 0, 3, None)
    for length, seg, degree in ((2.0, 10, 3), (5.0, 10, 3), (3.0, 8, 2)):
        for m in MATS:
            case("curve_euler", curv, "spline", length, seg, degree, list(m) if m else None)


def _spline(a):
    kind, pts, seg, degree, method, w = a
    s = Spline(pts, segments=seg)
    r = Rec()
    fn = {
        "fit": lambda: s.render_as_fit_points(r, degree=degree, method=method),
        "open": lambda: s.render_open_bspline(r, degree),
        "uniform": lambda: s.render_uniform_bspline(r, degree),
        "closed": lambda: s.render_closed_bspline(r, degree),
        "open_r": lambda: s.render_open_rbspline(r, w, degree),
        "uniform_r": lambda: s.render_uniform_rbspline(r, w, degree),
        "closed_r": lambda: s.render_closed_rbspline(r, w, degree),
    }[kind]
    fn()
    return r.out


def _bezier(a):
    ops, force3d = a
    b = Bezier()
    for op in ops:
        if op[0] == "start":
            b.start(op[1], op[2])
        else:
            b.append(op[1], op[2], op[3], op[4])
    r = Rec()
    b.render(r, force3d=force3d)
    return r.out


def _euler(a):
    curv, kind, length, seg, degree, m = a
    e = EulerSpiral(curv)
    mat = Matrix44(m) if m else None
    r = Rec()
    if kind == "polyline":
        e.render_polyline(r, length=length, segments=seg, matrix=mat)
        return {"vertices": r.out["vertices"]}
    e.render_spline(r, length=length, fit_points=seg, degree=degree, matrix=mat)
    return r.out


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        return {"curve_bezier": _bezier, "curve_spline": _spline, "curve_euler": _euler}[fn](a)
    except Exception as e:  # noqa: BLE001 - error type name crosses the bridge
        return {"error": type(e).__name__}


def _close(w, g):
    if isinstance(w, dict) and isinstance(g, dict):
        return w.keys() == g.keys() and all(
            (k == "degree" and w[k] == g[k]) or (k == "knots" and w[k] == g[k]) or
            (k not in ("degree", "knots") and _close(w[k], g[k])) for k in w)
    if isinstance(w, list) and isinstance(g, list):
        return len(w) == len(g) and all(_close(x, y) for x, y in zip(w, g))
    if isinstance(w, float) or isinstance(g, float):
        return math.isclose(w, g, rel_tol=1e-8, abs_tol=1e-9)
    return w == g


def _is_approx(c):
    return (c["fn"] == "curve_spline" and c["args"][0] == "fit") or (
        c["fn"] == "curve_euler" and c["args"][1] == "spline")


def test_render_small_curves_match_python(tmp_path):
    exact = [c for c in CASES if not _is_approx(c)]
    assert_parity(exact, python_expected, tmp_path, "dxf-tools", "tools_runner")
    approx = [c for c in CASES if _is_approx(c)]
    actual = run_rust_runner(approx, tmp_path, "dxf-tools", "tools_runner")
    bad = [(c["id"], python_expected(c), actual[c["id"]]) for c in approx
           if not _close(python_expected(c), actual[c["id"]])]
    assert not bad, f"Rust/Python mismatches: {bad}"
