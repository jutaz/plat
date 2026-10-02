# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.render.trace` geometry (test_707) against Rust.

LinearTrace / CurvedTrace / TraceBuilder cross as flat arg lists; entity export
(`virtual_entities` with a document) is covered by
test_render_leftovers_parity.py. `TraceBuilder.from_polyline` is driven with
an LWPOLYLINE created via `factory.new` (no Drawing).
"""

from __future__ import annotations

import math
import random

from ezdxf.entities import factory
from ezdxf.math import OCS, BSpline, ConstructionArc, Vec3
from ezdxf.render.trace import CurvedTrace, LinearTrace, TraceBuilder

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


# ---- LinearTrace (test_add_station*, faces, polygon, nearly parallel) -------
LIN = [
    [[[0, 0], 1, 2]],
    [[[0, 0], 1, 2], [[1, 0], 1]],
    [[[0, 0], 1, 2], [[0, 0], 3]],
    [[[0, 0], 1, 1], [[1, 0], 0, 0]],
    [[[0, 0], 1, 1], [[1, 0], 1, 1], [[1, 1], 1, 1], [[0, 1], 1, 1], [[0, 0], 1, 1]],
    [[[0, 0], 1, 1], [[2, 0], 1, 1], [[4, 0], 1, 1]],
    [[[0, 0], 1, 0.5], [[2, 0], 1, 1], [[4, 2], 1, 1]],
    [[[100, 0], 30, 30], [[100000, 0], 30, 30], [[0, 0.001], 30, 30]],
    [[[0, 100], 30, 30], [[0, 100000], 30, 30], [[0.001, 0], 30, 30]],
    [[[0, 0], 1, 1], [[1, 0], 1, 1], [[1, 0], 2, 2], [[2, 0], 1, 1]],
    [[[0, 0], 1, 1], [[1, 0], 1, 1], [[0, 0], 1, 1]],
    [[[0, 0], 0, 0], [[1, 1], 0, 0], [[2, 0], 0, 0]],
    [[[0, 0], 1, 1], [[1, 1e-13], 1, 1], [[2, 0], 1, 1]],
]
for st in LIN:
    case("linear_trace", st)
rng = random.Random(11)
for _ in range(40):
    n = rng.choice([2, 3, 5, 8])
    st = [[[rng.uniform(-5, 5), rng.uniform(-5, 5)], rng.uniform(0, 2), rng.uniform(0, 2)]
          for _ in range(n)]
    if rng.random() < 0.4:
        st.append([list(st[0][0]), 1.0, 1.0])
    case("linear_trace", st)

# ---- CurvedTrace --------------------------------------------------------
case("curved_spline", [[1, 0, 0], [3, 1, 0], [5, -1, 0], [6, 0, 0]], 3, 2, 1, 10)
case("curved_spline", [[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0], [6, 1, 0]], 4, 0.5, 2, 7)
case("curved_spline", [[0, 0, 0], [1, 2, 5], [3, 2, 1]], 3, 1, 1, 4)
case("curved_arc", [0, 0], 1, 0, 90, 1, 1, 64)
case("curved_arc", [1, 2], 2.5, 30, 300, 0.5, 2, 16)
case("curved_arc", [1, 2], 2.5, 300, 30, 0.5, 2, 16)
case("curved_arc", [0, 0], 1, 0, 1, 1, 1, 64)
case("curved_arc", [0, 0], 1, 0, 360, 1, 0, 8)
case("curved_arc", [0, 0], 0, 0, 90, 1, 1, 64)
case("curved_arc", [0, 0], -1, 0, 90, 1, 1, 64)
case("curved_arc", [0, 0], 1, 10, 10, 1, 1, 64)

# ---- TraceBuilder.from_polyline (LWPOLYLINE) ---------------------------------
Z = [0, 0, 1]
case("trace_builder", [[421846.9857097387, -36908.41493252141, 0.0, 50.0, 0.52056705],
                       [421846.9857097387, -36908.41493252139, 0.0, 50.0, 0.52056705]],
     True, 64, Z, 0)
case("trace_builder", [[0, 0, 1, 1, 0], [4, 0, 1, 1, 0], [4, 3, 1, 1, 0], [0, 3, 1, 1, 0]],
     False, 64, Z, 0)
case("trace_builder", [[0, 0, 1, 1, 0], [4, 0, 1, 1, 0], [4, 3, 1, 1, 0], [0, 3, 1, 1, 0]],
     True, 64, [0, 0, 1], 2)
case("trace_builder", [[0, 0, 1, 1, 0], [4, 0, 1, 1, 0], [4, 3, 1, 1, 0], [0, 3, 1, 1, 0]],
     True, 64, [1, 1, 1], 2.5)
case("trace_builder", [[0, 0, 1, 2, 0.5], [4, 0, 1, 1, 0], [4, 3, 2, 2, -0.7], [0, 3, 1, 1, 0]],
     False, 16, Z, 0)
case("trace_builder", [[0, 0, 1, 2, 0.5], [4, 0, 1, 1, 0], [4, 3, 2, 2, -0.7], [0, 3, 1, 1, 0]],
     True, 16, [0, 1, 0], 1)
case("trace_builder", [[0, 0, 1, 1, 0.5], [4, 0, 1, 1, 0.5], [4, 3, 1, 1, 0.5]],
     True, 12, Z, 0)
case("trace_builder", [[0, 0, 1, 1, 0], [4, 0, 1, 1, 0.3], [4, 3, 1, 1, 0], [0, 3, 1, 1, 0.3]],
     True, 20, Z, 0)
case("trace_builder", [[0, 0, 1, 1, 0.3], [0, 0, 1, 1, 0]], False, 8, Z, 0)
case("trace_builder", [[0, 0, 1, 1, 0.3], [1, 0, 1, 1, 0.3]], False, 8, Z, 0)
case("trace_builder", [], True, 8, Z, 0)
case("trace_builder", [], False, 8, Z, 0)
rng = random.Random(5)
for _ in range(25):
    n = rng.choice([2, 3, 4, 6])
    pts = [[rng.uniform(-5, 5), rng.uniform(-5, 5), rng.uniform(0, 2), rng.uniform(0, 2),
            rng.choice([0, 0, rng.uniform(-1.5, 1.5)])] for _ in range(n)]
    case("trace_builder", pts, rng.random() < 0.5, rng.choice([8, 32, 64]),
         [rng.uniform(-1, 1), rng.uniform(-1, 1), rng.uniform(0.2, 1)], rng.uniform(-2, 2))


def L2(v):
    return [v.x, v.y]


def faces2(fs):
    return [[L2(v) for v in f] for f in fs]


def report(t):
    if isinstance(t, LinearTrace):
        st = [[L2(s.vertex), s.start_width, s.end_width] for s in t]
    else:
        st = [[L2(s.vertex0), L2(s.vertex1)] for s in t]
    return {
        "len": len(t),
        "stations": st,
        "faces": faces2(t.faces()),
        "polygon": [L2(v) for v in t.polygon()],
    }


def _linear(a):
    t = LinearTrace()
    for s in a[0]:
        t.add_station(tuple(s[0]), s[1], s[2] if len(s) > 2 else None)
    return report(t)


def _spline(a):
    sp = BSpline([Vec3(p) for p in a[0]], order=a[1])
    return report(CurvedTrace.from_spline(sp, a[2], a[3], a[4]))


def _arc(a):
    arc = ConstructionArc(tuple(a[0]), a[1], a[2], a[3], is_counter_clockwise=True)
    return report(CurvedTrace.from_arc(arc, a[4], a[5], a[6]))


def _builder(a):
    pts, closed, segments, extr, elev = a
    e = factory.new("LWPOLYLINE", dxfattribs={"flags": 1 if closed else 0})
    e.set_points([tuple(p) for p in pts])
    tb = TraceBuilder.from_polyline(e, segments=segments)
    ocs = OCS(Vec3(extr))
    w = lambda fs: [[[v.x, v.y, v.z] for v in f] for f in fs]
    return {
        "len": len(tb),
        "kinds": [isinstance(t, LinearTrace) for t in tb],
        "faces": faces2(tb.faces()),
        "polygons": [[L2(v) for v in p] for p in tb.polygons()],
        "faces_wcs": w(tb.faces_wcs(ocs, elev)),
        "polygons_wcs": w(tb.polygons_wcs(ocs, elev)),
    }


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    f = {"linear_trace": _linear, "curved_spline": _spline, "curved_arc": _arc,
         "trace_builder": _builder}[fn]
    try:
        return f(a)
    except (ValueError, ArithmeticError, IndexError, TypeError) as e:
        return {"error": type(e).__name__}


def test_render_small_trace_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
